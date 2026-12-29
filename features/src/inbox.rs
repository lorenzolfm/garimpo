pub mod deeds;
pub mod detail;
pub(crate) mod fixes;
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

async fn load_summary(pool: &database::Pool) -> Result<Everything, database::Error> {
    let findings =
        pool.read(async move |connection| sources::findings_for_summary(connection).await);
    let insights =
        pool.read(async move |connection| sources::insights_for_summary(connection).await);
    let suggestions =
        pool.read(async move |connection| sources::suggestions_for_summary(connection).await);
    let (findings, insights, suggestions) = tokio::join!(findings, insights, suggestions);
    put_together([
        (item::Kind::Finding, findings),
        (item::Kind::Insight, insights),
        (item::Kind::Suggestion, suggestions),
    ])
}

struct ActNowCandidates {
    items: Vec<item::Item>,
    missing: Vec<item::Kind>,
}

fn put_together_act_now(
    loaded: [(item::Kind, Result<sources::ActNowLoaded, database::Error>); 3],
) -> Result<ActNowCandidates, database::Error> {
    let mut items = Vec::new();
    let mut missing = Vec::new();
    let mut loaded_any = false;
    let mut failure = None;
    for (kind, outcome) in loaded {
        match outcome {
            Ok(loaded) => {
                items.extend(loaded.items);
                loaded_any = true;
            },
            Err(error) => {
                tracing::error!(?kind, %error, "the inbox could not load one of its sources");
                missing.push(kind);
                failure = Some(error);
            },
        }
    }
    if loaded_any {
        Ok(ActNowCandidates { items, missing })
    } else if let Some(error) = failure {
        Err(error)
    } else {
        unreachable!("each source either loads or fails")
    }
}

async fn load_act_now(pool: &database::Pool) -> Result<ActNowCandidates, database::Error> {
    let findings =
        pool.read(async move |connection| sources::findings_for_act_now(connection).await);
    let insights =
        pool.read(async move |connection| sources::insights_for_act_now(connection).await);
    let suggestions =
        pool.read(async move |connection| sources::suggestions_for_act_now(connection).await);
    let (findings, insights, suggestions) = tokio::join!(findings, insights, suggestions);
    let mut candidates = put_together_act_now([
        (item::Kind::Finding, findings),
        (item::Kind::Insight, insights),
        (item::Kind::Suggestion, suggestions),
    ])?;
    if !candidates.missing.contains(&item::Kind::Finding) {
        let present: std::collections::BTreeSet<_> = candidates
            .items
            .iter()
            .filter_map(|item| match &item.id {
                item::ItemId::Finding(fingerprint) => Some(fingerprint.clone()),
                item::ItemId::Insight(_) | item::ItemId::Suggestion(_) => None,
            })
            .collect();
        let missing_copies: Vec<_> = candidates
            .items
            .iter()
            .filter(|item| item.state.tray() != item::Tray::Done)
            .filter_map(|item| item.repeats.as_ref())
            .filter(|fingerprint| !present.contains(*fingerprint))
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        if !missing_copies.is_empty() {
            match pool
                .read(async move |connection| {
                    sources::finding_items_for_act_now_by_fingerprints(connection, &missing_copies)
                        .await
                })
                .await
            {
                Ok(extra) => candidates.items.extend(extra),
                Err(error) => {
                    tracing::error!(
                        kind = ?item::Kind::Finding,
                        %error,
                        "the inbox could not load findings referenced by active insight copies"
                    );
                    candidates.missing.push(item::Kind::Finding);
                },
            }
        }
    }
    Ok(candidates)
}

struct Around {
    paused: bool,
    checks: Vec<crate::checks::SourceCheck>,
    project: Option<String>,
}

async fn load_with_checks(
    pool: &database::Pool,
    asked: Option<crate::mcp::ProjectFilter>,
) -> Result<(Everything, Around), database::Error> {
    let around = pool.read(async move |connection| {
        let project = match &asked {
            Some(asked) => crate::mcp::resolve_project_filter(connection, asked).await?,
            None => None,
        };
        Ok(Around {
            paused: database::queries::sentinel::control(connection).await?.paused(),
            checks: database::queries::source_checks::list(connection).await?,
            project: project.map(|project| project.slug.into_string()),
        })
    });
    let (everything, around) = tokio::join!(load(pool), around);
    Ok((everything?, around?))
}

pub async fn inbox(
    pool: &database::Pool,
    config: Option<&std::sync::Arc<sentinel::config::Config>>,
    query: &view::Query,
) -> Result<Inbox<view::View>, database::Error> {
    let (everything, Around { paused, checks, .. }) = load_with_checks(pool, None).await?;
    let rows = view::rows(everything.items);
    let mut view = view::view(&rows, query, everything.read_at);
    fixes::recommend(pool, config, view.rows_mut()).await?;
    Ok(Inbox { view, missing: everything.missing, is_cut: everything.is_cut, paused, checks })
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

fn slug_of(
    rows: &[view::Row],
    asked: &crate::mcp::ProjectFilter,
    resolved: Option<String>,
) -> Option<String> {
    let crate::mcp::ProjectFilter::Slug(slug) = asked else { return resolved };
    let shown = view::projects(rows).into_iter().find(|shown| *shown == slug.as_str());
    shown.cloned().or(resolved)
}

pub async fn list(
    pool: &database::Pool,
    config: Option<&std::sync::Arc<sentinel::config::Config>>,
    asked: Asked,
) -> Result<ListOutcome, database::Error> {
    let Asked { tray, project, kind, grade, state, skip, take } = asked;
    let (everything, around) = load_with_checks(pool, project.clone()).await?;
    let Around { paused, checks, project: resolved } = around;
    let rows = view::rows(everything.items);
    let project = match project {
        Some(project) => match slug_of(&rows, &project, resolved) {
            Some(slug) => Some(slug),
            None => return Ok(ListOutcome::ProjectNotFound),
        },
        None => None,
    };
    let filter = view::Filter { search: String::new(), project, kind, grade, state };
    let mut view = view::list(&rows, &view::Listing { tray, filter, skip, take });
    fixes::recommend(pool, config, view.rows_mut()).await?;
    Ok(ListOutcome::Listed(Box::new(Inbox {
        view,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxSummary {
    pub summary: view::Summary,
    pub missing: Vec<item::Kind>,
    pub is_cut: bool,
    pub paused: bool,
}

pub async fn count_act_now(pool: &database::Pool) -> Result<ActNow, database::Error> {
    let everything = load_act_now(pool).await?;
    Ok(ActNow {
        problems: view::count_act_now(everything.items),
        is_partial: !everything.missing.is_empty(),
    })
}

pub async fn summary(pool: &database::Pool) -> Result<InboxSummary, database::Error> {
    let paused = pool.read(async move |connection| {
        Ok(database::queries::sentinel::control(connection).await?.paused())
    });
    let (everything, paused) = tokio::join!(load_summary(pool), paused);
    let everything = everything?;
    Ok(InboxSummary {
        summary: view::summary_of(everything.items),
        missing: everything.missing,
        is_cut: everything.is_cut,
        paused: paused?,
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
                    items.extend(
                        sources::copies_of(connection, std::slice::from_ref(fingerprint)).await?,
                    );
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
                let copies =
                    sources::copies_of(connection, std::slice::from_ref(&fingerprint)).await?;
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

pub(crate) async fn grades(
    connection: &mut database::ReadConnection<'_>,
    findings: Vec<database::queries::sentinel::SentinelFinding>,
) -> Result<
    std::collections::BTreeMap<
        database::types::sentinel::SentinelFingerprint,
        sentinel::grade::Grade,
    >,
    database::Error,
> {
    let fingerprints: Vec<_> = findings.iter().map(|row| row.fingerprint.clone()).collect();
    let mut items = sources::finding_items(connection, findings).await?;
    items.extend(sources::copies_of(connection, &fingerprints).await?);
    let members = view::rows(items).into_iter().flat_map(|row| row.members);
    Ok(members
        .filter_map(|item| match item.id {
            item::ItemId::Finding(fingerprint) => Some((fingerprint, item.grade)),
            item::ItemId::Insight(_) | item::ItemId::Suggestion(_) => None,
        })
        .collect())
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
