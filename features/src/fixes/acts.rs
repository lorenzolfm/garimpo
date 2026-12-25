const NOTHING_TO_CHECK: &str = "garimpo has nothing that it can measure for this item";
const NOT_STARTED: &str = "nothing was started for this item yet";
const ALREADY_JUDGED: &str = "it was checked already";
const NOT_JUDGED: &str = "garimpo has no verdict to change yet";
const NO_ISSUE: &str = "this item has no issue on GitHub";
const NO_GITHUB: &str = "garimpo needs its GitHub App for this";
const NOT_AGAIN: &str = "this item can't be started again now";
const REPLACED: &str = "Someone started it again before garimpo had checked this one.";
const AGAIN: &str = "Someone started it again in garimpo, because the last fix didn't work.";

#[derive(Debug, Clone, PartialEq)]
pub struct Prepared {
    pub plan: Option<sentinel::check::Plan>,
    pub is_again: bool,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum PrepareOutcome {
    Prepared(Box<Prepared>),
    NotFound,
    BadPlan(crate::fixes::plan::BadPlan),
}

pub async fn prepare(
    pool: &database::Pool,
    around: crate::inbox::detail::Around<'_>,
    id: crate::inbox::item::ItemId,
    edited: Option<crate::fixes::plan::Edited>,
) -> Result<PrepareOutcome, database::Error> {
    let Some((plan, is_again)) = crate::inbox::detail::plan_of(pool, around, id).await? else {
        return Ok(PrepareOutcome::NotFound);
    };
    let plan = match (plan, edited) {
        (Some(plan), Some(edited)) => match crate::fixes::plan::edit(plan, &edited) {
            Ok(plan) => Some(plan),
            Err(bad) => return Ok(PrepareOutcome::BadPlan(bad)),
        },
        (None, Some(_)) => {
            return Ok(PrepareOutcome::BadPlan(crate::fixes::plan::BadPlan::Changed));
        },
        (plan, None) => plan,
    };
    Ok(PrepareOutcome::Prepared(Box::new(Prepared { plan, is_again })))
}

fn as_json(plan: &sentinel::check::Plan) -> serde_json::Value {
    assert!(plan.has_a_problem_check(), "a plan says whether the problem is gone");
    serde_json::to_value(plan).unwrap_or_else(|error| unreachable!("a plan is plain data: {error}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum OpenOutcome {
    Opened,
    AlreadyOpen,
    NotFound,
}

pub async fn open(
    pool: &database::Pool,
    id: crate::inbox::item::ItemId,
    plan: &sentinel::check::Plan,
    solution: Option<database::types::NonEmptyText>,
    by: crate::inbox::deeds::By,
) -> Result<OpenOutcome, database::Error> {
    let plan = as_json(plan);
    pool.write(async move |connection| {
        let Some(item) = crate::inbox::deeds::stored(connection, &id).await? else {
            return Ok(OpenOutcome::NotFound);
        };
        let watches = database::queries::fixes::watches_of(connection, &item).await?;
        if let Some(watch) = watches.first().filter(|watch| watch.is_open()) {
            let is_waiting = matches!(watch.phase, database::queries::fixes::Phase::Waiting { .. });
            let is_same = watch.plan == plan && watch.solution == solution;
            if is_waiting && watch.merge.is_none() && is_same {
                return Ok(OpenOutcome::AlreadyOpen);
            }
            let verdict = database::types::fixes::FixVerdict::CantTell;
            let reason = crate::fixes::text(REPLACED);
            crate::fixes::judge(connection, watch.id, verdict, &reason).await?;
        }
        let admin = crate::inbox::deeds::admin(connection, by).await?;
        let new = database::queries::fixes::NewWatch {
            item,
            solution: solution.clone(),
            plan: plan.clone(),
            admin,
        };
        Ok(match database::queries::fixes::open(connection, &new).await? {
            Some(_) => OpenOutcome::Opened,
            None => OpenOutcome::AlreadyOpen,
        })
    })
    .await
}

async fn with_values_before(
    connection: &mut database::ReadConnection<'_>,
    watch: &database::queries::fixes::Watch,
) -> Result<Option<sentinel::check::Plan>, database::Error> {
    let Ok(mut plan) = crate::fixes::plan_of(watch) else { return Ok(None) };
    let stored = database::queries::fixes::readings(connection, watch.id).await?;
    let before = crate::fixes::watch::stage_of(
        &stored,
        0,
        database::types::fixes::FixStage::Before,
        plan.checks.len(),
    );
    for (check, before) in plan.checks.iter_mut().zip(before) {
        if check.before.is_none() {
            check.before = before.and_then(|reading| reading.value());
        }
    }
    Ok(Some(plan))
}

pub async fn check_now(
    pool: &database::Pool,
    config: Option<&std::sync::Arc<sentinel::config::Config>>,
    id: crate::inbox::item::ItemId,
    by: crate::inbox::deeds::By,
) -> Result<crate::inbox::deeds::DeedOutcome, database::Error> {
    let config = config.cloned();
    pool.write(async move |connection| {
        let not_now = |why| Ok(crate::inbox::deeds::DeedOutcome::NotNow(why));
        let Some(item) = crate::inbox::deeds::stored(connection, &id).await? else {
            return Ok(crate::inbox::deeds::DeedOutcome::NotFound);
        };
        let watches = database::queries::fixes::watches_of(connection, &item).await?;
        let latest = watches.first();
        if let Some(watch) = latest.filter(|watch| watch.is_open()) {
            database::queries::fixes::ask(connection, watch.id).await?;
            return Ok(crate::inbox::deeds::DeedOutcome::Done);
        }
        let target = crate::fixes::target(connection, &item).await?;
        if target.is_none_or(|target| target.issue_number.is_none()) {
            return not_now(NOT_STARTED);
        }
        let (plan, solution) = match latest {
            Some(watch)
                if watch.verdict() == Some(database::types::fixes::FixVerdict::CantTell) =>
            {
                (with_values_before(connection, watch).await?, watch.solution.clone())
            },
            Some(_) => return not_now(ALREADY_JUDGED),
            None => {
                let plan =
                    crate::fixes::plan::default_plan(connection, config.as_deref(), &item).await?;
                (plan.map(crate::fixes::plan::made_late), None)
            },
        };
        let Some(plan) = plan else { return not_now(NOTHING_TO_CHECK) };
        let admin = crate::inbox::deeds::admin(connection, by).await?;
        let new =
            database::queries::fixes::NewWatch { item, solution, plan: as_json(&plan), admin };
        if let Some(watch) = database::queries::fixes::open(connection, &new).await? {
            database::queries::fixes::ask(connection, watch).await?;
        }
        Ok(crate::inbox::deeds::DeedOutcome::Done)
    })
    .await
}

pub async fn overrule(
    pool: &database::Pool,
    id: crate::inbox::item::ItemId,
    verdict: sentinel::check::Verdict,
    by: crate::inbox::deeds::By,
) -> Result<crate::inbox::deeds::DeedOutcome, database::Error> {
    let verdict = crate::fixes::verdict_to_db(verdict);
    pool.write(async move |connection| {
        let Some(item) = crate::inbox::deeds::stored(connection, &id).await? else {
            return Ok(crate::inbox::deeds::DeedOutcome::NotFound);
        };
        let watches = database::queries::fixes::watches_of(connection, &item).await?;
        let Some(watch) = watches.first().filter(|watch| !watch.is_open()) else {
            return Ok(crate::inbox::deeds::DeedOutcome::NotNow(NOT_JUDGED));
        };
        if watch.verdict() == Some(verdict) {
            return Ok(crate::inbox::deeds::DeedOutcome::Done);
        }
        if database::queries::fixes::overrule(connection, watch.id, verdict).await? {
            let event = database::queries::fixes::Event {
                kind: database::types::fixes::FixEventKind::Overruled,
                at: connection.now().get(),
                note: None,
                version: None,
                verdict: Some(verdict),
                admin_user_id: crate::inbox::deeds::admin(connection, by).await?,
            };
            database::queries::fixes::insert_event(connection, watch.id, &event).await?;
        }
        Ok(crate::inbox::deeds::DeedOutcome::Done)
    })
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Comment,
    Reopen,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum AnswerOutcome {
    Answered { number: database::types::PositiveInteger, url: String },
    NotFound,
    NotNow(&'static str),
    GitHub(crate::insights::IssueOpenError),
}

struct Answerable {
    item: database::queries::inbox::Item,
    watch: database::types::FixWatchId,
    target: crate::fixes::Target,
    number: database::types::PositiveInteger,
    fix: crate::fixes::view::Fix,
}

impl Answerable {
    fn url(&self) -> String {
        self.target.issue_url().unwrap_or_else(|| unreachable!("it was answered on its issue"))
    }

    async fn say(
        &self,
        opener: &dyn crate::insights::IssueOpener,
        answer: crate::insights::IssueAnswer<'_>,
    ) -> Result<(), crate::insights::IssueOpenError> {
        let crate::fixes::Target { owner, repo, installation_id, .. } = &self.target;
        opener.answer_issue(owner, repo, *installation_id, self.number, answer).await
    }
}

async fn answerable(
    pool: &database::Pool,
    id: crate::inbox::item::ItemId,
    around: crate::inbox::detail::Around<'_>,
    answer: Answer,
) -> Result<Result<Answerable, AnswerOutcome>, database::Error> {
    let link = crate::fixes::view::link(around.base_url, &id);
    let config = around.config.cloned();
    pool.read(async move |connection| {
        let Some(item) = crate::inbox::deeds::stored(connection, &id).await? else {
            return Ok(Err(AnswerOutcome::NotFound));
        };
        let watches = database::queries::fixes::watches_of(connection, &item).await?;
        let Some(watch) = watches.first().filter(|watch| !watch.is_open()) else {
            return Ok(Err(AnswerOutcome::NotNow(NOT_JUDGED)));
        };
        let watch = watch.id;
        if crate::fixes::is_paused(connection, &item).await? {
            return Ok(Err(AnswerOutcome::NotNow(crate::inbox::detail::PAUSED)));
        }
        if answer == Answer::Reopen
            && crate::inbox::problem::is_started_elsewhere(connection, &id).await?
        {
            return Ok(Err(AnswerOutcome::NotNow(crate::inbox::problem::STARTED)));
        }
        let target = crate::fixes::target(connection, &item).await?;
        let Some((target, number)) =
            target.and_then(|target| target.issue_number.map(|number| (target, number)))
        else {
            return Ok(Err(AnswerOutcome::NotNow(NO_ISSUE)));
        };
        let history =
            crate::fixes::view::history(connection, &item, link.as_deref(), config.as_ref())
                .await?;
        let Some(fix) = history.fix else {
            return Ok(Err(AnswerOutcome::NotNow(NOT_JUDGED)));
        };
        Ok(Ok(Answerable { item, watch, target, number, fix }))
    })
    .await
}

pub async fn answer(
    pool: &database::Pool,
    opener: Option<&dyn crate::insights::IssueOpener>,
    around: crate::inbox::detail::Around<'_>,
    id: crate::inbox::item::ItemId,
    answer: Answer,
    by: crate::inbox::deeds::By,
) -> Result<AnswerOutcome, database::Error> {
    let Some(opener) = opener else { return Ok(AnswerOutcome::NotNow(NO_GITHUB)) };
    let found = match answerable(pool, id, around, answer).await? {
        Ok(found) => found,
        Err(outcome) => return Ok(outcome),
    };
    let (kind, said) = match answer {
        Answer::Comment => {
            let Some(comment) = &found.fix.comment else {
                return Ok(AnswerOutcome::NotNow(NOT_JUDGED));
            };
            let said = found.say(opener, crate::insights::IssueAnswer::Comment(comment)).await;
            (database::types::fixes::FixEventKind::Commented, said)
        },
        Answer::Reopen if !found.fix.can_reopen => {
            return Ok(AnswerOutcome::NotNow(NOT_AGAIN));
        },
        Answer::Reopen => {
            let said = found.say(opener, crate::insights::IssueAnswer::Reopen).await;
            (database::types::fixes::FixEventKind::Reopened, said)
        },
    };
    if let Err(error) = said {
        return Ok(AnswerOutcome::GitHub(error));
    }
    let watch = found.watch;
    pool.write(async move |connection| {
        let event = database::queries::fixes::Event {
            kind,
            at: connection.now().get(),
            note: None,
            version: None,
            verdict: None,
            admin_user_id: crate::inbox::deeds::admin(connection, by).await?,
        };
        database::queries::fixes::insert_event(connection, watch, &event).await
    })
    .await?;
    Ok(AnswerOutcome::Answered { number: found.number, url: found.url() })
}

pub async fn again(
    pool: &database::Pool,
    opener: Option<&dyn crate::insights::IssueOpener>,
    around: crate::inbox::detail::Around<'_>,
    id: crate::inbox::item::ItemId,
    draft: &crate::loops::brief::Draft,
    by: crate::inbox::deeds::By,
) -> Result<AnswerOutcome, database::Error> {
    let Some(opener) = opener else { return Ok(AnswerOutcome::NotNow(NO_GITHUB)) };
    let found = match answerable(pool, id, around, Answer::Reopen).await? {
        Ok(found) => found,
        Err(outcome) => return Ok(outcome),
    };
    if !found.fix.can_reopen {
        return Ok(AnswerOutcome::NotNow(NOT_AGAIN));
    }
    let body = format!("{AGAIN}\n\n{}", draft.body);
    for answer in
        [crate::insights::IssueAnswer::Reopen, crate::insights::IssueAnswer::Comment(&body)]
    {
        if let Err(error) = found.say(opener, answer).await {
            return Ok(AnswerOutcome::GitHub(error));
        }
    }
    let item = found.item.clone();
    pool.write(async move |connection| {
        let deed = database::queries::inbox::Deed::Start;
        crate::inbox::deeds::record(connection, &item, &deed, None, by).await
    })
    .await?;
    Ok(AnswerOutcome::Answered { number: found.number, url: found.url() })
}
