type Survivors = std::collections::BTreeMap<
    artifacts::mutants::MutationSite,
    artifacts::mutants::SurvivingMutant,
>;

async fn sibling(
    connection: &mut database::ReadConnection<'_>,
    job: &database::queries::runs::JobRow,
    name: &str,
) -> Result<Option<Vec<u8>>, database::Error> {
    let Some(dir) =
        job.summary_json["report_path"].as_str().and_then(|path| path.strip_suffix("/report.json"))
    else {
        return Ok(None);
    };
    let Ok(path) = format!("{dir}/{name}").parse() else {
        return Ok(None);
    };
    database::queries::runs::mutation_report_payload(connection, job.id, &path).await
}

fn reconcile_sites(
    survivors: &mut Survivors,
    resolved: &std::collections::BTreeSet<artifacts::mutants::MutationSite>,
    inventory: Option<&std::collections::BTreeSet<artifacts::mutants::MutationSite>>,
) {
    let Some(inventory) = inventory else {
        survivors.retain(|site, _| !resolved.contains(site));
        return;
    };
    assert!(resolved.is_subset(inventory));
    let unresolved: std::collections::BTreeSet<_> =
        inventory.difference(resolved).map(|(identity, _)| identity).collect();
    survivors.retain(|site, _| {
        if inventory.contains(site) {
            !resolved.contains(site)
        } else {
            unresolved.contains(&site.0)
        }
    });
}

async fn apply_report(
    connection: &mut database::ReadConnection<'_>,
    job: &database::queries::runs::JobRow,
    survivors: &mut Survivors,
) -> Result<bool, database::Error> {
    let Some(report) = crate::mutants::load_report(connection, job).await? else {
        return Ok(false);
    };
    if report.baseline_failed
        || job.summary_json["total"].as_u64().is_some_and(|total| total != report.total())
    {
        return Ok(false);
    }
    let sharded = database::types::MutationShard::from_spec_json(&job.spec_json)
        .is_some_and(|shard| shard.count().get() > 1)
        || job.spec_json["scope"].as_array().is_some_and(|args| {
            args.iter()
                .filter_map(serde_json::Value::as_str)
                .take_while(|arg| *arg != "--")
                .any(|arg| arg == "--shard" || arg.starts_with("--shard="))
        });
    if !survivors.is_empty() {
        if crate::mutants::job_tool(job) == project_config::MutationTool::Stryker
            || (!sharded && report.timeout == 0 && report.unviable == 0)
        {
            survivors.clear();
        } else {
            let Some(bytes) = sibling(connection, job, "outcomes.json").await? else {
                return Ok(false);
            };
            let Ok(json) = std::str::from_utf8(&bytes) else {
                return Ok(false);
            };
            let Ok((raw, sites)) = artifacts::mutants::parse_outcomes_with_sites(json) else {
                return Ok(false);
            };
            if raw.baseline_failed
                || raw.total() != report.total()
                || raw.caught != report.caught
                || raw.timeout != report.timeout
                || raw.unviable != report.unviable
                || !raw
                    .missed_mutants
                    .iter()
                    .map(artifacts::mutants::SurvivingMutant::site)
                    .eq(report.missed_mutants.iter().map(artifacts::mutants::SurvivingMutant::site))
            {
                return Ok(false);
            }
            let inventory = if sharded {
                sibling(connection, job, "inventory.json")
                    .await?
                    .and_then(|bytes| artifacts::mutants::parse_inventory(&bytes).ok())
                    .filter(|all| sites.tested.is_subset(all))
            } else {
                Some(sites.tested)
            };
            reconcile_sites(survivors, &sites.resolved, inventory.as_ref());
        }
    }
    for mut mutant in report.missed_mutants {
        if mutant.replacement.contains('\0')
            || mutant.function_name.as_ref().is_some_and(|name| name.contains('\0'))
        {
            return Ok(false);
        }
        mutant.package = None;
        mutant.genre = None;
        mutant.diff = None;
        mutant.diff_path = None;
        survivors.insert(mutant.site(), mutant);
    }
    Ok(survivors.len() <= artifacts::mutants::OUTCOMES_MAX)
}

async fn target_survivors(
    connection: &mut database::ReadConnection<'_>,
    jobs: &[database::queries::runs::JobRow],
    completing: database::types::JobId,
) -> Result<Option<Survivors>, database::Error> {
    let Some(latest) = jobs.last() else {
        return Ok(None);
    };
    let mut survivors = Survivors::new();
    let mut pending = jobs;
    if let Some(target) = latest.target_id
        && let Some(snapshot) =
            database::queries::runs::survivor_snapshot(connection, target).await?
    {
        let Ok(saved) =
            serde_json::from_value::<Vec<artifacts::mutants::SurvivingMutant>>(snapshot.survivors)
        else {
            return Ok(None);
        };
        for mutant in saved {
            survivors.insert(mutant.site(), mutant);
        }
        let saved_through = (snapshot.run_id, snapshot.job_id);
        let first = jobs.partition_point(|job| (job.run_id, job.id) <= saved_through);
        let replay = jobs.iter().position(|job| job.id == completing);
        pending = &jobs[replay.map_or(first, |index| index.min(first))..];
    }
    for job in pending {
        if !apply_report(connection, job, &mut survivors).await? {
            return Ok(None);
        }
    }
    Ok(Some(survivors))
}

pub(crate) async fn record_survivors(
    connection: &mut database::WriteConnection<'_>,
    project: database::types::ProjectId,
    job_id: database::types::JobId,
) -> Result<(), database::Error> {
    let Some(job) = database::queries::fuzz::get_job_by_id(connection, job_id).await? else {
        return Ok(());
    };
    let Some(target) = job.target_id else {
        return Ok(());
    };
    database::queries::runs::lock_mutation_target(connection, target).await?;
    let page =
        database::queries::runs::latest_mutation_shards(connection, project, Some(target)).await?;
    if page.more_after().is_some() {
        return Ok(());
    }
    let jobs = page.into_rows();
    let Some(latest) = jobs.last() else {
        return Ok(());
    };
    assert!(jobs.iter().all(|row| row.target_id == Some(target)));
    if !jobs.iter().any(|row| row.id == job_id) {
        return Ok(());
    }
    if let Some(survivors) = target_survivors(connection, &jobs, job_id).await?
        && let Ok(bytes) = serde_json::to_vec(&survivors.into_values().collect::<Vec<_>>())
        && bytes.len() <= artifacts::mutants::OUTCOMES_JSON_BYTES_MAX
        && let Ok(value) = serde_json::from_slice(&bytes)
    {
        database::queries::runs::save_survivors(connection, target, latest.id, &value).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_timeout_and_an_unrelated_shard_leave_a_survivor_until_it_is_caught() {
        let outcome = |name: &str, summary: &str| {
            let json = serde_json::json!({"outcomes": [{
                "scenario": {"Mutant": {
                    "file": "src/lib.rs", "replacement": "*", "function": name,
                    "span": {"start": {"line": 1, "column": 2}, "end": {"line": 1, "column": 3}}
                }},
                "summary": summary
            }]});
            artifacts::mutants::parse_outcomes_with_sites(&json.to_string()).unwrap()
        };
        let (report, _) = outcome("add", "MissedMutant");
        let mut survivors: super::Survivors =
            report.missed_mutants.into_iter().map(|m| (m.site(), m)).collect();
        let (_, other) = outcome("other", "CaughtMutant");
        super::reconcile_sites(&mut survivors, &other.resolved, None);
        assert_eq!(survivors.len(), 1);
        let (_, timeout) = outcome("add", "Timeout");
        super::reconcile_sites(&mut survivors, &timeout.resolved, Some(&timeout.tested));
        assert_eq!(survivors.len(), 1);
        let (_, caught) = outcome("add", "CaughtMutant");
        super::reconcile_sites(&mut survivors, &caught.resolved, Some(&caught.tested));
        assert!(survivors.is_empty());
    }
}
