const TRIED_MAX: usize = 5;
pub const AT_START: &str = "At the start";
pub const BEFORE_DEPLOY: &str = "Just before the deploy";

pub(crate) struct Checked {
    kind: database::queries::inbox::Kind,
    watches: Vec<database::queries::fixes::Watch>,
    archives: Vec<database::queries::inbox::Done>,
}

impl Checked {
    #[cfg(test)]
    pub(crate) const fn empty(kind: database::queries::inbox::Kind) -> Self {
        Self { kind, watches: Vec::new(), archives: Vec::new() }
    }

    pub(crate) async fn load(
        connection: &mut database::ReadConnection<'_>,
        kind: database::queries::inbox::Kind,
    ) -> Result<Self, database::Error> {
        let watches = database::queries::fixes::latest(connection, kind).await?;
        assert!(watches.iter().all(|watch| watch.item.kind() == kind));
        let archives = if watches.is_empty() {
            Vec::new()
        } else {
            database::queries::inbox::archives(connection, kind).await?
        };
        assert!(archives.iter().all(|done| done.item.kind() == kind));
        Ok(Self { kind, watches, archives })
    }

    pub(crate) const fn kind(&self) -> database::queries::inbox::Kind {
        self.kind
    }

    fn watch_of(
        &self,
        id: &database::queries::inbox::Item,
    ) -> Option<&database::queries::fixes::Watch> {
        self.watches.iter().find(|watch| watch.item == *id)
    }

    fn archived_at(&self, id: &database::queries::inbox::Item) -> Option<time::OffsetDateTime> {
        self.archives.iter().find(|done| done.item == *id).map(|archived| archived.at)
    }

    pub(crate) fn pull_request(
        &self,
        id: &database::queries::inbox::Item,
    ) -> Option<database::types::PositiveInteger> {
        self.watch_of(id)?.merge.as_ref().map(|merge| merge.pull_request)
    }

    pub(crate) fn apply(
        &self,
        item: &mut crate::inbox::item::Item,
        id: &database::queries::inbox::Item,
        changed_at: time::OffsetDateTime,
    ) {
        let Some(watch) = self.watch_of(id) else { return };
        overlay(item, watch, self.archived_at(id), changed_at);
    }

    pub(crate) fn failed_fix(
        &self,
        id: &database::queries::inbox::Item,
    ) -> Option<sentinel::grade::FailedFix> {
        let watch = self.watch_of(id)?;
        let database::queries::fixes::Phase::Judged { judged, .. } = &watch.phase else {
            return None;
        };
        let (verdict, at) = settled(judged);
        let is_archived = self.archives.iter().any(|done| done.item == *id && done.at > at);
        if is_archived { None } else { failed(verdict) }
    }

    pub(crate) fn active_items(&self) -> impl Iterator<Item = &database::queries::inbox::Item> {
        self.watches.iter().filter_map(|watch| {
            let can_enter_active = match &watch.phase {
                database::queries::fixes::Phase::Waiting { .. }
                | database::queries::fixes::Phase::Watching(_) => true,
                database::queries::fixes::Phase::Judged { judged, .. } => {
                    let (verdict, at) = settled(judged);
                    let is_archived =
                        self.archived_at(&watch.item).is_some_and(|archived| archived > at);
                    let needs_attention = match verdict {
                        database::types::fixes::FixVerdict::NotFixed
                        | database::types::fixes::FixVerdict::Worse
                        | database::types::fixes::FixVerdict::CantTell => true,
                        database::types::fixes::FixVerdict::Fixed => false,
                    };
                    !is_archived && needs_attention
                },
            };
            can_enter_active.then_some(&watch.item)
        })
    }
}

fn settled(
    judged: &database::queries::fixes::Judged,
) -> (database::types::fixes::FixVerdict, time::OffsetDateTime) {
    judged
        .overruled
        .map_or((judged.verdict, judged.at), |overruled| (overruled.verdict, overruled.at))
}

const fn failed(verdict: database::types::fixes::FixVerdict) -> Option<sentinel::grade::FailedFix> {
    match verdict {
        database::types::fixes::FixVerdict::NotFixed => Some(sentinel::grade::FailedFix::NotFixed),
        database::types::fixes::FixVerdict::Worse => Some(sentinel::grade::FailedFix::Worse),
        database::types::fixes::FixVerdict::Fixed
        | database::types::fixes::FixVerdict::CantTell => None,
    }
}

fn is_put_aside(item: &crate::inbox::item::Item) -> bool {
    match item.state {
        crate::inbox::item::State::Snoozed
        | crate::inbox::item::State::Muted
        | crate::inbox::item::State::Dismissed => true,
        crate::inbox::item::State::Closed => item.note.as_deref() == Some("not planned"),
        crate::inbox::item::State::GotWorse
        | crate::inbox::item::State::NotFixed
        | crate::inbox::item::State::CheckNow
        | crate::inbox::item::State::CantTell
        | crate::inbox::item::State::ReadyForReview
        | crate::inbox::item::State::Suggested
        | crate::inbox::item::State::Held
        | crate::inbox::item::State::Reflect
        | crate::inbox::item::State::Filing
        | crate::inbox::item::State::Filed
        | crate::inbox::item::State::InProgress
        | crate::inbox::item::State::Measuring
        | crate::inbox::item::State::Verifying
        | crate::inbox::item::State::Fixed
        | crate::inbox::item::State::Stopped
        | crate::inbox::item::State::Resolved => false,
    }
}

fn overlay(
    item: &mut crate::inbox::item::Item,
    watch: &database::queries::fixes::Watch,
    archived_at: Option<time::OffsetDateTime>,
    changed_at: time::OffsetDateTime,
) {
    if is_put_aside(item) {
        return;
    }
    let (state, note, at) = match &watch.phase {
        database::queries::fixes::Phase::Waiting { stuck: Some(why) } => {
            (crate::inbox::item::State::CheckNow, (**why).to_owned(), watch.started_at)
        },
        database::queries::fixes::Phase::Waiting { stuck: None } => match &watch.merge {
            Some(merge) => {
                let note = format!("#{} is merged and waits for its deploy", *merge.pull_request);
                (crate::inbox::item::State::Verifying, note, merge.at)
            },
            None if item.state.tray() == crate::inbox::item::Tray::Done
                || item.state == crate::inbox::item::State::Reflect =>
            {
                let note = "someone started it again".to_owned();
                (crate::inbox::item::State::Filed, note, watch.started_at)
            },
            None => return,
        },
        database::queries::fixes::Phase::Watching(deployed) => {
            let note = "the fix runs, and garimpo checks it".to_owned();
            (crate::inbox::item::State::Verifying, note, deployed.at)
        },
        database::queries::fixes::Phase::Judged { judged, .. } => {
            let (verdict, at) = settled(judged);
            if archived_at.is_some_and(|archived| archived > at) {
                item.state = crate::inbox::item::State::Dismissed;
                item.note = Some("archived after its check".to_owned());
                return;
            }
            let state = match verdict {
                database::types::fixes::FixVerdict::Fixed => {
                    let came_back =
                        changed_at > at && item.state.tray() == crate::inbox::item::Tray::NeedsYou;
                    if came_back {
                        return;
                    }
                    crate::inbox::item::State::Fixed
                },
                database::types::fixes::FixVerdict::NotFixed => crate::inbox::item::State::NotFixed,
                database::types::fixes::FixVerdict::Worse => crate::inbox::item::State::GotWorse,
                database::types::fixes::FixVerdict::CantTell => crate::inbox::item::State::CantTell,
            };
            let note = if judged.overruled.is_some() {
                "someone decided it".to_owned()
            } else {
                (*judged.reason).to_owned()
            };
            if let Some(failed) = failed(verdict) {
                item.grade_by(failed.apply(&item.ruled));
            }
            (state, note, at)
        },
    };
    item.state = state;
    item.note = Some(note);
    item.changed_at = item.changed_at.max(at);
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub reading: sentinel::check::Reading,
    pub at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub check: sentinel::check::Check,
    pub at_start: Option<Cell>,
    pub before_deploy: Option<Cell>,
    pub readings: Vec<(&'static str, Cell)>,
    pub verdict: Option<sentinel::check::Verdict>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decided {
    pub verdict: sentinel::check::Verdict,
    pub by_garimpo: sentinel::check::Verdict,
    pub reason: String,
    pub at: time::OffsetDateTime,
    pub is_overruled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tried {
    pub solution: Option<String>,
    pub verdict: sentinel::check::Verdict,
    pub reason: String,
    pub at: time::OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Started,
    Merged,
    Stuck,
    Watching,
    Judged,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Fix {
    pub stage: Stage,
    pub plan: sentinel::check::Plan,
    pub solution: Option<String>,
    pub started_at: time::OffsetDateTime,
    pub repository: Option<String>,
    pub issue_number: Option<database::types::PositiveInteger>,
    pub tried: Vec<Tried>,
    pub pull_request: Option<String>,
    pub pull_request_number: Option<database::types::PositiveInteger>,
    pub merged_at: Option<time::OffsetDateTime>,
    pub deployed_at: Option<time::OffsetDateTime>,
    pub version: Option<String>,
    pub next_look_at: Option<time::OffsetDateTime>,
    pub is_asked: bool,
    pub stuck: Option<String>,
    pub decided: Option<Decided>,
    pub rows: Vec<Row>,
    pub roll_back: Option<String>,
    pub comment: Option<String>,
    pub can_reopen: bool,
}

pub(crate) struct History {
    pub(crate) fix: Option<Fix>,
    pub(crate) tried: Vec<Tried>,
    pub(crate) prompt: Option<String>,
    pub(crate) events: Vec<crate::inbox::detail::Event>,
}

fn decided(watch: &database::queries::fixes::Watch) -> Option<Decided> {
    let database::queries::fixes::Phase::Judged { judged, .. } = &watch.phase else {
        return None;
    };
    let by_garimpo = crate::fixes::verdict_from_db(judged.verdict);
    let overruled = judged.overruled;
    Some(Decided {
        verdict: overruled.map_or(by_garimpo, |found| crate::fixes::verdict_from_db(found.verdict)),
        by_garimpo,
        reason: (*judged.reason).to_owned(),
        at: overruled.map_or(judged.at, |found| found.at),
        is_overruled: overruled.is_some(),
    })
}

pub(crate) fn tried(watches: &[database::queries::fixes::Watch]) -> Vec<Tried> {
    watches
        .iter()
        .filter_map(|watch| {
            let decided = decided(watch)?;
            (decided.verdict != sentinel::check::Verdict::Fixed).then(|| Tried {
                solution: watch.solution.as_ref().map(|title| (**title).to_owned()),
                verdict: decided.verdict,
                reason: decided.reason,
                at: decided.at,
            })
        })
        .take(TRIED_MAX)
        .collect()
}

pub(crate) fn measured(watch: &database::queries::fixes::Watch) -> Option<String> {
    let decided = decided(watch)?;
    let who = if decided.is_overruled { " (a person's verdict)" } else { "" };
    Some(format!("{}{who}. {}", decided.verdict.label(), decided.reason))
}

impl Tried {
    pub(crate) const fn has_failed(&self) -> bool {
        match self.verdict {
            sentinel::check::Verdict::NotFixed | sentinel::check::Verdict::Worse => true,
            sentinel::check::Verdict::Fixed | sentinel::check::Verdict::CantTell => false,
        }
    }
}

pub(crate) fn as_prompt(tried: &[Tried], audience: sentinel::render::Audience) -> Option<String> {
    let is_private = audience == sentinel::render::Audience::Private;
    let lines: Vec<String> = tried
        .iter()
        .filter(|tried| tried.has_failed())
        .map(|tried| {
            let title = tried
                .solution
                .as_deref()
                .filter(|_| audience.explained())
                .unwrap_or("An earlier fix");
            let verdict = tried.verdict.label();
            if is_private {
                format!("- {title}: {verdict}. {}", tried.reason)
            } else {
                format!("- {title}: {verdict}.")
            }
        })
        .collect();
    if lines.is_empty() {
        return None;
    }
    Some(audience.clean(&format!(
        "## Already tried\n\nThese fixes were deployed and checked. Don't repeat them:\n\n{}",
        lines.join("\n")
    )))
}

const fn stage_label(stage: database::types::fixes::FixStage) -> &'static str {
    match stage {
        database::types::fixes::FixStage::Before => AT_START,
        database::types::fixes::FixStage::Waiting => "Waiting for the deploy",
        database::types::fixes::FixStage::BeforeDeploy => BEFORE_DEPLOY,
        database::types::fixes::FixStage::Soon => "Soon after",
        database::types::fixes::FixStage::Hour => "After an hour",
        database::types::fixes::FixStage::Last => "At the end",
        database::types::fixes::FixStage::Asked => "When asked",
    }
}

const fn is_after_deploy(stage: database::types::fixes::FixStage) -> bool {
    match stage {
        database::types::fixes::FixStage::Before
        | database::types::fixes::FixStage::Waiting
        | database::types::fixes::FixStage::BeforeDeploy => false,
        database::types::fixes::FixStage::Soon
        | database::types::fixes::FixStage::Hour
        | database::types::fixes::FixStage::Last
        | database::types::fixes::FixStage::Asked => true,
    }
}

fn table(
    watch: &database::queries::fixes::Watch,
    plan: &sentinel::check::Plan,
    stored: &[database::queries::fixes::Reading],
) -> Vec<Row> {
    let elapsed_at = |at: time::OffsetDateTime| watch.deployed().map(|deployed| at - deployed.at);
    plan.checks
        .iter()
        .enumerate()
        .map(|(position, check)| {
            let of = |round: i16| {
                stored.iter().filter(move |read| {
                    *read.round == round
                        && usize::try_from(*read.position).is_ok_and(|found| found == position)
                })
            };
            let cell = |read: &database::queries::fixes::Reading| Cell {
                reading: crate::fixes::watch::reading_of(read),
                at: read.read_at,
            };
            let at = |round: i16, stage| of(round).find(|read| read.stage == stage).map(cell);
            let at_start = at(0, database::types::fixes::FixStage::Before);
            let before_deploy = at(*watch.round, database::types::fixes::FixStage::BeforeDeploy);
            let mut reads: Vec<_> =
                of(*watch.round).filter(|read| is_after_deploy(read.stage)).collect();
            reads.sort_by_key(|read| read.read_at);
            let verdict = reads.last().and_then(|last| {
                let is_early = last.stage != database::types::fixes::FixStage::Last;
                if is_early && check.role != sentinel::check::Role::Guard {
                    return None;
                }
                let window = time::Duration::minutes(i64::from(check.settles_after_minutes()));
                elapsed_at(last.read_at).filter(|elapsed| *elapsed >= window)?;
                let after = crate::fixes::watch::reading_of(last);
                let measured = sentinel::check::Measured {
                    check,
                    at_start: at_start.as_ref().map(|cell| &cell.reading),
                    before_deploy: before_deploy.as_ref().map(|cell| &cell.reading),
                    after: Some(&after),
                };
                Some(measured.verdict())
            });
            Row {
                check: check.clone(),
                readings: reads.iter().map(|read| (stage_label(read.stage), cell(read))).collect(),
                at_start,
                before_deploy,
                verdict,
            }
        })
        .collect()
}

fn roll_back(
    watch: &database::queries::fixes::Watch,
    events: &[database::queries::fixes::Event],
    target: Option<&crate::fixes::Target>,
) -> String {
    let mut text = match &watch.merge {
        Some(merge) => {
            let repository =
                target.map_or_else(String::new, |target| format!(" of {}", target.repository()));
            let commit = merge
                .commit
                .as_ref()
                .map_or_else(String::new, |commit| format!(" (commit {:.10})", commit.as_str()));
            format!("Roll back pull request #{}{commit}{repository}.", *merge.pull_request)
        },
        None => "garimpo didn't see which change was deployed.".to_owned(),
    };
    let since = watch.deployed().map(|deployed| deployed.at);
    let later: Vec<&str> = events
        .iter()
        .filter(|event| event.kind == database::types::fixes::FixEventKind::DeployedAgain)
        .filter(|event| since.is_some_and(|since| event.at >= since))
        .filter_map(|event| {
            event.version.as_ref().map(database::types::fixes::RunningVersion::as_str)
        })
        .collect();
    if !later.is_empty() {
        text.push_str(" Later versions were deployed during the watch, so look at them too: ");
        text.push_str(&later.join(", "));
        text.push('.');
    }
    text.push_str(" garimpo rolls nothing back itself.");
    text
}

pub(crate) fn comment(
    decided: &Decided,
    rows: &[Row],
    audience: sentinel::render::Audience,
    link: Option<&str>,
) -> String {
    let mut text =
        format!("garimpo checked this fix after its deploy: **{}**.", decided.verdict.label());
    if decided.is_overruled {
        text.push_str(" A person decided this verdict.");
    }
    if audience == sentinel::render::Audience::Private {
        text.push_str("\n\n");
        text.push_str(&decided.reason);
        for row in rows {
            let shown = |cell: Option<&Cell>| match cell.map(|cell| &cell.reading) {
                Some(sentinel::check::Reading::Found(value)) => {
                    sentinel::config::format_value(*value)
                },
                Some(sentinel::check::Reading::Quiet) => "nothing".to_owned(),
                Some(sentinel::check::Reading::Unreadable(_)) | None => "not read".to_owned(),
            };
            let is_read =
                |cell: &&Cell| !matches!(cell.reading, sentinel::check::Reading::Unreadable(_));
            let before = match (row.before_deploy.as_ref().filter(is_read), row.check.before) {
                (None, Some(cited)) => sentinel::config::format_value(cited),
                (before_deploy, _) => shown(before_deploy.or(row.at_start.as_ref())),
            };
            let after = shown(row.readings.last().map(|(_, cell)| cell));
            let measured = format!("\n- {}: {before} before, {after} after", row.check.title);
            text.push_str(&measured);
        }
    }
    if let Some(link) = link {
        text.push_str("\n\n");
        text.push_str(link);
    }
    audience.clean(&text)
}

fn shown(
    event: &database::queries::fixes::Event,
    repository: Option<&str>,
) -> crate::inbox::detail::Event {
    let note = event.note.as_ref().map(|note| (**note).to_owned());
    let version = event
        .version
        .as_ref()
        .map_or_else(String::new, |version| format!(" {version:.10}", version = version.as_str()));
    let mut shown = match event.kind {
        database::types::fixes::FixEventKind::Merged => {
            let number = note.as_deref().unwrap_or_default().trim_start_matches('#').to_owned();
            crate::inbox::detail::Event::new(event.at, format!("Merged in pull request #{number}"))
                .url(repository.map(|repo| format!("https://github.com/{repo}/pull/{number}")))
        },
        database::types::fixes::FixEventKind::Deployed => {
            crate::inbox::detail::Event::new(event.at, format!("Deployed{version}"))
        },
        database::types::fixes::FixEventKind::DeployedAgain => crate::inbox::detail::Event::new(
            event.at,
            format!("Another version was deployed:{version}"),
        ),
        database::types::fixes::FixEventKind::RolledBack => {
            crate::inbox::detail::Event::new(event.at, "The fix was rolled back")
        },
        database::types::fixes::FixEventKind::Stuck => {
            crate::inbox::detail::Event::new(event.at, "garimpo waits for Check now")
        },
        database::types::fixes::FixEventKind::Checked => {
            crate::inbox::detail::Event::new(event.at, "Checked")
        },
        database::types::fixes::FixEventKind::Judged
        | database::types::fixes::FixEventKind::Overruled => {
            let verdict =
                event.verdict.map_or("", |verdict| crate::fixes::verdict_from_db(verdict).label());
            let who = if event.kind == database::types::fixes::FixEventKind::Judged {
                "Verdict"
            } else {
                "Someone changed the verdict to"
            };
            crate::inbox::detail::Event::new(event.at, format!("{who}: {verdict}"))
        },
        database::types::fixes::FixEventKind::Commented => {
            crate::inbox::detail::Event::new(event.at, "The result went to the issue")
        },
        database::types::fixes::FixEventKind::Reopened => {
            crate::inbox::detail::Event::new(event.at, "The issue was reopened")
        },
    };
    if event.kind != database::types::fixes::FixEventKind::Merged {
        shown.text = note;
    }
    if matches!(
        event.kind,
        database::types::fixes::FixEventKind::Overruled
            | database::types::fixes::FixEventKind::Commented
            | database::types::fixes::FixEventKind::Reopened
    ) {
        shown.actor = crate::inbox::detail::Actor::Person(event.admin_user_id);
    }
    shown
}

pub(crate) fn link(base_url: Option<&str>, item: &crate::inbox::item::ItemId) -> Option<String> {
    Some(format!("{}{}", base_url?.trim_end_matches('/'), item.path()))
}

pub(crate) async fn history(
    connection: &mut database::ReadConnection<'_>,
    item: &database::queries::inbox::Item,
    link: Option<&str>,
    config: Option<&std::sync::Arc<sentinel::config::Config>>,
) -> Result<History, database::Error> {
    let watches = database::queries::fixes::watches_of(connection, item).await?;
    let mut history =
        History { fix: None, tried: tried(&watches), prompt: None, events: Vec::new() };
    let Some(latest) = watches.first() else { return Ok(history) };
    let target = crate::fixes::target(connection, item).await?;
    let repository = target.as_ref().map(crate::fixes::Target::repository);
    let mut latest_events = Vec::new();
    for watch in &watches {
        let events = database::queries::fixes::events(connection, watch.id).await?;
        history.events.extend(events.iter().map(|event| shown(event, repository.as_deref())));
        if watch.id == latest.id {
            latest_events = events;
        }
    }
    let visibilities = crate::sentinel::suggestions::Visibilities::load(connection).await?;
    let audience = repository.as_deref().map_or(sentinel::render::Audience::Public, |repository| {
        let known = crate::insights::audience(repository, &visibilities);
        let sentinel = config.filter(|_| {
            matches!(item, database::queries::inbox::Item::Finding(_))
                && known != sentinel::render::Audience::Private
        });
        let declared = sentinel.zip(sentinel::config::Repo::parse(repository).ok());
        match declared {
            Some((config, repo))
                if visibilities.of(&repo).is_none()
                    && config.visibility_for_repo(&repo)
                        == sentinel::config::RepoVisibility::Private =>
            {
                sentinel::render::Audience::Private
            },
            _ => known,
        }
    });
    history.prompt = as_prompt(&history.tried, audience);
    let plan = match crate::fixes::plan_of(latest) {
        Ok(plan) => plan,
        Err(error) => {
            tracing::error!(%error, "the stored plan of a fix is invalid");
            return Ok(history);
        },
    };
    let stored = database::queries::fixes::readings(connection, latest.id).await?;
    let rows = table(latest, &plan, &stored);
    let decided = decided(latest);
    let issue_number = target.as_ref().and_then(|target| target.issue_number);
    let has_issue = issue_number.is_some();
    let stage = match &latest.phase {
        database::queries::fixes::Phase::Waiting { stuck: Some(_) } => Stage::Stuck,
        database::queries::fixes::Phase::Waiting { stuck: None } if latest.merge.is_some() => {
            Stage::Merged
        },
        database::queries::fixes::Phase::Waiting { stuck: None } => Stage::Started,
        database::queries::fixes::Phase::Watching(_) => Stage::Watching,
        database::queries::fixes::Phase::Judged { .. } => Stage::Judged,
    };
    let stuck = match &latest.phase {
        database::queries::fixes::Phase::Waiting { stuck } => {
            stuck.as_ref().map(|why| (**why).to_owned())
        },
        database::queries::fixes::Phase::Watching(_)
        | database::queries::fixes::Phase::Judged { .. } => None,
    };
    let is_worse =
        decided.as_ref().is_some_and(|found| found.verdict == sentinel::check::Verdict::Worse);
    let is_fixed =
        decided.as_ref().is_some_and(|found| found.verdict == sentinel::check::Verdict::Fixed);
    history.fix = Some(Fix {
        stage,
        solution: latest.solution.as_ref().map(|title| (**title).to_owned()),
        started_at: latest.started_at,
        issue_number,
        tried: history.tried.clone(),
        pull_request: latest.merge.as_ref().zip(repository.as_ref()).map(|(merge, repository)| {
            format!("https://github.com/{repository}/pull/{}", *merge.pull_request)
        }),
        repository,
        pull_request_number: latest.merge.as_ref().map(|merge| merge.pull_request),
        merged_at: latest.merge.as_ref().map(|merge| merge.at),
        deployed_at: latest.deployed().map(|deployed| deployed.at),
        version: latest
            .deployed()
            .and_then(|deployed| deployed.version.as_ref())
            .map(|version| version.as_str().to_owned()),
        next_look_at: latest.is_open().then_some(latest.next_look_at),
        is_asked: latest.asked_at.is_some(),
        stuck,
        roll_back: is_worse.then(|| roll_back(latest, &latest_events, target.as_ref())),
        comment: decided
            .as_ref()
            .filter(|_| has_issue)
            .map(|decided| comment(decided, &rows, audience, link)),
        can_reopen: has_issue && decided.is_some() && !is_fixed,
        decided,
        rows,
        plan,
    });
    Ok(history)
}
