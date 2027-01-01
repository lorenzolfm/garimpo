type TestResult = Result<(), Box<dyn std::error::Error>>;
type Spec = database::queries::ci_runs::NewJobSpec;

const MAIN: &str = "refs/heads/main";
const EVALUATIONS: database::queries::ci_runs::LeaseRequestLane =
    database::queries::ci_runs::LeaseRequestLane::NixEval;
const BUILDS: database::queries::ci_runs::LeaseRequestLane =
    database::queries::ci_runs::LeaseRequestLane::Build;

struct Bench {
    test_database: database::testing::TestDatabase,
    pool: database::Pool,
    project: database::types::ProjectId,
    worker: database::types::WorkerId,
}

#[derive(Clone)]
struct Settings {
    trusted: &'static str,
    cache: Option<&'static str>,
    reuse: bool,
}

const SETTINGS: Settings = Settings { trusted: "owner", cache: None, reuse: true };

fn key(seed: u8) -> database::types::Sha256Digest {
    database::types::Sha256Digest::from([seed; 32])
}

fn spec(
    name: &str,
    kind: database::types::JobKind,
    needs: &[&str],
    json: serde_json::Value,
    seed: u8,
) -> Result<Spec, Box<dyn std::error::Error>> {
    let name = database::types::JobName::try_from(name)?;
    let needs = needs.iter().map(|need| (*need).to_owned()).collect();
    let depends_on = database::types::ci::JobDependencies::parse(needs, &name)?;
    Ok(Spec {
        name,
        kind,
        depends_on,
        required_arch: database::types::WorkerArch::X86_64,
        required_labels: database::types::ci::Labels::empty(),
        spec_json: database::types::ci::JobSpecJson::try_new(json)?,
        max_attempts: database::types::ci::MaxAttempts::try_new(1)?,
        matrix: None,
        reuse_key: Some(key(seed)),
    })
}

fn check(name: &str, seed: u8) -> Result<Spec, Box<dyn std::error::Error>> {
    let json = serde_json::json!({ "flake_attr": name, "cache_status": "not_built" });
    spec(name, database::types::JobKind::NixBuild, &[], json, seed)
}

fn step(name: &str, needs: &[&str], seed: u8) -> Result<Spec, Box<dyn std::error::Error>> {
    let json = serde_json::json!({ "ci_toml_step": name });
    spec(name, database::types::JobKind::Step, needs, json, seed)
}

fn jobs() -> Result<Vec<Spec>, Box<dyn std::error::Error>> {
    Ok(vec![check("test", 1)?, step("lint", &["test"], 2)?])
}

fn tree(seed: u8) -> Result<database::types::GitTree, Box<dyn std::error::Error>> {
    Ok(database::types::GitTree::try_from(format!("{seed:040x}"))?)
}

fn declared(
    settings: &Settings,
) -> Result<database::queries::ci_projects::DeclaredProjects, Box<dyn std::error::Error>> {
    let authors = database::types::ci::TrustedAuthors::parse(vec![settings.trusted.to_owned()])?;
    let project = database::queries::ci_projects::DeclaredProject {
        slug: database::types::ProjectSlug::try_from("garimpo")?,
        github_owner: database::types::GithubLogin::try_from("owner")?,
        github_repo: database::types::GithubRepoName::try_from("garimpo")?,
        github_repo_id: database::queries::ci_projects::DeclaredGithubRepoId::Explicit(
            database::types::PositiveBigint::try_from(42)?,
        ),
        installation: database::queries::ci_projects::DeclaredInstallation::Explicit(
            database::types::PositiveBigint::try_from(99)?,
        ),
        default_branch: database::types::NonEmptyText::try_from("main".to_owned())?,
        visibility: database::types::ProjectVisibility::Private,
        mode: database::types::ProjectMode::Gate,
        trust_policy: database::types::ci::TrustPolicy::trusted_only(authors),
        default_labels: database::types::ci::Labels::empty(),
        config_override_toml: None,
        cache_name: settings
            .cache
            .map(database::types::nix_cache::NixCacheName::parse)
            .transpose()?,
        cache_push_branches: database::types::ci::CachePushBranches::default(),
        hold_bot_pull_requests: false,
        before_merge_check: false,
        raise_pull_requests: false,
        reuse_pull_request_results: settings.reuse,
        enabled: true,
    };
    database::queries::ci_projects::DeclaredProjects::try_new(vec![project])
        .map_err(|error| format!("{error:?}").into())
}

async fn pair(
    pool: &database::Pool,
) -> Result<database::types::WorkerId, Box<dyn std::error::Error>> {
    let digest = |kind: &str| {
        database::types::ci::CiTokenDigest::from_token_bytes(format!("{kind}-token").as_bytes())
    };
    let ttl = database::queries::ci_workers::PairingTokenTtl::try_new(
        std::time::Duration::from_mins(10),
    )?;
    pool.write(async |connection| {
        database::queries::ci_workers::create_pairing_token(
            connection,
            &digest("pair"),
            &database::types::ci::Labels::empty(),
            &database::types::ci::CodeRule::AnyRun,
            None,
            ttl,
        )
        .await
    })
    .await?;
    let input = database::queries::ci_workers::PairWorkerInput {
        pairing_token_digest: digest("pair"),
        worker_token_digest: digest("bearer"),
        name: database::types::WorkerName::try_from("homelab-2")?,
        target: database::types::ci::WorkerTarget::X86_64Linux,
        hardware: database::queries::ci_workers::WorkerHardware {
            cpu_cores: database::types::PositiveInteger::try_from(32)?,
            memory_mib: database::types::PositiveInteger::try_from(65_536)?,
            disk_free_mib: database::types::NonNegativeBigint::try_from(200_000)?,
        },
        capabilities: database::types::ci::WorkerCapabilities::new(
            database::types::ci::NixCapability::Available { eval_jobs: true },
            true,
            false,
        ),
        labels: database::types::ci::Labels::empty(),
        max_concurrency: database::types::ci::MaxConcurrency::try_new(4)?,
        accepting_work: true,
        budget: None,
        supports_budget_leasing: false,
    };
    let paired = pool
        .write(async |connection| {
            database::queries::ci_workers::pair_worker(connection, &input).await
        })
        .await?;
    let database::queries::ci_workers::PairWorkerOutcome::Paired(worker) = paired else {
        return Err(format!("expected paired worker, got {paired:?}").into());
    };
    Ok(worker.id)
}

impl Bench {
    async fn new(settings: &Settings) -> Result<Self, Box<dyn std::error::Error>> {
        let test_database = database::testing::test_database().await;
        let pool = database::testing::pool(
            test_database.url(),
            std::num::NonZeroU16::new(4).ok_or("four connections")?,
            database::WaitTimeout::new(std::time::Duration::from_secs(10)).ok_or("ten seconds")?,
        )?;
        let worker = pair(&pool).await?;
        let project = reconcile(&pool, settings).await?;
        Ok(Self { test_database, pool, project, worker })
    }

    async fn set(&self, settings: &Settings) -> TestResult {
        assert_eq!(reconcile(&self.pool, settings).await?, self.project);
        Ok(())
    }

    async fn client(&self) -> Result<tokio_postgres::Client, Box<dyn std::error::Error>> {
        let (client, connection) =
            tokio_postgres::connect(self.test_database.url(), tokio_postgres::NoTls).await?;
        drop(tokio::spawn(connection));
        Ok(client)
    }

    async fn create(
        &self,
        seed: u32,
        trigger: database::queries::ci_runs::RunTrigger,
        ref_name: &str,
        actor: &str,
    ) -> Result<database::types::RunId, Box<dyn std::error::Error>> {
        let json = serde_json::json!({});
        let mut eval = spec("nix-eval", database::types::JobKind::NixEval, &[], json, 0)?;
        eval.reuse_key = None;
        let by_webhook = trigger.event().is_github_webhook();
        let input = database::queries::ci_runs::CreateRunInput {
            project_id: self.project,
            trigger,
            ref_name: database::types::GitRefName::try_from(ref_name)?,
            head_sha: format!("{seed:040x}").parse()?,
            actor: database::types::GithubActor::try_from(actor)?,
            jobs: vec![eval],
        };
        let run_id = self
            .pool
            .write(async |connection| {
                if by_webhook {
                    match database::queries::ci_runs::create_webhook_run(connection, &input).await?
                    {
                        database::queries::ci_runs::CreateWebhookRunOutcome::Created(run) => {
                            Ok(Ok(run.run.id))
                        },
                        other => Ok(Err(format!("expected Created, got {other:?}"))),
                    }
                } else {
                    match database::queries::ci_runs::create_run(connection, &input).await? {
                        database::queries::ci_runs::CreateRunOutcome::Created(run) => {
                            Ok(Ok(run.run.id))
                        },
                        other => Ok(Err(format!("expected Created, got {other:?}"))),
                    }
                }
            })
            .await??;
        Ok(run_id)
    }

    async fn start(
        &self,
        lane: database::queries::ci_runs::LeaseRequestLane,
    ) -> Result<Option<Box<database::queries::ci_runs::LeasedJob>>, Box<dyn std::error::Error>>
    {
        let ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))?;
        let outcome = self
            .pool
            .write(async |connection| {
                database::queries::ci_runs::lease_next_job_in_lane(
                    connection,
                    self.worker,
                    ttl,
                    lane,
                )
                .await
            })
            .await?;
        let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = outcome else {
            return Ok(None);
        };
        let (job, lease) = (leased.job.id, leased.lease_id);
        let renewed = self
            .pool
            .write(async |connection| {
                database::queries::ci_runs::renew_lease(
                    connection,
                    self.worker,
                    job,
                    lease,
                    ttl,
                    true,
                )
                .await
            })
            .await?;
        assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
        Ok(Some(leased))
    }

    async fn report(
        &self,
        eval: &database::queries::ci_runs::LeasedJob,
        head_tree: Option<&database::types::GitTree>,
        jobs: &[Spec],
    ) -> Result<database::queries::ci_runs::ReportEvalJobsOutcome, Box<dyn std::error::Error>> {
        assert_eq!(eval.job.kind, database::types::JobKind::NixEval);
        Ok(self
            .pool
            .write(async |connection| {
                database::queries::ci_runs::report_eval_jobs(
                    connection,
                    self.worker,
                    eval.job.id,
                    eval.lease_id,
                    head_tree,
                    jobs,
                )
                .await
            })
            .await?)
    }

    async fn succeed(&self, leased: &database::queries::ci_runs::LeasedJob) -> TestResult {
        let completed = self
            .pool
            .write(async |connection| {
                database::queries::ci_runs::complete_job(
                    connection,
                    self.worker,
                    leased.job.id,
                    leased.lease_id,
                    &database::queries::ci_runs::JobCompletion::Succeeded {
                        summary_markdown: None,
                    },
                    None,
                )
                .await
            })
            .await?;
        assert!(matches!(
            completed,
            database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
        ));
        Ok(())
    }

    async fn evaluate(&self, head_tree: u8, jobs: &[Spec]) -> TestResult {
        let eval = self.start(EVALUATIONS).await?.ok_or("the evaluation is queued")?;
        let reported = self.report(&eval, Some(&tree(head_tree)?), jobs).await?;
        assert!(matches!(
            reported,
            database::queries::ci_runs::ReportEvalJobsOutcome::Inserted { .. }
        ));
        self.succeed(&eval).await
    }

    async fn work(&self) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let mut names = Vec::new();
        while let Some(leased) = self.start(BUILDS).await? {
            names.push(leased.job.name.as_str().to_owned());
            self.succeed(&leased).await?;
        }
        Ok(names)
    }

    async fn open_pull_request(
        &self,
        seed: u32,
        sender_is_bot: bool,
    ) -> Result<database::types::RunId, Box<dyn std::error::Error>> {
        let trigger = database::queries::ci_runs::RunTrigger::PullRequest {
            sender_is_bot: Some(sender_is_bot),
            pr_number: database::types::PositiveInteger::try_from(7)?,
            base_sha: "a".repeat(40).parse()?,
        };
        self.create(seed, trigger, "refs/pull/7/head", "owner").await
    }

    async fn pull_request(
        &self,
        seed: u32,
        head_tree: u8,
        jobs: &[Spec],
    ) -> Result<database::types::RunId, Box<dyn std::error::Error>> {
        let run = self.open_pull_request(seed, false).await?;
        self.evaluate(head_tree, jobs).await?;
        assert_eq!(self.work().await?.len(), jobs.len());
        let state = self.read(run).await?.run.lifecycle.state();
        assert_eq!(state, database::types::RunState::Succeeded);
        Ok(run)
    }

    async fn push(
        &self,
        seed: u32,
        ref_name: &str,
        head_tree: u8,
        jobs: &[Spec],
    ) -> Result<database::types::RunId, Box<dyn std::error::Error>> {
        let trigger = database::queries::ci_runs::RunTrigger::Push { base_sha: None };
        let run = self.create(seed, trigger, ref_name, "owner").await?;
        self.evaluate(head_tree, jobs).await?;
        Ok(run)
    }

    async fn read(
        &self,
        run: database::types::RunId,
    ) -> Result<database::queries::ci_runs::RunWithJobs, Box<dyn std::error::Error>> {
        Ok(self
            .pool
            .read(async |connection| database::queries::ci_runs::get_run(connection, run).await)
            .await?
            .ok_or("run not found")?)
    }

    async fn reused(
        &self,
        run: database::types::RunId,
    ) -> Result<Vec<(String, database::types::RunId)>, Box<dyn std::error::Error>> {
        let found = self.read(run).await?;
        Ok(found
            .jobs
            .iter()
            .filter_map(|job| match job.lifecycle {
                database::queries::ci_runs::JobLifecycle::Reused { source_run_id, .. } => {
                    Some((job.name.as_str().to_owned(), source_run_id))
                },
                _ => None,
            })
            .collect())
    }
}

async fn reconcile(
    pool: &database::Pool,
    settings: &Settings,
) -> Result<database::types::ProjectId, Box<dyn std::error::Error>> {
    let declared = declared(settings)?;
    let outcome = pool
        .write(async |connection| {
            database::queries::ci_projects::reconcile_git_projects(connection, &declared).await
        })
        .await?;
    let database::queries::ci_projects::ReconcileGitProjectsOutcome::Reconciled {
        upserted, ..
    } = outcome
    else {
        return Err(format!("expected Reconciled, got {outcome:?}").into());
    };
    Ok(upserted[0].id)
}

#[tokio::test]
async fn a_push_takes_the_results_that_its_pull_request_got() -> TestResult {
    let bench = Bench::new(&SETTINGS).await?;
    bench.pull_request(1, 1, &jobs()?).await?;
    let latest = bench.pull_request(2, 1, &jobs()?).await?;
    let push = bench.push(3, MAIN, 1, &jobs()?).await?;

    let from_latest = [("test".to_owned(), latest), ("lint".to_owned(), latest)];
    assert_eq!(bench.reused(push).await?, from_latest);
    assert_eq!(bench.work().await?, Vec::<String>::new());
    let run = bench.read(push).await?;
    assert_eq!(run.run.lifecycle.state(), database::types::RunState::Succeeded);

    let again = bench.push(4, MAIN, 1, &jobs()?).await?;
    assert_eq!(bench.reused(again).await?, from_latest, "a reused result is never a source");
    Ok(())
}

#[tokio::test]
async fn only_the_same_job_on_the_same_tree_is_reused() -> TestResult {
    let bench = Bench::new(&SETTINGS).await?;
    let source = bench.pull_request(1, 1, &jobs()?).await?;

    let other_tree = bench.push(2, MAIN, 2, &jobs()?).await?;
    assert_eq!(bench.reused(other_tree).await?, []);
    assert_eq!(bench.work().await?, ["test", "lint"]);

    let changed = [check("test", 1)?, step("lint", &["test"], 3)?];
    let changed_definition = bench.push(3, MAIN, 1, &changed).await?;
    assert_eq!(bench.reused(changed_definition).await?, [("test".to_owned(), source)]);
    assert_eq!(bench.work().await?, ["lint"]);

    let mut other_arch = check("test", 1)?;
    other_arch.required_arch = database::types::WorkerArch::Aarch64;
    let other_arch = bench.push(4, MAIN, 1, &[other_arch]).await?;
    assert_eq!(bench.reused(other_arch).await?, []);

    let mut without_key = check("test", 1)?;
    without_key.reuse_key = None;
    let without_key = bench.push(5, MAIN, 1, &[without_key]).await?;
    assert_eq!(bench.reused(without_key).await?, []);
    Ok(())
}

#[tokio::test]
async fn a_job_with_secrets_and_the_jobs_behind_it_always_run() -> TestResult {
    let bench = Bench::new(&SETTINGS).await?;
    let plain = [step("deploy", &[], 1)?, step("smoke", &["deploy"], 2)?, step("lint", &[], 3)?];
    let source = bench.pull_request(1, 1, &plain).await?;
    let secret = serde_json::json!({ "ci_toml_step": "deploy", "secrets": ["TOKEN"] });
    let deploy = spec("deploy", database::types::JobKind::Step, &[], secret, 1)?;
    let push = bench.push(2, MAIN, 1, &[deploy, plain[1].clone(), plain[2].clone()]).await?;
    assert_eq!(bench.reused(push).await?, [("lint".to_owned(), source)]);
    Ok(())
}

#[tokio::test]
async fn a_result_of_an_untrusted_run_is_never_reused() -> TestResult {
    let bench = Bench::new(&SETTINGS).await?;
    bench.pull_request(1, 1, &jobs()?).await?;

    bench.set(&Settings { trusted: "someone-else", ..SETTINGS }).await?;
    let untrusted_author = bench.push(2, MAIN, 1, &jobs()?).await?;
    assert_eq!(bench.reused(untrusted_author).await?, []);
    assert_eq!(bench.work().await?, ["test", "lint"]);

    bench.set(&SETTINGS).await?;
    let trusted_author = bench.push(3, MAIN, 1, &jobs()?).await?;
    assert_eq!(bench.reused(trusted_author).await?.len(), 2);

    let approved = bench.open_pull_request(4, true).await?;
    let released = bench
        .pool
        .write(async |connection| {
            let held = database::queries::ci_runs::hold_pending_bot_runs(connection, bench.project)
                .await?;
            assert_eq!(held.len(), 1);
            let start = database::queries::ci_runs::HeldRunStart::ByPerson;
            database::queries::ci_runs::release_held_run(connection, approved, start).await
        })
        .await?;
    assert!(released.is_some());
    bench.evaluate(2, &jobs()?).await?;
    assert_eq!(bench.work().await?, ["test", "lint"]);
    let approved_by_hand = bench.push(5, MAIN, 2, &jobs()?).await?;
    assert_eq!(bench.reused(approved_by_hand).await?, []);
    Ok(())
}

#[tokio::test]
async fn only_a_push_to_the_default_branch_reuses_results() -> TestResult {
    let bench = Bench::new(&SETTINGS).await?;
    bench.pull_request(1, 1, &jobs()?).await?;

    let branch = bench.push(2, "refs/heads/release", 1, &jobs()?).await?;
    assert_eq!(bench.reused(branch).await?, []);
    assert_eq!(bench.work().await?, ["test", "lint"]);

    let manual = database::queries::ci_runs::RunTrigger::Manual {
        base_sha: None,
        inputs: database::types::ci::RunInputs::empty(),
    };
    let manual = bench.create(3, manual, MAIN, "owner").await?;
    bench.evaluate(1, &jobs()?).await?;
    assert_eq!(bench.reused(manual).await?, []);
    assert_eq!(bench.work().await?, ["test", "lint"]);

    bench.set(&Settings { reuse: false, ..SETTINGS }).await?;
    let turned_off = bench.push(4, MAIN, 1, &jobs()?).await?;
    assert_eq!(bench.reused(turned_off).await?, []);
    Ok(())
}

#[tokio::test]
async fn a_project_with_a_cache_builds_again_to_publish() -> TestResult {
    let bench = Bench::new(&Settings { cache: Some("garimpo"), ..SETTINGS }).await?;
    let jobs = [check("test", 1)?, step("after-test", &["test"], 2)?, step("lint", &[], 3)?];
    let source = bench.pull_request(1, 1, &jobs).await?;
    let push = bench.push(2, MAIN, 1, &jobs).await?;
    assert_eq!(bench.reused(push).await?, [("lint".to_owned(), source)]);
    assert_eq!(bench.work().await?, ["test", "after-test"]);
    Ok(())
}

#[tokio::test]
async fn rerunning_all_jobs_repeats_the_reused_ones() -> TestResult {
    let bench = Bench::new(&SETTINGS).await?;
    bench.pull_request(1, 1, &jobs()?).await?;
    let push = bench.push(2, MAIN, 1, &jobs()?).await?;
    assert_eq!(bench.reused(push).await?.len(), 2);

    let mode = database::queries::ci_runs::RerunRunMode::All;
    let outcome = bench
        .pool
        .write(async |connection| {
            database::queries::ci_runs::rerun_run(connection, push, mode).await
        })
        .await?;
    assert!(matches!(outcome, database::queries::ci_runs::RerunRunOutcome::Requeued(_)));
    let eval = bench.start(EVALUATIONS).await?.ok_or("the evaluation runs again")?;
    let mut now_built = jobs()?;
    now_built[0].spec_json = database::types::ci::JobSpecJson::try_new(
        serde_json::json!({ "flake_attr": "test", "cache_status": "local" }),
    )?;
    let reported = bench.report(&eval, Some(&tree(1)?), &now_built).await?;
    assert!(
        matches!(
            reported,
            database::queries::ci_runs::ReportEvalJobsOutcome::AlreadyReported { .. }
        ),
        "got {reported:?}"
    );
    bench.succeed(&eval).await?;
    assert_eq!(bench.work().await?, ["test", "lint"]);
    assert_eq!(bench.reused(push).await?, []);
    let state = bench.read(push).await?.run.lifecycle.state();
    assert_eq!(state, database::types::RunState::Succeeded);
    Ok(())
}

#[tokio::test]
async fn the_database_accepts_only_a_result_of_the_same_job() -> TestResult {
    let bench = Bench::new(&SETTINGS).await?;
    let source = bench.pull_request(1, 1, &jobs()?).await?;
    let push = bench.push(2, MAIN, 2, &jobs()?).await?;
    let client = bench.client().await?;
    let reuse = "INSERT INTO jobs (
          public_id, run_id, name, kind, depends_on, required_arch, required_labels, spec_json,
          state, attempt, max_attempts, lease_id, finished_at, reuse_key, reused_from_run_id,
          created_at, updated_at
        )
        SELECT uuidv7(), $1, name, kind, depends_on, required_arch, required_labels, spec_json,
          state, 0, 1, 0, finished_at, reuse_key, run_id, created_at, updated_at
        FROM jobs WHERE run_id = $2 AND name = 'test'";
    let refused = client.execute(reuse, &[&*push, &*source]).await.unwrap_err();
    assert_eq!(refused.as_db_error().unwrap().constraint(), Some("jobs_check_reuse"));

    let release = bench.push(3, "refs/heads/release", 1, &jobs()?).await?;
    let refused = client.execute(reuse, &[&*release, &*source]).await.unwrap_err();
    assert_eq!(refused.as_db_error().unwrap().constraint(), Some("jobs_check_reuse"));

    bench.set(&Settings { reuse: false, ..SETTINGS }).await?;
    let turned_off = bench.push(4, MAIN, 1, &jobs()?).await?;
    let refused = client.execute(reuse, &[&*turned_off, &*source]).await.unwrap_err();
    assert_eq!(refused.as_db_error().unwrap().constraint(), Some("jobs_check_reuse"));

    let point = "UPDATE jobs SET reused_from_run_id = $2 WHERE run_id = $1 AND name = 'test'";
    let refused = client.execute(point, &[&*push, &*source]).await.unwrap_err();
    assert_eq!(refused.as_db_error().unwrap().constraint(), Some("jobs_check_reuse"));
    Ok(())
}

#[tokio::test]
async fn the_tree_of_a_run_and_the_key_of_a_job_never_change() -> TestResult {
    let bench = Bench::new(&SETTINGS).await?;
    let push = bench.push(1, MAIN, 1, &jobs()?).await?;
    let client = bench.client().await?;
    for (change, constraint) in [
        ("UPDATE runs SET head_tree = repeat('f', 40) WHERE id = $1", "runs_head_tree"),
        ("UPDATE runs SET head_tree = NULL WHERE id = $1", "runs_head_tree"),
        (
            "UPDATE jobs SET reuse_key = decode(repeat('ff', 32), 'hex')
             WHERE run_id = $1 AND name = 'test'",
            "jobs_check_reuse",
        ),
        (
            "UPDATE jobs SET reuse_key = NULL WHERE run_id = $1 AND name = 'test'",
            "jobs_check_reuse",
        ),
    ] {
        let refused = client.execute(change, &[&*push]).await.unwrap_err();
        assert_eq!(refused.as_db_error().unwrap().constraint(), Some(constraint), "{change}");
    }
    Ok(())
}

#[tokio::test]
async fn undoing_the_migration_keeps_reused_jobs_as_succeeded_ones() -> TestResult {
    let bench = Bench::new(&SETTINGS).await?;
    bench.pull_request(1, 1, &jobs()?).await?;
    let push = bench.push(2, MAIN, 1, &jobs()?).await?;
    assert_eq!(bench.reused(push).await?.len(), 2);
    let client = bench.client().await?;
    let undo =
        include_str!("../../migrations/2026-12-26-010000-0000_reuse_pull_request_results/down.sql");
    client.batch_execute(&format!("BEGIN; {undo} COMMIT;")).await?;
    let rows = client
        .query(
            "SELECT concat_ws(' ', name, state, worker_id, attempt, exit_code)
             FROM jobs WHERE run_id = $1 ORDER BY id",
            &[&*push],
        )
        .await?;
    let found: Vec<String> = rows.iter().map(|row| row.get(0)).collect();
    let worker = *bench.worker;
    let expected =
        ["nix-eval", "test", "lint"].map(|name| format!("{name} succeeded {worker} 1 0"));
    assert_eq!(found, expected);
    Ok(())
}
