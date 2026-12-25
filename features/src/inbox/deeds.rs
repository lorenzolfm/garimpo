pub const NOTE_CHARS_MAX: usize = 1_000;

pub type By = Option<database::types::Uuidv7>;

pub(crate) async fn admin(
    connection: &mut database::ReadConnection<'_>,
    by: By,
) -> Result<Option<database::types::AdminUserId>, database::Error> {
    let Some(public_id) = by else {
        return Ok(None);
    };
    let found = database::queries::admin_users::find_by_public_id(connection, public_id).await?;
    Ok(found.map(|admin| admin.id))
}

pub(crate) async fn record(
    connection: &mut database::WriteConnection<'_>,
    item: &database::queries::inbox::Item,
    deed: &database::queries::inbox::Deed,
    note: Option<&database::types::NonEmptyText>,
    by: By,
) -> Result<(), database::Error> {
    let admin = admin(connection, by).await?;
    database::queries::inbox::insert_deed(connection, item, deed, note, admin).await
}

pub(crate) async fn stored(
    connection: &mut database::ReadConnection<'_>,
    id: &crate::inbox::item::ItemId,
) -> Result<Option<database::queries::inbox::Item>, database::Error> {
    Ok(match id {
        crate::inbox::item::ItemId::Finding(fingerprint) => {
            database::queries::sentinel::get_finding(connection, fingerprint)
                .await?
                .map(|row| database::queries::inbox::Item::Finding(row.fingerprint))
        },
        crate::inbox::item::ItemId::Insight(id) => {
            database::queries::insights::get_insight_with_project(connection, *id)
                .await?
                .map(|found| database::queries::inbox::Item::Insight(found.insight.id))
        },
        crate::inbox::item::ItemId::Suggestion(public_id) => {
            database::queries::suggestions::get(connection, *public_id).await?.map(|detail| {
                database::queries::inbox::Item::Suggestion(detail.listed.suggestion.id)
            })
        },
    })
}

#[must_use]
pub const fn reason_text(reason: database::types::inbox::ArchiveReason) -> &'static str {
    match reason {
        database::types::inbox::ArchiveReason::NotWorthIt => "Not worth it",
        database::types::inbox::ArchiveReason::Expected => "Expected",
        database::types::inbox::ArchiveReason::Wrong => "Wrong",
    }
}

#[must_use]
pub fn hearted_at(newest_first: &[database::queries::inbox::Done]) -> Option<time::OffsetDateTime> {
    newest_first
        .iter()
        .find_map(|done| match done.deed {
            database::queries::inbox::Deed::Heart => Some(Some(done.at)),
            database::queries::inbox::Deed::Unheart => Some(None),
            database::queries::inbox::Deed::Start
            | database::queries::inbox::Deed::Archive(_)
            | database::queries::inbox::Deed::Snooze
            | database::queries::inbox::Deed::Unmute => None,
        })
        .flatten()
}

#[must_use]
pub fn is_hearted(newest_first: &[database::queries::inbox::Done]) -> bool {
    hearted_at(newest_first).is_some()
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeedOutcome {
    Done,
    NotFound,
    NotNow(&'static str),
}

pub async fn set_heart(
    pool: &database::Pool,
    id: crate::inbox::item::ItemId,
    hearted: bool,
    by: By,
) -> Result<DeedOutcome, database::Error> {
    pool.write(async move |connection| {
        let Some(item) = stored(connection, &id).await? else {
            return Ok(DeedOutcome::NotFound);
        };
        let deeds = database::queries::inbox::deeds_of(connection, &item).await?;
        if is_hearted(&deeds) != hearted {
            let deed = if hearted {
                database::queries::inbox::Deed::Heart
            } else {
                database::queries::inbox::Deed::Unheart
            };
            record(connection, &item, &deed, None, by).await?;
        }
        Ok(DeedOutcome::Done)
    })
    .await
}

fn joined(
    reason: database::types::inbox::ArchiveReason,
    note: Option<&database::types::NonEmptyText>,
) -> String {
    let reason = reason_text(reason);
    note.map_or_else(|| reason.to_owned(), |note| format!("{reason}: {}", &**note))
}

pub async fn archive(
    pool: &database::Pool,
    id: crate::inbox::item::ItemId,
    reason: database::types::inbox::ArchiveReason,
    note: Option<database::types::NonEmptyText>,
    by: By,
) -> Result<DeedOutcome, database::Error> {
    pool.write(async move |connection| {
        let Some(item) = stored(connection, &id).await? else {
            return Ok(DeedOutcome::NotFound);
        };
        let text = joined(reason, note.as_ref());
        let is_checked = database::queries::fixes::watches_of(connection, &item)
            .await?
            .first()
            .is_some_and(|watch| !watch.is_open());
        match &id {
            crate::inbox::item::ItemId::Finding(fingerprint) => {
                let text = crate::sentinel::non_empty(&text)
                    .unwrap_or_else(|| unreachable!("each reason has a name"));
                match crate::sentinel::mute(connection, fingerprint, &text).await? {
                    crate::sentinel::MuteOutcome::Muted { .. } => {},
                    crate::sentinel::MuteOutcome::NotFound => return Ok(DeedOutcome::NotFound),
                }
            },
            crate::inbox::item::ItemId::Insight(id) => {
                match database::queries::insights::dismiss_insight(connection, *id).await? {
                    database::queries::insights::DismissInsightOutcome::Dismissed(_) => {},
                    database::queries::insights::DismissInsightOutcome::NotOpen if is_checked => {},
                    database::queries::insights::DismissInsightOutcome::NotOpen => {
                        return Ok(DeedOutcome::NotNow("this insight isn't open"));
                    },
                }
            },
            crate::inbox::item::ItemId::Suggestion(public_id) => {
                let text = crate::analyses::verify::prose(&text)
                    .unwrap_or_else(|| unreachable!("each reason has a name"));
                match database::queries::suggestions::dismiss(connection, *public_id, &text).await?
                {
                    database::queries::suggestions::AnswerOutcome::Answered => {},
                    database::queries::suggestions::AnswerOutcome::NotFound => {
                        return Ok(DeedOutcome::NotFound);
                    },
                    database::queries::suggestions::AnswerOutcome::WrongState(_) if is_checked => {
                    },
                    database::queries::suggestions::AnswerOutcome::WrongState(_) => {
                        return Ok(DeedOutcome::NotNow("this suggestion isn't new"));
                    },
                    database::queries::suggestions::AnswerOutcome::BeingStarted => {
                        return Ok(DeedOutcome::NotNow("someone is starting it now"));
                    },
                }
            },
        }
        let deed = database::queries::inbox::Deed::Archive(reason);
        record(connection, &item, &deed, note.as_ref(), by).await?;
        Ok(DeedOutcome::Done)
    })
    .await
}

pub async fn snooze(
    pool: &database::Pool,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    length: time::Duration,
    by: By,
) -> Result<DeedOutcome, database::Error> {
    assert!(length.is_positive() && length <= crate::sentinel::suggestions::SNOOZE_MAX);
    pool.write(async move |connection| {
        let until = connection.now().get() + length;
        match crate::sentinel::suggestions::snooze(connection, &fingerprint, until).await? {
            crate::sentinel::suggestions::SnoozeOutcome::Snoozed { .. } => {},
            crate::sentinel::suggestions::SnoozeOutcome::NotFound => {
                return Ok(DeedOutcome::NotFound);
            },
        }
        let item = database::queries::inbox::Item::Finding(fingerprint.clone());
        let deed = database::queries::inbox::Deed::Snooze;
        record(connection, &item, &deed, None, by).await?;
        Ok(DeedOutcome::Done)
    })
    .await
}

pub async fn unmute(
    pool: &database::Pool,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    by: By,
) -> Result<DeedOutcome, database::Error> {
    pool.write(async move |connection| {
        match crate::sentinel::unmute(connection, &fingerprint).await? {
            crate::sentinel::UnmuteOutcome::Unmuted => {},
            crate::sentinel::UnmuteOutcome::NotMuted => {
                return Ok(DeedOutcome::NotNow("this finding isn't muted"));
            },
            crate::sentinel::UnmuteOutcome::NotFound => return Ok(DeedOutcome::NotFound),
        }
        let item = database::queries::inbox::Item::Finding(fingerprint.clone());
        let deed = database::queries::inbox::Deed::Unmute;
        record(connection, &item, &deed, None, by).await?;
        Ok(DeedOutcome::Done)
    })
    .await
}

#[cfg(test)]
mod tests {
    fn done(deed: database::queries::inbox::Deed) -> database::queries::inbox::Done {
        database::queries::inbox::Done {
            item: database::queries::inbox::Item::Insight(1.try_into().unwrap()),
            deed,
            note: None,
            admin: None,
            at: time::OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn the_newest_heart_counts_and_other_deeds_leave_it_alone() {
        let (heart, unheart) =
            (database::queries::inbox::Deed::Heart, database::queries::inbox::Deed::Unheart);
        let start = database::queries::inbox::Deed::Start;
        assert!(!super::is_hearted(&[]));
        assert!(super::is_hearted(&[done(start.clone()), done(heart.clone())]));
        assert!(!super::is_hearted(&[done(unheart), done(heart.clone())]));

        let liked_at = time::OffsetDateTime::UNIX_EPOCH + time::Duration::DAY;
        let archived = database::queries::inbox::Done {
            at: liked_at + time::Duration::DAY,
            ..done(database::queries::inbox::Deed::Archive(
                database::types::inbox::ArchiveReason::Expected,
            ))
        };
        let liked = database::queries::inbox::Done { at: liked_at, ..done(heart) };
        assert_eq!(super::hearted_at(&[archived, liked]), Some(liked_at));
    }
}
