const GONE_AFTER: time::Duration = time::Duration::days(1);
const UNCOUNTED_GONE_AFTER: time::Duration = time::Duration::hours(3);

const _: () = assert!(
    UNCOUNTED_GONE_AFTER.whole_minutes()
        >= 3 * crate::sentinel::suggestions::SLOW_SWEEP_EVERY.whole_minutes()
);

type Fingerprint = database::types::sentinel::SentinelFingerprint;

#[derive(Debug, Clone)]
pub struct Loaded {
    pub items: Vec<crate::inbox::item::Item>,
    pub is_cut: bool,
    pub read_at: time::OffsetDateTime,
}

pub(crate) struct Projects(Vec<database::queries::inbox::ProjectName>);

impl Projects {
    pub(crate) async fn load(
        connection: &mut database::ReadConnection<'_>,
    ) -> Result<Self, database::Error> {
        Ok(Self(database::queries::inbox::projects(connection).await?))
    }

    fn of_id(&self, id: database::types::ProjectId) -> Option<String> {
        self.0
            .iter()
            .find(|project| project.id == id)
            .map(|project| project.slug.as_str().to_owned())
    }

    fn of_repo(&self, repo: &str) -> Option<String> {
        let (owner, name) = repo.split_once('/')?;
        self.0
            .iter()
            .find(|project| {
                project.github_owner.as_str().eq_ignore_ascii_case(owner)
                    && project.github_repo.as_str().eq_ignore_ascii_case(name)
            })
            .map(|project| project.slug.as_str().to_owned())
    }

    pub(crate) fn id_of_repo(&self, repo: &str) -> Option<database::types::ProjectId> {
        let slug = self.of_repo(repo)?;
        self.0.iter().find(|project| project.slug.as_str() == slug).map(|project| project.id)
    }

    fn of_subject(&self, subject: &str) -> Option<String> {
        self.0
            .iter()
            .map(|project| project.slug.as_str())
            .find(|slug| *slug == subject)
            .map(str::to_owned)
    }
}

fn goal_of_finding(finding: &sentinel::finding::Finding) -> crate::inbox::item::Goal {
    let delivery =
        ["ci", "runner", "runners", "worker", "workers", "build", "builds", "deploy", "deploys"];
    let performance = ["latency", "slow", "speed", "p95", "p99", "duration"];
    match finding.kind() {
        sentinel::finding::ProbeKind::Crash
        | sentinel::finding::ProbeKind::Mutants
        | sentinel::finding::ProbeKind::Failures
        | sentinel::finding::ProbeKind::Flaky => crate::inbox::item::Goal::Tests,
        sentinel::finding::ProbeKind::Digest => crate::inbox::item::Goal::Reliability,
        sentinel::finding::ProbeKind::Traces => crate::inbox::item::Goal::Performance,
        sentinel::finding::ProbeKind::Metric
        | sentinel::finding::ProbeKind::Logs
        | sentinel::finding::ProbeKind::Alert => {
            if sentinel::grade::is_about(finding, &delivery) {
                crate::inbox::item::Goal::Delivery
            } else if sentinel::grade::is_about(finding, &performance) {
                crate::inbox::item::Goal::Performance
            } else {
                crate::inbox::item::Goal::Reliability
            }
        },
    }
}

const fn counts_missed_sweeps(state: database::types::sentinel::SentinelFindingState) -> bool {
    match state {
        database::types::sentinel::SentinelFindingState::Held
        | database::types::sentinel::SentinelFindingState::Open
        | database::types::sentinel::SentinelFindingState::Quiet => true,
        database::types::sentinel::SentinelFindingState::Muted
        | database::types::sentinel::SentinelFindingState::ClosedCompleted
        | database::types::sentinel::SentinelFindingState::ClosedNotPlanned => false,
    }
}

fn is_finding_now(
    row: &database::queries::sentinel::SentinelFinding,
    finding: &sentinel::finding::Finding,
    now: time::OffsetDateTime,
) -> bool {
    let absent = u32::try_from(*row.absent_sweeps).unwrap_or(u32::MAX);
    let is_recent = counts_missed_sweeps(row.state) || now - row.last_seen <= UNCOUNTED_GONE_AFTER;
    is_recent && sentinel::grade::is_now(finding.evidence(), absent)
}

fn state_of_finding(
    row: &database::queries::sentinel::SentinelFinding,
    is_waiting: bool,
    is_now: bool,
    now: time::OffsetDateTime,
) -> crate::inbox::item::State {
    if row.snoozed_until.is_some_and(|until| until > now) {
        return crate::inbox::item::State::Snoozed;
    }
    if is_waiting {
        return crate::inbox::item::State::Suggested;
    }
    let reason_held = row.hold_reason.as_ref().map(|reason| {
        if sentinel::triage::Hold::says_muted(reason) {
            crate::inbox::item::State::Muted
        } else {
            crate::inbox::item::State::Held
        }
    });
    match row.state {
        database::types::sentinel::SentinelFindingState::Muted => crate::inbox::item::State::Muted,
        database::types::sentinel::SentinelFindingState::ClosedNotPlanned => {
            crate::inbox::item::State::Closed
        },
        database::types::sentinel::SentinelFindingState::ClosedCompleted => {
            reason_held.filter(|_| is_now).unwrap_or(crate::inbox::item::State::Closed)
        },
        database::types::sentinel::SentinelFindingState::Open
        | database::types::sentinel::SentinelFindingState::Quiet => {
            crate::inbox::item::State::Filed
        },
        database::types::sentinel::SentinelFindingState::Held => match reason_held {
            Some(crate::inbox::item::State::Muted) => crate::inbox::item::State::Muted,
            _ if !is_now && now - row.last_seen >= GONE_AFTER => crate::inbox::item::State::Stopped,
            Some(held) => held,
            None if is_now => crate::inbox::item::State::Filing,
            None => crate::inbox::item::State::Stopped,
        },
    }
}

fn note_of_finding(
    row: &database::queries::sentinel::SentinelFinding,
    state: crate::inbox::item::State,
) -> Option<String> {
    let refused = database::types::sentinel::SentinelFindingState::ClosedNotPlanned;
    match state {
        crate::inbox::item::State::Held => row.hold_reason.as_deref().map(str::to_owned),
        crate::inbox::item::State::Muted => {
            row.mute_reason.as_deref().or(row.hold_reason.as_deref()).map(str::to_owned)
        },
        crate::inbox::item::State::Closed if row.state == refused => Some("not planned".to_owned()),
        crate::inbox::item::State::Closed => Some("completed".to_owned()),
        crate::inbox::item::State::GotWorse
        | crate::inbox::item::State::NotFixed
        | crate::inbox::item::State::CheckNow
        | crate::inbox::item::State::CantTell
        | crate::inbox::item::State::Verifying
        | crate::inbox::item::State::Fixed
        | crate::inbox::item::State::ReadyForReview
        | crate::inbox::item::State::Suggested
        | crate::inbox::item::State::Reflect
        | crate::inbox::item::State::Filing
        | crate::inbox::item::State::Filed
        | crate::inbox::item::State::InProgress
        | crate::inbox::item::State::Measuring
        | crate::inbox::item::State::Snoozed
        | crate::inbox::item::State::Stopped
        | crate::inbox::item::State::Resolved
        | crate::inbox::item::State::Dismissed => None,
    }
}

struct Around {
    projects: Projects,
    waiting: std::collections::BTreeMap<Fingerprint, Option<String>>,
    completed: std::collections::BTreeMap<Fingerprint, time::OffsetDateTime>,
    regrades: Vec<database::queries::inbox::Regrade>,
    now: time::OffsetDateTime,
}

fn item_of_finding(
    row: &database::queries::sentinel::SentinelFinding,
    finding: sentinel::finding::Finding,
    around: &Around,
) -> crate::inbox::item::Item {
    let is_now = is_finding_now(row, &finding, around.now);
    let came_back = around
        .completed
        .get(&row.fingerprint)
        .is_some_and(|at| row.last_seen - *at >= sentinel::grade::CAME_BACK_AFTER);
    let ruled =
        sentinel::grade::finding(&finding, sentinel::grade::Course { now: is_now, came_back });
    let waiting = around.waiting.get(&row.fingerprint);
    let state = state_of_finding(row, waiting.is_some(), is_now, around.now);
    let started_at =
        finding.alert().map_or(row.active_since, sentinel::finding::AlertEvidence::starts_at);
    let test_repo = finding.project_repo().map(ToString::to_string);
    let issue_repo = row.issue_repo.as_ref().map(|repo| repo.as_str().to_owned());
    let project = finding
        .project_slug()
        .map(str::to_owned)
        .or_else(|| around.projects.of_repo(&test_repo?))
        .or_else(|| around.projects.of_repo(&issue_repo?))
        .or_else(|| around.projects.of_repo(waiting?.as_ref()?))
        .or_else(|| around.projects.of_subject(row.subject.as_str()));
    let id = database::queries::inbox::Item::Finding(row.fingerprint.clone());
    let choice = crate::inbox::item::Choice::of(&around.regrades, &id);
    let mut item = crate::inbox::item::Item {
        id: crate::inbox::item::ItemId::Finding(row.fingerprint.clone()),
        title: row.title.as_str().to_owned(),
        subject: Some(row.subject.as_str().to_owned()),
        probe: Some(row.probe.as_str().to_owned()),
        project,
        goal: goal_of_finding(&finding),
        state,
        note: note_of_finding(row, state),
        grade: ruled.grade,
        reason: String::new(),
        ruled: ruled.clone(),
        choice,
        weight: 0.0,
        started_at,
        raised_at: row.first_seen,
        changed_at: row.issue_updated_at.unwrap_or(row.last_seen),
        issue_url: row.issue_url.as_deref().map(str::to_owned),
        signal: is_now.then_some(crate::inbox::item::Signal { finding, started_at }),
        repeats: None,
    };
    item.grade_by(ruled);
    item
}

pub(super) async fn finding_items(
    connection: &mut database::ReadConnection<'_>,
    rows: Vec<database::queries::sentinel::SentinelFinding>,
) -> Result<Vec<crate::inbox::item::Item>, database::Error> {
    let fingerprints: Vec<_> = rows.iter().map(|row| row.fingerprint.clone()).collect();
    let around = Around {
        projects: Projects::load(connection).await?,
        waiting: database::queries::inbox::waiting(connection)
            .await?
            .into_iter()
            .map(|row| {
                (
                    row.fingerprint,
                    row.target_repo.map(database::types::sentinel::SentinelRepo::into_string),
                )
            })
            .collect(),
        completed: database::queries::inbox::last_completed(connection, &fingerprints)
            .await?
            .into_iter()
            .map(|row| (row.fingerprint, row.happened_at))
            .collect(),
        regrades: database::queries::inbox::last_regrades(
            connection,
            database::queries::inbox::Kind::Finding,
        )
        .await?,
        now: connection.now().get(),
    };
    let checked =
        crate::fixes::view::Checked::load(connection, database::queries::inbox::Kind::Finding)
            .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| match crate::sentinel::reconstruct_finding(&row) {
            Ok(finding) => {
                let mut item = item_of_finding(&row, finding, &around);
                let id = database::queries::inbox::Item::Finding(row.fingerprint.clone());
                checked.apply(&mut item, &id, row.last_seen);
                Some(item)
            },
            Err(error) => {
                let fingerprint = row.fingerprint.as_str();
                tracing::error!(fingerprint, %error, "the inbox can't show a stored finding");
                None
            },
        })
        .collect())
}

pub(super) async fn findings(
    connection: &mut database::ReadConnection<'_>,
) -> Result<Loaded, database::Error> {
    let mut rows = Vec::new();
    let mut is_cut = false;
    for part in database::queries::inbox::Part::ALL {
        let page = database::queries::inbox::findings(connection, part).await?;
        is_cut |= page.more_after().is_some();
        rows.extend(page.into_rows());
    }
    let read_at = connection.now().get();
    Ok(Loaded { items: finding_items(connection, rows).await?, is_cut, read_at })
}

#[must_use]
pub(super) fn repeated_finding(fingerprint: &str) -> Option<Fingerprint> {
    ["logs:sentinel:", "metrics:sentinel:", "traces:sentinel:"]
        .into_iter()
        .find_map(|prefix| fingerprint.strip_prefix(prefix))
        .and_then(|rest| rest.parse().ok())
}

fn grade_insight(
    insight: &database::queries::insights::Insight,
    came_back: bool,
) -> sentinel::grade::Graded {
    let high = |reason: &str| sentinel::grade::Graded::new(sentinel::grade::Grade::High, reason);
    let medium =
        |reason: &str| sentinel::grade::Graded::new(sentinel::grade::Grade::Medium, reason);
    let Some(fingerprint) =
        insight.fingerprint.as_ref().map(database::types::insights::InsightFingerprint::as_str)
    else {
        return medium("Someone wrote it down to fix it.");
    };
    let is_one_of =
        |prefixes: &[&str]| prefixes.iter().any(|prefix| fingerprint.starts_with(prefix));
    if is_one_of(&["fuzz:crash:"]) {
        high("Fuzzing found an input that crashes the code.")
    } else if came_back {
        high("It was fixed and came back.")
    } else if repeated_finding(fingerprint).is_some() {
        medium("Sentinel found it, and doesn't see it now.")
    } else if is_one_of(&["metrics:flaky-check"]) {
        medium("A check passes and fails on the same code.")
    } else if is_one_of(&["fuzz:crash-rate", "fuzz:exec-rate", "fuzz:no-work"]) {
        medium("Fuzzing finds less than it could.")
    } else if fingerprint.starts_with("metrics:queue-wait") {
        medium("CI jobs wait long for a worker.")
    } else if is_one_of(&["traces:anomaly:"]) {
        medium("Requests are slower or fail more often than before.")
    } else {
        sentinel::grade::Graded::new(
            sentinel::grade::Grade::Low,
            "It's an improvement, and nothing is broken.",
        )
    }
}

fn goal_of_insight(insight: &database::queries::insights::Insight) -> crate::inbox::item::Goal {
    let about_flakes = insight
        .fingerprint
        .as_ref()
        .is_some_and(|found| found.as_str().starts_with("metrics:flaky-check"));
    let repeats = insight
        .fingerprint
        .as_ref()
        .is_some_and(|found| repeated_finding(found.as_str()).is_some());
    match insight.signal_kind {
        database::types::insights::InsightSignalKind::Fuzz
        | database::types::insights::InsightSignalKind::Mutation => crate::inbox::item::Goal::Tests,
        _ if about_flakes => crate::inbox::item::Goal::Tests,
        database::types::insights::InsightSignalKind::Traces => {
            crate::inbox::item::Goal::Performance
        },
        database::types::insights::InsightSignalKind::Logs => crate::inbox::item::Goal::Reliability,
        database::types::insights::InsightSignalKind::Metrics if repeats => {
            crate::inbox::item::Goal::Reliability
        },
        database::types::insights::InsightSignalKind::Metrics
        | database::types::insights::InsightSignalKind::Ci => crate::inbox::item::Goal::Delivery,
    }
}

fn state_of_insight(
    insight: &database::queries::insights::Insight,
) -> (crate::inbox::item::State, Option<String>) {
    let resolved = insight.resolution.as_ref().map(|resolution| resolution.reason.to_string());
    match &insight.lifecycle {
        database::types::insights::InsightLifecycle::Dismissed { .. } => {
            (crate::inbox::item::State::Dismissed, None)
        },
        database::types::insights::InsightLifecycle::Improved { .. } => {
            (crate::inbox::item::State::Resolved, Some("the metric improved".to_owned()))
        },
        database::types::insights::InsightLifecycle::NoChange { .. } => {
            (crate::inbox::item::State::Resolved, Some("the metric didn't change".to_owned()))
        },
        database::types::insights::InsightLifecycle::Worse { .. } => {
            (crate::inbox::item::State::Resolved, Some("the metric got worse".to_owned()))
        },
        database::types::insights::InsightLifecycle::Open { .. }
        | database::types::insights::InsightLifecycle::Tracking { .. }
            if resolved.is_some() =>
        {
            (crate::inbox::item::State::Resolved, resolved)
        },
        database::types::insights::InsightLifecycle::Open { github_issue_number: None } => {
            (crate::inbox::item::State::Suggested, None)
        },
        database::types::insights::InsightLifecycle::Open { github_issue_number: Some(_) } => {
            (crate::inbox::item::State::Filed, None)
        },
        database::types::insights::InsightLifecycle::Tracking { .. } => {
            (crate::inbox::item::State::Measuring, None)
        },
    }
}

pub(super) async fn insight_items(
    connection: &mut database::ReadConnection<'_>,
    insights: Vec<database::queries::insights::Insight>,
) -> Result<Vec<crate::inbox::item::Item>, database::Error> {
    let previous: Vec<_> =
        insights.iter().filter_map(|insight| insight.previous_insight_id).collect();
    let improved = database::queries::inbox::improved_insights(connection, &previous).await?;
    let projects = Projects::load(connection).await?;
    let kind = database::queries::inbox::Kind::Insight;
    let regrades = database::queries::inbox::last_regrades(connection, kind).await?;
    let checked = crate::fixes::view::Checked::load(connection, kind).await?;
    Ok(insights
        .into_iter()
        .map(|insight| {
            let came_back = insight.previous_insight_id.is_some_and(|id| improved.contains(&id));
            let ruled = grade_insight(&insight, came_back);
            let (state, note) = state_of_insight(&insight);
            let id = database::queries::inbox::Item::Insight(insight.id);
            let choice = crate::inbox::item::Choice::of(&regrades, &id);
            let project = projects.of_id(insight.project_id);
            let issue_url = insight.lifecycle.github_issue_number().and_then(|number| {
                let found = projects.0.iter().find(|found| found.id == insight.project_id)?;
                let (owner, repo) = (found.github_owner.as_str(), found.github_repo.as_str());
                Some(format!("https://github.com/{owner}/{repo}/issues/{}", *number))
            });
            let mut item = crate::inbox::item::Item {
                id: crate::inbox::item::ItemId::Insight(insight.id),
                title: insight.title.as_str().to_owned(),
                subject: None,
                probe: None,
                project,
                goal: goal_of_insight(&insight),
                state,
                note,
                grade: ruled.grade,
                reason: String::new(),
                ruled: ruled.clone(),
                choice,
                weight: insight.rank_score.get(),
                started_at: insight.created_at,
                raised_at: insight.created_at,
                changed_at: insight.updated_at,
                issue_url,
                signal: None,
                repeats: insight
                    .fingerprint
                    .as_ref()
                    .and_then(|fingerprint| repeated_finding(fingerprint.as_str())),
            };
            item.grade_by(ruled);
            checked.apply(&mut item, &id, insight.created_at);
            item
        })
        .collect())
}

pub(super) async fn insights(
    connection: &mut database::ReadConnection<'_>,
) -> Result<Loaded, database::Error> {
    let mut rows = Vec::new();
    let mut is_cut = false;
    for part in database::queries::inbox::Part::ALL {
        let page = database::queries::insights::list_for_inbox(connection, part).await?;
        is_cut |= page.more_after().is_some();
        rows.extend(page.into_rows());
    }
    let read_at = connection.now().get();
    Ok(Loaded { items: insight_items(connection, rows).await?, is_cut, read_at })
}

const fn state_of_suggestion(
    state: database::types::loops::SuggestionState,
) -> crate::inbox::item::State {
    match state {
        database::types::loops::SuggestionState::New => crate::inbox::item::State::Suggested,
        database::types::loops::SuggestionState::Started => crate::inbox::item::State::Filed,
        database::types::loops::SuggestionState::InProgress => {
            crate::inbox::item::State::InProgress
        },
        database::types::loops::SuggestionState::ReadyForReview => {
            crate::inbox::item::State::ReadyForReview
        },
        database::types::loops::SuggestionState::Merged
        | database::types::loops::SuggestionState::Closed => crate::inbox::item::State::Reflect,
        database::types::loops::SuggestionState::Reflected => crate::inbox::item::State::Resolved,
        database::types::loops::SuggestionState::Dismissed => crate::inbox::item::State::Dismissed,
    }
}

const fn note_of_suggestion(
    suggestion: &database::queries::suggestions::Suggestion,
) -> Option<&'static str> {
    match suggestion.state {
        database::types::loops::SuggestionState::Merged => Some("its pull request was merged"),
        database::types::loops::SuggestionState::Closed => Some("its issue was closed"),
        database::types::loops::SuggestionState::Reflected => match suggestion.outcome {
            Some(database::types::loops::SuggestionOutcome::Worked) => Some("it worked"),
            Some(database::types::loops::SuggestionOutcome::DidNotWork) => Some("it didn't work"),
            Some(database::types::loops::SuggestionOutcome::Unclear) => {
                Some("the outcome is unclear")
            },
            None => None,
        },
        database::types::loops::SuggestionState::New
        | database::types::loops::SuggestionState::Started
        | database::types::loops::SuggestionState::InProgress
        | database::types::loops::SuggestionState::ReadyForReview
        | database::types::loops::SuggestionState::Dismissed => None,
    }
}

fn grade_suggestion(
    impact: database::types::loops::SuggestionLevel,
    is_measured: bool,
) -> sentinel::grade::Graded {
    if impact == database::types::loops::SuggestionLevel::High && is_measured {
        sentinel::grade::Graded::new(
            sentinel::grade::Grade::Medium,
            "It claims a high impact and cites data that garimpo checked.",
        )
    } else {
        sentinel::grade::Graded::new(
            sentinel::grade::Grade::Low,
            "It's an improvement that a loop suggests.",
        )
    }
}

pub(super) async fn suggestion_items(
    connection: &mut database::ReadConnection<'_>,
    rows: Vec<database::queries::suggestions::Listed>,
) -> Result<Vec<crate::inbox::item::Item>, database::Error> {
    let ids: Vec<_> = rows.iter().map(|row| row.suggestion.id).collect();
    let measured = database::queries::inbox::measured_suggestions(connection, &ids).await?;
    let kind = database::queries::inbox::Kind::Suggestion;
    let regrades = database::queries::inbox::last_regrades(connection, kind).await?;
    let checked = crate::fixes::view::Checked::load(connection, kind).await?;
    Ok(rows
        .into_iter()
        .map(|listed| {
            let suggestion = &listed.suggestion;
            let ruled = grade_suggestion(suggestion.impact, measured.contains(&suggestion.id));
            let id = database::queries::inbox::Item::Suggestion(suggestion.id);
            let choice = crate::inbox::item::Choice::of(&regrades, &id);
            let weight = match suggestion.impact {
                database::types::loops::SuggestionLevel::Low => 0.0,
                database::types::loops::SuggestionLevel::Medium => 1.0,
                database::types::loops::SuggestionLevel::High => 2.0,
            };
            let mut item = crate::inbox::item::Item {
                id: crate::inbox::item::ItemId::Suggestion(suggestion.public_id),
                title: suggestion.title.as_str().to_owned(),
                subject: None,
                probe: None,
                project: Some(listed.project_slug.as_str().to_owned()),
                goal: crate::inbox::item::Goal::Loop {
                    name: listed.loop_name.as_str().to_owned(),
                    public_id: listed.loop_public_id,
                },
                state: state_of_suggestion(suggestion.state),
                note: note_of_suggestion(suggestion).map(str::to_owned),
                grade: ruled.grade,
                reason: String::new(),
                ruled: ruled.clone(),
                choice,
                weight,
                started_at: suggestion.created_at,
                raised_at: suggestion.created_at,
                changed_at: suggestion.state_changed_at,
                issue_url: suggestion
                    .issue_url
                    .clone()
                    .map(database::types::loops::GithubIssueUrl::into_string),
                signal: None,
                repeats: None,
            };
            item.grade_by(ruled);
            let answered_at =
                suggestion.outcome.map_or(suggestion.created_at, |_| suggestion.state_changed_at);
            checked.apply(&mut item, &id, answered_at);
            item
        })
        .collect())
}

pub(super) async fn suggestions(
    connection: &mut database::ReadConnection<'_>,
) -> Result<Loaded, database::Error> {
    let mut rows = Vec::new();
    let mut is_cut = false;
    for part in database::queries::inbox::Part::ALL {
        let states: Vec<_> = database::types::loops::SuggestionState::ALL
            .iter()
            .copied()
            .filter(|state| {
                let is_done = state_of_suggestion(*state).tray() == crate::inbox::item::Tray::Done;
                is_done == (part == database::queries::inbox::Part::Finished)
            })
            .collect();
        let page =
            database::queries::suggestions::list_in(connection, &states, part.rows_max()).await?;
        is_cut |= page.more_after().is_some();
        rows.extend(page.into_rows());
    }
    let read_at = connection.now().get();
    Ok(Loaded { items: suggestion_items(connection, rows).await?, is_cut, read_at })
}
