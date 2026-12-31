#[derive(Debug, Clone)]
pub struct Loaded {
    pub items: Vec<crate::inbox::item::Item>,
    pub is_cut: bool,
    pub read_at: time::OffsetDateTime,
}

#[derive(Debug, Clone)]
pub(super) struct ActNowLoaded {
    pub is_cut: bool,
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

fn grade_insight(
    insight: &database::queries::insights::Insight,
    came_back: bool,
) -> crate::grade::Graded {
    let high = |reason: &str| crate::grade::Graded::new(crate::grade::Grade::High, reason);
    let medium = |reason: &str| crate::grade::Graded::new(crate::grade::Grade::Medium, reason);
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
        crate::grade::Graded::new(crate::grade::Grade::Low, reason)
    }
}

fn goal_of_insight(insight: &database::queries::insights::Insight) -> crate::inbox::item::Goal {
    let about_flakes = insight
        .fingerprint
        .as_ref()
        .is_some_and(|found| found.as_str().starts_with("metrics:flaky-check"));
    match insight.signal_kind {
        database::types::insights::InsightSignalKind::Fuzz
        | database::types::insights::InsightSignalKind::Mutation => crate::inbox::item::Goal::Tests,
        _ if about_flakes => crate::inbox::item::Goal::Tests,
        database::types::insights::InsightSignalKind::Traces => {
            crate::inbox::item::Goal::Performance
        },
        database::types::insights::InsightSignalKind::Logs => crate::inbox::item::Goal::Reliability,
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
        issue_url,
        pull_request_url,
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
    let items = insights
        .iter()
        .map(|insight| item_of_insight(insight, &improved, &regrades, &checked, mode))
        .collect();
    apply_snoozes(connection, items).await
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
    let items = insights
        .iter()
        .map(|insight| item_of_insight(insight, &improved, &regrades, checked, InsightMode::Lean))
        .collect();
    apply_snoozes(connection, items).await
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
        })
        .collect();
    let page = database::queries::insights::list_for_act_now(connection, &watched).await?;
    let is_cut = page.more_after().is_some();
    let insights = page.into_rows();
    let items = if insights.is_empty() {
        Vec::new()
    } else {
        build_lean_insight_items(connection, &insights, &checked).await?
    };
    Ok(ActNowLoaded { is_cut, items })
}

async fn apply_snoozes(
    connection: &mut database::ReadConnection<'_>,
    mut items: Vec<crate::inbox::item::Item>,
) -> Result<Vec<crate::inbox::item::Item>, database::Error> {
    let mut waiting: std::collections::BTreeMap<_, _> = items
        .iter_mut()
        .filter(|item| item.state == crate::inbox::item::State::Suggested)
        .map(|item| {
            let crate::inbox::item::ItemId::Insight(id) = item.id;
            (id, item)
        })
        .collect();
    if !waiting.is_empty() {
        let ids: Vec<_> = waiting.keys().copied().collect();
        for done in database::queries::inbox::snoozes(connection, &ids).await? {
            let database::queries::inbox::Item::Insight(id) = done.item;
            if let database::queries::inbox::Deed::Snooze(hours) = done.deed
                && connection.now().get() - done.at < hours.duration()
                && let Some(item) = waiting.get_mut(&id)
            {
                item.state = crate::inbox::item::State::Snoozed;
            }
        }
    }
    Ok(items)
}
