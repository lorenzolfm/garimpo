const COMEBACKS_WINDOW: time::Duration = time::Duration::days(7);
const COMEBACKS_TO_STAY: std::num::NonZeroU16 = std::num::NonZeroU16::new(2).unwrap();
const COMES_BACK_NOTE: &str = "it stopped for now, but it keeps coming back";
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

#[derive(Debug, Clone)]
pub(super) struct ActNowLoaded {
    pub items: Vec<crate::inbox::item::Item>,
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

type Issue = (database::types::ProjectId, database::types::PositiveInteger);

struct Closing(std::collections::BTreeMap<Issue, database::types::PositiveInteger>);

impl Closing {
    async fn load(
        connection: &mut database::ReadConnection<'_>,
        issues: impl Iterator<Item = database::types::PositiveInteger>,
    ) -> Result<Self, database::Error> {
        let numbers: Vec<_> = issues.collect();
        if numbers.is_empty() {
            return Ok(Self(std::collections::BTreeMap::new()));
        }
        let found = database::queries::inbox::last_pull_requests(connection, &numbers).await?;
        let found =
            found.into_iter().map(|pull| ((pull.project_id, pull.issue_number), pull.number));
        Ok(Self(found.collect()))
    }

    fn of(&self, issue: Option<Issue>) -> Option<database::types::PositiveInteger> {
        self.0.get(&issue?).copied()
    }
}

fn pull_request_url(
    repository: Option<String>,
    number: Option<database::types::PositiveInteger>,
) -> Option<String> {
    Some(format!("https://github.com/{}/pull/{}", repository?, *number?))
}

fn issue_number(
    row: &database::queries::sentinel::SentinelFinding,
) -> Option<database::types::PositiveInteger> {
    i32::try_from(*row.issue_number?).ok()?.try_into().ok()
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

fn comebacks_of(
    row: &database::queries::sentinel::SentinelFinding,
    now: time::OffsetDateTime,
) -> u32 {
    row.times_it_came_back_since(now - COMEBACKS_WINDOW)
}

fn is_finding_now(
    row: &database::queries::sentinel::SentinelFinding,
    finding: &sentinel::finding::Finding,
    now: time::OffsetDateTime,
) -> bool {
    let absent = u32::try_from(*row.absent_sweeps).unwrap_or(u32::MAX);
    let is_recent = row.state.counts_missed_sweeps() || now - row.last_seen <= UNCOUNTED_GONE_AFTER;
    !row.stopped && is_recent && sentinel::grade::is_now(finding.evidence(), absent)
}

fn is_over(finding: &sentinel::finding::Finding) -> bool {
    sentinel::restarts::of(finding).is_some_and(sentinel::restarts::Restarts::is_from_machines)
}

fn state_of_finding(
    row: &database::queries::sentinel::SentinelFinding,
    finding: &sentinel::finding::Finding,
    is_waiting: bool,
    course: sentinel::grade::Course,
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
    let undecided = match reason_held {
        Some(crate::inbox::item::State::Muted) => Some(crate::inbox::item::State::Muted),
        _ if row.stopped
            && !is_over(finding)
            && comebacks_of(row, now) >= u32::from(COMEBACKS_TO_STAY.get()) =>
        {
            Some(crate::inbox::item::State::Held)
        },
        _ if row.stopped => Some(crate::inbox::item::State::Stopped),
        held => held,
    };
    match row.state {
        database::types::sentinel::SentinelFindingState::Muted => crate::inbox::item::State::Muted,
        database::types::sentinel::SentinelFindingState::ClosedNotPlanned => {
            crate::inbox::item::State::Closed
        },
        database::types::sentinel::SentinelFindingState::ClosedCompleted => {
            let is_back = course.now || course.came_back;
            undecided.filter(|_| is_back).unwrap_or(crate::inbox::item::State::Closed)
        },
        database::types::sentinel::SentinelFindingState::Open
        | database::types::sentinel::SentinelFindingState::Quiet => {
            crate::inbox::item::State::Filed
        },
        database::types::sentinel::SentinelFindingState::Held => undecided.unwrap_or({
            if course.now {
                crate::inbox::item::State::Filing
            } else {
                crate::inbox::item::State::Stopped
            }
        }),
    }
}

fn note_of_finding(
    row: &database::queries::sentinel::SentinelFinding,
    state: crate::inbox::item::State,
) -> Option<String> {
    let refused = database::types::sentinel::SentinelFindingState::ClosedNotPlanned;
    match state {
        crate::inbox::item::State::Held if row.stopped => Some(COMES_BACK_NOTE.to_owned()),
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

enum FindingMode {
    Full { projects: Projects, closing: Closing },
    Lean,
}

struct Around {
    mode: FindingMode,
    waiting: std::collections::BTreeMap<Fingerprint, Option<String>>,
    pasts: crate::inbox::past::Pasts,
    now: time::OffsetDateTime,
}

fn item_of_finding(
    row: &database::queries::sentinel::SentinelFinding,
    finding: sentinel::finding::Finding,
    around: &Around,
) -> crate::inbox::item::Item {
    let is_now = is_finding_now(row, &finding, around.now);
    let past = around.pasts.of(&row.fingerprint);
    let is_digest = finding.kind() == sentinel::finding::ProbeKind::Digest;
    let came_back = !is_digest && past.came_back(row.last_seen);
    let course = sentinel::grade::Course { now: is_now, came_back };
    let ruled = sentinel::grade::finding(&finding, course);
    let waiting = around.waiting.get(&row.fingerprint);
    let state = state_of_finding(row, &finding, waiting.is_some(), course, around.now);
    let started_at =
        finding.alert().map_or(row.active_since, sentinel::finding::AlertEvidence::starts_at);
    let id = database::queries::inbox::Item::Finding(row.fingerprint.clone());
    let (title, project, issue_url, pull_request_url, fix) = match &around.mode {
        FindingMode::Full { projects, closing } => {
            let test_repo = finding.project_repo().map(ToString::to_string);
            let issue_repo = row.issue_repo.as_ref().map(|repo| repo.as_str().to_owned());
            let project = finding
                .project_slug()
                .map(str::to_owned)
                .or_else(|| projects.of_repo(&test_repo?))
                .or_else(|| projects.of_repo(issue_repo.as_deref()?))
                .or_else(|| projects.of_repo(waiting?.as_ref()?))
                .or_else(|| projects.of_subject(row.subject.as_str()));
            let issue = issue_repo
                .as_deref()
                .and_then(|repo| projects.id_of_repo(repo))
                .zip(issue_number(row));
            let pull_request = around.pasts.checked.pull_request(&id).or_else(|| closing.of(issue));
            (
                finding.title().to_owned(),
                project,
                row.issue_url.as_deref().map(str::to_owned),
                pull_request_url(issue_repo, pull_request),
                sentinel::solution::recommended(&finding),
            )
        },
        FindingMode::Lean => (String::new(), None, None, None, None),
    };
    let mut item = crate::inbox::item::Item {
        id: crate::inbox::item::ItemId::Finding(row.fingerprint.clone()),
        title,
        subject: Some(row.subject.as_str().to_owned()),
        probe: Some(row.probe.as_str().to_owned()),
        project,
        goal: goal_of_finding(&finding),
        state,
        note: note_of_finding(row, state),
        grade: ruled.grade,
        reason: String::new(),
        ruled: ruled.clone(),
        choice: past.choice,
        weight: 0.0,
        started_at,
        raised_at: row.first_seen,
        changed_at: row.issue_updated_at.unwrap_or(row.last_seen),
        stopped_at: row.stopped.then_some(row.last_seen),
        comebacks: comebacks_of(row, around.now),
        issue_url,
        pull_request_url,
        repeats: None,
        fix,
        signal: Some(crate::inbox::item::Signal {
            finding,
            started_at,
            active_since: row.active_since,
            is_now,
            filed_in: row
                .issue_repo
                .as_ref()
                .and_then(|repo| sentinel::config::Repo::parse(repo.as_str()).ok()),
        }),
    };
    item.grade_by(ruled);
    around.pasts.checked.apply(&mut item, &id, row.last_seen);
    item
}

async fn build_finding_items(
    connection: &mut database::ReadConnection<'_>,
    rows: Vec<database::queries::sentinel::SentinelFinding>,
    mode: FindingMode,
    checked: crate::fixes::view::Checked,
) -> Result<Vec<crate::inbox::item::Item>, database::Error> {
    let fingerprints: Vec<_> = rows.iter().map(|row| row.fingerprint.clone()).collect();
    let around = Around {
        mode,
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
        pasts: crate::inbox::past::Pasts::load_with_checked(connection, &fingerprints, checked)
            .await?,
        now: connection.now().get(),
    };
    Ok(rows
        .into_iter()
        .filter_map(|row| match crate::sentinel::reconstruct_finding(&row) {
            Ok(finding) => Some(item_of_finding(&row, finding, &around)),
            Err(error) => {
                let fingerprint = row.fingerprint.as_str();
                tracing::error!(fingerprint, %error, "the inbox can't show a stored finding");
                None
            },
        })
        .collect())
}

pub(super) async fn finding_items(
    connection: &mut database::ReadConnection<'_>,
    rows: Vec<database::queries::sentinel::SentinelFinding>,
) -> Result<Vec<crate::inbox::item::Item>, database::Error> {
    let mode = FindingMode::Full {
        projects: Projects::load(connection).await?,
        closing: Closing::load(connection, rows.iter().filter_map(issue_number)).await?,
    };
    let checked =
        crate::fixes::view::Checked::load(connection, database::queries::inbox::Kind::Finding)
            .await?;
    build_finding_items(connection, rows, mode, checked).await
}

pub(super) async fn findings_for_act_now(
    connection: &mut database::ReadConnection<'_>,
) -> Result<ActNowLoaded, database::Error> {
    let checked =
        crate::fixes::view::Checked::load(connection, database::queries::inbox::Kind::Finding)
            .await?;
    let watched: Vec<_> = checked
        .active_items()
        .map(|item| match item {
            database::queries::inbox::Item::Finding(fingerprint) => fingerprint.clone(),
            database::queries::inbox::Item::Insight(_)
            | database::queries::inbox::Item::Suggestion(_) => {
                unreachable!("Checked::load(Kind::Finding) only returns findings")
            },
        })
        .collect();
    let comebacks_since = connection.now().get() - COMEBACKS_WINDOW;
    let page = database::queries::inbox::findings_for_act_now(
        connection,
        &watched,
        COMEBACKS_TO_STAY,
        comebacks_since,
    )
    .await?;
    let rows = page.into_rows();
    let items = if rows.is_empty() {
        Vec::new()
    } else {
        build_finding_items(connection, rows, FindingMode::Lean, checked).await?
    };
    Ok(ActNowLoaded { items })
}

pub(super) async fn finding_items_for_act_now_by_fingerprints(
    connection: &mut database::ReadConnection<'_>,
    fingerprints: &[Fingerprint],
) -> Result<Vec<crate::inbox::item::Item>, database::Error> {
    let rows = database::queries::inbox::findings_by_fingerprints(connection, fingerprints).await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let checked =
        crate::fixes::view::Checked::load(connection, database::queries::inbox::Kind::Finding)
            .await?;
    build_finding_items(connection, rows, FindingMode::Lean, checked).await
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

pub(super) async fn findings_for_summary(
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
    let items = if rows.is_empty() {
        Vec::new()
    } else {
        let checked =
            crate::fixes::view::Checked::load(connection, database::queries::inbox::Kind::Finding)
                .await?;
        build_finding_items(connection, rows, FindingMode::Lean, checked).await?
    };
    Ok(Loaded { items, is_cut, read_at })
}

fn grade_insight(
    insight: &database::queries::insights::Insight,
    came_back: bool,
) -> sentinel::grade::Graded {
    let high = |reason: &str| sentinel::grade::Graded::new(sentinel::grade::Grade::High, reason);
    let medium =
        |reason: &str| sentinel::grade::Graded::new(sentinel::grade::Grade::Medium, reason);
    let Some(found) = insight.fingerprint.as_ref() else {
        return medium("Someone looked at this and wrote it down to fix it.");
    };
    let fingerprint = found.as_str();
    let is_one_of =
        |prefixes: &[&str]| prefixes.iter().any(|prefix| fingerprint.starts_with(prefix));
    if is_one_of(&["fuzz:crash:"]) {
        high("Fuzzing found an input that crashes the code, and real input can look the same.")
    } else if came_back {
        high("It was fixed once and came back.")
    } else if found.copied_finding().is_some() {
        medium("Sentinel saw it in a running service, and its finding is gone.")
    } else if is_one_of(&["metrics:flaky-check"]) {
        medium("This check passes and fails on the same code, so nobody can trust a red result.")
    } else if is_one_of(&["fuzz:crash-rate"]) {
        medium("The fuzz target crashes so often that its runs test little else.")
    } else if is_one_of(&["fuzz:no-work"]) {
        medium("These fuzz runs end before they test anything.")
    } else if is_one_of(&["fuzz:exec-rate", "fuzz:slower"]) {
        medium("Fuzzing tries fewer inputs than before, so it finds problems later.")
    } else if fingerprint.starts_with("metrics:queue-wait") {
        medium("CI jobs wait long for a worker, and each pull request waits with them.")
    } else if is_one_of(&["traces:anomaly:"]) {
        medium("People wait long for these requests, or get an error.")
    } else {
        let reason = if is_one_of(&["mutation:"]) {
            "The tests have a gap here, and nothing is broken."
        } else if is_one_of(&["fuzz:stuck", "fuzz:stagnant-corpus"]) {
            "The fuzz targets still work, and only find nothing new."
        } else if is_one_of(&[
            "metrics:slowest-check",
            "metrics:shared-derivation",
            "metrics:cargo-cache-miss",
        ]) {
            "CI works, and only takes longer than it has to."
        } else {
            "It's an improvement, and nothing is broken."
        };
        sentinel::grade::Graded::new(sentinel::grade::Grade::Low, reason)
    }
}

fn goal_of_insight(insight: &database::queries::insights::Insight) -> crate::inbox::item::Goal {
    let about_flakes = insight
        .fingerprint
        .as_ref()
        .is_some_and(|found| found.as_str().starts_with("metrics:flaky-check"));
    let repeats = insight.is_copy();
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
            match &insight.expiry_reason {
                Some(reason) => (crate::inbox::item::State::Stopped, Some(reason.to_string())),
                None => (crate::inbox::item::State::Dismissed, None),
            }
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

#[derive(Clone, Copy)]
enum InsightMode<'a> {
    Full { projects: &'a Projects, closing: &'a Closing },
    Lean,
}

fn item_of_insight(
    insight: &database::queries::insights::Insight,
    improved: &[database::types::InsightId],
    regrades: &[database::queries::inbox::Regrade],
    checked: &crate::fixes::view::Checked,
    mode: InsightMode<'_>,
) -> crate::inbox::item::Item {
    let came_back = insight.previous_insight_id.is_some_and(|id| improved.contains(&id));
    let ruled = grade_insight(insight, came_back);
    let (state, note) = state_of_insight(insight);
    let id = database::queries::inbox::Item::Insight(insight.id);
    let choice = crate::inbox::item::choice_in(regrades, &id);
    let issue_number = insight.lifecycle.github_issue_number();
    let (title, project, issue_url, pull_request_url, fix) = match mode {
        InsightMode::Full { projects, closing } => {
            let project = projects.of_id(insight.project_id);
            let repository =
                projects.0.iter().find(|found| found.id == insight.project_id).map(|found| {
                    format!("{}/{}", found.github_owner.as_str(), found.github_repo.as_str())
                });
            let issue_url = repository
                .as_ref()
                .zip(issue_number)
                .map(|(repo, number)| format!("https://github.com/{repo}/issues/{}", *number));
            let issue = issue_number.map(|number| (insight.project_id, number));
            let pull_request = checked.pull_request(&id).or_else(|| closing.of(issue));
            (
                crate::insights::wording::title(project.as_deref().unwrap_or_default(), insight),
                project,
                issue_url,
                pull_request_url(repository, pull_request),
                crate::insights::recommended_option(insight)
                    .map(|(_, option)| option.title().to_owned()),
            )
        },
        InsightMode::Lean => (String::new(), None, issue_number.map(|_| String::new()), None, None),
    };
    let mut item = crate::inbox::item::Item {
        id: crate::inbox::item::ItemId::Insight(insight.id),
        title,
        subject: None,
        probe: None,
        project,
        goal: goal_of_insight(insight),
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
        stopped_at: None,
        comebacks: 0,
        issue_url,
        pull_request_url,
        signal: None,
        repeats: insight
            .fingerprint
            .as_ref()
            .and_then(database::types::insights::InsightFingerprint::copied_finding),
        fix,
    };
    item.grade_by(ruled);
    checked.apply(&mut item, &id, insight.created_at);
    item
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
    let issues = insights.iter().filter_map(|insight| insight.lifecycle.github_issue_number());
    let closing = Closing::load(connection, issues).await?;
    let mode = InsightMode::Full { projects: &projects, closing: &closing };
    Ok(insights
        .iter()
        .map(|insight| item_of_insight(insight, &improved, &regrades, &checked, mode))
        .collect())
}

pub(super) async fn copies_of(
    connection: &mut database::ReadConnection<'_>,
    fingerprints: &[Fingerprint],
) -> Result<Vec<crate::inbox::item::Item>, database::Error> {
    let copies = database::queries::insights::shown_copies_of(connection, fingerprints).await?;
    insight_items(connection, copies).await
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

async fn build_lean_insight_items(
    connection: &mut database::ReadConnection<'_>,
    insights: &[database::queries::insights::Insight],
    checked: &crate::fixes::view::Checked,
) -> Result<Vec<crate::inbox::item::Item>, database::Error> {
    let previous: Vec<_> =
        insights.iter().filter_map(|insight| insight.previous_insight_id).collect();
    let improved = if previous.is_empty() {
        Vec::new()
    } else {
        database::queries::inbox::improved_insights(connection, &previous).await?
    };
    let regrades = database::queries::inbox::last_regrades(
        connection,
        database::queries::inbox::Kind::Insight,
    )
    .await?;
    Ok(insights
        .iter()
        .map(|insight| item_of_insight(insight, &improved, &regrades, checked, InsightMode::Lean))
        .collect())
}

pub(super) async fn insights_for_summary(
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
    let items = if rows.is_empty() {
        Vec::new()
    } else {
        let checked =
            crate::fixes::view::Checked::load(connection, database::queries::inbox::Kind::Insight)
                .await?;
        build_lean_insight_items(connection, &rows, &checked).await?
    };
    Ok(Loaded { items, is_cut, read_at })
}

pub(super) async fn insights_for_act_now(
    connection: &mut database::ReadConnection<'_>,
) -> Result<ActNowLoaded, database::Error> {
    let kind = database::queries::inbox::Kind::Insight;
    let checked = crate::fixes::view::Checked::load(connection, kind).await?;
    let watched: Vec<_> = checked
        .active_items()
        .map(|item| match item {
            database::queries::inbox::Item::Insight(id) => *id,
            database::queries::inbox::Item::Finding(_)
            | database::queries::inbox::Item::Suggestion(_) => {
                unreachable!("Checked::load(Kind::Insight) only returns insights")
            },
        })
        .collect();
    let page = database::queries::insights::list_for_act_now(connection, &watched).await?;
    let insights = page.into_rows();
    let items = if insights.is_empty() {
        Vec::new()
    } else {
        build_lean_insight_items(connection, &insights, &checked).await?
    };
    Ok(ActNowLoaded { items })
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

#[derive(Clone, Copy)]
enum SuggestionMode<'a> {
    Full(&'a database::queries::suggestions::Listed),
    Lean,
}

fn item_of_suggestion(
    suggestion: &database::queries::suggestions::Suggestion,
    measured: &[database::types::SuggestionId],
    regrades: &[database::queries::inbox::Regrade],
    checked: &crate::fixes::view::Checked,
    mode: SuggestionMode<'_>,
) -> crate::inbox::item::Item {
    let ruled = grade_suggestion(suggestion.impact, measured.contains(&suggestion.id));
    let id = database::queries::inbox::Item::Suggestion(suggestion.id);
    let choice = crate::inbox::item::choice_in(regrades, &id);
    let weight = match suggestion.impact {
        database::types::loops::SuggestionLevel::Low => 0.0,
        database::types::loops::SuggestionLevel::Medium => 1.0,
        database::types::loops::SuggestionLevel::High => 2.0,
    };
    let (title, project, goal, note, issue_url, pull_request_url) = match mode {
        SuggestionMode::Full(listed) => (
            suggestion.title.as_str().to_owned(),
            Some(listed.project_slug.as_str().to_owned()),
            crate::inbox::item::Goal::Loop {
                name: listed.loop_name.as_str().to_owned(),
                public_id: listed.loop_public_id,
            },
            note_of_suggestion(suggestion).map(str::to_owned),
            suggestion.issue_url.clone().map(database::types::loops::GithubIssueUrl::into_string),
            pull_request_url(
                Some(format!("{}/{}", listed.github_owner.as_str(), listed.github_repo.as_str())),
                checked.pull_request(&id).or(suggestion.pull_request_number),
            ),
        ),
        SuggestionMode::Lean => {
            (String::new(), None, crate::inbox::item::Goal::Reliability, None, None, None)
        },
    };
    let mut item = crate::inbox::item::Item {
        id: crate::inbox::item::ItemId::Suggestion(suggestion.public_id),
        title,
        subject: None,
        probe: None,
        project,
        goal,
        state: state_of_suggestion(suggestion.state),
        note,
        grade: ruled.grade,
        reason: String::new(),
        ruled: ruled.clone(),
        choice,
        weight,
        started_at: suggestion.created_at,
        raised_at: suggestion.created_at,
        changed_at: suggestion.state_changed_at,
        stopped_at: None,
        comebacks: 0,
        issue_url,
        pull_request_url,
        signal: None,
        repeats: None,
        fix: None,
    };
    item.grade_by(ruled);
    let answered_at =
        suggestion.outcome.map_or(suggestion.created_at, |_| suggestion.state_changed_at);
    checked.apply(&mut item, &id, answered_at);
    item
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
        .iter()
        .map(|listed| {
            item_of_suggestion(
                &listed.suggestion,
                &measured,
                &regrades,
                &checked,
                SuggestionMode::Full(listed),
            )
        })
        .collect())
}

fn suggestion_states(
    part: database::queries::inbox::Part,
) -> Vec<database::types::loops::SuggestionState> {
    database::types::loops::SuggestionState::ALL
        .iter()
        .copied()
        .filter(|state| {
            let is_done = state_of_suggestion(*state).tray() == crate::inbox::item::Tray::Done;
            is_done == (part == database::queries::inbox::Part::Finished)
        })
        .collect()
}

async fn build_lean_suggestion_items(
    connection: &mut database::ReadConnection<'_>,
    rows: &[database::queries::suggestions::Suggestion],
    checked: &crate::fixes::view::Checked,
) -> Result<Vec<crate::inbox::item::Item>, database::Error> {
    let high_ids: Vec<_> = rows
        .iter()
        .filter(|suggestion| suggestion.impact == database::types::loops::SuggestionLevel::High)
        .map(|suggestion| suggestion.id)
        .collect();
    let measured = if high_ids.is_empty() {
        Vec::new()
    } else {
        database::queries::inbox::measured_suggestions(connection, &high_ids).await?
    };
    let regrades = database::queries::inbox::last_regrades(
        connection,
        database::queries::inbox::Kind::Suggestion,
    )
    .await?;
    Ok(rows
        .iter()
        .map(|suggestion| {
            item_of_suggestion(suggestion, &measured, &regrades, checked, SuggestionMode::Lean)
        })
        .collect())
}

pub(super) async fn suggestions(
    connection: &mut database::ReadConnection<'_>,
) -> Result<Loaded, database::Error> {
    let mut rows = Vec::new();
    let mut is_cut = false;
    for part in database::queries::inbox::Part::ALL {
        let states = suggestion_states(part);
        let page =
            database::queries::suggestions::list_in(connection, &states, part.rows_max()).await?;
        is_cut |= page.more_after().is_some();
        rows.extend(page.into_rows());
    }
    let read_at = connection.now().get();
    Ok(Loaded { items: suggestion_items(connection, rows).await?, is_cut, read_at })
}

pub(super) async fn suggestions_for_summary(
    connection: &mut database::ReadConnection<'_>,
) -> Result<Loaded, database::Error> {
    let mut rows = Vec::new();
    let mut is_cut = false;
    for part in database::queries::inbox::Part::ALL {
        let states = suggestion_states(part);
        let page =
            database::queries::suggestions::list_for_summary(connection, &states, part.rows_max())
                .await?;
        is_cut |= page.more_after().is_some();
        rows.extend(page.into_rows());
    }
    let read_at = connection.now().get();
    let items = if rows.is_empty() {
        Vec::new()
    } else {
        let checked = crate::fixes::view::Checked::load(
            connection,
            database::queries::inbox::Kind::Suggestion,
        )
        .await?;
        build_lean_suggestion_items(connection, &rows, &checked).await?
    };
    Ok(Loaded { items, is_cut, read_at })
}

pub(super) async fn suggestions_for_act_now(
    connection: &mut database::ReadConnection<'_>,
) -> Result<ActNowLoaded, database::Error> {
    let kind = database::queries::inbox::Kind::Suggestion;
    let checked = crate::fixes::view::Checked::load(connection, kind).await?;
    let watched: Vec<_> = checked
        .active_items()
        .map(|item| match item {
            database::queries::inbox::Item::Suggestion(id) => *id,
            database::queries::inbox::Item::Finding(_)
            | database::queries::inbox::Item::Insight(_) => {
                unreachable!("Checked::load(Kind::Suggestion) only returns suggestions")
            },
        })
        .collect();
    let states = suggestion_states(database::queries::inbox::Part::Active);
    let page =
        database::queries::suggestions::list_for_act_now(connection, &states, &watched).await?;
    let rows = page.into_rows();
    let items = if rows.is_empty() {
        Vec::new()
    } else {
        build_lean_suggestion_items(connection, &rows, &checked).await?
    };
    Ok(ActNowLoaded { items })
}
