#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "hold", rename_all = "snake_case")]
pub enum Hold {
    Muted {
        reason: String,
    },
    MutedByChange {
        change: String,
    },
    MutedInLedger {
        reason: String,
    },
    MutedByHuman {
        repo: String,
        number: u64,
    },
    Snoozed {
        #[serde(with = "time::serde::rfc3339")]
        until: time::OffsetDateTime,
    },
    WrongRepository,
    BelowSeverity,
    HourBudget,
    DayBudget,
    RepoHourBudget {
        repo: String,
    },
    RepoDayBudget {
        repo: String,
    },
    NoGithub,
}

impl Hold {
    #[must_use]
    pub const fn budget(&self) -> Option<&'static str> {
        match self {
            Self::HourBudget => Some("hour"),
            Self::DayBudget => Some("day"),
            Self::RepoHourBudget { .. } => Some("repository_hour"),
            Self::RepoDayBudget { .. } => Some("repository_day"),
            Self::Muted { .. }
            | Self::MutedByChange { .. }
            | Self::MutedInLedger { .. }
            | Self::MutedByHuman { .. }
            | Self::Snoozed { .. }
            | Self::WrongRepository
            | Self::BelowSeverity
            | Self::NoGithub => None,
        }
    }

    #[must_use]
    pub fn says_muted(text: &str) -> bool {
        text.starts_with("muted")
    }
}

impl std::fmt::Display for Hold {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Muted { reason } => {
                write!(formatter, "muted in Sentinel's settings: {reason}")
            },
            Self::MutedByChange { change } => {
                write!(formatter, "muted by a change someone accepted: {change}")
            },
            Self::MutedInLedger { reason } => write!(formatter, "muted: {reason}"),
            Self::MutedByHuman { repo, number } => {
                write!(formatter, "muted: {repo}#{number} was closed as not planned")
            },
            Self::WrongRepository => {
                formatter.write_str("its issue is outside the project's repository")
            },
            Self::BelowSeverity => {
                formatter.write_str("its severity is below the lowest that Sentinel suggests")
            },
            Self::Snoozed { until } => {
                write!(formatter, "snoozed until {}", crate::render::when(*until))
            },
            Self::HourBudget => formatter.write_str("this hour's suggestions are used up"),
            Self::DayBudget => formatter.write_str("today's suggestions are used up"),
            Self::RepoHourBudget { repo } => {
                write!(formatter, "this hour's suggestions for {repo} are used up")
            },
            Self::RepoDayBudget { repo } => {
                write!(formatter, "today's suggestions for {repo} are used up")
            },
            Self::NoGithub => {
                formatter.write_str("Sentinel isn't set up here, so it can't file issues")
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestionKind {
    Open,
    Comment,
    Reopen,
    Quiet,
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
    pub const fn suggestion(&self) -> Option<SuggestionKind> {
        match self {
            Self::Open { .. } => Some(SuggestionKind::Open),
            Self::Comment { .. } => Some(SuggestionKind::Comment),
            Self::Reopen { .. } => Some(SuggestionKind::Reopen),
            Self::Keep { .. } | Self::Held(_) => None,
        }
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
    pub snoozed_until: Option<time::OffsetDateTime>,
    pub waiting: Option<SuggestionKind>,
    pub past: crate::grade::Past,
}

impl TrackedFinding {
    fn snooze(&self, now: time::OffsetDateTime) -> Option<time::OffsetDateTime> {
        self.snoozed_until.filter(|until| *until > now)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct History<'p> {
    pub tracked: &'p [TrackedFinding],
    pub unswept_probes: &'p [crate::config::ProbeName],
    pub suggested: &'p [crate::budget::Suggested],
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuietItem<'p> {
    pub tracked: &'p TrackedFinding,
    pub decision: QuietDecision<'p>,
    pub waiting: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlanItem<'p> {
    pub finding: &'p crate::finding::Finding,
    pub grade: crate::grade::Grade,
    pub decision: Decision<'p>,
    pub waiting: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Tally {
    pub opened: u32,
    pub commented: u32,
    pub reopened: u32,
    pub quieted: u32,
    pub kept: u32,
    pub held: u32,
    pub waiting: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan<'p> {
    items: Vec<PlanItem<'p>>,
    quiet: Vec<QuietItem<'p>>,
    suggested_last_day: u32,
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
    pub const fn suggested_last_day(&self) -> u32 {
        self.suggested_last_day
    }

    #[must_use]
    pub fn tally(&self) -> Tally {
        let mut tally = Tally::default();
        for item in &self.items {
            let counter = match item.decision {
                _ if item.waiting => &mut tally.waiting,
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
                _ if item.waiting => &mut tally.waiting,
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
    plan_with_history(findings, History::default(), ledger, config, now)
}

#[must_use]
pub fn plan_with_history<'p>(
    findings: &'p [crate::finding::Finding],
    history: History<'p>,
    ledger: &'p [crate::ledger::LedgerEntry],
    config: &'p crate::config::Config,
    now: time::OffsetDateTime,
) -> Plan<'p> {
    let History { tracked, unswept_probes, suggested } = history;
    let mut budget = crate::budget::Budget::new(config.policy().limits(), suggested, now);
    let suggested_last_day = budget.day_used();
    let mut tracked_by_fingerprint: std::collections::HashMap<
        crate::fingerprint::Fingerprint,
        &'p TrackedFinding,
    > = std::collections::HashMap::with_capacity(tracked.len());
    for item in tracked {
        tracked_by_fingerprint.entry(item.fingerprint).or_insert(item);
    }
    let mut order: Vec<(crate::grade::Grade, &crate::finding::Finding)> = findings
        .iter()
        .map(|finding| {
            let known = tracked_by_fingerprint.get(&finding.fingerprint);
            let past = known.map_or_else(crate::grade::Past::default, |item| item.past);
            (past.grade_now(finding, now), finding)
        })
        .collect();
    order.sort_by(|(left_grade, left), (right_grade, right)| {
        (right_grade.cmp(left_grade))
            .then_with(|| right.severity.cmp(&left.severity))
            .then_with(|| left.fingerprint.cmp(&right.fingerprint))
    });
    let mut seen: std::collections::BTreeSet<crate::fingerprint::Fingerprint> =
        std::collections::BTreeSet::new();
    order.retain(|(_, finding)| seen.insert(finding.fingerprint));
    let ledger_index = if order.is_empty() && tracked.is_empty() {
        std::collections::HashMap::new()
    } else {
        crate::ledger::index_best(ledger)
    };
    let mut items = Vec::with_capacity(order.len());
    for (grade, finding) in order {
        let known = tracked_by_fingerprint.get(&finding.fingerprint).copied();
        let entry = ledger_index.get(&finding.fingerprint).copied();
        let decision = decide(finding, known, entry, config, now);
        let Some(kind) = decision.suggestion() else {
            items.push(PlanItem { finding, grade, decision, waiting: false });
            continue;
        };
        if known.is_some_and(|item| item.waiting == Some(kind)) {
            items.push(PlanItem { finding, grade, decision, waiting: true });
            continue;
        }
        let repo = match &decision {
            Decision::Open { route } => route.repo,
            Decision::Comment { entry, .. } | Decision::Reopen { entry, .. } => &entry.repo,
            Decision::Keep { .. } | Decision::Held(_) => {
                unreachable!("only an open, a comment or a reopen is a suggestion")
            },
        };
        let decision = match budget.try_spend(repo, crate::budget::Urgency::of(Some(grade))) {
            Ok(()) => decision,
            Err(hold) => Decision::Held(hold),
        };
        items.push(PlanItem { finding, grade, decision, waiting: false });
    }

    let unswept: std::collections::BTreeSet<&crate::config::ProbeName> =
        unswept_probes.iter().collect();
    let mut quiet_candidates: Vec<&'p TrackedFinding> = tracked_by_fingerprint
        .values()
        .copied()
        .filter(|item| !seen.contains(&item.fingerprint))
        .filter(|item| !unswept.contains(&item.probe))
        .filter(|item| item.probe.as_str() != crate::config::WEEKLY_DIGEST_PROBE)
        .filter(|item| item.quiet_notified_at.is_none())
        .filter(|item| item.mute_reason.is_none() && item.snooze(now).is_none())
        .filter(|item| now - item.last_seen >= config.policy().quiet_after())
        .filter(|item| {
            !config
                .mutes()
                .iter()
                .any(|mute| mute.matches_parts(item.fingerprint, &item.probe, &item.subject))
        })
        .collect();
    quiet_candidates.sort_by_key(|item| item.fingerprint);

    let mut quiet = Vec::new();
    for item in quiet_candidates {
        let Some(entry) = ledger_index.get(&item.fingerprint).copied() else {
            continue;
        };
        if entry.state != crate::ledger::IssueState::Open {
            continue;
        }
        let waiting = item.waiting == Some(SuggestionKind::Quiet);
        let spent = if waiting {
            Ok(())
        } else {
            budget.try_spend(&entry.repo, crate::budget::Urgency::Stopped)
        };
        let decision = match spent {
            Ok(()) => QuietDecision::Quiet { entry, close: config.policy().close_on_quiet() },
            Err(hold) => QuietDecision::Held(hold),
        };
        quiet.push(QuietItem { tracked: item, decision, waiting });
    }

    assert_eq!(items.len(), seen.len());
    assert!(quiet.len() <= tracked_by_fingerprint.len());
    assert!(quiet.iter().all(|item| !seen.contains(&item.tracked.fingerprint)));
    Plan { items, quiet, suggested_last_day }
}

fn decide<'p>(
    finding: &'p crate::finding::Finding,
    known: Option<&TrackedFinding>,
    entry: Option<&'p crate::ledger::LedgerEntry>,
    config: &'p crate::config::Config,
    now: time::OffsetDateTime,
) -> Decision<'p> {
    let policy = config.policy();
    if let Some(mute) = config.mutes().iter().find(|mute| mute.matches(finding)) {
        let reason = mute.reason().to_owned();
        return Decision::Held(if mute.is_accepted_change() {
            Hold::MutedByChange { change: reason }
        } else {
            Hold::Muted { reason }
        });
    }
    if let Some(reason) = known.and_then(|item| item.mute_reason.as_deref()) {
        return Decision::Held(Hold::MutedInLedger { reason: reason.to_owned() });
    }
    if let Some(until) = known.and_then(|item| item.snooze(now)) {
        return Decision::Held(Hold::Snoozed { until });
    }
    let digest = finding.kind == crate::finding::ProbeKind::Digest;
    if finding.severity < policy.min_severity() && !digest {
        return Decision::Held(Hold::BelowSeverity);
    }
    let route = config.route_finding(finding);
    let Some(entry) = entry else {
        return Decision::Open { route };
    };
    if !finding.accepts_repo(entry.repo()) {
        return Decision::Held(Hold::WrongRepository);
    }
    let route =
        crate::config::ResolvedRoute { evidence: config.evidence_for_repo(&entry.repo), ..route };
    match entry.state {
        crate::ledger::IssueState::ClosedNotPlanned => Decision::Held(Hold::MutedByHuman {
            repo: entry.repo.to_string(),
            number: entry.number,
        }),
        crate::ledger::IssueState::Open | crate::ledger::IssueState::ClosedCompleted if digest => {
            Decision::Keep { entry }
        },
        crate::ledger::IssueState::ClosedCompleted => Decision::Reopen { entry, route },
        crate::ledger::IssueState::Open if now - entry.updated_at < policy.recurrence_after() => {
            Decision::Keep { entry }
        },
        crate::ledger::IssueState::Open => Decision::Comment { entry, route },
    }
}
