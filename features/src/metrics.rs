pub const JOBS: &str = "garimpo.jobs";
pub const WORKERS: &str = "garimpo.workers";
pub const JOBS_COMPLETED: &str = "garimpo.jobs.completed";
pub const JOB_QUEUE_WAIT: &str = "garimpo.job.queue.wait";
pub const JOB_RUN_DURATION: &str = "garimpo.job.run.duration";
pub const GITHUB_WEBHOOKS: &str = "garimpo.github.webhooks";
pub const GITHUB_CHECK_RUN_FAILURES: &str = "garimpo.github.check_run.failures";

pub const ATTR_PROJECT_SLUG: &str = "project.slug";
pub const ATTR_CHECK_NAME: &str = "check.name";
pub const ATTR_WORKER_NAME: &str = "worker.name";
pub const ATTR_JOB_STATE: &str = "job.state";
pub const ATTR_WORKER_STATUS: &str = "worker.status";
pub const ATTR_WEBHOOK_RESULT: &str = "webhook.result";
pub const ATTR_CHECK_RUN_STAGE: &str = "check_run.stage";

pub const QUEUE_WAIT_BUCKETS: [f64; 13] =
    [0.1, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0];

pub const JOB_RUN_DURATION_BUCKETS: [f64; 13] =
    [1.0, 5.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1200.0, 1800.0, 3600.0, 7200.0, 14400.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebhookResult {
    Accepted,
    Duplicate,
    Ignored,
    Rejected,
    InvalidSignature,
    BadRequest,
    Error,
}

impl WebhookResult {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Duplicate => "duplicate",
            Self::Ignored => "ignored",
            Self::Rejected => "rejected",
            Self::InvalidSignature => "invalid_signature",
            Self::BadRequest => "bad_request",
            Self::Error => "error",
        }
    }
}

struct Instruments {
    jobs_completed: opentelemetry::metrics::Counter<u64>,
    job_queue_wait: opentelemetry::metrics::Histogram<f64>,
    job_run_duration: opentelemetry::metrics::Histogram<f64>,
    github_webhooks: opentelemetry::metrics::Counter<u64>,
    github_check_run_failures: opentelemetry::metrics::Counter<u64>,
}

fn instruments() -> &'static Instruments {
    static INSTRUMENTS: std::sync::OnceLock<Instruments> = std::sync::OnceLock::new();
    INSTRUMENTS.get_or_init(|| {
        let meter = opentelemetry::global::meter(crate::SERVICE_NAME);
        let jobs_completed = meter
            .u64_counter(JOBS_COMPLETED)
            .with_description(
                "Jobs that reached a terminal state, by project, check, worker, and final state",
            )
            .with_unit("{job}")
            .build();
        let job_queue_wait = meter
            .f64_histogram(JOB_QUEUE_WAIT)
            .with_description("Time a job spent queued before being leased by a worker")
            .with_unit("s")
            .with_boundaries(QUEUE_WAIT_BUCKETS.to_vec())
            .build();
        let job_run_duration = meter
            .f64_histogram(JOB_RUN_DURATION)
            .with_description("Time a job spent running from start to finish")
            .with_unit("s")
            .with_boundaries(JOB_RUN_DURATION_BUCKETS.to_vec())
            .build();
        let github_webhooks = meter
            .u64_counter(GITHUB_WEBHOOKS)
            .with_description("GitHub webhook deliveries processed, by result and project")
            .with_unit("{delivery}")
            .build();
        let github_check_run_failures = meter
            .u64_counter(GITHUB_CHECK_RUN_FAILURES)
            .with_description(
                "GitHub Check Run report attempts that failed, by project, check, and stage",
            )
            .with_unit("{failure}")
            .build();
        Instruments {
            jobs_completed,
            job_queue_wait,
            job_run_duration,
            github_webhooks,
            github_check_run_failures,
        }
    })
}

#[must_use]
pub const fn from_ci_job_state(state: database::types::ci::JobState) -> database::types::JobState {
    match state {
        database::types::ci::JobState::Queued => database::types::JobState::Queued,
        database::types::ci::JobState::Leased => database::types::JobState::Leased,
        database::types::ci::JobState::Running => database::types::JobState::Running,
        database::types::ci::JobState::Succeeded => database::types::JobState::Succeeded,
        database::types::ci::JobState::Failed => database::types::JobState::Failed,
        database::types::ci::JobState::Cancelled => database::types::JobState::Cancelled,
        database::types::ci::JobState::TimedOut => database::types::JobState::TimedOut,
        database::types::ci::JobState::WorkerLost => database::types::JobState::WorkerLost,
    }
}

#[must_use]
fn duration_seconds(start: time::OffsetDateTime, end: time::OffsetDateTime) -> f64 {
    (end - start).as_seconds_f64().max(0.0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TerminalJobEvent {
    pub(crate) project_slug: String,
    pub(crate) check_name: String,
    pub(crate) worker_name: Option<String>,
    pub(crate) state: database::types::JobState,
    pub(crate) started_at: Option<time::OffsetDateTime>,
    pub(crate) finished_at: time::OffsetDateTime,
}

pub(crate) fn record_terminal_events(events: &[TerminalJobEvent]) {
    for event in events {
        record_job_terminal(
            &event.project_slug,
            &event.check_name,
            event.worker_name.as_deref(),
            event.state,
            event.started_at,
            event.finished_at,
        );
    }
}

pub(crate) async fn resolve_terminated_events(
    connection: &mut database::WriteConnection<'_>,
    terminated: &[database::queries::ci_runs::TerminatedJobRef],
) -> Result<Vec<TerminalJobEvent>, database::Error> {
    if terminated.is_empty() {
        return Ok(Vec::new());
    }
    let run_ids: Vec<database::types::RunId> = terminated
        .iter()
        .map(|job| job.run_id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let worker_ids: Vec<database::types::WorkerId> = terminated
        .iter()
        .filter_map(|job| job.worker_id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let project_slugs =
        database::queries::metrics::get_project_slugs_by_run_ids(connection, &run_ids).await?;
    let worker_names =
        database::queries::metrics::get_worker_names_by_ids(connection, &worker_ids).await?;
    let mut events = Vec::with_capacity(terminated.len());
    for job in terminated {
        let Some(project_slug) = project_slugs.get(&job.run_id) else {
            unreachable!("terminated job run_id references an existing run and project");
        };
        let worker_name = job.worker_id.and_then(|id| worker_names.get(&id).cloned());
        events.push(TerminalJobEvent {
            project_slug: project_slug.clone(),
            check_name: job.job_name.as_str().to_owned(),
            worker_name,
            state: from_ci_job_state(job.state),
            started_at: job.started_at,
            finished_at: job.finished_at,
        });
    }
    Ok(events)
}

pub fn record_job_queue_wait(
    project_slug: &str,
    check_name: &str,
    worker_name: &str,
    queued_at: time::OffsetDateTime,
    leased_at: time::OffsetDateTime,
) {
    let seconds = duration_seconds(queued_at, leased_at);
    let attributes = [
        opentelemetry::KeyValue::new(ATTR_PROJECT_SLUG, project_slug.to_owned()),
        opentelemetry::KeyValue::new(ATTR_CHECK_NAME, check_name.to_owned()),
        opentelemetry::KeyValue::new(ATTR_WORKER_NAME, worker_name.to_owned()),
    ];
    instruments().job_queue_wait.record(seconds, &attributes);
}

pub fn record_job_terminal(
    project_slug: &str,
    check_name: &str,
    worker_name: Option<&str>,
    state: database::types::JobState,
    started_at: Option<time::OffsetDateTime>,
    finished_at: time::OffsetDateTime,
) {
    assert!(state.is_terminal(), "job state {state:?} is not terminal");
    let mut attributes = Vec::with_capacity(4);
    attributes.push(opentelemetry::KeyValue::new(ATTR_PROJECT_SLUG, project_slug.to_owned()));
    attributes.push(opentelemetry::KeyValue::new(ATTR_CHECK_NAME, check_name.to_owned()));
    attributes.push(opentelemetry::KeyValue::new(ATTR_JOB_STATE, state.as_str()));
    if let Some(worker_name) = worker_name {
        attributes.push(opentelemetry::KeyValue::new(ATTR_WORKER_NAME, worker_name.to_owned()));
    }
    let metrics = instruments();
    metrics.jobs_completed.add(1, &attributes);
    if let Some(started_at) = started_at {
        let seconds = duration_seconds(started_at, finished_at);
        metrics.job_run_duration.record(seconds, &attributes);
    }
}

pub fn record_webhook_delivery(result: WebhookResult, project_slug: Option<&str>) {
    let mut attributes = Vec::with_capacity(2);
    attributes.push(opentelemetry::KeyValue::new(ATTR_WEBHOOK_RESULT, result.as_str()));
    if let Some(project_slug) = project_slug {
        attributes.push(opentelemetry::KeyValue::new(ATTR_PROJECT_SLUG, project_slug.to_owned()));
    }
    instruments().github_webhooks.add(1, &attributes);
}

pub fn record_check_run_failure(
    project_slug: Option<&str>,
    check_name: Option<&str>,
    stage: crate::github::CheckRunStage,
) {
    let mut attributes = Vec::with_capacity(3);
    attributes.push(opentelemetry::KeyValue::new(ATTR_CHECK_RUN_STAGE, stage.as_str()));
    if let Some(project_slug) = project_slug {
        attributes.push(opentelemetry::KeyValue::new(ATTR_PROJECT_SLUG, project_slug.to_owned()));
    }
    if let Some(check_name) = check_name {
        attributes.push(opentelemetry::KeyValue::new(ATTR_CHECK_NAME, check_name.to_owned()));
    }
    instruments().github_check_run_failures.add(1, &attributes);
}

pub type JobGaugePoint = (String, String, database::types::JobState);

#[must_use]
pub fn job_gauge_points(
    counts: database::queries::metrics::JobCounts,
    shown: &std::collections::BTreeSet<JobGaugePoint>,
) -> std::collections::BTreeMap<JobGaugePoint, u64> {
    let database::queries::metrics::JobCounts { groups, more } = counts;
    let mut points: std::collections::BTreeMap<JobGaugePoint, u64> = if more {
        std::collections::BTreeMap::new()
    } else {
        shown.iter().map(|point| (point.clone(), 0)).collect()
    };
    for database::queries::metrics::JobStateCount { project_slug, job_name, state, jobs } in groups
    {
        points.insert((project_slug, job_name, state), jobs);
    }
    points
}

#[must_use]
pub fn job_gauge_held(
    points: &std::collections::BTreeMap<JobGaugePoint, u64>,
    shown: &std::collections::BTreeSet<JobGaugePoint>,
) -> std::collections::BTreeSet<JobGaugePoint> {
    let unrecorded = shown.iter().filter(|point| !points.contains_key(*point)).cloned();
    let nonzero = points.iter().filter(|(_, count)| **count > 0).map(|(point, _)| point.clone());
    nonzero.chain(unrecorded).collect()
}

#[must_use]
pub fn worker_gauge_points(
    counts: &[database::queries::metrics::WorkerStatusCount],
) -> std::collections::BTreeMap<database::types::WorkerStatus, u64> {
    let mut points: std::collections::BTreeMap<database::types::WorkerStatus, u64> =
        database::types::WorkerStatus::ALL.iter().copied().map(|status| (status, 0)).collect();
    for &database::queries::metrics::WorkerStatusCount { status, workers } in counts {
        points.insert(status, workers);
    }
    points
}

pub struct DomainGauges {
    jobs: opentelemetry::metrics::Gauge<u64>,
    workers: opentelemetry::metrics::Gauge<u64>,
    shown_jobs: std::collections::BTreeSet<JobGaugePoint>,
}

impl Default for DomainGauges {
    fn default() -> Self {
        Self::new()
    }
}

impl DomainGauges {
    #[must_use]
    pub fn new() -> Self {
        let meter = opentelemetry::global::meter(crate::SERVICE_NAME);
        let jobs = meter
            .u64_gauge(JOBS)
            .with_unit("{job}")
            .with_description(
                "Jobs currently stored in the database, by project, check, and state, \
                 from the leader alone",
            )
            .build();
        let workers = meter
            .u64_gauge(WORKERS)
            .with_unit("{worker}")
            .with_description(
                "Workers currently registered in the database, by status, from the leader alone",
            )
            .build();
        Self { jobs, workers, shown_jobs: std::collections::BTreeSet::new() }
    }

    pub fn record(
        &mut self,
        jobs: database::queries::metrics::JobCounts,
        workers: &[database::queries::metrics::WorkerStatusCount],
    ) {
        if jobs.more {
            tracing::warn!("more job state groups exist than the gauge counts");
        }
        let job_points = job_gauge_points(jobs, &self.shown_jobs);
        for ((project_slug, check_name, state), count) in &job_points {
            let attributes = [
                opentelemetry::KeyValue::new(ATTR_PROJECT_SLUG, project_slug.clone()),
                opentelemetry::KeyValue::new(ATTR_CHECK_NAME, check_name.clone()),
                opentelemetry::KeyValue::new(ATTR_JOB_STATE, state.as_str()),
            ];
            self.jobs.record(*count, &attributes);
        }
        self.shown_jobs = job_gauge_held(&job_points, &self.shown_jobs);

        let worker_points = worker_gauge_points(workers);
        for (status, count) in worker_points {
            let attributes = [opentelemetry::KeyValue::new(ATTR_WORKER_STATUS, status.as_str())];
            self.workers.record(count, &attributes);
        }
    }
}

pub async fn sample_domain_gauges(
    pool: &database::Pool,
    gauges: &mut DomainGauges,
) -> Result<(), database::Error> {
    let (jobs, workers) = pool
        .read(async move |connection| {
            let jobs = database::queries::metrics::count_jobs_by_state(connection).await?;
            let workers = database::queries::metrics::count_workers_by_status(connection).await?;
            Ok((jobs, workers))
        })
        .await?;
    gauges.record(jobs, &workers);
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn job_gauge_zeros_points_that_dropped_to_zero_and_keeps_overflow_points() {
        let group =
            |slug: &str, name: &str, state, jobs| database::queries::metrics::JobStateCount {
                project_slug: slug.to_owned(),
                job_name: name.to_owned(),
                state,
                jobs,
            };
        let before = std::collections::BTreeSet::from([
            ("garimpo".to_owned(), "clippy".to_owned(), database::types::JobState::Queued),
            ("garimpo".to_owned(), "clippy".to_owned(), database::types::JobState::Running),
        ]);
        let counts = database::queries::metrics::JobCounts {
            groups: vec![group("garimpo", "clippy", database::types::JobState::Succeeded, 1)],
            more: false,
        };
        let points = crate::metrics::job_gauge_points(counts, &before);
        assert_eq!(
            points,
            std::collections::BTreeMap::from([
                (("garimpo".to_owned(), "clippy".to_owned(), database::types::JobState::Queued), 0),
                (
                    ("garimpo".to_owned(), "clippy".to_owned(), database::types::JobState::Running),
                    0,
                ),
                (
                    (
                        "garimpo".to_owned(),
                        "clippy".to_owned(),
                        database::types::JobState::Succeeded,
                    ),
                    1,
                ),
            ])
        );
        let held = crate::metrics::job_gauge_held(&points, &before);
        assert_eq!(
            held,
            std::collections::BTreeSet::from([(
                "garimpo".to_owned(),
                "clippy".to_owned(),
                database::types::JobState::Succeeded,
            )])
        );

        let overflow = database::queries::metrics::JobCounts {
            groups: vec![group("garimpo", "clippy", database::types::JobState::Queued, 2)],
            more: true,
        };
        let overflow_points = crate::metrics::job_gauge_points(overflow, &before);
        assert_eq!(
            overflow_points,
            std::collections::BTreeMap::from([(
                ("garimpo".to_owned(), "clippy".to_owned(), database::types::JobState::Queued),
                2,
            )])
        );
        assert_eq!(crate::metrics::job_gauge_held(&overflow_points, &before), before);
    }

    #[test]
    fn worker_gauge_always_emits_all_four_statuses() {
        let counts = [database::queries::metrics::WorkerStatusCount {
            status: database::types::WorkerStatus::Online,
            workers: 3,
        }];
        let points = crate::metrics::worker_gauge_points(&counts);
        assert_eq!(
            points,
            std::collections::BTreeMap::from([
                (database::types::WorkerStatus::Online, 3),
                (database::types::WorkerStatus::Offline, 0),
                (database::types::WorkerStatus::Draining, 0),
                (database::types::WorkerStatus::Revoked, 0),
            ])
        );
    }

    #[test]
    fn duration_seconds_clamps_negative_skew_to_zero() {
        let t0 = time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(100);
        let t1 = t0 + time::Duration::milliseconds(2500);
        assert!((crate::metrics::duration_seconds(t0, t1) - 2.5).abs() < 1e-9);
        assert!((crate::metrics::duration_seconds(t1, t0) - 0.0).abs() < 1e-9);
    }
}
