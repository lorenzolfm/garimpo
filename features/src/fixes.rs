pub mod acts;
pub mod plan;
pub(crate) mod read;
pub mod rollout;
pub mod view;
pub mod watch;

pub type Labels = std::collections::BTreeMap<String, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holds {
    Yes,
    No,
    UnknownVersion,
}

pub type Comparing<'a> = std::pin::Pin<
    Box<dyn Future<Output = Result<Holds, crate::insights::IssueFetchError>> + Send + 'a>,
>;

pub trait Releases: Send + Sync + 'static {
    fn contains_commit<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repo: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        commit: &'a database::types::Commit,
        version: &'a database::types::fixes::RunningVersion,
    ) -> Comparing<'a>;
}

pub trait GitHub: crate::loops::IssueTracker + Releases {}

impl<T: crate::loops::IssueTracker + Releases> GitHub for T {}

#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub labels: Labels,
    pub value: f64,
}

#[derive(Debug, Clone, Copy)]
pub enum Grafana<'a> {
    Sentinel,
    Connected(&'a database::queries::data_sources::SealedConnection),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Question<'a> {
    pub datasource_uid: &'a str,
    pub language: sentinel::check::Language,
    pub query: &'a str,
    pub window_minutes: u32,
    pub threshold: f64,
    pub at: time::OffsetDateTime,
}

pub type Looking<'a> =
    std::pin::Pin<Box<dyn Future<Output = Result<Vec<Sample>, String>> + Send + 'a>>;

pub trait Eyes: Send + Sync + 'static {
    fn look<'a>(&'a self, grafana: Grafana<'a>, question: Question<'a>) -> Looking<'a>;
}

#[derive(Clone, Copy)]
pub struct Sources<'a> {
    pub pool: &'a database::Pool,
    pub config: Option<&'a sentinel::config::Config>,
    pub eyes: Option<&'a dyn Eyes>,
    pub github: Option<&'a dyn GitHub>,
    pub signals: Option<crate::signals::Garimpo<'a>>,
    pub integrations: Option<crate::integrations::Integrations<'a>>,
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

async fn target_of_finding(
    connection: &mut database::ReadConnection<'_>,
    row: &database::queries::sentinel::SentinelFinding,
) -> Result<Option<Target>, database::Error> {
    let Some(issue) = row.issue_ref() else { return Ok(None) };
    let parts = issue
        .repo
        .as_str()
        .split_once('/')
        .and_then(|(owner, repo)| Some((owner.parse().ok()?, repo.parse().ok()?)));
    let Some((owner, repo)) = parts else { return Ok(None) };
    let projects = crate::inbox::sources::Projects::load(connection).await?;
    let project_id = projects.id_of_repo(issue.repo.as_str());
    let project = match project_id {
        Some(id) => database::queries::ci_projects::find_project_by_id(connection, id).await?,
        None => None,
    };
    let issue_number = i32::try_from(*issue.number)
        .ok()
        .and_then(|number| database::types::PositiveInteger::try_from(number).ok());
    Ok(Some(Target {
        owner,
        repo,
        installation_id: project.and_then(|project| project.installation_id),
        project_id,
        issue_number,
    }))
}

pub(crate) async fn target(
    connection: &mut database::ReadConnection<'_>,
    item: &database::queries::inbox::Item,
) -> Result<Option<Target>, database::Error> {
    Ok(match item {
        database::queries::inbox::Item::Finding(fingerprint) => {
            match database::queries::sentinel::get_finding(connection, fingerprint).await? {
                Some(row) => target_of_finding(connection, &row).await?,
                None => None,
            }
        },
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
        database::queries::inbox::Item::Suggestion(id) => {
            database::queries::suggestions::listed_by_id(connection, *id).await?.map(|listed| {
                Target {
                    issue_number: listed.suggestion.issue_number,
                    project_id: Some(listed.suggestion.project_id),
                    owner: listed.github_owner,
                    repo: listed.github_repo,
                    installation_id: listed.installation_id,
                }
            })
        },
    })
}

pub(crate) fn text(text: &str) -> database::types::NonEmptyText {
    let bounded = sentinel::finding::bounded_text(text, NOTE_CHARS_MAX);
    database::types::NonEmptyText::try_from(bounded.replace('\0', ""))
        .unwrap_or_else(|error| unreachable!("a sentence that garimpo writes: {error}"))
}

const NOTE_CHARS_MAX: usize = 1_000;

const _: () = assert!(NOTE_CHARS_MAX * 4 <= 4_096);

#[must_use]
pub const fn verdict_from_db(
    verdict: database::types::fixes::FixVerdict,
) -> sentinel::check::Verdict {
    match verdict {
        database::types::fixes::FixVerdict::Fixed => sentinel::check::Verdict::Fixed,
        database::types::fixes::FixVerdict::NotFixed => sentinel::check::Verdict::NotFixed,
        database::types::fixes::FixVerdict::Worse => sentinel::check::Verdict::Worse,
        database::types::fixes::FixVerdict::CantTell => sentinel::check::Verdict::CantTell,
    }
}

#[must_use]
pub const fn verdict_to_db(
    verdict: sentinel::check::Verdict,
) -> database::types::fixes::FixVerdict {
    match verdict {
        sentinel::check::Verdict::Fixed => database::types::fixes::FixVerdict::Fixed,
        sentinel::check::Verdict::NotFixed => database::types::fixes::FixVerdict::NotFixed,
        sentinel::check::Verdict::Worse => database::types::fixes::FixVerdict::Worse,
        sentinel::check::Verdict::CantTell => database::types::fixes::FixVerdict::CantTell,
    }
}

pub(crate) fn plan_of(
    watch: &database::queries::fixes::Watch,
) -> Result<sentinel::check::Plan, serde_json::Error> {
    <sentinel::check::Plan as serde::Deserialize>::deserialize(&watch.plan)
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

pub(crate) async fn is_paused(
    connection: &mut database::ReadConnection<'_>,
    item: &database::queries::inbox::Item,
) -> Result<bool, database::Error> {
    if !matches!(item, database::queries::inbox::Item::Finding(_)) {
        return Ok(false);
    }
    Ok(database::queries::sentinel::control(connection).await?.paused())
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
