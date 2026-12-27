mod finding;
mod insight;
mod suggestion;

pub(crate) const PAUSED: &str = "Sentinel is paused. Resume it before you start.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub id: String,
    pub label: String,
    pub text: String,
    pub detail: Option<String>,
    pub url: Option<String>,
    pub at: Option<time::OffsetDateTime>,
}

impl Source {
    fn at(source: sentinel::solution::Source, at: time::OffsetDateTime) -> Self {
        let sentinel::solution::Source { id, label, text, detail, url } = source.folded();
        Self { id, label, text, detail, url, at: Some(at) }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rating {
    pub level: Option<sentinel::solution::Level>,
    pub note: Option<String>,
}

impl Rating {
    const UNRATED: Self = Self { level: None, note: None };

    const fn of(level: sentinel::solution::Level) -> Self {
        Self { level: Some(level), note: None }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub option: usize,
    pub title: String,
    pub summary: String,
    pub impact: Rating,
    pub scope: Rating,
    pub risk: Rating,
    pub is_runbook: bool,
    pub draft: crate::loops::brief::Draft,
    pub checks: Vec<sentinel::check::Proposal>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Investigation,
    Model,
    Runbook,
    Evidence,
    Rules,
    Loop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    pub verb: crate::sentinel::filing::Verb,
    pub repository: String,
    pub issue_number: Option<u64>,
    pub labels: Vec<String>,
    pub ending: String,
    pub digest: Option<crate::sentinel::suggestions::TextDigest>,
    pub fixed_text: Option<String>,
    pub warning: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    Ready(Box<Ready>),
    Queued,
    Blocked(&'static str),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    pub label: &'static str,
    pub points: Vec<(time::OffsetDateTime, f64)>,
    pub line: Option<Line>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub label: String,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub at: time::OffsetDateTime,
    pub title: String,
    pub text: Option<String>,
    pub points: Vec<String>,
    pub url: Option<String>,
    pub actor: Actor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    Garimpo,
    Person(Option<database::types::AdminUserId>),
}

impl Actor {
    #[must_use]
    pub const fn admin(self) -> Option<database::types::AdminUserId> {
        match self {
            Self::Garimpo => None,
            Self::Person(admin) => admin,
        }
    }
}

impl Event {
    pub(crate) fn new(at: time::OffsetDateTime, title: impl Into<String>) -> Self {
        Self {
            at,
            title: title.into(),
            text: None,
            points: Vec::new(),
            url: None,
            actor: Actor::Garimpo,
        }
    }

    fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub(crate) fn url(mut self, url: Option<String>) -> Self {
        self.url = url;
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Found {
    wrong: String,
    matters: Option<String>,
    no_recommendation: Option<String>,
    claims: Vec<sentinel::solution::Claim>,
    sources: Vec<Source>,
    offers: Vec<Offer>,
    recommended: usize,
    chosen: Option<usize>,
    origin: Origin,
    start: Start,
    chart: Option<Chart>,
    activity: String,
    events: Vec<Event>,
    issue: Option<Issue>,
    can_unmute: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Issue {
    project_id: database::types::ProjectId,
    repository: String,
    number: database::types::PositiveInteger,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Neighbour {
    pub id: crate::inbox::item::ItemId,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Detail {
    pub item: crate::inbox::item::Item,
    pub goal: String,
    pub wrong: String,
    pub matters: Option<String>,
    pub no_recommendation: Option<String>,
    pub claims: Vec<sentinel::solution::Claim>,
    pub sources: Vec<Source>,
    pub offers: Vec<Offer>,
    pub recommended: usize,
    pub chosen: Option<usize>,
    pub origin: Origin,
    pub start: Start,
    pub plan: Option<sentinel::check::Plan>,
    pub fix: Option<crate::fixes::view::Fix>,
    pub chart: Option<Chart>,
    pub activity: String,
    pub events: Vec<Event>,
    pub is_hearted: bool,
    pub can_unmute: bool,
    pub same_problem: Vec<crate::inbox::problem::Other>,
    pub covered_by: Option<database::types::sentinel::SentinelFingerprint>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub detail: Detail,
    pub people: std::collections::BTreeMap<database::types::AdminUserId, String>,
    pub previous: Option<Neighbour>,
    pub next: Option<Neighbour>,
}

#[derive(Clone, Copy)]
pub struct Around<'a> {
    pub config: Option<&'a std::sync::Arc<sentinel::config::Config>>,
    pub base_url: Option<&'a str>,
    pub can_file: bool,
}

#[derive(Clone, Default)]
pub struct Surroundings {
    pub config: Option<std::sync::Arc<sentinel::config::Config>>,
    pub base_url: Option<String>,
    pub can_file: bool,
}

impl Surroundings {
    #[must_use]
    pub fn around(&self) -> Around<'_> {
        Around {
            config: self.config.as_ref(),
            base_url: self.base_url.as_deref(),
            can_file: self.can_file,
        }
    }

    fn of(around: Around<'_>) -> Self {
        Self {
            config: around.config.cloned(),
            base_url: around.base_url.map(str::to_owned),
            can_file: around.can_file,
        }
    }
}

pub struct Keys<'a, C> {
    pub cipher: &'a C,
    pub indexes: &'a blind_index::Indexes,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum GetOutcome {
    Found(Box<Page>),
    NotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum GetAloneOutcome {
    Found(Box<Detail>),
    NotFound,
}

struct Read {
    detail: Box<Detail>,
    is_again: bool,
    emails: Vec<(database::types::AdminUserId, database::queries::admin_users::StoredEmail)>,
}

fn done(done: database::queries::inbox::Done) -> Event {
    let title = match &done.deed {
        database::queries::inbox::Deed::Start => "Started".to_owned(),
        database::queries::inbox::Deed::Archive(reason) => {
            format!("Archived: {}", crate::inbox::deeds::reason_text(*reason).to_lowercase())
        },
        database::queries::inbox::Deed::Heart => "Marked as useful".to_owned(),
        database::queries::inbox::Deed::Unheart => "No longer marked as useful".to_owned(),
        database::queries::inbox::Deed::Snooze => "Snoozed".to_owned(),
        database::queries::inbox::Deed::Unmute => "Unmuted".to_owned(),
    };
    Event {
        text: done.note.map(|note| (*note).to_owned()),
        actor: Actor::Person(done.admin),
        ..Event::new(done.at, title)
    }
}

fn regraded(regrade: &database::queries::inbox::Regrade) -> Event {
    let ruled = crate::inbox::item::from_db(regrade.ruled);
    let title = match regrade.chosen {
        Some(chosen) => {
            format!("Graded {}, and {ruled} by the rules", crate::inbox::item::from_db(chosen))
        },
        None => format!("Graded by the rules again: {ruled}"),
    };
    Event { actor: Actor::Person(regrade.admin), ..Event::new(regrade.chosen_at, title) }
}

fn starts_again(
    found: &Found,
    fix: Option<&crate::fixes::view::Fix>,
    around: Around<'_>,
) -> Option<Start> {
    let fix = fix.filter(|fix| fix.can_reopen && around.can_file)?;
    if !matches!(found.start, Start::Blocked(_)) {
        return None;
    }
    let (repository, issue_number) = (fix.repository.clone()?, fix.issue_number?);
    Some(Start::Ready(Box::new(Ready {
        verb: crate::sentinel::filing::Verb::Reopen,
        repository,
        issue_number: Some(u64::from(issue_number.unsigned_abs())),
        labels: Vec::new(),
        ending: String::new(),
        digest: None,
        fixed_text: None,
        warning: None,
    })))
}

fn leave_out(found: &mut Found, tried: &[crate::fixes::view::Tried]) {
    let is_new = |offer: &Offer| {
        !tried.iter().any(|tried| {
            tried.verdict != sentinel::check::Verdict::CantTell
                && tried.solution.as_deref() == Some(offer.title.as_str())
        })
    };
    if found.offers.iter().any(is_new) {
        found.offers.retain(is_new);
    }
    let is_offered = found.offers.iter().any(|offer| offer.option == found.recommended);
    if let Some(first) = found.offers.first().filter(|_| !is_offered) {
        found.recommended = first.option;
    }
}

fn starts_work(start: &Start) -> bool {
    matches!(
        start,
        Start::Ready(ready) if matches!(
            ready.verb,
            crate::sentinel::filing::Verb::Open | crate::sentinel::filing::Verb::Reopen
        )
    )
}

fn is_quiet(start: &Start) -> bool {
    matches!(
        start,
        Start::Ready(ready) if matches!(ready.verb, crate::sentinel::filing::Verb::Quiet { .. })
    )
}

fn pull_request(
    found: &database::queries::pull_requests::IssuePullRequest,
    repository: &str,
) -> Vec<Event> {
    let number = *found.number;
    let url = Some(format!("https://github.com/{repository}/pull/{number}"));
    let seen = Event::new(found.first_seen_at, format!("Pull request #{number} closes the issue"))
        .url(url.clone());
    let ended = match found.state {
        database::types::PullRequestState::Open => return vec![seen],
        database::types::PullRequestState::Merged => "was merged",
        database::types::PullRequestState::Closed => "was closed without a merge",
    };
    let ended =
        Event::new(found.changed_at, format!("Pull request #{number} {ended}")).url(url.clone());
    if found.first_seen_at == found.changed_at { vec![ended] } else { vec![seen, ended] }
}

async fn read(
    connection: &mut database::ReadConnection<'_>,
    id: &crate::inbox::item::ItemId,
    around: Around<'_>,
) -> Result<Option<Read>, database::Error> {
    let Some((stored, items)) = crate::inbox::find(connection, id).await? else {
        return Ok(None);
    };
    let same_problem = crate::inbox::problem::others_among(connection, &items, id).await?;
    let covered_by = crate::inbox::problem::covered_by(&items, id);
    let Some(crate::inbox::Picked { item, .. }) = crate::inbox::pick(items, id) else {
        return Ok(None);
    };
    let found = match id {
        crate::inbox::item::ItemId::Finding(fingerprint) => {
            finding::read(connection, fingerprint, around).await?
        },
        crate::inbox::item::ItemId::Insight(id) => insight::read(connection, *id, around).await?,
        crate::inbox::item::ItemId::Suggestion(public_id) => {
            suggestion::read(connection, *public_id, around).await?
        },
    };
    let Some(mut found) = found else {
        return Ok(None);
    };
    let deeds = database::queries::inbox::deeds_of(connection, &stored).await?;
    let is_hearted = crate::inbox::deeds::is_hearted(&deeds);
    found.events.extend(deeds.into_iter().map(done));
    let regrades = database::queries::inbox::regrades_of(connection, &stored).await?;
    found.events.extend(regrades.iter().map(regraded));
    if let Some(Issue { project_id, repository, number }) = &found.issue {
        let closing =
            database::queries::pull_requests::list_of_issue(connection, *project_id, *number)
                .await?;
        found.events.extend(closing.iter().flat_map(|closing| pull_request(closing, repository)));
    }
    let link = crate::fixes::view::link(around.base_url, id);
    let history =
        crate::fixes::view::history(connection, &stored, link.as_deref(), around.config).await?;
    let merged: Vec<String> = history.events.iter().filter_map(|event| event.url.clone()).collect();
    found.events.retain(|event| {
        let is_merge = event.title.ends_with("was merged");
        !(is_merge && event.url.as_ref().is_some_and(|url| merged.contains(url)))
    });
    found.events.extend(history.events);
    leave_out(&mut found, &history.tried);
    if let Some(tried) = &history.prompt {
        for offer in &mut found.offers {
            offer.draft.body = format!("{}\n\n{tried}", offer.draft.body);
        }
    }
    let again = starts_again(&found, history.fix.as_ref(), around);
    let is_paused = again.is_some() && crate::fixes::is_paused(connection, &stored).await?;
    let again = again.map(|again| if is_paused { Start::Blocked(PAUSED) } else { again });
    let mut is_again = again.is_some() && !is_paused;
    if let Some(again) = again {
        found.start = again;
    }
    let is_started_elsewhere = same_problem.iter().any(|other| other.is_under_way);
    if starts_work(&found.start) && is_started_elsewhere {
        found.start = Start::Blocked(crate::inbox::problem::STARTED);
        is_again = false;
    }
    let fix = history.fix.map(|fix| crate::fixes::view::Fix {
        can_reopen: fix.can_reopen && !is_started_elsewhere,
        ..fix
    });
    let plan = if matches!(found.start, Start::Ready(_)) && !is_quiet(&found.start) {
        let config = around.config.map(std::sync::Arc::as_ref);
        crate::fixes::plan::default_plan(connection, config, &stored).await?
    } else {
        None
    };
    found.events.sort_by_key(|event| event.at);
    let people: std::collections::BTreeSet<_> =
        found.events.iter().filter_map(|event| event.actor.admin()).collect();
    let mut emails = Vec::with_capacity(people.len());
    for id in people {
        emails.push((id, database::queries::admin_users::email(connection, id).await?));
    }
    let detail = Box::new(Detail {
        goal: crate::inbox::view::Group::Goal(item.goal.clone()).name().to_owned(),
        item,
        wrong: found.wrong,
        matters: found.matters,
        no_recommendation: found.no_recommendation,
        claims: found.claims,
        sources: found.sources,
        offers: found.offers,
        recommended: found.recommended,
        chosen: found.chosen,
        origin: found.origin,
        start: found.start,
        plan,
        fix,
        chart: found.chart,
        activity: found.activity,
        events: found.events,
        is_hearted,
        can_unmute: found.can_unmute,
        same_problem,
        covered_by,
    });
    Ok(Some(Read { detail, is_again, emails }))
}

async fn read_in(
    pool: &database::Pool,
    around: Around<'_>,
    id: crate::inbox::item::ItemId,
) -> Result<Option<Read>, database::Error> {
    let shared = Surroundings::of(around);
    pool.read(async move |connection| read(connection, &id, shared.around()).await).await
}

pub(crate) async fn plan_of(
    pool: &database::Pool,
    around: Around<'_>,
    id: crate::inbox::item::ItemId,
) -> Result<Option<(Option<sentinel::check::Plan>, bool)>, database::Error> {
    let read = read_in(pool, around, id).await?;
    Ok(read.map(|read| (read.detail.plan, read.is_again)))
}

pub async fn get_alone(
    pool: &database::Pool,
    around: Around<'_>,
    id: crate::inbox::item::ItemId,
) -> Result<GetAloneOutcome, database::Error> {
    Ok(match read_in(pool, around, id).await? {
        Some(read) => GetAloneOutcome::Found(read.detail),
        None => GetAloneOutcome::NotFound,
    })
}

fn neighbours(
    rows: &[crate::inbox::view::Row],
    id: &crate::inbox::item::ItemId,
) -> (Option<Neighbour>, Option<Neighbour>) {
    let Some(at) = rows.iter().position(|row| row.has(|item| item.id == *id)) else {
        return (None, None);
    };
    let tray = rows[at].tray();
    let neighbour = |row: &crate::inbox::view::Row| {
        let head = row.head();
        Neighbour { id: head.id.clone(), title: head.title.clone() }
    };
    let same = |row: &&crate::inbox::view::Row| row.tray() == tray;
    (rows[..at].iter().rfind(same).map(neighbour), rows[at + 1..].iter().find(same).map(neighbour))
}

pub async fn get<C: seal::Open>(
    pool: &database::Pool,
    keys: Keys<'_, C>,
    around: Around<'_>,
    id: crate::inbox::item::ItemId,
) -> Result<GetOutcome, database::Error> {
    let reading = read_in(pool, around, id.clone());
    let (read, inbox) = tokio::join!(reading, crate::inbox::load(pool));
    let Some(Read { detail, is_again: _, emails }) = read? else {
        return Ok(GetOutcome::NotFound);
    };
    let (previous, next) = match inbox {
        Ok(everything) => neighbours(&crate::inbox::view::rows(everything.items), &id),
        Err(error) => {
            tracing::warn!(%error, "an inbox item is shown without its neighbours");
            (None, None)
        },
    };
    let people = emails
        .into_iter()
        .filter_map(|(id, stored)| {
            match crate::admins::open_email(keys.cipher, keys.indexes, &stored) {
                Ok(email) => Some((id, email.as_str().to_owned())),
                Err(error) => {
                    tracing::error!(%error, "couldn't open the email of an admin who acted");
                    None
                },
            }
        })
        .collect();
    Ok(GetOutcome::Found(Box::new(Page { detail: *detail, people, previous, next })))
}
