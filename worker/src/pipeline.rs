#[derive(Debug)]
pub enum PipelineError {
    Config(crate::config::ConfigError),
    Nix(crate::nix::NixError),
    Step(crate::step::StepError),
    SecretMasker(crate::secrets::SecretMaskerError),
    UnknownStep(String),
}

impl std::fmt::Display for PipelineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Config(error) => std::fmt::Display::fmt(error, f),
            Self::Nix(error) => std::fmt::Display::fmt(error, f),
            Self::Step(error) => std::fmt::Display::fmt(error, f),
            Self::SecretMasker(error) => std::fmt::Display::fmt(error, f),
            Self::UnknownStep(name) => write!(f, "unknown step: {name}"),
        }
    }
}

impl std::error::Error for PipelineError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Config(error) => Some(error),
            Self::Nix(error) => Some(error),
            Self::Step(error) => Some(error),
            Self::SecretMasker(error) => Some(error),
            Self::UnknownStep(_) => None,
        }
    }
}

pub fn filter_steps_for_targets(
    config: &crate::config::CiConfig,
    requested: &[crate::config::StepName],
) -> Result<crate::config::CiConfig, PipelineError> {
    if requested.is_empty() {
        return Ok(config.clone());
    }

    let mut name_to_index = std::collections::BTreeMap::new();
    let mut group_to_indices: std::collections::BTreeMap<&str, Vec<usize>> =
        std::collections::BTreeMap::new();
    for (index, step) in config.steps.iter().enumerate() {
        name_to_index.insert(step.name.as_str(), index);
        if let Some(group) = &step.group {
            group_to_indices.entry(group.as_str()).or_default().push(index);
        }
    }
    assert_eq!(name_to_index.len(), config.steps.len(), "step names must be unique");

    let mut included = vec![false; config.steps.len()];
    let mut stack = Vec::with_capacity(config.steps.len());
    for target in requested {
        if let Some(&index) = name_to_index.get(target.as_str()) {
            if !included[index] {
                included[index] = true;
                stack.push(index);
            }
        } else if let Some(indices) = group_to_indices.get(target.as_str()) {
            for &index in indices {
                if !included[index] {
                    included[index] = true;
                    stack.push(index);
                }
            }
        } else {
            return Err(PipelineError::UnknownStep(target.as_str().to_owned()));
        }
    }

    let mut has_external_dep = false;
    let mut visited: usize = 0;
    while let Some(index) = stack.pop() {
        visited += 1;
        assert!(visited <= config.steps.len(), "each step can be visited at most once");
        for dep in &config.steps[index].needs {
            if let Some(&dep_index) = name_to_index.get(dep.as_str()) {
                if !included[dep_index] {
                    included[dep_index] = true;
                    stack.push(dep_index);
                }
            } else {
                has_external_dep = true;
            }
        }
    }

    let steps: Vec<crate::config::StepConfig> = config
        .steps
        .iter()
        .enumerate()
        .filter(|&(index, _)| included[index])
        .map(|(_, step)| step.clone())
        .collect();
    assert!(!steps.is_empty(), "non-empty target selection must include at least one step");
    assert!(steps.len() <= config.steps.len());

    let mut nix = config.nix.clone();
    if !has_external_dep {
        nix.enabled = false;
    }

    Ok(crate::config::CiConfig { nix, inputs: config.inputs.clone(), steps })
}

#[derive(Debug, Clone)]
pub struct PipelineConfig {
    pub nix: crate::nix::NixExecutorConfig,
    pub step: crate::step::StepExecutorConfig,
    pub flake_ref_override: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EvalCacheCounts {
    pub local: u32,
    pub cached: u32,
    pub not_built: u32,
    pub unknown: u32,
}

impl EvalCacheCounts {
    pub const fn record(&mut self, status: crate::nix::EvalCacheStatus) {
        match status {
            crate::nix::EvalCacheStatus::Local => self.local = self.local.saturating_add(1),
            crate::nix::EvalCacheStatus::Cached => self.cached = self.cached.saturating_add(1),
            crate::nix::EvalCacheStatus::NotBuilt => {
                self.not_built = self.not_built.saturating_add(1);
            },
            crate::nix::EvalCacheStatus::Unknown => {
                self.unknown = self.unknown.saturating_add(1);
            },
        }
    }

    #[must_use]
    pub fn total(self) -> u64 {
        u64::from(self.local)
            + u64::from(self.cached)
            + u64::from(self.not_built)
            + u64::from(self.unknown)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvalOutcome {
    pub duration: std::time::Duration,
    pub cache_counts: Option<EvalCacheCounts>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineOutcome {
    pub eval: Option<EvalOutcome>,
    pub nix_eval_errors: Vec<crate::nix::EvalAttrError>,
    pub nix_builds: Vec<crate::nix::NixBuildOutcome>,
    pub check_skips: crate::check_conditions::Skips,
    pub steps: Vec<crate::step::StepOutcome>,
}

impl PipelineOutcome {
    #[must_use]
    pub fn succeeded(&self) -> bool {
        let eval_ok = self.nix_eval_errors.is_empty();
        let builds_ok = self.nix_builds.iter().all(|b| b.status.is_success());
        let steps_ok = self
            .steps
            .iter()
            .all(|s| s.status.is_success() || s.status.is_skipped() || s.allow_failure);
        eval_ok && builds_ok && steps_ok
    }

    #[must_use]
    pub fn execution_stats(
        &self,
        checkout_duration: Option<std::time::Duration>,
        upload_dropped_bytes: u64,
    ) -> crate::proto::JobExecutionStats {
        let mut built = 0_u32;
        let mut cached = 0_u32;
        for build in &self.nix_builds {
            match build.status {
                crate::nix::NixBuildStatus::Succeeded { cached: false } => {
                    built = built.saturating_add(1);
                },
                crate::nix::NixBuildStatus::Succeeded { cached: true } => {
                    cached = cached.saturating_add(1);
                },
                crate::nix::NixBuildStatus::Failed { .. }
                | crate::nix::NixBuildStatus::TimedOut => {},
            }
        }
        assert!(
            u64::from(built) + u64::from(cached)
                <= u64::try_from(self.nix_builds.len()).unwrap_or(u64::MAX),
            "succeeded nix build counts cannot exceed total nix_builds",
        );
        let nix_builds =
            (built > 0 || cached > 0).then_some(crate::proto::NixBuildCounts { built, cached });
        let eval_cache_status = self.eval.and_then(|eval| eval.cache_counts).map(|counts| {
            crate::proto::EvalCacheStatusCounts {
                local: counts.local,
                cached: counts.cached,
                not_built: counts.not_built,
                unknown: counts.unknown,
            }
        });
        let any_step_ran = self.steps.iter().any(|step| !step.status.is_skipped());
        let build_duration = if self.nix_builds.is_empty() && !any_step_ran {
            None
        } else {
            let mut total = std::time::Duration::ZERO;
            for build in &self.nix_builds {
                total = total.saturating_add(build.duration);
            }
            for step in &self.steps {
                if step.status.is_skipped() {
                    assert!(step.duration.is_zero(), "skipped step must have zero duration");
                } else {
                    total = total.saturating_add(step.duration);
                }
            }
            Some(crate::proto_duration(total))
        };
        let mut log_bytes_lost = upload_dropped_bytes;
        for build in &self.nix_builds {
            log_bytes_lost = log_bytes_lost.saturating_add(build.log_summary.dropped_bytes);
        }
        for step in &self.steps {
            log_bytes_lost = log_bytes_lost.saturating_add(step.log_summary.dropped_bytes);
        }
        crate::proto::JobExecutionStats {
            nix_builds,
            eval_cache_status,
            checkout_duration: checkout_duration.map(crate::proto_duration),
            eval_duration: self.eval.map(|eval| crate::proto_duration(eval.duration)),
            build_duration,
            upload_duration: None,
            log_bytes_lost: Some(log_bytes_lost),
            root_flake_has_x86_64_linux_checks: None,
            resources: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TargetState {
    Filtered,
    Succeeded,
    Skipped,
    Failed,
}

impl TargetState {
    const fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::Filtered, _) | (_, Self::Filtered) => Self::Filtered,
            (Self::Failed, _) | (_, Self::Failed) => Self::Failed,
            (Self::Skipped, _) | (_, Self::Skipped) => Self::Skipped,
            (Self::Succeeded, Self::Succeeded) => Self::Succeeded,
        }
    }
}

fn record_target_state(
    completed: &mut std::collections::BTreeMap<String, TargetState>,
    key: String,
    state: TargetState,
) {
    completed.entry(key).and_modify(|existing| *existing = existing.merge(state)).or_insert(state);
}

fn record_eval_error_aliases(
    flake_attr: &str,
    host_system: crate::NixSystem,
    external_names: &mut std::collections::BTreeSet<String>,
    completed_targets: &mut std::collections::BTreeMap<String, TargetState>,
) {
    external_names.insert(flake_attr.to_owned());
    record_target_state(completed_targets, flake_attr.to_owned(), TargetState::Failed);

    let checks_prefix = format!("checks.{}.", host_system.as_str());
    if let Some(check_name) = flake_attr.strip_prefix(&checks_prefix)
        && !check_name.is_empty()
    {
        external_names.insert(check_name.to_owned());
        record_target_state(completed_targets, check_name.to_owned(), TargetState::Failed);
    }

    if let Some(short_name) = flake_attr.rsplit('.').next()
        && !short_name.is_empty()
    {
        external_names.insert(short_name.to_owned());
        record_target_state(completed_targets, short_name.to_owned(), TargetState::Failed);
    }
}

const PIPELINE_CONCURRENCY_MIN: usize = 2;
const PIPELINE_CONCURRENCY_MAX: usize = 16;

const _: () = assert!(PIPELINE_CONCURRENCY_MIN >= 2);
const _: () = assert!(PIPELINE_CONCURRENCY_MIN <= PIPELINE_CONCURRENCY_MAX);

fn default_pipeline_concurrency() -> std::num::NonZeroUsize {
    let concurrency = std::thread::available_parallelism()
        .map_or(4, std::num::NonZeroUsize::get)
        .clamp(PIPELINE_CONCURRENCY_MIN, PIPELINE_CONCURRENCY_MAX);
    let Some(non_zero) = std::num::NonZeroUsize::new(concurrency) else {
        unreachable!("PIPELINE_CONCURRENCY_MIN is at least 2");
    };
    assert!(non_zero.get() >= PIPELINE_CONCURRENCY_MIN);
    assert!(non_zero.get() <= PIPELINE_CONCURRENCY_MAX);
    non_zero
}

async fn run_bounded_concurrent<'a, T, E, F>(
    futures: Vec<F>,
    max_concurrency: std::num::NonZeroUsize,
) -> Result<Vec<T>, E>
where
    F: std::future::Future<Output = Result<T, E>> + Send + 'a,
{
    let max_active = max_concurrency.get();
    let total = futures.len();
    if total == 0 {
        return Ok(Vec::new());
    }
    let mut pending = futures.into_iter().enumerate();
    let mut active: Vec<(usize, std::pin::Pin<Box<F>>)> = Vec::with_capacity(max_active.min(total));
    for _ in 0..max_active.min(total) {
        if let Some((index, future)) = pending.next() {
            active.push((index, Box::pin(future)));
        }
    }
    let mut completed_results: Vec<(usize, T)> = Vec::with_capacity(total);
    let mut iterations: usize = 0;
    while !active.is_empty() {
        iterations += 1;
        assert!(iterations <= total, "each poll batch must settle at least one future");
        assert!(active.len() <= max_active, "active futures must not exceed max_concurrency");
        let completed = std::future::poll_fn(|context| {
            let mut ready = Vec::new();
            let mut idx = 0;
            while idx < active.len() {
                if let std::task::Poll::Ready(output) = active[idx].1.as_mut().poll(context) {
                    let (slot, _) = active.swap_remove(idx);
                    ready.push((slot, output));
                } else {
                    idx += 1;
                }
            }
            if ready.is_empty() { std::task::Poll::Pending } else { std::task::Poll::Ready(ready) }
        })
        .await;
        assert_ne!(completed.len(), 0);
        for (slot, output) in completed {
            completed_results.push((slot, output?));
            if let Some((index, future)) = pending.next() {
                active.push((index, Box::pin(future)));
            }
        }
    }
    assert_eq!(completed_results.len(), total, "every future must complete");
    completed_results.sort_by_key(|(slot, _)| *slot);
    Ok(completed_results.into_iter().map(|(_, value)| value).collect())
}

pub async fn run_pipeline(
    repo_dir: &std::path::Path,
    config: &crate::config::CiConfig,
    context: &crate::config::RunContext,
    pipeline_config: &PipelineConfig,
    secret_store: &crate::secrets::SecretStore,
    reporter: &dyn crate::nix::EvalJobReporter,
    log_sink: &dyn crate::logs::LogSink,
) -> Result<PipelineOutcome, PipelineError> {
    let masker = crate::secrets::SecretMasker::from_secrets(secret_store.all_values())
        .map_err(PipelineError::SecretMasker)?;

    let mut completed_targets: std::collections::BTreeMap<String, TargetState> =
        std::collections::BTreeMap::new();
    let mut eval = None;
    let mut nix_eval_errors = Vec::new();
    let mut nix_builds = Vec::new();
    let mut check_skips = crate::check_conditions::Skips::new();

    let host_system = pipeline_config.step.host_system;
    let has_flake = pipeline_config.flake_ref_override.is_some()
        || repo_dir.join(crate::config::FLAKE_FILE_NAME).is_file();

    if has_flake && config.nix.should_evaluate_system(host_system) {
        let flake_ref = pipeline_config.flake_ref_override.as_deref().unwrap_or(".");
        let eval_result = crate::nix::evaluate_flake(
            repo_dir,
            flake_ref,
            &config.nix,
            host_system,
            &pipeline_config.nix,
            reporter,
        )
        .await
        .map_err(PipelineError::Nix)?;

        let mut external_names = std::collections::BTreeSet::new();
        let mut counts = EvalCacheCounts::default();
        for job in &eval_result.discovered {
            counts.record(job.cache_status);
            external_names.insert(job.job_name.clone());
            external_names.insert(job.short_name.clone());
            external_names.insert(job.flake_attr.clone());
        }
        assert_eq!(
            counts.total(),
            u64::try_from(eval_result.discovered.len()).unwrap_or(u64::MAX),
            "every discovered job must be counted in EvalCacheCounts",
        );
        let cache_counts = (!eval_result.discovered.is_empty()).then_some(counts);
        eval = Some(EvalOutcome { duration: eval_result.duration, cache_counts });
        for eval_error in &eval_result.eval_errors {
            record_eval_error_aliases(
                &eval_error.flake_attr,
                host_system,
                &mut external_names,
                &mut completed_targets,
            );
        }
        nix_eval_errors = eval_result.eval_errors;
        if nix_eval_errors.is_empty() {
            crate::check_conditions::check_names(&config.nix, &eval_result.discovered, host_system)
                .map_err(PipelineError::Config)?;
        }
        if !config.nix.when.is_empty() {
            let project = crate::mutation_diff::load_project_config(repo_dir)
                .map_err(crate::config::ConfigError::InvalidProjectConfig)
                .map_err(PipelineError::Config)?;
            check_skips = crate::check_conditions::skips(
                &config.nix,
                &eval_result.discovered,
                host_system,
                context,
                project.as_ref().map_or("main", |config| config.project().default_branch()),
                &crate::changed_files::ChangedFiles::Unknown,
            );
        }

        config.validate_dependencies_against(&external_names).map_err(PipelineError::Config)?;

        let build_concurrency = default_pipeline_concurrency();
        for (alias, job_name) in crate::nix::job_aliases(&eval_result.discovered) {
            if check_skips.contains_key(job_name) {
                let state = TargetState::Filtered;
                record_target_state(&mut completed_targets, alias.to_owned(), state);
            }
        }
        let build_futures: Vec<_> = eval_result
            .discovered
            .iter()
            .filter(|job| !check_skips.contains_key(&job.job_name))
            .map(|job| {
                crate::nix::build_derivation(repo_dir, job, &pipeline_config.nix, &masker, log_sink)
            })
            .collect();
        let outcomes = run_bounded_concurrent(build_futures, build_concurrency)
            .await
            .map_err(PipelineError::Nix)?;

        for outcome in outcomes {
            let target_state = if outcome.status.is_success() {
                TargetState::Succeeded
            } else {
                TargetState::Failed
            };
            record_target_state(&mut completed_targets, outcome.job_name.clone(), target_state);
            record_target_state(&mut completed_targets, outcome.short_name.clone(), target_state);
            record_target_state(&mut completed_targets, outcome.flake_attr.clone(), target_state);
            nix_builds.push(outcome);
        }

        drop(eval_result.gc_roots);
    } else {
        let empty_external = std::collections::BTreeSet::new();
        config.validate_dependencies_against(&empty_external).map_err(PipelineError::Config)?;
    }

    let order = config.topological_order().map_err(PipelineError::Config)?;
    let step_concurrency = default_pipeline_concurrency().get();
    let total_steps = order.len();
    assert_eq!(total_steps, config.steps.len(), "topological_order covers every step");

    let mut slot_of_step = vec![0usize; total_steps];
    for (slot, &step_index) in order.iter().enumerate() {
        slot_of_step[step_index] = slot;
    }

    let mut name_to_step = std::collections::BTreeMap::new();
    for (step_index, step) in config.steps.iter().enumerate() {
        name_to_step.insert(step.name.as_str(), step_index);
    }
    assert_eq!(name_to_step.len(), total_steps);

    let mut remaining_step_deps = vec![0usize; total_steps];
    let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); total_steps];
    for (step_index, step) in config.steps.iter().enumerate() {
        let mut seen_deps = std::collections::BTreeSet::new();
        for dep in &step.needs {
            if let Some(&dep_index) = name_to_step.get(dep.as_str())
                && seen_deps.insert(dep_index)
            {
                remaining_step_deps[step_index] += 1;
                dependents[dep_index].push(step_index);
            }
        }
    }
    for children in &mut dependents {
        children.sort_by_key(|&child| slot_of_step[child]);
    }

    let mut unlocked_queue = std::collections::VecDeque::with_capacity(total_steps);
    for &step_index in &order {
        if remaining_step_deps[step_index] == 0 {
            unlocked_queue.push_back(step_index);
        }
    }

    let mut ready_queue = std::collections::VecDeque::with_capacity(total_steps);
    let mut active = Vec::with_capacity(step_concurrency.min(total_steps));
    let mut active_by_group: std::collections::BTreeMap<&str, usize> =
        std::collections::BTreeMap::new();
    let mut failed_fast_groups: std::collections::BTreeMap<&str, String> =
        std::collections::BTreeMap::new();
    let mut completed_outcomes: Vec<(usize, crate::step::StepOutcome)> =
        Vec::with_capacity(total_steps);
    let mut unlocked_processed: usize = 0;

    for _ in 0..=total_steps {
        while let Some(step_index) = unlocked_queue.pop_front() {
            unlocked_processed += 1;
            assert!(unlocked_processed <= total_steps, "each DAG step unlocks at most once");
            assert_eq!(remaining_step_deps[step_index], 0);
            let step = &config.steps[step_index];
            let skip = check_dependencies(step, context, &completed_targets).or_else(|| {
                step.matrix.as_ref().and_then(|matrix| {
                    failed_fast_groups.get(matrix.group.as_str()).map(|failing_sibling| {
                        (
                            crate::step::StepSkipReason::MatrixFailFast(failing_sibling.clone()),
                            TargetState::Failed,
                        )
                    })
                })
            });
            if let Some((skip_reason, state)) = skip {
                let outcome = crate::step::skipped_step(step, skip_reason);
                completed_targets.insert(step.name.as_str().to_owned(), state);
                completed_outcomes.push((slot_of_step[step_index], outcome));
                for &child in &dependents[step_index] {
                    assert!(remaining_step_deps[child] > 0);
                    remaining_step_deps[child] -= 1;
                    if remaining_step_deps[child] == 0 {
                        unlocked_queue.push_back(child);
                    }
                }
            } else {
                ready_queue.push_back(step_index);
            }
        }

        while active.len() < step_concurrency {
            let Some(pos) = ready_queue.iter().position(|&step_index| {
                config.steps[step_index].matrix.as_ref().is_none_or(|matrix| {
                    matrix.max_parallel.is_none_or(|limit| {
                        active_by_group.get(matrix.group.as_str()).copied().unwrap_or(0)
                            < usize::from(limit.get())
                    })
                })
            }) else {
                break;
            };
            let step_index = ready_queue.remove(pos).unwrap_or_else(|| unreachable!());
            let step = &config.steps[step_index];
            if let Some(matrix) = &step.matrix {
                *active_by_group.entry(matrix.group.as_str()).or_insert(0) += 1;
            }
            let future = crate::step::execute_step_with_masker(
                repo_dir,
                step,
                context,
                &pipeline_config.step,
                secret_store,
                &masker,
                log_sink,
            );
            active.push((step_index, Box::pin(future)));
        }

        if active.is_empty() {
            assert_eq!(
                completed_outcomes.len(),
                total_steps,
                "topological_order guarantees progress"
            );
            break;
        }
        assert!(active.len() <= step_concurrency);

        let completed = std::future::poll_fn(|poll_ctx| {
            let mut ready = Vec::new();
            let mut idx = 0;
            while idx < active.len() {
                if let std::task::Poll::Ready(output) = active[idx].1.as_mut().poll(poll_ctx) {
                    let (step_index, _) = active.swap_remove(idx);
                    ready.push((step_index, output));
                } else {
                    idx += 1;
                }
            }
            if ready.is_empty() { std::task::Poll::Pending } else { std::task::Poll::Ready(ready) }
        })
        .await;
        assert_ne!(completed.len(), 0);

        for (step_index, output) in completed {
            let outcome = output.map_err(PipelineError::Step)?;
            let step = &config.steps[step_index];
            if let Some(matrix) = &step.matrix {
                let count = active_by_group
                    .get_mut(matrix.group.as_str())
                    .unwrap_or_else(|| unreachable!("active matrix step tracked in map"));
                assert!(*count > 0);
                *count -= 1;
            }
            let state = match &outcome.status {
                crate::step::StepStatus::Succeeded => TargetState::Succeeded,
                crate::step::StepStatus::Skipped(_) => TargetState::Skipped,
                crate::step::StepStatus::Failed { .. } | crate::step::StepStatus::TimedOut => {
                    if step.allow_failure {
                        TargetState::Succeeded
                    } else {
                        TargetState::Failed
                    }
                },
            };
            completed_targets.insert(step.name.as_str().to_owned(), state);
            completed_outcomes.push((slot_of_step[step_index], outcome));
            for &child in &dependents[step_index] {
                assert!(remaining_step_deps[child] > 0);
                remaining_step_deps[child] -= 1;
                if remaining_step_deps[child] == 0 {
                    unlocked_queue.push_back(child);
                }
            }

            if state == TargetState::Failed
                && let Some(matrix) = &step.matrix
                && matrix.fail_fast
            {
                let group_key = matrix.group.as_str();
                let failing_name = failed_fast_groups
                    .entry(group_key)
                    .or_insert_with(|| step.name.as_str().to_owned())
                    .clone();
                let mut idx = 0;
                while idx < active.len() {
                    let sibling_idx = active[idx].0;
                    let is_sibling = config.steps[sibling_idx]
                        .matrix
                        .as_ref()
                        .is_some_and(|other| other.group.as_str() == group_key);
                    if is_sibling {
                        let (_, running_future) = active.swap_remove(idx);
                        drop(running_future);
                        let count = active_by_group
                            .get_mut(group_key)
                            .unwrap_or_else(|| unreachable!("active sibling tracked in map"));
                        assert!(*count > 0);
                        *count -= 1;
                        let sibling = &config.steps[sibling_idx];
                        let skip_outcome = crate::step::skipped_step(
                            sibling,
                            crate::step::StepSkipReason::MatrixFailFast(failing_name.clone()),
                        );
                        completed_targets
                            .insert(sibling.name.as_str().to_owned(), TargetState::Failed);
                        completed_outcomes.push((slot_of_step[sibling_idx], skip_outcome));
                        for &child in &dependents[sibling_idx] {
                            assert!(remaining_step_deps[child] > 0);
                            remaining_step_deps[child] -= 1;
                            if remaining_step_deps[child] == 0 {
                                unlocked_queue.push_back(child);
                            }
                        }
                    } else {
                        idx += 1;
                    }
                }
                let mut kept = std::collections::VecDeque::with_capacity(ready_queue.len());
                while let Some(queued_idx) = ready_queue.pop_front() {
                    let is_sibling = config.steps[queued_idx]
                        .matrix
                        .as_ref()
                        .is_some_and(|other| other.group.as_str() == group_key);
                    if is_sibling {
                        let sibling = &config.steps[queued_idx];
                        let skip_outcome = crate::step::skipped_step(
                            sibling,
                            crate::step::StepSkipReason::MatrixFailFast(failing_name.clone()),
                        );
                        completed_targets
                            .insert(sibling.name.as_str().to_owned(), TargetState::Failed);
                        completed_outcomes.push((slot_of_step[queued_idx], skip_outcome));
                        for &child in &dependents[queued_idx] {
                            assert!(remaining_step_deps[child] > 0);
                            remaining_step_deps[child] -= 1;
                            if remaining_step_deps[child] == 0 {
                                unlocked_queue.push_back(child);
                            }
                        }
                    } else {
                        kept.push_back(queued_idx);
                    }
                }
                ready_queue = kept;
            }
        }
    }

    assert_eq!(completed_outcomes.len(), total_steps, "all DAG steps must complete");
    completed_outcomes.sort_by_key(|(slot, _)| *slot);
    let step_outcomes: Vec<crate::step::StepOutcome> =
        completed_outcomes.into_iter().map(|(_, outcome)| outcome).collect();

    Ok(PipelineOutcome { eval, nix_eval_errors, nix_builds, check_skips, steps: step_outcomes })
}

fn check_dependencies(
    step: &crate::config::StepConfig,
    context: &crate::config::RunContext,
    completed: &std::collections::BTreeMap<String, TargetState>,
) -> Option<(crate::step::StepSkipReason, TargetState)> {
    if !step.matches_context(context) {
        return Some((crate::step::StepSkipReason::ConditionNotMet, TargetState::Filtered));
    }
    let mut failed = None;
    let mut skipped = None;
    for dep in &step.needs {
        let name = dep.as_str();
        match completed.get(name) {
            Some(TargetState::Succeeded) => {},
            Some(TargetState::Failed) => {
                failed.get_or_insert(name);
            },
            Some(TargetState::Skipped) => {
                skipped.get_or_insert(name);
            },
            Some(TargetState::Filtered) | None => {
                return Some((
                    crate::step::StepSkipReason::DependencySkipped(name.to_owned()),
                    TargetState::Filtered,
                ));
            },
        }
    }
    match step.when.status {
        crate::config::StepWhenStatus::OnSuccess => {
            if let Some(name) = failed {
                return Some((
                    crate::step::StepSkipReason::DependencyFailed(name.to_owned()),
                    TargetState::Failed,
                ));
            }
            skipped.map(|name| {
                (
                    crate::step::StepSkipReason::DependencySkipped(name.to_owned()),
                    TargetState::Skipped,
                )
            })
        },
        crate::config::StepWhenStatus::OnFailure if failed.is_none() => {
            Some((crate::step::StepSkipReason::ConditionNotMet, TargetState::Skipped))
        },
        crate::config::StepWhenStatus::OnFailure | crate::config::StepWhenStatus::Always => None,
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn cascades_dependency_failures_and_skips_in_dag_order() {
        let toml = r#"
[nix]
enabled = false

[[steps]]
name = "prepare"
command = "echo ok"

[[steps]]
name = "failing-check"
needs = ["prepare"]
command = "echo boom >&2; exit 2"

[[steps]]
name = "downstream-after-fail"
needs = ["failing-check"]
command = "echo should-never-run"

[[steps]]
name = "main-only"
when = { branch = ["main"], event = ["push"] }
command = "echo main"

[[steps]]
name = "downstream-after-skip"
needs = ["main-only"]
command = "echo should-also-skip"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let pipeline_cfg = crate::pipeline::PipelineConfig {
            nix: crate::nix::NixExecutorConfig::new(limits, runtime_env.clone()),
            step: crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env),
            flake_ref_override: None,
        };
        let reporter = crate::nix::MemoryEvalReporter::new();
        let sink = crate::logs::MemoryLogSink::new();
        let temp = crate::nix::TempDirGuard::create("garimpo-pipeline-test").unwrap();

        let outcome = crate::pipeline::run_pipeline(
            temp.path(),
            &config,
            &crate::config::RunContext::pull_request("refs/heads/feature"),
            &pipeline_cfg,
            &crate::secrets::SecretStore::new(),
            &reporter,
            &sink,
        )
        .await
        .unwrap();

        assert!(!outcome.succeeded());
        let by_name: std::collections::BTreeMap<&str, &crate::step::StepStatus> =
            outcome.steps.iter().map(|s| (s.name.as_str(), &s.status)).collect();

        assert_eq!(by_name["prepare"], &crate::step::StepStatus::Succeeded);
        assert_eq!(
            by_name["failing-check"],
            &crate::step::StepStatus::Failed { exit_code: Some(2) }
        );
        assert_eq!(
            by_name["downstream-after-fail"],
            &crate::step::StepStatus::Skipped(crate::step::StepSkipReason::DependencyFailed(
                "failing-check".to_owned()
            ))
        );
        assert_eq!(
            by_name["main-only"],
            &crate::step::StepStatus::Skipped(crate::step::StepSkipReason::ConditionNotMet)
        );
        assert_eq!(
            by_name["downstream-after-skip"],
            &crate::step::StepStatus::Skipped(crate::step::StepSkipReason::DependencySkipped(
                "main-only".to_owned()
            ))
        );
        assert!(!sink.combined_text().contains("should-never-run"));
        assert!(!sink.combined_text().contains("should-also-skip"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn sticky_nix_failure_and_eval_error_aliases_block_downstream_steps() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = crate::nix::TempDirGuard::create("garimpo-pipeline-alias").unwrap();
        std::fs::write(temp.path().join("flake.nix"), "{ outputs = _: {}; }\n").unwrap();

        let fake_eval = temp.path().join("fake-eval");
        let eval_script = "#!/bin/sh\nset -eu\n\
             case \"$*\" in\n\
               *packages.x86_64-linux.default*)\n\
                 printf '%s\\n' '{\"attr\":\"\",\"attrPath\":[],\
                 \"drvPath\":\"/nix/store/pkg-default.drv\",\"name\":\"default\",\
                 \"outputs\":{\"out\":\"/nix/store/pkg-default-out\"},\
                 \"cacheStatus\":\"notBuilt\",\"system\":\"x86_64-linux\"}'\n\
                 ;;\n\
               *)\n\
                 printf '%s\\n' '{\"attr\":\"default\",\"attrPath\":[\"default\"],\
                 \"drvPath\":\"/nix/store/chk-default.drv\",\"name\":\"default\",\
                 \"outputs\":{\"out\":\"/nix/store/chk-default-out\"},\
                 \"cacheStatus\":\"notBuilt\",\"system\":\"x86_64-linux\"}'\n\
                 printf '%s\\n' '{\"attr\":\"clippy\",\"attrPath\":[\"clippy\"],\
                 \"error\":\"eval boom\"}'\n\
                 ;;\n\
             esac\n";
        std::fs::write(&fake_eval, eval_script).unwrap();
        std::fs::set_permissions(&fake_eval, std::fs::Permissions::from_mode(0o755)).unwrap();

        let fake_nix = temp.path().join("fake-nix");
        let nix_script = "#!/bin/sh\nset -eu\n\
             case \"$*\" in\n\
               *chk-default.drv*) exit 1 ;;\n\
               *) echo built ;;\n\
             esac\n";
        std::fs::write(&fake_nix, nix_script).unwrap();
        std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

        let toml = r#"
[nix]
extra_outputs = ["packages.{system}.default"]

[[steps]]
name = "deploy-default"
needs = ["default"]
command = "echo deployed-default"

[[steps]]
name = "after-clippy"
needs = ["clippy"]
command = "echo ran-after-clippy"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let mut nix_cfg = crate::nix::NixExecutorConfig::new(limits, runtime_env.clone());
        crate::nix::roots::install_fake_store(temp.path(), &mut nix_cfg.runtime_env).unwrap();
        nix_cfg.nix_eval_jobs_binary = fake_eval.display().to_string();
        nix_cfg.nix_binary = fake_nix.display().to_string();
        let pipeline_cfg = crate::pipeline::PipelineConfig {
            nix: nix_cfg,
            step: crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env),
            flake_ref_override: None,
        };
        let reporter = crate::nix::MemoryEvalReporter::new();
        let sink = crate::logs::MemoryLogSink::new();

        let outcome = crate::pipeline::run_pipeline(
            temp.path(),
            &config,
            &crate::config::RunContext::push("refs/heads/main"),
            &pipeline_cfg,
            &crate::secrets::SecretStore::new(),
            &reporter,
            &sink,
        )
        .await
        .unwrap();

        assert!(!outcome.succeeded());
        assert_eq!(outcome.nix_eval_errors.len(), 1);
        let by_name: std::collections::BTreeMap<&str, &crate::step::StepStatus> =
            outcome.steps.iter().map(|s| (s.name.as_str(), &s.status)).collect();
        assert_eq!(
            by_name["deploy-default"],
            &crate::step::StepStatus::Skipped(crate::step::StepSkipReason::DependencyFailed(
                "default".to_owned()
            ))
        );
        assert_eq!(
            by_name["after-clippy"],
            &crate::step::StepStatus::Skipped(crate::step::StepSkipReason::DependencyFailed(
                "clippy".to_owned()
            ))
        );
        assert!(!sink.combined_text().contains("deployed-default"));
        assert!(!sink.combined_text().contains("ran-after-clippy"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn pipeline_execution_stats_captures_cache_hits_eval_status_timings_and_log_loss() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = crate::nix::TempDirGuard::create("garimpo-pipeline-stats").unwrap();
        std::fs::write(temp.path().join("flake.nix"), "{ outputs = _: {}; }\n").unwrap();

        let fake_eval = temp.path().join("fake-eval");
        let eval_script = "#!/bin/sh\nset -eu\n\
             printf '%s\\n' '{\"attr\":\"chk-local\",\"attrPath\":[\"chk-local\"],\
             \"drvPath\":\"/nix/store/chk-local.drv\",\"name\":\"chk-local\",\
             \"outputs\":{\"out\":\"/nix/store/chk-local-out\"},\
             \"cacheStatus\":\"local\",\"system\":\"x86_64-linux\"}'\n\
             printf '%s\\n' '{\"attr\":\"chk-cached\",\"attrPath\":[\"chk-cached\"],\
             \"drvPath\":\"/nix/store/chk-cached.drv\",\"name\":\"chk-cached\",\
             \"outputs\":{\"out\":\"/nix/store/chk-cached-out\"},\
             \"cacheStatus\":\"cached\",\"system\":\"x86_64-linux\"}'\n\
             printf '%s\\n' '{\"attr\":\"chk-built\",\"attrPath\":[\"chk-built\"],\
             \"drvPath\":\"/nix/store/chk-built.drv\",\"name\":\"chk-built\",\
             \"outputs\":{\"out\":\"/nix/store/chk-built-out\"},\
             \"cacheStatus\":\"notBuilt\",\"system\":\"x86_64-linux\"}'\n\
             printf '%s\\n' '{\"attr\":\"chk-unknown\",\"attrPath\":[\"chk-unknown\"],\
             \"drvPath\":\"/nix/store/chk-unknown.drv\",\"name\":\"chk-unknown\",\
             \"outputs\":{\"out\":\"/nix/store/chk-unknown-out\"},\
             \"system\":\"x86_64-linux\"}'\n";
        std::fs::write(&fake_eval, eval_script).unwrap();
        std::fs::set_permissions(&fake_eval, std::fs::Permissions::from_mode(0o755)).unwrap();

        let fake_nix = temp.path().join("fake-nix");
        let nix_script = "#!/bin/sh\nset -eu\n\
             printf '0123456789abcdef0123456789abcdef0123456789abcdef\\n'\n";
        std::fs::write(&fake_nix, nix_script).unwrap();
        std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

        let config = crate::config::CiConfig::zero_config_flake(crate::NixSystem::X86_64Linux);
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let mut nix_cfg = crate::nix::NixExecutorConfig::new(limits, runtime_env.clone());
        crate::nix::roots::install_fake_store(temp.path(), &mut nix_cfg.runtime_env).unwrap();
        nix_cfg.nix_eval_jobs_binary = fake_eval.display().to_string();
        nix_cfg.nix_binary = fake_nix.display().to_string();
        nix_cfg.log_budget = crate::logs::LogBudget::new(16, 16);
        let pipeline_cfg = crate::pipeline::PipelineConfig {
            nix: nix_cfg,
            step: crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env),
            flake_ref_override: None,
        };
        let reporter = crate::nix::MemoryEvalReporter::new();
        let sink = crate::logs::MemoryLogSink::new();

        let outcome = crate::pipeline::run_pipeline(
            temp.path(),
            &config,
            &crate::config::RunContext::push("refs/heads/main"),
            &pipeline_cfg,
            &crate::secrets::SecretStore::new(),
            &reporter,
            &sink,
        )
        .await
        .unwrap();

        assert!(outcome.succeeded());
        let stats = outcome.execution_stats(Some(std::time::Duration::from_millis(750)), 42);
        assert_eq!(stats.nix_builds, Some(crate::proto::NixBuildCounts { built: 2, cached: 2 }));
        assert_eq!(
            stats.eval_cache_status,
            Some(crate::proto::EvalCacheStatusCounts {
                local: 1,
                cached: 1,
                not_built: 1,
                unknown: 1,
            })
        );
        assert_eq!(
            stats.checkout_duration,
            Some(prost_types::Duration { seconds: 0, nanos: 750_000_000 })
        );
        assert!(stats.eval_duration.is_some());
        assert!(stats.build_duration.is_some());
        assert_eq!(stats.upload_duration, None);
        assert!(stats.log_bytes_lost.unwrap() > 42);
    }

    #[test]
    fn pipeline_execution_stats_omits_build_duration_when_only_skipped_steps_exist() {
        let outcome = crate::pipeline::PipelineOutcome {
            eval: None,
            nix_eval_errors: Vec::new(),
            nix_builds: Vec::new(),
            check_skips: crate::check_conditions::Skips::new(),
            steps: vec![crate::step::skipped_outcome(
                "deploy",
                crate::step::StepSkipReason::ConditionNotMet,
            )],
        };
        let stats = outcome.execution_stats(None, 0);
        assert_eq!(stats.nix_builds, None);
        assert_eq!(stats.eval_cache_status, None);
        assert_eq!(stats.eval_duration, None);
        assert_eq!(stats.build_duration, None);
        assert_eq!(stats.upload_duration, None);
        assert_eq!(stats.log_bytes_lost, Some(0));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn schedules_dag_steps_concurrently_without_waiting_for_unrelated_waves() {
        let temp = crate::nix::TempDirGuard::create("garimpo-pipeline-par").unwrap();
        let dir = temp.path().display();
        let toml = format!(
            r#"
[nix]
enabled = false

[[steps]]
name = "fast"
command = "touch '{dir}/fast.done'"

[[steps]]
name = "slow"
command = """
i=0
while [ ! -f '{dir}/after-fast.done' ] && [ "$i" -lt 300 ]; do
  sleep 0.01
  i=$((i + 1))
done
[ -f '{dir}/after-fast.done' ]
touch '{dir}/slow.done'
"""

[[steps]]
name = "after-fast"
needs = ["fast"]
command = "[ -f '{dir}/fast.done' ] && touch '{dir}/after-fast.done'"

[[steps]]
name = "join"
needs = ["after-fast", "slow"]
command = "[ -f '{dir}/after-fast.done' ] && [ -f '{dir}/slow.done' ] && echo joined"
"#
        );
        let config = crate::config::CiConfig::parse_toml(&toml).unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let pipeline_cfg = crate::pipeline::PipelineConfig {
            nix: crate::nix::NixExecutorConfig::new(limits, runtime_env.clone()),
            step: crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env),
            flake_ref_override: None,
        };
        let reporter = crate::nix::MemoryEvalReporter::new();
        let sink = crate::logs::MemoryLogSink::new();

        let outcome = crate::pipeline::run_pipeline(
            temp.path(),
            &config,
            &crate::config::RunContext::push("refs/heads/main"),
            &pipeline_cfg,
            &crate::secrets::SecretStore::new(),
            &reporter,
            &sink,
        )
        .await
        .unwrap();

        assert!(outcome.succeeded(), "{:?}", outcome.steps);
        let expected_names: Vec<&str> = config
            .topological_order()
            .unwrap()
            .into_iter()
            .map(|index| config.steps[index].name.as_str())
            .collect();
        let names: Vec<&str> = outcome.steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, expected_names);
        assert!(sink.combined_text().contains("joined"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn builds_independent_nix_derivations_concurrently() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = crate::nix::TempDirGuard::create("garimpo-pipeline-nix-par").unwrap();
        std::fs::write(temp.path().join("flake.nix"), "{ outputs = _: {}; }\n").unwrap();
        let barrier = temp.path().join("barrier");
        std::fs::create_dir(&barrier).unwrap();

        let fake_eval = temp.path().join("fake-eval");
        let eval_script = "#!/bin/sh\nset -eu\n\
             printf '%s\\n' '{\"attr\":\"chk-a\",\"attrPath\":[\"chk-a\"],\
             \"drvPath\":\"/nix/store/chk-a.drv\",\"name\":\"chk-a\",\
             \"outputs\":{\"out\":\"/nix/store/chk-a-out\"},\
             \"cacheStatus\":\"notBuilt\",\"system\":\"x86_64-linux\"}'\n\
             printf '%s\\n' '{\"attr\":\"chk-b\",\"attrPath\":[\"chk-b\"],\
             \"drvPath\":\"/nix/store/chk-b.drv\",\"name\":\"chk-b\",\
             \"outputs\":{\"out\":\"/nix/store/chk-b-out\"},\
             \"cacheStatus\":\"notBuilt\",\"system\":\"x86_64-linux\"}'\n";
        std::fs::write(&fake_eval, eval_script).unwrap();
        std::fs::set_permissions(&fake_eval, std::fs::Permissions::from_mode(0o755)).unwrap();

        let fake_nix = temp.path().join("fake-nix");
        let nix_script = format!(
            "#!/bin/sh\nset -eu\n\
             case \"$*\" in\n\
               *chk-a.drv*)\n\
                 touch '{barrier}/a.started'\n\
                 i=0\n\
                 while [ ! -f '{barrier}/b.started' ] && [ \"$i\" -lt 300 ]; do\n\
                   sleep 0.01\n\
                   i=$((i + 1))\n\
                 done\n\
                 [ -f '{barrier}/b.started' ]\n\
                 ;;\n\
               *chk-b.drv*)\n\
                 touch '{barrier}/b.started'\n\
                 i=0\n\
                 while [ ! -f '{barrier}/a.started' ] && [ \"$i\" -lt 300 ]; do\n\
                   sleep 0.01\n\
                   i=$((i + 1))\n\
                 done\n\
                 [ -f '{barrier}/a.started' ]\n\
                 ;;\n\
             esac\n",
            barrier = barrier.display(),
        );
        std::fs::write(&fake_nix, nix_script).unwrap();
        std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

        let config = crate::config::CiConfig::zero_config_flake(crate::NixSystem::X86_64Linux);
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let mut nix_cfg = crate::nix::NixExecutorConfig::new(limits, runtime_env.clone());
        crate::nix::roots::install_fake_store(temp.path(), &mut nix_cfg.runtime_env).unwrap();
        nix_cfg.nix_eval_jobs_binary = fake_eval.display().to_string();
        nix_cfg.nix_binary = fake_nix.display().to_string();
        let pipeline_cfg = crate::pipeline::PipelineConfig {
            nix: nix_cfg,
            step: crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env),
            flake_ref_override: None,
        };
        let reporter = crate::nix::MemoryEvalReporter::new();
        let sink = crate::logs::MemoryLogSink::new();

        let outcome = crate::pipeline::run_pipeline(
            temp.path(),
            &config,
            &crate::config::RunContext::push("refs/heads/main"),
            &pipeline_cfg,
            &crate::secrets::SecretStore::new(),
            &reporter,
            &sink,
        )
        .await
        .unwrap();

        assert!(outcome.succeeded());
        assert_eq!(outcome.nix_builds.len(), 2);
        assert_eq!(outcome.nix_builds[0].short_name, "chk-a");
        assert_eq!(outcome.nix_builds[1].short_name, "chk-b");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn nix_when_skips_checks_and_their_dependents_except_on_the_default_branch() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = crate::nix::TempDirGuard::create("garimpo-pipeline-when").unwrap();
        std::fs::write(temp.path().join("flake.nix"), "{ outputs = _: {}; }\n").unwrap();
        let line = |attr: &str, name: &str| {
            let line = serde_json::json!({
                "attr": attr,
                "drvPath": format!("/nix/store/chk-{name}.drv"),
                "outputs": { "out": format!("/nix/store/chk-{name}-out") },
                "system": "x86_64-linux",
            });
            format!("echo '{line}'\n")
        };
        let eval_script = format!(
            "#!/bin/sh\ncase \"$*\" in\n*#packages.*) {} ;;\n*) {}{} ;;\nesac\n",
            line("", "docs-image").trim_end(),
            line("boot", "boot"),
            line("docs", "docs").trim_end(),
        );
        let fake_eval = temp.path().join("fake-eval");
        let fake_nix = temp.path().join("fake-nix");
        for (path, script) in [(&fake_eval, eval_script.as_str()), (&fake_nix, "#!/bin/sh\n")] {
            std::fs::write(path, script).unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let toml = r#"
[nix]
extra_outputs = ["packages.{system}.docs"]
[nix.when.boot]
branch = ["main"]
[nix.when."checks.{system}.docs"]
paths = ["docs/**"]
[nix.when."packages.{system}.docs"]
event = ["tag"]
[[steps]]
name = "after-boot"
needs = ["boot"]
command = "true"
[[steps]]
name = "after-docs"
needs = ["docs"]
command = "true"
[[steps]]
name = "after-image"
needs = ["packages.x86_64-linux.docs"]
command = "true"
"#;
        let image = "packages.x86_64-linux.docs";
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let mut nix_cfg = crate::nix::NixExecutorConfig::new(limits, runtime_env.clone());
        crate::nix::roots::install_fake_store(temp.path(), &mut nix_cfg.runtime_env).unwrap();
        nix_cfg.nix_eval_jobs_binary = fake_eval.display().to_string();
        nix_cfg.nix_binary = fake_nix.display().to_string();
        let pipeline_cfg = crate::pipeline::PipelineConfig {
            nix: nix_cfg,
            step: crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env),
            flake_ref_override: None,
        };
        let run = async |toml: &str, ref_name: &str| {
            crate::pipeline::run_pipeline(
                temp.path(),
                &crate::config::CiConfig::parse_toml(toml).unwrap(),
                &crate::config::RunContext::push(ref_name),
                &pipeline_cfg,
                &crate::secrets::SecretStore::new(),
                &crate::nix::MemoryEvalReporter::new(),
                &crate::logs::MemoryLogSink::new(),
            )
            .await
        };

        let dev = run(toml, "refs/heads/dev").await.unwrap();
        assert!(dev.succeeded());
        let built: Vec<&str> = dev.nix_builds.iter().map(|build| build.job_name.as_str()).collect();
        assert_eq!(built, ["docs"]);
        assert_eq!(
            dev.check_skips,
            [
                ("boot".to_owned(), crate::config::OutputSkip::Branch),
                (image.to_owned(), crate::config::OutputSkip::Event),
            ]
            .into()
        );
        let left_out = |name: &str| {
            crate::step::StepStatus::Skipped(crate::step::StepSkipReason::DependencySkipped(
                name.to_owned(),
            ))
        };
        let statuses = |outcome: &crate::pipeline::PipelineOutcome| {
            outcome.steps.iter().map(|step| step.status.clone()).collect::<Vec<_>>()
        };
        let succeeded = crate::step::StepStatus::Succeeded;
        assert_eq!(statuses(&dev), [left_out("boot"), succeeded.clone(), left_out(image)]);

        let main = run(toml, "refs/heads/main").await.unwrap();
        assert_eq!(main.nix_builds.len(), 3);
        assert!(main.check_skips.is_empty());
        assert_eq!(statuses(&main), [succeeded.clone(), succeeded.clone(), succeeded]);

        let error = run("[nix.when.bot]\nbranch = [\"main\"]\n", "refs/heads/main").await;
        assert!(error.unwrap_err().to_string().contains("nix.when names \"bot\""));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn waits_for_step_with_same_name_as_nix_check_before_running_downstream() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = crate::nix::TempDirGuard::create("garimpo-pipeline-collide").unwrap();
        std::fs::write(temp.path().join("flake.nix"), "{ outputs = _: {}; }\n").unwrap();
        let marker = temp.path().join("step-lint.done");

        let fake_eval = temp.path().join("fake-eval");
        let eval_script = "#!/bin/sh\nset -eu\n\
             printf '%s\\n' '{\"attr\":\"lint\",\"attrPath\":[\"lint\"],\
             \"drvPath\":\"/nix/store/chk-lint.drv\",\"name\":\"lint\",\
             \"outputs\":{\"out\":\"/nix/store/chk-lint-out\"},\
             \"cacheStatus\":\"notBuilt\",\"system\":\"x86_64-linux\"}'\n";
        std::fs::write(&fake_eval, eval_script).unwrap();
        std::fs::set_permissions(&fake_eval, std::fs::Permissions::from_mode(0o755)).unwrap();

        let fake_nix = temp.path().join("fake-nix");
        std::fs::write(&fake_nix, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

        let toml = format!(
            r#"
[[steps]]
name = "lint"
command = "sleep 0.1; touch '{}'; exit 1"

[[steps]]
name = "publish"
needs = ["lint"]
command = "touch '{}/publish.ran'"
"#,
            marker.display(),
            temp.path().display(),
        );
        let config = crate::config::CiConfig::parse_toml(&toml).unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let mut nix_cfg = crate::nix::NixExecutorConfig::new(limits, runtime_env.clone());
        crate::nix::roots::install_fake_store(temp.path(), &mut nix_cfg.runtime_env).unwrap();
        nix_cfg.nix_eval_jobs_binary = fake_eval.display().to_string();
        nix_cfg.nix_binary = fake_nix.display().to_string();
        let pipeline_cfg = crate::pipeline::PipelineConfig {
            nix: nix_cfg,
            step: crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env),
            flake_ref_override: None,
        };
        let reporter = crate::nix::MemoryEvalReporter::new();
        let sink = crate::logs::MemoryLogSink::new();

        let outcome = crate::pipeline::run_pipeline(
            temp.path(),
            &config,
            &crate::config::RunContext::push("refs/heads/main"),
            &pipeline_cfg,
            &crate::secrets::SecretStore::new(),
            &reporter,
            &sink,
        )
        .await
        .unwrap();

        assert!(marker.exists(), "step `lint` must have run to completion");
        assert!(
            !temp.path().join("publish.ran").exists(),
            "downstream `publish` must wait for step `lint` and skip on its failure",
        );
        assert_eq!(outcome.steps.len(), 2);
        assert!(matches!(outcome.steps[0].status, crate::step::StepStatus::Failed { .. }));
        assert_eq!(
            outcome.steps[1].status,
            crate::step::StepStatus::Skipped(crate::step::StepSkipReason::DependencyFailed(
                "lint".to_owned(),
            )),
        );
    }

    #[test]
    fn filter_steps_for_targets_keeps_requested_and_transitive_dependencies() {
        let toml = r#"
[nix]
enabled = false

[[steps]]
name = "prepare"
command = "echo prepare"

[[steps]]
name = "build"
needs = ["prepare"]
command = "echo build"

[[steps]]
name = "deploy"
needs = ["build"]
command = "echo deploy"

[[steps]]
name = "unrelated"
command = "echo unrelated"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();

        let empty = crate::pipeline::filter_steps_for_targets(&config, &[]).unwrap();
        assert_eq!(empty.steps.len(), 4);

        let deploy = crate::config::StepName::parse("deploy").unwrap();
        let filtered =
            crate::pipeline::filter_steps_for_targets(&config, std::slice::from_ref(&deploy))
                .unwrap();
        let names: Vec<&str> = filtered.steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["prepare", "build", "deploy"]);

        let duplicate =
            crate::pipeline::filter_steps_for_targets(&config, &[deploy.clone(), deploy]).unwrap();
        let dup_names: Vec<&str> = duplicate.steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(dup_names, vec!["prepare", "build", "deploy"]);
    }

    #[test]
    fn filter_steps_for_targets_preserves_external_dependencies_and_rejects_unknown_steps() {
        let toml = r#"
[nix]
enabled = true

[[steps]]
name = "after-nix"
needs = ["clippy"]
command = "echo after-nix"

[[steps]]
name = "other"
command = "echo other"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();

        let after_nix = crate::config::StepName::parse("after-nix").unwrap();
        let filtered = crate::pipeline::filter_steps_for_targets(&config, &[after_nix]).unwrap();
        let names: Vec<&str> = filtered.steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["after-nix"]);
        assert!(filtered.nix.enabled);

        let other = crate::config::StepName::parse("other").unwrap();
        let filtered_other = crate::pipeline::filter_steps_for_targets(&config, &[other]).unwrap();
        let other_names: Vec<&str> = filtered_other.steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(other_names, vec!["other"]);
        assert!(!filtered_other.nix.enabled);

        let unknown = crate::config::StepName::parse("missing-step").unwrap();
        let err = crate::pipeline::filter_steps_for_targets(&config, &[unknown]).unwrap_err();
        let is_unknown = matches!(
            err,
            crate::pipeline::PipelineError::UnknownStep(name) if name == "missing-step"
        );
        assert!(is_unknown);
    }

    #[tokio::test]
    async fn retries_flaky_step_and_allows_soft_failure_without_blocking_downstream() {
        let temp = crate::nix::TempDirGuard::create("garimpo-pipeline-retry-allow").unwrap();
        let counter = temp.path().join("flaky.count");
        let toml = format!(
            r#"
[nix]
enabled = false

[[steps]]
name = "flaky"
max_attempts = 3
command = "echo 1 >> '{path}'; test $(wc -l < '{path}') -ge 2"

[[steps]]
name = "advisory"
needs = ["flaky"]
allow_failure = true
command = "exit 7"

[[steps]]
name = "after-advisory"
needs = ["advisory"]
command = "echo continued"
"#,
            path = counter.display(),
        );
        let config = crate::config::CiConfig::parse_toml(&toml).unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let pipeline_cfg = crate::pipeline::PipelineConfig {
            nix: crate::nix::NixExecutorConfig::new(limits, runtime_env.clone()),
            step: crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env),
            flake_ref_override: None,
        };
        let reporter = crate::nix::MemoryEvalReporter::new();
        let sink = crate::logs::MemoryLogSink::new();

        let outcome = crate::pipeline::run_pipeline(
            temp.path(),
            &config,
            &crate::config::RunContext::push("refs/heads/main"),
            &pipeline_cfg,
            &crate::secrets::SecretStore::new(),
            &reporter,
            &sink,
        )
        .await
        .unwrap();

        assert!(outcome.succeeded());
        assert_eq!(outcome.steps.len(), 3);
        assert_eq!(outcome.steps[0].status, crate::step::StepStatus::Succeeded);
        assert_eq!(outcome.steps[0].attempts, 2);
        assert_eq!(outcome.steps[1].status, crate::step::StepStatus::Failed { exit_code: Some(7) });
        assert!(outcome.steps[1].allow_failure);
        assert_eq!(outcome.steps[2].status, crate::step::StepStatus::Succeeded);
    }

    #[tokio::test]
    async fn evaluates_when_status_on_failure_and_always_with_branch_filters() {
        let temp = crate::nix::TempDirGuard::create("garimpo-pipeline-when-status").unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let pipeline_cfg = crate::pipeline::PipelineConfig {
            nix: crate::nix::NixExecutorConfig::new(limits, runtime_env.clone()),
            step: crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env),
            flake_ref_override: None,
        };
        let reporter = crate::nix::MemoryEvalReporter::new();
        let sink = crate::logs::MemoryLogSink::new();

        let failing_toml = r#"
[nix]
enabled = false

[[steps]]
name = "test"
command = "exit 1"

[[steps]]
name = "on-fail"
needs = ["test"]
when = { status = "on_failure" }
command = "echo failed"

[[steps]]
name = "cleanup"
needs = ["test"]
when = { status = "always" }
command = "echo cleanup"

[[steps]]
name = "main-only-cleanup"
needs = ["test"]
when = { branch = ["main"], status = "always" }
command = "echo main-cleanup"

[[steps]]
name = "after-filter"
needs = ["main-only-cleanup"]
when = { status = "always" }
command = "echo should-skip"

[[steps]]
name = "unneeded"
needs = ["cleanup"]
when = { status = "on_failure" }
command = "echo should-skip"

[[steps]]
name = "mixed"
needs = ["unneeded", "test"]
command = "echo should-skip"

[[steps]]
name = "after-mixed"
needs = ["mixed"]
when = { status = "on_failure" }
command = "echo failed"
"#;
        let failing_cfg = crate::config::CiConfig::parse_toml(failing_toml).unwrap();
        let fail_outcome = crate::pipeline::run_pipeline(
            temp.path(),
            &failing_cfg,
            &crate::config::RunContext::push("refs/heads/feature"),
            &pipeline_cfg,
            &crate::secrets::SecretStore::new(),
            &reporter,
            &sink,
        )
        .await
        .unwrap();

        assert!(!fail_outcome.succeeded());
        let fail_by_name: std::collections::BTreeMap<&str, &crate::step::StepStatus> =
            fail_outcome.steps.iter().map(|step| (step.name.as_str(), &step.status)).collect();
        assert_eq!(fail_by_name["on-fail"], &crate::step::StepStatus::Succeeded);
        assert_eq!(fail_by_name["cleanup"], &crate::step::StepStatus::Succeeded);
        assert_eq!(
            fail_by_name["main-only-cleanup"],
            &crate::step::StepStatus::Skipped(crate::step::StepSkipReason::ConditionNotMet),
        );

        assert_eq!(
            fail_by_name["after-filter"],
            &crate::step::StepStatus::Skipped(crate::step::StepSkipReason::DependencySkipped(
                "main-only-cleanup".to_owned()
            )),
        );
        assert!(fail_by_name["unneeded"].is_skipped());
        assert_eq!(fail_by_name["after-mixed"], &crate::step::StepStatus::Succeeded);

        let passing_toml = r#"
[nix]
enabled = false

[[steps]]
name = "test"
command = "echo ok"

[[steps]]
name = "on-fail"
needs = ["test"]
when = { status = "on_failure" }
command = "echo should-skip"

[[steps]]
name = "cleanup"
needs = ["test"]
when = { status = "always" }
command = "echo cleanup"
"#;
        let passing_cfg = crate::config::CiConfig::parse_toml(passing_toml).unwrap();
        let pass_outcome = crate::pipeline::run_pipeline(
            temp.path(),
            &passing_cfg,
            &crate::config::RunContext::push("refs/heads/main"),
            &pipeline_cfg,
            &crate::secrets::SecretStore::new(),
            &reporter,
            &sink,
        )
        .await
        .unwrap();

        assert!(pass_outcome.succeeded());
        let pass_by_name: std::collections::BTreeMap<&str, &crate::step::StepStatus> =
            pass_outcome.steps.iter().map(|step| (step.name.as_str(), &step.status)).collect();
        assert_eq!(
            pass_by_name["on-fail"],
            &crate::step::StepStatus::Skipped(crate::step::StepSkipReason::ConditionNotMet),
        );
        assert_eq!(pass_by_name["cleanup"], &crate::step::StepStatus::Succeeded);
    }

    #[test]
    fn filter_steps_for_targets_supports_matrix_groups_and_single_instances() {
        let toml = r#"
[nix]
enabled = false

[[steps]]
name = "prepare"
command = "echo prepare"

[[steps]]
name = "test"
needs = ["prepare"]
command = "echo {matrix.arch}-{matrix.profile}"
[steps.matrix]
arch = ["x86_64-linux", "aarch64-linux"]
profile = ["debug", "release"]
exclude = [{ arch = "aarch64-linux", profile = "release" }]

[[steps]]
name = "publish"
needs = ["test"]
command = "echo publish"

[[steps]]
name = "unrelated"
command = "echo unrelated"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();

        let group_target = crate::config::StepName::parse("test").unwrap();
        let group_filtered =
            crate::pipeline::filter_steps_for_targets(&config, &[group_target]).unwrap();
        let group_names: Vec<&str> = group_filtered.steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            group_names,
            vec![
                "prepare",
                "test/x86_64-linux/debug",
                "test/x86_64-linux/release",
                "test/aarch64-linux/debug",
            ]
        );

        let single_target = crate::config::StepName::parse("test/x86_64-linux/debug").unwrap();
        let single_filtered =
            crate::pipeline::filter_steps_for_targets(&config, &[single_target]).unwrap();
        let single_names: Vec<&str> =
            single_filtered.steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(single_names, vec!["prepare", "test/x86_64-linux/debug"]);

        let publish_target = crate::config::StepName::parse("publish").unwrap();
        let publish_filtered =
            crate::pipeline::filter_steps_for_targets(&config, &[publish_target]).unwrap();
        let publish_names: Vec<&str> =
            publish_filtered.steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            publish_names,
            vec![
                "prepare",
                "test/x86_64-linux/debug",
                "test/x86_64-linux/release",
                "test/aarch64-linux/debug",
                "publish",
            ]
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn matrix_max_parallel_caps_active_sibling_cells() {
        let temp = crate::nix::TempDirGuard::create("garimpo-pipeline-max-parallel").unwrap();
        let active_dir = temp.path().join("active");
        std::fs::create_dir_all(&active_dir).unwrap();
        let script = format!(
            "set -eu; d={dir:?}; f=\"$d/{cell}\"; touch \"$f\"; \
             n=$(ls -1 \"$d\" | wc -l); \
             if [ \"$n\" -gt 1 ]; then echo \"overlap=$n\" >&2; rm -f \"$f\"; exit 1; fi; \
             sleep 0.1; \
             n=$(ls -1 \"$d\" | wc -l); \
             rm -f \"$f\"; \
             if [ \"$n\" -gt 1 ]; then echo \"overlap=$n\" >&2; exit 1; fi",
            dir = active_dir.display(),
            cell = "{matrix.cell}",
        );
        let toml = format!(
            "[nix]\nenabled = false\n\n[[steps]]\nname = \"work\"\ncommand = {script:?}\n\
             [steps.matrix]\ncell = [\"a\", \"b\", \"c\"]\nmax_parallel = 1\n"
        );
        let config = crate::config::CiConfig::parse_toml(&toml).unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let pipeline_cfg = crate::pipeline::PipelineConfig {
            nix: crate::nix::NixExecutorConfig::new(limits, runtime_env.clone()),
            step: crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env),
            flake_ref_override: None,
        };
        let reporter = crate::nix::MemoryEvalReporter::new();
        let sink = crate::logs::MemoryLogSink::new();

        let outcome = crate::pipeline::run_pipeline(
            temp.path(),
            &config,
            &crate::config::RunContext::pull_request("refs/heads/main"),
            &pipeline_cfg,
            &crate::secrets::SecretStore::new(),
            &reporter,
            &sink,
        )
        .await
        .unwrap();

        assert!(outcome.succeeded());
        assert_eq!(outcome.steps.len(), 3);
        assert!(outcome.steps.iter().all(|s| s.status == crate::step::StepStatus::Succeeded));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn matrix_fail_fast_aborts_active_and_queued_siblings_without_affecting_unrelated() {
        let temp = crate::nix::TempDirGuard::create("garimpo-pipeline-fail-fast").unwrap();
        let toml = r#"
[nix]
enabled = false

[[steps]]
name = "cell-{matrix.id}"
command = "{matrix.cmd}"
[steps.matrix]
fail_fast = true
max_parallel = 2
include = [
  { id = "fail", cmd = "sleep 0.05; exit 1" },
  { id = "active", cmd = "sleep 30" },
  { id = "queued", cmd = "echo queued-should-not-run" },
]

[[steps]]
name = "unrelated"
command = "sleep 0.15; echo unrelated-ok"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let pipeline_cfg = crate::pipeline::PipelineConfig {
            nix: crate::nix::NixExecutorConfig::new(limits, runtime_env.clone()),
            step: crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env),
            flake_ref_override: None,
        };
        let reporter = crate::nix::MemoryEvalReporter::new();
        let sink = crate::logs::MemoryLogSink::new();

        let started = std::time::Instant::now();
        let outcome = crate::pipeline::run_pipeline(
            temp.path(),
            &config,
            &crate::config::RunContext::pull_request("refs/heads/main"),
            &pipeline_cfg,
            &crate::secrets::SecretStore::new(),
            &reporter,
            &sink,
        )
        .await
        .unwrap();

        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        assert!(!outcome.succeeded());
        let by_name: std::collections::BTreeMap<&str, &crate::step::StepStatus> =
            outcome.steps.iter().map(|s| (s.name.as_str(), &s.status)).collect();
        assert_eq!(by_name["cell-fail"], &crate::step::StepStatus::Failed { exit_code: Some(1) });
        assert_eq!(
            by_name["cell-active"],
            &crate::step::StepStatus::Skipped(crate::step::StepSkipReason::MatrixFailFast(
                "cell-fail".to_owned()
            ))
        );
        assert_eq!(
            by_name["cell-queued"],
            &crate::step::StepStatus::Skipped(crate::step::StepSkipReason::MatrixFailFast(
                "cell-fail".to_owned()
            ))
        );
        assert_eq!(by_name["unrelated"], &crate::step::StepStatus::Succeeded);
        assert!(!sink.combined_text().contains("queued-should-not-run"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn matrix_fail_fast_false_and_allow_failure_let_siblings_finish() {
        let temp = crate::nix::TempDirGuard::create("garimpo-pipeline-no-fail-fast").unwrap();
        let toml = r#"
[nix]
enabled = false

[[steps]]
name = "diag-{matrix.id}"
command = "{matrix.cmd}"
[steps.matrix]
fail_fast = false
max_parallel = 1
include = [
  { id = "bad", cmd = "exit 1" },
  { id = "good", cmd = "echo diag-good" },
]

[[steps]]
name = "soft-{matrix.id}"
allow_failure = true
command = "{matrix.cmd}"
[steps.matrix]
fail_fast = true
max_parallel = 1
include = [
  { id = "bad", cmd = "exit 1" },
  { id = "good", cmd = "echo soft-good" },
]
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let limits =
            crate::nix::EvalLimits::for_homelab_2(std::num::NonZeroU32::new(4).unwrap()).unwrap();
        let pipeline_cfg = crate::pipeline::PipelineConfig {
            nix: crate::nix::NixExecutorConfig::new(limits, runtime_env.clone()),
            step: crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env),
            flake_ref_override: None,
        };
        let reporter = crate::nix::MemoryEvalReporter::new();
        let sink = crate::logs::MemoryLogSink::new();

        let outcome = crate::pipeline::run_pipeline(
            temp.path(),
            &config,
            &crate::config::RunContext::pull_request("refs/heads/main"),
            &pipeline_cfg,
            &crate::secrets::SecretStore::new(),
            &reporter,
            &sink,
        )
        .await
        .unwrap();

        assert!(!outcome.succeeded());
        let by_name: std::collections::BTreeMap<&str, &crate::step::StepStatus> =
            outcome.steps.iter().map(|s| (s.name.as_str(), &s.status)).collect();
        assert_eq!(by_name["diag-bad"], &crate::step::StepStatus::Failed { exit_code: Some(1) });
        assert_eq!(by_name["diag-good"], &crate::step::StepStatus::Succeeded);
        assert_eq!(by_name["soft-bad"], &crate::step::StepStatus::Failed { exit_code: Some(1) });
        assert_eq!(by_name["soft-good"], &crate::step::StepStatus::Succeeded);
    }
}
