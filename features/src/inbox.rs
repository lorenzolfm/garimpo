pub mod deeds;
pub mod detail;
pub mod item;
pub(crate) mod past;
pub mod problem;
pub(crate) mod sources;
pub mod view;

#[derive(Debug, Clone, PartialEq)]
pub struct Inbox<V> {
    pub view: V,
    pub missing: Vec<item::Kind>,
    pub is_cut: bool,
    pub paused: bool,
    pub checks: Vec<crate::checks::SourceCheck>,
}

struct Everything {
    items: Vec<item::Item>,
    missing: Vec<item::Kind>,
    is_cut: bool,
    read_at: time::OffsetDateTime,
}

fn put_together(
    loaded: [(item::Kind, Result<sources::Loaded, database::Error>); 3],
) -> Result<Everything, database::Error> {
    let mut items = Vec::new();
    let mut missing = Vec::new();
    let mut is_cut = false;
    let mut last_read = None;
    let mut failure = None;
    for (kind, outcome) in loaded {
        match outcome {
            Ok(loaded) => {
                items.extend(loaded.items);
                is_cut |= loaded.is_cut;
                last_read = last_read.max(Some(loaded.read_at));
            },
            Err(error) => {
                tracing::error!(?kind, %error, "the inbox could not load one of its sources");
                missing.push(kind);
                failure = Some(error);
            },
        }
    }
    match (last_read, failure) {
        (Some(read_at), _) => Ok(Everything { items, missing, is_cut, read_at }),
        (None, Some(error)) => Err(error),
        (None, None) => unreachable!("each source either loads or fails"),
    }
}

async fn load(pool: &database::Pool) -> Result<Everything, database::Error> {
    let findings = pool.read(async move |connection| sources::findings(connection).await);
    let insights = pool.read(async move |connection| sources::insights(connection).await);
    let suggestions = pool.read(async move |connection| sources::suggestions(connection).await);
    let (findings, insights, suggestions) = tokio::join!(findings, insights, suggestions);
    put_together([
        (item::Kind::Finding, findings),
        (item::Kind::Insight, insights),
        (item::Kind::Suggestion, suggestions),
    ])
}

async fn load_with_checks(
    pool: &database::Pool,
) -> Result<(Everything, bool, Vec<crate::checks::SourceCheck>), database::Error> {
    let around = pool.read(async move |connection| {
        let paused = database::queries::sentinel::control(connection).await?.paused();
        Ok((paused, database::queries::source_checks::list(connection).await?))
    });
    let (everything, around) = tokio::join!(load(pool), around);
    let (everything, (paused, checks)) = (everything?, around?);
    Ok((everything, paused, checks))
}

pub async fn inbox(
    pool: &database::Pool,
    query: &view::Query,
) -> Result<Inbox<view::View>, database::Error> {
    let (everything, paused, checks) = load_with_checks(pool).await?;
    let rows = view::rows(everything.items);
    Ok(Inbox {
        view: view::view(&rows, query, everything.read_at),
        missing: everything.missing,
        is_cut: everything.is_cut,
        paused,
        checks,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub tray: item::Tray,
    pub project: Option<crate::mcp::ProjectFilter>,
    pub kind: Option<item::Kind>,
    pub grade: Option<sentinel::grade::Grade>,
    pub state: Option<item::State>,
    pub skip: usize,
    pub take: std::num::NonZeroUsize,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum ListOutcome {
    Listed(Box<Inbox<view::Listed>>),
    ProjectNotFound,
}

async fn slug_of(
    pool: &database::Pool,
    rows: &[view::Row],
    asked: crate::mcp::ProjectFilter,
) -> Result<Option<String>, database::Error> {
    if let crate::mcp::ProjectFilter::Slug(slug) = &asked
        && let Some(shown) = view::projects(rows).into_iter().find(|shown| *shown == slug.as_str())
    {
        return Ok(Some(shown.clone()));
    }
    let project = pool
        .read(async move |connection| crate::mcp::resolve_project_filter(connection, &asked).await)
        .await?;
    Ok(project.map(|project| project.slug.into_string()))
}

pub async fn list(pool: &database::Pool, asked: Asked) -> Result<ListOutcome, database::Error> {
    let Asked { tray, project, kind, grade, state, skip, take } = asked;
    let (everything, paused, checks) = load_with_checks(pool).await?;
    let rows = view::rows(everything.items);
    let project = match project {
        Some(project) => match slug_of(pool, &rows, project).await? {
            Some(slug) => Some(slug),
            None => return Ok(ListOutcome::ProjectNotFound),
        },
        None => None,
    };
    let filter = view::Filter { search: String::new(), project, kind, grade, state };
    Ok(ListOutcome::Listed(Box::new(Inbox {
        view: view::list(&rows, &view::Listing { tray, filter, skip, take }),
        missing: everything.missing,
        is_cut: everything.is_cut,
        paused,
        checks,
    })))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActNow {
    pub problems: u32,
    pub is_partial: bool,
}

pub async fn count_act_now(pool: &database::Pool) -> Result<ActNow, database::Error> {
    let everything = load(pool).await?;
    let rows = view::rows(everything.items);
    Ok(ActNow {
        problems: view::count_problems(view::act_now(&rows)),
        is_partial: !everything.missing.is_empty(),
    })
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum SetGradeOutcome {
    Set { grade: sentinel::grade::Grade, reason: String },
    NotFound,
}

async fn find(
    connection: &mut database::ReadConnection<'_>,
    id: &item::ItemId,
) -> Result<Option<(database::queries::inbox::Item, Vec<item::Item>)>, database::Error> {
    Ok(match id {
        item::ItemId::Finding(fingerprint) => {
            match database::queries::sentinel::get_finding(connection, fingerprint).await? {
                Some(row) => {
                    let mut items = sources::finding_items(connection, vec![row]).await?;
                    items.extend(sources::copies_of(connection, fingerprint).await?);
                    Some((database::queries::inbox::Item::Finding(fingerprint.clone()), items))
                },
                None => None,
            }
        },
        item::ItemId::Insight(id) => {
            let found =
                database::queries::insights::get_insight_with_project(connection, *id).await?;
            let Some(found) = found else { return Ok(None) };
            let mut items = sources::insight_items(connection, vec![*found.insight]).await?;
            if let Some(fingerprint) = items.first().and_then(|item| item.repeats.clone())
                && let Some(row) =
                    database::queries::sentinel::get_finding(connection, &fingerprint).await?
            {
                items.extend(sources::finding_items(connection, vec![row]).await?);
                let copies = sources::copies_of(connection, &fingerprint).await?;
                items.extend(
                    copies.into_iter().filter(|copy| copy.id != item::ItemId::Insight(*id)),
                );
            }
            Some((database::queries::inbox::Item::Insight(*id), items))
        },
        item::ItemId::Suggestion(public_id) => {
            match database::queries::suggestions::get(connection, *public_id).await? {
                Some(detail) => Some((
                    database::queries::inbox::Item::Suggestion(detail.listed.suggestion.id),
                    sources::suggestion_items(connection, vec![detail.listed]).await?,
                )),
                None => None,
            }
        },
    })
}

struct Picked {
    item: item::Item,
    follows: Option<database::queries::inbox::Item>,
}

fn pick(items: Vec<item::Item>, id: &item::ItemId) -> Option<Picked> {
    let row = view::rows(items).into_iter().find(|row| row.has(|item| item.id == *id))?;
    let follows = row.members.iter().find_map(|member| match &member.id {
        item::ItemId::Finding(fingerprint) if member.id != *id => {
            Some(database::queries::inbox::Item::Finding(fingerprint.clone()))
        },
        item::ItemId::Finding(_) | item::ItemId::Insight(_) | item::ItemId::Suggestion(_) => None,
    });
    let item = row.members.into_iter().find(|member| member.id == *id)?;
    Some(Picked { item, follows })
}

pub async fn set_grade(
    pool: &database::Pool,
    id: item::ItemId,
    chosen: Option<sentinel::grade::Grade>,
    by: deeds::By,
) -> Result<SetGradeOutcome, database::Error> {
    pool.write(async move |connection| {
        let Some((stored, items)) = find(connection, &id).await? else {
            return Ok(SetGradeOutcome::NotFound);
        };
        let Some(before) = pick(items, &id) else { return Ok(SetGradeOutcome::NotFound) };
        let admin = deeds::admin(connection, by).await?;
        database::queries::inbox::insert_regrade(
            connection,
            before.follows.as_ref().unwrap_or(&stored),
            item::to_db(before.item.ruled.grade),
            chosen.map(item::to_db),
            admin,
        )
        .await?;
        let after = find(connection, &id).await?.and_then(|(_, items)| pick(items, &id));
        Ok(after.map_or(SetGradeOutcome::NotFound, |after| SetGradeOutcome::Set {
            grade: after.item.grade,
            reason: after.item.reason,
        }))
    })
    .await
}

#[cfg(test)]
mod tests;
