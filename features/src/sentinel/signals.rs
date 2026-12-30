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
    incomplete |= observe_mutants(connection, project.id, &targets, budget, &mut signals).await?;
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
    completing: Option<database::types::JobId>,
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
        let replay = completing.and_then(|id| jobs.iter().position(|job| job.id == id));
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
    if let Some(survivors) = target_survivors(connection, &jobs, Some(job_id)).await?
        && let Ok(bytes) = serde_json::to_vec(&survivors.into_values().collect::<Vec<_>>())
        && bytes.len() <= artifacts::mutants::OUTCOMES_JSON_BYTES_MAX
        && let Ok(value) = serde_json::from_slice(&bytes)
    {
        database::queries::runs::save_survivors(connection, target, latest.id, &value).await?;
    }
    Ok(())
}

enum TargetJobs {
    Loaded(Vec<database::queries::runs::JobRow>),
    Fetch(database::types::TargetId),
}

async fn observe_mutants(
    connection: &mut database::ReadConnection<'_>,
    project_id: database::types::ProjectId,
    project_targets: &[database::queries::projects::TargetRow],
    budget: &mut MutationBudget,
    signals: &mut Vec<sentinel::finding::TestSignal>,
) -> Result<bool, database::Error> {
    let jobs =
        database::queries::runs::latest_completed_mutation_jobs(connection, project_id).await?;
    let mut groups = std::collections::BTreeMap::new();
    let mut incomplete = jobs.more_after().is_some_and(|job| job.target_id.is_none());
    let overflow = jobs.more_after().and_then(|job| job.target_id);
    let mut targets = std::collections::BTreeMap::new();
    for job in jobs.into_rows() {
        if let (Some(id), Some(first)) = (job.target_id, overflow)
            && id <= first
        {
            continue;
        }
        let key = crate::mutants::MutationTargetKey::from_job(&job);
        targets.entry(key).or_insert_with(Vec::new).push(job);
    }
    let remaining = project_targets.iter().filter_map(|target| {
        (target.kind == database::types::JobKind::Mutation && target.id <= overflow?)
            .then_some(TargetJobs::Fetch(target.id))
    });
    'jobs: for target in targets.into_values().map(TargetJobs::Loaded).chain(remaining) {
        let jobs = match target {
            TargetJobs::Loaded(jobs) => jobs,
            TargetJobs::Fetch(id) => {
                let page = database::queries::runs::latest_mutation_shards(
                    connection,
                    project_id,
                    Some(id),
                )
                .await?;
                incomplete |= page.more_after().is_some();
                if page.rows().is_empty() {
                    continue;
                }
                page.into_rows()
            },
        };
        let Some(survivors) = target_survivors(connection, &jobs, None).await? else {
            incomplete = true;
            continue;
        };
        for mutant in survivors.into_values() {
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
