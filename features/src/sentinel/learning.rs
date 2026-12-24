use sha2::Digest as _;

const PASTS_SINCE: time::Duration = time::Duration::days(90);
const SIGHTINGS_KEPT: time::Duration = time::Duration::days(90);
const PROPOSALS_MAX: usize = 100;

const _: () = assert!(SIGHTINGS_KEPT.whole_days() > 2 * sentinel::learn::WINDOW.whole_days());
const _: () = assert!(sentinel::learn::ASK_AGAIN_AFTER.whole_days() <= 90);

#[derive(Debug, Clone, PartialEq)]
pub struct LearnedChange {
    pub row: database::queries::sentinel_learning::Change,
    pub proposal: sentinel::learn::Proposal,
}

impl LearnedChange {
    fn from_row(row: database::queries::sentinel_learning::Change) -> Option<Self> {
        match serde_json::from_value(row.proposal_json.clone()) {
            Ok(proposal) => Some(Self { row, proposal }),
            Err(error) => {
                tracing::error!(change_id = *row.id, %error, "a stored Sentinel change is invalid");
                None
            },
        }
    }

    #[must_use]
    pub fn shown(&self) -> crate::sentinel::suggestions::TextDigest {
        let change = serde_json::to_value(&self.proposal.change)
            .unwrap_or_else(|error| unreachable!("Change always serializes: {error}"));
        let hash = sha2::Sha256::digest(change.to_string());
        crate::sentinel::suggestions::TextDigest::from(crate::fuzz::format_sha256_hex(&hash))
    }
}

async fn load_changes(
    connection: &mut database::ReadConnection<'_>,
    statuses: &[database::types::sentinel::SentinelChangeStatus],
) -> Result<Vec<LearnedChange>, database::Error> {
    let rows = database::queries::sentinel_learning::list_changes(connection, statuses).await?;
    Ok(rows.into_iter().filter_map(LearnedChange::from_row).collect())
}

pub(super) async fn accepted(
    connection: &mut database::ReadConnection<'_>,
) -> Result<Vec<sentinel::learn::Change>, database::Error> {
    let statuses = [database::types::sentinel::SentinelChangeStatus::Accepted];
    let mut changes = load_changes(connection, &statuses).await?;
    changes.sort_by_key(|change| (change.row.decided_at, change.row.id));
    let mut usable = Vec::with_capacity(changes.len());
    for LearnedChange { row, proposal } in changes {
        if let sentinel::learn::Change::AddTestProbe { project, .. } = &proposal.change
            && !is_registered(connection, project).await?
        {
            tracing::warn!(change_id = *row.id, %project, "an accepted probe has no project");
            continue;
        }
        usable.push(proposal.change);
    }
    Ok(usable)
}

async fn is_registered(
    connection: &mut database::ReadConnection<'_>,
    project: &str,
) -> Result<bool, database::Error> {
    let Ok(slug) = project.parse::<database::types::ProjectSlug>() else { return Ok(false) };
    Ok(database::queries::projects::get_by_slug(connection, &slug).await?.is_some())
}

pub struct Standing {
    pub paused: bool,
    pub changes: Vec<sentinel::learn::Change>,
}

pub async fn standing(pool: &database::Pool) -> Result<Standing, database::Error> {
    pool.read(async move |connection| {
        let paused = database::queries::sentinel::control(connection).await?.paused();
        Ok(Standing { paused, changes: accepted(connection).await? })
    })
    .await
}

const fn target_setting(
    dispatch: crate::sentinel::observability::ProjectProbeDispatch,
) -> Option<sentinel::learn::Setting> {
    match dispatch {
        crate::sentinel::observability::ProjectProbeDispatch::Metrics { comparison, threshold }
        | crate::sentinel::observability::ProjectProbeDispatch::TracesTempo {
            comparison,
            threshold,
        }
        | crate::sentinel::observability::ProjectProbeDispatch::TracesPrometheus {
            comparison,
            threshold,
        } => Some(sentinel::learn::Setting {
            dial: sentinel::learn::Dial::Threshold,
            comparison,
            value: threshold,
        }),
        crate::sentinel::observability::ProjectProbeDispatch::Logs => None,
    }
}

pub fn tune_project_probes(
    targets: &mut [crate::sentinel::observability::ProjectProbeTarget],
    changes: &[sentinel::learn::Change],
) {
    for target in targets {
        for change in changes {
            let sentinel::learn::Change::Threshold { probe, project: Some(project), to, .. } =
                change
            else {
                continue;
            };
            if *probe != target.probe_name
                || *project != target.project_slug
                || !target_setting(target.dispatch).is_some_and(|setting| setting.moves(change))
            {
                continue;
            }
            match &mut target.dispatch {
                crate::sentinel::observability::ProjectProbeDispatch::Metrics {
                    threshold, ..
                }
                | crate::sentinel::observability::ProjectProbeDispatch::TracesTempo {
                    threshold,
                    ..
                }
                | crate::sentinel::observability::ProjectProbeDispatch::TracesPrometheus {
                    threshold,
                    ..
                } => *threshold = *to,
                crate::sentinel::observability::ProjectProbeDispatch::Logs => {
                    unreachable!("a log probe has no setting to move")
                },
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Study {
    pub scorecard: sentinel::learn::Scorecard,
    pub proposals: Vec<sentinel::learn::Proposal>,
}

pub async fn study(
    pool: &database::Pool,
    config: std::sync::Arc<sentinel::config::Config>,
    changes: Vec<sentinel::learn::Change>,
) -> Result<Study, database::Error> {
    pool.read(async move |connection| {
        let now = connection.now().get();
        let steps = database::queries::sentinel_learning::steps_since_or_waiting(
            connection,
            now - sentinel::learn::WINDOW,
        )
        .await?;
        let outcomes =
            database::queries::sentinel_learning::outcomes_since(connection, now - PASTS_SINCE)
                .await?;
        let findings = load_findings(connection, &steps, &outcomes).await?;
        let waiting: std::collections::BTreeSet<_> =
            database::queries::sentinel::list_waiting_kinds(connection)
                .await?
                .into_iter()
                .map(|row| row.fingerprint)
                .collect();
        let records = to_records(&steps, &findings, &waiting, now);
        let past = load_pasts(connection, &outcomes, &findings, now).await?;
        let decided = decided(connection, now, &past).await?;
        let settings = load_settings(connection, &config, &changes).await?;
        let uncovered = load_uncovered(connection, &config).await?;
        let regrades = load_regrades(connection, now - sentinel::learn::WINDOW).await?;
        let opinions = load_opinions(connection, now - sentinel::learn::WINDOW).await?;
        let scorecard = sentinel::learn::Scorecard::measure(&records, &past, now)
            .with_regrades(&regrades)
            .with_opinions(&opinions);
        let lessons = sentinel::learn::Lessons {
            records,
            past,
            settings,
            uncovered,
            changed_at: decided.changed_at,
            settled: decided.settled,
            opinions,
        };
        let mut proposals = sentinel::learn::propose(&lessons, now);
        proposals.truncate(PROPOSALS_MAX);
        Ok(Study { scorecard, proposals })
    })
    .await
}

struct Known {
    row: database::queries::sentinel::SentinelFinding,
    finding: sentinel::finding::Finding,
}

type Findings = std::collections::BTreeMap<database::types::sentinel::SentinelFingerprint, Known>;

async fn load_findings(
    connection: &mut database::ReadConnection<'_>,
    steps: &[database::queries::sentinel_learning::Step],
    outcomes: &[database::queries::sentinel_learning::Outcome],
) -> Result<Findings, database::Error> {
    let raised = steps.iter().map(|step| step.fingerprint.clone());
    let ended = outcomes.iter().map(|outcome| outcome.fingerprint.clone());
    let wanted: std::collections::BTreeSet<_> = raised.chain(ended).collect();
    let wanted: Vec<_> = wanted.into_iter().collect();
    let limit = std::num::NonZeroU16::new(database::queries::sentinel::TRACKED_FINDINGS_MAX)
        .unwrap_or_else(|| unreachable!("TRACKED_FINDINGS_MAX is positive"));
    let rows =
        database::queries::sentinel::findings_by_fingerprint(connection, &wanted, limit).await?;
    let digest = database::types::sentinel::SentinelProbeKind::Digest;
    Ok(rows
        .into_iter()
        .filter(|row| row.kind != digest)
        .filter_map(|row| match crate::sentinel::reconstruct_finding(&row) {
            Ok(finding) => Some((row.fingerprint.clone(), Known { row, finding })),
            Err(error) => {
                let fingerprint = row.fingerprint.as_str();
                tracing::warn!(fingerprint, %error, "Sentinel can't learn from a stored finding");
                None
            },
        })
        .collect())
}

async fn load_regrades(
    connection: &mut database::ReadConnection<'_>,
    since: time::OffsetDateTime,
) -> Result<Vec<sentinel::learn::Regrade>, database::Error> {
    let kind = database::queries::inbox::Kind::Finding;
    let mut changed = std::collections::BTreeMap::new();
    for regrade in database::queries::inbox::last_regrades(connection, kind).await? {
        if let database::queries::inbox::Item::Finding(fingerprint) = regrade.item
            && let Some(chosen) = regrade.chosen
            && chosen != regrade.ruled
            && regrade.chosen_at >= since
        {
            changed.insert(fingerprint, chosen > regrade.ruled);
        }
    }
    let fingerprints: Vec<_> = changed.keys().cloned().collect();
    let limit = database::queries::inbox::REGRADES_MAX;
    let rows =
        database::queries::sentinel::findings_by_fingerprint(connection, &fingerprints, limit)
            .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let finding = crate::sentinel::reconstruct_finding(&row).ok()?;
            Some(sentinel::learn::Regrade {
                probe: probe_key(&finding),
                kind: finding.kind(),
                is_up: *changed.get(&row.fingerprint)?,
            })
        })
        .collect())
}

async fn load_opinions(
    connection: &mut database::ReadConnection<'_>,
    since: time::OffsetDateTime,
) -> Result<Vec<sentinel::learn::Opinion>, database::Error> {
    let mut given: std::collections::BTreeMap<_, Vec<_>> = std::collections::BTreeMap::new();
    for done in database::queries::inbox::finding_opinions_since(connection, since).await? {
        if let database::queries::inbox::Item::Finding(fingerprint) = &done.item {
            given.entry(fingerprint.clone()).or_default().push(done);
        }
    }
    let fingerprints: Vec<_> = given.keys().cloned().collect();
    let limit = database::queries::inbox::REGRADES_MAX;
    let rows =
        database::queries::sentinel::findings_by_fingerprint(connection, &fingerprints, limit)
            .await?;
    let mut opinions = Vec::new();
    for row in rows {
        let Ok(finding) = crate::sentinel::reconstruct_finding(&row) else { continue };
        let Some(deeds) = given.get(&row.fingerprint) else { continue };
        let archived = deeds
            .iter()
            .find_map(|done| match done.deed {
                database::queries::inbox::Deed::Archive(reason) => {
                    Some(Some((view(reason), done.at)))
                },
                database::queries::inbox::Deed::Unmute => Some(None),
                _ => None,
            })
            .flatten();
        let liked =
            crate::inbox::deeds::hearted_at(deeds).map(|at| (sentinel::learn::View::Useful, at));
        opinions.extend(archived.into_iter().chain(liked).map(|(view, at)| {
            sentinel::learn::Opinion { probe: probe_key(&finding), kind: finding.kind(), view, at }
        }));
    }
    Ok(opinions)
}

const fn view(reason: database::types::inbox::ArchiveReason) -> sentinel::learn::View {
    match reason {
        database::types::inbox::ArchiveReason::NotWorthIt => sentinel::learn::View::NotWorthIt,
        database::types::inbox::ArchiveReason::Expected => sentinel::learn::View::Expected,
        database::types::inbox::ArchiveReason::Wrong => sentinel::learn::View::Wrong,
    }
}

fn to_records(
    steps: &[database::queries::sentinel_learning::Step],
    findings: &Findings,
    waiting: &std::collections::BTreeSet<database::types::sentinel::SentinelFingerprint>,
    now: time::OffsetDateTime,
) -> Vec<sentinel::learn::Record> {
    let mut by_finding: std::collections::BTreeMap<_, Vec<_>> = std::collections::BTreeMap::new();
    for step in steps {
        by_finding.entry(&step.fingerprint).or_default().push(step);
    }
    by_finding
        .into_iter()
        .filter_map(|(fingerprint, steps)| {
            let Known { row, finding } = findings.get(fingerprint)?;
            let mute = database::types::sentinel::SentinelActionKind::Mute;
            let raised_at =
                steps.iter().filter(|step| step.kind != mute).map(|step| step.created_at).max()?;
            let since: Vec<_> = steps.iter().filter(|step| step.created_at >= raised_at).collect();
            let refused = matches!(
                row.state,
                database::types::sentinel::SentinelFindingState::Muted
                    | database::types::sentinel::SentinelFindingState::ClosedNotPlanned
            );
            let started = since.iter().any(|step| {
                step.status == database::types::sentinel::SentinelActionStatus::Enqueued
            });
            let place = if refused {
                sentinel::learn::Place::Refused
            } else if waiting.contains(fingerprint) {
                sentinel::learn::Place::Waiting
            } else if started || row.issue_number.is_some() {
                sentinel::learn::Place::Filed
            } else if row.snoozed_until.is_some_and(|until| until > now) {
                sentinel::learn::Place::Snoozed
            } else {
                sentinel::learn::Place::Left
            };
            let acted_at = since
                .iter()
                .filter(|step| {
                    (step.kind == mute && refused)
                        || step.status == database::types::sentinel::SentinelActionStatus::Succeeded
                })
                .filter_map(|step| step.completed_at)
                .min();
            Some(sentinel::learn::Record {
                fingerprint: finding.fingerprint(),
                probe: probe_key(finding),
                kind: finding.kind(),
                subject: finding.subject().clone(),
                severity: finding.severity(),
                title: finding.title().to_owned(),
                observed: finding.evidence().observed(row.last_seen),
                raised_at,
                acted_at,
                place,
            })
        })
        .collect()
}

fn probe_key(finding: &sentinel::finding::Finding) -> sentinel::learn::ProbeKey {
    sentinel::learn::ProbeKey {
        probe: finding.probe().clone(),
        project: finding.project_slug().map(str::to_owned),
    }
}

async fn load_pasts(
    connection: &mut database::ReadConnection<'_>,
    outcomes: &[database::queries::sentinel_learning::Outcome],
    findings: &Findings,
    now: time::OffsetDateTime,
) -> Result<Vec<sentinel::learn::Past>, database::Error> {
    let completed = database::types::sentinel::SentinelOutcome::Completed;
    let measured_since = now - sentinel::learn::WINDOW;
    let mut fixed_at = std::collections::BTreeMap::new();
    let mut not_planned: std::collections::BTreeMap<_, u32> = std::collections::BTreeMap::new();
    for outcome in outcomes {
        if outcome.outcome == completed {
            fixed_at.entry(&outcome.fingerprint).or_insert(outcome.happened_at);
        } else {
            *not_planned.entry(&outcome.fingerprint).or_default() += 1;
        }
    }
    let recently_fixed: Vec<_> = fixed_at
        .iter()
        .filter(|(_, at)| **at >= measured_since)
        .map(|(fingerprint, _)| (*fingerprint).clone())
        .collect();
    let days = time::Duration::days(sentinel::learn::FIX_DAYS);
    let mut daily: std::collections::BTreeMap<_, Vec<_>> = std::collections::BTreeMap::new();
    let sightings = database::queries::sentinel_learning::daily_sightings(
        connection,
        &recently_fixed,
        (measured_since - days).date(),
    )
    .await?;
    for row in sightings {
        let count = u32::try_from(*row.sightings)
            .unwrap_or_else(|_| unreachable!("PositiveInteger fits in u32"));
        daily.entry(row.fingerprint).or_default().push((row.day, count));
    }
    let checked: std::collections::BTreeMap<_, _> =
        database::queries::fixes::latest(connection, database::queries::inbox::Kind::Finding)
            .await?
            .into_iter()
            .filter_map(|watch| {
                let verdict = crate::fixes::verdict_from_db(watch.verdict()?);
                let at = watch.merge.as_ref().map_or(watch.started_at, |merge| merge.at);
                match watch.item {
                    database::queries::inbox::Item::Finding(id) => Some((id, (at, verdict))),
                    database::queries::inbox::Item::Insight(_)
                    | database::queries::inbox::Item::Suggestion(_) => None,
                }
            })
            .collect();
    let ended: std::collections::BTreeSet<_> =
        fixed_at.keys().chain(not_planned.keys()).copied().collect();
    Ok(ended
        .into_iter()
        .filter_map(|fingerprint| {
            let Known { row, finding } = findings.get(fingerprint)?;
            let completed_at = fixed_at.get(fingerprint).copied();
            let seen = daily.get(fingerprint).map_or(&[][..], Vec::as_slice);
            let within = |first: time::Date, last: time::Date| {
                seen.iter()
                    .filter(|(day, _)| (first..=last).contains(day))
                    .fold(0_u32, |sum, (_, count)| sum.saturating_add(*count))
            };
            let (before, after) = completed_at.map_or((0, 0), |fixed| {
                let day = time::Duration::DAY;
                (
                    within((fixed - days).date(), (fixed - day).date()),
                    within((fixed + day).date(), (fixed + days).date()),
                )
            });
            let checked = checked.get(fingerprint).and_then(|(at, verdict)| {
                completed_at.filter(|fixed| *at >= *fixed - time::Duration::DAY)?;
                Some(*verdict)
            });
            Some(sentinel::learn::Past {
                checked,
                fingerprint: finding.fingerprint(),
                severity: finding.severity(),
                title: finding.title().to_owned(),
                not_planned: not_planned.get(fingerprint).copied().unwrap_or(0),
                completed_at,
                last_seen: row.last_seen,
                present: *row.absent_sweeps == 0,
                seen_before_fix: before,
                seen_after_fix: after,
            })
        })
        .collect())
}

#[derive(Default)]
struct Decided {
    changed_at: std::collections::BTreeMap<sentinel::learn::ProbeKey, time::OffsetDateTime>,
    settled: std::collections::BTreeSet<String>,
}

async fn decided(
    connection: &mut database::ReadConnection<'_>,
    now: time::OffsetDateTime,
    past: &[sentinel::learn::Past],
) -> Result<Decided, database::Error> {
    let statuses = [
        database::types::sentinel::SentinelChangeStatus::Accepted,
        database::types::sentinel::SentinelChangeStatus::Rejected,
        database::types::sentinel::SentinelChangeStatus::Reverted,
    ];
    let mut decided = Decided::default();
    for LearnedChange { row, proposal } in load_changes(connection, &statuses).await? {
        let change = proposal.change;
        let Some(decided_at) = row.decided_at else { unreachable!("each status has a decision") };
        if row.status != database::types::sentinel::SentinelChangeStatus::Accepted {
            let last = row.reverted_at.unwrap_or(decided_at);
            if now - last < sentinel::learn::ASK_AGAIN_AFTER {
                decided.settled.insert(change.key());
            }
            continue;
        }
        if change.lasts() {
            decided.settled.insert(change.key());
        }
        if let Some(probe) = change.probe() {
            let at = decided.changed_at.entry(probe).or_insert(decided_at);
            *at = (*at).max(decided_at);
        }
        if let sentinel::learn::Change::RaiseSeverity { fingerprint, to, .. } = change {
            let raised_for_this_fix = past
                .iter()
                .find(|item| item.fingerprint == fingerprint)
                .and_then(|item| item.completed_at)
                .is_some_and(|fixed| fixed <= decided_at);
            if raised_for_this_fix {
                let next = sentinel::learn::Change::RaiseSeverity {
                    fingerprint,
                    from: to,
                    to: sentinel::finding::Severity::Critical,
                };
                decided.settled.insert(next.key());
            }
        }
    }
    Ok(decided)
}

async fn load_settings(
    connection: &mut database::ReadConnection<'_>,
    config: &sentinel::config::Config,
    changes: &[sentinel::learn::Change],
) -> Result<
    std::collections::BTreeMap<sentinel::learn::ProbeKey, sentinel::learn::Setting>,
    database::Error,
> {
    let mut targets =
        crate::sentinel::observability::load_active_probes_in_tx(connection).await?.probes;
    tune_project_probes(&mut targets, changes);
    let of_file = config.probe_names().filter_map(|name| {
        let probe = sentinel::learn::ProbeKey { probe: name.clone(), project: None };
        Some((probe, config.dial(name)?))
    });
    let of_projects = targets.into_iter().filter_map(|target| {
        let probe = sentinel::learn::ProbeKey {
            probe: target.probe_name,
            project: Some(target.project_slug),
        };
        Some((probe, target_setting(target.dispatch)?))
    });
    Ok(of_file.chain(of_projects).collect())
}

async fn load_uncovered(
    connection: &mut database::ReadConnection<'_>,
    config: &sentinel::config::Config,
) -> Result<Vec<sentinel::learn::Uncovered>, database::Error> {
    let covered: std::collections::BTreeSet<&str> =
        config.test_probes().iter().map(sentinel::config::TestProbe::project).collect();
    let page = std::num::NonZeroU16::new(database::queries::projects::LIST_LIMIT_MAX)
        .unwrap_or_else(|| unreachable!("LIST_LIMIT_MAX is positive"));
    let projects =
        database::queries::projects::list_projects(connection, false, None, page).await?;
    let limit = sentinel::learn::CONSECUTIVE_FAILURES;
    let mut uncovered = Vec::new();
    for project in projects.into_rows() {
        let slug = project.slug.as_str();
        if covered.contains(slug) {
            continue;
        }
        let targets =
            database::queries::projects::list_targets_for_project(connection, project.id).await?;
        for target in targets.into_iter().filter(|target| target.enabled) {
            let recent =
                database::queries::runs::recent_target_runs(connection, target.id, limit).await?;
            let failed = database::types::JobState::Failed;
            if recent.len() == usize::from(limit.get())
                && recent.iter().all(|job| job.state == failed)
            {
                uncovered.push(sentinel::learn::Uncovered {
                    project: slug.to_owned(),
                    target: format!("{}:{}", target.kind.as_str(), target.name.as_str()),
                    runs: recent.iter().map(|job| format!("Run {}", *job.run_public_id)).collect(),
                });
            }
        }
    }
    Ok(uncovered)
}

pub(super) async fn save(
    connection: &mut database::WriteConnection<'_>,
    study: &Study,
) -> Result<(), database::Error> {
    let now = connection.now().get();
    let scorecard = serde_json::to_value(&study.scorecard)
        .unwrap_or_else(|error| unreachable!("Scorecard always serializes: {error}"));
    database::queries::sentinel_learning::set_scorecard(connection, &scorecard).await?;
    let settled = decided(connection, now, &[]).await?.settled;
    let suggested = [database::types::sentinel::SentinelChangeStatus::Suggested];
    let mut waiting: std::collections::BTreeMap<String, _> =
        database::queries::sentinel_learning::list_changes(connection, &suggested)
            .await?
            .into_iter()
            .map(|row| ((*row.key).to_owned(), row))
            .collect();
    for proposal in &study.proposals {
        let key = proposal.change.key();
        if settled.contains(&key) {
            continue;
        }
        let json = serde_json::to_value(proposal)
            .unwrap_or_else(|error| unreachable!("Proposal always serializes: {error}"));
        match waiting.remove(&key) {
            Some(row) if row.proposal_json == json => {},
            Some(row) => {
                database::queries::sentinel_learning::refresh_change(connection, row.id, &json)
                    .await?;
            },
            None => {
                let key = crate::sentinel::non_empty(&key)
                    .unwrap_or_else(|| unreachable!("each change has a key"));
                database::queries::sentinel_learning::suggest_change(connection, &key, &json)
                    .await?;
            },
        }
    }
    for row in waiting.into_values() {
        let withdrawn = database::types::sentinel::SentinelChangeStatus::Withdrawn;
        database::queries::sentinel_learning::end_suggested_change(connection, &row, withdrawn)
            .await?;
    }
    let before = (now - SIGHTINGS_KEPT).date();
    database::queries::sentinel_learning::prune_daily_sightings(connection, before).await?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Overview {
    pub scorecard: Option<sentinel::learn::Scorecard>,
    pub changes: Vec<LearnedChange>,
}

pub(crate) async fn load_scorecard(
    connection: &mut database::ReadConnection<'_>,
) -> Result<Option<sentinel::learn::Scorecard>, database::Error> {
    let stored = database::queries::sentinel_learning::scorecard(connection).await?;
    Ok(stored.and_then(|stored| {
        serde_json::from_value(stored)
            .inspect_err(|error| tracing::error!(%error, "the stored scorecard is invalid"))
            .ok()
    }))
}

pub async fn overview(pool: &database::Pool) -> Result<Overview, database::Error> {
    pool.read(async move |connection| {
        let scorecard = load_scorecard(connection).await?;
        let statuses = [
            database::types::sentinel::SentinelChangeStatus::Suggested,
            database::types::sentinel::SentinelChangeStatus::Accepted,
            database::types::sentinel::SentinelChangeStatus::Rejected,
            database::types::sentinel::SentinelChangeStatus::Reverted,
        ];
        Ok(Overview { scorecard, changes: load_changes(connection, &statuses).await? })
    })
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Accept,
    Reject,
    Revert,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum DecideOutcome {
    Decided(Box<LearnedChange>),
    Changed,
    AlreadyDecided,
    NotFound,
}

pub async fn decide(
    pool: &database::Pool,
    id: database::types::SentinelChangeId,
    decision: Decision,
    shown: crate::sentinel::suggestions::TextDigest,
) -> Result<DecideOutcome, database::Error> {
    pool.write(async move |connection| {
        database::queries::sentinel::lock_control(connection).await?;
        let row = database::queries::sentinel_learning::change_for_update(connection, id).await?;
        let Some(found) = row.and_then(LearnedChange::from_row) else {
            return Ok(DecideOutcome::NotFound);
        };
        let wanted = match decision {
            Decision::Accept | Decision::Reject => {
                database::types::sentinel::SentinelChangeStatus::Suggested
            },
            Decision::Revert => database::types::sentinel::SentinelChangeStatus::Accepted,
        };
        if found.row.status != wanted {
            return Ok(DecideOutcome::AlreadyDecided);
        }
        if found.shown() != shown {
            return Ok(DecideOutcome::Changed);
        }
        let row = match decision {
            Decision::Accept => {
                let row = database::queries::sentinel_learning::end_suggested_change(
                    connection,
                    &found.row,
                    database::types::sentinel::SentinelChangeStatus::Accepted,
                )
                .await?;
                for (fingerprint, until) in snoozes(&found.proposal.change, &row) {
                    snooze_if_waiting(connection, &fingerprint, until).await?;
                }
                row
            },
            Decision::Reject => {
                database::queries::sentinel_learning::end_suggested_change(
                    connection,
                    &found.row,
                    database::types::sentinel::SentinelChangeStatus::Rejected,
                )
                .await?
            },
            Decision::Revert => {
                for (fingerprint, until) in snoozes(&found.proposal.change, &found.row) {
                    database::queries::sentinel_learning::end_snooze(
                        connection,
                        &fingerprint,
                        until,
                    )
                    .await?;
                }
                database::queries::sentinel_learning::revert_change(connection, &found.row).await?
            },
        };
        Ok(DecideOutcome::Decided(Box::new(LearnedChange { row, proposal: found.proposal })))
    })
    .await
}

async fn snooze_if_waiting(
    connection: &mut database::WriteConnection<'_>,
    fingerprint: &database::types::sentinel::SentinelFingerprint,
    until: time::OffsetDateTime,
) -> Result<(), database::Error> {
    database::queries::sentinel::get_finding_for_update(connection, fingerprint).await?;
    if crate::sentinel::suggestions::waiting_for(connection, fingerprint).await?.is_some() {
        drop(crate::sentinel::suggestions::snooze(connection, fingerprint, until).await?);
    }
    Ok(())
}

fn snoozes(
    change: &sentinel::learn::Change,
    row: &database::queries::sentinel_learning::Change,
) -> Vec<(database::types::sentinel::SentinelFingerprint, time::OffsetDateTime)> {
    let sentinel::learn::Change::Snooze { fingerprints, days, .. } = change else {
        return Vec::new();
    };
    let Some(accepted_at) = row.decided_at else { unreachable!("an accepted change has a time") };
    let until = accepted_at + time::Duration::days(i64::from(*days));
    fingerprints
        .iter()
        .map(|fingerprint| (crate::sentinel::db_fingerprint(*fingerprint), until))
        .collect()
}
