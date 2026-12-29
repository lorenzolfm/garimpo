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
    explanations: std::collections::BTreeMap<
        database::types::sentinel::SentinelFingerprint,
        database::queries::inbox::Explained,
    >,
    investigations: std::collections::BTreeMap<
        database::types::sentinel::SentinelFingerprint,
        database::queries::inbox::Solved,
    >,
}

impl Stored {
    fn from_rows(
        visibilities: crate::sentinel::suggestions::Visibilities,
        explanations: Vec<database::queries::inbox::Explained>,
        investigations: Vec<database::queries::inbox::Solved>,
    ) -> Self {
        let mut by_explanation = std::collections::BTreeMap::new();
        for row in explanations {
            by_explanation.entry(row.fingerprint.clone()).or_insert(row);
        }
        let mut by_investigation = std::collections::BTreeMap::new();
        for row in investigations {
            by_investigation.entry(row.fingerprint.clone()).or_insert(row);
        }
        Self { visibilities, explanations: by_explanation, investigations: by_investigation }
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
    let explained = stored
        .explanations
        .get(&asked.fingerprint)
        .and_then(|row| {
            crate::sentinel::suggestions::Explained::for_audience(&row.explanation_json, audience)
        })
        .and_then(|explanation| title(explanation.solutions()));
    let investigated = stored.investigations.get(&asked.fingerprint).and_then(|row| {
        let solutions =
            crate::sentinel::investigation::stored_solutions(row.solutions_json.clone());
        Some((title(&solutions)?, row.finished_at))
    });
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
            let visibilities = crate::sentinel::suggestions::Visibilities::load(connection).await?;
            let explanations =
                database::queries::inbox::last_explanations(connection, &fingerprints).await?;
            let investigations =
                database::queries::inbox::last_investigations(connection, &fingerprints).await?;
            Ok(Stored::from_rows(visibilities, explanations, investigations))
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
        let newer = active_since + time::Duration::minutes(10);
        let older = active_since - time::Duration::minutes(10);

        let fp_both = "0000000000000001";
        let fp_explained = "0000000000000002";
        let fp_old_inv = "0000000000000003";
        let fp_audience = "0000000000000004";
        let fp_missing = "0000000000000005";

        let explanations = vec![
            database::queries::inbox::Explained {
                fingerprint: fp_both.parse().unwrap(),
                explanation_json: explanation_json("public", "Raise api timeout"),
            },
            database::queries::inbox::Explained {
                fingerprint: fp_both.parse().unwrap(),
                explanation_json: explanation_json("public", "Lower api timeout"),
            },
            database::queries::inbox::Explained {
                fingerprint: fp_explained.parse().unwrap(),
                explanation_json: explanation_json("public", "Add retry backoff"),
            },
            database::queries::inbox::Explained {
                fingerprint: fp_explained.parse().unwrap(),
                explanation_json: explanation_json("public", "Remove retry backoff"),
            },
            database::queries::inbox::Explained {
                fingerprint: fp_old_inv.parse().unwrap(),
                explanation_json: explanation_json("public", "Restart api pool"),
            },
            database::queries::inbox::Explained {
                fingerprint: fp_audience.parse().unwrap(),
                explanation_json: explanation_json("private", "Hide private fix"),
            },
        ];
        let investigations = vec![
            database::queries::inbox::Solved {
                fingerprint: fp_both.parse().unwrap(),
                solutions_json: Some(solutions_json("Increase api memory")),
                finished_at: newer,
            },
            database::queries::inbox::Solved {
                fingerprint: fp_both.parse().unwrap(),
                solutions_json: Some(solutions_json("Decrease api memory")),
                finished_at: newer + time::Duration::minutes(5),
            },
            database::queries::inbox::Solved {
                fingerprint: fp_old_inv.parse().unwrap(),
                solutions_json: Some(solutions_json("Stale memory fix")),
                finished_at: older,
            },
        ];
        let stored = super::Stored::from_rows(
            crate::sentinel::suggestions::Visibilities::empty(),
            explanations,
            investigations,
        );

        assert_eq!(
            super::stored_fix(&asked_finding(fp_both, active_since), None, &stored).as_deref(),
            Some("Increase api memory"),
        );
        assert_eq!(
            super::stored_fix(&asked_finding(fp_explained, active_since), None, &stored).as_deref(),
            Some("Add retry backoff"),
        );
        assert_eq!(
            super::stored_fix(&asked_finding(fp_old_inv, active_since), None, &stored).as_deref(),
            Some("Restart api pool"),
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
