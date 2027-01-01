#![expect(
    clippy::disallowed_types,
    reason = "integration tests construct Database with a test clock"
)]

use opentelemetry::trace::TracerProvider as _;
use tracing_subscriber::layer::SubscriberExt as _;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const GIB: u32 = 1_024;

struct Fleet {
    test_database: database::testing::TestDatabase,
    pool: database::Pool,
    _close: database_runtime::Closer,
    clock: std::sync::Arc<std::sync::Mutex<time::OffsetDateTime>>,
    project: database::types::ProjectId,
}

#[derive(Clone, Copy)]
struct Free {
    memory_mib: u32,
    cores: u32,
    owner_active: bool,
}

const fn free(memory_gib: u32, cores: u32) -> Free {
    Free { memory_mib: memory_gib * GIB, cores, owner_active: false }
}

fn build(name: &str) -> Result<database::queries::ci_runs::NewJobSpec, Box<dyn std::error::Error>> {
    job(name, database::types::JobKind::NixBuild, vec!["nix".to_owned()])
}

fn job(
    name: &str,
    kind: database::types::JobKind,
    labels: Vec<String>,
) -> Result<database::queries::ci_runs::NewJobSpec, Box<dyn std::error::Error>> {
    let name = database::types::JobName::try_from(name)?;
    let depends_on = database::types::ci::JobDependencies::parse(Vec::new(), &name)?;
    Ok(database::queries::ci_runs::NewJobSpec {
        name,
        kind,
        depends_on,
        required_arch: database::types::WorkerArch::X86_64,
        required_labels: database::types::ci::Labels::parse(labels)?,
        spec_json: database::types::ci::JobSpecJson::try_new(serde_json::json!({}))?,
        max_attempts: database::types::ci::MaxAttempts::try_new(1)?,
        matrix: None,
        reuse_key: None,
    })
}

fn commit(seed: u32) -> Result<database::types::Commit, Box<dyn std::error::Error>> {
    Ok(format!("{seed:040x}").parse()?)
}

impl Fleet {
    async fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let test_database = database::testing::test_database().await;
        let start = time::OffsetDateTime::from_unix_timestamp(1_797_076_800)?;
        let clock = std::sync::Arc::new(std::sync::Mutex::new(start));
        let shared = std::sync::Arc::clone(&clock);
        let (database, close) = database_runtime::Database::build_with_clock(
            test_database.database_url(),
            database_runtime::PoolOptions::new(
                "test",
                std::num::NonZeroU16::new(4).ok_or("four connections")?,
                database::WaitTimeout::new(std::time::Duration::from_secs(10))
                    .ok_or("ten seconds")?,
            ),
            std::sync::Arc::new(move || {
                *shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
            }),
            database::Budgeting::WhenScoped,
        );
        let pool = database.pool();
        let authors = database::types::ci::TrustedAuthors::parse(vec!["owner".to_owned()])?;
        let input = database::queries::ci_projects::UpsertProjectInput {
            slug: database::types::ProjectSlug::try_from("garimpo")?,
            github_owner: database::types::GithubLogin::try_from("owner")?,
            github_repo: database::types::GithubRepoName::try_from("garimpo")?,
            github_repo_id: database::types::PositiveBigint::try_from(42)?,
            installation_id: database::types::PositiveBigint::try_from(99)?,
            create_only: false,
            default_branch: None,
            visibility: database::types::ProjectVisibility::Private,
            mode: None,
            trust_policy: database::types::ci::TrustPolicy::trusted_only(authors),
            default_labels: database::types::ci::Labels::empty(),
            config_override_toml: None,
            cache_name: None,
            enabled: true,
        };
        let outcome = pool
            .write(async |connection| {
                database::queries::ci_projects::upsert_project(connection, &input).await
            })
            .await?;
        let database::queries::ci_projects::UpsertProjectOutcome::Upserted(project) = outcome
        else {
            return Err(format!("expected upserted project, got {outcome:?}").into());
        };
        Ok(Self { test_database, pool, _close: close, clock, project: project.id })
    }

    fn advance(&self, seconds: u64) {
        let mut now = self.clock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *now += std::time::Duration::from_secs(seconds);
    }

    async fn pair(
        &self,
        name: &str,
        code_rule: &database::types::ci::CodeRule,
    ) -> Result<database::types::WorkerId, Box<dyn std::error::Error>> {
        let digest = |kind: &str| {
            database::types::ci::CiTokenDigest::from_token_bytes(
                format!("{kind}-{name}").as_bytes(),
            )
        };
        let ttl = database::queries::ci_workers::PairingTokenTtl::try_new(
            std::time::Duration::from_mins(10),
        )?;
        let pairing_digest = digest("pair");
        self.pool
            .write(async |connection| {
                database::queries::ci_workers::create_pairing_token(
                    connection,
                    &pairing_digest,
                    &database::types::ci::Labels::empty(),
                    code_rule,
                    None,
                    ttl,
                )
                .await
            })
            .await?;
        let input = database::queries::ci_workers::PairWorkerInput {
            pairing_token_digest: digest("pair"),
            worker_token_digest: digest("bearer"),
            name: database::types::WorkerName::try_from(name)?,
            target: database::types::ci::WorkerTarget::X86_64Linux,
            hardware: hardware()?,
            capabilities: capabilities(),
            labels: database::types::ci::Labels::parse(vec!["nix".to_owned(), name.to_owned()])?,
            max_concurrency: database::types::ci::MaxConcurrency::try_new(4)?,
            accepting_work: true,
            budget: None,
            supports_budget_leasing: true,
        };
        let paired = self
            .pool
            .write(async |connection| {
                database::queries::ci_workers::pair_worker(connection, &input).await
            })
            .await?;
        let database::queries::ci_workers::PairWorkerOutcome::Paired(worker) = paired else {
            return Err(format!("expected paired worker, got {paired:?}").into());
        };
        assert_eq!(*worker.code_rule, *code_rule);
        Ok(worker.id)
    }

    async fn pair_any(
        &self,
        name: &str,
    ) -> Result<database::types::WorkerId, Box<dyn std::error::Error>> {
        self.pair(name, &database::types::ci::CodeRule::AnyRun).await
    }

    async fn update(
        &self,
        worker: database::types::WorkerId,
        patch: database::queries::ci_workers::WorkerUpdate,
    ) -> TestResult {
        let outcome = self
            .pool
            .write(async |connection| {
                database::queries::ci_workers::update_worker(connection, worker, &patch).await
            })
            .await?;
        assert!(matches!(outcome, database::queries::ci_workers::UpdateWorkerOutcome::Updated(_)));
        Ok(())
    }

    async fn make_fallback(&self, worker: database::types::WorkerId) -> TestResult {
        self.update(
            worker,
            database::queries::ci_workers::WorkerUpdate {
                fallback: Some(true),
                ..Default::default()
            },
        )
        .await
    }

    async fn set_budget(
        &self,
        worker: database::types::WorkerId,
        cores: u32,
        memory_gib: u32,
    ) -> TestResult {
        let budget = database::queries::ci_workers::WorkerBudget::try_from_raw(
            cores * 1_000,
            memory_gib * GIB,
            Some(8),
            Some(256),
        )?;
        self.update(
            worker,
            database::queries::ci_workers::WorkerUpdate {
                scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::SetBudget {
                    budget,
                    enable: Some(true),
                },
                ..Default::default()
            },
        )
        .await
    }

    async fn heartbeat(&self, worker: database::types::WorkerId, free: Option<Free>) -> TestResult {
        let report = database::queries::ci_workers::WorkerBudgetReport::Supported { limit: None };
        self.heartbeat_with(worker, free, report).await
    }

    async fn heartbeat_for_owner(
        &self,
        worker: database::types::WorkerId,
        free: Free,
        applies: database::types::WorkerOwnerBudget,
        (cores, memory_gib): (u32, u32),
    ) -> TestResult {
        let budget = database::queries::ci_workers::WorkerBudget::try_from_raw(
            cores * 1_000,
            memory_gib * GIB,
            Some(8),
            Some(256),
        )?;
        let report = database::queries::ci_workers::WorkerBudgetReport::SetByOwner(
            database::queries::ci_workers::OwnerBudget { applies, budget },
        );
        self.heartbeat_with(worker, Some(free), report).await
    }

    async fn heartbeat_with(
        &self,
        worker: database::types::WorkerId,
        free: Option<Free>,
        report: database::queries::ci_workers::WorkerBudgetReport,
    ) -> TestResult {
        let daemon = database::queries::ci_workers::NixDaemonMemoryReport::Unlimited;
        self.heartbeat_from(worker, free, report, daemon).await?;
        Ok(())
    }

    async fn heartbeat_beside_daemon(
        &self,
        worker: database::types::WorkerId,
        free: Free,
        daemon: database::queries::ci_workers::NixDaemonMemoryReport,
    ) -> Result<database::queries::ci_workers::Worker, Box<dyn std::error::Error>> {
        let report = database::queries::ci_workers::WorkerBudgetReport::Supported { limit: None };
        self.heartbeat_from(worker, Some(free), report, daemon).await
    }

    async fn heartbeat_from(
        &self,
        worker: database::types::WorkerId,
        free: Option<Free>,
        report: database::queries::ci_workers::WorkerBudgetReport,
        daemon: database::queries::ci_workers::NixDaemonMemoryReport,
    ) -> Result<database::queries::ci_workers::Worker, Box<dyn std::error::Error>> {
        let headroom = free
            .map(|free| {
                database::queries::ci_workers::WorkerHeadroom::try_from_raw(
                    Some(free.cores * 1_000),
                    Some(free.memory_mib),
                    None,
                    None,
                    Some(free.owner_active),
                )
            })
            .transpose()?
            .flatten();
        let hardware = hardware()?;
        let outcome = self
            .pool
            .write(async |connection| {
                database::queries::ci_workers::heartbeat_with_gate_and_budget(
                    connection,
                    worker,
                    hardware,
                    capabilities(),
                    true,
                    None,
                    None,
                    headroom.as_ref(),
                    report,
                    daemon,
                    None,
                )
                .await
            })
            .await?;
        let database::queries::ci_workers::HeartbeatOutcome::Recorded(worker) = outcome else {
            return Err(format!("expected a recorded heartbeat, got {outcome:?}").into());
        };
        Ok(worker)
    }

    async fn shed(
        &self,
        worker: database::types::WorkerId,
    ) -> Result<i16, Box<dyn std::error::Error>> {
        self.shed_for(worker, database::types::WorkerGateKind::Memory, None).await
    }

    async fn shed_for(
        &self,
        worker: database::types::WorkerId,
        kind: database::types::WorkerGateKind,
        disk_free_mib: Option<i64>,
    ) -> Result<i16, Box<dyn std::error::Error>> {
        let leased = self
            .ask_lane(worker, database::queries::ci_runs::LeaseRequestLane::Build)
            .await?
            .ok_or("the worker takes the job before it sheds it")?;
        let gate = database::queries::ci_runs::GateReleaseInput::try_new(
            database::queries::ci_runs::GateStop::Shed,
            kind,
            database::types::ci::GateReason::parse("low memory")?,
            disk_free_mib.map(database::types::NonNegativeBigint::try_from).transpose()?,
        )?;
        let lease = leased.lease_id;
        let outcome = self
            .pool
            .write(async |connection| {
                database::queries::ci_runs::release_lease_with_gate(
                    connection,
                    worker,
                    leased.job.id,
                    lease,
                    database::queries::ci_runs::ReleaseLeaseMode::ConsumeAttempt,
                    Some(&gate),
                )
                .await
            })
            .await?;
        let database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { job, .. } = outcome else {
            return Err(format!("expected a requeued job, got {outcome:?}").into());
        };
        Ok(job.max_attempts.get() - *job.attempt)
    }

    async fn pushed_by(&self, seed: u32, pusher: database::types::CommitPusher) -> TestResult {
        let sha = commit(seed)?;
        self.pool
            .write(async |connection| {
                database::queries::ci_runs::record_commit_push(
                    connection,
                    self.project,
                    &sha,
                    pusher,
                )
                .await
            })
            .await?;
        Ok(())
    }

    async fn run(
        &self,
        seed: u32,
        jobs: Vec<database::queries::ci_runs::NewJobSpec>,
    ) -> Result<database::types::RunId, Box<dyn std::error::Error>> {
        let input = database::queries::ci_runs::CreateRunInput {
            project_id: self.project,
            trigger: database::queries::ci_runs::RunTrigger::Manual {
                base_sha: None,
                inputs: database::types::ci::RunInputs::empty(),
            },
            ref_name: database::types::GitRefName::try_from(format!("refs/heads/run-{seed}"))?,
            head_sha: commit(seed)?,
            actor: database::types::GithubActor::try_from("owner")?,
            jobs,
        };
        let created = self
            .pool
            .write(async |connection| {
                database::queries::ci_runs::create_run(connection, &input).await
            })
            .await?;
        let database::queries::ci_runs::CreateRunOutcome::Created(run) = created else {
            return Err(format!("expected Created, got {created:?}").into());
        };
        Ok(run.run.id)
    }

    async fn hold_bot_pull_requests(&self) -> TestResult {
        let (client, connection) =
            tokio_postgres::connect(self.test_database.url(), tokio_postgres::NoTls).await?;
        drop(tokio::spawn(connection));
        let updated =
            client.execute("UPDATE projects SET hold_bot_pull_requests = TRUE", &[]).await?;
        assert_eq!(updated, 1);
        Ok(())
    }

    async fn held_run(
        &self,
        seed: u32,
        jobs: Vec<database::queries::ci_runs::NewJobSpec>,
    ) -> Result<database::types::RunId, Box<dyn std::error::Error>> {
        let input = database::queries::ci_runs::CreateRunInput {
            project_id: self.project,
            trigger: database::queries::ci_runs::RunTrigger::PullRequest {
                sender_is_bot: Some(true),
                pr_number: database::types::PositiveInteger::try_from(i32::try_from(seed)?)?,
                base_sha: commit(0)?,
            },
            ref_name: database::types::GitRefName::try_from(format!("refs/pull/{seed}/head"))?,
            head_sha: commit(seed)?,
            actor: database::types::GithubActor::try_from("example-bot[bot]")?,
            jobs,
        };
        let created = self
            .pool
            .write(async |connection| {
                database::queries::ci_runs::create_webhook_run(connection, &input).await
            })
            .await?;
        let database::queries::ci_runs::CreateWebhookRunOutcome::Created(run) = created else {
            return Err(format!("expected Created, got {created:?}").into());
        };
        assert_eq!(run.run.lifecycle, database::queries::ci_runs::RunLifecycle::Held);
        Ok(run.run.id)
    }

    async fn start_held(
        &self,
        run: database::types::RunId,
        start: database::queries::ci_runs::HeldRunStart,
    ) -> TestResult {
        let released = self
            .pool
            .write(async |connection| {
                database::queries::ci_runs::release_held_run(connection, run, start).await
            })
            .await?;
        assert!(released.is_some());
        Ok(())
    }

    async fn ask_lane(
        &self,
        worker: database::types::WorkerId,
        lane: database::queries::ci_runs::LeaseRequestLane,
    ) -> Result<Option<Box<database::queries::ci_runs::LeasedJob>>, Box<dyn std::error::Error>>
    {
        let ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))?;
        let outcome = self
            .pool
            .write(async |connection| {
                database::queries::ci_runs::lease_next_job_in_lane(connection, worker, ttl, lane)
                    .await
            })
            .await?;
        Ok(match outcome {
            database::queries::ci_runs::LeaseJobOutcome::Leased(leased) => Some(leased),
            database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob
            | database::queries::ci_runs::LeaseJobOutcome::AtCapacity
            | database::queries::ci_runs::LeaseJobOutcome::WorkerNotEligible => None,
        })
    }

    async fn ask(
        &self,
        worker: database::types::WorkerId,
    ) -> Result<Option<(String, String)>, Box<dyn std::error::Error>> {
        let leased =
            self.ask_lane(worker, database::queries::ci_runs::LeaseRequestLane::Build).await?;
        Ok(leased.map(|leased| {
            let placement = leased.job.placement.as_deref().unwrap_or_default().to_owned();
            (leased.job.name.as_str().to_owned(), placement)
        }))
    }

    async fn reserve(
        &self,
        worker: database::types::WorkerId,
        job: &str,
        skips: i16,
    ) -> TestResult {
        let (client, connection) =
            tokio_postgres::connect(self.test_database.url(), tokio_postgres::NoTls).await?;
        drop(tokio::spawn(connection));
        let reserved = client
            .execute(
                "UPDATE workers
                    SET budget_reserved_job_id =
                          (SELECT id FROM jobs WHERE name = $2::text AND state = 'queued'),
                        budget_reserved_skips = $3::smallint
                  WHERE id = $1",
                &[&*worker, &job, &skips],
            )
            .await?;
        assert_eq!(reserved, 1);
        Ok(())
    }

    async fn reservation(
        &self,
        worker: database::types::WorkerId,
    ) -> Result<Option<(String, i16)>, Box<dyn std::error::Error>> {
        let (client, connection) =
            tokio_postgres::connect(self.test_database.url(), tokio_postgres::NoTls).await?;
        drop(tokio::spawn(connection));
        let row = client
            .query_opt(
                "SELECT jobs.name::text, workers.budget_reserved_skips::smallint
                   FROM workers JOIN jobs ON jobs.id = workers.budget_reserved_job_id
                  WHERE workers.id = $1",
                &[&*worker],
            )
            .await?;
        Ok(row.map(|row| (row.get(0), row.get(1))))
    }

    async fn set_cores(&self, worker: database::types::WorkerId, cores: i32) -> TestResult {
        let (client, connection) =
            tokio_postgres::connect(self.test_database.url(), tokio_postgres::NoTls).await?;
        drop(tokio::spawn(connection));
        let updated = client
            .execute(
                "UPDATE workers SET cpu_cores = $2::integer WHERE id = $1",
                &[&*worker, &cores],
            )
            .await?;
        assert_eq!(updated, 1);
        Ok(())
    }

    async fn reserved_cores(
        &self,
        worker: database::types::WorkerId,
    ) -> Result<Vec<(String, Option<i32>)>, Box<dyn std::error::Error>> {
        let (client, connection) =
            tokio_postgres::connect(self.test_database.url(), tokio_postgres::NoTls).await?;
        drop(tokio::spawn(connection));
        let rows = client
            .query(
                "SELECT name::text, reserved_cores_millicores::integer
                   FROM jobs
                  WHERE worker_id = $1 AND state IN ('leased', 'running', 'stopping')
                  ORDER BY id",
                &[&*worker],
            )
            .await?;
        Ok(rows.iter().map(|row| (row.get(0), row.get(1))).collect())
    }

    async fn cancel(&self, run: database::types::RunId) -> TestResult {
        let outcome = self
            .pool
            .write(async |connection| {
                database::queries::ci_runs::cancel_run(
                    connection,
                    run,
                    database::types::RunCancelReason::UserRequested,
                )
                .await
            })
            .await?;
        assert!(matches!(outcome, database::queries::ci_runs::CancelRunOutcome::Cancelled(_)));
        Ok(())
    }

    async fn rerun(&self, run: database::types::RunId) -> TestResult {
        let mode = database::queries::ci_runs::RerunRunMode::All;
        let outcome = self
            .pool
            .write(async |connection| {
                database::queries::ci_runs::rerun_run(connection, run, mode).await
            })
            .await?;
        assert!(matches!(outcome, database::queries::ci_runs::RerunRunOutcome::Requeued(_)));
        Ok(())
    }

    async fn waits(
        &self,
        run: database::types::RunId,
    ) -> Result<Vec<Option<String>>, Box<dyn std::error::Error>> {
        let found = self
            .pool
            .read(async |connection| database::queries::ci_runs::get_run(connection, run).await)
            .await?
            .ok_or("run not found")?;
        Ok(found.jobs.iter().map(|job| found.wait_reasons.get(&job.id).cloned()).collect())
    }

    async fn succeeded_on(
        &self,
        worker: database::types::WorkerId,
        seed: u32,
        name: &str,
        size: (u32, u32),
    ) -> TestResult {
        self.succeeded_after(worker, seed, name, size, 1).await
    }

    async fn succeeded_after(
        &self,
        worker: database::types::WorkerId,
        seed: u32,
        name: &str,
        size: (u32, u32),
        seconds: u64,
    ) -> TestResult {
        self.succeeded_with(worker, seed, build(name)?, size, seconds).await
    }

    async fn succeeded_with(
        &self,
        worker: database::types::WorkerId,
        seed: u32,
        job: database::queries::ci_runs::NewJobSpec,
        size: (u32, u32),
        seconds: u64,
    ) -> TestResult {
        let run = self.run(seed, vec![job]).await?;
        let found = self
            .pool
            .read(async |connection| database::queries::ci_runs::get_run(connection, run).await)
            .await?
            .ok_or("run not found")?;
        let job = &found.jobs[0];
        let usage = database::queries::job_resources::JobResourceUsage::try_from_raw(
            Some(size.0 * GIB),
            None,
            Some(size.1 * 1_000),
            Some(seconds * 1_000),
        )?;
        let attempt = database::types::PositiveSmallint::try_from(1)?;
        self.pool
            .write(async |connection| {
                let recorded_at = connection.now().get();
                database::queries::job_resources::record_job_attempt_resources(
                    connection,
                    &database::queries::job_resources::RecordJobAttemptResourcesInput {
                        job_id: job.id,
                        attempt,
                        project_id: self.project,
                        job_name: &job.name,
                        required_arch: job.required_arch,
                        job_kind: job.kind,
                        worker_id: worker,
                        outcome:
                            database::queries::job_resources::RecordableAttemptOutcome::Succeeded,
                        is_default_branch: true,
                        from_cache: false,
                        usage,
                        recorded_at,
                    },
                )
                .await
            })
            .await?;
        self.cancel(run).await
    }

    async fn measured(
        &self,
        worker: database::types::WorkerId,
        seed: u32,
        name: &str,
        sample: Sample,
    ) -> TestResult {
        let run = self.run(seed, vec![build(name)?]).await?;
        let job_id = self.first_job_id(run).await?;
        let job_name = database::types::JobName::try_from(name)?;
        let usage = database::queries::job_resources::JobResourceUsage::try_from_raw(
            Some(sample.memory_mib),
            Some(sample.cpu_seconds * 1_000),
            Some(sample.cores_millicores),
            None,
        )?;
        let attempt = database::types::PositiveSmallint::try_from(1)?;
        self.pool
            .write(async |connection| {
                let recorded_at = connection.now().get();
                database::queries::job_resources::record_job_attempt_resources(
                    connection,
                    &database::queries::job_resources::RecordJobAttemptResourcesInput {
                        job_id,
                        attempt,
                        project_id: self.project,
                        job_name: &job_name,
                        required_arch: database::types::WorkerArch::X86_64,
                        job_kind: database::types::JobKind::NixBuild,
                        worker_id: worker,
                        outcome:
                            database::queries::job_resources::RecordableAttemptOutcome::Succeeded,
                        is_default_branch: sample.is_default_branch,
                        from_cache: false,
                        usage,
                        recorded_at,
                    },
                )
                .await
            })
            .await?;
        self.advance(1);
        self.cancel(run).await
    }

    async fn expected_size(&self, name: &str) -> Result<(u32, u32), Box<dyn std::error::Error>> {
        let key = (database::types::JobName::try_from(name)?, database::types::WorkerArch::X86_64);
        let sizes = self
            .pool
            .read(async |connection| {
                database::queries::job_resources::load_expected_sizes(
                    connection,
                    self.project,
                    std::slice::from_ref(&key),
                )
                .await
            })
            .await?;
        Ok((sizes[&key].memory_mib(), sizes[&key].cores_millicores()))
    }

    async fn leased_mib(
        &self,
        worker: database::types::WorkerId,
    ) -> Result<u32, Box<dyn std::error::Error>> {
        let (client, connection) =
            tokio_postgres::connect(self.test_database.url(), tokio_postgres::NoTls).await?;
        drop(tokio::spawn(connection));
        let row = client
            .query_one(
                "SELECT count(*) FILTER (WHERE leased_expected_memory_mib IS NULL),
                        coalesce(sum(leased_expected_memory_mib::integer), 0)
                   FROM jobs
                  WHERE worker_id = $1 AND state IN ('leased', 'running', 'stopping')",
                &[&*worker],
            )
            .await?;
        assert_eq!(row.get::<_, i64>(0), 0, "each lease says how much memory it was given");
        Ok(u32::try_from(row.get::<_, i64>(1))?)
    }

    async fn finish(
        &self,
        worker: database::types::WorkerId,
        leased: &database::queries::ci_runs::LeasedJob,
    ) -> TestResult {
        let outcome = self
            .complete(
                worker,
                leased,
                database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
                None,
            )
            .await?;
        assert!(matches!(
            outcome,
            database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
        ));
        Ok(())
    }

    async fn complete(
        &self,
        worker: database::types::WorkerId,
        leased: &database::queries::ci_runs::LeasedJob,
        completion: database::queries::ci_runs::JobCompletion,
        resources: Option<database::queries::ci_runs::JobAttemptResourceReport>,
    ) -> Result<database::queries::ci_runs::CompleteJobOutcome, Box<dyn std::error::Error>> {
        let ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))?;
        let outcome = self
            .pool
            .write(async |connection| {
                let started = database::queries::ci_runs::renew_lease(
                    connection,
                    worker,
                    leased.job.id,
                    leased.lease_id,
                    ttl,
                    true,
                )
                .await?;
                assert!(matches!(
                    started,
                    database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }
                ));
                database::queries::ci_runs::complete_job_with_summary(
                    connection,
                    worker,
                    leased.job.id,
                    leased.lease_id,
                    &completion,
                    None,
                    None,
                    None,
                    resources.as_ref(),
                )
                .await
            })
            .await?;
        Ok(outcome)
    }

    async fn lose_leases(&self) -> TestResult {
        self.advance(61);
        let batch = std::num::NonZeroU16::new(8).ok_or("eight leases")?;
        self.pool
            .write(async |connection| {
                database::queries::ci_runs::expire_stale_leases_detailed(connection, batch).await
            })
            .await?;
        Ok(())
    }

    async fn homelab_2(
        &self,
        limit_mib: u32,
    ) -> Result<database::types::WorkerId, Box<dyn std::error::Error>> {
        let worker = self.pair_any("homelab-2").await?;
        self.make_fallback(worker).await?;
        self.update(
            worker,
            database::queries::ci_workers::WorkerUpdate {
                max_concurrency: Some(database::types::ci::MaxConcurrency::try_new(2)?),
                ..Default::default()
            },
        )
        .await?;
        self.heartbeat_beside_daemon(worker, free(10, 8), limited(limit_mib)?).await?;
        Ok(worker)
    }

    async fn first_job_id(
        &self,
        run: database::types::RunId,
    ) -> Result<database::types::JobId, Box<dyn std::error::Error>> {
        let found = self
            .pool
            .read(async |connection| database::queries::ci_runs::get_run(connection, run).await)
            .await?
            .ok_or("run not found")?;
        Ok(found.jobs[0].id)
    }
}

#[derive(Clone, Copy)]
struct Sample {
    memory_mib: u32,
    cores_millicores: u32,
    cpu_seconds: u64,
    is_default_branch: bool,
}

const fn on_main(memory_mib: u32, cpu_seconds: u64) -> Sample {
    Sample { memory_mib, cores_millicores: 1_000, cpu_seconds, is_default_branch: true }
}

const fn on_pull_request(memory_mib: u32, cpu_seconds: u64) -> Sample {
    Sample { is_default_branch: false, ..on_main(memory_mib, cpu_seconds) }
}

fn limited(
    limit_mib: u32,
) -> Result<database::queries::ci_workers::NixDaemonMemoryReport, Box<dyn std::error::Error>> {
    Ok(database::queries::ci_workers::NixDaemonMemoryReport::Limited(
        database::queries::ci_workers::NixDaemonMemoryLimit::try_from_mib(limit_mib)?,
    ))
}

const NIX_DAEMON_LIMIT_MIB: u32 = 10 * GIB;
const NIX_DAEMON_ROOM_MIB: u32 = 9 * GIB;

const SIZES_OF_A_RUN: [(&str, u32); 6] = [
    ("test", 10_292),
    ("server", 8_973),
    ("clippy", 7_644),
    ("quickstartFlags", 6_645),
    ("lint", 900),
    ("fmtRust", 300),
];

fn hardware() -> Result<database::queries::ci_workers::WorkerHardware, Box<dyn std::error::Error>> {
    Ok(database::queries::ci_workers::WorkerHardware {
        cpu_cores: database::types::PositiveInteger::try_from(32)?,
        memory_mib: database::types::PositiveInteger::try_from(65_536)?,
        disk_free_mib: database::types::NonNegativeBigint::try_from(200_000)?,
    })
}

fn capabilities() -> database::types::ci::WorkerCapabilities {
    database::types::ci::WorkerCapabilities::new(
        database::types::ci::NixCapability::Available { eval_jobs: true },
        true,
        false,
    )
    .with_fuzz(true)
}

#[tokio::test]
async fn the_emptier_worker_gets_the_job_even_when_the_fuller_one_asks_first() -> TestResult {
    let fleet = Fleet::new().await?;
    let full = fleet.pair_any("full").await?;
    let empty = fleet.pair_any("empty").await?;
    fleet.heartbeat(full, Some(free(8, 8))).await?;
    fleet.heartbeat(empty, Some(free(32, 16))).await?;
    let run = fleet.run(1, vec![build("test")?]).await?;

    assert_eq!(fleet.ask(full).await?, None);
    assert_eq!(fleet.waits(run).await?, [Some("offered to empty for up to 15 s".to_owned())]);
    let (name, placement) = fleet.ask(empty).await?.ok_or("the emptier worker gets the job")?;
    assert_eq!(name, "test");
    assert_eq!(placement, "best score: 7.0 job slots; next is full with 3.0 job slots");
    assert_eq!(fleet.waits(run).await?, [None]);
    Ok(())
}

#[tokio::test]
async fn work_that_a_better_worker_has_no_room_for_goes_to_the_worker_that_asks() -> TestResult {
    let fleet = Fleet::new().await?;
    let full = fleet.pair_any("full").await?;
    let empty = fleet.pair_any("empty").await?;
    fleet.heartbeat(full, Some(free(8, 8))).await?;
    fleet.heartbeat(empty, Some(free(12, 12))).await?;
    let names = ["a", "b", "c", "d"];
    fleet.run(1, names.iter().map(|name| build(name)).collect::<Result<_, _>>()?).await?;

    let (name, _) = fleet.ask(full).await?.ok_or("full must not sit idle")?;
    assert_eq!(name, "c", "empty is ahead by two jobs, and ties at the third");
    assert_eq!(fleet.ask(empty).await?.map(|(name, _)| name).as_deref(), Some("a"));
    assert_eq!(fleet.ask(empty).await?.map(|(name, _)| name).as_deref(), Some("b"));
    Ok(())
}

#[tokio::test]
async fn a_warm_store_wins_a_near_tie_and_loses_to_a_much_emptier_worker() -> TestResult {
    let fleet = Fleet::new().await?;
    let warm = fleet.pair_any("warm").await?;
    let cold = fleet.pair_any("cold").await?;
    fleet.succeeded_on(warm, 90, "test", (2, 2)).await?;

    fleet.heartbeat(warm, Some(free(18, 18))).await?;
    fleet.heartbeat(cold, Some(free(20, 20))).await?;
    fleet.run(1, vec![build("test")?]).await?;
    assert_eq!(fleet.ask(cold).await?, None);
    let (_, placement) = fleet.ask(warm).await?.ok_or("the warm store wins")?;
    assert_eq!(
        placement,
        "best score: 10.0 job slots, warm store; next is cold with 9.0 job slots"
    );

    fleet.heartbeat(cold, Some(free(60, 60))).await?;
    fleet.run(2, vec![build("test")?]).await?;
    assert_eq!(fleet.ask(warm).await?, None);
    assert!(fleet.ask(cold).await?.is_some());

    fleet.advance(24 * 60 * 60 + 1);
    fleet.heartbeat(warm, Some(free(18, 18))).await?;
    fleet.heartbeat(cold, Some(free(20, 20))).await?;
    fleet.run(3, vec![build("test")?]).await?;
    assert_eq!(fleet.ask(warm).await?, None, "a store is warm for a day");
    Ok(())
}

#[tokio::test]
async fn a_refused_commit_never_reaches_the_restricted_worker() -> TestResult {
    let fleet = Fleet::new().await?;
    let desktop = fleet.pair("desktop", &database::types::ci::CodeRule::PersonPushed).await?;
    let homelab = fleet.pair_any("homelab-2").await?;
    fleet
        .update(
            homelab,
            database::queries::ci_workers::WorkerUpdate {
                paused: Some(true),
                ..Default::default()
            },
        )
        .await?;
    fleet.pushed_by(1, database::types::CommitPusher::Bot).await?;
    fleet.pushed_by(1, database::types::CommitPusher::Person).await?;
    let by_bot = fleet.run(1, vec![build("bot")?]).await?;
    let unseen = fleet.run(2, vec![build("unseen")?]).await?;

    for _ in 0..5 {
        fleet.heartbeat(desktop, Some(free(60, 32))).await?;
        assert_eq!(fleet.ask(desktop).await?, None);
        for lane in [
            database::queries::ci_runs::LeaseRequestLane::Any,
            database::queries::ci_runs::LeaseRequestLane::CachedBuild,
            database::queries::ci_runs::LeaseRequestLane::NixEval,
        ] {
            assert_eq!(fleet.ask_lane(desktop, lane).await?, None);
        }
        fleet.advance(20 * 60);
    }
    assert_eq!(
        fleet.waits(by_bot).await?,
        [Some(
            "homelab-2 is paused by an operator; desktop does not accept this commit: \
             a bot pushed it"
                .to_owned()
        )]
    );
    assert_eq!(
        fleet.waits(unseen).await?,
        [Some(
            "homelab-2 is paused by an operator; desktop does not accept this commit: \
             garimpo did not see who pushed it"
                .to_owned()
        )]
    );

    fleet.pushed_by(3, database::types::CommitPusher::Person).await?;
    fleet.run(3, vec![build("person")?]).await?;
    fleet.heartbeat(desktop, Some(free(60, 32))).await?;
    let (name, _) = fleet.ask(desktop).await?.ok_or("a person's commit is accepted")?;
    assert_eq!(name, "person");
    Ok(())
}

#[tokio::test]
async fn a_person_who_starts_a_held_run_vouches_for_its_commit_in_that_run_only() -> TestResult {
    let fleet = Fleet::new().await?;
    let laptop = fleet.pair("laptop", &database::types::ci::CodeRule::PersonPushed).await?;
    fleet.hold_bot_pull_requests().await?;
    let refused = "laptop does not accept this commit: a bot pushed it";

    fleet.pushed_by(1, database::types::CommitPusher::Bot).await?;
    let by_webhook = fleet.held_run(1, vec![build("webhook")?]).await?;
    fleet.start_held(by_webhook, database::queries::ci_runs::HeldRunStart::ByWebhook).await?;
    assert_eq!(fleet.ask(laptop).await?, None);
    assert_eq!(fleet.waits(by_webhook).await?, [Some(refused.to_owned())]);

    fleet.pushed_by(2, database::types::CommitPusher::Bot).await?;
    let by_person = fleet.held_run(2, vec![build("person")?]).await?;
    assert_eq!(fleet.ask(laptop).await?, None, "a held run waits for a person");
    fleet.start_held(by_person, database::queries::ci_runs::HeldRunStart::ByPerson).await?;
    assert_eq!(
        fleet.waits(by_person).await?,
        [Some("waiting for next worker poll on laptop".to_owned())],
        "the laptop refuses the other queued job, so that one is not ahead of this one",
    );
    let (name, _) = fleet.ask(laptop).await?.ok_or("a vouched run reaches the laptop")?;
    assert_eq!(name, "person");

    let same_commit = fleet.run(2, vec![build("again")?]).await?;
    assert_eq!(fleet.ask(laptop).await?, None, "the commit is still the bot's in other runs");
    assert_eq!(fleet.waits(same_commit).await?, [Some(refused.to_owned())]);
    Ok(())
}

#[tokio::test]
async fn only_the_release_can_change_whether_a_person_vouched() -> TestResult {
    let fleet = Fleet::new().await?;
    fleet.hold_bot_pull_requests().await?;
    let by_webhook = fleet.held_run(1, vec![build("webhook")?]).await?;
    fleet.start_held(by_webhook, database::queries::ci_runs::HeldRunStart::ByWebhook).await?;
    let (client, connection) =
        tokio_postgres::connect(fleet.test_database.url(), tokio_postgres::NoTls).await?;
    drop(tokio::spawn(connection));
    let error = client
        .execute("UPDATE runs SET vouched_by_person = TRUE WHERE id = $1", &[&*by_webhook])
        .await
        .expect_err("a webhook release cannot be vouched for later");
    assert_eq!(error.as_db_error().and_then(|e| e.constraint()), Some("runs_check_vouch"));

    let by_person = fleet.held_run(2, vec![build("person")?]).await?;
    fleet.start_held(by_person, database::queries::ci_runs::HeldRunStart::ByPerson).await?;
    let error = client
        .execute("UPDATE runs SET vouched_by_person = NULL WHERE id = $1", &[&*by_person])
        .await
        .expect_err("the vouch stays with the run");
    assert_eq!(error.as_db_error().and_then(|e| e.constraint()), Some("runs_check_vouch"));
    let laptop = fleet.pair("laptop", &database::types::ci::CodeRule::PersonPushed).await?;
    assert_eq!(
        fleet.waits(by_person).await?,
        [Some("waiting for next worker poll on laptop".to_owned())],
        "the laptop refuses the other queued job, so that one is not ahead of this one",
    );
    let (name, _) = fleet.ask(laptop).await?.ok_or("a vouch covers an unknown pusher")?;
    assert_eq!(name, "person");
    Ok(())
}

#[tokio::test]
async fn a_vouched_run_does_not_widen_a_list_of_named_projects() -> TestResult {
    let fleet = Fleet::new().await?;
    let projects = database::types::ci::CodeProjects::parse(vec!["elo".to_owned()])?;
    let rule = database::types::ci::CodeRule::NamedProjects(projects);
    let picky = fleet.pair("picky", &rule).await?;
    fleet.hold_bot_pull_requests().await?;
    let run = fleet.held_run(1, vec![build("test")?]).await?;
    fleet.start_held(run, database::queries::ci_runs::HeldRunStart::ByPerson).await?;
    assert_eq!(fleet.ask(picky).await?, None);
    Ok(())
}

#[tokio::test]
async fn a_new_worker_accepts_nothing_until_the_operator_says_whose_code() -> TestResult {
    let fleet = Fleet::new().await?;
    let worker = fleet.pair("desktop", &database::types::ci::CodeRule::default()).await?;
    fleet.pushed_by(1, database::types::CommitPusher::Person).await?;
    let run = fleet.run(1, vec![build("test")?]).await?;
    assert_eq!(fleet.ask(worker).await?, None);
    assert_eq!(
        fleet.waits(run).await?,
        [Some("desktop does not accept this commit: it accepts nothing yet".to_owned())]
    );

    let only = |slug: &str| -> Result<_, Box<dyn std::error::Error>> {
        let projects = database::types::ci::CodeProjects::parse(vec![slug.to_owned()])?;
        Ok(database::queries::ci_workers::WorkerUpdate {
            code_rule: Some(database::types::ci::CodeRule::NamedProjects(projects)),
            ..Default::default()
        })
    };
    fleet.update(worker, only("elo")?).await?;
    assert_eq!(fleet.ask(worker).await?, None);
    fleet.update(worker, only("garimpo")?).await?;
    assert!(fleet.ask(worker).await?.is_some());
    Ok(())
}

#[tokio::test]
async fn a_job_is_not_starved_when_the_better_worker_never_asks() -> TestResult {
    let fleet = Fleet::new().await?;
    let full = fleet.pair_any("full").await?;
    let silent = fleet.pair_any("silent").await?;
    fleet.heartbeat(full, Some(free(8, 8))).await?;
    fleet.heartbeat(silent, Some(free(32, 16))).await?;
    let run = fleet.run(1, vec![build("test")?]).await?;

    for _ in 0..15 {
        assert_eq!(fleet.ask(full).await?, None);
        fleet.advance(1);
    }
    assert_eq!(
        fleet.waits(run).await?,
        [Some("waiting for next worker poll on full, silent".to_owned())]
    );
    let (_, placement) = fleet.ask(full).await?.ok_or("any able worker takes it after 15 s")?;
    assert_eq!(placement, "offered to silent, which did not take it within 15 s");
    Ok(())
}

#[tokio::test]
async fn an_aged_job_goes_to_the_first_able_worker_and_is_not_offered() -> TestResult {
    let fleet = Fleet::new().await?;
    let full = fleet.pair_any("full").await?;
    let empty = fleet.pair_any("empty").await?;
    let run = fleet.run(1, vec![build("test")?]).await?;
    fleet.advance(45 * 60);
    fleet.heartbeat(full, Some(free(8, 8))).await?;
    fleet.heartbeat(empty, Some(free(32, 16))).await?;

    assert_eq!(fleet.ask(full).await?, None, "a job is aged only after more than 45 minutes");
    fleet.advance(1);
    assert_eq!(fleet.waits(run).await?, [Some("offered to empty for up to 15 s".to_owned())]);
    let (_, placement) = fleet.ask(full).await?.ok_or("an aged job does not wait for an offer")?;
    assert_eq!(placement, "waited over 45 min, so the first able worker took it");
    Ok(())
}

#[tokio::test]
async fn unknown_and_stale_headroom_never_make_another_worker_wait() -> TestResult {
    let fleet = Fleet::new().await?;
    let known = fleet.pair_any("known").await?;
    let unknown = fleet.pair_any("unknown").await?;
    fleet.run(1, vec![build("a")?]).await?;
    let (_, placement) = fleet.ask(known).await?.ok_or("nobody knows better")?;
    assert_eq!(placement, "took it first: headroom unknown");

    fleet.heartbeat(unknown, Some(free(60, 32))).await?;
    fleet.advance(31);
    fleet.heartbeat(known, Some(free(8, 8))).await?;
    fleet.run(2, vec![build("b")?, build("c")?]).await?;
    assert_eq!(fleet.ask(unknown).await?, None, "a known headroom outranks a stale one");
    let (_, placement) = fleet.ask(known).await?.ok_or("stale headroom does not count")?;
    assert!(placement.ends_with("; headroom of unknown unknown"), "{placement}");
    Ok(())
}

#[tokio::test]
async fn an_owner_at_the_workstation_halves_its_headroom() -> TestResult {
    let fleet = Fleet::new().await?;
    let homelab = fleet.pair_any("homelab-2").await?;
    let desktop = fleet.pair_any("desktop").await?;
    fleet.heartbeat(homelab, Some(free(14, 14))).await?;
    fleet.heartbeat(desktop, Some(Free { owner_active: true, ..free(22, 22) })).await?;
    fleet.run(1, vec![build("test")?]).await?;
    assert_eq!(fleet.ask(desktop).await?, None);
    let (_, placement) = fleet.ask(homelab).await?.ok_or("the owner keeps the desktop")?;
    assert_eq!(
        placement,
        "best score: 6.0 job slots; next is desktop with 5.0 job slots, halved for its owner"
    );
    Ok(())
}

#[tokio::test]
async fn a_tie_goes_to_the_fallback_worker() -> TestResult {
    let fleet = Fleet::new().await?;
    let first = fleet.pair_any("first").await?;
    let fallback = fleet.pair_any("steady").await?;
    fleet.make_fallback(fallback).await?;
    for worker in [first, fallback] {
        fleet.heartbeat(worker, Some(free(16, 16))).await?;
    }
    fleet.run(1, vec![build("test")?]).await?;
    assert_eq!(fleet.ask(first).await?, None);
    let (_, placement) = fleet.ask(fallback).await?.ok_or("the fallback keeps a tie")?;
    assert_eq!(placement, "tie with first at 7.0 job slots, kept by the fallback worker");
    Ok(())
}

#[tokio::test]
async fn a_lost_lease_explains_a_wait_only_when_nothing_more_specific_does() -> TestResult {
    let fleet = Fleet::new().await?;
    let only = fleet.pair_any("only").await?;
    fleet.heartbeat(only, Some(free(60, 32))).await?;
    let run = fleet.run(1, vec![build("test")?]).await?;
    assert!(fleet.ask(only).await?.is_some());
    fleet.advance(61);
    let batch = std::num::NonZeroU16::new(8).ok_or("eight leases")?;
    fleet
        .pool
        .write(async |connection| {
            database::queries::ci_runs::expire_stale_leases_detailed(connection, batch).await
        })
        .await?;

    fleet.heartbeat(only, Some(free(60, 32))).await?;
    let lost = "lost lease on only — requeued 1/2, preferring fallback worker";
    assert_eq!(fleet.waits(run).await?, [Some(lost.to_owned())]);

    fleet
        .update(
            only,
            database::queries::ci_workers::WorkerUpdate {
                code_rule: Some(database::types::ci::CodeRule::PersonPushed),
                ..Default::default()
            },
        )
        .await?;
    let refused = "only does not accept this commit: garimpo did not see who pushed it";
    assert_eq!(fleet.waits(run).await?, [Some(refused.to_owned())]);
    Ok(())
}

#[tokio::test]
async fn a_lost_lease_goes_to_the_fallback_unless_it_refuses_the_commit() -> TestResult {
    let fleet = Fleet::new().await?;
    let emptier = fleet.pair_any("emptier").await?;
    let fallback = fleet.pair_any("steady").await?;
    fleet.make_fallback(fallback).await?;
    let batch = std::num::NonZeroU16::new(8).ok_or("eight leases")?;
    let lose_and_retry = async |seed: u32| -> TestResult {
        fleet.heartbeat(emptier, Some(free(60, 32))).await?;
        fleet.heartbeat(fallback, Some(free(8, 8))).await?;
        fleet.run(seed, vec![build("test")?]).await?;
        assert!(fleet.ask(emptier).await?.is_some());
        fleet.advance(61);
        fleet
            .pool
            .write(async |connection| {
                database::queries::ci_runs::expire_stale_leases_detailed(connection, batch).await
            })
            .await?;
        fleet.heartbeat(emptier, Some(free(60, 32))).await?;
        fleet.heartbeat(fallback, Some(free(8, 8))).await?;
        Ok(())
    };

    lose_and_retry(1).await?;
    assert_eq!(fleet.ask(emptier).await?, None);
    let (_, placement) = fleet.ask(fallback).await?.ok_or("the fallback retries")?;
    assert_eq!(placement, "only able worker online");

    fleet
        .update(
            fallback,
            database::queries::ci_workers::WorkerUpdate {
                code_rule: Some(database::types::ci::CodeRule::PersonPushed),
                ..Default::default()
            },
        )
        .await?;
    lose_and_retry(2).await?;
    assert_eq!(fleet.ask(fallback).await?, None);
    assert!(fleet.ask(emptier).await?.is_some(), "a fallback that refuses it is not waited for");
    Ok(())
}

#[tokio::test]
async fn budgets_say_what_is_missing_and_offer_what_does_not_fit() -> TestResult {
    let fleet = Fleet::new().await?;
    let small = fleet.pair_any("small").await?;
    let large = fleet.pair_any("large").await?;
    fleet.succeeded_on(large, 90, "big", (6, 2)).await?;
    fleet.set_budget(small, 8, 8).await?;
    fleet.set_budget(large, 8, 8).await?;
    fleet.heartbeat(small, Some(free(4, 8))).await?;
    fleet.heartbeat(large, Some(free(4, 8))).await?;
    let run = fleet.run(1, vec![build("big")?]).await?;
    assert_eq!(fleet.ask(small).await?, None);
    assert_eq!(fleet.ask(large).await?, None);
    assert_eq!(
        fleet.waits(run).await?,
        [Some("no able worker has 6.0 GiB and 2.0 cores free".to_owned())]
    );

    fleet.heartbeat(large, Some(free(12, 8))).await?;
    assert_eq!(fleet.ask(small).await?, None);
    assert_eq!(fleet.waits(run).await?, [Some("offered to large for up to 15 s".to_owned())]);
    let (name, placement) = fleet.ask(large).await?.ok_or("large has room")?;
    assert_eq!((name.as_str(), placement.as_str()), ("big", "only able worker with room"));
    Ok(())
}

#[tokio::test]
async fn a_worker_that_just_leased_counts_as_fuller_before_its_next_heartbeat() -> TestResult {
    let fleet = Fleet::new().await?;
    let one = fleet.pair_any("one").await?;
    let two = fleet.pair_any("two").await?;
    fleet.set_budget(one, 16, 16).await?;
    fleet.set_budget(two, 16, 16).await?;
    fleet.heartbeat(one, Some(free(17, 16))).await?;
    fleet.heartbeat(two, Some(free(16, 16))).await?;
    fleet.run(1, vec![build("a")?, build("b")?]).await?;
    assert_eq!(fleet.ask(one).await?.map(|(name, _)| name).as_deref(), Some("a"));
    assert_eq!(fleet.ask(one).await?, None);
    assert_eq!(fleet.ask(two).await?.map(|(name, _)| name).as_deref(), Some("b"));
    Ok(())
}

#[tokio::test]
async fn the_worker_that_already_built_a_derivation_gets_it_again() -> TestResult {
    let fleet = Fleet::new().await?;
    let builder = fleet.pair_any("builder").await?;
    let empty = fleet.pair_any("empty").await?;
    let same = |seed: u8| -> Result<_, Box<dyn std::error::Error>> {
        let reuse_key = Some(database::types::Sha256Digest::from([seed; 32]));
        Ok(database::queries::ci_runs::NewJobSpec { reuse_key, ..build("test")? })
    };
    fleet.succeeded_with(builder, 90, same(1)?, (2, 2), 1).await?;
    fleet.heartbeat(builder, Some(free(18, 18))).await?;
    fleet.heartbeat(empty, Some(free(60, 60))).await?;

    fleet.run(1, vec![same(1)?]).await?;
    assert_eq!(fleet.ask(empty).await?, None);
    let (_, placement) = fleet.ask(builder).await?.ok_or("the builder wins")?;
    assert_eq!(
        placement,
        "already built it, with 10.0 job slots; next is empty with 29.0 job slots"
    );

    fleet.run(2, vec![same(2)?]).await?;
    assert_eq!(fleet.ask(builder).await?, None);
    assert!(fleet.ask(empty).await?.is_some());
    Ok(())
}

#[tokio::test]
async fn a_builder_with_unknown_headroom_does_not_hide_a_better_worker() -> TestResult {
    let fleet = Fleet::new().await?;
    let builder = fleet.pair_any("builder").await?;
    let small = fleet.pair_any("small").await?;
    let large = fleet.pair_any("large").await?;
    let reuse_key = Some(database::types::Sha256Digest::from([1; 32]));
    let same = database::queries::ci_runs::NewJobSpec { reuse_key, ..build("test")? };
    fleet.succeeded_with(builder, 90, same.clone(), (2, 2), 1).await?;
    fleet.heartbeat(builder, None).await?;
    fleet.heartbeat(small, Some(free(18, 18))).await?;
    fleet.heartbeat(large, Some(free(60, 60))).await?;

    fleet.run(1, vec![same]).await?;
    assert_eq!(fleet.ask(small).await?, None, "the large worker is known to have more room");
    assert!(fleet.ask(large).await?.is_some());
    Ok(())
}

#[tokio::test]
async fn an_evaluation_cannot_drop_the_labels_that_its_project_requires() -> TestResult {
    let fleet = Fleet::new().await?;
    let worker = fleet.pair_any("homelab-2").await?;
    let other = fleet.pair_any("desktop").await?;
    let labels = vec!["nix".to_owned(), "homelab-2".to_owned()];
    fleet.run(1, vec![job("eval", database::types::JobKind::NixEval, labels)?]).await?;
    let lane = database::queries::ci_runs::LeaseRequestLane::NixEval;
    let eval = fleet.ask_lane(worker, lane).await?.ok_or("the evaluation is leased")?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))?;
    let reported = [job("test", database::types::JobKind::NixBuild, Vec::new())?];
    let outcome = fleet
        .pool
        .write(async |connection| {
            let renewed = database::queries::ci_runs::renew_lease(
                connection,
                worker,
                eval.job.id,
                eval.lease_id,
                ttl,
                true,
            )
            .await?;
            assert!(matches!(
                renewed,
                database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }
            ));
            database::queries::ci_runs::report_eval_jobs(
                connection,
                worker,
                eval.job.id,
                eval.lease_id,
                None,
                &reported,
            )
            .await
        })
        .await?;
    let database::queries::ci_runs::ReportEvalJobsOutcome::Inserted { jobs, .. } = outcome else {
        return Err(format!("expected Inserted, got {outcome:?}").into());
    };
    assert_eq!(jobs[0].required_labels.to_strings(), ["nix", "homelab-2"]);
    assert_eq!(fleet.ask(other).await?, None);
    assert!(fleet.ask(worker).await?.is_some());
    Ok(())
}

#[tokio::test]
async fn a_reservation_for_a_later_job_does_not_stop_the_job_ahead_of_it() -> TestResult {
    let fleet = Fleet::new().await?;
    let worker = fleet.pair_any("solo").await?;
    fleet.succeeded_on(worker, 90, "large", (6, 4)).await?;
    fleet.succeeded_on(worker, 91, "small", (1, 1)).await?;
    fleet.set_budget(worker, 8, 8).await?;
    fleet.run(1, vec![build("large")?]).await?;
    fleet.advance(3_601);
    fleet.heartbeat(worker, Some(free(16, 16))).await?;
    fleet.run(2, vec![build("small")?]).await?;
    fleet.reserve(worker, "small", 4).await?;

    let (name, _) = fleet.ask(worker).await?.ok_or("the head of the queue fits")?;
    assert_eq!(name, "large");
    assert_eq!(fleet.reservation(worker).await?, Some(("small".to_owned(), 4)));
    Ok(())
}

#[tokio::test]
async fn a_reserved_job_keeps_its_place_when_shorter_ones_arrive() -> TestResult {
    let fleet = Fleet::new().await?;
    let worker = fleet.pair_any("solo").await?;
    fleet.succeeded_after(worker, 90, "running", (6, 4), 600).await?;
    fleet.succeeded_after(worker, 91, "reserved", (6, 4), 600).await?;
    fleet.succeeded_after(worker, 92, "check", (1, 1), 5).await?;
    fleet.set_budget(worker, 8, 8).await?;
    fleet.heartbeat(worker, Some(free(16, 16))).await?;
    fleet.run(1, vec![build("running")?]).await?;
    assert_eq!(fleet.ask(worker).await?.map(|(name, _)| name).as_deref(), Some("running"));
    fleet.run(2, vec![build("reserved")?]).await?;
    fleet.reserve(worker, "reserved", 3).await?;
    fleet.run(3, vec![build("check")?]).await?;
    fleet.run(4, vec![build("check")?]).await?;

    assert_eq!(fleet.ask(worker).await?.map(|(name, _)| name).as_deref(), Some("check"));
    assert_eq!(fleet.reservation(worker).await?, Some(("reserved".to_owned(), 4)));
    assert_eq!(fleet.ask(worker).await?, None, "the second check would be a fifth skip");
    Ok(())
}

#[tokio::test]
async fn a_job_larger_than_the_budget_starts_only_at_the_head_of_the_queue() -> TestResult {
    let fleet = Fleet::new().await?;
    let worker = fleet.pair_any("solo").await?;
    fleet.succeeded_on(worker, 90, "head", (6, 2)).await?;
    fleet.succeeded_on(worker, 91, "oversized", (12, 2)).await?;
    fleet.succeeded_on(worker, 92, "small", (1, 1)).await?;
    fleet.set_budget(worker, 8, 8).await?;
    fleet.heartbeat(worker, Some(free(4, 8))).await?;
    fleet.run(1, vec![build("head")?, build("oversized")?, build("small")?]).await?;

    let (name, _) = fleet.ask(worker).await?.ok_or("the small job fits beside the queue")?;
    assert_eq!(name, "small");
    Ok(())
}

#[tokio::test]
async fn fixed_slots_start_no_build_whose_cores_are_reserved() -> TestResult {
    let fleet = Fleet::new().await?;
    let worker = fleet.pair_any("solo").await?;
    for (seed, name, cores) in [(90, "heavy", 20), (91, "medium", 16), (92, "small", 4)] {
        fleet.succeeded_on(worker, seed, name, (1, cores)).await?;
    }
    let heavy = fleet.run(1, vec![build("heavy")?]).await?;
    let medium = fleet.run(2, vec![build("medium")?]).await?;
    fleet.run(3, vec![build("small")?]).await?;

    let leased = |asked: Option<(String, String)>| asked.map(|(name, _)| name);
    assert_eq!(leased(fleet.ask(worker).await?).as_deref(), Some("heavy"));
    assert_eq!(leased(fleet.ask(worker).await?), None, "20 + 16 cores are more than 32");
    assert_eq!(
        fleet.waits(medium).await?,
        [Some("no able worker has 16.0 cores that no other job has reserved".to_owned())]
    );
    assert_eq!(fleet.reserved_cores(worker).await?, [("heavy".to_owned(), Some(20_000))]);

    fleet.cancel(heavy).await?;
    assert_eq!(leased(fleet.ask(worker).await?).as_deref(), Some("medium"));
    assert_eq!(leased(fleet.ask(worker).await?).as_deref(), Some("small"));
    Ok(())
}

#[tokio::test]
async fn a_job_with_more_cores_than_the_worker_runs_without_another_build() -> TestResult {
    let fleet = Fleet::new().await?;
    let worker = fleet.pair_any("solo").await?;
    fleet.succeeded_on(worker, 90, "huge", (1, 40)).await?;
    let first = fleet.run(1, vec![build("first")?]).await?;
    let huge = fleet.run(2, vec![build("huge")?]).await?;
    fleet.run(3, vec![build("last")?]).await?;

    let leased = |asked: Option<(String, String)>| asked.map(|(name, _)| name);
    assert_eq!(leased(fleet.ask(worker).await?).as_deref(), Some("first"));
    assert_eq!(leased(fleet.ask(worker).await?), None, "no smaller job passes it");
    fleet.cancel(first).await?;
    assert_eq!(leased(fleet.ask(worker).await?).as_deref(), Some("huge"));
    assert_eq!(leased(fleet.ask(worker).await?), None);
    fleet.cancel(huge).await?;
    assert_eq!(leased(fleet.ask(worker).await?).as_deref(), Some("last"));
    Ok(())
}

#[tokio::test]
async fn an_evaluation_reserves_cores_but_never_waits_for_them() -> TestResult {
    let fleet = Fleet::new().await?;
    let worker = fleet.pair_any("solo").await?;
    for (seed, name, cores) in [(90, "wide", 16), (91, "wider", 15)] {
        fleet.succeeded_on(worker, seed, name, (1, cores)).await?;
    }
    let eval_lane = database::queries::ci_runs::LeaseRequestLane::NixEval;
    let eval = |name| job(name, database::types::JobKind::NixEval, vec!["nix".to_owned()]);
    let first = fleet.run(1, vec![eval("nix-eval")?]).await?;
    assert!(fleet.ask_lane(worker, eval_lane).await?.is_some());
    fleet.run(2, vec![build("wide")?]).await?;
    fleet.run(3, vec![build("wider")?]).await?;
    assert_eq!(fleet.ask(worker).await?.map(|(name, _)| name).as_deref(), Some("wide"));
    assert_eq!(fleet.ask(worker).await?, None, "2 + 16 + 15 cores are more than 32");

    fleet.cancel(first).await?;
    assert_eq!(fleet.ask(worker).await?.map(|(name, _)| name).as_deref(), Some("wider"));
    fleet.run(4, vec![eval("nix-eval")?]).await?;
    assert!(fleet.ask_lane(worker, eval_lane).await?.is_some(), "one core is left");
    let mut reserved = fleet.reserved_cores(worker).await?;
    reserved.sort();
    let expected = [("nix-eval", 2_000), ("wide", 16_000), ("wider", 15_000)];
    assert_eq!(reserved, expected.map(|(name, cores)| (name.to_owned(), Some(cores))));
    Ok(())
}

#[tokio::test]
async fn a_batch_job_reserves_its_declared_cores_but_not_those_of_a_waiting_build() -> TestResult {
    let fleet = Fleet::new().await?;
    let worker = fleet.pair_any("solo").await?;
    for (seed, name, cores) in [(90, "first", 16), (91, "waits", 20), (92, "last", 15)] {
        fleet.succeeded_on(worker, seed, name, (1, cores)).await?;
    }
    let mut mutants = job("mutants", database::types::JobKind::Mutation, vec!["nix".to_owned()])?;
    mutants.spec_json = database::types::ci::JobSpecJson::try_new(
        serde_json::json!({ "cpu_millicores": 4_000, "memory_mib": 2_048 }),
    )?;
    fleet.run(1, vec![build("first")?]).await?;
    assert_eq!(fleet.ask(worker).await?.map(|(name, _)| name).as_deref(), Some("first"));
    let waits = fleet.run(2, vec![build("waits")?]).await?;
    fleet.run(3, vec![mutants]).await?;
    assert_eq!(fleet.ask(worker).await?, None, "a waiting build goes before a batch job");

    fleet.cancel(waits).await?;
    assert_eq!(fleet.ask(worker).await?.map(|(name, _)| name).as_deref(), Some("mutants"));
    fleet.run(4, vec![build("last")?]).await?;
    assert_eq!(fleet.ask(worker).await?, None, "16 + 4 + 15 cores are more than 32");
    let mut reserved = fleet.reserved_cores(worker).await?;
    reserved.sort();
    let expected = [("first", 16_000), ("mutants", 4_000)];
    assert_eq!(reserved, expected.map(|(name, cores)| (name.to_owned(), Some(cores))));
    Ok(())
}

#[tokio::test]
async fn unmeasured_builds_fill_every_slot_of_a_small_worker() -> TestResult {
    let fleet = Fleet::new().await?;
    let worker = fleet.pair_any("small").await?;
    fleet.set_cores(worker, 4).await?;
    let names = ["a", "b", "c", "d", "e"];
    fleet.run(1, names.iter().map(|name| build(name)).collect::<Result<_, _>>()?).await?;
    for name in &names[..4] {
        assert_eq!(fleet.ask(worker).await?.map(|(name, _)| name).as_deref(), Some(*name));
    }
    assert_eq!(fleet.ask(worker).await?, None, "it has four slots");
    Ok(())
}

#[tokio::test]
async fn a_budget_still_bounds_the_cores_while_the_headroom_is_unknown() -> TestResult {
    let fleet = Fleet::new().await?;
    let worker = fleet.pair_any("solo").await?;
    fleet.succeeded_on(worker, 90, "test", (1, 5)).await?;
    fleet.set_budget(worker, 8, 32).await?;
    let first = fleet.run(1, vec![build("test")?]).await?;
    fleet.run(2, vec![build("test")?]).await?;
    assert!(fleet.ask(worker).await?.is_some());
    assert_eq!(fleet.ask(worker).await?, None, "5 + 5 cores are more than the budget's 8");
    fleet.cancel(first).await?;
    assert!(fleet.ask(worker).await?.is_some());
    Ok(())
}

#[tokio::test]
async fn a_worker_with_a_limited_nix_daemon_runs_out_of_cores_or_of_memory() -> TestResult {
    let fleet = Fleet::new().await?;
    let homelab = fleet.homelab_2(NIX_DAEMON_LIMIT_MIB).await?;
    for (seed, name, size) in [(90, "first", (6, 20)), (91, "wide", (1, 16)), (92, "large", (5, 4))]
    {
        fleet.succeeded_on(homelab, seed, name, size).await?;
    }
    let leased = |asked: Option<(String, String)>| asked.map(|(name, _)| name);
    fleet.run(1, vec![build("first")?]).await?;
    assert_eq!(leased(fleet.ask(homelab).await?).as_deref(), Some("first"));
    assert_eq!(fleet.leased_mib(homelab).await?, 6 * GIB);
    assert_eq!(fleet.reserved_cores(homelab).await?, [("first".to_owned(), Some(20_000))]);

    let wide = fleet.run(2, vec![build("wide")?]).await?;
    fleet.run(3, vec![job("mutants", database::types::JobKind::Mutation, Vec::new())?]).await?;
    assert_eq!(leased(fleet.ask(homelab).await?), None, "20 + 16 cores are more than 32");
    assert_eq!(
        fleet.waits(wide).await?,
        [Some("no able worker has 16.0 cores that no other job has reserved".to_owned())]
    );
    fleet.cancel(wide).await?;

    let large = fleet.run(4, vec![build("large")?]).await?;
    assert_eq!(
        leased(fleet.ask(homelab).await?).as_deref(),
        Some("mutants"),
        "a batch job doesn't use the Nix daemon's memory"
    );
    assert_eq!(leased(fleet.ask(homelab).await?), None, "6 + 5 GiB are more than 9");
    assert_eq!(
        fleet.waits(large).await?,
        [Some("waiting for 5.0 GiB of the Nix daemon's memory on homelab-2".to_owned())]
    );
    Ok(())
}

#[tokio::test]
async fn a_better_worker_whose_cores_are_reserved_gets_no_offer() -> TestResult {
    let fleet = Fleet::new().await?;
    let asks = fleet.pair_any("asks").await?;
    let better = fleet.pair_any("better").await?;
    fleet.succeeded_on(better, 90, "wide", (1, 30)).await?;
    fleet.run(1, vec![build("wide")?]).await?;
    fleet.heartbeat(better, Some(free(64, 32))).await?;
    assert!(fleet.ask(better).await?.is_some());
    fleet.advance(1);
    fleet.heartbeat(asks, Some(free(8, 8))).await?;
    fleet.heartbeat(better, Some(free(64, 32))).await?;

    fleet.succeeded_on(better, 91, "test", (1, 4)).await?;
    fleet.run(2, vec![build("test")?]).await?;
    let (name, placement) = fleet.ask(asks).await?.ok_or("nobody else has room")?;
    assert_eq!((name.as_str(), placement.as_str()), ("test", "only able worker with room"));
    Ok(())
}

#[tokio::test]
async fn a_rerun_of_an_offered_job_can_be_offered_again() -> TestResult {
    let fleet = Fleet::new().await?;
    let full = fleet.pair_any("full").await?;
    let empty = fleet.pair_any("empty").await?;
    fleet.heartbeat(full, Some(free(8, 8))).await?;
    fleet.heartbeat(empty, Some(free(32, 16))).await?;
    let run = fleet.run(1, vec![build("test")?]).await?;
    assert_eq!(fleet.ask(full).await?, None);
    fleet.cancel(run).await?;
    fleet.advance(20);
    fleet.heartbeat(full, Some(free(8, 8))).await?;
    fleet.heartbeat(empty, Some(free(32, 16))).await?;
    fleet.rerun(run).await?;

    assert_eq!(fleet.ask(full).await?, None, "the old offer belongs to the cancelled attempt");
    assert_eq!(fleet.waits(run).await?, [Some("offered to empty for up to 15 s".to_owned())]);
    Ok(())
}

#[tokio::test]
async fn a_rerun_gives_back_the_cores_that_the_last_attempt_reserved() -> TestResult {
    let fleet = Fleet::new().await?;
    let worker = fleet.pair_any("solo").await?;
    let run = fleet.run(1, vec![build("test")?]).await?;
    assert!(fleet.ask(worker).await?.is_some());
    assert_eq!(fleet.reserved_cores(worker).await?, [("test".to_owned(), Some(2_000))]);
    fleet.cancel(run).await?;
    fleet.rerun(run).await?;

    let (client, connection) =
        tokio_postgres::connect(fleet.test_database.url(), tokio_postgres::NoTls).await?;
    drop(tokio::spawn(connection));
    let row = client
        .query_one(
            "SELECT state::text, reserved_cores_millicores::integer FROM jobs WHERE run_id = $1",
            &[&*run],
        )
        .await?;
    assert_eq!((row.get(0), row.get(1)), ("queued", None::<i32>));
    Ok(())
}

#[tokio::test]
async fn a_reservation_keeps_its_count_while_its_job_is_offered() -> TestResult {
    let fleet = Fleet::new().await?;
    let solo = fleet.pair_any("solo").await?;
    let large = fleet.pair_any("large").await?;
    for (seed, name, size) in [(90, "first", (2, 2)), (91, "second", (6, 2)), (92, "tiny", (1, 1))]
    {
        fleet.succeeded_on(large, seed, name, size).await?;
    }
    fleet.set_budget(solo, 8, 8).await?;
    fleet.heartbeat(solo, Some(free(4, 8))).await?;
    fleet.heartbeat(large, Some(free(60, 32))).await?;
    let only_solo = |name: &str| {
        let labels = vec!["nix".to_owned(), "solo".to_owned()];
        job(name, database::types::JobKind::NixBuild, labels)
    };
    fleet.run(1, vec![build("first")?, only_solo("second")?, only_solo("tiny")?]).await?;
    fleet.reserve(solo, "first", 3).await?;

    assert_eq!(fleet.ask(solo).await?.map(|(name, _)| name).as_deref(), Some("tiny"));
    assert_eq!(fleet.reservation(solo).await?, Some(("first".to_owned(), 3)));
    Ok(())
}

#[tokio::test]
async fn the_migration_keeps_paired_workers_and_reads_pushers_from_earlier_runs() -> TestResult {
    let fleet = Fleet::new().await?;
    fleet.pair_any("homelab-2").await?;
    fleet.run(1, vec![build("manual")?]).await?;
    let (client, connection) =
        tokio_postgres::connect(fleet.test_database.url(), tokio_postgres::NoTls).await?;
    drop(tokio::spawn(connection));
    client
        .batch_execute(
            "INSERT INTO runs (public_id, project_id, trigger_event, ref_name, head_sha, base_sha,
               pr_number, actor, state, version, created_at, updated_at, pr_sender_is_bot)
             SELECT uuidv7(), project_id, event::run_trigger_event, ref, repeat(digit, 40), base,
               number, earlier.actor, state, version, created_at, updated_at, is_bot
             FROM runs, (VALUES
               ('push', 'refs/heads/main', 'a', NULL, NULL, 'owner', NULL),
               ('push', 'refs/heads/main', 'b', NULL, NULL, 'app[bot]', NULL),
               ('push', 'refs/heads/main', 'c', NULL, NULL, 'owner', NULL),
               ('pull_request', 'refs/pull/1/head', 'c', repeat('f', 40), 1, 'app[bot]', TRUE),
               ('push', 'refs/tags/v1', 'd', NULL, NULL, 'owner', NULL)
             ) AS earlier (event, ref, digit, base, number, actor, is_bot)",
        )
        .await?;
    let migration = [
        include_str!("../../migrations/2026-12-22-000000-0000_cross_worker_placement/down.sql"),
        include_str!("../../migrations/2026-12-22-000000-0000_cross_worker_placement/up.sql"),
    ];
    client.batch_execute(&format!("BEGIN; {} COMMIT;", migration.concat())).await?;

    let pushers = client
        .query("SELECT left(head_sha::text, 1), pusher::text FROM commit_pushes ORDER BY 1", &[])
        .await?;
    let pushers: Vec<(String, String)> =
        pushers.iter().map(|row| (row.get(0), row.get(1))).collect();
    let expected = [("a", "person"), ("b", "bot"), ("c", "bot")];
    assert_eq!(pushers, expected.map(|(sha, pusher)| (sha.to_owned(), pusher.to_owned())));
    let rules = client
        .query(
            "SELECT code_rule::text FROM workers
             UNION ALL
             SELECT code_rule::text || cardinality(code_projects) FROM pairing_tokens",
            &[],
        )
        .await?;
    let rules: Vec<String> = rules.iter().map(|row| row.get(0)).collect();
    assert_eq!(rules, ["any_run", "named_projects0"]);
    Ok(())
}

#[tokio::test]
async fn a_shed_job_keeps_its_attempts_and_stays_away_from_its_worker_for_a_while() -> TestResult {
    let fleet = Fleet::new().await?;
    let desktop = fleet.pair_any("desktop").await?;
    fleet.heartbeat(desktop, Some(free(32, 16))).await?;
    let run = fleet.run(1, vec![build("test")?]).await?;

    let retries = fleet.shed(desktop).await?;
    assert!(retries > 0);
    for minutes in [10, 20, 40] {
        fleet.heartbeat(desktop, Some(free(32, 16))).await?;
        assert_eq!(fleet.ask(desktop).await?, None, "it must not come straight back");
        assert_eq!(
            fleet.waits(run).await?,
            [Some(format!(
                "held from desktop for {minutes} more min after it was shed (low memory)"
            ))]
        );
        fleet.advance(minutes * 60 - 1);
        fleet.heartbeat(desktop, Some(free(32, 16))).await?;
        assert_eq!(fleet.ask(desktop).await?, None);
        fleet.advance(1);
        fleet.heartbeat(desktop, Some(free(32, 16))).await?;
        assert_eq!(fleet.shed(desktop).await?, retries, "a shed job keeps its retries");
    }

    let homelab = fleet.pair_any("homelab-2").await?;
    fleet.heartbeat(homelab, Some(free(8, 4))).await?;
    let (name, _) = fleet.ask(homelab).await?.ok_or("any other worker takes it at once")?;
    assert_eq!(name, "test");
    Ok(())
}

#[tokio::test]
async fn a_disk_that_recovers_does_not_end_the_hold_of_a_shed_job() -> TestResult {
    let fleet = Fleet::new().await?;
    let desktop = fleet.pair_any("desktop").await?;
    fleet.heartbeat(desktop, Some(free(32, 16))).await?;
    fleet.run(1, vec![build("test")?]).await?;
    let full = Some(10_000);
    fleet.shed_for(desktop, database::types::WorkerGateKind::Disk, full).await?;
    fleet.heartbeat(desktop, Some(free(32, 16))).await?;
    assert_eq!(fleet.ask(desktop).await?, None, "the disk has room again, but the hold stays");
    fleet.advance(10 * 60);
    fleet.heartbeat(desktop, Some(free(32, 16))).await?;
    assert!(fleet.ask(desktop).await?.is_some());
    Ok(())
}

#[tokio::test]
async fn the_budget_that_the_owner_set_for_now_decides_what_fits() -> TestResult {
    let present = database::types::WorkerOwnerBudget::Present;
    let away = database::types::WorkerOwnerBudget::Away;
    let fleet = Fleet::new().await?;
    let desktop = fleet.pair_any("desktop").await?;
    fleet.succeeded_on(desktop, 90, "big", (6, 2)).await?;
    fleet.succeeded_on(desktop, 91, "small", (1, 1)).await?;
    let machine = free(48, 24);

    fleet.heartbeat_for_owner(desktop, machine, present, (2, 4)).await?;
    fleet.run(1, vec![build("big")?, build("small")?]).await?;
    let (name, _) = fleet.ask(desktop).await?.ok_or("the small job fits beside the owner")?;
    assert_eq!(name, "small");
    assert_eq!(fleet.ask(desktop).await?, None, "an oversized job never runs beside the owner");

    fleet.heartbeat_for_owner(desktop, machine, away, (8, 16)).await?;
    let (name, _) = fleet.ask(desktop).await?.ok_or("the away budget holds the big job")?;
    assert_eq!(name, "big");
    Ok(())
}

#[tokio::test]
async fn an_operator_cannot_change_a_budget_that_the_owner_sets() -> TestResult {
    let fleet = Fleet::new().await?;
    let desktop = fleet.pair_any("desktop").await?;
    let away = database::types::WorkerOwnerBudget::Away;
    fleet.heartbeat_for_owner(desktop, free(48, 24), away, (8, 16)).await?;
    let budget =
        database::queries::ci_workers::WorkerBudget::try_from_raw(1_000, GIB, Some(1), None)?;
    let patch = database::queries::ci_workers::WorkerUpdate {
        scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::SetBudget {
            budget,
            enable: Some(true),
        },
        ..Default::default()
    };
    let outcome = fleet
        .pool
        .write(async |connection| {
            database::queries::ci_workers::update_worker(connection, desktop, &patch).await
        })
        .await?;
    assert!(matches!(
        outcome,
        database::queries::ci_workers::UpdateWorkerOutcome::InvalidScheduling(_)
    ));

    fleet.heartbeat(desktop, Some(free(48, 24))).await?;
    fleet.set_budget(desktop, 1, 1).await
}

struct StatementRecorder {
    spans: opentelemetry_sdk::trace::InMemorySpanExporter,
    _guard: tracing::subscriber::DefaultGuard,
}

impl StatementRecorder {
    fn start() -> Self {
        let spans = opentelemetry_sdk::trace::InMemorySpanExporter::default();
        let traces = opentelemetry_sdk::trace::SdkTracerProvider::builder()
            .with_simple_exporter(spans.clone())
            .build();
        let layer = tracing_opentelemetry::layer().with_tracer(traces.tracer("placement-test"));
        let subscriber = tracing_subscriber::registry().with(layer);
        Self { spans, _guard: tracing::subscriber::set_default(subscriber) }
    }

    fn reset(&self) {
        self.spans.reset();
    }

    fn statement_count(&self) -> Result<usize, Box<dyn std::error::Error>> {
        let spans = self.spans.get_finished_spans()?;
        Ok(spans.iter().map(|span| span.events.len()).sum())
    }
}

#[tokio::test]
async fn expected_size_batch_matches_edge_cases_in_one_query() -> TestResult {
    let fleet = Fleet::new().await?;
    let worker = fleet.pair_any("homelab-2").await?;
    let mut seed: u32 = 100;

    let record = |job_id: database::types::JobId,
                  name: &str,
                  outcome: database::queries::job_resources::RecordableAttemptOutcome,
                  mem: Option<u32>,
                  cores: Option<u32>,
                  recorded_at: time::OffsetDateTime| {
        let pool = fleet.pool.clone();
        let project_id = fleet.project;
        let name = name.to_owned();
        async move {
            let job_name = database::types::JobName::try_from(name.as_str())?;
            let attempt = database::types::PositiveSmallint::try_from(1)?;
            let usage = database::queries::job_resources::JobResourceUsage::try_from_raw(
                mem, None, cores, None,
            )?;
            pool.write(async |connection| {
                database::queries::job_resources::record_job_attempt_resources(
                    connection,
                    &database::queries::job_resources::RecordJobAttemptResourcesInput {
                        job_id,
                        attempt,
                        project_id,
                        job_name: &job_name,
                        required_arch: database::types::WorkerArch::X86_64,
                        job_kind: database::types::JobKind::NixBuild,
                        worker_id: worker,
                        outcome,
                        is_default_branch: true,
                        from_cache: false,
                        usage,
                        recorded_at,
                    },
                )
                .await
            })
            .await?;
            Ok::<(), Box<dyn std::error::Error>>(())
        }
    };

    let now = *fleet.clock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let succeeded = database::queries::job_resources::RecordableAttemptOutcome::Succeeded;
    let failed = database::queries::job_resources::RecordableAttemptOutcome::Failed;

    for (idx, mem) in [2_048_u32, 4_096].into_iter().enumerate() {
        seed += 1;
        let run = fleet.run(seed, vec![build("partial")?]).await?;
        let job_id = fleet.first_job_id(run).await?;
        let ts = now - time::Duration::minutes(10 - i64::try_from(idx)?);
        record(job_id, "partial", succeeded, Some(mem), None, ts).await?;
    }

    for (name, samples) in [("one-sample", 1_u32), ("ten-samples", 10)] {
        for idx in 0..samples {
            seed += 1;
            let run = fleet.run(seed, vec![build(name)?]).await?;
            let job_id = fleet.first_job_id(run).await?;
            let (mem, cores) = ((samples - idx) * 100, (samples - idx) * 10);
            let ts = now - time::Duration::minutes(40 - i64::from(idx));
            record(job_id, name, succeeded, Some(mem), Some(cores), ts).await?;
        }
    }

    for idx in 0..3_i64 {
        seed += 1;
        let run = fleet.run(seed, vec![build("outgrowth")?]).await?;
        let job_id = fleet.first_job_id(run).await?;
        let ts = now - time::Duration::minutes(20 - idx);
        record(job_id, "outgrowth", succeeded, Some(2_048), Some(1_000), ts).await?;
    }
    seed += 1;
    let run = fleet.run(seed, vec![build("outgrowth")?]).await?;
    let job_id = fleet.first_job_id(run).await?;
    record(job_id, "outgrowth", failed, Some(7_000), Some(3_500), now - time::Duration::minutes(1))
        .await?;

    seed += 1;
    let run = fleet.run(seed, vec![build("failed-only")?]).await?;
    let job_id = fleet.first_job_id(run).await?;
    record(job_id, "failed-only", failed, Some(6_000), None, now - time::Duration::minutes(2))
        .await?;

    for idx in 0..25_u32 {
        seed += 1;
        let run = fleet.run(seed, vec![build("windowed")?]).await?;
        let job_id = fleet.first_job_id(run).await?;
        let mem = if idx < 5 { 99_999 } else { (25 - idx) * 100 };
        let cores = if idx < 5 { 99_999 } else { (25 - idx) * 50 };
        let ts = now - time::Duration::minutes(60 - i64::from(idx));
        record(job_id, "windowed", succeeded, Some(mem), Some(cores), ts).await?;
    }

    seed += 1;
    let run = fleet.run(seed, vec![build("expired")?]).await?;
    let job_id = fleet.first_job_id(run).await?;
    record(job_id, "expired", succeeded, Some(8_192), Some(4_000), now - time::Duration::days(31))
        .await?;

    let mut keys: Vec<(database::types::JobName, database::types::WorkerArch)> = vec![
        (database::types::JobName::try_from("empty")?, database::types::WorkerArch::X86_64),
        (database::types::JobName::try_from("partial")?, database::types::WorkerArch::X86_64),
        (database::types::JobName::try_from("one-sample")?, database::types::WorkerArch::X86_64),
        (database::types::JobName::try_from("ten-samples")?, database::types::WorkerArch::X86_64),
        (database::types::JobName::try_from("outgrowth")?, database::types::WorkerArch::X86_64),
        (database::types::JobName::try_from("failed-only")?, database::types::WorkerArch::X86_64),
        (database::types::JobName::try_from("windowed")?, database::types::WorkerArch::X86_64),
        (database::types::JobName::try_from("expired")?, database::types::WorkerArch::X86_64),
    ];
    for idx in 0..10 {
        keys.push((
            database::types::JobName::try_from(format!("extra-{idx}").as_str())?,
            database::types::WorkerArch::X86_64,
        ));
    }
    let multi_keys: Vec<_> =
        keys.iter().map(|(name, arch)| (fleet.project, name.clone(), *arch)).collect();

    let recorder = StatementRecorder::start();
    let single = fleet
        .pool
        .read(async |connection| {
            database::queries::job_resources::load_expected_sizes(connection, fleet.project, &keys)
                .await
        })
        .await?;
    assert_eq!(recorder.statement_count()?, 1, "load_expected_sizes must execute 1 SQL query");

    recorder.reset();
    let multi = fleet
        .pool
        .read(async |connection| {
            database::queries::job_resources::load_expected_sizes_multi_project(
                connection,
                &multi_keys,
            )
            .await
        })
        .await?;
    assert_eq!(
        recorder.statement_count()?,
        1,
        "load_expected_sizes_multi_project must execute 1 SQL query",
    );

    let key = |name: &str| {
        (database::types::JobName::try_from(name).unwrap(), database::types::WorkerArch::X86_64)
    };
    assert_eq!(
        single[&key("empty")],
        database::queries::job_resources::JobExpectedSize::default_slot()
    );
    assert_eq!(
        single[&key("expired")],
        database::queries::job_resources::JobExpectedSize::default_slot()
    );

    let partial = single[&key("partial")];
    assert_eq!(partial.memory_mib(), 4_096);
    assert_eq!(partial.memory_sample_count(), 2);
    assert_eq!(partial.cores, database::queries::job_resources::ExpectedDimension::Default);

    let one_sample = single[&key("one-sample")];
    assert_eq!((one_sample.memory_mib(), one_sample.memory_sample_count()), (100, 1));
    assert_eq!((one_sample.cores_millicores(), one_sample.cores_sample_count()), (10, 1));

    let ten_samples = single[&key("ten-samples")];
    assert_eq!((ten_samples.memory_mib(), ten_samples.memory_sample_count()), (900, 10));
    assert_eq!((ten_samples.cores_millicores(), ten_samples.cores_sample_count()), (90, 10));

    let outgrowth = single[&key("outgrowth")];
    assert_eq!(outgrowth.memory_mib(), 7_000);
    assert_eq!(outgrowth.memory_sample_count(), 3);
    assert_eq!(outgrowth.cores_millicores(), 3_500);
    assert_eq!(outgrowth.cores_sample_count(), 3);

    let failed_only = single[&key("failed-only")];
    assert_eq!(failed_only.memory_mib(), 6_000);
    assert_eq!(failed_only.memory_sample_count(), 0);
    assert_eq!(
        failed_only.memory_source(),
        database::queries::job_resources::ExpectedSizeSource::Measured,
    );
    assert_eq!(failed_only.cores, database::queries::job_resources::ExpectedDimension::Default);

    let windowed = single[&key("windowed")];
    assert_eq!(windowed.memory_mib(), 1_800);
    assert_eq!(windowed.memory_sample_count(), 20);
    assert_eq!(windowed.cores_millicores(), 900);
    assert_eq!(windowed.cores_sample_count(), 20);

    for (k, expected) in &single {
        assert_eq!(multi[&(fleet.project, k.0.clone(), k.1)], *expected);
    }
    Ok(())
}

#[tokio::test]
async fn multi_candidate_placement_round_and_multi_offer_use_constant_queries() -> TestResult {
    let fleet = Fleet::new().await?;
    let small = fleet.pair_any("small").await?;
    let big = fleet.pair_any("big").await?;
    fleet.heartbeat(small, Some(free(8, 4))).await?;
    fleet.heartbeat(big, Some(free(64, 32))).await?;

    let specs: Vec<_> =
        (0..16).map(|idx| build(&format!("job-{idx:02}"))).collect::<Result<Vec<_>, _>>()?;
    let run = fleet.run(200, specs).await?;

    let recorder = StatementRecorder::start();
    let leased = fleet.ask(small).await?;
    let queries_for_16_candidates_and_4_offers = recorder.statement_count()?;
    assert_eq!(leased.as_ref().map(|(name, _)| name.as_str()), Some("job-04"));
    assert!(
        queries_for_16_candidates_and_4_offers <= 16,
        "expected constant query count for 16-candidate multi-offer round, got \
         {queries_for_16_candidates_and_4_offers}",
    );

    let (client, connection) =
        tokio_postgres::connect(fleet.test_database.url(), tokio_postgres::NoTls).await?;
    drop(tokio::spawn(connection));
    let offered: i64 = client
        .query_one(
            "SELECT count(*) FROM jobs
             WHERE run_id = $1 AND state = 'queued' AND offered_to_worker_id = $2
               AND offered_at IS NOT NULL",
            &[&*run, &*big],
        )
        .await?
        .get(0);
    assert_eq!(offered, 4, "four higher-ranked jobs must be offered to big in one batch");
    Ok(())
}

#[tokio::test]
async fn no_plan_gives_the_nix_daemon_more_memory_than_it_has() -> TestResult {
    for by_budget in [false, true] {
        let fleet = Fleet::new().await?;
        let homelab = fleet.homelab_2(NIX_DAEMON_LIMIT_MIB).await?;
        if by_budget {
            fleet.set_budget(homelab, 12, 12).await?;
        }
        for (seed, (name, memory_mib)) in (100..).zip(SIZES_OF_A_RUN) {
            fleet.measured(homelab, seed, name, on_main(memory_mib, 60)).await?;
        }
        let orders = [
            ["test", "clippy", "quickstartFlags", "server", "lint", "fmtRust"],
            ["clippy", "fmtRust", "quickstartFlags", "test", "lint", "server"],
            ["lint", "fmtRust", "server", "quickstartFlags", "clippy", "test"],
            ["quickstartFlags", "server", "test", "clippy", "fmtRust", "lint"],
            ["fmtRust", "test", "lint", "clippy", "server", "quickstartFlags"],
            ["server", "lint", "clippy", "fmtRust", "test", "quickstartFlags"],
        ];
        for (seed, order) in (200..).zip(orders) {
            let jobs = order.iter().map(|name| build(name)).collect::<Result<_, _>>()?;
            let run = fleet.run(seed, jobs).await?;
            let mut running = std::collections::VecDeque::new();
            let mut started = std::collections::BTreeSet::new();
            loop {
                let used = fleet.leased_mib(homelab).await?;
                let left = Free { memory_mib: NIX_DAEMON_LIMIT_MIB - used, ..free(0, 12) };
                fleet
                    .heartbeat_beside_daemon(homelab, left, limited(NIX_DAEMON_LIMIT_MIB)?)
                    .await?;
                let lane = database::queries::ci_runs::LeaseRequestLane::Build;
                if let Some(leased) = fleet.ask_lane(homelab, lane).await? {
                    let used = fleet.leased_mib(homelab).await?;
                    assert!(used <= NIX_DAEMON_ROOM_MIB, "{order:?} leased {used} MiB at once");
                    assert!(started.insert(leased.job.name.as_str().to_owned()));
                    running.push_back(leased);
                } else if let Some(oldest) = running.pop_front() {
                    fleet.advance(1);
                    fleet.finish(homelab, &oldest).await?;
                } else {
                    break;
                }
            }
            let expected = order.into_iter().filter(|&name| name != "test").map(str::to_owned);
            assert_eq!(started, expected.collect(), "{order:?}, by budget: {by_budget}");
            let position = order.iter().position(|&name| name == "test").ok_or("test is queued")?;
            assert_eq!(
                fleet.waits(run).await?[position].as_deref(),
                Some(
                    "homelab-2 can't run it: it needs 10.1 GiB, and the Nix daemon there has 9.0 \
                     GiB for builds"
                ),
            );
            fleet.cancel(run).await?;
        }
    }
    Ok(())
}

#[tokio::test]
async fn a_job_that_homelab_2_cannot_hold_goes_to_the_desktop() -> TestResult {
    let fleet = Fleet::new().await?;
    let homelab = fleet.homelab_2(NIX_DAEMON_LIMIT_MIB).await?;
    let desktop = fleet.pair_any("desktop").await?;
    fleet.heartbeat(desktop, Some(free(12, 12))).await?;
    fleet.measured(homelab, 100, "test", on_main(10_292, 60)).await?;
    fleet.measured(homelab, 101, "clippy", on_main(7_644, 60)).await?;
    fleet.measured(homelab, 102, "quickstartFlags", on_main(6_645, 60)).await?;
    let names = ["test", "clippy", "quickstartFlags"];
    let run = fleet.run(1, names.iter().map(|name| build(name)).collect::<Result<_, _>>()?).await?;

    let (name, _) = fleet.ask(homelab).await?.ok_or("homelab-2 has room for clippy")?;
    assert_eq!(name, "clippy");
    assert_eq!(fleet.leased_mib(homelab).await?, 7_644);
    let (name, _) = fleet.ask(desktop).await?.ok_or("the desktop has room for test")?;
    assert_eq!(name, "test");
    assert_eq!(fleet.ask(homelab).await?, None, "quickstartFlags waits for clippy's memory");
    let waits = fleet.waits(run).await?;
    assert_eq!(waits[..2], [None, None]);
    Ok(())
}

#[tokio::test]
async fn jobs_that_homelab_2_can_never_hold_do_not_block_what_it_can_run() -> TestResult {
    for by_budget in [false, true] {
        let fleet = Fleet::new().await?;
        let homelab = fleet.homelab_2(NIX_DAEMON_LIMIT_MIB).await?;
        if by_budget {
            fleet.set_budget(homelab, 12, 12).await?;
        }
        fleet.measured(homelab, 100, "test", on_main(10_292, 60)).await?;
        for seed in 0..u32::from(database::queries::ci_runs::BUDGET_CANDIDATE_SCAN_MAX) {
            fleet.run(200 + seed, vec![build("test")?]).await?;
        }
        let lint = fleet.run(300, vec![build("lint")?]).await?;
        fleet
            .run(301, vec![job("mutants", database::types::JobKind::Mutation, Vec::new())?])
            .await?;

        let (name, _) = fleet.ask(homelab).await?.ok_or("lint is behind 64 jobs named test")?;
        assert_eq!(name, "lint", "by budget: {by_budget}");
        fleet.cancel(lint).await?;
        fleet.lose_leases().await?;
        fleet.heartbeat_beside_daemon(homelab, free(10, 8), limited(NIX_DAEMON_LIMIT_MIB)?).await?;
        let (name, _) = fleet.ask(homelab).await?.ok_or("no job is left that it must run first")?;
        assert_eq!(name, "mutants", "by budget: {by_budget}");
    }
    Ok(())
}

#[tokio::test]
async fn a_job_waits_for_the_memory_of_the_nix_daemon_and_says_so() -> TestResult {
    let fleet = Fleet::new().await?;
    let homelab = fleet.homelab_2(NIX_DAEMON_LIMIT_MIB).await?;
    fleet.measured(homelab, 100, "clippy", on_main(7_644, 60)).await?;
    fleet.measured(homelab, 101, "quickstartFlags", on_main(6_645, 60)).await?;
    fleet.measured(homelab, 102, "fmtRust", on_main(300, 60)).await?;
    let names = ["clippy", "quickstartFlags", "fmtRust"];
    let run = fleet.run(1, names.iter().map(|name| build(name)).collect::<Result<_, _>>()?).await?;
    let lane = database::queries::ci_runs::LeaseRequestLane::Build;
    let clippy = fleet.ask_lane(homelab, lane).await?.ok_or("homelab-2 has room for clippy")?;
    assert_eq!(clippy.budget_footprint, None, "fixed slots leave the cores to nix.conf");

    assert_eq!(fleet.ask(homelab).await?, None, "fmtRust does not pass quickstartFlags");
    assert_eq!(
        fleet.waits(run).await?[1].as_deref(),
        Some("waiting for 6.5 GiB of the Nix daemon's memory on homelab-2"),
    );
    fleet.finish(homelab, &clippy).await?;
    let started = [fleet.ask(homelab).await?, fleet.ask(homelab).await?]
        .map(|leased| leased.map(|(name, _)| name));
    assert_eq!(started, [Some("quickstartFlags".to_owned()), Some("fmtRust".to_owned())]);
    Ok(())
}

#[tokio::test]
async fn jobs_without_a_measured_size_share_the_memory_of_the_nix_daemon() -> TestResult {
    let fleet = Fleet::new().await?;
    let homelab = fleet.homelab_2(4 * GIB).await?;
    let names = ["a", "b", "c"];
    fleet.run(1, names.iter().map(|name| build(name)).collect::<Result<_, _>>()?).await?;
    assert!(fleet.ask(homelab).await?.is_some());
    assert_eq!(fleet.leased_mib(homelab).await?, 1_536);
    assert!(fleet.ask(homelab).await?.is_some());
    assert_eq!(fleet.leased_mib(homelab).await?, 3 * GIB);
    assert_eq!(fleet.ask(homelab).await?, None);
    Ok(())
}

#[tokio::test]
async fn a_lost_job_does_not_wait_for_a_fallback_that_cannot_hold_it() -> TestResult {
    let fleet = Fleet::new().await?;
    let homelab = fleet.homelab_2(NIX_DAEMON_LIMIT_MIB).await?;
    let desktop = fleet.pair_any("desktop").await?;
    fleet.measured(homelab, 100, "test", on_main(10_292, 60)).await?;
    fleet.measured(homelab, 101, "clippy", on_main(7_644, 60)).await?;
    let heartbeats = async || -> TestResult {
        fleet.heartbeat(desktop, Some(free(60, 32))).await?;
        fleet.heartbeat_beside_daemon(homelab, free(10, 8), limited(NIX_DAEMON_LIMIT_MIB)?).await?;
        Ok(())
    };
    let lose_on_desktop = async |seed: u32, name: &str| -> Result<_, Box<dyn std::error::Error>> {
        heartbeats().await?;
        let run = fleet.run(seed, vec![build(name)?]).await?;
        assert_eq!(fleet.ask(desktop).await?.map(|(name, _)| name).as_deref(), Some(name));
        fleet.lose_leases().await?;
        heartbeats().await?;
        Ok(run)
    };

    let run = lose_on_desktop(1, "test").await?;
    assert_eq!(fleet.ask(homelab).await?, None);
    assert_eq!(fleet.ask(desktop).await?.map(|(name, _)| name).as_deref(), Some("test"));
    fleet.cancel(run).await?;
    fleet.lose_leases().await?;

    lose_on_desktop(2, "clippy").await?;
    assert_eq!(fleet.ask(desktop).await?, None, "homelab-2 can hold it, so it retries there");
    assert_eq!(fleet.ask(homelab).await?.map(|(name, _)| name).as_deref(), Some("clippy"));
    Ok(())
}

#[tokio::test]
async fn a_solo_daemon_kill_follows_the_step_across_retries_and_branches_for_thirty_days()
-> TestResult {
    let fleet = Fleet::new().await?;
    let home = fleet.homelab_2(NIX_DAEMON_LIMIT_MIB).await?;
    let step = || job("filters", database::types::JobKind::Step, vec![]);
    let run = fleet.run(1, vec![step()?]).await?;
    let lane = database::queries::ci_runs::LeaseRequestLane::Build;
    let first = fleet.ask_lane(home, lane).await?.ok_or("first build")?;
    assert_eq!(fleet.leased_mib(home).await?, 2 * GIB);
    let killed = database::queries::ci_runs::JobCompletion::OutOfMemory { summary_markdown: None };
    let outcome = fleet.complete(home, &first, killed, None).await?;
    let database::queries::ci_runs::CompleteJobOutcome::Requeued { retried, .. } = outcome else {
        return Err("expected automatic retry".into());
    };
    assert_eq!(retried.kind, database::types::RetryKind::Automatic);
    fleet.advance(8 * 60);
    fleet.heartbeat_beside_daemon(home, free(10, 8), limited(NIX_DAEMON_LIMIT_MIB)?).await?;
    assert_eq!(fleet.ask(home).await?, None);
    let waits = fleet.waits(run).await?;
    let reason = waits[0].as_deref().ok_or("waiting for a larger worker")?;
    assert!(reason.contains("killed for memory on homelab-2"), "{reason}");
    let other = fleet.pair_any("other").await?;
    for limit in [NIX_DAEMON_LIMIT_MIB, 8 * GIB] {
        fleet.heartbeat_beside_daemon(other, free(10, 8), limited(limit)?).await?;
        assert_eq!(fleet.ask(other).await?, None);
    }
    let desktop = fleet.pair_any("desktop").await?;
    fleet.heartbeat(desktop, Some(free(16, 12))).await?;
    let retry = fleet.ask_lane(desktop, lane).await?.ok_or("retry on desktop")?;
    let note = retry.job.placement.as_deref().ok_or("retry placement")?;
    assert!(note.contains("killed for memory on homelab-2"), "{note}");
    assert!(note.contains("only able worker"), "{note}");
    let resources = database::queries::ci_runs::JobAttemptResourceReport {
        usage: database::queries::job_resources::JobResourceUsage::try_from_raw(
            Some(608),
            Some(60_000),
            None,
            None,
        )?,
        from_cache: false,
    };
    let success = database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None };
    let outcome = fleet.complete(desktop, &retry, success, Some(resources)).await?;
    assert!(matches!(outcome, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));
    assert_eq!(fleet.expected_size("filters").await?.0, NIX_DAEMON_LIMIT_MIB);
    fleet.rerun(run).await?;
    assert_eq!(fleet.ask(home).await?, None);
    let manual = fleet.ask_lane(desktop, lane).await?.ok_or("manual rerun")?;
    fleet.finish(desktop, &manual).await?;
    fleet.run(2, vec![step()?]).await?;
    assert_eq!(fleet.ask(home).await?, None);
    fleet.advance(29 * 86_400);
    fleet.heartbeat_beside_daemon(home, free(10, 8), limited(NIX_DAEMON_LIMIT_MIB)?).await?;
    assert_eq!(fleet.ask(home).await?, None);
    fleet.advance(86_400);
    fleet.heartbeat_beside_daemon(home, free(10, 8), limited(NIX_DAEMON_LIMIT_MIB)?).await?;
    assert!(fleet.ask(home).await?.is_some());
    Ok(())
}

#[tokio::test]
async fn only_the_overlapping_lease_is_shared_even_if_the_limit_changes() -> TestResult {
    for remove_limit in [false, true] {
        let fleet = Fleet::new().await?;
        let home = fleet.homelab_2(NIX_DAEMON_LIMIT_MIB).await?;
        let lane = database::queries::ci_runs::LeaseRequestLane::Build;
        let run = fleet.run(1, vec![build("small")?]).await?;
        let first = fleet.ask_lane(home, lane).await?.ok_or("solo build")?;
        fleet.finish(home, &first).await?;
        fleet.rerun(run).await?;
        let retry = fleet.ask_lane(home, lane).await?.ok_or("rerun")?;
        assert_eq!(first.job.id, retry.job.id);
        assert_ne!(first.lease_id, retry.lease_id);
        if remove_limit {
            fleet.heartbeat(home, Some(free(10, 8))).await?;
        }
        fleet.run(2, vec![build("neighbour")?]).await?;
        let neighbour = fleet.ask_lane(home, lane).await?.ok_or("neighbour")?;
        fleet.finish(home, &neighbour).await?;
        let (client, connection) =
            tokio_postgres::connect(fleet.test_database.url(), tokio_postgres::NoTls).await?;
        drop(tokio::spawn(connection));
        let leases = client
            .query(
                "SELECT shared FROM job_daemon_leases WHERE job_id = $1 ORDER BY lease_id",
                &[&*first.job.id],
            )
            .await?;
        assert_eq!(leases.len(), 2);
        assert!(!leases[0].get::<_, bool>(0));
        assert!(leases[1].get::<_, bool>(0));
    }
    Ok(())
}

#[tokio::test]
async fn a_shared_daemon_kill_only_redirects_the_same_job() -> TestResult {
    let fleet = Fleet::new().await?;
    let home = fleet.homelab_2(NIX_DAEMON_LIMIT_MIB).await?;
    let lane = database::queries::ci_runs::LeaseRequestLane::Build;
    fleet.measured(home, 100, "large", on_main(7 * GIB, 60)).await?;
    fleet.run(1, vec![build("small")?]).await?;
    let small = fleet.ask_lane(home, lane).await?.ok_or("small")?;
    fleet.run(2, vec![build("large")?]).await?;
    let large = fleet.ask_lane(home, lane).await?.ok_or("large")?;
    fleet.finish(home, &large).await?;
    let killed = database::queries::ci_runs::JobCompletion::OutOfMemory { summary_markdown: None };
    let outcome = fleet.complete(home, &small, killed, None).await?;
    assert!(matches!(outcome, database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }));
    fleet.advance(8 * 60);
    assert_eq!(fleet.ask(home).await?, None);
    assert_eq!(fleet.expected_size("small").await?.0, 2 * GIB);
    let next = fleet.run(3, vec![build("small")?]).await?;
    let leased = fleet.ask_lane(home, lane).await?.ok_or("a different run can use homelab")?;
    assert_eq!(leased.job.run_id, next);
    let desktop = fleet.pair_any("desktop").await?;
    fleet.heartbeat(desktop, Some(free(16, 12))).await?;
    let retry = fleet.ask_lane(desktop, lane).await?.ok_or("retry")?;
    assert_eq!(retry.job.id, small.job.id);
    Ok(())
}

#[tokio::test]
async fn only_a_memory_failure_redirects_a_retry_by_setting() -> TestResult {
    for oom in [false, true] {
        let fleet = Fleet::new().await?;
        let home = fleet.homelab_2(NIX_DAEMON_LIMIT_MIB).await?;
        let mut step = job("filters", database::types::JobKind::Step, vec![])?;
        step.max_attempts = database::types::ci::MaxAttempts::try_new(4)?;
        step.spec_json = database::types::ci::JobSpecJson::try_new(
            serde_json::json!({"ci_toml_step": "filters", "retries": 3}),
        )?;
        fleet.run(1, vec![step]).await?;
        let lane = database::queries::ci_runs::LeaseRequestLane::Build;
        for _ in 0..2 {
            let leased = fleet.ask_lane(home, lane).await?.ok_or("automatic attempt")?;
            let failure =
                database::queries::ci_runs::JobCompletion::InfraFailed { summary_markdown: None };
            let outcome = fleet.complete(home, &leased, failure, None).await?;
            let database::queries::ci_runs::CompleteJobOutcome::Requeued { retried, .. } = outcome
            else {
                return Err("expected automatic retry".into());
            };
            assert_eq!(retried.kind, database::types::RetryKind::Automatic);
        }
        let third = fleet.ask_lane(home, lane).await?.ok_or("third build")?;
        let failure = if oom {
            database::queries::ci_runs::JobCompletion::OutOfMemory { summary_markdown: None }
        } else {
            database::queries::ci_runs::JobCompletion::InfraFailed { summary_markdown: None }
        };
        let outcome = fleet.complete(home, &third, failure, None).await?;
        let database::queries::ci_runs::CompleteJobOutcome::Requeued { retried, .. } = outcome
        else {
            return Err("expected retry by setting".into());
        };
        assert_eq!(retried.kind, database::types::RetryKind::Setting);
        assert_eq!(fleet.ask(home).await?.is_none(), oom);
    }
    Ok(())
}

#[tokio::test]
async fn a_restart_of_the_nix_daemon_does_not_lift_its_limit() -> TestResult {
    let fleet = Fleet::new().await?;
    let homelab = fleet.homelab_2(NIX_DAEMON_LIMIT_MIB).await?;
    let memory = async |report| -> Result<Option<(u32, u32)>, Box<dyn std::error::Error>> {
        let worker = fleet.heartbeat_beside_daemon(homelab, free(10, 8), report).await?;
        Ok(worker.nix_daemon_memory.map(|daemon| (daemon.limit_mib(), daemon.room_mib())))
    };
    let unreadable = database::queries::ci_workers::NixDaemonMemoryReport::Unreadable;
    let unlimited = database::queries::ci_workers::NixDaemonMemoryReport::Unlimited;
    assert_eq!(memory(unreadable).await?, Some((NIX_DAEMON_LIMIT_MIB, NIX_DAEMON_ROOM_MIB)));
    assert_eq!(memory(limited(2 * GIB)?).await?, Some((2 * GIB, 1_536)));
    assert_eq!(memory(unlimited).await?, None);
    assert_eq!(memory(unreadable).await?, None);
    Ok(())
}

#[tokio::test]
async fn a_build_that_compiled_nothing_does_not_make_a_job_small() -> TestResult {
    let fleet = Fleet::new().await?;
    let worker = fleet.pair_any("desktop").await?;
    let mut seeds = 100..;
    let mut sample = async |name: &str, sample: Sample| -> TestResult {
        let seed = seeds.next().ok_or("seeds never end")?;
        fleet.measured(worker, seed, name, sample).await
    };
    for _ in 0..20 {
        sample("server", on_main(262, 12)).await?;
    }
    assert_eq!(fleet.expected_size("server").await?, (262, 1_000));

    for _ in 0..3 {
        sample("server", on_pull_request(200, 10)).await?;
        let full = Sample { cores_millicores: 5_900, ..on_pull_request(8_973, 1_427) };
        sample("server", full).await?;
    }
    assert_eq!(fleet.expected_size("server").await?, (8_973, 5_900));

    for _ in 0..2 {
        sample("clippy", on_main(7_644, 1_000)).await?;
    }
    for _ in 0..10 {
        sample("clippy", on_pull_request(100, 1_200)).await?;
    }
    assert_eq!(
        fleet.expected_size("clippy").await?,
        (7_644, 1_000),
        "a pull request can't make a job of the default branch smaller",
    );

    sample("lint", on_main(4_000, 900)).await?;
    for _ in 0..19 {
        sample("lint", on_main(150, 5)).await?;
    }
    assert_eq!(fleet.expected_size("lint").await?, (4_000, 1_000));
    Ok(())
}

#[tokio::test]
async fn homelab_2_downloads_a_job_that_it_could_never_build() -> TestResult {
    let fleet = Fleet::new().await?;
    let homelab = fleet.homelab_2(NIX_DAEMON_LIMIT_MIB).await?;
    fleet.measured(homelab, 100, "test", on_main(10_292, 60)).await?;
    let spec = serde_json::json!({ "cache_status": "cached" });
    let cached = database::queries::ci_runs::NewJobSpec {
        spec_json: database::types::ci::JobSpecJson::try_new(spec)?,
        ..build("test")?
    };
    let run = fleet.run(1, vec![cached]).await?;
    assert_eq!(
        fleet.waits(run).await?,
        [Some("waiting for next worker poll on homelab-2".to_owned())]
    );

    let lane = database::queries::ci_runs::LeaseRequestLane::CachedBuild;
    let leased = fleet.ask_lane(homelab, lane).await?.ok_or("a download needs no memory")?;
    assert_eq!(leased.job.name.as_str(), "test");
    Ok(())
}

fn sized_fuzz(
    name: &str,
) -> Result<database::queries::ci_runs::NewJobSpec, Box<dyn std::error::Error>> {
    let size = serde_json::json!({ "cpu_millicores": 2_000, "memory_mib": 4 * GIB });
    Ok(database::queries::ci_runs::NewJobSpec {
        spec_json: database::types::ci::JobSpecJson::try_new(size)?,
        ..job(name, database::types::JobKind::Fuzz, vec![])?
    })
}

#[tokio::test]
async fn a_ready_job_counts_only_the_jobs_of_its_own_queue() -> TestResult {
    let fleet = Fleet::new().await?;
    let homelab = fleet.pair_any("homelab-2").await?;
    let spec = serde_json::json!({ "cache_status": "cached" });
    let cached = database::queries::ci_runs::NewJobSpec {
        spec_json: database::types::ci::JobSpecJson::try_new(spec)?,
        ..build("cached")?
    };
    let poll = Some("waiting for next worker poll on homelab-2".to_owned());
    let mixed = fleet.run(1, vec![cached, build("first")?]).await?;
    assert_eq!(fleet.waits(mixed).await?, [poll.clone(), poll.clone()]);

    let other = fleet.run(2, vec![build("second")?]).await?;
    let shared = Some(
        "waiting with 1 other ready job of the same or higher priority for homelab-2".to_owned(),
    );
    assert_eq!(fleet.waits(mixed).await?, [poll.clone(), shared.clone()]);
    assert_eq!(fleet.waits(other).await?, [shared]);

    assert!(fleet.ask(homelab).await?.is_some());
    let waits = [fleet.waits(mixed).await?, fleet.waits(other).await?].concat();
    assert_eq!(waits.iter().filter(|wait| **wait == poll).count(), 2);
    assert_eq!(waits.iter().filter(|wait| wait.is_none()).count(), 1);
    Ok(())
}

#[tokio::test]
async fn a_batch_job_waits_behind_ci_and_for_the_batch_slot_but_not_for_a_ci_slot() -> TestResult {
    let fleet = Fleet::new().await?;
    let homelab = fleet.pair_any("homelab-2").await?;
    let builds = ["one", "two", "three", "four"].map(build);
    let builds = builds.into_iter().collect::<Result<Vec<_>, _>>()?;
    fleet.run(1, builds).await?;
    let fuzz = fleet.run(2, vec![sized_fuzz("fuzz:first")?]).await?;
    assert_eq!(
        fleet.waits(fuzz).await?,
        [Some("waiting behind 4 ready CI jobs for homelab-2".to_owned())]
    );
    for _ in 0..4 {
        let (name, _) = fleet.ask(homelab).await?.ok_or("a build goes first")?;
        assert!(!name.starts_with("fuzz:"), "CI goes before batch jobs: {name}");
    }

    assert_eq!(
        fleet.waits(fuzz).await?,
        [Some("waiting for next worker poll on homelab-2".to_owned())],
        "a batch job has a slot of its own beside the full CI slots",
    );
    let (name, _) = fleet.ask(homelab).await?.ok_or("the batch slot is free")?;
    assert_eq!(name, "fuzz:first");

    let next = fleet.run(3, vec![sized_fuzz("fuzz:second")?]).await?;
    assert_eq!(fleet.ask(homelab).await?, None);
    assert_eq!(fleet.waits(next).await?, [Some("no free batch slot on homelab-2".to_owned())]);
    Ok(())
}

#[tokio::test]
async fn an_owner_budget_without_fresh_headroom_or_a_size_keeps_batch_jobs_waiting() -> TestResult {
    let fleet = Fleet::new().await?;
    let desktop = fleet.pair_any("desktop").await?;
    let away = database::types::WorkerOwnerBudget::Away;
    fleet.heartbeat_for_owner(desktop, free(32, 16), away, (16, 32)).await?;
    let unsized_run =
        fleet.run(1, vec![job("fuzz:unsized", database::types::JobKind::Fuzz, vec![])?]).await?;
    assert_eq!(fleet.ask(desktop).await?, None);
    assert_eq!(
        fleet.waits(unsized_run).await?,
        [Some("desktop: its owner's budget needs a job that states its size".to_owned())]
    );

    let sized_run = fleet.run(2, vec![sized_fuzz("fuzz:sized")?]).await?;
    fleet.advance(31);
    assert_eq!(fleet.ask(desktop).await?, None);
    assert_eq!(
        fleet.waits(sized_run).await?,
        [Some("desktop: how much of its owner's budget is free is unknown".to_owned())]
    );

    fleet.heartbeat_for_owner(desktop, free(32, 16), away, (16, 32)).await?;
    let (name, _) = fleet.ask(desktop).await?.ok_or("the budget has room for the sized job")?;
    assert_eq!(name, "fuzz:sized");
    Ok(())
}

#[tokio::test]
async fn a_worker_never_leases_a_batch_job_larger_than_its_batch_lane() -> TestResult {
    let fleet = Fleet::new().await?;
    let homelab = fleet.pair_any("homelab-2").await?;
    let desktop = fleet.pair_any("desktop").await?;
    let set_lane = |worker: database::types::WorkerId, max_cpu: i32, max_mem: i32| {
        let pool = fleet.pool.clone();
        async move {
            let hw = hardware()?;
            let caps = capabilities().with_batch_lane(database::types::ci::BatchLaneCapacity {
                max_cpu_millicores: database::types::PositiveInteger::try_from(max_cpu)?,
                max_memory_mib: database::types::PositiveInteger::try_from(max_mem)?,
            });
            let report =
                database::queries::ci_workers::WorkerBudgetReport::Supported { limit: None };
            let daemon = database::queries::ci_workers::NixDaemonMemoryReport::Unlimited;
            let outcome = pool
                .write(async |connection| {
                    database::queries::ci_workers::heartbeat_with_gate_and_budget(
                        connection, worker, hw, caps, true, None, None, None, report, daemon, None,
                    )
                    .await
                })
                .await?;
            assert!(matches!(
                outcome,
                database::queries::ci_workers::HeartbeatOutcome::Recorded(_)
            ));
            Ok::<_, Box<dyn std::error::Error>>(())
        }
    };
    set_lane(homelab, 2_000, 1_536).await?;
    set_lane(desktop, 24_000, 40_960).await?;

    let mut mutants = job("mutation:garimpo-mutants", database::types::JobKind::Mutation, vec![])?;
    mutants.spec_json = database::types::ci::JobSpecJson::try_new(
        serde_json::json!({ "cpu_millicores": 8_000, "memory_mib": 4_096 }),
    )?;
    let mut fuzz = job("fuzz:parser", database::types::JobKind::Fuzz, vec![])?;
    fuzz.spec_json = database::types::ci::JobSpecJson::try_new(
        serde_json::json!({ "cpu_millicores": 1_000, "memory_mib": 1_024 }),
    )?;

    let mutation_run = fleet.run(1, vec![mutants]).await?;
    let _fuzz_run = fleet.run(2, vec![fuzz]).await?;

    let homelab_first = fleet.ask(homelab).await?.map(|(name, _)| name);
    assert_eq!(
        homelab_first.as_deref(),
        Some("fuzz:parser"),
        "homelab-2 skips the 4096 MiB mutation job and leases the smaller fuzz job",
    );
    assert_eq!(
        fleet.ask(homelab).await?,
        None,
        "homelab-2 must never lease a batch job exceeding its batch lane",
    );

    fleet
        .update(
            desktop,
            database::queries::ci_workers::WorkerUpdate {
                paused: Some(true),
                ..Default::default()
            },
        )
        .await?;
    let waits = fleet.waits(mutation_run).await?;
    assert_eq!(waits, [Some("desktop is paused by an operator".to_owned())]);

    let mut pinned = job(
        "mutation:pinned-homelab",
        database::types::JobKind::Mutation,
        vec!["homelab-2".to_owned()],
    )?;
    pinned.spec_json = database::types::ci::JobSpecJson::try_new(
        serde_json::json!({ "cpu_millicores": 8_000, "memory_mib": 4_096 }),
    )?;
    let pinned_run = fleet.run(3, vec![pinned]).await?;
    assert_eq!(
        fleet.waits(pinned_run).await?,
        [Some(
            "homelab-2: its batch lane (2000m CPU, 1536 MiB) is below 8000m CPU and 4096 MiB"
                .to_owned()
        )],
    );

    fleet
        .update(
            desktop,
            database::queries::ci_workers::WorkerUpdate {
                paused: Some(false),
                ..Default::default()
            },
        )
        .await?;
    assert_eq!(
        fleet.ask(desktop).await?.map(|(name, _)| name).as_deref(),
        Some("mutation:garimpo-mutants"),
    );

    let mut cpu_only =
        job("mutation:cpu-only", database::types::JobKind::Mutation, vec!["homelab-2".to_owned()])?;
    cpu_only.spec_json = database::types::ci::JobSpecJson::try_new(
        serde_json::json!({ "cpu_millicores": 4_000, "memory_mib": 1_024 }),
    )?;
    let cpu_run = fleet.run(4, vec![cpu_only]).await?;
    assert_eq!(
        fleet.waits(cpu_run).await?,
        [Some("homelab-2: its batch lane (2000m CPU) is below 4000m CPU".to_owned())],
    );

    let mut mem_only =
        job("mutation:mem-only", database::types::JobKind::Mutation, vec!["homelab-2".to_owned()])?;
    mem_only.spec_json = database::types::ci::JobSpecJson::try_new(
        serde_json::json!({ "cpu_millicores": 1_000, "memory_mib": 2_048 }),
    )?;
    let mem_run = fleet.run(5, vec![mem_only]).await?;
    assert_eq!(
        fleet.waits(mem_run).await?,
        [Some("homelab-2: its batch lane (1536 MiB) is below 2048 MiB".to_owned())],
    );

    let mut huge = job(
        "mutation:huge-overflow",
        database::types::JobKind::Mutation,
        vec!["homelab-2".to_owned()],
    )?;
    huge.spec_json = database::types::ci::JobSpecJson::try_new(serde_json::from_str(
        r#"{"cpu_millicores": 1000, "memory_mib": 1e30}"#,
    )?)?;
    let _huge_run = fleet.run(6, vec![huge]).await?;
    assert_eq!(
        fleet.ask(homelab).await?,
        None,
        "overflowing numeric memory_mib must fail closed against batch lane limits",
    );
    Ok(())
}
