pub mod acts;
pub mod plan;
pub(crate) mod read;
pub mod tracking;
pub mod view;
pub mod watch;

#[derive(Clone, Copy)]
pub struct Sources<'a> {
    pub pool: &'a database::Pool,
    pub github: Option<&'a dyn tracking::IssueTracker>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) owner: database::types::GithubLogin,
    pub(crate) repo: database::types::GithubRepoName,
    pub(crate) installation_id: Option<database::types::PositiveBigint>,
    pub(crate) project_id: Option<database::types::ProjectId>,
    pub(crate) issue_number: Option<database::types::PositiveInteger>,
}

impl Target {
    pub(crate) fn repository(&self) -> String {
        format!("{}/{}", self.owner.as_str(), self.repo.as_str())
    }

    pub(crate) fn issue_url(&self) -> Option<String> {
        let number = self.issue_number?;
        Some(format!("https://github.com/{}/issues/{}", self.repository(), *number))
    }
}

pub(crate) async fn target(
    connection: &mut database::ReadConnection<'_>,
    item: &database::queries::inbox::Item,
) -> Result<Option<Target>, database::Error> {
    Ok(match item {
        database::queries::inbox::Item::Insight(id) => {
            database::queries::insights::get_insight_with_project(connection, *id).await?.map(
                |found| Target {
                    issue_number: found.insight.lifecycle.github_issue_number(),
                    project_id: Some(found.insight.project_id),
                    owner: found.github_owner,
                    repo: found.github_repo,
                    installation_id: found.installation_id,
                },
            )
        },
    })
}

pub(crate) fn text(text: &str) -> database::types::NonEmptyText {
    let bounded = crate::text::bounded_text(text, NOTE_CHARS_MAX);
    database::types::NonEmptyText::try_from(bounded.replace('\0', ""))
        .unwrap_or_else(|error| unreachable!("a sentence that garimpo writes: {error}"))
}

const NOTE_CHARS_MAX: usize = 1_000;

const _: () = assert!(NOTE_CHARS_MAX * 4 <= 4_096);

#[must_use]
pub const fn verdict_from_db(verdict: database::types::fixes::FixVerdict) -> crate::check::Verdict {
    match verdict {
        database::types::fixes::FixVerdict::Fixed => crate::check::Verdict::Fixed,
        database::types::fixes::FixVerdict::NotFixed => crate::check::Verdict::NotFixed,
        database::types::fixes::FixVerdict::Worse => crate::check::Verdict::Worse,
        database::types::fixes::FixVerdict::CantTell => crate::check::Verdict::CantTell,
    }
}

#[must_use]
pub const fn verdict_to_db(verdict: crate::check::Verdict) -> database::types::fixes::FixVerdict {
    match verdict {
        crate::check::Verdict::Fixed => database::types::fixes::FixVerdict::Fixed,
        crate::check::Verdict::NotFixed => database::types::fixes::FixVerdict::NotFixed,
        crate::check::Verdict::Worse => database::types::fixes::FixVerdict::Worse,
        crate::check::Verdict::CantTell => database::types::fixes::FixVerdict::CantTell,
    }
}

pub(crate) fn plan_of(
    watch: &database::queries::fixes::Watch,
) -> Result<crate::check::Plan, serde_json::Error> {
    <crate::check::Plan as serde::Deserialize>::deserialize(&watch.plan)
}

pub(crate) async fn judge(
    connection: &mut database::WriteConnection<'_>,
    watch_id: database::types::FixWatchId,
    verdict: database::types::fixes::FixVerdict,
    reason: &database::types::NonEmptyText,
) -> Result<(), database::Error> {
    if !database::queries::fixes::judge(connection, watch_id, verdict, reason).await? {
        return Ok(());
    }
    let event = database::queries::fixes::Event {
        kind: database::types::fixes::FixEventKind::Judged,
        at: connection.now().get(),
        note: Some(reason.clone()),
        version: None,
        verdict: Some(verdict),
        admin_user_id: None,
    };
    database::queries::fixes::insert_event(connection, watch_id, &event).await
}

pub(crate) async fn note(
    connection: &mut database::WriteConnection<'_>,
    watch_id: database::types::FixWatchId,
    kind: database::types::fixes::FixEventKind,
    say: Option<&str>,
) -> Result<(), database::Error> {
    let event = database::queries::fixes::Event {
        kind,
        at: connection.now().get(),
        note: say.map(text),
        version: None,
        verdict: None,
        admin_user_id: None,
    };
    database::queries::fixes::insert_event(connection, watch_id, &event).await
}
