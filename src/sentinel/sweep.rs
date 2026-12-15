pub const SAMPLED_SUBJECTS_MAX: usize = 20;

const GRAFANA_CONCURRENCY_MAX: usize = 8;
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
    Io(std::io::Error),
    Ledger(crate::sentinel::github::Error),
    Login(crate::sentinel::github::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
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
    pub grafana: &'c crate::sentinel::grafana::Grafana,
    pub github: &'c crate::sentinel::github::GitHub,
    pub login: Option<&'c str>,
    pub mcp: Option<&'c crate::sentinel::mcp::Mcp>,
    pub model: Option<&'c crate::sentinel::model::Model>,
}

struct Observed {
    findings: Vec<sentinel::finding::Finding>,
    failures: Vec<(String, String)>,
}

async fn acquire_permit(limit: &tokio::sync::Semaphore) -> tokio::sync::SemaphorePermit<'_> {
    limit.acquire().await.unwrap_or_else(|_| unreachable!("concurrency semaphore is never closed"))
}

async fn run_bounded<I, T, Fut, R>(
    items: I,
    concurrency_max: usize,
    mut make_future: impl FnMut(T) -> Fut,
) -> Vec<R>
where
    I: IntoIterator<Item = T>,
    Fut: std::future::Future<Output = R> + Send + 'static,
    R: Send + 'static,
{
    assert!(concurrency_max > 0);
    let mut pending = items.into_iter().enumerate();
    let mut running = tokio::task::JoinSet::new();
    let mut results: Vec<Option<R>> = Vec::new();

    for _ in 0..concurrency_max {
        let Some((index, item)) = pending.next() else {
            break;
        };
        if results.len() <= index {
            results.resize_with(index + 1, || None);
        }
        let future = make_future(item);
        running.spawn(async move { (index, future.await) });
    }

    while let Some(joined) = running.join_next().await {
        let (index, value) = match joined {
            Ok(pair) => pair,
            Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
            Err(_) => unreachable!("run_bounded tasks are never aborted before join"),
        };
        assert!(index < results.len());
        results[index] = Some(value);
        if let Some((next_index, next_item)) = pending.next() {
            if results.len() <= next_index {
                results.resize_with(next_index + 1, || None);
            }
            let future = make_future(next_item);
            running.spawn(async move { (next_index, future.await) });
        }
    }

    let mut ordered = Vec::with_capacity(results.len());
    for slot in results {
        let Some(value) = slot else {
            unreachable!("every spawned task completed and populated its slot");
        };
        ordered.push(value);
    }
    ordered
}

async fn try_run_bounded<I, T, Fut, R, E>(
    items: I,
    concurrency_max: usize,
    mut make_future: impl FnMut(T) -> Fut,
) -> Result<Vec<R>, E>
where
    I: IntoIterator<Item = T>,
    Fut: std::future::Future<Output = Result<R, E>> + Send + 'static,
    R: Send + 'static,
    E: Send + 'static,
{
    assert!(concurrency_max > 0);
    let mut pending = items.into_iter().enumerate();
    let mut running = tokio::task::JoinSet::new();
    let mut results: Vec<Option<R>> = Vec::new();

    for _ in 0..concurrency_max {
        let Some((index, item)) = pending.next() else {
            break;
        };
        if results.len() <= index {
            results.resize_with(index + 1, || None);
        }
        let future = make_future(item);
        running.spawn(async move { (index, future.await) });
    }

    while let Some(joined) = running.join_next().await {
        let (index, outcome) = match joined {
            Ok(pair) => pair,
            Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
            Err(_) => unreachable!("try_run_bounded tasks are never aborted before join"),
        };
        let value = outcome?;
        assert!(index < results.len());
        results[index] = Some(value);
        if let Some((next_index, next_item)) = pending.next() {
            if results.len() <= next_index {
                results.resize_with(next_index + 1, || None);
            }
            let future = make_future(next_item);
            running.spawn(async move { (next_index, future.await) });
        }
    }

    let mut ordered = Vec::with_capacity(results.len());
    for slot in results {
        let Some(value) = slot else {
            unreachable!("every spawned task succeeded and populated its slot");
        };
        ordered.push(value);
    }
    Ok(ordered)
}

async fn observe_metric_probe(
    probe: sentinel::config::MetricProbe,
    grafana: crate::sentinel::grafana::Grafana,
    limit: std::sync::Arc<tokio::sync::Semaphore>,
    now: time::OffsetDateTime,
) -> Result<Vec<sentinel::finding::Finding>, (String, String)> {
    let permit = acquire_permit(&limit).await;
    let result =
        grafana.prometheus_instant(probe.datasource_uid(), probe.promql().as_str(), now).await;
    drop(permit);
    match result {
        Ok(samples) => Ok(sentinel::detect::metric(&probe, &samples)),
        Err(error) => Err((probe.name().to_string(), error.to_string())),
    }
}

async fn observe_log_probe(
    probe: sentinel::config::LogProbe,
    grafana: crate::sentinel::grafana::Grafana,
    limit: std::sync::Arc<tokio::sync::Semaphore>,
    now: time::OffsetDateTime,
) -> Result<Vec<sentinel::finding::Finding>, (String, String)> {
    match observe_logs(&probe, &grafana, &limit, now).await {
        Ok(found) => Ok(found),
        Err(error) => Err((probe.name().to_string(), error.to_string())),
    }
}

async fn observe(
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
                    observed.failures.push((probe.name().to_string(), error.to_string()));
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
    let (current, baseline) = tokio::join!(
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
    );
    let (current, baseline) = (current?, baseline?);
    let flags = sentinel::detect::log_flags(probe, &current, &baseline);
    let start = now - time::Duration::minutes(i64::from(probe.window_minutes()));
    let sample_count = flags.len().min(SAMPLED_SUBJECTS_MAX);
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
    let mut findings = Vec::with_capacity(flags.len());
    for (index, flag) in flags.iter().enumerate() {
        let lines = sampled.get(index).map_or(&[][..], Vec::as_slice);
        findings.push(sentinel::detect::log_finding(probe, flag, lines));
    }
    Ok(findings)
}

struct RepoLedger {
    repo: sentinel::config::Repo,
    entries: Vec<sentinel::ledger::LedgerEntry>,
    skips: crate::sentinel::github::Skips,
}

async fn fetch_repo_ledger(
    github: crate::sentinel::github::GitHub,
    repo: sentinel::config::Repo,
    login: std::sync::Arc<String>,
) -> Result<RepoLedger, Error> {
    let (entries, skips) = github.ledger(&repo, &login).await.map_err(Error::Ledger)?;
    Ok(RepoLedger { repo, entries, skips })
}

async fn fetch_ledger(
    config: &sentinel::config::Config,
    github: &crate::sentinel::github::GitHub,
    configured_login: Option<&str>,
) -> Result<(String, Vec<RepoLedger>), Error> {
    let login = match configured_login {
        Some(login) => login.to_owned(),
        None => github.login().await.map_err(Error::Login)?,
    };
    let shared_login = std::sync::Arc::new(login);
    let repos: Vec<sentinel::config::Repo> = config.repos().into_iter().cloned().collect();
    let repo_ledgers = try_run_bounded(repos, GITHUB_LEDGER_CONCURRENCY_MAX, |repo| {
        fetch_repo_ledger(github.clone(), repo, std::sync::Arc::clone(&shared_login))
    })
    .await?;
    let login = std::sync::Arc::try_unwrap(shared_login).unwrap_or_else(|shared| (*shared).clone());
    Ok((login, repo_ledgers))
}

enum PlanSlot<'p> {
    NonWrite(NonWrite<'p>),
    Write(usize),
}

struct WriteSlot<'p> {
    finding: &'p sentinel::finding::Finding,
    planned: PlannedWrite<'p>,
    note: Option<String>,
    explanation: Option<sentinel::explain::Explanation>,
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
    let (observed, ledger_result) = tokio::join!(
        observe(config, clients.grafana, now),
        fetch_ledger(config, clients.github, clients.login),
    );
    writeln!(
        out,
        "sentinel: {} probes, {} findings, {} probes failed",
        config.probe_count(),
        observed.findings.len(),
        observed.failures.len()
    )?;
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
    let mut write_slots = Vec::new();
    let mut model_jobs = Vec::new();
    for item in plan.items() {
        match classify_decision(&item.decision) {
            ClassifiedDecision::NonWrite(non_write) => {
                plan_slots.push(PlanSlot::NonWrite(non_write));
            },
            ClassifiedDecision::Write(planned) => {
                let write_index = write_slots.len();
                let mut note = None;
                if clients.model.is_some() {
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
                        model_jobs.push((write_index, packet));
                    } else {
                        model_cap_skips += 1;
                        note = Some("model daily cap reached; using plain body".to_owned());
                    }
                }
                write_slots.push(WriteSlot {
                    finding: item.finding,
                    planned,
                    note,
                    explanation: None,
                });
                plan_slots.push(PlanSlot::Write(write_index));
            },
        }
    }

    if let Some(model) = clients.model
        && !model_jobs.is_empty()
    {
        let shared_hosts = std::sync::Arc::new(allowed_hosts);
        let model_outcomes =
            run_bounded(model_jobs, MODEL_CONCURRENCY_MAX, |(write_index, packet)| {
                let model = model.clone();
                let hosts = std::sync::Arc::clone(&shared_hosts);
                async move { (write_index, model.explain(&packet, &hosts).await) }
            })
            .await;
        for (write_index, outcome) in model_outcomes {
            match outcome {
                Ok(explanation) => write_slots[write_index].explanation = Some(explanation),
                Err(error) => {
                    model_failures += 1;
                    write_slots[write_index].note =
                        Some(format!("AI triage unavailable ({error}); using plain body"));
                },
            }
        }
    }

    let rendered_writes: Vec<RenderedWrite<'_>> = write_slots
        .iter()
        .map(|slot| {
            render_write(config, slot.finding, slot.planned, now, slot.explanation.as_ref())
        })
        .collect();

    let write_results: Vec<Option<Result<String, crate::sentinel::github::Error>>> = if options.act
    {
        let owned_writes: Vec<OwnedWrite> =
            rendered_writes.iter().map(RenderedWrite::to_owned_write).collect();
        run_bounded(owned_writes, GITHUB_WRITE_CONCURRENCY_MAX, |write| {
            let github = clients.github.clone();
            async move { carry_out(&github, &write).await }
        })
        .await
        .into_iter()
        .map(Some)
        .collect()
    } else {
        (0..rendered_writes.len()).map(|_| None).collect()
    };

    for (item, slot) in plan.items().iter().zip(plan_slots) {
        match slot {
            PlanSlot::NonWrite(non_write) => {
                describe_non_write(item.finding, non_write, out)?;
            },
            PlanSlot::Write(write_index) => {
                describe_write(
                    item.finding,
                    &rendered_writes[write_index],
                    write_slots[write_index].note.as_deref(),
                    show_bodies,
                    out,
                )?;
                if let Some(result) = &write_results[write_index] {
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

enum RenderedWrite<'p> {
    Open { repo: &'p sentinel::config::Repo, draft: sentinel::render::IssueDraft },
    Comment { entry: &'p sentinel::ledger::LedgerEntry, body: String },
    Reopen { entry: &'p sentinel::ledger::LedgerEntry, body: String },
}

enum OwnedWrite {
    Open { repo: sentinel::config::Repo, draft: sentinel::render::IssueDraft },
    Comment { repo: sentinel::config::Repo, number: u64, body: String },
    Reopen { repo: sentinel::config::Repo, number: u64, body: String },
}

impl RenderedWrite<'_> {
    fn to_owned_write(&self) -> OwnedWrite {
        match self {
            Self::Open { repo, draft } => {
                OwnedWrite::Open { repo: (*repo).clone(), draft: draft.clone() }
            },
            Self::Comment { entry, body } => OwnedWrite::Comment {
                repo: entry.repo().clone(),
                number: entry.number(),
                body: body.clone(),
            },
            Self::Reopen { entry, body } => OwnedWrite::Reopen {
                repo: entry.repo().clone(),
                number: entry.number(),
                body: body.clone(),
            },
        }
    }
}

fn render_write<'p>(
    config: &sentinel::config::Config,
    finding: &sentinel::finding::Finding,
    action: PlannedWrite<'p>,
    now: time::OffsetDateTime,
    explanation: Option<&sentinel::explain::Explanation>,
) -> RenderedWrite<'p> {
    match action {
        PlannedWrite::Open { route } => {
            let evidence = config.evidence_for_repo(route.repo);
            let draft = sentinel::render::issue_with_explanation(
                finding,
                route,
                context(config, evidence, now),
                explanation,
            );
            RenderedWrite::Open { repo: route.repo, draft }
        },
        PlannedWrite::Comment { entry } => {
            let evidence = config.evidence_for_repo(entry.repo());
            let body = sentinel::render::recurrence_comment_with_explanation(
                finding,
                context(config, evidence, now),
                explanation,
            );
            RenderedWrite::Comment { entry, body }
        },
        PlannedWrite::Reopen { entry } => {
            let evidence = config.evidence_for_repo(entry.repo());
            let body = sentinel::render::regression_comment_with_explanation(
                finding,
                context(config, evidence, now),
                explanation,
            );
            RenderedWrite::Reopen { entry, body }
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
    rendered: &RenderedWrite<'_>,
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
        RenderedWrite::Comment { entry, body } => {
            writeln!(out, "  comment  {}#{} [{severity}] {title}", entry.repo(), entry.number())?;
            if let Some(note) = note {
                writeln!(out, "    note: {note}")?;
            }
            if show_bodies {
                for line in body.lines() {
                    writeln!(out, "    | {line}")?;
                }
            }
        },
        RenderedWrite::Reopen { entry, body } => {
            writeln!(out, "  reopen   {}#{} [{severity}] {title}", entry.repo(), entry.number())?;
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
    write: &OwnedWrite,
) -> Result<String, crate::sentinel::github::Error> {
    match write {
        OwnedWrite::Open { repo, draft } => Ok(github.open(repo, draft).await?.url),
        OwnedWrite::Comment { repo, number, body } => {
            Ok(github.comment(repo, *number, body).await?.url)
        },
        OwnedWrite::Reopen { repo, number, body } => {
            github.reopen(repo, *number).await?;
            Ok(github.comment(repo, *number, body).await?.url)
        },
    }
}
