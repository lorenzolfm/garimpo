pub mod deeds;
pub mod detail;
pub mod item;
pub(crate) mod sources;
pub mod view;

#[derive(Debug, Clone, PartialEq)]
pub struct Inbox<V> {
    pub view: V,
    pub missing: Vec<item::Kind>,
    pub is_cut: bool,
    pub checks: Vec<crate::checks::SourceCheck>,
}

async fn load(pool: &database::Pool) -> Result<sources::Loaded, database::Error> {
    pool.read(async |connection| sources::insights(connection).await).await
}

async fn load_summary(pool: &database::Pool) -> Result<sources::Loaded, database::Error> {
    pool.read(async |connection| sources::insights_for_summary(connection).await).await
}
struct Around {
    checks: Vec<crate::checks::SourceCheck>,
    project: Option<String>,
}

async fn load_with_checks(
    pool: &database::Pool,
    asked: Option<crate::mcp::ProjectFilter>,
) -> Result<(sources::Loaded, Around), database::Error> {
    let around = pool.read(async move |connection| {
        let project = match &asked {
            Some(asked) => crate::mcp::resolve_project_filter(connection, asked).await?,
            None => None,
        };
        Ok(Around {
            checks: database::queries::source_checks::list(connection).await?,
            project: project.map(|project| project.slug.into_string()),
        })
    });
    let (everything, around) = tokio::join!(load(pool), around);
    Ok((everything?, around?))
}

pub async fn inbox(
    pool: &database::Pool,
    query: &view::Query,
) -> Result<Inbox<view::View>, database::Error> {
    let (everything, Around { checks, .. }) = load_with_checks(pool, None).await?;
    let rows = view::rows(everything.items);
    let view = view::view(&rows, query, everything.read_at);
    Ok(Inbox { view, missing: Vec::new(), is_cut: everything.is_cut, checks })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub tray: item::Tray,
    pub project: Option<crate::mcp::ProjectFilter>,
    pub kind: Option<item::Kind>,
    pub grade: Option<crate::grade::Grade>,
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

fn slug_of(
    rows: &[view::Row],
    asked: &crate::mcp::ProjectFilter,
    resolved: Option<String>,
) -> Option<String> {
    let crate::mcp::ProjectFilter::Slug(slug) = asked else { return resolved };
    let shown = view::projects(rows).into_iter().find(|shown| *shown == slug.as_str());
    shown.cloned().or(resolved)
}

pub async fn list(pool: &database::Pool, asked: Asked) -> Result<ListOutcome, database::Error> {
    let Asked { tray, project, kind, grade, state, skip, take } = asked;
    let (everything, around) = load_with_checks(pool, project.clone()).await?;
    let Around { checks, project: resolved } = around;
    let rows = view::rows(everything.items);
    let project = match project {
        Some(project) => match slug_of(&rows, &project, resolved) {
            Some(slug) => Some(slug),
            None => return Ok(ListOutcome::ProjectNotFound),
        },
        None => None,
    };
    let filter = view::Filter { search: String::new(), project, kind, grade, state };
    let view = view::list(&rows, &view::Listing { tray, filter, skip, take });
    Ok(ListOutcome::Listed(Box::new(Inbox {
        view,
        missing: Vec::new(),
        is_cut: everything.is_cut,
        checks,
    })))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActNow {
    pub problems: u32,
    pub is_partial: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxSummary {
    pub summary: view::Summary,
    pub missing: Vec<item::Kind>,
    pub is_cut: bool,
}

pub async fn count_act_now(pool: &database::Pool) -> Result<ActNow, database::Error> {
    let everything =
        pool.read(async |connection| sources::insights_for_act_now(connection).await).await?;
    Ok(ActNow { problems: view::count_act_now(everything.items), is_partial: everything.is_cut })
}

pub async fn summary(pool: &database::Pool) -> Result<InboxSummary, database::Error> {
    let everything = load_summary(pool).await?;
    Ok(InboxSummary {
        summary: view::summary_of(everything.items),
        missing: Vec::new(),
        is_cut: everything.is_cut,
    })
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum SetGradeOutcome {
    Set { grade: crate::grade::Grade, reason: String },
    NotFound,
}

async fn find(
    connection: &mut database::ReadConnection<'_>,
    id: &item::ItemId,
) -> Result<Option<(database::queries::inbox::Item, Vec<item::Item>)>, database::Error> {
    Ok(match id {
        item::ItemId::Insight(id) => {
            let found =
                database::queries::insights::get_insight_with_project(connection, *id).await?;
            let Some(found) = found else { return Ok(None) };
            let items = sources::insight_items(connection, vec![*found.insight]).await?;
            Some((database::queries::inbox::Item::Insight(*id), items))
        },
    })
}

struct Picked {
    item: item::Item,
}

fn pick(items: Vec<item::Item>, id: &item::ItemId) -> Option<Picked> {
    let row = view::rows(items).into_iter().find(|row| row.has(|item| item.id == *id))?;
    let item = row.members.into_iter().find(|member| member.id == *id)?;
    Some(Picked { item })
}

pub async fn set_grade(
    pool: &database::Pool,
    id: item::ItemId,
    chosen: Option<crate::grade::Grade>,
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
            &stored,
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
