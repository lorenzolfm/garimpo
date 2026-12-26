#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Best {
    Investigation,
    Explanation,
    Rules,
}

impl Best {
    pub(crate) fn of(
        audience: sentinel::render::Audience,
        active_since: time::OffsetDateTime,
        investigated_at: Option<time::OffsetDateTime>,
        is_explained: bool,
    ) -> Self {
        if !audience.explained() {
            return Self::Rules;
        }
        match investigated_at {
            Some(at) if at >= active_since || !is_explained => Self::Investigation,
            Some(_) | None if is_explained => Self::Explanation,
            Some(_) | None => Self::Rules,
        }
    }
}

struct Asked {
    id: crate::inbox::item::ItemId,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    signal: crate::inbox::item::Signal,
}

struct Stored {
    visibilities: crate::sentinel::suggestions::Visibilities,
    explanations: Vec<database::queries::inbox::Explained>,
    investigations: Vec<database::queries::inbox::Solved>,
}

fn audience(
    config: Option<&sentinel::config::Config>,
    signal: &crate::inbox::item::Signal,
    visibilities: &crate::sentinel::suggestions::Visibilities,
) -> sentinel::render::Audience {
    let Some(config) = config else {
        return sentinel::render::Audience::Public;
    };
    let repo = signal
        .filed_in
        .clone()
        .unwrap_or_else(|| config.route_finding(&signal.finding).repo.clone());
    config.audience(&signal.finding, &repo, visibilities.of(&repo))
}

fn stored_fix(
    asked: &Asked,
    config: Option<&sentinel::config::Config>,
    stored: &Stored,
) -> Option<String> {
    if sentinel::problem::is_settled_by_rules(&asked.signal.finding) {
        return None;
    }
    let audience = audience(config, &asked.signal, &stored.visibilities);
    let title = |solutions: &[sentinel::solution::Solution]| {
        solutions.first().map(|solution| solution.title.clone())
    };
    let explained = stored
        .explanations
        .iter()
        .find(|row| row.fingerprint == asked.fingerprint)
        .and_then(|row| {
            crate::sentinel::suggestions::Explained::for_audience(&row.explanation_json, audience)
        })
        .and_then(|explanation| title(explanation.solutions()));
    let investigated =
        stored.investigations.iter().find(|row| row.fingerprint == asked.fingerprint).and_then(
            |row| {
                let solutions =
                    crate::sentinel::investigation::stored_solutions(row.solutions_json.clone());
                Some((title(&solutions)?, row.finished_at))
            },
        );
    let investigated_at = investigated.as_ref().map(|(_, at)| *at);
    let active_since = asked.signal.active_since;
    match Best::of(audience, active_since, investigated_at, explained.is_some()) {
        Best::Investigation => investigated.map(|(title, _)| title),
        Best::Explanation => explained,
        Best::Rules => None,
    }
}

pub(super) async fn recommend(
    pool: &database::Pool,
    config: Option<&std::sync::Arc<sentinel::config::Config>>,
    rows: Vec<&mut crate::inbox::view::Row>,
) -> Result<(), database::Error> {
    let asked: Vec<Asked> = rows
        .iter()
        .flat_map(|row| &row.members)
        .filter_map(|item| match (&item.id, &item.signal) {
            (crate::inbox::item::ItemId::Finding(fingerprint), Some(signal)) => Some(Asked {
                id: item.id.clone(),
                fingerprint: fingerprint.clone(),
                signal: signal.clone(),
            }),
            _ => None,
        })
        .take(usize::from(database::queries::inbox::FIXES_MAX.get()))
        .collect();
    if asked.is_empty() {
        return Ok(());
    }
    let fingerprints: Vec<_> = asked.iter().map(|asked| asked.fingerprint.clone()).collect();
    let stored = pool
        .read(async move |connection| {
            let investigations =
                database::queries::inbox::last_investigations(connection, &fingerprints).await?;
            Ok(Stored {
                visibilities: crate::sentinel::suggestions::Visibilities::load(connection).await?,
                explanations: database::queries::inbox::last_explanations(
                    connection,
                    &fingerprints,
                )
                .await?,
                investigations,
            })
        })
        .await?;
    let config = config.map(std::sync::Arc::as_ref);
    let fixes = asked
        .into_iter()
        .filter_map(|asked| Some((asked.id.clone(), stored_fix(&asked, config, &stored)?)))
        .collect();
    for row in rows {
        row.recommend(&fixes);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_newest_answer_about_this_time_wins_and_the_rules_fill_in() {
        let since = time::OffsetDateTime::UNIX_EPOCH + time::Duration::days(10);
        let (before, after) = (since - time::Duration::HOUR, since + time::Duration::HOUR);
        let private = sentinel::render::Audience::Private;
        let best = |investigated, is_explained| {
            crate::inbox::fixes::Best::of(private, since, investigated, is_explained)
        };
        assert_eq!(best(Some(after), true), crate::inbox::fixes::Best::Investigation);
        assert_eq!(best(Some(before), true), crate::inbox::fixes::Best::Explanation);
        assert_eq!(best(Some(before), false), crate::inbox::fixes::Best::Investigation);
        assert_eq!(best(None, true), crate::inbox::fixes::Best::Explanation);
        assert_eq!(best(None, false), crate::inbox::fixes::Best::Rules);
        let unclaimed = sentinel::render::Audience::PublicUnclaimed;
        let hidden = crate::inbox::fixes::Best::of(unclaimed, since, Some(after), true);
        assert_eq!(hidden, crate::inbox::fixes::Best::Rules);
    }
}
