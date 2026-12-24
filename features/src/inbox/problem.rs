pub const STARTED: &str =
    "Someone already started this problem in another item. Follow that one instead.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Other {
    pub id: crate::inbox::item::ItemId,
    pub title: String,
    pub is_under_way: bool,
}

pub(super) fn is_under_way(
    item: &crate::inbox::item::Item,
    seen_from: Option<&crate::inbox::item::Item>,
) -> bool {
    if item.state.tray() == crate::inbox::item::Tray::InFlight {
        return true;
    }
    item.is_started_copy() && !seen_from.is_some_and(crate::inbox::item::Item::is_started_copy)
}

pub(super) fn covered_by(
    items: &[crate::inbox::item::Item],
    id: &crate::inbox::item::ItemId,
) -> Option<database::types::sentinel::SentinelFingerprint> {
    let copy = items.iter().find(|item| item.id == *id)?;
    let is_answered =
        copy.issue_url.is_some() || copy.state == crate::inbox::item::State::Dismissed;
    let finding = copy.repeats.as_ref().filter(|_| !is_answered)?;
    let shown = crate::inbox::item::ItemId::Finding(finding.clone());
    items.iter().any(|item| item.id == shown).then(|| finding.clone())
}

pub(super) async fn others_among(
    connection: &mut database::ReadConnection<'_>,
    items: &[crate::inbox::item::Item],
    id: &crate::inbox::item::ItemId,
) -> Result<Vec<Other>, database::Error> {
    let seen_from = items.iter().find(|item| item.id == *id);
    let mut others = Vec::new();
    for item in items.iter().filter(|item| item.id != *id) {
        let is_under_way =
            is_under_way(item, seen_from) || is_open_on_github(connection, item).await?;
        others.push(Other { id: item.id.clone(), title: item.title.clone(), is_under_way });
    }
    others.sort_by_key(|other| !other.is_under_way);
    Ok(others)
}

async fn is_open_on_github(
    connection: &mut database::ReadConnection<'_>,
    item: &crate::inbox::item::Item,
) -> Result<bool, database::Error> {
    let crate::inbox::item::ItemId::Finding(fingerprint) = &item.id else {
        return Ok(false);
    };
    if crate::sentinel::is_filing(connection, fingerprint).await? {
        return Ok(true);
    }
    let hides_its_issue = matches!(
        item.state,
        crate::inbox::item::State::Snoozed | crate::inbox::item::State::Suggested
    );
    if !hides_its_issue {
        return Ok(false);
    }
    let row = database::queries::sentinel::get_finding(connection, fingerprint).await?;
    Ok(row.is_some_and(|row| {
        matches!(
            row.state,
            database::types::sentinel::SentinelFindingState::Open
                | database::types::sentinel::SentinelFindingState::Quiet
        )
    }))
}

pub(crate) async fn is_started_elsewhere(
    connection: &mut database::ReadConnection<'_>,
    id: &crate::inbox::item::ItemId,
) -> Result<bool, database::Error> {
    let Some((_, items)) = crate::inbox::find(connection, id).await? else {
        return Ok(false);
    };
    Ok(others_among(connection, &items, id).await?.iter().any(|other| other.is_under_way))
}
