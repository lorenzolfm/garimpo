struct Asked {
    id: crate::inbox::item::ItemId,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    signal: crate::inbox::item::Signal,
}

struct Stored {
    visibilities: crate::sentinel::suggestions::Visibilities,
    explanations: Vec<database::queries::inbox::Explained>,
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
    stored
        .explanations
        .iter()
        .find(|row| row.fingerprint == asked.fingerprint)
        .and_then(|row| {
            crate::sentinel::suggestions::Explained::for_audience(&row.explanation_json, audience)
        })
        .and_then(|explanation| title(explanation.solutions()))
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
            Ok(Stored {
                visibilities: crate::sentinel::suggestions::Visibilities::load(connection).await?,
                explanations: database::queries::inbox::last_explanations(
                    connection,
                    &fingerprints,
                )
                .await?,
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
