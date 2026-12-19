pub const SAMPLED_SUBJECTS_MAX: usize = 20;

const GRAFANA_CONCURRENCY_MAX: usize = 8;
const PROJECT_PROBES_TIME_MAX: std::time::Duration = std::time::Duration::from_secs(75);
const TEMPO_SEARCH_LIMIT: u32 = 50;
const GITHUB_LEDGER_CONCURRENCY_MAX: usize = 8;
const MODEL_CONCURRENCY_MAX: usize = 4;
const GITHUB_WRITE_CONCURRENCY_MAX: usize = 4;

const _: () = assert!(SAMPLED_SUBJECTS_MAX > 0);
const _: () = assert!(GRAFANA_CONCURRENCY_MAX > 0);
const _: () = assert!(GITHUB_LEDGER_CONCURRENCY_MAX > 0);
const _: () = assert!(MODEL_CONCURRENCY_MAX > 0);
const _: () = assert!(GITHUB_WRITE_CONCURRENCY_MAX > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    pub act: bool,
    pub bodies: bool,
}

#[derive(Debug)]
pub enum Error {
    Projects(String),
    Io(std::io::Error),
    Ledger(crate::sentinel::github::Error),
    Login(crate::sentinel::github::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Projects(error) => write!(formatter, "loading test projects: {error}"),
            Self::Io(error) => write!(formatter, "writing the report: {error}"),
            Self::Ledger(error) => write!(
                formatter,
                "the ledger could not be read, so nothing can be deduplicated: {error}"
            ),
            Self::Login(error) => write!(
                formatter,
                "the GitHub token's login could not be read (set SENTINEL_GITHUB_LOGIN for an app \
                 token): {error}"
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Outcome {
    pub findings: usize,
    pub probe_failures: usize,
    pub action_failures: usize,
    pub model_calls: usize,
    pub model_failures: usize,
    pub model_cap_skips: usize,
    pub tally: sentinel::triage::Tally,
}

impl Outcome {
    #[must_use]
    pub const fn clean(&self) -> bool {
        self.probe_failures == 0 && self.action_failures == 0
    }
}

pub struct Clients<'c> {
    pub pool: Option<&'c database::Pool>,
    pub grafana: &'c crate::sentinel::grafana::Grafana,
    pub github: &'c crate::sentinel::github::GitHub,
    pub login: Option<&'c str>,
    pub mcp: Option<&'c crate::sentinel::mcp::Mcp>,
    pub model: Option<&'c crate::sentinel::model::Model>,
}

pub(crate) struct Observed {
    pub(crate) findings: Vec<sentinel::finding::Finding>,
    pub(crate) failures: Vec<(sentinel::config::ProbeName, String)>,
}

async fn acquire_permit(limit: &tokio::sync::Semaphore) -> tokio::sync::SemaphorePermit<'_> {
    limit.acquire().await.unwrap_or_else(|_| unreachable!("concurrency semaphore is never closed"))
}

pub(crate) async fn run_bounded<T, Fut, R>(
    items: Vec<T>,
    concurrency_max: usize,
    mut make_future: impl FnMut(T) -> Fut,
) -> Vec<R>
where
    Fut: std::future::Future<Output = R> + Send + 'static,
    R: Send + 'static,
{
    match try_run_bounded(items, concurrency_max, |item| {
        let future = make_future(item);
        async move { Ok::<R, std::convert::Infallible>(future.await) }
    })
    .await
    {
        Ok(results) => results,
        Err(never) => match never {},
    }
}

async fn try_run_bounded<T, Fut, R, E>(
    items: Vec<T>,
    concurrency_max: usize,
    mut make_future: impl FnMut(T) -> Fut,
) -> Result<Vec<R>, E>
where
    Fut: std::future::Future<Output = Result<R, E>> + Send + 'static,
    R: Send + 'static,
    E: Send + 'static,
{
    assert!(concurrency_max > 0);
    let total = items.len();
    if total == 0 {
        return Ok(Vec::new());
    }
    let mut pending = items.into_iter().enumerate();
    let mut running = tokio::task::JoinSet::new();
    let mut results: Vec<Option<R>> = std::iter::repeat_with(|| None).take(total).collect();

    for _ in 0..total.min(concurrency_max) {
        let Some((index, item)) = pending.next() else {
            unreachable!("initial batch is bounded by total");
        };
        let future = make_future(item);
        running.spawn(async move { (index, future.await) });
    }

    let mut completed: usize = 0;
    while let Some(joined) = running.join_next().await {
        let (index, outcome) = match joined {
            Ok(pair) => pair,
            Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
            Err(_) => unreachable!("try_run_bounded tasks are never aborted before join"),
        };
        let value = outcome?;
        assert!(index < total);
        assert!(results[index].is_none());
        results[index] = Some(value);
        completed += 1;
        if let Some((next_index, next_item)) = pending.next() {
            let future = make_future(next_item);
            running.spawn(async move { (next_index, future.await) });
        }
    }
    assert_eq!(completed, total);

    let mut ordered = Vec::with_capacity(total);
    for slot in results {
        let Some(value) = slot else {
            unreachable!("every spawned task succeeded and populated its slot");
        };
        ordered.push(value);
    }
    assert_eq!(ordered.len(), total);
    Ok(ordered)
}

async fn observe_metric_probe(
    probe: sentinel::config::MetricProbe,
    grafana: crate::sentinel::grafana::Grafana,
    limit: std::sync::Arc<tokio::sync::Semaphore>,
    now: time::OffsetDateTime,
) -> Result<Vec<sentinel::finding::Finding>, (sentinel::config::ProbeName, String)> {
    let permit = acquire_permit(&limit).await;
    let result =
        grafana.prometheus_instant(probe.datasource_uid(), probe.promql().as_str(), now).await;
    drop(permit);
    match result {
        Ok(samples) => Ok(sentinel::detect::metric(&probe, &samples)),
        Err(error) => Err((probe.name().clone(), error.to_string())),
    }
}

async fn observe_log_probe(
    probe: sentinel::config::LogProbe,
    grafana: crate::sentinel::grafana::Grafana,
    limit: std::sync::Arc<tokio::sync::Semaphore>,
    now: time::OffsetDateTime,
) -> Result<Vec<sentinel::finding::Finding>, (sentinel::config::ProbeName, String)> {
    match observe_logs(&probe, &grafana, &limit, now).await {
        Ok(found) => Ok(found),
        Err(error) => Err((probe.name().clone(), error.to_string())),
    }
}

fn tempo_search_limit(threshold: f64) -> u32 {
    assert!(threshold.is_finite());
    let max_traces = u32::try_from(sentinel::sources::TRACES_MAX)
        .unwrap_or_else(|_| unreachable!("TRACES_MAX fits in u32"));
    assert!(TEMPO_SEARCH_LIMIT <= max_traces);
    if threshold < f64::from(TEMPO_SEARCH_LIMIT) { TEMPO_SEARCH_LIMIT } else { max_traces }
}

async fn observe_project_probe(
    target: features::sentinel::observability::ProjectProbeTarget,
    grafana: crate::sentinel::grafana::Grafana,
    limit: std::sync::Arc<tokio::sync::Semaphore>,
    now: time::OffsetDateTime,
) -> Result<Vec<sentinel::finding::Finding>, (sentinel::config::ProbeName, String)> {
    let window_seconds = u32::try_from(target.window_seconds.get())
        .unwrap_or_else(|_| unreachable!("ObservabilityWindowSeconds is positive"));
    let window_minutes = target.window_seconds.window_minutes();
    let make_context = |comparison: sentinel::config::Comparison, threshold: f64| {
        sentinel::detect::ProjectProbeContext {
            project_slug: target.project_slug.clone(),
            project_repo: target.project_repo.clone(),
            probe_name: target.probe_name.clone(),
            datasource_uid: target.datasource_uid.clone(),
            query: target.query.clone(),
            comparison,
            threshold,
            window_seconds,
            severity: target.severity,
            default_subject: target.default_subject.clone(),
        }
    };
    match target.dispatch {
        features::sentinel::observability::ProjectProbeDispatch::Metrics {
            comparison,
            threshold,
        } => {
            let context = make_context(comparison, threshold);
            let permit = acquire_permit(&limit).await;
            let result =
                grafana.prometheus_instant(&target.datasource_uid, &target.query, now).await;
            drop(permit);
            match result {
                Ok(samples) => Ok(sentinel::detect::project_metric(&context, &samples)),
                Err(error) => Err((target.probe_name, error.to_string())),
            }
        },
        features::sentinel::observability::ProjectProbeDispatch::Logs => {
            if let Ok(selector) = sentinel::config::StreamSelector::parse(&target.query) {
                let log_probe = sentinel::config::LogProbe::for_project(
                    target.probe_name.clone(),
                    target.datasource_uid,
                    selector,
                    window_minutes,
                    target.severity,
                );
                match observe_project_logs(
                    &log_probe,
                    &grafana,
                    &limit,
                    now,
                    &target.project_slug,
                    &target.project_repo,
                )
                .await
                {
                    Ok(found) => Ok(found),
                    Err(error) => Err((target.probe_name, error.to_string())),
                }
            } else {
                let context = make_context(sentinel::config::Comparison::Above, 0.0);
                let query = if target.query.starts_with('{') {
                    format!(
                        "sum by (service_name) (count_over_time({} [{window_minutes}m]))",
                        target.query
                    )
                } else {
                    target.query.clone()
                };
                let permit = acquire_permit(&limit).await;
                let result = grafana.loki_instant(&target.datasource_uid, &query, now).await;
                drop(permit);
                match result {
                    Ok(samples) => Ok(sentinel::detect::project_log_metric(&context, &samples)),
                    Err(error) => Err((target.probe_name, error.to_string())),
                }
            }
        },
        features::sentinel::observability::ProjectProbeDispatch::TracesTempo {
            comparison,
            threshold,
        } => {
            let context = make_context(comparison, threshold);
            let start = now - time::Duration::seconds(i64::from(window_seconds));
            let permit = acquire_permit(&limit).await;
            let result = grafana
                .tempo_search(
                    &target.datasource_uid,
                    &target.query,
                    start,
                    now,
                    tempo_search_limit(threshold),
                )
                .await;
            drop(permit);
            match result {
                Ok(traces) => Ok(sentinel::detect::project_tempo_traces(&context, &traces)),
                Err(error) => Err((target.probe_name, error.to_string())),
            }
        },
        features::sentinel::observability::ProjectProbeDispatch::TracesPrometheus {
            comparison,
            threshold,
        } => {
            let context = make_context(comparison, threshold);
            let permit = acquire_permit(&limit).await;
            let result =
                grafana.prometheus_instant(&target.datasource_uid, &target.query, now).await;
            drop(permit);
            match result {
                Ok(samples) => Ok(sentinel::detect::project_mimir_traces(&context, &samples)),
                Err(error) => Err((target.probe_name, error.to_string())),
            }
        },
    }
}

async fn observe_project_logs(
    probe: &sentinel::config::LogProbe,
    grafana: &crate::sentinel::grafana::Grafana,
    limit: &std::sync::Arc<tokio::sync::Semaphore>,
    now: time::OffsetDateTime,
    project_slug: &str,
    project_repo: &sentinel::config::Repo,
) -> Result<Vec<sentinel::finding::Finding>, crate::sentinel::grafana::Error> {
    let uid = probe.datasource_uid();
    let current_query = sentinel::detect::log_volume_query(probe, false);
    let baseline_query = sentinel::detect::log_volume_query(probe, true);
    let (current, baseline) = tokio::try_join!(
        async {
            let permit = acquire_permit(limit).await;
            let result = grafana.loki_instant(uid, &current_query, now).await;
            drop(permit);
            result
        },
        async {
            let permit = acquire_permit(limit).await;
            let result = grafana.loki_instant(uid, &baseline_query, now).await;
            drop(permit);
            result
        },
    )?;
    let flags = sentinel::detect::log_flags(probe, &current, &baseline);
    let start = now - time::Duration::minutes(i64::from(probe.window_minutes()));
    let sample_count = flags.len().min(SAMPLED_SUBJECTS_MAX);
    assert!(sample_count <= SAMPLED_SUBJECTS_MAX);
    let sample_lines = probe.sample_lines();
    let queries: Vec<String> = flags[..sample_count]
        .iter()
        .map(|flag| sentinel::detect::log_lines_query(probe, flag.label_value()))
        .collect();
    let sampled = try_run_bounded(queries, GRAFANA_CONCURRENCY_MAX, |query| {
        sample_log_lines(
            grafana.clone(),
            uid.clone(),
            query,
            start,
            now,
            sample_lines,
            std::sync::Arc::clone(limit),
        )
    })
    .await?;
    assert_eq!(sampled.len(), sample_count);
    let mut findings = Vec::with_capacity(flags.len());
    for (index, flag) in flags.iter().enumerate() {
        let lines = sampled.get(index).map_or(&[][..], Vec::as_slice);
        findings.push(sentinel::detect::project_log_finding(
            probe,
            flag,
            lines,
            project_slug,
            project_repo,
        ));
    }
    assert_eq!(findings.len(), flags.len());
    Ok(findings)
}

pub(crate) type ConnectedGrafanas = std::collections::BTreeMap<
    database::types::DataSourceId,
    Result<crate::sentinel::grafana::Grafana, String>,
>;

async fn observe_one_source(
    probes: Vec<features::sentinel::observability::ProjectProbeTarget>,
    grafana: crate::sentinel::grafana::Grafana,
    now: time::OffsetDateTime,
    deadline: tokio::time::Instant,
) -> Vec<Result<Vec<sentinel::finding::Finding>, (sentinel::config::ProbeName, String)>> {
    let limit = std::sync::Arc::new(tokio::sync::Semaphore::new(GRAFANA_CONCURRENCY_MAX));
    run_bounded(probes, GRAFANA_CONCURRENCY_MAX, |target| {
        let (grafana, limit) = (grafana.clone(), std::sync::Arc::clone(&limit));
        async move {
            let name = target.probe_name.clone();
            let probe = observe_project_probe(target, grafana.clone(), limit, now);
            match tokio::time::timeout_at(deadline, probe).await {
                Ok(Ok(found)) => Ok(found),
                Ok(Err((name, error))) => Err((name, grafana.redact(&error))),
                Err(_) => Err((name, "its data source took too long to answer".to_owned())),
            }
        }
    })
    .await
}

pub(crate) async fn observe_project_probes(
    probes: Vec<features::sentinel::observability::ProjectProbeTarget>,
    sources: &ConnectedGrafanas,
    now: time::OffsetDateTime,
) -> Observed {
    let expected = probes.len();
    let deadline = tokio::time::Instant::now() + PROJECT_PROBES_TIME_MAX;
    let mut by_source: std::collections::BTreeMap<_, Vec<_>> = std::collections::BTreeMap::new();
    for probe in probes {
        by_source.entry(probe.data_source_id).or_default().push(probe);
    }
    let mut results = Vec::with_capacity(expected);
    let mut reachable = Vec::with_capacity(by_source.len());
    for (source, probes) in by_source {
        match sources.get(&source) {
            Some(Ok(grafana)) => reachable.push((probes, grafana.clone())),
            Some(Err(reason)) => {
                results.extend(
                    probes.into_iter().map(|probe| Err((probe.probe_name, reason.clone()))),
                );
            },
            None => unreachable!("every probe's data source was loaded with it"),
        }
    }
    let at_once = reachable.len().max(1);
    let answered = run_bounded(reachable, at_once, |(probes, grafana)| {
        observe_one_source(probes, grafana, now, deadline)
    })
    .await;
    results.extend(answered.into_iter().flatten());
    assert_eq!(results.len(), expected);
    let mut observed = Observed { findings: Vec::new(), failures: Vec::new() };
    for result in results {
        match result {
            Ok(found) => observed.findings.extend(found),
            Err(failure) => observed.failures.push(failure),
        }
    }
    observed
}

pub(crate) async fn observe(
    config: &sentinel::config::Config,
    grafana: &crate::sentinel::grafana::Grafana,
    now: time::OffsetDateTime,
) -> Observed {
    let grafana_limit = std::sync::Arc::new(tokio::sync::Semaphore::new(GRAFANA_CONCURRENCY_MAX));
    let metric_probes: Vec<sentinel::config::MetricProbe> = config.metric_probes().to_vec();
    let log_probes: Vec<sentinel::config::LogProbe> = config.log_probes().to_vec();
    let metric_fut = run_bounded(metric_probes, GRAFANA_CONCURRENCY_MAX, |probe| {
        observe_metric_probe(probe, grafana.clone(), std::sync::Arc::clone(&grafana_limit), now)
    });
    let log_fut = run_bounded(log_probes, GRAFANA_CONCURRENCY_MAX, |probe| {
        observe_log_probe(probe, grafana.clone(), std::sync::Arc::clone(&grafana_limit), now)
    });
    let has_alert_probes = !config.alert_probes().is_empty();
    let alert_fut = async {
        if !has_alert_probes {
            return None;
        }
        let permit = acquire_permit(&grafana_limit).await;
        let result = grafana.alerts().await;
        drop(permit);
        Some(result)
    };
    let (metric_results, log_results, alert_result) = tokio::join!(metric_fut, log_fut, alert_fut);
    assert_eq!(metric_results.len(), config.metric_probes().len());
    assert_eq!(log_results.len(), config.log_probes().len());
    assert_eq!(alert_result.is_some(), has_alert_probes);

    let mut observed = Observed { findings: Vec::new(), failures: Vec::new() };
    for result in metric_results {
        match result {
            Ok(found) => observed.findings.extend(found),
            Err(failure) => observed.failures.push(failure),
        }
    }
    for result in log_results {
        match result {
            Ok(found) => observed.findings.extend(found),
            Err(failure) => observed.failures.push(failure),
        }
    }
    if let Some(alert_outcome) = alert_result {
        match alert_outcome {
            Ok(alerts) => {
                for probe in config.alert_probes() {
                    observed.findings.extend(sentinel::detect::alerts(probe, &alerts, now));
                }
            },
            Err(error) => {
                for probe in config.alert_probes() {
                    observed.failures.push((probe.name().clone(), error.to_string()));
                }
            },
        }
    }
    observed
}

async fn sample_log_lines(
    grafana: crate::sentinel::grafana::Grafana,
    uid: sentinel::config::DatasourceUid,
    query: String,
    start: time::OffsetDateTime,
    end: time::OffsetDateTime,
    sample_lines: u32,
    limit: std::sync::Arc<tokio::sync::Semaphore>,
) -> Result<Vec<sentinel::sources::LogLine>, crate::sentinel::grafana::Error> {
    let permit = acquire_permit(&limit).await;
    let result = grafana.loki_lines(&uid, &query, start, end, sample_lines).await;
    drop(permit);
    result
}

async fn observe_logs(
    probe: &sentinel::config::LogProbe,
    grafana: &crate::sentinel::grafana::Grafana,
    limit: &std::sync::Arc<tokio::sync::Semaphore>,
    now: time::OffsetDateTime,
) -> Result<Vec<sentinel::finding::Finding>, crate::sentinel::grafana::Error> {
    let uid = probe.datasource_uid();
    let current_query = sentinel::detect::log_volume_query(probe, false);
    let baseline_query = sentinel::detect::log_volume_query(probe, true);
    let (current, baseline) = tokio::try_join!(
        async {
            let permit = acquire_permit(limit).await;
            let result = grafana.loki_instant(uid, &current_query, now).await;
            drop(permit);
            result
        },
        async {
            let permit = acquire_permit(limit).await;
            let result = grafana.loki_instant(uid, &baseline_query, now).await;
            drop(permit);
            result
        },
    )?;
    let flags = sentinel::detect::log_flags(probe, &current, &baseline);
    let start = now - time::Duration::minutes(i64::from(probe.window_minutes()));
    let sample_count = flags.len().min(SAMPLED_SUBJECTS_MAX);
    assert!(sample_count <= SAMPLED_SUBJECTS_MAX);
    let sample_lines = probe.sample_lines();
    let queries: Vec<String> = flags[..sample_count]
        .iter()
        .map(|flag| sentinel::detect::log_lines_query(probe, flag.label_value()))
        .collect();
    let sampled = try_run_bounded(queries, GRAFANA_CONCURRENCY_MAX, |query| {
        sample_log_lines(
            grafana.clone(),
            uid.clone(),
            query,
            start,
            now,
            sample_lines,
            std::sync::Arc::clone(limit),
        )
    })
    .await?;
    assert_eq!(sampled.len(), sample_count);
    let mut findings = Vec::with_capacity(flags.len());
    for (index, flag) in flags.iter().enumerate() {
        let lines = sampled.get(index).map_or(&[][..], Vec::as_slice);
        findings.push(sentinel::detect::log_finding(probe, flag, lines));
    }
    assert_eq!(findings.len(), flags.len());
    Ok(findings)
}

pub(crate) struct RepoLedger {
    pub(crate) repo: sentinel::config::Repo,
    pub(crate) entries: Vec<sentinel::ledger::LedgerEntry>,
    pub(crate) skips: crate::sentinel::github::Skips,
}

async fn fetch_repo_ledger(
    github: crate::sentinel::github::GitHub,
    repo: sentinel::config::Repo,
    login: std::sync::Arc<String>,
) -> Result<RepoLedger, Error> {
    let (entries, skips) = github.ledger(&repo, &login).await.map_err(Error::Ledger)?;
    Ok(RepoLedger { repo, entries, skips })
}

pub(crate) async fn fetch_ledger(
    config: &sentinel::config::Config,
    github: &crate::sentinel::github::GitHub,
    configured_login: Option<&str>,
    projects: Vec<sentinel::config::Repo>,
) -> Result<(String, Vec<RepoLedger>), Error> {
    let login = match configured_login {
        Some(login) => login.to_owned(),
        None => github.login().await.map_err(Error::Login)?,
    };
    let shared_login = std::sync::Arc::new(login);
    let mut repos = projects;
    repos.extend(config.repos().into_iter().cloned());
    repos.sort_by_cached_key(sentinel::config::Repo::key);
    repos.dedup_by(|a, b| a.same_repository(b));
    let repo_count = repos.len();
    assert!(repo_count > 0);
    let repo_ledgers = try_run_bounded(repos, GITHUB_LEDGER_CONCURRENCY_MAX, |repo| {
        fetch_repo_ledger(github.clone(), repo, std::sync::Arc::clone(&shared_login))
    })
    .await?;
    assert_eq!(repo_ledgers.len(), repo_count);
    let login = std::sync::Arc::try_unwrap(shared_login).unwrap_or_else(|shared| (*shared).clone());
    Ok((login, repo_ledgers))
}

enum PlanSlot<'p> {
    NonWrite(NonWrite<'p>),
    Write,
}

enum TriagePlan {
    Plain,
    CapReached,
    Queued,
}

struct WritePlan<'p> {
    finding: &'p sentinel::finding::Finding,
    planned: PlannedWrite<'p>,
    triage: TriagePlan,
}

enum TriageOutcome {
    Plain,
    Note(String),
    Explained(sentinel::explain::Explanation),
}

struct PreparedWrite {
    write: std::sync::Arc<RenderedWrite>,
    note: Option<String>,
}

pub async fn sweep(
    config: &sentinel::config::Config,
    clients: &Clients<'_>,
    budget: &mut sentinel::explain::CallBudget,
    now: time::OffsetDateTime,
    options: Options,
    out: &mut impl std::io::Write,
) -> Result<Outcome, Error> {
    budget.clamp_limit(config.policy().max_model_calls_per_day());
    assert!(budget.limit() <= config.policy().max_model_calls_per_day());
    let tests = match clients.pool {
        Some(pool) => features::sentinel::signals::load(pool, Some(config), true)
            .await
            .map_err(Error::Projects)?,
        None if config.test_probes().is_empty() => {
            features::sentinel::signals::Observations::default()
        },
        None => return Err(Error::Projects("test probes require DATABASE_URL".to_owned())),
    };
    let project_probe_count = tests.project_probes.len();
    let (mut observed, ledger_result) = tokio::join!(
        observe(config, clients.grafana, now),
        fetch_ledger(config, clients.github, clients.login, tests.repos),
    );
    observed.findings.extend(tests.findings);
    observed.failures.extend(tests.failures);
    writeln!(
        out,
        "sentinel: {} probes, {} findings, {} probes failed",
        config.probe_count(),
        observed.findings.len(),
        observed.failures.len()
    )?;
    if project_probe_count > 0 {
        writeln!(
            out,
            "  ({project_probe_count} project probes run only in the server's own sweep)"
        )?;
    }
    for (probe, error) in &observed.failures {
        writeln!(out, "  ! probe {probe}: {error}")?;
    }
    let (login, repo_ledgers) = ledger_result?;
    let mut ledger = Vec::new();
    for repo_ledger in repo_ledgers {
        writeln!(
            out,
            "ledger: {}: {} sentinel issues by {login} ({} by others and {} unmarked ignored)",
            repo_ledger.repo,
            repo_ledger.entries.len(),
            repo_ledger.skips.foreign,
            repo_ledger.skips.unmarked
        )?;
        ledger.extend(repo_ledger.entries);
    }
    let plan = sentinel::triage::plan(&observed.findings, &ledger, config, now);
    let mode = if options.act { "acting" } else { "dry run: pass --act to carry it out" };
    writeln!(
        out,
        "plan ({mode}; {} opened in the last 24 hours of {} allowed):",
        plan.opened_last_day(),
        config.policy().max_opened_per_day()
    )?;
    if clients.model.is_some() {
        writeln!(out, "triage model: {} of {} daily calls used", budget.used(now), budget.limit())?;
    }

    let has_planned_writes = plan.items().iter().any(|item| item.decision.writes());
    let mcp_context = if clients.model.is_some() && has_planned_writes && budget.can_call(now) {
        if let Some(mcp) = clients.mcp {
            let (gathered, warnings) = mcp.gather_context().await;
            for warning in warnings {
                writeln!(out, "  ! mcp: {warning}")?;
            }
            gathered
        } else {
            sentinel::explain::McpContext::default()
        }
    } else {
        sentinel::explain::McpContext::default()
    };

    let allowed_hosts = sentinel::explain::AllowedHosts::from_policy(config.policy());
    let show_bodies = !options.act || options.bodies;
    let mut action_failures = 0_usize;
    let mut model_calls = 0_usize;
    let mut model_failures = 0_usize;
    let mut model_cap_skips = 0_usize;

    let mut plan_slots = Vec::with_capacity(plan.items().len());
    let mut write_plans = Vec::new();
    let mut model_jobs = Vec::new();
    for item in plan.items() {
        match classify_decision(&item.decision) {
            ClassifiedDecision::NonWrite(non_write) => {
                plan_slots.push(PlanSlot::NonWrite(non_write));
            },
            ClassifiedDecision::Write(planned) => {
                let triage = if clients.model.is_some() {
                    if budget.try_reserve(now) {
                        model_calls += 1;
                        let packet = sentinel::explain::EvidencePacket::build(
                            item.finding,
                            planned.kind(),
                            config.policy().grafana_url(),
                            config.policy().garimpo_url(),
                            now,
                            &mcp_context,
                        );
                        model_jobs.push(packet);
                        TriagePlan::Queued
                    } else {
                        model_cap_skips += 1;
                        TriagePlan::CapReached
                    }
                } else {
                    TriagePlan::Plain
                };
                write_plans.push(WritePlan { finding: item.finding, planned, triage });
                plan_slots.push(PlanSlot::Write);
            },
        }
    }

    let model_outcomes = if let Some(model) = clients.model
        && !model_jobs.is_empty()
    {
        let shared_hosts = std::sync::Arc::new(allowed_hosts);
        run_bounded(model_jobs, MODEL_CONCURRENCY_MAX, |packet| {
            let model = model.clone();
            let hosts = std::sync::Arc::clone(&shared_hosts);
            async move { model.explain(&packet, &hosts).await }
        })
        .await
    } else {
        assert_eq!(model_jobs.len(), 0);
        Vec::new()
    };
    assert_eq!(model_outcomes.len(), model_calls);

    let mut model_outcomes_iter = model_outcomes.into_iter();
    let mut prepared_writes = Vec::with_capacity(write_plans.len());
    for write_plan in write_plans {
        let triage_outcome = match write_plan.triage {
            TriagePlan::Plain => TriageOutcome::Plain,
            TriagePlan::CapReached => {
                TriageOutcome::Note("model daily cap reached; using plain body".to_owned())
            },
            TriagePlan::Queued => {
                let Some(outcome) = model_outcomes_iter.next() else {
                    unreachable!("each queued model job produced an outcome");
                };
                match outcome {
                    Ok(explanation) => TriageOutcome::Explained(explanation),
                    Err(error) => {
                        model_failures += 1;
                        TriageOutcome::Note(format!(
                            "AI triage unavailable ({error}); using plain body"
                        ))
                    },
                }
            },
        };
        let (explanation, note) = match triage_outcome {
            TriageOutcome::Plain => (None, None),
            TriageOutcome::Note(note) => (None, Some(note)),
            TriageOutcome::Explained(explanation) => (Some(explanation), None),
        };
        let write = std::sync::Arc::new(render_write(
            config,
            write_plan.finding,
            write_plan.planned,
            now,
            explanation.as_ref(),
        ));
        prepared_writes.push(PreparedWrite { write, note });
    }
    assert!(model_outcomes_iter.next().is_none());

    let write_results: Option<Vec<Result<String, crate::sentinel::github::Error>>> = if options.act
    {
        let writes: Vec<std::sync::Arc<RenderedWrite>> =
            prepared_writes.iter().map(|prepared| std::sync::Arc::clone(&prepared.write)).collect();
        let results = run_bounded(writes, GITHUB_WRITE_CONCURRENCY_MAX, |write| {
            let github = clients.github.clone();
            async move { carry_out(&github, &write).await }
        })
        .await;
        assert_eq!(results.len(), prepared_writes.len());
        Some(results)
    } else {
        None
    };

    assert_eq!(plan_slots.len(), plan.items().len());
    let mut prepared_iter = prepared_writes.into_iter();
    let mut write_results_iter = write_results.map(IntoIterator::into_iter);
    for (item, slot) in plan.items().iter().zip(plan_slots) {
        match slot {
            PlanSlot::NonWrite(non_write) => {
                describe_non_write(item.finding, non_write, out)?;
            },
            PlanSlot::Write => {
                let Some(prepared) = prepared_iter.next() else {
                    unreachable!("each PlanSlot::Write has a matching PreparedWrite");
                };
                describe_write(
                    item.finding,
                    &prepared.write,
                    prepared.note.as_deref(),
                    show_bodies,
                    out,
                )?;
                if let Some(results) = write_results_iter.as_mut() {
                    let Some(result) = results.next() else {
                        unreachable!("each active write has a matching GitHub outcome");
                    };
                    match result {
                        Ok(url) => writeln!(out, "    -> {url}")?,
                        Err(error) => {
                            action_failures += 1;
                            writeln!(out, "    ! {error}")?;
                        },
                    }
                }
            },
        }
    }
    assert!(prepared_iter.next().is_none());
    if let Some(mut results) = write_results_iter {
        assert!(results.next().is_none());
    }

    let tally = plan.tally();
    assert!(model_failures <= model_calls);
    let failed_suffix =
        if action_failures > 0 { format!(", {action_failures} failed") } else { String::new() };
    writeln!(
        out,
        "done: {} to open, {} to comment, {} to reopen, {} kept, {} held{failed_suffix}",
        tally.opened, tally.commented, tally.reopened, tally.kept, tally.held,
    )?;
    Ok(Outcome {
        findings: observed.findings.len(),
        probe_failures: observed.failures.len(),
        action_failures,
        model_calls,
        model_failures,
        model_cap_skips,
        tally,
    })
}

fn context(
    config: &sentinel::config::Config,
    evidence: sentinel::config::EvidencePolicy,
    now: time::OffsetDateTime,
) -> sentinel::render::Context<'_> {
    sentinel::render::Context { grafana_url: config.policy().grafana_url(), evidence, now }
}

#[derive(Clone, Copy)]
enum PlannedWrite<'p> {
    Open { route: sentinel::config::ResolvedRoute<'p> },
    Comment { entry: &'p sentinel::ledger::LedgerEntry },
    Reopen { entry: &'p sentinel::ledger::LedgerEntry },
}

impl PlannedWrite<'_> {
    const fn kind(self) -> sentinel::explain::PlannedAction {
        match self {
            Self::Open { .. } => sentinel::explain::PlannedAction::Open,
            Self::Comment { .. } => sentinel::explain::PlannedAction::Comment,
            Self::Reopen { .. } => sentinel::explain::PlannedAction::Reopen,
        }
    }
}

#[derive(Clone, Copy)]
enum NonWrite<'p> {
    Keep { entry: &'p sentinel::ledger::LedgerEntry },
    Held(&'p sentinel::triage::Hold),
}

#[derive(Clone, Copy)]
enum ClassifiedDecision<'p> {
    Write(PlannedWrite<'p>),
    NonWrite(NonWrite<'p>),
}

fn classify_decision<'p>(decision: &'p sentinel::triage::Decision<'p>) -> ClassifiedDecision<'p> {
    match decision {
        sentinel::triage::Decision::Open { route } => {
            ClassifiedDecision::Write(PlannedWrite::Open { route: *route })
        },
        sentinel::triage::Decision::Comment { entry, .. } => {
            ClassifiedDecision::Write(PlannedWrite::Comment { entry })
        },
        sentinel::triage::Decision::Reopen { entry, .. } => {
            ClassifiedDecision::Write(PlannedWrite::Reopen { entry })
        },
        sentinel::triage::Decision::Keep { entry } => {
            ClassifiedDecision::NonWrite(NonWrite::Keep { entry })
        },
        sentinel::triage::Decision::Held(hold) => {
            ClassifiedDecision::NonWrite(NonWrite::Held(hold))
        },
    }
}

enum RenderedWrite {
    Open { repo: sentinel::config::Repo, draft: sentinel::render::IssueDraft },
    Comment { repo: sentinel::config::Repo, number: u64, body: String },
    Reopen { repo: sentinel::config::Repo, number: u64, body: String },
}

fn render_write(
    config: &sentinel::config::Config,
    finding: &sentinel::finding::Finding,
    action: PlannedWrite<'_>,
    now: time::OffsetDateTime,
    explanation: Option<&sentinel::explain::Explanation>,
) -> RenderedWrite {
    match action {
        PlannedWrite::Open { route } => {
            let evidence = config.evidence_for_repo(route.repo);
            let draft = sentinel::render::issue_with_explanation(
                finding,
                route,
                context(config, evidence, now),
                explanation,
            );
            RenderedWrite::Open { repo: route.repo.clone(), draft }
        },
        PlannedWrite::Comment { entry } => {
            let evidence = config.evidence_for_repo(entry.repo());
            let body = sentinel::render::recurrence_comment_with_explanation(
                finding,
                context(config, evidence, now),
                explanation,
            );
            RenderedWrite::Comment { repo: entry.repo().clone(), number: entry.number(), body }
        },
        PlannedWrite::Reopen { entry } => {
            let evidence = config.evidence_for_repo(entry.repo());
            let body = sentinel::render::regression_comment_with_explanation(
                finding,
                context(config, evidence, now),
                explanation,
            );
            RenderedWrite::Reopen { repo: entry.repo().clone(), number: entry.number(), body }
        },
    }
}

fn describe_non_write(
    finding: &sentinel::finding::Finding,
    non_write: NonWrite<'_>,
    out: &mut impl std::io::Write,
) -> std::io::Result<()> {
    let title = sentinel::render::title(finding);
    let fingerprint = finding.fingerprint();
    let severity = finding.severity();
    match non_write {
        NonWrite::Keep { entry } => {
            writeln!(out, "  keep     {}#{} {title}", entry.repo(), entry.number())
        },
        NonWrite::Held(hold) => {
            writeln!(out, "  hold     [{severity}] {title} ({fingerprint}): {hold}")
        },
    }
}

fn describe_write(
    finding: &sentinel::finding::Finding,
    rendered: &RenderedWrite,
    note: Option<&str>,
    show_bodies: bool,
    out: &mut impl std::io::Write,
) -> std::io::Result<()> {
    let title = sentinel::render::title(finding);
    let fingerprint = finding.fingerprint();
    let severity = finding.severity();
    match rendered {
        RenderedWrite::Open { repo, draft } => {
            writeln!(out, "  open     {repo} [{severity}] {title} ({fingerprint})")?;
            if let Some(note) = note {
                writeln!(out, "    note: {note}")?;
            }
            if show_bodies {
                writeln!(out, "    labels: {}", draft.labels.join(", "))?;
                for line in draft.body.lines() {
                    writeln!(out, "    | {line}")?;
                }
            }
        },
        RenderedWrite::Comment { repo, number, body } => {
            writeln!(out, "  comment  {repo}#{number} [{severity}] {title}")?;
            if let Some(note) = note {
                writeln!(out, "    note: {note}")?;
            }
            if show_bodies {
                for line in body.lines() {
                    writeln!(out, "    | {line}")?;
                }
            }
        },
        RenderedWrite::Reopen { repo, number, body } => {
            writeln!(out, "  reopen   {repo}#{number} [{severity}] {title}")?;
            if let Some(note) = note {
                writeln!(out, "    note: {note}")?;
            }
            if show_bodies {
                for line in body.lines() {
                    writeln!(out, "    | {line}")?;
                }
            }
        },
    }
    Ok(())
}

async fn carry_out(
    github: &crate::sentinel::github::GitHub,
    write: &RenderedWrite,
) -> Result<String, crate::sentinel::github::Error> {
    match write {
        RenderedWrite::Open { repo, draft } => Ok(github.open(repo, draft).await?.url),
        RenderedWrite::Comment { repo, number, body } => {
            Ok(github.comment(repo, *number, body).await?.url)
        },
        RenderedWrite::Reopen { repo, number, body } => {
            github.reopen(repo, *number).await?;
            Ok(github.comment(repo, *number, body).await?.url)
        },
    }
}
