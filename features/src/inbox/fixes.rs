struct Asked {
    id: crate::inbox::item::ItemId,
    fingerprint: database::types::sentinel::SentinelFingerprint,
    signal: crate::inbox::item::Signal,
}

struct Stored {
    visibilities: crate::sentinel::suggestions::Visibilities,
    explanations: std::collections::BTreeMap<
        database::types::sentinel::SentinelFingerprint,
        database::queries::inbox::Explained,
    >,
}

impl Stored {
    fn from_rows(
        visibilities: crate::sentinel::suggestions::Visibilities,
        explanations: Vec<database::queries::inbox::Explained>,
    ) -> Self {
        let mut by_explanation = std::collections::BTreeMap::new();
        for row in explanations {
            by_explanation.entry(row.fingerprint.clone()).or_insert(row);
        }
        Self { visibilities, explanations: by_explanation }
    }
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
        .get(&asked.fingerprint)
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
            let visibilities = crate::sentinel::suggestions::Visibilities::load(connection).await?;
            let explanations =
                database::queries::inbox::last_explanations(connection, &fingerprints).await?;
            Ok(Stored::from_rows(visibilities, explanations))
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
    fn asked_finding(fingerprint: &str, active_since: time::OffsetDateTime) -> super::Asked {
        let fp: database::types::sentinel::SentinelFingerprint = fingerprint.parse().unwrap();
        let evidence = serde_json::json!({
            "kind": "metric", "datasource_uid": "mimir", "query": "errors", "value": 9.0,
            "comparison": ">", "threshold": 5.0, "labels": [],
        });
        let finding = sentinel::finding::Finding::from_parts(
            sentinel::fingerprint::Fingerprint::parse(fingerprint).unwrap(),
            sentinel::config::ProbeName::parse("errors").unwrap(),
            sentinel::finding::ProbeKind::Metric,
            sentinel::finding::Subject::from_label(Some("api")),
            sentinel::finding::Severity::Warning,
            "api errors",
            None,
            serde_json::from_value(evidence).unwrap(),
        );
        super::Asked {
            id: crate::inbox::item::ItemId::Finding(fp.clone()),
            fingerprint: fp,
            signal: crate::inbox::item::Signal {
                finding,
                started_at: active_since,
                active_since,
                is_now: true,
                filed_in: None,
            },
        }
    }

    fn solutions_json(title: &str) -> serde_json::Value {
        serde_json::json!([{
            "title": title,
            "summary": "Timeout is too low.",
            "impact": "high",
            "scope": "low",
            "risk": "low",
            "where_to_look": "api/config.toml",
            "what_to_change": "Increase timeout",
            "how_to_know_it_worked": "Errors drop",
            "what_not_to_touch": "Other services",
            "evidence": ["e1"]
        }])
    }

    fn explanation_json(audience: &str, title: &str) -> serde_json::Value {
        serde_json::json!({
            "audience": audience,
            "explanation": {
                "claims": [],
                "suspected_component": "api",
                "next_diagnostic_step": "check logs",
                "solutions": solutions_json(title),
                "sources": []
            }
        })
    }

    #[test]
    fn stored_fix_uses_indexed_lookups_and_keeps_first_match() {
        let active_since = time::macros::datetime!(2026-12-24 12:00 UTC);

        let fp_duplicate = "0000000000000001";
        let fp_explained = "0000000000000002";
        let fp_audience = "0000000000000004";
        let fp_missing = "0000000000000005";

        let explanations = vec![
            database::queries::inbox::Explained {
                fingerprint: fp_duplicate.parse().unwrap(),
                explanation_json: explanation_json("public", "Raise api timeout"),
            },
            database::queries::inbox::Explained {
                fingerprint: fp_duplicate.parse().unwrap(),
                explanation_json: explanation_json("public", "Lower api timeout"),
            },
            database::queries::inbox::Explained {
                fingerprint: fp_explained.parse().unwrap(),
                explanation_json: explanation_json("public", "Add retry backoff"),
            },
            database::queries::inbox::Explained {
                fingerprint: fp_audience.parse().unwrap(),
                explanation_json: explanation_json("private", "Hide private fix"),
            },
        ];
        let stored = super::Stored::from_rows(
            crate::sentinel::suggestions::Visibilities::empty(),
            explanations,
        );

        assert_eq!(
            super::stored_fix(&asked_finding(fp_duplicate, active_since), None, &stored).as_deref(),
            Some("Raise api timeout"),
        );
        assert_eq!(
            super::stored_fix(&asked_finding(fp_explained, active_since), None, &stored).as_deref(),
            Some("Add retry backoff"),
        );
        assert_eq!(
            super::stored_fix(&asked_finding(fp_audience, active_since), None, &stored),
            None,
        );
        assert_eq!(
            super::stored_fix(&asked_finding(fp_missing, active_since), None, &stored),
            None,
        );
    }
}
