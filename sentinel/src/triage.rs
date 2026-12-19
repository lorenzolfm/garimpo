#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "hold", rename_all = "snake_case")]
pub enum Hold {
    Muted { reason: String },
    MutedInLedger { reason: String },
    MutedByHuman { repo: String, number: u64 },
    WrongRepository,
    BelowSeverity,
    SweepBudget,
    DayBudget,
    CommentBudget,
    NoGithub,
}

impl std::fmt::Display for Hold {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Muted { reason } => write!(formatter, "muted in sentinel.toml: {reason}"),
            Self::MutedInLedger { reason } => write!(formatter, "muted: {reason}"),
            Self::MutedByHuman { repo, number } => {
                write!(formatter, "muted: {repo}#{number} was closed as not planned")
            },
            Self::WrongRepository => formatter.write_str("issue outside the project repository"),
            Self::BelowSeverity => formatter.write_str("below min_severity"),
            Self::SweepBudget => formatter.write_str("max_opened_per_sweep reached"),
            Self::DayBudget => formatter.write_str("max_opened_per_day reached"),
            Self::CommentBudget => formatter.write_str("max_comments_per_sweep reached"),
            Self::NoGithub => formatter.write_str("no SENTINEL_CONFIG, so no GitHub to file it on"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision<'p> {
    Open { route: crate::config::ResolvedRoute<'p> },
    Comment { entry: &'p crate::ledger::LedgerEntry, route: crate::config::ResolvedRoute<'p> },
    Reopen { entry: &'p crate::ledger::LedgerEntry, route: crate::config::ResolvedRoute<'p> },
    Keep { entry: &'p crate::ledger::LedgerEntry },
    Held(Hold),
}

impl Decision<'_> {
    #[must_use]
    pub const fn verb(&self) -> &'static str {
        match self {
            Self::Open { .. } => "open",
            Self::Comment { .. } => "comment",
            Self::Reopen { .. } => "reopen",
            Self::Keep { .. } => "keep",
            Self::Held(_) => "hold",
        }
    }

    #[must_use]
    pub const fn writes(&self) -> bool {
        matches!(self, Self::Open { .. } | Self::Comment { .. } | Self::Reopen { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedFinding {
    pub fingerprint: crate::fingerprint::Fingerprint,
    pub probe: crate::config::ProbeName,
    pub subject: crate::finding::Subject,
    pub severity: crate::finding::Severity,
    pub title: String,
    pub last_seen: time::OffsetDateTime,
    pub absent_sweeps: u32,
    pub quiet_notified_at: Option<time::OffsetDateTime>,
    pub mute_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuietDecision<'p> {
    Quiet { entry: &'p crate::ledger::LedgerEntry, close: bool },
    Held(Hold),
}

impl QuietDecision<'_> {
    #[must_use]
    pub const fn verb(&self) -> &'static str {
        match self {
            Self::Quiet { .. } => "quiet",
            Self::Held(_) => "hold",
        }
    }

    #[must_use]
    pub const fn writes(&self) -> bool {
        matches!(self, Self::Quiet { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuietItem<'p> {
    pub tracked: &'p TrackedFinding,
    pub decision: QuietDecision<'p>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlanItem<'p> {
    pub finding: &'p crate::finding::Finding,
    pub decision: Decision<'p>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Tally {
    pub opened: u32,
    pub commented: u32,
    pub reopened: u32,
    pub quieted: u32,
    pub kept: u32,
    pub held: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan<'p> {
    items: Vec<PlanItem<'p>>,
    quiet: Vec<QuietItem<'p>>,
    opened_last_day: u32,
}

impl<'p> Plan<'p> {
    #[must_use]
    pub fn items(&self) -> &[PlanItem<'p>] {
        &self.items
    }

    #[must_use]
    pub fn quiet_items(&self) -> &[QuietItem<'p>] {
        &self.quiet
    }

    #[must_use]
    pub const fn opened_last_day(&self) -> u32 {
        self.opened_last_day
    }

    #[must_use]
    pub fn tally(&self) -> Tally {
        let mut tally = Tally::default();
        for item in &self.items {
            let counter = match item.decision {
                Decision::Open { .. } => &mut tally.opened,
                Decision::Comment { .. } => &mut tally.commented,
                Decision::Reopen { .. } => &mut tally.reopened,
                Decision::Keep { .. } => &mut tally.kept,
                Decision::Held(_) => &mut tally.held,
            };
            *counter = counter.saturating_add(1);
        }
        for item in &self.quiet {
            let counter = match item.decision {
                QuietDecision::Quiet { .. } => &mut tally.quieted,
                QuietDecision::Held(_) => &mut tally.held,
            };
            *counter = counter.saturating_add(1);
        }
        tally
    }
}

#[must_use]
pub fn plan<'p>(
    findings: &'p [crate::finding::Finding],
    ledger: &'p [crate::ledger::LedgerEntry],
    config: &'p crate::config::Config,
    now: time::OffsetDateTime,
) -> Plan<'p> {
    plan_with_history(findings, &[], &[], ledger, config, now)
}

#[must_use]
pub fn plan_with_history<'p>(
    findings: &'p [crate::finding::Finding],
    tracked: &'p [TrackedFinding],
    failed_probes: &[crate::config::ProbeName],
    ledger: &'p [crate::ledger::LedgerEntry],
    config: &'p crate::config::Config,
    now: time::OffsetDateTime,
) -> Plan<'p> {
    let policy = config.policy();
    let day_ago = now - time::Duration::DAY;
    let opened_last_day = u32::try_from(
        ledger.iter().filter(|entry| entry.created_at > day_ago && entry.created_at <= now).count(),
    )
    .unwrap_or(u32::MAX);
    let mut order: Vec<&crate::finding::Finding> = findings.iter().collect();
    order.sort_by(|left, right| {
        right.severity.cmp(&left.severity).then_with(|| left.fingerprint.cmp(&right.fingerprint))
    });
    let mut seen: std::collections::BTreeSet<crate::fingerprint::Fingerprint> =
        std::collections::BTreeSet::new();
    order.retain(|finding| seen.insert(finding.fingerprint));
    let ledger_index = if order.is_empty() && tracked.is_empty() {
        std::collections::HashMap::new()
    } else {
        crate::ledger::index_best(ledger)
    };
    let mut tracked_by_fingerprint: std::collections::HashMap<
        crate::fingerprint::Fingerprint,
        &'p TrackedFinding,
    > = std::collections::HashMap::with_capacity(tracked.len());
    for item in tracked {
        tracked_by_fingerprint.entry(item.fingerprint).or_insert(item);
    }
    let mut opened_this_sweep = 0_u32;
    let mut comments_this_sweep = 0_u32;
    let mut items = Vec::with_capacity(order.len());
    for finding in order {
        let ledger_mute = tracked_by_fingerprint
            .get(&finding.fingerprint)
            .and_then(|item| item.mute_reason.as_deref());
        let decision = decide(
            finding,
            ledger_mute,
            &ledger_index,
            config,
            now,
            &mut opened_this_sweep,
            &mut comments_this_sweep,
            opened_last_day,
        );
        items.push(PlanItem { finding, decision });
    }

    let failed: std::collections::BTreeSet<&crate::config::ProbeName> =
        failed_probes.iter().collect();
    let mut quiet_candidates: Vec<&'p TrackedFinding> = tracked_by_fingerprint
        .values()
        .copied()
        .filter(|item| !seen.contains(&item.fingerprint))
        .collect();
    quiet_candidates.sort_by_key(|item| item.fingerprint);

    let mut quiet = Vec::new();
    let quiet_after = policy.quiet_after();
    for item in quiet_candidates {
        if failed.contains(&item.probe) {
            continue;
        }
        if item.quiet_notified_at.is_some() {
            continue;
        }
        if item.mute_reason.is_some()
            || config
                .mutes()
                .iter()
                .any(|mute| mute.matches_parts(item.fingerprint, &item.probe, &item.subject))
        {
            continue;
        }
        let Some(entry) = ledger_index.get(&item.fingerprint).copied() else {
            continue;
        };
        if entry.state != crate::ledger::IssueState::Open {
            continue;
        }
        if now - item.last_seen < quiet_after {
            continue;
        }
        let decision = if comments_this_sweep >= policy.max_comments_per_sweep() {
            QuietDecision::Held(Hold::CommentBudget)
        } else {
            comments_this_sweep += 1;
            QuietDecision::Quiet { entry, close: policy.close_on_quiet() }
        };
        quiet.push(QuietItem { tracked: item, decision });
    }

    assert!(opened_this_sweep <= policy.max_opened_per_sweep);
    assert!(comments_this_sweep <= policy.max_comments_per_sweep);
    if opened_this_sweep > 0 {
        assert!(opened_last_day.saturating_add(opened_this_sweep) <= policy.max_opened_per_day);
    }
    assert_eq!(items.len(), seen.len());
    assert!(quiet.len() <= tracked_by_fingerprint.len());
    assert!(quiet.iter().all(|item| !seen.contains(&item.tracked.fingerprint)));
    Plan { items, quiet, opened_last_day }
}

fn decide<'p>(
    finding: &'p crate::finding::Finding,
    ledger_mute: Option<&str>,
    ledger_index: &std::collections::HashMap<
        crate::fingerprint::Fingerprint,
        &'p crate::ledger::LedgerEntry,
    >,
    config: &'p crate::config::Config,
    now: time::OffsetDateTime,
    opened_this_sweep: &mut u32,
    comments_this_sweep: &mut u32,
    opened_last_day: u32,
) -> Decision<'p> {
    let policy = config.policy();
    if let Some(mute) = config.mutes().iter().find(|mute| mute.matches(finding)) {
        return Decision::Held(Hold::Muted { reason: mute.reason().to_owned() });
    }
    if let Some(reason) = ledger_mute {
        return Decision::Held(Hold::MutedInLedger { reason: reason.to_owned() });
    }
    if finding.severity < policy.min_severity() {
        return Decision::Held(Hold::BelowSeverity);
    }
    let route = config.route_finding(finding);
    let mut spend_opening = |decision: Decision<'p>| {
        if *opened_this_sweep >= policy.max_opened_per_sweep() {
            return Decision::Held(Hold::SweepBudget);
        }
        if opened_last_day.saturating_add(*opened_this_sweep) >= policy.max_opened_per_day() {
            return Decision::Held(Hold::DayBudget);
        }
        *opened_this_sweep += 1;
        decision
    };
    let Some(entry) = ledger_index.get(&finding.fingerprint).copied() else {
        return spend_opening(Decision::Open { route });
    };
    if !finding.accepts_repo(entry.repo()) {
        return Decision::Held(Hold::WrongRepository);
    }
    let entry_route =
        crate::config::ResolvedRoute { evidence: config.evidence_for_repo(&entry.repo), ..route };
    match entry.state {
        crate::ledger::IssueState::ClosedNotPlanned => Decision::Held(Hold::MutedByHuman {
            repo: entry.repo.to_string(),
            number: entry.number,
        }),
        crate::ledger::IssueState::ClosedCompleted => {
            spend_opening(Decision::Reopen { entry, route: entry_route })
        },
        crate::ledger::IssueState::Open => {
            if now - entry.updated_at < policy.recurrence_after() {
                return Decision::Keep { entry };
            }
            if *comments_this_sweep >= policy.max_comments_per_sweep() {
                return Decision::Held(Hold::CommentBudget);
            }
            *comments_this_sweep += 1;
            Decision::Comment { entry, route: entry_route }
        },
    }
}
