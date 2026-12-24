#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Repositories,
    Fast,
    All,
}

#[derive(Default)]
pub struct Observations {
    pub skipped: Vec<sentinel::config::ProbeName>,
    pub visibilities: crate::sentinel::suggestions::Visibilities,
    pub failures: Vec<(sentinel::config::ProbeName, String)>,
    pub repos: Vec<sentinel::config::Repo>,
    pub findings: Vec<sentinel::finding::Finding>,
    pub project_probes: Vec<crate::sentinel::observability::ProjectProbeTarget>,
    pub connections: Vec<database::queries::data_sources::SealedConnection>,
}

struct MutationBudget {
    bytes_left: usize,
    groups_left: usize,
}

pub async fn load(
    pool: &database::Pool,
    config: Option<&sentinel::config::Config>,
    scope: Scope,
) -> Result<Observations, String> {
    let probes = config.map_or_else(Vec::new, |config| config.test_probes().to_vec());
    pool.read(async move |connection| {
        let mut observations = Observations::default();
        let mut budget = MutationBudget {
            bytes_left: artifacts::mutants::OUTCOMES_JSON_BYTES_MAX,
            groups_left: usize::from(database::queries::sentinel::TRACKED_FINDINGS_MAX),
        };
        for probe in &probes {
            let Ok(slug) = probe.project().parse::<database::types::ProjectSlug>() else {
                return Ok(Err(format!("invalid Sentinel project {}", probe.project())));
            };
            let Some(row) = database::queries::projects::get_by_slug(connection, &slug).await?
            else {
                return Ok(Err(format!("unknown Sentinel project {}", probe.project())));
            };
            let Ok(repo) = sentinel::config::Repo::parse(&format!(
                "{}/{}",
                &*row.github_owner, &*row.github_repo
            )) else {
                return Ok(Err(format!("invalid repository for {}", probe.project())));
            };
            if scope == Scope::Fast {
                observations.skipped.push(probe.name().clone());
            }
            if scope == Scope::All && row.enabled {
                observe(connection, &row, probe, &repo, &mut observations, &mut budget).await?;
            }
            observations.repos.push(repo);
        }
        let db_probes =
            crate::sentinel::observability::load_active_probes_in_tx(connection).await?;
        observations.repos.extend(db_probes.repos);
        observations.visibilities =
            crate::sentinel::suggestions::Visibilities::load(connection).await?;
        for name in database::queries::sentinel_learning::flaky_issue_repos(connection).await? {
            if let Ok(repo) = sentinel::config::Repo::parse(name.as_str())
                && observations.visibilities.of(&repo).is_some()
            {
                observations.repos.push(repo);
            }
        }
        if scope != Scope::Repositories {
            let (skipped, due): (Vec<_>, Vec<_>) = db_probes
                .probes
                .into_iter()
                .partition(|probe| scope == Scope::Fast && probe.is_slow());
            observations.skipped.extend(skipped.into_iter().map(|probe| probe.probe_name));
            observations.project_probes = due;
            observations.connections = db_probes.connections;
            observations.failures.extend(db_probes.failures);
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
    observations: &mut Observations,
    budget: &mut MutationBudget,
) -> Result<(), database::Error> {
    let targets =
        database::queries::projects::list_targets_for_project(connection, project.id).await?;
    let crate::fuzz::CrashSignals { mut signals, mut incomplete } =
        crate::fuzz::crash_signals(connection, project, &targets).await?;
    incomplete |= observe_mutants(connection, project.id, budget, &mut signals).await?;
    let limit = probe.consecutive_failures();
    for target in targets.into_iter().filter(|row| row.enabled) {
        let recent =
            database::queries::runs::recent_target_runs(connection, target.id, limit).await?;
        if recent.len() != usize::from(limit.get())
            || recent.iter().any(|job| job.state != database::types::JobState::Failed)
        {
            continue;
        }
        let run_ids: Vec<_> = recent.iter().map(|job| job.run_id).collect();
        if database::queries::runs::has_crash_artifact(connection, target.id, &run_ids).await? {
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
    if incomplete {
        observations.failures.push((
            probe.name().clone(),
            format!("incomplete crash or mutation evidence for {}", probe.project()),
        ));
    }
    observations.findings.extend(
        signals.into_iter().map(|signal| sentinel::detect::test_signal(probe, repo, signal)),
    );
    Ok(())
}

async fn observe_mutants(
    connection: &mut database::ReadConnection<'_>,
    project_id: database::types::ProjectId,
    budget: &mut MutationBudget,
    signals: &mut Vec<sentinel::finding::TestSignal>,
) -> Result<bool, database::Error> {
    let jobs =
        database::queries::runs::latest_completed_mutation_jobs(connection, project_id).await?;
    let mut groups = std::collections::BTreeMap::new();
    let mut incomplete = jobs.more_after().is_some();
    'jobs: for job in jobs.into_rows() {
        let Some(report) = crate::mutants::load_report(connection, &job).await? else {
            incomplete = true;
            continue;
        };
        if report.baseline_failed
            || job.summary_json["total"].as_u64().is_some_and(|total| total != report.total())
        {
            incomplete = true;
            continue;
        }
        for mutant in report.missed_mutants {
            let location = format!("{}:{}", mutant.line(), mutant.column());
            let function = mutant.function_name.unwrap_or_else(|| format!("at {location}"));
            if function.chars().count() > sentinel::finding::EVIDENCE_TEXT_MAX_CHARS
                || function.contains('\0')
                || mutant.replacement.contains('\0')
            {
                incomplete = true;
                continue;
            }
            let key = (mutant.file.to_string(), function);
            let survivor = format!("{location} {}", mutant.replacement);
            let bytes = key.0.len() + key.1.len() + survivor.len();
            let Some(left) = budget.bytes_left.checked_sub(bytes) else {
                incomplete = true;
                break 'jobs;
            };
            budget.bytes_left = left;
            let survivors = match groups.entry(key) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    let Some(left) = budget.groups_left.checked_sub(1) else {
                        incomplete = true;
                        break 'jobs;
                    };
                    budget.groups_left = left;
                    entry.insert(std::collections::BTreeSet::new())
                },
            };
            survivors.insert(survivor);
        }
    }
    for ((file, function), survivors) in groups {
        signals.push(mutant_signal(file, function, survivors));
    }
    Ok(incomplete)
}

fn mutant_signal(
    file: String,
    function: String,
    replacements: std::collections::BTreeSet<String>,
) -> sentinel::finding::TestSignal {
    const SAMPLE_BYTES_MAX: usize = 8 * 1024;
    assert!(!replacements.is_empty());
    let total = replacements.len();
    let mut remaining = SAMPLE_BYTES_MAX;
    let mut survivors = Vec::new();
    for replacement in replacements {
        if let Some(left) = remaining.checked_sub(replacement.len() + 1) {
            survivors.push(replacement);
            remaining = left;
        }
    }
    let omitted = u32::try_from(total - survivors.len())
        .unwrap_or_else(|_| unreachable!("mutation evidence is bounded by 32 MiB"));
    assert!(survivors.len() <= SAMPLE_BYTES_MAX);
    sentinel::finding::TestSignal::Mutants { file, function, survivors, omitted }
}

#[cfg(test)]
mod tests {
    #[test]
    fn survivor_sample_keeps_whole_lines_and_counts_omissions() {
        let exact = "a".repeat(8191);
        let signal = super::mutant_signal(
            "lib.rs".to_owned(),
            "add".to_owned(),
            [exact.clone(), "b".to_owned()].into(),
        );
        let sentinel::finding::TestSignal::Mutants { survivors, omitted, .. } = signal else {
            panic!("expected mutants")
        };
        assert_eq!(survivors, [exact]);
        assert_eq!(omitted, 1);
    }
}
