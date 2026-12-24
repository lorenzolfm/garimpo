pub mod item;
mod sources;
pub mod view;

#[derive(Debug, Clone, PartialEq)]
pub struct Inbox {
    pub view: view::View,
    pub missing: Vec<item::Kind>,
    pub is_cut: bool,
    pub paused: bool,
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

async fn load(
    pool: &database::Pool,
    scope: sources::Scope,
) -> Result<(Everything, bool), database::Error> {
    let findings = pool.read(async move |connection| {
        let paused = database::queries::sentinel::control(connection).await?.paused();
        Ok((sources::findings(connection, scope).await?, paused))
    });
    let insights = pool.read(async move |connection| sources::insights(connection, scope).await);
    let suggestions =
        pool.read(async move |connection| sources::suggestions(connection, scope).await);
    let (findings, insights, suggestions) = tokio::join!(findings, insights, suggestions);
    let paused = findings.as_ref().is_ok_and(|(_, paused)| *paused);
    let everything = put_together([
        (item::Kind::Finding, findings.map(|(loaded, _)| loaded)),
        (item::Kind::Insight, insights),
        (item::Kind::Suggestion, suggestions),
    ])?;
    Ok((everything, paused))
}

pub async fn inbox(pool: &database::Pool, query: &view::Query) -> Result<Inbox, database::Error> {
    let (everything, paused) = load(pool, sources::Scope::Everything).await?;
    let rows = view::rows(everything.items);
    Ok(Inbox {
        view: view::view(&rows, query, everything.read_at),
        missing: everything.missing,
        is_cut: everything.is_cut,
        paused,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActNow {
    pub rows: u32,
    pub is_partial: bool,
}

pub async fn count_act_now(pool: &database::Pool) -> Result<ActNow, database::Error> {
    let (everything, _) = load(pool, sources::Scope::Active).await?;
    let rows = view::rows(everything.items);
    Ok(ActNow {
        rows: u32::try_from(view::act_now(&rows).len()).unwrap_or(u32::MAX),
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
                Some(row) => Some((
                    database::queries::inbox::Item::Finding(fingerprint.clone()),
                    sources::finding_items(connection, vec![row]).await?,
                )),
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

fn pick(items: Vec<item::Item>, id: &item::ItemId) -> Option<item::Item> {
    view::rows(items).into_iter().flat_map(|row| row.members).find(|item| item.id == *id)
}

pub async fn set_grade(
    pool: &database::Pool,
    id: item::ItemId,
    chosen: Option<sentinel::grade::Grade>,
) -> Result<SetGradeOutcome, database::Error> {
    pool.write(async move |connection| {
        let Some((stored, items)) = find(connection, &id).await? else {
            return Ok(SetGradeOutcome::NotFound);
        };
        let Some(before) = pick(items, &id) else { return Ok(SetGradeOutcome::NotFound) };
        database::queries::inbox::insert_regrade(
            connection,
            &stored,
            item::to_db(before.ruled.grade),
            chosen.map(item::to_db),
        )
        .await?;
        let after = find(connection, &id).await?.and_then(|(_, items)| pick(items, &id));
        Ok(after.map_or(SetGradeOutcome::NotFound, |item| SetGradeOutcome::Set {
            grade: item.grade,
            reason: item.reason,
        }))
    })
    .await
}

#[cfg(test)]
mod tests;
