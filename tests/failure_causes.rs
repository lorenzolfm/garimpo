const AGAIN: [&str; 4] = [
    include_str!("../migrations/2026-12-25-120000-0000_job_retries/down.sql"),
    include_str!("../migrations/2026-12-24-200000-0000_job_failure_cause/down.sql"),
    include_str!("../migrations/2026-12-24-200000-0000_job_failure_cause/up.sql"),
    include_str!("../migrations/2026-12-25-120000-0000_job_retries/up.sql"),
];

const CONNECTION_WAIT_MAX: database::WaitTimeout =
    database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
const LEASE_TTL: std::time::Duration = std::time::Duration::from_mins(1);
const RETRY_WAIT_MAX: std::time::Duration = std::time::Duration::from_mins(2);

const DOWNLOAD_FAILED: &str = "error: unable to download 'https://cache.nixos.org/nar/1.nar.xz': \
                               HTTP error 503";
const COMPILE_FAILED: &str = "elo-clippy> error: could not compile `elo` (lib) due to 1 error";

struct Setup {
    test_database: database::testing::TestDatabase,
    pool: database::Pool,
    _close: database_runtime::Closer,
    clock: std::sync::Arc<std::sync::Mutex<time::OffsetDateTime>>,
    worker_id: database::types::WorkerId,
}

impl Setup {
    async fn new() -> Self {
        let test_database = database::testing::test_database().await;
        let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
        let clock = std::sync::Arc::new(std::sync::Mutex::new(now));
        let (pool, close) = connect(&test_database, &clock);
        let worker_id = pair_worker(&pool, "homelab-2").await;
        Self { test_database, pool, _close: close, clock, worker_id }
    }

    async fn migrate_again(self) -> Self {
        let (client, connection) =
            tokio_postgres::connect(self.test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        for migration in AGAIN {
            client.batch_execute(migration).await.unwrap();
        }
        let (pool, close) = connect(&self.test_database, &self.clock);
        Self { pool, _close: close, ..self }
    }

    fn now(&self) -> time::OffsetDateTime {
        *self.clock.lock().unwrap()
    }

    fn advance(&self, by: std::time::Duration) {
        *self.clock.lock().unwrap() += by;
    }

    async fn project(
        &self,
        slug: &str,
        repo_id: i64,
        default_branch: Option<&str>,
    ) -> database::types::ProjectId {
        let input = database::queries::ci_projects::UpsertProjectInput {
            slug: slug.try_into().unwrap(),
            github_owner: "lorenzolfm".try_into().unwrap(),
            github_repo: slug.try_into().unwrap(),
            github_repo_id: repo_id.try_into().unwrap(),
            installation_id: 7_001.try_into().unwrap(),
            create_only: false,
            default_branch: default_branch.map(|branch| branch.to_owned().try_into().unwrap()),
            visibility: database::types::ProjectVisibility::Public,
            mode: None,
            trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
            default_labels: database::types::ci::Labels::empty(),
            config_override_toml: None,
            cache_name: None,
            enabled: true,
        };
        match features::ci_projects::upsert_project(&self.pool, &input).await.unwrap() {
            database::queries::ci_projects::UpsertProjectOutcome::Upserted(project) => project.id,
            other => panic!("expected an upserted project, got {other:?}"),
        }
    }

    async fn run(
        &self,
        project_id: database::types::ProjectId,
        jobs: Vec<database::queries::ci_runs::NewJobSpec>,
    ) -> database::queries::ci_runs::RunWithJobs {
        let input = database::queries::ci_runs::CreateRunInput {
            project_id,
            trigger: database::queries::ci_runs::RunTrigger::Manual {
                base_sha: None,
                inputs: database::types::ci::RunInputs::empty(),
            },
            ref_name: "refs/heads/main".try_into().unwrap(),
            head_sha: "a".repeat(40).parse().unwrap(),
            actor: "lorenzolfm".try_into().unwrap(),
            jobs,
        };
        match features::ci_runs::trigger_run(&self.pool, &input).await.unwrap() {
            database::queries::ci_runs::CreateRunOutcome::Created(run) => *run,
            other => panic!("expected a created run, got {other:?}"),
        }
    }

    async fn start(&self) -> database::queries::ci_runs::LeasedJob {
        let lease_ttl = database::queries::ci_runs::LeaseTtl::try_new(LEASE_TTL).unwrap();
        let outcome = features::ci_runs::lease_job(
            &self.pool,
            std::sync::Arc::new(seal::testing::cipher()),
            self.worker_id,
            lease_ttl,
        )
        .await
        .unwrap();
        let features::ci_runs::LeaseAssignmentOutcome::Assigned { leased, .. } = outcome else {
            panic!("expected a lease");
        };
        let renewed = features::ci_runs::renew_lease(
            &self.pool,
            self.worker_id,
            leased.job.id,
            leased.lease_id,
            lease_ttl,
            true,
        )
        .await
        .unwrap();
        assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
        *leased
    }

    async fn log(&self, leased: &database::queries::ci_runs::LeasedJob, text: &str) {
        let appended = features::job_logs::new()
            .0
            .append(
                &self.pool,
                self.worker_id,
                leased.job.id,
                leased.lease_id,
                &[database::queries::ci_runs::LogChunkInput {
                    received_at: None,
                    stream: database::types::JobLogStream::Stderr,
                    data: database::types::ci::JobLogChunkData::try_new(text.as_bytes().to_vec())
                        .unwrap(),
                    position: None,
                }],
            )
            .await
            .unwrap();
        assert!(matches!(
            appended,
            database::queries::ci_runs::AppendLogChunksOutcome::Appended(_)
        ));
    }

    async fn complete(
        &self,
        leased: &database::queries::ci_runs::LeasedJob,
        completion: &database::queries::ci_runs::JobCompletion,
    ) -> bool {
        let completed = features::ci_runs::complete_job(
            &self.pool,
            self.worker_id,
            leased.job.id,
            leased.lease_id,
            completion,
            None,
            None,
        )
        .await
        .unwrap();
        match completed {
            database::queries::ci_runs::CompleteJobOutcome::Completed { .. } => true,
            database::queries::ci_runs::CompleteJobOutcome::Requeued { .. } => false,
            other => panic!("expected the end of an attempt, got {other:?}"),
        }
    }

    async fn causes(&self, run_id: database::types::RunId) -> Causes {
        let run = self
            .pool
            .read(async move |connection| {
                database::queries::ci_runs::get_run(connection, run_id).await
            })
            .await
            .unwrap()
            .unwrap();
        Causes {
            run: run.run.lifecycle.failure_cause(),
            jobs: run
                .jobs
                .into_iter()
                .map(|job| {
                    let line = job.failure_line.as_deref().map(str::to_owned);
                    (job.name.as_str().to_owned(), (job.failure_cause, line))
                })
                .collect(),
        }
    }

    async fn seed(&self, runs: Vec<Seed>) -> Vec<database::types::JobId> {
        let worker_id = self.worker_id;
        self.pool
            .write(async move |connection| {
                let mut ids = Vec::with_capacity(runs.len());
                for (index, seed) in runs.iter().enumerate() {
                    let failed = seed.summary.is_some();
                    let input = database::queries::performance::SeedCompletedRun {
                        project_id: seed.project_id,
                        worker_id,
                        head_sha: format!("{index:040x}").parse().unwrap(),
                        check_name: "build".try_into().unwrap(),
                        job_state: if failed {
                            database::types::JobState::Failed
                        } else {
                            database::types::JobState::Succeeded
                        },
                        exit_code: Some(i32::from(failed)),
                        summary_markdown: seed.summary.map(|text| text.try_into().unwrap()),
                        created_at: seed.at,
                        started_at: seed.at,
                        finished_at: seed.at + time::Duration::minutes(1),
                    };
                    let (_, job_id) = database::queries::performance::seed_triggered_run(
                        connection,
                        &input,
                        &seed.trigger,
                    )
                    .await?;
                    ids.push(job_id);
                }
                Ok::<_, database::Error>(ids)
            })
            .await
            .unwrap()
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Causes {
    run: Option<database::types::FailureCause>,
    jobs:
        std::collections::BTreeMap<String, (Option<database::types::FailureCause>, Option<String>)>,
}

#[derive(Clone)]
struct Seed {
    project_id: database::types::ProjectId,
    at: time::OffsetDateTime,
    trigger: database::queries::performance::SeedTrigger,
    summary: Option<&'static str>,
}

fn connect(
    test_database: &database::testing::TestDatabase,
    clock: &std::sync::Arc<std::sync::Mutex<time::OffsetDateTime>>,
) -> (database::Pool, database_runtime::Closer) {
    let clock = std::sync::Arc::clone(clock);
    let (database, close) = database_runtime::Database::build_with_clock(
        test_database.database_url(),
        database_runtime::PoolOptions::new(
            "failure-causes-test",
            std::num::NonZeroU16::new(4).unwrap(),
            CONNECTION_WAIT_MAX,
        ),
        std::sync::Arc::new(move || *clock.lock().unwrap()),
        database::Budgeting::WhenScoped,
    );
    (database.pool(), close)
}

async fn pair_worker(pool: &database::Pool, name: &str) -> database::types::WorkerId {
    let name = database::types::WorkerName::try_from(name).unwrap();
    let issued = features::ci_workers::create_pairing_token(
        pool,
        &database::types::ci::Labels::empty(),
        &database::types::ci::CodeRule::AnyRun,
        Some(name.clone()),
        database::queries::ci_workers::PairingTokenTtl::try_new(std::time::Duration::from_mins(15))
            .unwrap(),
    )
    .await
    .unwrap();
    let paired = features::ci_workers::pair_worker(
        pool,
        &issued.token,
        name,
        database::types::ci::WorkerTarget::X86_64Linux,
        database::queries::ci_workers::WorkerHardware {
            cpu_cores: 16.try_into().unwrap(),
            memory_mib: 32_768.try_into().unwrap(),
            disk_free_mib: 102_400.try_into().unwrap(),
        },
        database::types::ci::WorkerCapabilities::new(
            database::types::ci::NixCapability::Available { eval_jobs: true },
            true,
            false,
        ),
        database::types::ci::Labels::empty(),
        database::types::ci::MaxConcurrency::try_new(4).unwrap(),
        true,
    )
    .await
    .unwrap();
    match paired {
        features::ci_workers::PairOutcome::Paired { worker, .. } => worker.id,
        _ => panic!("expected a paired worker"),
    }
}

fn job(
    name: &str,
    depends_on: &[&str],
    max_attempts: i16,
) -> database::queries::ci_runs::NewJobSpec {
    let name = database::types::JobName::try_from(name).unwrap();
    let depends_on = database::types::ci::JobDependencies::parse(
        depends_on.iter().map(|&needed| needed.to_owned()).collect(),
        &name,
    )
    .unwrap();
    database::queries::ci_runs::NewJobSpec {
        name,
        kind: database::types::JobKind::Step,
        depends_on,
        required_arch: database::types::WorkerArch::X86_64,
        required_labels: database::types::ci::Labels::empty(),
        spec_json: database::types::ci::JobSpecJson::parse_str("{}").unwrap(),
        max_attempts: database::types::ci::MaxAttempts::try_new(max_attempts).unwrap(),
        matrix: None,
        reuse_key: None,
    }
}

fn advisory(name: &str) -> database::queries::ci_runs::NewJobSpec {
    let spec = serde_json::json!({ "ci_toml_step": name, "allow_failure": true }).to_string();
    database::queries::ci_runs::NewJobSpec {
        spec_json: database::types::ci::JobSpecJson::parse_str(&spec).unwrap(),
        ..job(name, &[], 1)
    }
}

fn failed(summary: Option<&str>) -> database::queries::ci_runs::JobCompletion {
    database::queries::ci_runs::JobCompletion::Failed {
        exit_code: std::num::NonZeroI32::new(1),
        summary_markdown: summary.map(|text| text.try_into().unwrap()),
    }
}

struct Ending {
    completion: database::queries::ci_runs::JobCompletion,
    log: Option<&'static str>,
    cause: database::types::FailureCause,
    line: Option<&'static str>,
}

fn endings() -> Vec<Ending> {
    let ending = |completion, log, cause, line| Ending { completion, log, cause, line };
    vec![
        ending(
            failed(None),
            Some(DOWNLOAD_FAILED),
            database::types::FailureCause::Network,
            Some(DOWNLOAD_FAILED),
        ),
        ending(
            failed(Some(COMPILE_FAILED)),
            None,
            database::types::FailureCause::Code,
            Some("error: could not compile `elo` (lib) due to 1 error"),
        ),
        ending(
            failed(None),
            Some("something new went wrong"),
            database::types::FailureCause::Unknown,
            Some("something new went wrong"),
        ),
        ending(failed(None), None, database::types::FailureCause::Unknown, None),
        ending(
            database::queries::ci_runs::JobCompletion::TimedOut { summary_markdown: None },
            Some(DOWNLOAD_FAILED),
            database::types::FailureCause::Timeout,
            None,
        ),
        ending(
            database::queries::ci_runs::JobCompletion::InfraFailed { summary_markdown: None },
            Some(COMPILE_FAILED),
            database::types::FailureCause::Infrastructure,
            None,
        ),
        ending(
            database::queries::ci_runs::JobCompletion::NetworkFailed {
                summary_markdown: DOWNLOAD_FAILED.try_into().unwrap(),
            },
            None,
            database::types::FailureCause::Network,
            None,
        ),
    ]
}

impl Setup {
    async fn end(
        &self,
        project_id: database::types::ProjectId,
        ending: &Ending,
    ) -> database::types::RunId {
        let jobs = vec![job("build", &[], 1), job("publish", &["build"], 1)];
        let run = self.run(project_id, jobs).await;
        loop {
            let leased = self.start().await;
            if let Some(log) = ending.log {
                self.log(&leased, log).await;
            }
            if self.complete(&leased, &ending.completion).await {
                return run.run.id;
            }
            self.advance(RETRY_WAIT_MAX);
        }
    }
}

#[tokio::test]
async fn a_finished_job_says_why_it_failed_and_its_dependents_say_dependency() {
    let setup = Setup::new().await;
    let project_id = setup.project("elo", 42_001, None).await;
    let dependency = Some(database::types::FailureCause::Dependency);
    for ending in endings() {
        let run_id = setup.end(project_id, &ending).await;
        let cause = Some(ending.cause);
        assert_eq!(
            setup.causes(run_id).await,
            Causes {
                run: cause,
                jobs: std::collections::BTreeMap::from([
                    ("build".to_owned(), (cause, ending.line.map(str::to_owned))),
                    ("publish".to_owned(), (dependency, None)),
                ]),
            },
            "{:?} {:?}",
            ending.completion,
            ending.log
        );
    }
}

#[tokio::test]
async fn a_failure_that_the_step_allows_is_not_why_the_run_failed() {
    let setup = Setup::new().await;
    let project_id = setup.project("elo", 42_001, None).await;
    let code = Some(database::types::FailureCause::Code);
    let network = Some(database::types::FailureCause::Network);
    for build_fails in [true, false] {
        let run = setup.run(project_id, vec![advisory("audit"), job("build", &[], 1)]).await;
        let mut ended = 0;
        while ended < 2 {
            let leased = setup.start().await;
            let completion = match leased.job.name.as_str() {
                "audit" => failed(Some(COMPILE_FAILED)),
                _ if build_fails => failed(Some(DOWNLOAD_FAILED)),
                _ => {
                    database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None }
                },
            };
            ended += u8::from(setup.complete(&leased, &completion).await);
            setup.advance(RETRY_WAIT_MAX);
        }
        let causes = setup.causes(run.run.id).await;
        assert_eq!(causes.jobs["audit"].0, code);
        assert_eq!(causes.jobs["build"].0, network.filter(|_| build_fails));
        assert_eq!(causes.run, network.filter(|_| build_fails));
    }
}

#[tokio::test]
async fn a_job_keeps_only_a_cause_that_its_state_can_have() {
    let setup = Setup::new().await;
    let project_id = setup.project("elo", 42_001, None).await;
    for ending in endings() {
        setup.end(project_id, &ending).await;
    }
    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let jobs = client
        .query("SELECT id, state::text, network_failure IS NOT NULL FROM jobs ORDER BY id", &[])
        .await
        .unwrap();
    assert_eq!(jobs.len(), 2 * endings().len());
    for job in &jobs {
        let (id, state, on_the_network): (i64, String, bool) = (job.get(0), job.get(1), job.get(2));
        let mut kept = Vec::new();
        for &cause in database::types::FailureCause::ALL {
            let update =
                format!("UPDATE jobs SET failure_cause = '{}' WHERE id = {id}", cause.as_str());
            match client.execute(&update, &[]).await {
                Ok(updated) => {
                    assert_eq!(updated, 1);
                    kept.push(cause);
                },
                Err(error) => assert_eq!(
                    error.as_db_error().and_then(tokio_postgres::error::DbError::constraint),
                    Some("jobs_failure_cause_state")
                ),
            }
        }
        let expected = match (state.as_str(), on_the_network) {
            ("failed", false) => database::types::FailureCause::ALL,
            ("timed_out", false) => &[database::types::FailureCause::Timeout],
            ("worker_lost", false) => &[database::types::FailureCause::Infrastructure],
            ("worker_lost", true) => &[database::types::FailureCause::Network],
            ("cancelled", false) => &[database::types::FailureCause::Dependency],
            other => panic!("unexpected job: {other:?}"),
        };
        assert_eq!(kept, expected, "{state}");
    }
}

#[tokio::test]
async fn the_migration_and_the_sweep_give_old_jobs_the_causes_that_new_ones_get() {
    let setup = Setup::new().await;
    let project_id = setup.project("elo", 42_001, None).await;
    let mut run_ids = Vec::new();
    for ending in endings() {
        run_ids.push(setup.end(project_id, &ending).await);
    }
    let cancelled =
        setup.run(project_id, vec![job("build", &[], 1), job("publish", &["build"], 1)]);
    let cancelled = cancelled.await.run.id;
    let reason = database::types::RunCancelReason::UserRequested;
    let _ = features::ci_runs::cancel_run(&setup.pool, cancelled, reason).await.unwrap();
    run_ids.push(cancelled);
    let mut before = Vec::new();
    for run_id in &run_ids {
        before.push(setup.causes(*run_id).await);
    }

    let setup = setup.migrate_again().await;
    let swept = features::failures::sweep(&setup.pool).await.unwrap();
    assert_eq!(swept, features::failures::Swept { read: 4, unknown: 2 });
    for (run_id, before) in run_ids.iter().zip(&before) {
        assert_eq!(setup.causes(*run_id).await, *before);
    }
}

#[tokio::test]
async fn a_job_that_loses_its_last_lease_failed_on_the_infrastructure() {
    let mut setup = Setup::new().await;
    let project_id = setup.project("elo", 42_001, None).await;
    let run = setup.run(project_id, vec![job("build", &[], 1)]).await;
    for lost in 0..=database::types::ci::LOST_LEASE_REQUEUES_MAX {
        setup.worker_id = pair_worker(&setup.pool, &format!("worker-{lost}")).await;
        let leased = setup.start().await;
        setup.log(&leased, COMPILE_FAILED).await;
        setup.advance(LEASE_TTL * 2);
        let reaped = features::ci_runs::reap_stale(&setup.pool).await.unwrap();
        assert_eq!(reaped.expired_leases, 1);
        let cause = (lost == database::types::ci::LOST_LEASE_REQUEUES_MAX)
            .then_some(database::types::FailureCause::Infrastructure);
        assert_eq!(
            setup.causes(run.run.id).await,
            Causes {
                run: cause,
                jobs: std::collections::BTreeMap::from([("build".to_owned(), (cause, None))]),
            }
        );
    }
}

#[tokio::test]
async fn a_rerun_forgets_the_cause_and_reads_only_its_own_log() {
    let setup = Setup::new().await;
    let project_id = setup.project("elo", 42_001, None).await;
    let run =
        setup.run(project_id, vec![job("build", &[], 3), job("publish", &["build"], 3)]).await;
    let nothing = Causes {
        run: None,
        jobs: std::collections::BTreeMap::from([
            ("build".to_owned(), (None, None)),
            ("publish".to_owned(), (None, None)),
        ]),
    };

    let first = setup.start().await;
    setup.log(&first, COMPILE_FAILED).await;
    assert!(setup.complete(&first, &failed(None)).await);
    assert_eq!(setup.causes(run.run.id).await.run, Some(database::types::FailureCause::Code));

    setup.advance(std::time::Duration::from_mins(1));
    let rerun = features::ci_runs::rerun_job(&setup.pool, first.job.id).await.unwrap();
    assert!(matches!(rerun, database::queries::ci_runs::RerunJobOutcome::Requeued { .. }));
    assert_eq!(setup.causes(run.run.id).await, nothing);

    let second = setup.start().await;
    assert_eq!(second.job.id, first.job.id);
    assert!(setup.complete(&second, &failed(None)).await);
    let read = setup.causes(run.run.id).await;
    assert_eq!(read.jobs["build"], (Some(database::types::FailureCause::Unknown), None));
    assert_eq!(read.run, Some(database::types::FailureCause::Unknown));

    setup.advance(std::time::Duration::from_mins(1));
    let rerun = features::ci_runs::rerun_job(&setup.pool, first.job.id).await.unwrap();
    assert!(matches!(rerun, database::queries::ci_runs::RerunJobOutcome::Requeued { .. }));
    for _ in 0..2 {
        let leased = setup.start().await;
        setup.log(&leased, COMPILE_FAILED).await;
        let succeeded =
            database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None };
        assert!(setup.complete(&leased, &succeeded).await);
    }
    assert_eq!(setup.causes(run.run.id).await, nothing);
}

#[tokio::test]
async fn a_job_whose_log_shows_a_network_failure_runs_again_and_keeps_the_line() {
    let setup = Setup::new().await;
    let project_id = setup.project("elo", 42_001, None).await;
    let run = setup.run(project_id, vec![job("build", &[], 1)]).await;
    let first = setup.start().await;
    setup.log(&first, DOWNLOAD_FAILED).await;
    assert!(!setup.complete(&first, &failed(None)).await);
    setup.advance(RETRY_WAIT_MAX);
    let second = setup.start().await;
    assert_eq!(second.job.id, first.job.id);
    let succeeded = database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None };
    assert!(setup.complete(&second, &succeeded).await);

    let run_id = run.run.id;
    let run = setup
        .pool
        .read(async move |connection| database::queries::ci_runs::get_run(connection, run_id).await)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(run.run.lifecycle.state(), database::types::RunState::Succeeded);
    let [attempt] = run.earlier_attempts[&first.job.id].as_slice() else {
        panic!("expected one earlier attempt, got {:?}", run.earlier_attempts);
    };
    assert_eq!(attempt.kind, database::types::RetryKind::Automatic);
    assert_eq!(attempt.cause, database::types::FailureCause::Network);
    assert_eq!(attempt.line.as_deref(), Some(DOWNLOAD_FAILED));
}

#[tokio::test]
async fn the_sweep_reads_each_old_failure_once_for_each_version_of_the_patterns() {
    let setup = Setup::new().await;
    let project_id = setup.project("elo", 42_001, None).await;
    let now = setup.now();
    let push = database::queries::performance::SeedTrigger::Push { base_sha: None };
    let seed = |at, summary| Seed { project_id, at, trigger: push.clone(), summary };
    let mut runs: Vec<Seed> = (0..70)
        .map(|index| seed(now - time::Duration::hours(1 + index), Some(DOWNLOAD_FAILED)))
        .collect();
    runs.push(seed(now - time::Duration::days(80), Some("something old went wrong")));
    runs.push(seed(now - time::Duration::days(91), Some(DOWNLOAD_FAILED)));
    runs.push(seed(now - time::Duration::hours(1), None));
    let ids = setup.seed(runs).await;

    let swept = features::failures::sweep(&setup.pool).await.unwrap();
    assert_eq!(swept, features::failures::Swept { read: 71, unknown: 1 });
    let again = features::failures::sweep(&setup.pool).await.unwrap();
    assert_eq!(again, features::failures::Swept { read: 0, unknown: 0 });

    let next = (features::failures::PATTERNS_VERSION + 1).try_into().unwrap();
    let limit = std::num::NonZeroU16::new(1).unwrap();
    let since = now - time::Duration::days(1);
    let newest = setup
        .pool
        .read(async move |connection| {
            database::queries::failures::list_unread(connection, next, since, limit).await
        })
        .await
        .unwrap();
    assert_eq!(newest.iter().map(|failure| failure.id).collect::<Vec<_>>(), [ids[0]]);

    let reading = database::queries::failures::Reading {
        cause: database::types::FailureCause::Deploy,
        line: None,
        patterns: next,
    };
    let mut rerun_since = newest[0].clone();
    rerun_since.finished_at -= time::Duration::seconds(1);
    let current = newest[0].clone();
    let recorded = setup
        .pool
        .write(async move |connection| {
            let mut recorded = Vec::new();
            for failure in [&rerun_since, &current] {
                recorded.push(
                    database::queries::failures::record_reading(connection, failure, &reading)
                        .await?,
                );
            }
            Ok::<_, database::Error>(recorded)
        })
        .await
        .unwrap();
    assert_eq!(recorded, [false, true]);
}

#[tokio::test]
async fn the_trend_counts_failed_runs_by_day_project_and_branch() {
    let setup = Setup::new().await;
    let elo = setup.project("elo", 42_001, None).await;
    let lune = setup.project("lune", 42_002, Some("trunk")).await;
    let now = setup.now();
    let today = now.date();
    let yesterday = today.previous_day().unwrap();
    let push = database::queries::performance::SeedTrigger::Push { base_sha: None };
    let pull_request = database::queries::performance::SeedTrigger::PullRequest {
        base_sha: "b".repeat(40).parse().unwrap(),
    };
    let late_yesterday = today.midnight().assume_utc() - time::Duration::minutes(5);
    let seed = |project_id, at, trigger: &database::queries::performance::SeedTrigger, summary| {
        Seed { project_id, at, trigger: trigger.clone(), summary }
    };
    let at = now - time::Duration::hours(1);
    setup
        .seed(vec![
            seed(elo, at, &push, None),
            seed(elo, at, &push, Some(DOWNLOAD_FAILED)),
            seed(elo, at, &pull_request, Some(COMPILE_FAILED)),
            seed(elo, late_yesterday, &pull_request, Some(DOWNLOAD_FAILED)),
            seed(lune, late_yesterday, &push, Some(COMPILE_FAILED)),
            seed(lune, now - time::Duration::days(14), &push, Some(COMPILE_FAILED)),
        ])
        .await;
    setup.run(elo, vec![job("queued", &[], 1)]).await;

    let window = features::performance::PerformanceWindowDays::try_new(14).unwrap();
    let trend = async |project_id, which| match features::failures::trend(
        &setup.pool,
        project_id,
        which,
        window,
    )
    .await
    .unwrap()
    {
        features::failures::TrendOutcome::Found(days) => {
            assert_eq!(days.len(), 14);
            assert_eq!(days[13].date, today);
            assert!(
                days.is_sorted_by(|earlier, later| { earlier.date.next_day() == Some(later.date) })
            );
            assert!(days[..12].iter().all(|day| day.finished_runs == 0));
            days[12..].to_vec()
        },
        features::failures::TrendOutcome::ProjectNotFound => panic!("expected a trend"),
    };
    let day = |date, finished_runs, failed_runs: &[(database::types::FailureCause, u64)]| {
        features::failures::TrendDay {
            date,
            finished_runs,
            failed_runs: failed_runs.iter().copied().collect(),
        }
    };
    let code = database::types::FailureCause::Code;
    let network = database::types::FailureCause::Network;
    let unknown = database::types::FailureCause::Unknown;
    let all = database::queries::failures::TrendRuns::All;

    assert_eq!(
        trend(None, all).await,
        [day(yesterday, 2, &[(unknown, 2)]), day(today, 3, &[(unknown, 2)])]
    );
    let swept = features::failures::sweep(&setup.pool).await.unwrap();
    assert_eq!(swept.unknown, 0);
    assert_eq!(
        trend(None, all).await,
        [day(yesterday, 2, &[(network, 1), (code, 1)]), day(today, 3, &[(network, 1), (code, 1)]),]
    );
    assert_eq!(
        trend(Some(elo), database::queries::failures::TrendRuns::DefaultBranch).await,
        [day(yesterday, 0, &[]), day(today, 2, &[(network, 1)])]
    );
    assert_eq!(
        trend(None, database::queries::failures::TrendRuns::DefaultBranch).await,
        [day(yesterday, 0, &[]), day(today, 2, &[(network, 1)])]
    );
    assert_eq!(
        trend(None, database::queries::failures::TrendRuns::PullRequests).await,
        [day(yesterday, 1, &[(network, 1)]), day(today, 1, &[(code, 1)])]
    );

    let missing =
        features::failures::trend(&setup.pool, Some(999_999.try_into().unwrap()), all, window)
            .await
            .unwrap();
    assert_eq!(missing, features::failures::TrendOutcome::ProjectNotFound);
    drop(setup.test_database);
}
