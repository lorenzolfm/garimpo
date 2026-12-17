#[derive(Default)]
pub struct Observations {
    pub repos: Vec<sentinel::config::Repo>,
    pub findings: Vec<sentinel::finding::Finding>,
}

pub async fn load(
    pool: &database::Pool,
    config: &sentinel::config::Config,
    include_findings: bool,
) -> Result<Observations, String> {
    if config.test_probes().is_empty() {
        return Ok(Observations::default());
    }
    let probes = config.test_probes().to_vec();
    pool.read(async move |connection| {
        let mut observations = Observations::default();
        for probe in &probes {
            let Ok(slug) = probe.project.parse::<database::types::ProjectSlug>() else {
                return Ok(Err(format!("invalid Sentinel project {}", probe.project)));
            };
            let Some(row) = database::queries::projects::get_by_slug(connection, &slug).await?
            else {
                return Ok(Err(format!("unknown Sentinel project {}", probe.project)));
            };
            let Ok(repo) = sentinel::config::Repo::parse(&format!(
                "{}/{}",
                &*row.github_owner, &*row.github_repo
            )) else {
                return Ok(Err(format!("invalid repository for {}", probe.project)));
            };
            if include_findings && row.enabled {
                observations.findings.extend(observe(connection, &row, probe, &repo).await?);
            }
            observations.repos.push(repo);
        }
        Ok(Ok(observations))
    })
    .await
    .map_err(|error| error.to_string())?
}

async fn observe(
    connection: &mut database::ReadConnection<'_>,
    project: &database::queries::projects::ProjectRow,
    probe: &sentinel::config::TestProbe,
    repo: &sentinel::config::Repo,
) -> Result<Vec<sentinel::finding::Finding>, database::Error> {
    let targets =
        database::queries::projects::list_targets_for_project(connection, project.id).await?;
    let mut signals = crate::fuzz::crash_signals(connection, project, &targets).await?;
    let jobs =
        database::queries::runs::latest_completed_mutation_jobs(connection, project.id).await?;
    let mut groups = std::collections::BTreeMap::new();
    for job in jobs {
        let Some(report) = crate::mutants::load_report(connection, &job).await? else { continue };
        if report.baseline_failed
            || job.summary_json["total"].as_u64().is_some_and(|total| total != report.total())
        {
            continue;
        }
        for mutant in report.missed_mutants {
            let location = format!("{}:{}", mutant.line(), mutant.column());
            let function = mutant.function_name.unwrap_or_else(|| format!("at {location}"));
            let survivors = groups
                .entry((mutant.file.to_string(), function))
                .or_insert_with(std::collections::BTreeSet::new);
            survivors.insert(format!("{location} {}", mutant.replacement));
        }
    }
    for ((file, function), survivors) in groups {
        signals.push(sentinel::finding::TestSignal::Mutants {
            file,
            function,
            survivors: survivors.into_iter().collect(),
        });
    }
    let limit = probe.consecutive_failures;
    for target in targets.into_iter().filter(|row| row.enabled) {
        let recent =
            database::queries::runs::recent_target_jobs(connection, target.id, limit).await?;
        if recent.len() != usize::from(limit.get())
            || recent.iter().any(|job| job.state != database::types::JobState::Failed)
        {
            continue;
        }
        let ids: Vec<_> = recent.iter().map(|job| job.id).collect();
        if database::queries::runs::has_crash_artifact(connection, &ids).await? {
            continue;
        }
        signals.push(sentinel::finding::TestSignal::Failures {
            target: format!("{}:{}", target.kind.as_str(), target.name.as_str()),
            runs: recent
                .iter()
                .map(|job| format!("Run {} at {}", *job.run_public_id, job.head_sha))
                .collect(),
        });
    }
    Ok(signals
        .into_iter()
        .map(|signal| sentinel::detect::test_signal(probe, repo, signal))
        .collect())
}
