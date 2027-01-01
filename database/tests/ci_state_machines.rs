#![expect(
    clippy::disallowed_types,
    reason = "integration tests construct Database with a test clock"
)]

use opentelemetry::trace::TracerProvider as _;
use seal::Open as _;
use seal::Seal as _;
use tracing_subscriber::layer::SubscriberExt as _;

const CONNECTION_WAIT_MAX: database::WaitTimeout =
    database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();

const POOL_SIZE: std::num::NonZeroU16 = std::num::NonZeroU16::new(8).unwrap();

fn start_time() -> time::OffsetDateTime {
    time::OffsetDateTime::from_unix_timestamp(1_797_076_800)
        .unwrap_or_else(|error| unreachable!("valid timestamp: {error}"))
}

struct Setup {
    test_database: database::testing::TestDatabase,
    database: database::Pool,
    _close: database_runtime::Closer,
    clock: std::sync::Arc<std::sync::Mutex<time::OffsetDateTime>>,
}

impl Setup {
    async fn new() -> Self {
        let test_database = database::testing::test_database().await;
        let clock = std::sync::Arc::new(std::sync::Mutex::new(start_time()));
        let shared = std::sync::Arc::clone(&clock);
        let (db, close) = database_runtime::Database::build_with_clock(
            test_database.database_url(),
            database_runtime::PoolOptions::new("test", POOL_SIZE, CONNECTION_WAIT_MAX),
            std::sync::Arc::new(move || {
                *shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
            }),
            database::Budgeting::WhenScoped,
        );
        Self { test_database, database: db.pool(), _close: close, clock }
    }

    fn advance(&self, duration: std::time::Duration) {
        let mut guard = self.clock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard += duration;
    }
}

fn hardware() -> Result<database::queries::ci_workers::WorkerHardware, Box<dyn std::error::Error>> {
    Ok(database::queries::ci_workers::WorkerHardware {
        cpu_cores: database::types::PositiveInteger::try_from(8)?,
        memory_mib: database::types::PositiveInteger::try_from(16_384)?,
        disk_free_mib: database::types::NonNegativeBigint::try_from(102_400)?,
    })
}

fn capabilities() -> database::types::ci::WorkerCapabilities {
    database::types::ci::WorkerCapabilities::new(
        database::types::ci::NixCapability::Available { eval_jobs: true },
        true,
        false,
    )
}

async fn pair_named_worker(
    pool: &database::Pool,
    name: &str,
    labels: Vec<String>,
    max_concurrency: i16,
) -> Result<
    (database::queries::ci_workers::Worker, database::types::ci::CiTokenDigest),
    Box<dyn std::error::Error>,
> {
    let pairing_digest =
        database::types::ci::CiTokenDigest::from_token_bytes(format!("pair-{name}").as_bytes());
    let bearer_digest =
        database::types::ci::CiTokenDigest::from_token_bytes(format!("bearer-{name}").as_bytes());
    let token_labels = database::types::ci::Labels::parse(labels)?;
    let ttl = database::queries::ci_workers::PairingTokenTtl::try_new(
        std::time::Duration::from_mins(10),
    )?;
    pool.write(async |connection| {
        database::queries::ci_workers::create_pairing_token(
            connection,
            &pairing_digest,
            &token_labels,
            &database::types::ci::CodeRule::AnyRun,
            None,
            ttl,
        )
        .await
    })
    .await?;
    let input = database::queries::ci_workers::PairWorkerInput {
        pairing_token_digest: pairing_digest,
        worker_token_digest: bearer_digest.clone(),
        name: database::types::WorkerName::try_from(name)?,
        target: database::types::ci::WorkerTarget::X86_64Linux,
        hardware: hardware()?,
        capabilities: capabilities(),
        labels: database::types::ci::Labels::empty(),
        max_concurrency: database::types::ci::MaxConcurrency::try_new(max_concurrency)?,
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
    Ok((worker, bearer_digest))
}

async fn create_sample_project(
    pool: &database::Pool,
) -> Result<database::queries::ci_projects::Project, Box<dyn std::error::Error>> {
    create_project(pool, "ci-repo", "ci", 42).await
}

async fn create_project(
    pool: &database::Pool,
    slug: &str,
    repo: &str,
    repo_id: i64,
) -> Result<database::queries::ci_projects::Project, Box<dyn std::error::Error>> {
    let authors = database::types::ci::TrustedAuthors::parse(vec!["lorenzolfm".to_owned()])?;
    let input = database::queries::ci_projects::UpsertProjectInput {
        slug: database::types::ProjectSlug::try_from(slug)?,
        github_owner: database::types::GithubLogin::try_from("lorenzolfm")?,
        github_repo: database::types::GithubRepoName::try_from(repo)?,
        github_repo_id: database::types::PositiveBigint::try_from(repo_id)?,
        installation_id: database::types::PositiveBigint::try_from(99)?,
        create_only: false,
        default_branch: None,
        visibility: database::types::ProjectVisibility::Private,
        mode: None,
        trust_policy: database::types::ci::TrustPolicy::trusted_only(authors),
        default_labels: database::types::ci::Labels::parse(vec!["nix".to_owned()])?,
        config_override_toml: None,
        cache_name: None,
        enabled: true,
    };
    let outcome = pool
        .write(async |connection| {
            database::queries::ci_projects::upsert_project(connection, &input).await
        })
        .await?;
    let database::queries::ci_projects::UpsertProjectOutcome::Upserted(project) = outcome else {
        return Err(format!("expected upserted project, got {outcome:?}").into());
    };
    Ok(*project)
}

fn job_spec(
    name: &str,
    kind: database::types::JobKind,
    depends_on: Vec<&str>,
    max_attempts: i16,
) -> Result<database::queries::ci_runs::NewJobSpec, Box<dyn std::error::Error>> {
    let job_name = database::types::JobName::try_from(name)?;
    let deps = database::types::ci::JobDependencies::parse(
        depends_on.into_iter().map(str::to_owned).collect(),
        &job_name,
    )?;
    Ok(database::queries::ci_runs::NewJobSpec {
        name: job_name,
        kind,
        depends_on: deps,
        required_arch: database::types::WorkerArch::X86_64,
        required_labels: database::types::ci::Labels::parse(vec!["nix".to_owned()])?,
        spec_json: database::types::ci::JobSpecJson::try_new(serde_json::json!({ "attr": name }))?,
        max_attempts: database::types::ci::MaxAttempts::try_new(max_attempts)?,
        matrix: None,
        reuse_key: None,
    })
}

#[tokio::test]
async fn pairing_token_is_single_use_and_worker_lifecycle_transitions_cleanly() {
    let setup = Setup::new().await;
    let token_digest = database::types::ci::CiTokenDigest::from_token_bytes(b"one-time-token");
    let token_labels = database::types::ci::Labels::parse(vec!["homelab-2".to_owned()]).unwrap();
    let ttl =
        database::queries::ci_workers::PairingTokenTtl::try_new(std::time::Duration::from_secs(60))
            .unwrap();
    setup
        .database
        .write(async |connection| {
            database::queries::ci_workers::create_pairing_token(
                connection,
                &token_digest,
                &token_labels,
                &database::types::ci::CodeRule::AnyRun,
                None,
                ttl,
            )
            .await
        })
        .await
        .unwrap();

    let bearer_digest = database::types::ci::CiTokenDigest::from_token_bytes(b"worker-bearer-1");
    let pair_input = database::queries::ci_workers::PairWorkerInput {
        pairing_token_digest: token_digest.clone(),
        worker_token_digest: bearer_digest.clone(),
        name: database::types::WorkerName::try_from("homelab-2").unwrap(),
        target: database::types::ci::WorkerTarget::X86_64Linux,
        hardware: hardware().unwrap(),
        capabilities: capabilities(),
        labels: database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
        max_concurrency: database::types::ci::MaxConcurrency::try_new(2).unwrap(),
        accepting_work: true,
        budget: None,
        supports_budget_leasing: false,
    };
    let paired = setup
        .database
        .write(async |connection| {
            database::queries::ci_workers::pair_worker(connection, &pair_input).await
        })
        .await
        .unwrap();
    let database::queries::ci_workers::PairWorkerOutcome::Paired(worker) = paired else {
        panic!("expected Paired, got {paired:?}");
    };
    assert_eq!(worker.labels.to_strings(), ["homelab-2", "nix"]);
    assert!(worker.lifecycle.is_schedulable());

    let replay_input = database::queries::ci_workers::PairWorkerInput {
        worker_token_digest: database::types::ci::CiTokenDigest::from_token_bytes(b"bearer-2"),
        name: database::types::WorkerName::try_from("homelab-3").unwrap(),
        ..pair_input
    };
    let replay = setup
        .database
        .write(async |connection| {
            database::queries::ci_workers::pair_worker(connection, &replay_input).await
        })
        .await
        .unwrap();
    assert_eq!(replay, database::queries::ci_workers::PairWorkerOutcome::TokenAlreadyConsumed);

    setup.advance(std::time::Duration::from_secs(40));
    let offlined = setup
        .database
        .write(async |connection| {
            database::queries::ci_workers::mark_stale_workers_offline(
                connection,
                database::queries::ci_workers::WORKER_OFFLINE_AFTER_DEFAULT,
                std::num::NonZeroU16::new(10).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(offlined, 1);

    let hb = setup
        .database
        .write(async |connection| {
            database::queries::ci_workers::heartbeat(
                connection,
                worker.id,
                hardware().unwrap(),
                capabilities(),
                true,
                None,
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_workers::HeartbeatOutcome::Recorded(online_again) = hb else {
        panic!("expected Recorded, got {hb:?}");
    };
    assert!(online_again.lifecycle.is_schedulable());

    let drained = setup
        .database
        .write(async |connection| {
            database::queries::ci_workers::update_worker(
                connection,
                worker.id,
                &database::queries::ci_workers::WorkerUpdate {
                    paused: Some(true),
                    max_concurrency: None,
                    labels: None,
                    drain: Some(true),
                    fallback: None,
                    code_rule: None,
                    scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::Keep,
                },
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_workers::UpdateWorkerOutcome::Updated(drained_worker) = drained
    else {
        panic!("expected Updated, got {drained:?}");
    };
    assert_eq!(
        drained_worker.lifecycle,
        database::queries::ci_workers::WorkerLifecycle::Draining { paused: true }
    );

    let revoked = setup
        .database
        .write(async |connection| {
            database::queries::ci_workers::revoke_worker(connection, worker.id).await
        })
        .await
        .unwrap();
    assert!(matches!(revoked, database::queries::ci_workers::RevokeWorkerOutcome::Revoked(_)));

    let auth = setup
        .database
        .read(async |connection| {
            database::queries::ci_workers::authenticate_worker(connection, &bearer_digest).await
        })
        .await
        .unwrap();
    assert_eq!(auth, None);

    let post_revoke_hb = setup
        .database
        .write(async |connection| {
            database::queries::ci_workers::heartbeat(
                connection,
                worker.id,
                hardware().unwrap(),
                capabilities(),
                true,
                None,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(post_revoke_hb, database::queries::ci_workers::HeartbeatOutcome::Revoked);
}

#[tokio::test]
async fn project_secrets_seal_at_rest_and_only_match_deploy_refs() {
    let setup = Setup::new().await;
    let cipher = seal::testing::cipher();
    let project = create_sample_project(&setup.database).await.unwrap();
    let sealed: seal::Ciphertext<seal::Sensitive> = cipher.seal(b"deploy-secret-jwt").unwrap();
    let stored_bytes = database::types::SealedBytea::from(&sealed);
    let name = database::types::ci::SecretName::parse("DEPLOY_TOKEN").unwrap();
    let pattern = database::types::ci::BranchPattern::parse("refs/heads/main").unwrap();

    let outcome = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::upsert_project_secret(
                connection,
                project.id,
                &name,
                &pattern,
                database::queries::ci_projects::ProjectSecretWrite::Upsert,
                &stored_bytes,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(
        outcome,
        database::queries::ci_projects::UpsertProjectSecretOutcome::Upserted(_)
    ));

    let main_ref = database::types::ci::DeployRef::from_git_ref(
        &database::types::GitRefName::try_from("refs/heads/main").unwrap(),
    )
    .unwrap();
    let feature_ref = database::types::ci::DeployRef::from_git_ref(
        &database::types::GitRefName::try_from("refs/heads/feat").unwrap(),
    )
    .unwrap();
    let pr_ref = database::types::GitRefName::try_from("refs/pull/12/head").unwrap();
    assert!(database::types::ci::DeployRef::from_git_ref(&pr_ref).is_none());

    let matched = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::list_project_secrets_for_deploy_ref(
                connection,
                project.id,
                &main_ref,
                std::num::NonZeroU16::new(16).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(matched.len(), 1);
    let opened: Vec<u8> = cipher.open(&matched[0].ciphertext).unwrap();
    assert_eq!(opened, b"deploy-secret-jwt");

    let unmatched = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::list_project_secrets_for_deploy_ref(
                connection,
                project.id,
                &feature_ref,
                std::num::NonZeroU16::new(16).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(unmatched, []);
}

#[tokio::test]
async fn project_secrets_list_and_delete_are_project_scoped_and_metadata_only() {
    let setup = Setup::new().await;
    let cipher = seal::testing::cipher();
    let project_a = create_sample_project(&setup.database).await.unwrap();
    let project_b = setup
        .database
        .write(async |connection| {
            let input = database::queries::ci_projects::UpsertProjectInput {
                slug: database::types::ProjectSlug::try_from("other-repo").unwrap(),
                github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
                github_repo: database::types::GithubRepoName::try_from("other-repo").unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(9999).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(8888).unwrap(),
                default_branch: None,
                visibility: database::types::ProjectVisibility::Private,
                mode: None,
                trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
                default_labels: database::types::ci::Labels::parse(Vec::new()).unwrap(),
                config_override_toml: None,
                cache_name: None,
                enabled: true,
                create_only: false,
            };
            database::queries::ci_projects::upsert_project(connection, &input).await
        })
        .await
        .unwrap();
    let database::queries::ci_projects::UpsertProjectOutcome::Upserted(project_b) = project_b
    else {
        panic!("expected second project to be created");
    };

    let missing_project_id = database::types::ProjectId::try_from(999_999).unwrap();
    let missing_list = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::list_project_secrets(connection, missing_project_id)
                .await
        })
        .await
        .unwrap();
    assert_eq!(
        missing_list,
        database::queries::ci_projects::ListProjectSecretsOutcome::ProjectNotFound
    );

    let empty_list = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::list_project_secrets(connection, project_a.id).await
        })
        .await
        .unwrap();
    assert_eq!(
        empty_list,
        database::queries::ci_projects::ListProjectSecretsOutcome::Listed(Vec::new())
    );

    let sealed_first: seal::Ciphertext<seal::Sensitive> = cipher.seal(b"value-a1").unwrap();
    let sealed_second: seal::Ciphertext<seal::Sensitive> = cipher.seal(b"value-a2").unwrap();
    let sealed_other: seal::Ciphertext<seal::Sensitive> = cipher.seal(b"value-b1").unwrap();
    let stored_first = database::types::SealedBytea::from(&sealed_first);
    let stored_second = database::types::SealedBytea::from(&sealed_second);
    let stored_other = database::types::SealedBytea::from(&sealed_other);

    let z_name = database::types::ci::SecretName::parse("Z_DEPLOY_KEY").unwrap();
    let a_name = database::types::ci::SecretName::parse("DEPLOY_TOKEN").unwrap();
    let main_pattern = database::types::ci::BranchPattern::parse("refs/heads/main").unwrap();
    let tag_pattern = database::types::ci::BranchPattern::parse("refs/tags/v*").unwrap();

    let first_meta = match setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::upsert_project_secret(
                connection,
                project_a.id,
                &z_name,
                &main_pattern,
                database::queries::ci_projects::ProjectSecretWrite::Upsert,
                &stored_first,
            )
            .await
        })
        .await
        .unwrap()
    {
        database::queries::ci_projects::UpsertProjectSecretOutcome::Upserted(meta) => meta,
        other => panic!("unexpected upsert outcome: {other:?}"),
    };

    let second_meta = match setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::upsert_project_secret(
                connection,
                project_a.id,
                &a_name,
                &tag_pattern,
                database::queries::ci_projects::ProjectSecretWrite::Upsert,
                &stored_second,
            )
            .await
        })
        .await
        .unwrap()
    {
        database::queries::ci_projects::UpsertProjectSecretOutcome::Upserted(meta) => meta,
        other => panic!("unexpected upsert outcome: {other:?}"),
    };

    let other_meta = match setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::upsert_project_secret(
                connection,
                project_b.id,
                &a_name,
                &main_pattern,
                database::queries::ci_projects::ProjectSecretWrite::Upsert,
                &stored_other,
            )
            .await
        })
        .await
        .unwrap()
    {
        database::queries::ci_projects::UpsertProjectSecretOutcome::Upserted(meta) => meta,
        other => panic!("unexpected upsert outcome: {other:?}"),
    };

    let listed_a = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::list_project_secrets(connection, project_a.id).await
        })
        .await
        .unwrap();
    assert_eq!(
        listed_a,
        database::queries::ci_projects::ListProjectSecretsOutcome::Listed(vec![
            second_meta.clone(),
            first_meta.clone(),
        ])
    );

    let cross_project_delete = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::delete_project_secret(
                connection,
                project_b.id,
                first_meta.id,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(
        cross_project_delete,
        database::queries::ci_projects::DeleteProjectSecretOutcome::NotFound
    );

    let deleted = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::delete_project_secret(
                connection,
                project_a.id,
                first_meta.id,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(deleted, database::queries::ci_projects::DeleteProjectSecretOutcome::Deleted);

    let repeat_delete = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::delete_project_secret(
                connection,
                project_a.id,
                first_meta.id,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(repeat_delete, database::queries::ci_projects::DeleteProjectSecretOutcome::NotFound);

    let listed_after_delete = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::list_project_secrets(connection, project_a.id).await
        })
        .await
        .unwrap();
    assert_eq!(
        listed_after_delete,
        database::queries::ci_projects::ListProjectSecretsOutcome::Listed(vec![second_meta])
    );

    let listed_b = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::list_project_secrets(connection, project_b.id).await
        })
        .await
        .unwrap();
    assert_eq!(
        listed_b,
        database::queries::ci_projects::ListProjectSecretsOutcome::Listed(vec![other_meta])
    );
}

#[tokio::test]
async fn project_secrets_at_capacity_reject_creates_but_allow_rotation() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let cipher = seal::testing::cipher();
    let original: seal::Ciphertext<seal::Sensitive> = cipher.seal(b"original").unwrap();
    let replacement: seal::Ciphertext<seal::Sensitive> = cipher.seal(b"replacement").unwrap();
    let name = database::types::ci::SecretName::parse("TOKEN").unwrap();
    let write = async |index, mode, sealed: &seal::Ciphertext<seal::Sensitive>| {
        let pattern =
            database::types::ci::BranchPattern::parse(format!("refs/heads/b{index}")).unwrap();
        let stored = database::types::SealedBytea::from(sealed);
        setup
            .database
            .write(async |connection| {
                database::queries::ci_projects::upsert_project_secret(
                    connection, project.id, &name, &pattern, mode, &stored,
                )
                .await
            })
            .await
            .unwrap()
    };
    let create = database::queries::ci_projects::ProjectSecretWrite::Create;
    let limit = database::queries::ci_projects::SECRETS_PER_PROJECT_MAX;
    for index in 0..limit {
        assert!(matches!(
            write(index, create, &original).await,
            database::queries::ci_projects::UpsertProjectSecretOutcome::Upserted(_)
        ));
    }
    assert_eq!(
        write(limit, create, &replacement).await,
        database::queries::ci_projects::UpsertProjectSecretOutcome::LimitReached
    );
    assert_eq!(
        write(0, create, &replacement).await,
        database::queries::ci_projects::UpsertProjectSecretOutcome::AlreadyExists
    );
    let listed = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::list_project_secrets(connection, project.id).await
        })
        .await
        .unwrap();
    let database::queries::ci_projects::ListProjectSecretsOutcome::Listed(rows) = listed else {
        panic!("project must exist");
    };
    assert_eq!(rows.len(), usize::from(limit));
    assert_eq!(rows[0].branch_pattern.as_str(), "refs/heads/b0");
    let deploy_ref = database::types::ci::DeployRef::from_git_ref(
        &database::types::GitRefName::try_from("refs/heads/b0").unwrap(),
    )
    .unwrap();
    let read_value = async || {
        let matched = setup
            .database
            .read(async |connection| {
                database::queries::ci_projects::list_project_secrets_for_deploy_ref(
                    connection,
                    project.id,
                    &deploy_ref,
                    std::num::NonZeroU16::new(limit).unwrap(),
                )
                .await
            })
            .await
            .unwrap();
        assert_eq!(matched.len(), 1);
        let opened: Vec<u8> = cipher.open(&matched[0].ciphertext).unwrap();
        opened
    };
    assert_eq!(read_value().await, b"original");
    let rotate = database::queries::ci_projects::ProjectSecretWrite::Rotate(rows[0].id);
    let rotated = write(0, rotate, &replacement).await;
    assert_eq!(
        rotated,
        database::queries::ci_projects::UpsertProjectSecretOutcome::Upserted(rows[0].clone())
    );
    assert_eq!(read_value().await, b"replacement");
}

#[tokio::test]
async fn fenced_lease_transitions_block_stale_worker_after_expiry_and_reassignment() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker_a, _) =
        pair_named_worker(&setup.database, "worker-a", vec!["nix".to_owned()], 2).await.unwrap();
    let (worker_b, _) =
        pair_named_worker(&setup.database, "worker-b", vec!["nix".to_owned()], 2).await.unwrap();

    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: database::types::Commit::try_from("a".repeat(40)).unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![job_spec("nix-eval", database::types::JobKind::NixEval, vec![], 2).unwrap()],
    };
    let created = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = created else {
        panic!("expected Created, got {created:?}");
    };
    let job_id = created.jobs[0].id;
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();

    let first_attempt = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker_a.id, lease_ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(lease_a) = first_attempt else {
        panic!("expected Leased for worker A, got {first_attempt:?}");
    };
    assert_eq!(lease_a.lease_id.get(), 1);
    assert_eq!(lease_a.run.lifecycle.state(), database::types::RunState::Running);

    let premature_succeed = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker_a.id,
                job_id,
                lease_a.lease_id,
                &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
                None,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(premature_succeed, database::queries::ci_runs::CompleteJobOutcome::StaleLease);

    setup.advance(std::time::Duration::from_secs(31));

    let expired = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::expire_lease(connection, job_id, lease_a.lease_id).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::ExpireLeaseOutcome::Requeued(requeued) = expired else {
        panic!("expected Requeued, got {expired:?}");
    };
    assert_eq!(
        requeued.lifecycle,
        database::queries::ci_runs::JobLifecycle::Queued {
            last_lease_id: Some(lease_a.lease_id),
            retry_at: None
        }
    );

    let second_attempt = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker_b.id, lease_ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(lease_b) = second_attempt else {
        panic!("expected Leased for worker B, got {second_attempt:?}");
    };
    assert_eq!(lease_b.lease_id.get(), 2);
    assert_eq!(*lease_b.job.attempt, 2);

    let started_b = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker_b.id,
                job_id,
                lease_b.lease_id,
                lease_ttl,
                true,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(started_b, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));

    let wrong_worker_renew = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker_a.id,
                job_id,
                lease_b.lease_id,
                lease_ttl,
                false,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(wrong_worker_renew, database::queries::ci_runs::RenewLeaseOutcome::StaleLease);

    let stale_renew = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker_a.id,
                job_id,
                lease_a.lease_id,
                lease_ttl,
                false,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(stale_renew, database::queries::ci_runs::RenewLeaseOutcome::StaleLease);

    let chunk_input = [database::queries::ci_runs::LogChunkInput {
        received_at: None,
        stream: database::types::JobLogStream::Stdout,
        data: database::types::ci::JobLogChunkData::try_new(b"stale log".to_vec()).unwrap(),
        position: None,
    }];
    let stale_log = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::append_log_chunks(
                connection,
                worker_a.id,
                job_id,
                lease_a.lease_id,
                &chunk_input,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(stale_log, database::queries::ci_runs::AppendLogChunksOutcome::StaleLease);

    let stale_complete = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker_a.id,
                job_id,
                lease_a.lease_id,
                &database::queries::ci_runs::JobCompletion::Failed {
                    exit_code: std::num::NonZeroI32::new(1),
                    summary_markdown: None,
                },
                None,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(stale_complete, database::queries::ci_runs::CompleteJobOutcome::StaleLease);

    let valid_log = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::append_log_chunks(
                connection,
                worker_b.id,
                job_id,
                lease_b.lease_id,
                &chunk_input,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(valid_log, database::queries::ci_runs::AppendLogChunksOutcome::Appended(_)));

    let child_jobs = vec![
        job_spec("build", database::types::JobKind::NixBuild, vec!["nix-eval"], 1).unwrap(),
        job_spec("smoke", database::types::JobKind::Step, vec!["build"], 1).unwrap(),
    ];
    let reported = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::report_eval_jobs(
                connection,
                worker_b.id,
                job_id,
                lease_b.lease_id,
                None,
                &child_jobs,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(
        reported,
        database::queries::ci_runs::ReportEvalJobsOutcome::Inserted { ref jobs, .. }
            if jobs.len() == 2
    ));

    let blocked_child = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker_a.id, lease_ttl).await
        })
        .await
        .unwrap();
    assert_eq!(blocked_child, database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob);

    let completed_eval = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker_b.id,
                job_id,
                lease_b.lease_id,
                &database::queries::ci_runs::JobCompletion::Succeeded {
                    summary_markdown: Some(
                        database::types::SummaryMarkdown::try_from("eval ok").unwrap(),
                    ),
                },
                None,
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::CompleteJobOutcome::Completed { run: mid_run, .. } =
        completed_eval
    else {
        panic!("expected Completed, got {completed_eval:?}");
    };
    assert_eq!(mid_run.lifecycle.state(), database::types::RunState::Waiting);

    let pending = async |worker_id| {
        setup
            .database
            .read(async |connection| {
                database::queries::ci_runs::pending_nix_runs(connection, worker_id, &[mid_run.id])
                    .await
            })
            .await
            .unwrap()
    };
    assert_eq!(pending(worker_b.id).await, [mid_run.id]);
    assert_eq!(pending(worker_a.id).await, Vec::<database::types::RunId>::new());

    let leased_build = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker_a.id, lease_ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(build_lease) = leased_build else {
        panic!("expected build job to become eligible, got {leased_build:?}");
    };
    assert_eq!(build_lease.job.name.as_str(), "build");
    assert_eq!(pending(worker_b.id).await, [mid_run.id]);
    succeed_leased_job(
        &setup.database,
        worker_a.id,
        build_lease.job.id,
        build_lease.lease_id,
        lease_ttl,
    )
    .await
    .unwrap();
    assert_eq!(pending(worker_b.id).await, Vec::<database::types::RunId>::new());
}

#[tokio::test]
async fn leasing_skips_locked_jobs_and_runs_without_locking_the_project()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "skip", vec!["nix".to_owned()], 3).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let mut ids = Vec::new();
    for seed in 1..=3 {
        let job = job_spec("build", database::types::JobKind::Step, vec![], 1)?;
        let run = create_run_with_jobs(pool, project.id, seed, vec![job]).await?;
        ids.push(run.jobs[0].id);
        setup.advance(std::time::Duration::from_secs(1));
    }
    let (mut client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    let locks = client.transaction().await?;
    locks.query_one("SELECT id FROM jobs WHERE id = $1 FOR UPDATE", &[&*ids[0]]).await?;
    locks
        .query_one(
            "SELECT id FROM runs WHERE id = (SELECT run_id FROM jobs WHERE id = $1) FOR UPDATE",
            &[&*ids[1]],
        )
        .await?;
    locks
        .query_one("SELECT id FROM projects WHERE id = $1 FOR NO KEY UPDATE", &[&*project.id])
        .await?;
    let leased = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        lease_ready_job(pool, worker.id, ttl),
    )
    .await??;
    assert_eq!(leased.job.id, ids[2]);
    locks.rollback().await?;
    assert_eq!(lease_ready_job(pool, worker.id, ttl).await?.job.id, ids[0]);
    assert_eq!(lease_ready_job(pool, worker.id, ttl).await?.job.id, ids[1]);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_serializable_lease_attempts_grant_only_one_active_lease() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker_1, _) =
        pair_named_worker(&setup.database, "race-w1", vec!["nix".to_owned()], 2).await.unwrap();
    let (worker_2, _) =
        pair_named_worker(&setup.database, "race-w2", vec!["nix".to_owned()], 2).await.unwrap();

    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: database::types::Commit::try_from("b".repeat(40)).unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![job_spec("single-job", database::types::JobKind::Step, vec![], 2).unwrap()],
    };
    let created = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap();
    assert!(matches!(created, database::queries::ci_runs::CreateRunOutcome::Created(_)));

    let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(2));
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();

    let run_attempt = |worker_id: database::types::WorkerId| {
        let pool = setup.database.clone();
        let barrier = std::sync::Arc::clone(&barrier);
        tokio::spawn(async move {
            barrier.wait().await;
            pool.write(async move |connection| {
                database::queries::ci_runs::lease_next_job(connection, worker_id, lease_ttl).await
            })
            .await
            .unwrap()
        })
    };

    let (first, second) = tokio::join!(run_attempt(worker_1.id), run_attempt(worker_2.id));
    let outcomes = [first.unwrap(), second.unwrap()];
    let leased_count = outcomes
        .iter()
        .filter(|outcome| matches!(outcome, database::queries::ci_runs::LeaseJobOutcome::Leased(_)))
        .count();
    let empty_count = outcomes
        .iter()
        .filter(|outcome| {
            matches!(outcome, database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob)
        })
        .count();
    assert_eq!((leased_count, empty_count), (1, 1), "{outcomes:?}");
}

#[tokio::test]
async fn cancel_worker_lost_and_rerun_preserve_monotonic_lease_ids() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) =
        pair_named_worker(&setup.database, "solo", vec!["nix".to_owned()], 2).await.unwrap();

    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Schedule {
            base_sha: None,
            ci_schedule: None,
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: database::types::Commit::try_from("c".repeat(40)).unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![job_spec("flaky-step", database::types::JobKind::Step, vec![], 1).unwrap()],
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap()
    else {
        panic!("expected run creation");
    };
    let job_id = created.jobs[0].id;
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(10)).unwrap();

    let database::queries::ci_runs::LeaseJobOutcome::Leased(first_lease) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap()
    else {
        panic!("expected first lease");
    };
    assert_eq!(first_lease.lease_id.get(), 1);

    let append = async |lease, data: &[u8]| {
        let chunk = database::queries::ci_runs::LogChunkInput {
            received_at: None,
            stream: database::types::JobLogStream::Stderr,
            data: database::types::ci::JobLogChunkData::try_new(data.to_vec()).unwrap(),
            position: None,
        };
        let outcome = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::append_log_chunks(
                    connection,
                    worker.id,
                    job_id,
                    lease,
                    std::slice::from_ref(&chunk),
                )
                .await
            })
            .await
            .unwrap();
        assert!(matches!(outcome, database::queries::ci_runs::AppendLogChunksOutcome::Appended(_)));
    };
    append(first_lease.lease_id, b"old attempt").await;

    let annotate = async |lease, context: &str| {
        let input = database::queries::ci_runs::UpsertRunAnnotationInput {
            context: database::types::AnnotationContext::try_from(context).unwrap(),
            style: database::types::AnnotationStyle::Info,
            markdown: database::types::AnnotationMarkdown::try_from(
                "x".repeat(database::types::ANNOTATION_MARKDOWN_BYTES_MAX),
            )
            .unwrap(),
        };
        setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::upsert_run_annotations(
                    connection,
                    worker.id,
                    job_id,
                    lease,
                    std::slice::from_ref(&input),
                )
                .await
            })
            .await
            .unwrap()
    };
    for context in ["first", "second", "first"] {
        assert!(matches!(
            annotate(first_lease.lease_id, context).await,
            database::queries::ci_runs::UpsertRunAnnotationsOutcome::Stored(_)
        ));
    }
    assert_eq!(
        annotate(first_lease.lease_id, "overflow").await,
        database::queries::ci_runs::UpsertRunAnnotationsOutcome::LimitExceeded
    );
    let watch = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::read_runs_for_watch(connection, &[created.run.id]).await
        })
        .await
        .unwrap();
    assert_eq!(*watch[0].run.annotations_version, 3);
    let loaded_annotations = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::get_run_annotations(connection, created.run.id).await
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(*loaded_annotations.annotations_version, 3);
    assert_eq!(loaded_annotations.annotations.len(), 2);
    assert_eq!(loaded_annotations.annotations[0].run_id, created.run.id);

    let mut lease = first_lease.lease_id;
    for expected_lease in 2_i64..=3 {
        setup.advance(std::time::Duration::from_secs(15));
        assert_eq!(
            annotate(lease, "first").await,
            database::queries::ci_runs::UpsertRunAnnotationsOutcome::StaleLease
        );
        let expired = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::expire_lease(connection, job_id, lease).await
            })
            .await
            .unwrap();
        assert!(
            matches!(expired, database::queries::ci_runs::ExpireLeaseOutcome::Requeued(_)),
            "expected Requeued before lost-lease limit, got {expired:?}",
        );
        let requeued_detail = setup
            .database
            .read(async |connection| {
                database::queries::ci_runs::get_run(connection, created.run.id).await
            })
            .await
            .unwrap()
            .unwrap();
        assert_eq!(requeued_detail.annotations, Vec::new());
        assert_eq!(*requeued_detail.run.annotations_version, 4);
        let database::queries::ci_runs::LeaseJobOutcome::Leased(next) = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
            })
            .await
            .unwrap()
        else {
            panic!("expected retry lease {expected_lease}");
        };
        assert_eq!(next.lease_id.get(), expected_lease);
        lease = next.lease_id;
    }

    assert!(matches!(
        annotate(lease, "first").await,
        database::queries::ci_runs::UpsertRunAnnotationsOutcome::Stored(_)
    ));
    setup.advance(std::time::Duration::from_secs(15));
    assert_eq!(
        annotate(lease, "first").await,
        database::queries::ci_runs::UpsertRunAnnotationsOutcome::StaleLease
    );
    let expired = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::expire_lease(connection, job_id, lease).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::ExpireLeaseOutcome::WorkerLost { job, run } = expired else {
        panic!("expected WorkerLost after lost-lease limit, got {expired:?}");
    };
    assert_eq!(job.lifecycle.state(), database::types::JobState::WorkerLost);
    assert_eq!(run.lifecycle.state(), database::types::RunState::Failed);
    assert_eq!(*run.annotations_version, 5);

    let rerun = setup
        .database
        .write(async |connection| database::queries::ci_runs::rerun_job(connection, job_id).await)
        .await
        .unwrap();
    let database::queries::ci_runs::RerunJobOutcome::Requeued {
        job: requeued, run: reopened, ..
    } = rerun
    else {
        panic!("expected Requeued on rerun_job, got {rerun:?}");
    };
    assert_eq!(requeued.max_attempts.get(), 4);
    assert!(requeued.lost_on_workers.is_none());
    assert_eq!(reopened.lifecycle.state(), database::types::RunState::Waiting);
    assert_eq!(*reopened.annotations_version, 6);

    let detail = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::get_run(connection, created.run.id).await
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(detail.annotations, Vec::new());

    let database::queries::ci_runs::LeaseJobOutcome::Leased(second_lease) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap()
    else {
        panic!("expected rerun lease");
    };
    assert_eq!(second_lease.lease_id.get(), 4);

    append(second_lease.lease_id, b"current attempt").await;

    let cancelled = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::cancel_run(
                connection,
                created.run.id,
                database::types::RunCancelReason::Superseded,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(cancelled, database::queries::ci_runs::CancelRunOutcome::Cancelled(_)));

    setup
        .database
        .read(async |connection| {
            let previous = database::queries::ci_runs::finished_test_job(
                connection,
                job_id,
                first_lease.job.attempt,
            )
            .await?;
            assert!(previous.is_none());
            let job = database::queries::ci_runs::finished_test_job(
                connection,
                job_id,
                second_lease.job.attempt,
            )
            .await?
            .unwrap();
            let page = database::queries::ci_runs::read_attempt_log_chunks(
                connection,
                &job,
                None,
                std::num::NonZeroU16::MAX,
            )
            .await?;
            assert_eq!(page.len(), 1);
            assert_eq!(page[0].data.as_bytes(), b"current attempt");
            Ok(())
        })
        .await
        .unwrap();

    let renew_after_cancel = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker.id,
                job_id,
                second_lease.lease_id,
                lease_ttl,
                false,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(renew_after_cancel, database::queries::ci_runs::RenewLeaseOutcome::Cancelled);
}

#[tokio::test]
async fn upsert_project_reports_repo_conflict_even_when_two_projects_conflict() {
    let setup = Setup::new().await;
    let authors =
        database::types::ci::TrustedAuthors::parse(vec!["lorenzolfm".to_owned()]).unwrap();
    let project_a = database::queries::ci_projects::UpsertProjectInput {
        slug: database::types::ProjectSlug::try_from("repo-a").unwrap(),
        github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
        github_repo: database::types::GithubRepoName::try_from("alpha").unwrap(),
        github_repo_id: database::types::PositiveBigint::try_from(100).unwrap(),
        installation_id: database::types::PositiveBigint::try_from(1).unwrap(),
        create_only: false,
        default_branch: None,
        visibility: database::types::ProjectVisibility::Private,
        mode: None,
        trust_policy: database::types::ci::TrustPolicy::trusted_only(authors.clone()),
        default_labels: database::types::ci::Labels::empty(),
        config_override_toml: None,
        cache_name: None,
        enabled: true,
    };
    let project_b = database::queries::ci_projects::UpsertProjectInput {
        slug: database::types::ProjectSlug::try_from("repo-b").unwrap(),
        github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
        github_repo: database::types::GithubRepoName::try_from("beta").unwrap(),
        github_repo_id: database::types::PositiveBigint::try_from(200).unwrap(),
        installation_id: database::types::PositiveBigint::try_from(1).unwrap(),
        create_only: false,
        default_branch: None,
        visibility: database::types::ProjectVisibility::Private,
        mode: None,
        trust_policy: database::types::ci::TrustPolicy::trusted_only(authors.clone()),
        default_labels: database::types::ci::Labels::empty(),
        config_override_toml: None,
        cache_name: None,
        enabled: true,
    };
    let both_conflict = database::queries::ci_projects::UpsertProjectInput {
        slug: database::types::ProjectSlug::try_from("repo-c").unwrap(),
        github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
        github_repo: database::types::GithubRepoName::try_from("beta").unwrap(),
        github_repo_id: database::types::PositiveBigint::try_from(100).unwrap(),
        installation_id: database::types::PositiveBigint::try_from(1).unwrap(),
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

    for input in [&project_a, &project_b] {
        let outcome = setup
            .database
            .write(async |connection| {
                database::queries::ci_projects::upsert_project(connection, input).await
            })
            .await
            .unwrap();
        assert!(matches!(
            outcome,
            database::queries::ci_projects::UpsertProjectOutcome::Upserted(_)
        ));
    }

    let conflict = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::upsert_project(connection, &both_conflict).await
        })
        .await
        .unwrap();
    assert_eq!(conflict, database::queries::ci_projects::UpsertProjectOutcome::RepoConflict);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_pairing_with_same_worker_name_yields_name_taken_not_error() {
    let setup = Setup::new().await;
    let ttl =
        database::queries::ci_workers::PairingTokenTtl::try_new(std::time::Duration::from_mins(5))
            .unwrap();
    let token_a = database::types::ci::CiTokenDigest::from_token_bytes(b"pair-race-a");
    let token_b = database::types::ci::CiTokenDigest::from_token_bytes(b"pair-race-b");
    let empty_labels = database::types::ci::Labels::empty();
    for digest in [&token_a, &token_b] {
        setup
            .database
            .write(async |connection| {
                database::queries::ci_workers::create_pairing_token(
                    connection,
                    digest,
                    &empty_labels,
                    &database::types::ci::CodeRule::AnyRun,
                    None,
                    ttl,
                )
                .await
            })
            .await
            .unwrap();
    }

    let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(2));
    let attempt = |pairing_token_digest: database::types::ci::CiTokenDigest,
                   bearer_tag: &'static [u8]| {
        let pool = setup.database.clone();
        let barrier = std::sync::Arc::clone(&barrier);
        tokio::spawn(async move {
            let input = database::queries::ci_workers::PairWorkerInput {
                pairing_token_digest,
                worker_token_digest: database::types::ci::CiTokenDigest::from_token_bytes(
                    bearer_tag,
                ),
                name: database::types::WorkerName::try_from("same-worker").unwrap(),
                target: database::types::ci::WorkerTarget::X86_64Linux,
                hardware: hardware().unwrap(),
                capabilities: capabilities(),
                labels: database::types::ci::Labels::empty(),
                max_concurrency: database::types::ci::MaxConcurrency::try_new(2).unwrap(),
                accepting_work: true,
                budget: None,
                supports_budget_leasing: false,
            };
            barrier.wait().await;
            pool.write(async move |connection| {
                database::queries::ci_workers::pair_worker(connection, &input).await
            })
            .await
            .unwrap()
        })
    };

    let (first, second) =
        tokio::join!(attempt(token_a, b"bearer-a"), attempt(token_b, b"bearer-b"));
    let outcomes = [first.unwrap(), second.unwrap()];
    let paired = outcomes
        .iter()
        .filter(|outcome| {
            matches!(outcome, database::queries::ci_workers::PairWorkerOutcome::Paired(_))
        })
        .count();
    let taken = outcomes
        .iter()
        .filter(|outcome| {
            matches!(outcome, database::queries::ci_workers::PairWorkerOutcome::NameTaken)
        })
        .count();
    assert_eq!((paired, taken), (1, 1), "{outcomes:?}");
}

#[tokio::test]
async fn rerun_job_refuses_dead_dependency_then_cascades_from_parent() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) =
        pair_named_worker(&setup.database, "dag-worker", vec!["nix".to_owned()], 2).await.unwrap();
    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: database::types::Commit::try_from("d".repeat(40)).unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![
            job_spec("eval", database::types::JobKind::NixEval, vec![], 1).unwrap(),
            job_spec("build", database::types::JobKind::NixBuild, vec!["eval"], 1).unwrap(),
        ],
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Created");
    };
    let eval_id = created.jobs[0].id;
    let build_id = created.jobs[1].id;
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();

    let database::queries::ci_runs::LeaseJobOutcome::Leased(eval_lease) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap()
    else {
        panic!("expected eval leased");
    };
    let completed = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                eval_id,
                eval_lease.lease_id,
                &database::queries::ci_runs::JobCompletion::Failed {
                    exit_code: std::num::NonZeroI32::new(1),
                    summary_markdown: None,
                },
                None,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(completed, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));

    let blocked = setup
        .database
        .write(async |connection| database::queries::ci_runs::rerun_job(connection, build_id).await)
        .await
        .unwrap();
    assert_eq!(blocked, database::queries::ci_runs::RerunJobOutcome::BlockedByDependency);

    let rerun_eval = setup
        .database
        .write(async |connection| database::queries::ci_runs::rerun_job(connection, eval_id).await)
        .await
        .unwrap();
    assert!(matches!(rerun_eval, database::queries::ci_runs::RerunJobOutcome::Requeued { .. }));

    let rerun_build = setup
        .database
        .write(async |connection| database::queries::ci_runs::rerun_job(connection, build_id).await)
        .await
        .unwrap();
    assert_eq!(rerun_build, database::queries::ci_runs::RerunJobOutcome::NotRerunnable);

    let after_rerun = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::get_run(connection, created.run.id).await
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after_rerun.run.lifecycle.state(), database::types::RunState::Waiting);
    assert_eq!(after_rerun.jobs[0].lifecycle.state(), database::types::JobState::Queued);
    assert_eq!(after_rerun.jobs[1].lifecycle.state(), database::types::JobState::Queued);
}

fn declared_project(
    slug: &str,
    owner: &str,
    repo: &str,
    github_repo_id: i64,
) -> Result<database::queries::ci_projects::DeclaredProject, Box<dyn std::error::Error>> {
    let authors = database::types::ci::TrustedAuthors::parse(vec!["lorenzolfm".to_owned()])?;
    Ok(database::queries::ci_projects::DeclaredProject {
        slug: database::types::ProjectSlug::try_from(slug)?,
        github_owner: database::types::GithubLogin::try_from(owner)?,
        github_repo: database::types::GithubRepoName::try_from(repo)?,
        github_repo_id: database::queries::ci_projects::DeclaredGithubRepoId::Explicit(
            database::types::PositiveBigint::try_from(github_repo_id)?,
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
        cache_name: None,
        cache_push_branches: database::types::ci::CachePushBranches::default(),
        hold_bot_pull_requests: false,
        before_merge_check: false,
        raise_pull_requests: false,
        enabled: true,
        reuse_pull_request_results: true,
    })
}

#[tokio::test]
async fn maximum_size_config_override_round_trips_through_project_reconciliation() {
    let setup = Setup::new().await;
    let mut project = declared_project("ci", "lorenzolfm", "ci", 1001).unwrap();
    let raw = format!("#{}", "x".repeat(database::types::CONFIG_TOML_BYTES_MAX - 1));
    let config = database::types::ConfigToml::try_from(raw).unwrap();
    project.config_override_toml = Some(config.clone());
    let declared =
        database::queries::ci_projects::DeclaredProjects::try_new(vec![project]).unwrap();
    let database::queries::ci_projects::ReconcileGitProjectsOutcome::Reconciled {
        upserted, ..
    } = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::reconcile_git_projects(connection, &declared).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Reconciled");
    };
    assert_eq!(upserted.len(), 1);
    assert_eq!(upserted[0].config_override_toml.as_ref(), Some(&config));
    let stored = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::get_project(connection, upserted[0].id).await
        })
        .await
        .unwrap();
    assert_eq!(stored.config_override_toml, Some(config));
}

#[tokio::test]
async fn reconcile_git_projects_refuses_to_rebind_existing_slug_to_different_github_repo_id() {
    let setup = Setup::new().await;
    let initial = database::queries::ci_projects::DeclaredProjects::try_new(vec![
        declared_project("ci", "lorenzolfm", "ci", 1001).unwrap(),
    ])
    .unwrap();
    let database::queries::ci_projects::ReconcileGitProjectsOutcome::Reconciled {
        upserted,
        disabled,
    } = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::reconcile_git_projects(connection, &initial).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Reconciled");
    };
    assert_eq!(upserted.len(), 1);
    assert_eq!(disabled.len(), 0);
    let original_id = upserted[0].id;

    let hijack = database::queries::ci_projects::DeclaredProjects::try_new(vec![
        declared_project("ci", "lorenzolfm", "other", 9999).unwrap(),
    ])
    .unwrap();
    let conflict = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::reconcile_git_projects(connection, &hijack).await
        })
        .await
        .unwrap();
    assert_eq!(
        conflict,
        database::queries::ci_projects::ReconcileGitProjectsOutcome::Conflict {
            slug: database::types::ProjectSlug::try_from("ci").unwrap(),
        }
    );

    let unchanged = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::get_project(connection, original_id).await
        })
        .await
        .unwrap();
    assert_eq!(unchanged.github_repo_id.map(|id| *id), Some(1001));
    assert_eq!(unchanged.github_repo.as_str(), "ci");

    let renamed = database::queries::ci_projects::DeclaredProjects::try_new(vec![
        declared_project("garimpo", "lorenzolfm", "garimpo", 1001).unwrap(),
    ])
    .unwrap();
    let database::queries::ci_projects::ReconcileGitProjectsOutcome::Reconciled {
        upserted: renamed_rows,
        ..
    } = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::reconcile_git_projects(connection, &renamed).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Reconciled for same github_repo_id rename");
    };
    assert_eq!(renamed_rows.len(), 1);
    assert_eq!(renamed_rows[0].id, original_id);
    assert_eq!(renamed_rows[0].slug.as_str(), "garimpo");
}

#[tokio::test]
async fn concurrent_reconcile_git_projects_succeeds_without_unique_violation() {
    let setup = Setup::new().await;
    let declared = std::sync::Arc::new(
        database::queries::ci_projects::DeclaredProjects::try_new(vec![
            declared_project("ci", "lorenzolfm", "ci", 2001).unwrap(),
        ])
        .unwrap(),
    );
    let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(2));
    let spawn_reconcile = || {
        let pool = setup.database.clone();
        let declared = std::sync::Arc::clone(&declared);
        let barrier = std::sync::Arc::clone(&barrier);
        tokio::spawn(async move {
            barrier.wait().await;
            pool.write(async move |connection| {
                database::queries::ci_projects::reconcile_git_projects(connection, &declared).await
            })
            .await
            .unwrap()
        })
    };

    let (first, second) = tokio::join!(spawn_reconcile(), spawn_reconcile());
    for outcome in [first.unwrap(), second.unwrap()] {
        assert!(
            matches!(
                outcome,
                database::queries::ci_projects::ReconcileGitProjectsOutcome::Reconciled { .. }
            ),
            "{outcome:?}"
        );
    }
}

#[tokio::test]
async fn pairing_token_machine_name_is_immutable_and_enforced_by_store_trigger() {
    let setup = Setup::new().await;
    let digest = database::types::ci::CiTokenDigest::from_token_bytes(b"bound-store-trigger");
    let labels = database::types::ci::Labels::empty();
    let machine = database::types::WorkerName::try_from("homelab-2").unwrap();
    let ttl =
        database::queries::ci_workers::PairingTokenTtl::try_new(std::time::Duration::from_secs(60))
            .unwrap();
    let created = setup
        .database
        .write(async |connection| {
            database::queries::ci_workers::create_pairing_token(
                connection,
                &digest,
                &labels,
                &database::types::ci::CodeRule::AnyRun,
                Some(&machine),
                ttl,
            )
            .await
        })
        .await
        .unwrap();

    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    let drive = tokio::spawn(async move {
        let _ = connection.await;
    });

    let mutate_err = client
        .execute(
            "UPDATE pairing_tokens SET machine_name = 'other-host' WHERE id = $1",
            &[&*created.id],
        )
        .await
        .unwrap_err();
    assert_eq!(
        mutate_err.as_db_error().and_then(tokio_postgres::error::DbError::constraint),
        Some("pairing_tokens_immutable"),
        "{mutate_err}"
    );

    client
        .execute(
            "UPDATE pairing_tokens SET consumed_at = created_at WHERE id = $1",
            &[&*created.id],
        )
        .await
        .unwrap();

    let mismatch_err = client
        .execute(
            "INSERT INTO workers (
               code_rule, name, paired_from_token_id, token_sha256, status, os, arch,
               cpu_cores, memory_mib, disk_free_mib,
               cap_nix, cap_nix_eval_jobs, cap_podman, cap_docker,
               labels, max_concurrency, paused, accepting_work,
               created_at, last_heartbeat_at
             ) VALUES (
               'any_run', 'wrong-host', $1, decode(repeat('07', 32), 'hex'), 'online', 'linux',
               'x86_64',
               4, 8192, 1000,
               true, false, false, false, '{}', 1, false, true,
               now(), now()
             )",
            &[&*created.id],
        )
        .await
        .unwrap_err();
    assert_eq!(
        mismatch_err.as_db_error().and_then(tokio_postgres::error::DbError::constraint),
        Some("workers_match_pairing_token_machine"),
        "{mismatch_err}"
    );
    drop(client);
    drive.await.unwrap();
}

#[tokio::test]
async fn update_project_installation_id_uses_cas_and_create_run_rejects_uninstalled() {
    let setup = Setup::new().await;
    let mut entry = declared_project("cas-repo", "lorenzolfm", "cas-repo", 3001).unwrap();
    entry.installation = database::queries::ci_projects::DeclaredInstallation::NotInstalled;
    let declared = database::queries::ci_projects::DeclaredProjects::try_new(vec![entry]).unwrap();
    let database::queries::ci_projects::ReconcileGitProjectsOutcome::Reconciled {
        upserted, ..
    } = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::reconcile_git_projects(connection, &declared).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Reconciled");
    };
    let project_id = upserted[0].id;
    assert_eq!(upserted[0].installation_id, None);

    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: database::types::Commit::try_from("a".repeat(40)).unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![database::queries::ci_runs::NewJobSpec {
            name: database::types::JobName::try_from("flake-check").unwrap(),
            kind: database::types::JobKind::Step,
            depends_on: database::types::ci::JobDependencies::empty(),
            required_arch: database::types::WorkerArch::X86_64,
            required_labels: database::types::ci::Labels::empty(),
            spec_json: database::types::ci::JobSpecJson::parse_str("{}").unwrap(),
            max_attempts: database::types::ci::MaxAttempts::DEFAULT,
            matrix: None,
            reuse_key: None,
        }],
    };
    let rejected = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap();
    assert_eq!(rejected, database::queries::ci_runs::CreateRunOutcome::AppNotInstalled);

    let id_one = database::types::PositiveBigint::try_from(101).unwrap();
    let id_two = database::types::PositiveBigint::try_from(202).unwrap();
    let first = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::update_project_installation_id(
                connection,
                project_id,
                None,
                Some(id_one),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(first, database::queries::ci_projects::UpdateInstallationIdOutcome::Updated);

    let stale_set = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::update_project_installation_id(
                connection,
                project_id,
                None,
                Some(id_two),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(stale_set, database::queries::ci_projects::UpdateInstallationIdOutcome::Unchanged);

    let stale_clear = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::update_project_installation_id(
                connection,
                project_id,
                Some(id_two),
                None,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(stale_clear, database::queries::ci_projects::UpdateInstallationIdOutcome::Unchanged);

    let current = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::get_project(connection, project_id).await
        })
        .await
        .unwrap();
    assert_eq!(current.installation_id, Some(id_one));
}

#[tokio::test]
async fn append_log_chunks_and_batched_cursors_match_offsets() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) =
        pair_named_worker(&setup.database, "log-batch-worker", vec!["nix".to_owned()], 2)
            .await
            .unwrap();
    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: "c".repeat(40).parse().unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![
            job_spec("logged", database::types::JobKind::Step, vec![], 1).unwrap(),
            job_spec("silent", database::types::JobKind::Step, vec![], 1).unwrap(),
        ],
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Created run");
    };
    let logged_job_id = created.jobs[0].id;
    let silent_job_id = created.jobs[1].id;
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60)).unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap()
    else {
        panic!("expected leased job");
    };
    assert_eq!(leased.job.id, logged_job_id);

    let batch_one = vec![
        database::queries::ci_runs::LogChunkInput {
            received_at: None,
            stream: database::types::JobLogStream::Stdout,
            data: database::types::ci::JobLogChunkData::try_new(b"alpha\n".to_vec()).unwrap(),
            position: None,
        },
        database::queries::ci_runs::LogChunkInput {
            received_at: None,
            stream: database::types::JobLogStream::Stderr,
            data: database::types::ci::JobLogChunkData::try_new(b"beta-line\n".to_vec()).unwrap(),
            position: None,
        },
        database::queries::ci_runs::LogChunkInput {
            received_at: None,
            stream: database::types::JobLogStream::System,
            data: database::types::ci::JobLogChunkData::try_new(b"ok".to_vec()).unwrap(),
            position: None,
        },
    ];
    let mut invalid = batch_one[0].clone();
    invalid.received_at = Some(time::OffsetDateTime::from_unix_timestamp(-62_135_596_801).unwrap());
    let rejected = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::append_log_chunks(
                connection,
                worker.id,
                logged_job_id,
                leased.lease_id,
                std::slice::from_ref(&invalid),
            )
            .await
        })
        .await;
    assert!(matches!(
        rejected,
        Err(database::Error::Query(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::CheckViolation,
            ref info,
        ))) if info.constraint_name() == Some("job_log_chunks_received_at_range")
    ));

    let first = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::append_log_chunks(
                connection,
                worker.id,
                logged_job_id,
                leased.lease_id,
                &batch_one,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(
        first,
        database::queries::ci_runs::AppendLogChunksOutcome::Appended(
            database::queries::ci_runs::AppendedLogChunks {
                chunks_accepted: 3,
                chunks_stored: 3,
                last_seq: Some(database::types::NonNegativeBigint::try_from(2).unwrap()),
                total_bytes: database::types::NonNegativeInteger::try_from(18).unwrap(),
                truncated: false,
            }
        )
    );

    let batch_two = vec![database::queries::ci_runs::LogChunkInput {
        received_at: None,
        stream: database::types::JobLogStream::Stdout,
        data: database::types::ci::JobLogChunkData::try_new(b"tail!".to_vec()).unwrap(),
        position: None,
    }];
    let second = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::append_log_chunks(
                connection,
                worker.id,
                logged_job_id,
                leased.lease_id,
                &batch_two,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(
        second,
        database::queries::ci_runs::AppendLogChunksOutcome::Appended(
            database::queries::ci_runs::AppendedLogChunks {
                chunks_accepted: 1,
                chunks_stored: 1,
                last_seq: Some(database::types::NonNegativeBigint::try_from(3).unwrap()),
                total_bytes: database::types::NonNegativeInteger::try_from(23).unwrap(),
                truncated: false,
            }
        )
    );

    let total_bytes = setup
        .database
        .read(async |connection| {
            database::queries::mcp_read::get_job_log_total_bytes(connection, logged_job_id).await
        })
        .await
        .unwrap();
    assert_eq!(total_bytes, 23);

    let empty_bytes = setup
        .database
        .read(async |connection| {
            database::queries::mcp_read::get_job_log_total_bytes(connection, silent_job_id).await
        })
        .await
        .unwrap();
    assert_eq!(empty_bytes, 0);

    let cursors: std::collections::BTreeMap<_, _> = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::read_job_log_cursors(
                connection,
                &[logged_job_id, silent_job_id],
            )
            .await
        })
        .await
        .unwrap()
        .into_iter()
        .collect();
    assert_eq!(
        cursors[&logged_job_id].latest_seq,
        Some(database::types::NonNegativeBigint::try_from(3).unwrap())
    );
    assert_eq!(cursors[&silent_job_id].latest_seq, None);
}

#[tokio::test]
async fn expire_stale_leases_detailed_batches_mixed_transitions_per_run() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) =
        pair_named_worker(&setup.database, "batch-worker", vec!["nix".to_owned()], 16)
            .await
            .unwrap();
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();

    let run1_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: "1".repeat(40).parse().unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![
            job_spec("requeue-a", database::types::JobKind::Step, vec![], 2).unwrap(),
            job_spec("requeue-b", database::types::JobKind::Step, vec![], 2).unwrap(),
            job_spec("lost-a", database::types::JobKind::Step, vec![], 1).unwrap(),
            job_spec("lost-b", database::types::JobKind::Step, vec![], 1).unwrap(),
            job_spec("downstream", database::types::JobKind::Step, vec!["lost-a"], 2).unwrap(),
        ],
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(run1_created) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run1_input).await
        })
        .await
        .unwrap()
    else {
        panic!("expected run1 created");
    };
    let run1_id = run1_created.run.id;

    let run2_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: "2".repeat(40).parse().unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![
            job_spec("retry-1", database::types::JobKind::Step, vec![], 2).unwrap(),
            job_spec("retry-2", database::types::JobKind::Step, vec![], 2).unwrap(),
        ],
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(run2_created) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run2_input).await
        })
        .await
        .unwrap()
    else {
        panic!("expected run2 created");
    };
    let run2_id = run2_created.run.id;

    let mut first_lost_lease = None;
    let mut second_lost_lease = None;
    for _ in 0..6 {
        let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
            })
            .await
            .unwrap()
        else {
            panic!("expected job leased");
        };
        if leased.job.name.as_str() == "lost-a" {
            first_lost_lease = Some((leased.job.id, leased.lease_id));
        } else if leased.job.name.as_str() == "lost-b" {
            second_lost_lease = Some((leased.job.id, leased.lease_id));
        }
    }
    let (mut first_lost_job, mut first_lost_fence) = first_lost_lease.unwrap();
    let (mut second_lost_job, mut second_lost_fence) = second_lost_lease.unwrap();
    for _ in 0..2 {
        setup.advance(std::time::Duration::from_secs(31));
        for (job_id, lease_id) in
            [(first_lost_job, first_lost_fence), (second_lost_job, second_lost_fence)]
        {
            let expired = setup
                .database
                .write(async |connection| {
                    database::queries::ci_runs::expire_lease(connection, job_id, lease_id).await
                })
                .await
                .unwrap();
            assert!(matches!(expired, database::queries::ci_runs::ExpireLeaseOutcome::Requeued(_)));
        }
        for _ in 0..2 {
            let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = setup
                .database
                .write(async |connection| {
                    database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl)
                        .await
                })
                .await
                .unwrap()
            else {
                panic!("expected requeued lost job to be leased again");
            };
            if leased.job.name.as_str() == "lost-a" {
                first_lost_job = leased.job.id;
                first_lost_fence = leased.lease_id;
            } else if leased.job.name.as_str() == "lost-b" {
                second_lost_job = leased.job.id;
                second_lost_fence = leased.lease_id;
            }
        }
    }
    let started = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker.id,
                first_lost_job,
                first_lost_fence,
                lease_ttl,
                true,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(started, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));

    let run1_before = setup
        .database
        .read(async |connection| database::queries::ci_runs::get_run(connection, run1_id).await)
        .await
        .unwrap()
        .unwrap();
    let run2_before = setup
        .database
        .read(async |connection| database::queries::ci_runs::get_run(connection, run2_id).await)
        .await
        .unwrap()
        .unwrap();

    setup.advance(std::time::Duration::from_secs(31));

    let batch = std::num::NonZeroU16::new(32).unwrap();
    let expired = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::expire_stale_leases_detailed(connection, batch).await
        })
        .await
        .unwrap();
    assert_eq!(expired.total(), 6);
    assert_eq!(expired.details.len(), 6);
    assert!(
        expired
            .details
            .iter()
            .all(|detail| detail.expired_for >= std::time::Duration::from_secs(1)),
        "{:?}",
        expired.details
    );
    assert_eq!(expired.terminated.len(), 3);

    let terminated_by_name: std::collections::BTreeMap<&str, _> =
        expired.terminated.iter().map(|entry| (entry.job_name.as_str(), entry)).collect();
    let term_lost_a = terminated_by_name.get("lost-a").unwrap();
    assert_eq!(term_lost_a.state, database::types::TerminalJobState::WorkerLost);
    assert_eq!(term_lost_a.worker.unwrap().worker_id, worker.id);
    assert!(term_lost_a.worker.unwrap().started_at.is_some());

    let term_lost_b = terminated_by_name.get("lost-b").unwrap();
    assert_eq!(term_lost_b.state, database::types::TerminalJobState::WorkerLost);
    assert_eq!(term_lost_b.worker.unwrap().worker_id, worker.id);
    assert!(term_lost_b.worker.unwrap().started_at.is_none());

    let term_downstream = terminated_by_name.get("downstream").unwrap();
    assert_eq!(term_downstream.state, database::types::TerminalJobState::Cancelled);
    assert!(term_downstream.worker.is_none());

    let run1_after = setup
        .database
        .read(async |connection| database::queries::ci_runs::get_run(connection, run1_id).await)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(*run1_after.run.version, *run1_before.run.version + 1);
    assert_eq!(run1_after.run.lifecycle.state(), database::types::RunState::Waiting);
    let run1_states: std::collections::BTreeMap<&str, database::types::JobState> =
        run1_after.jobs.iter().map(|job| (job.name.as_str(), job.lifecycle.state())).collect();
    assert_eq!(run1_states.get("requeue-a"), Some(&database::types::JobState::Queued));
    assert_eq!(run1_states.get("requeue-b"), Some(&database::types::JobState::Queued));
    assert_eq!(run1_states.get("lost-a"), Some(&database::types::JobState::WorkerLost));
    assert_eq!(run1_states.get("lost-b"), Some(&database::types::JobState::WorkerLost));
    assert_eq!(run1_states.get("downstream"), Some(&database::types::JobState::Cancelled));

    let run2_after = setup
        .database
        .read(async |connection| database::queries::ci_runs::get_run(connection, run2_id).await)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(*run2_after.run.version, *run2_before.run.version + 1);
    assert_eq!(run2_after.run.lifecycle.state(), database::types::RunState::Waiting);
    for job in &run2_after.jobs {
        assert_eq!(job.lifecycle.state(), database::types::JobState::Queued);
    }
}

struct RecordedSpans {
    spans: opentelemetry_sdk::trace::InMemorySpanExporter,
    _subscriber: tracing::subscriber::DefaultGuard,
}

struct StatementSummary {
    select_count: usize,
    update_count: usize,
    delete_count: usize,
    total_count: usize,
    total_duration_seconds: f64,
}

impl RecordedSpans {
    fn start() -> Self {
        let spans = opentelemetry_sdk::trace::InMemorySpanExporter::default();
        let traces = opentelemetry_sdk::trace::SdkTracerProvider::builder()
            .with_simple_exporter(spans.clone())
            .build();
        let layer = tracing_opentelemetry::layer().with_tracer(traces.tracer("test"));
        let subscriber = tracing_subscriber::registry().with(layer);
        Self { spans, _subscriber: tracing::subscriber::set_default(subscriber) }
    }

    fn reset(&self) {
        self.spans.reset();
    }

    fn last_write_transaction(&self) -> Result<StatementSummary, Box<dyn std::error::Error>> {
        let finished = self.spans.get_finished_spans()?;
        let write_span = finished
            .iter()
            .rev()
            .find(|span| span.name == "write transaction")
            .ok_or("no write transaction span recorded")?;
        let mut select_count = 0usize;
        let mut update_count = 0usize;
        let mut delete_count = 0usize;
        let mut total_count = 0usize;
        let mut total_duration_seconds = 0.0f64;
        for event in write_span.events.iter() {
            total_count += 1;
            if event.name == "SELECT" {
                select_count += 1;
            } else if event.name == "UPDATE" {
                update_count += 1;
            } else if event.name == "DELETE" {
                delete_count += 1;
            }
            for attr in &event.attributes {
                if attr.key.as_str() == "db.client.operation.duration"
                    && let opentelemetry::Value::F64(seconds) = attr.value
                {
                    total_duration_seconds += seconds;
                }
            }
        }
        Ok(StatementSummary {
            select_count,
            update_count,
            delete_count,
            total_count,
            total_duration_seconds,
        })
    }
}

fn custom_job_spec(
    name: &str,
    kind: database::types::JobKind,
    depends_on: Vec<&str>,
    required_arch: database::types::WorkerArch,
    required_labels: Vec<String>,
) -> Result<database::queries::ci_runs::NewJobSpec, Box<dyn std::error::Error>> {
    let job_name = database::types::JobName::try_from(name)?;
    let deps = database::types::ci::JobDependencies::parse(
        depends_on.into_iter().map(str::to_owned).collect(),
        &job_name,
    )?;
    Ok(database::queries::ci_runs::NewJobSpec {
        name: job_name,
        kind,
        depends_on: deps,
        required_arch,
        required_labels: database::types::ci::Labels::parse(required_labels)?,
        spec_json: database::types::ci::JobSpecJson::try_new(serde_json::json!({ "attr": name }))?,
        max_attempts: database::types::ci::MaxAttempts::DEFAULT,
        matrix: None,
        reuse_key: None,
    })
}

async fn create_run_with_jobs(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    sha_seed: usize,
    jobs: Vec<database::queries::ci_runs::NewJobSpec>,
) -> Result<database::queries::ci_runs::RunWithJobs, Box<dyn std::error::Error>> {
    let head_sha = format!("{sha_seed:040x}").parse()?;
    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main")?,
        head_sha,
        actor: database::types::GithubActor::try_from("lorenzolfm")?,
        jobs,
    };
    let created = pool
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await?;
    let database::queries::ci_runs::CreateRunOutcome::Created(run) = created else {
        return Err(format!("expected Created, got {created:?}").into());
    };
    Ok(*run)
}

async fn pair_worker_with_caps(
    pool: &database::Pool,
    name: &str,
    labels: Vec<String>,
    caps: database::types::ci::WorkerCapabilities,
    max_concurrency: i16,
) -> Result<database::queries::ci_workers::Worker, Box<dyn std::error::Error>> {
    let pairing_digest =
        database::types::ci::CiTokenDigest::from_token_bytes(format!("pair-{name}").as_bytes());
    let bearer_digest =
        database::types::ci::CiTokenDigest::from_token_bytes(format!("bearer-{name}").as_bytes());
    let token_labels = database::types::ci::Labels::parse(labels)?;
    let ttl = database::queries::ci_workers::PairingTokenTtl::try_new(
        std::time::Duration::from_mins(10),
    )?;
    pool.write(async |connection| {
        database::queries::ci_workers::create_pairing_token(
            connection,
            &pairing_digest,
            &token_labels,
            &database::types::ci::CodeRule::AnyRun,
            None,
            ttl,
        )
        .await
    })
    .await?;
    let input = database::queries::ci_workers::PairWorkerInput {
        pairing_token_digest: pairing_digest,
        worker_token_digest: bearer_digest,
        name: database::types::WorkerName::try_from(name)?,
        target: database::types::ci::WorkerTarget::X86_64Linux,
        hardware: hardware()?,
        capabilities: caps,
        labels: database::types::ci::Labels::empty(),
        max_concurrency: database::types::ci::MaxConcurrency::try_new(max_concurrency)?,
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
        return Err(format!("expected Paired, got {paired:?}").into());
    };
    Ok(worker)
}

async fn succeed_leased_job(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    lease_ttl: database::queries::ci_runs::LeaseTtl,
) -> Result<(), Box<dyn std::error::Error>> {
    let renewed = pool
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection, worker_id, job_id, lease_id, lease_ttl, true,
            )
            .await
        })
        .await?;
    if !matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }) {
        return Err(format!("expected Renewed, got {renewed:?}").into());
    }
    let completed = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker_id,
                job_id,
                lease_id,
                &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
                None,
            )
            .await
        })
        .await?;
    if !matches!(completed, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }) {
        return Err(format!("expected Completed, got {completed:?}").into());
    }
    Ok(())
}

#[tokio::test]
async fn lease_next_job_batches_run_state_and_dependency_checks_on_blocked_queue() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) = pair_named_worker(&setup.database, "batch-worker", vec!["nix".to_owned()], 4)
        .await
        .unwrap();
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();

    for run_idx in 0usize..16 {
        let mut jobs = vec![
            custom_job_spec(
                "gate",
                database::types::JobKind::Step,
                vec![],
                database::types::WorkerArch::Aarch64,
                vec!["nix".to_owned()],
            )
            .unwrap(),
        ];
        for dep_idx in 0usize..4 {
            jobs.push(
                custom_job_spec(
                    &format!("blocked-{dep_idx}"),
                    database::types::JobKind::Step,
                    vec!["gate"],
                    database::types::WorkerArch::X86_64,
                    vec!["nix".to_owned()],
                )
                .unwrap(),
            );
        }
        create_run_with_jobs(&setup.database, project.id, run_idx + 1, jobs).await.unwrap();
        setup.advance(std::time::Duration::from_secs(1));
    }

    let recorded = RecordedSpans::start();
    let blocked = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    assert_eq!(blocked, database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob);
    let blocked_summary = recorded.last_write_transaction().unwrap();
    assert!(
        blocked_summary.select_count <= 5,
        "expected <= 5 SELECTs for 64 blocked jobs, got {} (total={}, duration={:.6}s)",
        blocked_summary.select_count,
        blocked_summary.total_count,
        blocked_summary.total_duration_seconds,
    );

    let trailing_run = create_run_with_jobs(
        &setup.database,
        project.id,
        100,
        vec![
            job_spec("ready-gate", database::types::JobKind::Step, vec![], 1).unwrap(),
            job_spec("trailing-eligible", database::types::JobKind::Step, vec!["ready-gate"], 1)
                .unwrap(),
        ],
    )
    .await
    .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(gate_lease) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap()
    else {
        panic!("expected ready-gate leased");
    };
    assert_eq!(gate_lease.job.name.as_str(), "ready-gate");
    setup.advance(std::time::Duration::from_secs(2));
    succeed_leased_job(
        &setup.database,
        worker.id,
        trailing_run.jobs[0].id,
        gate_lease.lease_id,
        lease_ttl,
    )
    .await
    .unwrap();

    recorded.reset();
    let trailing = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = trailing else {
        panic!("expected trailing-eligible leased, got {trailing:?}");
    };
    assert_eq!(leased.job.name.as_str(), "trailing-eligible");
    let trailing_summary = recorded.last_write_transaction().unwrap();
    assert!(
        trailing_summary.select_count <= 6,
        "expected <= 6 SELECTs for trailing job, got {} (total={}, duration={:.6}s)",
        trailing_summary.select_count,
        trailing_summary.total_count,
        trailing_summary.total_duration_seconds,
    );
}

#[tokio::test]
async fn lease_next_job_selects_first_unblocked_without_extra_dependency_queries() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) =
        pair_named_worker(&setup.database, "fast-worker", vec!["nix".to_owned()], 4).await.unwrap();
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();

    create_run_with_jobs(
        &setup.database,
        project.id,
        1,
        vec![job_spec("first-free", database::types::JobKind::Step, vec![], 1).unwrap()],
    )
    .await
    .unwrap();
    setup.advance(std::time::Duration::from_secs(1));
    create_run_with_jobs(
        &setup.database,
        project.id,
        2,
        vec![
            custom_job_spec(
                "gate",
                database::types::JobKind::Step,
                vec![],
                database::types::WorkerArch::Aarch64,
                vec!["nix".to_owned()],
            )
            .unwrap(),
            job_spec("later-blocked", database::types::JobKind::Step, vec!["gate"], 1).unwrap(),
        ],
    )
    .await
    .unwrap();

    let recorded = RecordedSpans::start();
    let first = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(first_leased) = first else {
        panic!("expected first-free leased, got {first:?}");
    };
    assert_eq!(first_leased.job.name.as_str(), "first-free");
    let fast_summary = recorded.last_write_transaction().unwrap();
    assert_eq!(
        fast_summary.select_count, 6,
        "fast path should issue 6 SELECTs (worker, active leases, candidates, fleet, \
         locked candidate, pg_notify)",
    );

    setup.advance(std::time::Duration::from_secs(1));
    create_run_with_jobs(
        &setup.database,
        project.id,
        3,
        vec![job_spec("middle-free", database::types::JobKind::Step, vec![], 1).unwrap()],
    )
    .await
    .unwrap();
    setup.advance(std::time::Duration::from_secs(1));
    for idx in 0usize..66 {
        create_run_with_jobs(
            &setup.database,
            project.id,
            10 + idx,
            vec![
                custom_job_spec(
                    "gate",
                    database::types::JobKind::Step,
                    vec![],
                    database::types::WorkerArch::Aarch64,
                    vec!["nix".to_owned()],
                )
                .unwrap(),
                job_spec("tail-blocked", database::types::JobKind::Step, vec!["gate"], 1).unwrap(),
            ],
        )
        .await
        .unwrap();
    }

    recorded.reset();
    let middle = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(middle_leased) = middle else {
        panic!("expected middle-free leased, got {middle:?}");
    };
    assert_eq!(middle_leased.job.name.as_str(), "middle-free");
    let middle_summary = recorded.last_write_transaction().unwrap();
    assert_eq!(middle_summary.select_count, 6, "dependency checks belong in the candidate query");
}

#[tokio::test]
async fn lease_next_job_enforces_multi_dep_blocking_and_created_at_ordering() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) = pair_named_worker(&setup.database, "order-worker", vec!["nix".to_owned()], 4)
        .await
        .unwrap();
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();

    let run = create_run_with_jobs(
        &setup.database,
        project.id,
        1,
        vec![
            job_spec("dep-a", database::types::JobKind::Step, vec![], 1).unwrap(),
            job_spec("dep-b", database::types::JobKind::Step, vec![], 1).unwrap(),
            job_spec("joined", database::types::JobKind::Step, vec!["dep-a", "dep-b"], 1).unwrap(),
        ],
    )
    .await
    .unwrap();

    let database::queries::ci_runs::LeaseJobOutcome::Leased(lease_a) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap()
    else {
        panic!("expected dep-a leased");
    };
    let database::queries::ci_runs::LeaseJobOutcome::Leased(lease_b) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap()
    else {
        panic!("expected dep-b leased");
    };
    assert_eq!(lease_a.job.name.as_str(), "dep-a");
    assert_eq!(lease_b.job.name.as_str(), "dep-b");

    setup.advance(std::time::Duration::from_secs(5));
    succeed_leased_job(&setup.database, worker.id, run.jobs[0].id, lease_a.lease_id, lease_ttl)
        .await
        .unwrap();

    let still_blocked = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    assert_eq!(still_blocked, database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob);

    setup.advance(std::time::Duration::from_secs(5));
    create_run_with_jobs(
        &setup.database,
        project.id,
        2,
        vec![job_spec("later-free", database::types::JobKind::Step, vec![], 1).unwrap()],
    )
    .await
    .unwrap();

    setup.advance(std::time::Duration::from_secs(5));
    let dep_b_finished_at = *setup.clock.lock().unwrap();
    succeed_leased_job(&setup.database, worker.id, run.jobs[1].id, lease_b.lease_id, lease_ttl)
        .await
        .unwrap();

    let next = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(joined_lease) = next else {
        panic!("expected joined leased ahead of later-free, got {next:?}");
    };
    assert_eq!(joined_lease.job.name.as_str(), "joined");
    assert_eq!(joined_lease.queued_at, dep_b_finished_at);
}

#[tokio::test]
async fn lease_next_job_filters_by_worker_capabilities_and_labels() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let limited_caps = database::types::ci::WorkerCapabilities::new(
        database::types::ci::NixCapability::Absent,
        false,
        false,
    );
    let worker = pair_worker_with_caps(
        &setup.database,
        "limited-worker",
        vec!["fast".to_owned()],
        limited_caps,
        2,
    )
    .await
    .unwrap();
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();

    create_run_with_jobs(
        &setup.database,
        project.id,
        1,
        vec![
            custom_job_spec(
                "needs-eval",
                database::types::JobKind::NixEval,
                vec![],
                database::types::WorkerArch::X86_64,
                vec!["fast".to_owned()],
            )
            .unwrap(),
            custom_job_spec(
                "needs-nix",
                database::types::JobKind::NixBuild,
                vec![],
                database::types::WorkerArch::X86_64,
                vec!["fast".to_owned()],
            )
            .unwrap(),
            custom_job_spec(
                "needs-gpu",
                database::types::JobKind::Step,
                vec![],
                database::types::WorkerArch::X86_64,
                vec!["gpu".to_owned()],
            )
            .unwrap(),
            custom_job_spec(
                "matching-step",
                database::types::JobKind::Step,
                vec![],
                database::types::WorkerArch::X86_64,
                vec!["fast".to_owned()],
            )
            .unwrap(),
        ],
    )
    .await
    .unwrap();

    let leased = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(job_lease) = leased else {
        panic!("expected matching-step leased, got {leased:?}");
    };
    assert_eq!(job_lease.job.name.as_str(), "matching-step");

    let none_left = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    assert_eq!(none_left, database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob);
}

#[tokio::test]
async fn lease_next_job_finds_ready_work_beyond_a_full_batch_of_blocked_jobs() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) = pair_named_worker(&setup.database, "chunk-worker", vec!["nix".to_owned()], 4)
        .await
        .unwrap();
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();

    let bot = create_triggered_run_as(
        &setup.database,
        project.id,
        database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        "refs/heads/topic",
        100,
        "example-bot[bot]",
    )
    .await
    .unwrap();
    assert_eq!(bot.run.priority, database::types::ci::RunPriority::Low);
    setup.advance(std::time::Duration::from_secs(1));
    let runs = 66;
    let blocked_per_run = 8;
    assert!(runs * blocked_per_run > usize::from(database::queries::ci_runs::RUN_JOBS_MAX));
    for run_idx in 0..runs {
        let mut jobs = vec![
            custom_job_spec(
                "gate",
                database::types::JobKind::Step,
                vec![],
                database::types::WorkerArch::Aarch64,
                vec!["nix".to_owned()],
            )
            .unwrap(),
        ];
        for index in 0..blocked_per_run {
            jobs.push(
                job_spec(
                    &format!("blocked-{index}"),
                    database::types::JobKind::Step,
                    vec!["gate"],
                    1,
                )
                .unwrap(),
            );
        }
        create_run_with_jobs(&setup.database, project.id, run_idx + 1, jobs).await.unwrap();
    }

    setup.advance(std::time::Duration::from_secs(1));
    let bot_lease = lease_ready_job(&setup.database, worker.id, lease_ttl).await.unwrap();
    assert_eq!(bot_lease.run.id, bot.run.id);
    let tail_run = create_run_with_jobs(
        &setup.database,
        project.id,
        200,
        vec![
            job_spec("tail-gate", database::types::JobKind::Step, vec![], 1).unwrap(),
            job_spec("tail-ready", database::types::JobKind::Step, vec!["tail-gate"], 1).unwrap(),
        ],
    )
    .await
    .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(tail_gate_lease) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap()
    else {
        panic!("expected tail-gate leased");
    };
    setup.advance(std::time::Duration::from_secs(1));
    succeed_leased_job(
        &setup.database,
        worker.id,
        tail_run.jobs[0].id,
        tail_gate_lease.lease_id,
        lease_ttl,
    )
    .await
    .unwrap();

    let recorded = RecordedSpans::start();
    let outcome = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = outcome else {
        panic!("expected tail-ready leased across > 64 runs, got {outcome:?}");
    };
    assert_eq!(leased.job.name.as_str(), "tail-ready");
    let summary = recorded.last_write_transaction().unwrap();
    assert_eq!(summary.select_count, 6, "no extra SELECTs for blocked jobs");
}

#[tokio::test]
async fn reconcile_nullable_github_repo_id_and_list_projects_reports_last_run_flake_checks() {
    let setup = Setup::new().await;
    let mut missing = declared_project("unseen", "lorenzolfm", "unseen", 4001).unwrap();
    missing.github_repo_id = database::queries::ci_projects::DeclaredGithubRepoId::NotVisible;
    missing.installation = database::queries::ci_projects::DeclaredInstallation::NotInstalled;
    let declared =
        database::queries::ci_projects::DeclaredProjects::try_new(vec![missing]).unwrap();
    let database::queries::ci_projects::ReconcileGitProjectsOutcome::Reconciled {
        upserted, ..
    } = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::reconcile_git_projects(connection, &declared).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Reconciled");
    };
    let project_id = upserted[0].id;
    assert_eq!(upserted[0].github_repo_id, None);
    assert_eq!(upserted[0].installation_id, None);

    let needing = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::list_git_projects_needing_github_resolution(connection)
                .await
        })
        .await
        .unwrap();
    assert_eq!(needing.len(), 1);
    assert_eq!(needing[0].id, project_id);

    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: database::types::Commit::try_from("b".repeat(40)).unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![database::queries::ci_runs::NewJobSpec {
            name: database::types::JobName::try_from("flake-check").unwrap(),
            kind: database::types::JobKind::Step,
            depends_on: database::types::ci::JobDependencies::empty(),
            required_arch: database::types::WorkerArch::X86_64,
            required_labels: database::types::ci::Labels::empty(),
            spec_json: database::types::ci::JobSpecJson::parse_str("{}").unwrap(),
            max_attempts: database::types::ci::MaxAttempts::DEFAULT,
            matrix: None,
            reuse_key: None,
        }],
    };
    let rejected = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap();
    assert_eq!(rejected, database::queries::ci_runs::CreateRunOutcome::AppNotInstalled);

    let resolved_repo_id = database::types::PositiveBigint::try_from(4001).unwrap();
    let resolved_inst_id = database::types::PositiveBigint::try_from(999).unwrap();
    let updated_repo = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::update_project_github_repo_id(
                connection,
                project_id,
                None,
                Some(resolved_repo_id),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(updated_repo, database::queries::ci_projects::UpdateGithubRepoIdOutcome::Updated);
    let updated_inst = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::update_project_installation_id(
                connection,
                project_id,
                None,
                Some(resolved_inst_id),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(updated_inst, database::queries::ci_projects::UpdateInstallationIdOutcome::Updated);

    let mut transient = declared_project("unseen", "lorenzolfm", "unseen", 4001).unwrap();
    transient.github_repo_id = database::queries::ci_projects::DeclaredGithubRepoId::Unresolved;
    transient.installation = database::queries::ci_projects::DeclaredInstallation::Unresolved;
    let transient_declared =
        database::queries::ci_projects::DeclaredProjects::try_new(vec![transient]).unwrap();
    let database::queries::ci_projects::ReconcileGitProjectsOutcome::Reconciled {
        upserted: after_transient,
        ..
    } = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::reconcile_git_projects(connection, &transient_declared)
                .await
        })
        .await
        .unwrap()
    else {
        panic!("expected Reconciled");
    };
    assert_eq!(after_transient[0].github_repo_id, Some(resolved_repo_id));
    assert_eq!(after_transient[0].installation_id, Some(resolved_inst_id));

    let (worker, _) =
        pair_named_worker(&setup.database, "flake-probe-worker", Vec::new(), 1).await.unwrap();
    let run_one = match setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap()
    {
        database::queries::ci_runs::CreateRunOutcome::Created(created) => created,
        other => panic!("expected Created, got {other:?}"),
    };
    let lease_one = match setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(
                connection,
                worker.id,
                database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))
                    .unwrap(),
            )
            .await
        })
        .await
        .unwrap()
    {
        database::queries::ci_runs::LeaseJobOutcome::Leased(leased) => leased,
        other => panic!("expected Leased, got {other:?}"),
    };
    let renewed_one = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker.id,
                run_one.jobs[0].id,
                lease_one.lease_id,
                database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))
                    .unwrap(),
                true,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(renewed_one, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
    let completed_one = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                run_one.jobs[0].id,
                lease_one.lease_id,
                &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
                Some(false),
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(
        completed_one,
        database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
    ));

    let limit = std::num::NonZeroU16::new(20).unwrap();
    let after_run_one = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::list_projects(connection, limit).await
        })
        .await
        .unwrap();
    assert_eq!(after_run_one[0].last_run_has_x86_64_linux_checks, Some(false));

    let run_two = match setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap()
    {
        database::queries::ci_runs::CreateRunOutcome::Created(created) => created,
        other => panic!("expected Created, got {other:?}"),
    };
    let lease_two = match setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(
                connection,
                worker.id,
                database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))
                    .unwrap(),
            )
            .await
        })
        .await
        .unwrap()
    {
        database::queries::ci_runs::LeaseJobOutcome::Leased(leased) => leased,
        other => panic!("expected Leased, got {other:?}"),
    };
    let renewed_two = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker.id,
                run_two.jobs[0].id,
                lease_two.lease_id,
                database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))
                    .unwrap(),
                true,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(renewed_two, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
    let completed_two = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                run_two.jobs[0].id,
                lease_two.lease_id,
                &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
                Some(true),
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(
        completed_two,
        database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
    ));

    let after_run_two = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::list_projects(connection, limit).await
        })
        .await
        .unwrap();
    assert_eq!(after_run_two[0].last_run_has_x86_64_linux_checks, Some(true));

    let pending_run = match setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap()
    {
        database::queries::ci_runs::CreateRunOutcome::Created(created) => created,
        other => panic!("expected Created, got {other:?}"),
    };
    let pending_run_id = pending_run.run.id;
    let constraint_violation = setup
        .database
        .write(async move |connection| {
            use database::Run as _;
            use diesel::expression_methods::ExpressionMethods as _;
            use diesel::query_dsl::QueryDsl as _;

            diesel::update(
                database::schema::runs::table.filter(database::schema::runs::id.eq(pending_run_id)),
            )
            .set(database::schema::runs::root_flake_has_x86_64_linux_checks.eq(Some(true)))
            .execute_one(connection)
            .await
        })
        .await;
    assert!(
        matches!(
            constraint_violation,
            Err(database::Error::Query(diesel::result::Error::DatabaseError(
                diesel::result::DatabaseErrorKind::CheckViolation,
                ref info,
            ))) if info.constraint_name() == Some("runs_flake_checks_requires_started")
        ),
        "expected runs_flake_checks_requires_started check violation, got {constraint_violation:?}"
    );
}

#[tokio::test]
async fn lease_next_job_prioritizes_gating_projects_over_older_shadow_jobs() {
    let setup = Setup::new().await;
    let mut shadow_decl = declared_project("elo", "lorenzolfm", "elo", 2001).unwrap();
    shadow_decl.mode = database::types::ProjectMode::Shadow;
    let gate_decl = declared_project("garimpo", "lorenzolfm", "garimpo", 2002).unwrap();
    let declared =
        database::queries::ci_projects::DeclaredProjects::try_new(vec![shadow_decl, gate_decl])
            .unwrap();
    let reconciled = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::reconcile_git_projects(connection, &declared).await
        })
        .await
        .unwrap();
    let database::queries::ci_projects::ReconcileGitProjectsOutcome::Reconciled {
        upserted, ..
    } = reconciled
    else {
        panic!("expected Reconciled, got {reconciled:?}");
    };
    let shadow_project = upserted.iter().find(|p| p.slug.as_str() == "elo").unwrap();
    let gate_project = upserted.iter().find(|p| p.slug.as_str() == "garimpo").unwrap();
    assert_eq!(shadow_project.mode, database::types::ProjectMode::Shadow);
    assert_eq!(gate_project.mode, database::types::ProjectMode::Gate);

    let (worker, _) =
        pair_named_worker(&setup.database, "prioritizer-worker", vec!["nix".to_owned()], 10)
            .await
            .unwrap();
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60)).unwrap();

    let shadow_run_1 = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(
                connection,
                &database::queries::ci_runs::CreateRunInput {
                    project_id: shadow_project.id,
                    trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
                    ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
                    head_sha: database::types::Commit::try_from("1".repeat(40)).unwrap(),
                    actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
                    jobs: vec![
                        job_spec("shadow-first", database::types::JobKind::Step, vec![], 1)
                            .unwrap(),
                    ],
                },
            )
            .await
        })
        .await
        .unwrap();
    let shadow_job_1 = match shadow_run_1 {
        database::queries::ci_runs::CreateRunOutcome::Created(created) => created.jobs[0].id,
        other => panic!("expected Created, got {other:?}"),
    };

    setup.advance(std::time::Duration::from_secs(5));
    let shadow_run_2 = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(
                connection,
                &database::queries::ci_runs::CreateRunInput {
                    project_id: shadow_project.id,
                    trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
                    ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
                    head_sha: database::types::Commit::try_from("2".repeat(40)).unwrap(),
                    actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
                    jobs: vec![
                        job_spec("shadow-second", database::types::JobKind::Step, vec![], 1)
                            .unwrap(),
                    ],
                },
            )
            .await
        })
        .await
        .unwrap();
    let shadow_job_2 = match shadow_run_2 {
        database::queries::ci_runs::CreateRunOutcome::Created(created) => created.jobs[0].id,
        other => panic!("expected Created, got {other:?}"),
    };

    setup.advance(std::time::Duration::from_secs(3601));
    let mut unmatched_gate_spec =
        job_spec("gate-unmatched-label", database::types::JobKind::Step, vec![], 1).unwrap();
    unmatched_gate_spec.required_labels =
        database::types::ci::Labels::parse(vec!["darwin-only".to_owned()]).unwrap();
    let gate_run = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(
                connection,
                &database::queries::ci_runs::CreateRunInput {
                    project_id: gate_project.id,
                    trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
                    ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
                    head_sha: database::types::Commit::try_from("3".repeat(40)).unwrap(),
                    actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
                    jobs: vec![
                        job_spec("gate-ready", database::types::JobKind::Step, vec![], 1).unwrap(),
                        job_spec(
                            "gate-blocked",
                            database::types::JobKind::Step,
                            vec!["gate-ready"],
                            1,
                        )
                        .unwrap(),
                        unmatched_gate_spec.clone(),
                    ],
                },
            )
            .await
        })
        .await
        .unwrap();
    let gate_ready_id = match gate_run {
        database::queries::ci_runs::CreateRunOutcome::Created(created) => {
            created.jobs.iter().find(|job| job.name.as_str() == "gate-ready").unwrap().id
        },
        other => panic!("expected Created, got {other:?}"),
    };

    let mut leased_ids = Vec::new();
    for _ in 0..3 {
        let outcome = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
            })
            .await
            .unwrap();
        match outcome {
            database::queries::ci_runs::LeaseJobOutcome::Leased(leased) => {
                leased_ids.push(leased.job.id);
            },
            other => panic!("expected Leased, got {other:?}"),
        }
    }
    assert_eq!(leased_ids, vec![gate_ready_id, shadow_job_1, shadow_job_2]);

    let fourth = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    assert_eq!(fourth, database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob);
}

#[tokio::test]
async fn null_project_mode_resolves_to_gate_and_prioritizes_ahead_of_shadow() {
    let setup = Setup::new().await;
    let mut shadow_decl = declared_project("elo", "lorenzolfm", "elo", 2101).unwrap();
    shadow_decl.mode = database::types::ProjectMode::Shadow;
    let legacy_decl = declared_project("garimpo", "lorenzolfm", "garimpo", 2102).unwrap();
    let declared =
        database::queries::ci_projects::DeclaredProjects::try_new(vec![shadow_decl, legacy_decl])
            .unwrap();
    let reconciled = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::reconcile_git_projects(connection, &declared).await
        })
        .await
        .unwrap();
    let database::queries::ci_projects::ReconcileGitProjectsOutcome::Reconciled {
        upserted, ..
    } = reconciled
    else {
        panic!("expected Reconciled, got {reconciled:?}");
    };
    let shadow_project = upserted.iter().find(|p| p.slug.as_str() == "elo").unwrap();
    let legacy_project = upserted.iter().find(|p| p.slug.as_str() == "garimpo").unwrap();

    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let updated = client
        .execute("UPDATE projects SET mode = NULL WHERE id = $1", &[&*legacy_project.id])
        .await
        .unwrap();
    assert_eq!(updated, 1);

    let reloaded = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::find_project_by_id(connection, legacy_project.id).await
        })
        .await
        .unwrap()
        .expect("project exists");
    assert_eq!(reloaded.mode, database::types::ProjectMode::Gate);

    let (worker, _) =
        pair_named_worker(&setup.database, "legacy-mode-worker", vec!["nix".to_owned()], 4)
            .await
            .unwrap();
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60)).unwrap();

    let shadow_run = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(
                connection,
                &database::queries::ci_runs::CreateRunInput {
                    project_id: shadow_project.id,
                    trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
                    ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
                    head_sha: database::types::Commit::try_from("4".repeat(40)).unwrap(),
                    actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
                    jobs: vec![
                        job_spec("shadow-older", database::types::JobKind::Step, vec![], 1)
                            .unwrap(),
                    ],
                },
            )
            .await
        })
        .await
        .unwrap();
    let shadow_job_id = match shadow_run {
        database::queries::ci_runs::CreateRunOutcome::Created(created) => created.jobs[0].id,
        other => panic!("expected Created, got {other:?}"),
    };

    setup.advance(std::time::Duration::from_secs(5));
    let legacy_run = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(
                connection,
                &database::queries::ci_runs::CreateRunInput {
                    project_id: legacy_project.id,
                    trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
                    ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
                    head_sha: database::types::Commit::try_from("5".repeat(40)).unwrap(),
                    actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
                    jobs: vec![
                        job_spec("legacy-gate-newer", database::types::JobKind::Step, vec![], 1)
                            .unwrap(),
                    ],
                },
            )
            .await
        })
        .await
        .unwrap();
    let legacy_job_id = match legacy_run {
        database::queries::ci_runs::CreateRunOutcome::Created(created) => created.jobs[0].id,
        other => panic!("expected Created, got {other:?}"),
    };

    let first = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    match first {
        database::queries::ci_runs::LeaseJobOutcome::Leased(leased) => {
            assert_eq!(leased.job.id, legacy_job_id);
        },
        other => panic!("expected legacy NULL-mode job leased first, got {other:?}"),
    }

    let second = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    match second {
        database::queries::ci_runs::LeaseJobOutcome::Leased(leased) => {
            assert_eq!(leased.job.id, shadow_job_id);
        },
        other => panic!("expected shadow job leased second, got {other:?}"),
    }

    drop(client);
}

#[tokio::test]
async fn webhook_run_lookup_matches_non_cancelled_github_runs_by_project_and_head() {
    let setup = Setup::new().await;
    let declared = database::queries::ci_projects::DeclaredProjects::try_new(vec![
        declared_project("proj-a", "lorenzolfm", "proj-a", 4101).unwrap(),
        declared_project("proj-b", "lorenzolfm", "proj-b", 4102).unwrap(),
    ])
    .unwrap();
    let database::queries::ci_projects::ReconcileGitProjectsOutcome::Reconciled {
        upserted, ..
    } = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::reconcile_git_projects(connection, &declared).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Reconciled");
    };
    let project_a = upserted[0].id;
    let project_b = upserted[1].id;

    let sha_one = database::types::Commit::try_from("1".repeat(40).as_str()).unwrap();
    let sha_two = database::types::Commit::try_from("2".repeat(40).as_str()).unwrap();
    let base_sha = database::types::Commit::try_from("9".repeat(40).as_str()).unwrap();
    let push = database::queries::ci_runs::CreateRunInput {
        project_id: project_a,
        trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: sha_one,
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![job_spec("check", database::types::JobKind::Step, vec![], 1).unwrap()],
    };
    let pr_number = database::types::PositiveInteger::try_from(118).unwrap();
    let pr = database::queries::ci_runs::CreateRunInput {
        trigger: database::queries::ci_runs::RunTrigger::PullRequest {
            sender_is_bot: None,
            pr_number,
            base_sha,
        },
        ref_name: database::types::GitRefName::try_from("refs/pull/118/head").unwrap(),
        ..push.clone()
    };

    let lookup = async |input: &database::queries::ci_runs::CreateRunInput| {
        setup
            .database
            .read(async |connection| {
                database::queries::ci_runs::find_matching_webhook_run(connection, input).await
            })
            .await
            .unwrap()
    };

    for input in [
        push.clone(),
        pr.clone(),
        database::queries::ci_runs::CreateRunInput {
            trigger: database::queries::ci_runs::RunTrigger::Manual {
                base_sha: None,
                inputs: database::types::ci::RunInputs::empty(),
            },
            ..push.clone()
        },
        database::queries::ci_runs::CreateRunInput {
            trigger: database::queries::ci_runs::RunTrigger::Schedule {
                base_sha: None,
                ci_schedule: None,
            },
            ..push.clone()
        },
    ] {
        let direct = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::create_run(connection, &input).await
            })
            .await
            .unwrap();
        assert!(matches!(direct, database::queries::ci_runs::CreateRunOutcome::Created(_)));
        assert_eq!(lookup(&input).await, None);
        assert_eq!(lookup(&push).await, None);
        assert_eq!(lookup(&pr).await, None);
    }
    let ingest = async |input: &database::queries::ci_runs::CreateRunInput| {
        let created = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::create_webhook_run(connection, input).await
            })
            .await
            .unwrap();
        let database::queries::ci_runs::CreateWebhookRunOutcome::Created(run) = created else {
            panic!("expected Created");
        };
        run.run.id
    };
    for input in [
        database::queries::ci_runs::CreateRunInput { project_id: project_b, ..push.clone() },
        database::queries::ci_runs::CreateRunInput { head_sha: sha_two, ..push.clone() },
    ] {
        let id = ingest(&input).await;
        assert_eq!(supersede(&setup.database, id, "refs/heads/main", None).await.unwrap(), []);
        assert_eq!(lookup(&input).await, Some(id));
        assert_eq!(lookup(&push).await, None);
        assert_eq!(lookup(&pr).await, None);
    }
    let pr_id = ingest(&pr).await;
    assert_eq!(lookup(&push).await, Some(pr_id));
    assert_eq!(lookup(&pr).await, Some(pr_id));

    let cancel = async |run_id| {
        let outcome = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::cancel_run(
                    connection,
                    run_id,
                    database::types::RunCancelReason::UserRequested,
                )
                .await
            })
            .await
            .unwrap();
        assert!(matches!(outcome, database::queries::ci_runs::CancelRunOutcome::Cancelled(_)));
    };
    cancel(pr_id).await;
    assert_eq!(lookup(&push).await, None);
    let push_id = ingest(&push).await;
    assert_eq!(lookup(&pr).await, Some(push_id));
    cancel(push_id).await;
    assert_eq!(lookup(&pr).await, None);
    assert_eq!(lookup(&push).await, None);

    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let legacy = client
        .query(
            "INSERT INTO runs (
               public_id, project_id, trigger_event, ref_name, head_sha, base_sha, pr_number,
               actor, state, version, created_at, updated_at
             )
             SELECT uuidv7(), project_id, trigger_event, ref_name, head_sha, base_sha, pr_number,
                    actor, 'pending', 1, created_at, updated_at
             FROM runs WHERE id IN ($1, $2) ORDER BY id RETURNING id",
            &[&*pr_id, &*push_id],
        )
        .await
        .unwrap();
    assert_eq!(legacy.len(), 2);
    let first = database::types::RunId::try_from(legacy[0].get::<_, i64>(0)).unwrap();
    let second = database::types::RunId::try_from(legacy[1].get::<_, i64>(0)).unwrap();
    assert_eq!(lookup(&push).await, Some(first));
    cancel(first).await;
    assert_eq!(lookup(&pr).await, Some(second));
}

#[tokio::test]
async fn webhook_run_lookup_uses_covering_index() {
    let setup = Setup::new().await;
    let declared = database::queries::ci_projects::DeclaredProjects::try_new(vec![
        declared_project("proj-plan-a", "lorenzolfm", "proj-plan-a", 4201).unwrap(),
        declared_project("proj-plan-b", "lorenzolfm", "proj-plan-b", 4202).unwrap(),
    ])
    .unwrap();
    let database::queries::ci_projects::ReconcileGitProjectsOutcome::Reconciled {
        upserted, ..
    } = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::reconcile_git_projects(connection, &declared).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Reconciled");
    };
    let project_a = upserted[0].id;

    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    drop(tokio::spawn(connection));
    client
        .batch_execute(
            "INSERT INTO runs (
               public_id, project_id, trigger_event, ref_name, head_sha, actor, state,
               version, created_at, updated_at
             )
             SELECT
               ('01950000-0000-7000-8000-' || lpad(to_hex(n * 10 + projects.id), 12, '0'))::uuid,
               projects.id,
               'push',
               'refs/heads/main',
               lpad(to_hex(n), 40, '0'),
               'lorenzolfm',
               'pending',
               1,
               TIMESTAMPTZ '2026-12-14 12:00:00+00' + n * INTERVAL '1 second',
               TIMESTAMPTZ '2026-12-14 12:00:00+00' + n * INTERVAL '1 second'
             FROM generate_series(1, 200) AS n, projects",
        )
        .await
        .unwrap();
    client.batch_execute("VACUUM ANALYZE runs").await.unwrap();

    let target_sha = format!("{:040x}", 42_u64);
    let plan = client
        .query(
            "EXPLAIN SELECT id FROM runs
             WHERE project_id = $1
               AND head_sha = $2
               AND trigger_event IN ('push', 'pull_request')
               AND state <> 'cancelled'
               AND webhook_role IS DISTINCT FROM 'independent'
             ORDER BY webhook_role ASC, id ASC
             LIMIT 1",
            &[&*project_a, &target_sha],
        )
        .await
        .unwrap();
    let plan: Vec<String> = plan.iter().map(|row| row.get(0)).collect();
    assert!(
        plan.iter().any(|line| line.contains("Index Only Scan using runs_by_project_head_sha")),
        "expected Index Only Scan using runs_by_project_head_sha in:\n{}",
        plan.join("\n")
    );

    let generic_plan: Vec<String> = client
        .simple_query(
            "EXPLAIN (GENERIC_PLAN) SELECT id FROM runs
             WHERE project_id = $1::bigint
               AND head_sha = $2::git_commit
               AND trigger_event = ANY($3::run_trigger_event[])
               AND state <> $4::run_state
               AND webhook_role IS DISTINCT FROM $5::webhook_role
             ORDER BY webhook_role ASC, id ASC
             LIMIT 1",
        )
        .await
        .unwrap()
        .into_iter()
        .filter_map(|message| match message {
            tokio_postgres::SimpleQueryMessage::Row(row) => row.get(0).map(str::to_owned),
            _ => None,
        })
        .collect();
    assert!(
        generic_plan
            .iter()
            .any(|line| line.contains("Index Only Scan using runs_by_project_head_sha")),
        "expected Index Only Scan using runs_by_project_head_sha in generic plan:\n{}",
        generic_plan.join("\n")
    );
}

async fn create_triggered_run(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    trigger: database::queries::ci_runs::RunTrigger,
    ref_name: &str,
    sha_seed: usize,
) -> Result<database::queries::ci_runs::RunWithJobs, Box<dyn std::error::Error>> {
    create_triggered_run_as(pool, project_id, trigger, ref_name, sha_seed, "lorenzolfm").await
}

async fn create_triggered_run_as(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    trigger: database::queries::ci_runs::RunTrigger,
    ref_name: &str,
    sha_seed: usize,
    actor: &str,
) -> Result<database::queries::ci_runs::RunWithJobs, Box<dyn std::error::Error>> {
    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id,
        trigger,
        ref_name: database::types::GitRefName::try_from(ref_name)?,
        head_sha: database::types::Commit::try_from(format!("{sha_seed:040x}"))?,
        actor: database::types::GithubActor::try_from(actor)?,
        jobs: vec![job_spec("check", database::types::JobKind::Step, vec![], 1)?],
    };
    let run = pool
        .write(async |connection| {
            if run_input.trigger.event().is_github_webhook() {
                match database::queries::ci_runs::create_webhook_run(connection, &run_input).await?
                {
                    database::queries::ci_runs::CreateWebhookRunOutcome::Created(created) => {
                        match database::queries::ci_runs::get_run(connection, created.run.id)
                            .await?
                        {
                            Some(run) => Ok(Ok(run)),
                            None => Ok(Err("created webhook run disappeared".to_owned())),
                        }
                    },
                    other => Ok(Err(format!("expected Created, got {other:?}"))),
                }
            } else {
                match database::queries::ci_runs::create_run(connection, &run_input).await? {
                    database::queries::ci_runs::CreateRunOutcome::Created(run) => Ok(Ok(*run)),
                    other => Ok(Err(format!("expected Created, got {other:?}"))),
                }
            }
        })
        .await??;
    Ok(run)
}

async fn lease_ready_job(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    ttl: database::queries::ci_runs::LeaseTtl,
) -> Result<Box<database::queries::ci_runs::LeasedJob>, Box<dyn std::error::Error>> {
    let outcome = pool
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker_id, ttl).await
        })
        .await?;
    let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = outcome else {
        return Err(format!("expected a lease, got {outcome:?}").into());
    };
    assert_eq!(leased.job.run_id, leased.run.id);
    assert!(leased.queued_at >= leased.job.created_at);
    Ok(leased)
}

async fn lease_and_start_job(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    ttl: database::queries::ci_runs::LeaseTtl,
) -> Result<Box<database::queries::ci_runs::LeasedJob>, Box<dyn std::error::Error>> {
    let leased = lease_ready_job(pool, worker_id, ttl).await?;
    start_leased_job(pool, worker_id, &leased, ttl).await?;
    Ok(leased)
}

async fn start_leased_job(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    leased: &database::queries::ci_runs::LeasedJob,
    ttl: database::queries::ci_runs::LeaseTtl,
) -> Result<(), Box<dyn std::error::Error>> {
    let renewed = pool
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker_id,
                leased.job.id,
                leased.lease_id,
                ttl,
                true,
            )
            .await
        })
        .await?;
    assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
    Ok(())
}

#[tokio::test]
async fn priority_aging_starts_when_dependencies_finish_or_a_job_requeues()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "aging-worker", vec!["nix".to_owned()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let lease = || lease_ready_job(pool, worker.id, ttl);
    let step = database::types::JobKind::Step;
    create_run_with_jobs(
        pool,
        project.id,
        1,
        vec![
            job_spec("gate", step, vec![], 1)?,
            job_spec("retry", step, vec![], 2)?,
            job_spec("dependent", step, vec!["gate"], 1)?,
        ],
    )
    .await?;
    setup.advance(std::time::Duration::from_secs(3601));
    let gate = lease().await?;
    let retry = lease().await?;
    assert_eq!(gate.job.name.as_str(), "gate");
    assert_eq!(retry.job.name.as_str(), "retry");
    succeed_leased_job(pool, worker.id, gate.job.id, gate.lease_id, ttl).await?;
    let released = pool
        .write(async |connection| {
            database::queries::ci_runs::release_lease(
                connection,
                worker.id,
                retry.job.id,
                retry.lease_id,
            )
            .await
        })
        .await?;
    assert!(matches!(released, database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { .. }));
    let ready_at = *setup.clock.lock().unwrap();
    let main = create_triggered_run(pool, project.id, push_trigger(), "refs/heads/main", 2).await?;
    assert_eq!(lease().await?.job.run_id, main.run.id);
    for name in ["retry", "dependent"] {
        let leased = lease().await?;
        assert_eq!(leased.job.name.as_str(), name);
        assert_eq!(leased.queued_at, ready_at);
    }
    Ok(())
}

#[tokio::test]
async fn lease_next_job_orders_by_priority_then_age_and_promotes_an_aged_job()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "priority-worker", vec!["nix".to_owned()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let lease = || lease_ready_job(pool, worker.id, ttl);
    let pr = |number, bot| database::queries::ci_runs::RunTrigger::PullRequest {
        sender_is_bot: Some(bot),
        pr_number: database::types::PositiveInteger::try_from(number).unwrap(),
        base_sha: database::types::Commit::try_from("a".repeat(40)).unwrap(),
    };
    let mut bots = Vec::new();
    for number in 1..=10 {
        let bot = create_triggered_run_as(
            pool,
            project.id,
            pr(number, true),
            &format!("refs/pull/{number}/head"),
            usize::try_from(number)?,
            "example-bot[bot]",
        )
        .await?;
        assert_eq!(bot.run.priority, database::types::ci::RunPriority::Low);
        bots.push(bot.run.id);
    }
    setup.advance(std::time::Duration::from_secs(1));
    let ship =
        create_triggered_run(pool, project.id, pr(12, false), "refs/pull/12/head", 12).await?;
    assert_eq!(ship.run.priority, database::types::ci::RunPriority::Normal);
    setup.advance(std::time::Duration::from_secs(1));
    let main =
        create_triggered_run(pool, project.id, push_trigger(), "refs/heads/main", 13).await?;
    assert_eq!(main.run.priority, database::types::ci::RunPriority::High);
    setup.advance(LEASE_AGING_AFTER.saturating_sub(std::time::Duration::from_secs(2)));
    assert_eq!(lease().await?.job.run_id, main.run.id);
    assert_eq!(lease().await?.job.run_id, ship.run.id);
    let active = lease().await?;
    assert_eq!(active.job.run_id, bots[0]);

    let push =
        create_triggered_run(pool, project.id, push_trigger(), "refs/heads/topic", 14).await?;
    assert_eq!(push.run.priority, database::types::ci::RunPriority::High);
    succeed_leased_job(pool, worker.id, active.job.id, active.lease_id, ttl).await?;
    setup.advance(std::time::Duration::from_secs(1));
    let promoted = lease().await?;
    assert_eq!(promoted.job.run_id, bots[1]);
    assert_eq!(promoted.run.priority, database::types::ci::RunPriority::Low);
    assert_eq!(lease().await?.job.run_id, push.run.id);
    Ok(())
}

#[tokio::test]
async fn bot_pr_push_inherits_normal_priority_after_human_push_until_cleared()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) =
        pair_named_worker(pool, "pr-priority-worker", vec!["nix".to_owned()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let pr = |number, bot| database::queries::ci_runs::RunTrigger::PullRequest {
        sender_is_bot: Some(bot),
        pr_number: database::types::PositiveInteger::try_from(number).unwrap(),
        base_sha: database::types::Commit::try_from("a".repeat(40)).unwrap(),
    };

    let untouched_bot = create_triggered_run_as(
        pool,
        project.id,
        pr(10, true),
        "refs/pull/10/head",
        1,
        "example-bot[bot]",
    )
    .await?;
    assert_eq!(untouched_bot.run.priority, database::types::ci::RunPriority::Low);
    assert!(!untouched_bot.run.trigger.pr_prior_human_push());

    setup.advance(std::time::Duration::from_secs(1));
    let human = create_triggered_run_as(
        pool,
        project.id,
        pr(11, false),
        "refs/pull/11/head",
        2,
        "lorenzolfm",
    )
    .await?;
    assert_eq!(human.run.priority, database::types::ci::RunPriority::Normal);
    assert!(!human.run.trigger.pr_prior_human_push());

    setup.advance(std::time::Duration::from_secs(1));
    let bot_after_human = create_triggered_run_as(
        pool,
        project.id,
        pr(11, true),
        "refs/pull/11/head",
        3,
        "example-bot[bot]",
    )
    .await?;
    assert_eq!(bot_after_human.run.priority, database::types::ci::RunPriority::Normal);
    assert!(bot_after_human.run.trigger.pr_prior_human_push());

    setup.advance(std::time::Duration::from_secs(1));
    let second_pr_bot = create_triggered_run_as(
        pool,
        project.id,
        pr(12, true),
        "refs/pull/12/head",
        4,
        "example-bot[bot]",
    )
    .await?;
    assert_eq!(second_pr_bot.run.priority, database::types::ci::RunPriority::Low);
    assert!(!second_pr_bot.run.trigger.pr_prior_human_push());

    let first_leased = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(first_leased.job.run_id, human.run.id);
    let second_leased = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(second_leased.job.run_id, bot_after_human.run.id);
    let third_leased = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(third_leased.job.run_id, untouched_bot.run.id);
    let fourth_leased = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(fourth_leased.job.run_id, second_pr_bot.run.id);

    let pr_eleven = database::types::PositiveInteger::try_from(11)?;
    database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            database::queries::ci_runs::clear_pr_human_push(connection, project.id, pr_eleven).await
        }),
    )
    .await?;

    let bot_after_clear = create_triggered_run_as(
        pool,
        project.id,
        pr(11, true),
        "refs/pull/11/head",
        5,
        "example-bot[bot]",
    )
    .await?;
    assert_eq!(bot_after_clear.run.priority, database::types::ci::RunPriority::Low);
    assert!(!bot_after_clear.run.trigger.pr_prior_human_push());

    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await?;
    let connection_task = tokio::spawn(async move {
        let _ = connection.await;
    });
    client
        .execute(
            "INSERT INTO runs (
               public_id, project_id, trigger_event, ref_name, head_sha, base_sha, pr_number,
               actor, state, version, created_at, updated_at, pr_sender_is_bot
             )
             VALUES (
               uuidv7(), $1, 'pull_request', 'refs/pull/13/head', repeat('d', 40),
               repeat('a', 40), 13, 'lorenzolfm', 'pending', 1, NOW(), NOW(), FALSE
             )",
            &[&*project.id],
        )
        .await?;
    drop(client);
    connection_task.await?;
    let bot_after_sql_human = create_triggered_run_as(
        pool,
        project.id,
        pr(13, true),
        "refs/pull/13/head",
        6,
        "example-bot[bot]",
    )
    .await?;
    assert_eq!(bot_after_sql_human.run.priority, database::types::ci::RunPriority::Normal);
    assert!(bot_after_sql_human.run.trigger.pr_prior_human_push());
    Ok(())
}

enum NixEvalWebhook<'a> {
    Push { branch: &'a str, actor: &'a str },
    PullRequest { number: database::types::PositiveInteger, sender_is_bot: bool, actor: &'a str },
}

struct WorkerFillPlan {
    active_slots: std::num::NonZeroUsize,
    queued_builds: std::num::NonZeroUsize,
}

async fn create_nix_eval_run(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    webhook: NixEvalWebhook<'_>,
    sha_seed: usize,
) -> Result<database::queries::ci_runs::RunWithJobs, Box<dyn std::error::Error>> {
    let (trigger, ref_name, actor) = match webhook {
        NixEvalWebhook::Push { branch, actor } => {
            assert_ne!(branch, "");
            (push_trigger(), format!("refs/heads/{branch}"), actor)
        },
        NixEvalWebhook::PullRequest { number, sender_is_bot, actor } => (
            database::queries::ci_runs::RunTrigger::PullRequest {
                sender_is_bot: Some(sender_is_bot),
                pr_number: number,
                base_sha: database::types::Commit::try_from("a".repeat(40))?,
            },
            format!("refs/pull/{}/head", *number),
            actor,
        ),
    };
    assert!(trigger.event().is_github_webhook());
    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id,
        trigger,
        ref_name: database::types::GitRefName::try_from(ref_name.as_str())?,
        head_sha: database::types::Commit::try_from(format!("{sha_seed:040x}"))?,
        actor: database::types::GithubActor::try_from(actor)?,
        jobs: vec![job_spec("nix-eval", database::types::JobKind::NixEval, vec![], 1)?],
    };
    let run = pool
        .write(async |connection| {
            match database::queries::ci_runs::create_webhook_run(connection, &run_input).await? {
                database::queries::ci_runs::CreateWebhookRunOutcome::Created(created) => {
                    match database::queries::ci_runs::get_run(connection, created.run.id).await? {
                        Some(run) => Ok(Ok(run)),
                        None => Ok(Err("created webhook run disappeared".to_owned())),
                    }
                },
                other => Ok(Err(format!("expected Created, got {other:?}"))),
            }
        })
        .await??;
    assert_eq!(run.run.project_id, project_id);
    assert_eq!(run.jobs.len(), 1);
    assert_eq!(run.jobs[0].name.as_str(), "nix-eval");
    assert_eq!(run.jobs[0].kind, database::types::JobKind::NixEval);
    Ok(run)
}

async fn report_eval_builds(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    eval: &database::queries::ci_runs::LeasedJob,
    builds: &[database::queries::ci_runs::NewJobSpec],
) -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(eval.job.kind, database::types::JobKind::NixEval);
    assert_ne!(builds, []);
    assert!(builds.len() < usize::from(database::queries::ci_runs::RUN_JOBS_MAX));
    let reported = pool
        .write(async |connection| {
            database::queries::ci_runs::report_eval_jobs(
                connection,
                worker_id,
                eval.job.id,
                eval.lease_id,
                None,
                builds,
            )
            .await
        })
        .await?;
    let database::queries::ci_runs::ReportEvalJobsOutcome::Inserted { jobs, .. } = reported else {
        return Err(format!("expected Inserted, got {reported:?}").into());
    };
    assert_eq!(jobs.len(), builds.len());
    Ok(())
}

async fn assert_lease_stays_running(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    active: &database::queries::ci_runs::LeasedJob,
    ttl: database::queries::ci_runs::LeaseTtl,
) -> Result<(), Box<dyn std::error::Error>> {
    let renewed = pool
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker_id,
                active.job.id,
                active.lease_id,
                ttl,
                false,
            )
            .await
        })
        .await?;
    let database::queries::ci_runs::RenewLeaseOutcome::Renewed { job, .. } = renewed else {
        return Err(format!("expected Renewed, got {renewed:?}").into());
    };
    assert_eq!(job.id, active.job.id);
    assert_eq!(job.lifecycle.state(), database::types::JobState::Running);
    Ok(())
}

async fn expand_run_and_fill_worker(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    run_id: database::types::RunId,
    ttl: database::queries::ci_runs::LeaseTtl,
    plan: WorkerFillPlan,
) -> Result<Vec<Box<database::queries::ci_runs::LeasedJob>>, Box<dyn std::error::Error>> {
    let active_slots = plan.active_slots.get();
    let total_builds = active_slots
        .checked_add(plan.queued_builds.get())
        .ok_or("worker fill plan build count overflow")?;
    assert!(total_builds < usize::from(database::queries::ci_runs::RUN_JOBS_MAX));
    let eval = lease_and_start_job(pool, worker_id, ttl).await?;
    assert_eq!(eval.job.run_id, run_id);
    assert_eq!(eval.job.kind, database::types::JobKind::NixEval);
    let builds: Vec<_> = (1..=total_builds)
        .map(|index| {
            job_spec(&format!("build-{index}"), database::types::JobKind::NixBuild, vec![], 1)
        })
        .collect::<Result<_, _>>()?;
    report_eval_builds(pool, worker_id, &eval, &builds).await?;
    succeed_leased_job(pool, worker_id, eval.job.id, eval.lease_id, ttl).await?;
    let mut running = Vec::with_capacity(active_slots);
    for _ in 0..active_slots {
        let leased = lease_and_start_job(pool, worker_id, ttl).await?;
        assert_eq!(leased.job.run_id, run_id);
        assert_eq!(leased.job.kind, database::types::JobKind::NixBuild);
        running.push(leased);
    }
    assert_eq!(running.len(), active_slots);
    let full = pool
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker_id, ttl).await
        })
        .await?;
    assert_eq!(full, database::queries::ci_runs::LeaseJobOutcome::AtCapacity);
    Ok(running)
}

#[tokio::test]
async fn push_nix_eval_overtakes_busy_human_pr_without_stopping_running_jobs()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "homelab-2", vec!["nix".to_owned()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_mins(10))?;
    let pr = create_nix_eval_run(
        pool,
        project.id,
        NixEvalWebhook::PullRequest {
            number: database::types::PositiveInteger::try_from(484)?,
            sender_is_bot: false,
            actor: "lorenzolfm",
        },
        1,
    )
    .await?;
    assert_eq!(pr.run.priority, database::types::ci::RunPriority::Normal);
    let fill = WorkerFillPlan {
        active_slots: std::num::NonZeroUsize::try_from(4)?,
        queued_builds: std::num::NonZeroUsize::try_from(4)?,
    };
    let mut running = expand_run_and_fill_worker(pool, worker.id, pr.run.id, ttl, fill).await?;

    setup.advance(std::time::Duration::from_secs(40));
    let push = create_nix_eval_run(
        pool,
        project.id,
        NixEvalWebhook::Push { branch: "main", actor: "lorenzolfm" },
        2,
    )
    .await?;
    assert_eq!(push.run.priority, database::types::ci::RunPriority::High);
    assert_eq!(push.run.lifecycle.state(), database::types::RunState::Pending);
    let still_full = pool
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, ttl).await
        })
        .await?;
    assert_eq!(still_full, database::queries::ci_runs::LeaseJobOutcome::AtCapacity);

    let finished = running.remove(0);
    succeed_leased_job(pool, worker.id, finished.job.id, finished.lease_id, ttl).await?;
    let next = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(next.job.run_id, push.run.id);
    assert_eq!(next.job.name.as_str(), "nix-eval");
    assert_eq!(next.job.kind, database::types::JobKind::NixEval);

    assert_eq!(running.len(), 3);
    for active in &running {
        assert_lease_stays_running(pool, worker.id, active, ttl).await?;
    }

    let push_builds = vec![
        job_spec("push-build-1", database::types::JobKind::NixBuild, vec![], 1)?,
        job_spec("push-build-2", database::types::JobKind::NixBuild, vec![], 1)?,
    ];
    report_eval_builds(pool, worker.id, &next, &push_builds).await?;
    succeed_leased_job(pool, worker.id, next.job.id, next.lease_id, ttl).await?;
    let push_build = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(push_build.job.run_id, push.run.id);
    assert_eq!(push_build.job.name.as_str(), "push-build-1");
    assert_eq!(push_build.job.kind, database::types::JobKind::NixBuild);
    Ok(())
}

#[tokio::test]
async fn human_pr_nix_eval_overtakes_busy_bot_pr_and_aged_bot_job_still_promotes()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "homelab-2", vec!["nix".to_owned()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_hours(1))?;
    let bot_pr = create_nix_eval_run(
        pool,
        project.id,
        NixEvalWebhook::PullRequest {
            number: database::types::PositiveInteger::try_from(10)?,
            sender_is_bot: true,
            actor: "example-bot[bot]",
        },
        10,
    )
    .await?;
    assert_eq!(bot_pr.run.priority, database::types::ci::RunPriority::Low);
    let fill = WorkerFillPlan {
        active_slots: std::num::NonZeroUsize::try_from(4)?,
        queued_builds: std::num::NonZeroUsize::try_from(4)?,
    };
    let mut running = expand_run_and_fill_worker(pool, worker.id, bot_pr.run.id, ttl, fill).await?;

    setup.advance(std::time::Duration::from_secs(40));
    let human_pr = create_nix_eval_run(
        pool,
        project.id,
        NixEvalWebhook::PullRequest {
            number: database::types::PositiveInteger::try_from(11)?,
            sender_is_bot: false,
            actor: "lorenzolfm",
        },
        11,
    )
    .await?;
    assert_eq!(human_pr.run.priority, database::types::ci::RunPriority::Normal);

    let first_done = running.remove(0);
    succeed_leased_job(pool, worker.id, first_done.job.id, first_done.lease_id, ttl).await?;
    let human_eval = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(human_eval.job.run_id, human_pr.run.id);
    assert_eq!(human_eval.job.name.as_str(), "nix-eval");
    assert_eq!(human_eval.job.kind, database::types::JobKind::NixEval);

    setup.advance(std::time::Duration::from_mins(35));
    for active in running.iter().chain(std::iter::once(&human_eval)) {
        assert_lease_stays_running(pool, worker.id, active, ttl).await?;
    }

    setup.advance(std::time::Duration::from_mins(26));
    let push = create_nix_eval_run(
        pool,
        project.id,
        NixEvalWebhook::Push { branch: "main", actor: "lorenzolfm" },
        12,
    )
    .await?;
    assert_eq!(push.run.priority, database::types::ci::RunPriority::High);

    let second_done = running.remove(0);
    succeed_leased_job(pool, worker.id, second_done.job.id, second_done.lease_id, ttl).await?;
    let promoted = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(promoted.job.run_id, bot_pr.run.id);
    assert_eq!(promoted.run.priority, database::types::ci::RunPriority::Low);
    assert_eq!(promoted.job.kind, database::types::JobKind::NixBuild);
    assert_eq!(promoted.job.name.as_str(), "build-5");

    let third_done = running.remove(0);
    succeed_leased_job(pool, worker.id, third_done.job.id, third_done.lease_id, ttl).await?;
    let next_push = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(next_push.job.run_id, push.run.id);
    assert_eq!(next_push.job.name.as_str(), "nix-eval");
    assert_eq!(next_push.job.kind, database::types::JobKind::NixEval);
    Ok(())
}

#[tokio::test]
async fn low_priority_root_limit_leaves_headroom_for_normal_and_high_nix_eval()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "homelab-2", vec!["nix".to_owned()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_hours(1))?;

    let start_eval = async || -> Result<_, Box<dyn std::error::Error>> {
        let lane = database::queries::ci_runs::LeaseRequestLane::NixEval;
        let outcome = lease_in_lane(pool, worker.id, ttl, lane).await?;
        let database::queries::ci_runs::LeaseJobOutcome::Leased(eval) = outcome else {
            return Err(format!("expected an evaluation, got {outcome:?}").into());
        };
        start_leased_job(pool, worker.id, &eval, ttl).await?;
        Ok(eval)
    };

    let low_max = database::queries::ci_runs::NIX_ROOTED_RUNS_LOW_MAX;
    let normal_max = database::queries::ci_runs::NIX_ROOTED_RUNS_NORMAL_MAX;
    let total_max = database::queries::ci_runs::NIX_ROOTED_RUNS_MAX;
    let mut sha_seed: usize = 100;
    let mut pr_number: i32 = 100;

    let mut low_runs = Vec::with_capacity(low_max);
    for _ in 0..low_max {
        sha_seed += 1;
        pr_number += 1;
        let bot_pr = create_nix_eval_run(
            pool,
            project.id,
            NixEvalWebhook::PullRequest {
                number: database::types::PositiveInteger::try_from(pr_number)?,
                sender_is_bot: true,
                actor: "example-bot[bot]",
            },
            sha_seed,
        )
        .await?;
        assert_eq!(bot_pr.run.priority, database::types::ci::RunPriority::Low);
        low_runs.push(bot_pr.run.id);
    }

    setup.advance(std::time::Duration::from_secs(1));
    for &run_id in &low_runs {
        let eval = lease_and_start_job(pool, worker.id, ttl).await?;
        assert_eq!(eval.job.run_id, run_id);
        assert_eq!(eval.job.kind, database::types::JobKind::NixEval);
        let builds: Vec<_> = (1..=6)
            .map(|index| {
                job_spec(&format!("build-{index}"), database::types::JobKind::NixBuild, vec![], 1)
            })
            .collect::<Result<_, _>>()?;
        report_eval_builds(pool, worker.id, &eval, &builds).await?;
        succeed_leased_job(pool, worker.id, eval.job.id, eval.lease_id, ttl).await?;
    }

    sha_seed += 1;
    pr_number += 1;
    let extra_bot = create_nix_eval_run(
        pool,
        project.id,
        NixEvalWebhook::PullRequest {
            number: database::types::PositiveInteger::try_from(pr_number)?,
            sender_is_bot: true,
            actor: "example-bot[bot]",
        },
        sha_seed,
    )
    .await?;
    assert_eq!(extra_bot.run.priority, database::types::ci::RunPriority::Low);

    setup.advance(std::time::Duration::from_mins(65));

    let mut busy_slots = Vec::with_capacity(4);
    for _ in 0..4 {
        let leased = lease_and_start_job(pool, worker.id, ttl).await?;
        assert_eq!(leased.job.kind, database::types::JobKind::NixBuild);
        assert_ne!(leased.job.run_id, extra_bot.run.id);
        busy_slots.push(leased);
    }
    let at_cap = pool
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, ttl).await
        })
        .await?;
    assert_eq!(at_cap, database::queries::ci_runs::LeaseJobOutcome::AtCapacity);

    let human_pr = create_nix_eval_run(
        pool,
        project.id,
        NixEvalWebhook::PullRequest {
            number: database::types::PositiveInteger::try_from(pr_number + 1)?,
            sender_is_bot: false,
            actor: "lorenzolfm",
        },
        sha_seed + 1,
    )
    .await?;
    assert_eq!(human_pr.run.priority, database::types::ci::RunPriority::Normal);

    let finished = busy_slots.remove(0);
    succeed_leased_job(pool, worker.id, finished.job.id, finished.lease_id, ttl).await?;

    let human_eval = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(human_eval.job.run_id, human_pr.run.id);
    assert_eq!(human_eval.job.kind, database::types::JobKind::NixEval);
    assert_eq!(human_eval.job.name.as_str(), "nix-eval");

    for active in busy_slots {
        succeed_leased_job(pool, worker.id, active.job.id, active.lease_id, ttl).await?;
    }

    sha_seed += 1;
    pr_number += 1;
    let mut normal_runs = Vec::with_capacity(normal_max - low_max - 1);
    for _ in (low_max + 1)..normal_max {
        sha_seed += 1;
        pr_number += 1;
        let normal_pr = create_nix_eval_run(
            pool,
            project.id,
            NixEvalWebhook::PullRequest {
                number: database::types::PositiveInteger::try_from(pr_number)?,
                sender_is_bot: false,
                actor: "lorenzolfm",
            },
            sha_seed,
        )
        .await?;
        normal_runs.push(normal_pr.run.id);
    }

    setup.advance(std::time::Duration::from_secs(1));
    report_eval_builds(
        pool,
        worker.id,
        &human_eval,
        &[job_spec("build-1", database::types::JobKind::NixBuild, vec![], 1)?],
    )
    .await?;
    succeed_leased_job(pool, worker.id, human_eval.job.id, human_eval.lease_id, ttl).await?;

    let promoted_low_build = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(promoted_low_build.job.kind, database::types::JobKind::NixBuild);
    assert_eq!(promoted_low_build.run.priority, database::types::ci::RunPriority::Low);
    assert_ne!(promoted_low_build.job.run_id, extra_bot.run.id);

    for &run_id in &normal_runs {
        let eval = start_eval().await?;
        assert_eq!(eval.job.run_id, run_id);
        assert_eq!(eval.job.kind, database::types::JobKind::NixEval);
        report_eval_builds(
            pool,
            worker.id,
            &eval,
            &[job_spec("build-1", database::types::JobKind::NixBuild, vec![], 1)?],
        )
        .await?;
        succeed_leased_job(pool, worker.id, eval.job.id, eval.lease_id, ttl).await?;
    }

    sha_seed += 1;
    pr_number += 1;
    let extra_normal = create_nix_eval_run(
        pool,
        project.id,
        NixEvalWebhook::PullRequest {
            number: database::types::PositiveInteger::try_from(pr_number)?,
            sender_is_bot: false,
            actor: "lorenzolfm",
        },
        sha_seed,
    )
    .await?;

    let mut high_runs = Vec::with_capacity(total_max - normal_max);
    for index in normal_max..total_max {
        sha_seed += 1;
        let branch = format!("release-{index}");
        let push = create_nix_eval_run(
            pool,
            project.id,
            NixEvalWebhook::Push { branch: &branch, actor: "lorenzolfm" },
            sha_seed,
        )
        .await?;
        assert_eq!(push.run.priority, database::types::ci::RunPriority::High);
        high_runs.push(push.run.id);
    }

    sha_seed += 1;
    let extra_high = create_nix_eval_run(
        pool,
        project.id,
        NixEvalWebhook::Push { branch: "main", actor: "lorenzolfm" },
        sha_seed,
    )
    .await?;

    setup.advance(std::time::Duration::from_secs(1));
    for &run_id in &high_runs {
        let eval = start_eval().await?;
        assert_eq!(eval.job.run_id, run_id);
        assert_eq!(eval.job.kind, database::types::JobKind::NixEval);
        report_eval_builds(
            pool,
            worker.id,
            &eval,
            &[job_spec("build-1", database::types::JobKind::NixBuild, vec![], 1)?],
        )
        .await?;
        succeed_leased_job(pool, worker.id, eval.job.id, eval.lease_id, ttl).await?;
    }

    let at_total_cap = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(at_total_cap.job.kind, database::types::JobKind::NixBuild);
    assert_eq!(at_total_cap.run.priority, database::types::ci::RunPriority::High);
    assert_ne!(at_total_cap.job.run_id, extra_high.run.id);
    assert_ne!(at_total_cap.job.run_id, extra_normal.run.id);
    succeed_leased_job(pool, worker.id, at_total_cap.job.id, at_total_cap.lease_id, ttl).await?;

    let unblocked_high = start_eval().await?;
    assert_eq!(unblocked_high.job.run_id, extra_high.run.id);
    assert_eq!(unblocked_high.job.kind, database::types::JobKind::NixEval);
    assert!(high_runs.contains(&at_total_cap.job.run_id));
    assert_eq!(low_runs.len(), low_max);
    succeed_leased_job(
        pool,
        worker.id,
        promoted_low_build.job.id,
        promoted_low_build.lease_id,
        ttl,
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn release_lease_refund_attempt_requeues_nix_eval_with_same_attempt_and_fences_logs()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "homelab-2", vec!["nix".to_owned()], 2).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_mins(5))?;

    let eval_run = create_run_with_jobs(
        pool,
        project.id,
        200,
        vec![job_spec("nix-eval", database::types::JobKind::NixEval, vec![], 3)?],
    )
    .await?;
    let eval_id = eval_run.jobs[0].id;
    assert_eq!(*eval_run.jobs[0].attempt, 0);
    assert_eq!(eval_run.jobs[0].max_attempts.get(), 3);

    let first = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(first.job.id, eval_id);
    assert_eq!(*first.job.attempt, 1);
    assert_eq!(*first.lease_id, 1);

    let chunks = vec![database::queries::ci_runs::LogChunkInput {
        stream: database::types::JobLogStream::System,
        data: database::types::ci::JobLogChunkData::try_new(b"no free root\n".to_vec())?,
        position: None,
        received_at: None,
    }];
    let appended = pool
        .write(async |connection| {
            database::queries::ci_runs::append_log_chunks(
                connection,
                worker.id,
                eval_id,
                first.lease_id,
                &chunks,
            )
            .await
        })
        .await?;
    assert!(matches!(
        appended,
        database::queries::ci_runs::AppendLogChunksOutcome::Appended { .. }
    ));

    let refunded = pool
        .write(async |connection| {
            database::queries::ci_runs::release_lease_with_mode(
                connection,
                worker.id,
                eval_id,
                first.lease_id,
                database::queries::ci_runs::ReleaseLeaseMode::RefundAttempt,
            )
            .await
        })
        .await?;
    let database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { job, run, retried } = refunded
    else {
        panic!("expected Requeued for refunded nix_eval, got {refunded:?}");
    };
    assert!(retried.is_none(), "RefundAttempt must not record a retry");
    assert_eq!(job.lifecycle.state(), database::types::JobState::Queued);
    assert_eq!(*job.attempt, 0);
    assert_eq!(job.max_attempts.get(), 3);
    assert_eq!(run.lifecycle.state(), database::types::RunState::Waiting);

    let second = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(second.job.id, eval_id);
    assert_eq!(*second.job.attempt, 1);
    assert_eq!(*second.lease_id, 2);
    assert_eq!(second.job.max_attempts.get(), 3);

    let (pg_client, pg_conn) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(pg_conn);
    let first_log_seq: i64 = pg_client
        .query_one("SELECT first_log_seq FROM jobs WHERE id = $1", &[&*eval_id])
        .await?
        .get(0);
    assert_eq!(first_log_seq, 1);

    let infra = database::queries::ci_runs::JobCompletion::InfraFailed { summary_markdown: None };
    let mut current = second;
    for expected_attempt in 1_i16..=2 {
        let outcome = pool
            .write(async |connection| {
                database::queries::ci_runs::complete_job(
                    connection,
                    worker.id,
                    eval_id,
                    current.lease_id,
                    &infra,
                    None,
                )
                .await
            })
            .await?;
        assert!(matches!(outcome, database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }));
        current = lease_and_start_job(pool, worker.id, ttl).await?;
        assert_eq!(*current.job.attempt, expected_attempt + 1);
    }
    assert_eq!(*current.job.attempt, 3);
    assert_eq!(current.job.max_attempts.get(), 3);

    let refunded_last = pool
        .write(async |connection| {
            database::queries::ci_runs::release_lease_with_mode(
                connection,
                worker.id,
                eval_id,
                current.lease_id,
                database::queries::ci_runs::ReleaseLeaseMode::RefundAttempt,
            )
            .await
        })
        .await?;
    let database::queries::ci_runs::ReleaseLeaseOutcome::Requeued {
        job: last_requeued,
        run,
        retried,
    } = refunded_last
    else {
        panic!("expected Requeued on final attempt refund, got {refunded_last:?}");
    };
    assert!(retried.is_none(), "RefundAttempt on final attempt must not record a retry");
    assert_eq!(*last_requeued.attempt, 2);
    assert_eq!(last_requeued.max_attempts.get(), 3);
    assert_eq!(run.lifecycle.state(), database::types::RunState::Waiting);

    let bad_drop = pg_client
        .execute(
            "UPDATE jobs SET state = 'queued', attempt = 0, worker_id = NULL,
                             lease_expires_at = NULL, started_at = NULL
              WHERE id = $1",
            &[&*eval_id],
        )
        .await
        .unwrap_err();
    assert_eq!(bad_drop.as_db_error().and_then(|e| e.constraint()), Some("jobs_state_transition"));

    let step_run = create_run_with_jobs(
        pool,
        project.id,
        201,
        vec![job_spec("step", database::types::JobKind::Step, vec![], 1)?],
    )
    .await?;
    let eval_re_leased = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(eval_re_leased.job.id, eval_id);
    assert_eq!(*eval_re_leased.job.attempt, 3);
    let refund_with_max_bump = pg_client
        .execute(
            "UPDATE jobs SET state = 'queued', attempt = 2, max_attempts = 4, worker_id = NULL,
                             lease_expires_at = NULL, started_at = NULL
              WHERE id = $1",
            &[&*eval_id],
        )
        .await
        .unwrap_err();
    assert_eq!(
        refund_with_max_bump.as_db_error().and_then(|e| e.constraint()),
        Some("jobs_state_transition")
    );
    let refund_with_lost = pg_client
        .execute(
            "UPDATE jobs SET state = 'queued', attempt = 2, lost_on_workers = ARRAY['homelab-2'],
                             worker_id = NULL, lease_expires_at = NULL, started_at = NULL
              WHERE id = $1",
            &[&*eval_id],
        )
        .await
        .unwrap_err();
    assert_eq!(
        refund_with_lost.as_db_error().and_then(|e| e.constraint()),
        Some("jobs_state_transition")
    );
    let refund_drop_two = pg_client
        .execute(
            "UPDATE jobs SET state = 'queued', attempt = 1, worker_id = NULL,
                             lease_expires_at = NULL, started_at = NULL
              WHERE id = $1",
            &[&*eval_id],
        )
        .await
        .unwrap_err();
    assert_eq!(
        refund_drop_two.as_db_error().and_then(|e| e.constraint()),
        Some("jobs_state_transition")
    );
    succeed_leased_job(pool, worker.id, eval_re_leased.job.id, eval_re_leased.lease_id, ttl)
        .await?;

    let step_leased = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(step_leased.job.id, step_run.jobs[0].id);
    let unsupported = pool
        .write(async |connection| {
            database::queries::ci_runs::release_lease_with_mode(
                connection,
                worker.id,
                step_leased.job.id,
                step_leased.lease_id,
                database::queries::ci_runs::ReleaseLeaseMode::RefundAttempt,
            )
            .await
        })
        .await?;
    assert_eq!(unsupported, database::queries::ci_runs::ReleaseLeaseOutcome::RefundUnsupported);

    let step_bad_drop = pg_client
        .execute(
            "UPDATE jobs SET state = 'queued', attempt = 0, worker_id = NULL,
                             lease_expires_at = NULL, started_at = NULL
              WHERE id = $1",
            &[&*step_leased.job.id],
        )
        .await
        .unwrap_err();
    assert_eq!(
        step_bad_drop.as_db_error().and_then(|e| e.constraint()),
        Some("jobs_state_transition")
    );
    Ok(())
}

async fn queue_job(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    priority: database::types::ci::RunPriority,
    kind: database::types::JobKind,
    label: &str,
    sha_seed: usize,
) -> Result<database::types::JobId, Box<dyn std::error::Error>> {
    queue_check(pool, project_id, priority, ("check", kind), label, sha_seed).await
}

async fn queue_check(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    priority: database::types::ci::RunPriority,
    (name, kind): (&str, database::types::JobKind),
    label: &str,
    sha_seed: usize,
) -> Result<database::types::JobId, Box<dyn std::error::Error>> {
    let mut job = job_spec(name, kind, vec![], 1)?;
    job.required_labels = database::types::ci::Labels::parse(vec![label.to_owned()])?;
    let branch = format!("refs/heads/check-{sha_seed}");
    let created = queue_run(pool, project_id, priority, &branch, sha_seed, vec![job]).await?;
    Ok(created.jobs[0].id)
}

async fn queue_run(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    priority: database::types::ci::RunPriority,
    ref_name: &str,
    sha_seed: usize,
    jobs: Vec<database::queries::ci_runs::NewJobSpec>,
) -> Result<database::queries::ci_runs::RunWithJobs, Box<dyn std::error::Error>> {
    let manual = database::queries::ci_runs::RunTrigger::Manual {
        base_sha: None,
        inputs: database::types::ci::RunInputs::empty(),
    };
    let (trigger, actor) = match priority {
        database::types::ci::RunPriority::High => (push_trigger(), "lorenzolfm"),
        database::types::ci::RunPriority::Normal => (manual, "lorenzolfm"),
        database::types::ci::RunPriority::Low => (manual, "example-bot[bot]"),
    };
    let input = database::queries::ci_runs::CreateRunInput {
        project_id,
        trigger,
        ref_name: database::types::GitRefName::try_from(ref_name)?,
        head_sha: database::types::Commit::try_from(format!("{sha_seed:040x}"))?,
        actor: database::types::GithubActor::try_from(actor)?,
        jobs,
    };
    let created = pool
        .write(async |connection| database::queries::ci_runs::create_run(connection, &input).await)
        .await?;
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = created else {
        return Err(format!("expected Created, got {created:?}").into());
    };
    assert_eq!(created.run.priority, priority);
    Ok(*created)
}

async fn queue_jobs(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    priority: database::types::ci::RunPriority,
    kind: database::types::JobKind,
    sha_seeds: std::ops::Range<usize>,
) -> Result<Vec<database::types::JobId>, Box<dyn std::error::Error>> {
    let mut jobs = Vec::new();
    for sha_seed in sha_seeds {
        jobs.push(queue_job(pool, project_id, priority, kind, "nix", sha_seed).await?);
    }
    Ok(jobs)
}

async fn fuzz_capable_worker(
    pool: &database::Pool,
    name: &str,
    label: &str,
    max_concurrency: i16,
) -> Result<database::queries::ci_workers::Worker, Box<dyn std::error::Error>> {
    let caps = database::types::ci::WorkerCapabilities::new(
        database::types::ci::NixCapability::Available { eval_jobs: true },
        true,
        false,
    )
    .with_fuzz(true);
    pair_worker_with_caps(pool, name, vec![label.to_owned()], caps, max_concurrency).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn aged_jobs_take_one_slot_while_fresh_high_priority_work_waits()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "six-slots", vec!["nix".to_owned()], 6).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))?;
    let lease = || lease_ready_job(pool, worker.id, ttl);
    let step = database::types::JobKind::Step;
    let low = database::types::ci::RunPriority::Low;
    let aged = queue_jobs(pool, project.id, low, step, 0..70).await?;
    setup.advance(std::time::Duration::from_secs(3601));
    let high = database::types::ci::RunPriority::High;
    let fresh = queue_jobs(pool, project.id, high, step, 70..80).await?;

    let concurrent = tokio::try_join!(lease(), lease(), lease(), lease(), lease(), lease())?;
    let mut leased = <[_; 6]>::from(concurrent);
    leased.sort_by_key(|leased| leased.job.id);
    assert_eq!(
        leased.each_ref().map(|leased| leased.job.id),
        [aged[0], fresh[0], fresh[1], fresh[2], fresh[3], fresh[4]]
    );

    for (finished, next) in [(1, fresh[5]), (0, aged[1]), (2, fresh[6])] {
        let finished = &leased[finished];
        succeed_leased_job(pool, worker.id, finished.job.id, finished.lease_id, ttl).await?;
        assert_eq!(lease().await?.job.id, next);
    }
    Ok(())
}

#[tokio::test]
async fn aged_jobs_fill_every_slot_then_yield_to_new_higher_priority_work()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "aged-only", vec!["nix".to_owned()], 3).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))?;
    let lease = || lease_ready_job(pool, worker.id, ttl);
    let finish = |leased: Box<database::queries::ci_runs::LeasedJob>| async move {
        succeed_leased_job(pool, worker.id, leased.job.id, leased.lease_id, ttl).await
    };
    let step = database::types::JobKind::Step;
    let low = database::types::ci::RunPriority::Low;
    let aged = queue_jobs(pool, project.id, low, step, 0..5).await?;
    setup.advance(std::time::Duration::from_secs(3601));
    let first = lease().await?;
    let second = lease().await?;
    let third = lease().await?;
    assert_eq!([first.job.id, second.job.id, third.job.id], aged[..3]);

    let normal = database::types::ci::RunPriority::Normal;
    let fresh = queue_jobs(pool, project.id, normal, step, 5..9).await?;
    finish(first).await?;
    assert_eq!(lease().await?.job.id, fresh[0]);
    finish(second).await?;
    assert_eq!(lease().await?.job.id, fresh[1]);
    finish(third).await?;
    assert_eq!(lease().await?.job.id, aged[3]);
    Ok(())
}

#[tokio::test]
async fn aged_normal_priority_jobs_do_not_hold_back_an_older_low_priority_job()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "two-slots", vec!["nix".to_owned()], 2).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))?;
    let step = database::types::JobKind::Step;
    let low = database::types::ci::RunPriority::Low;
    let normal = database::types::ci::RunPriority::Normal;
    let lows = queue_jobs(pool, project.id, low, step, 0..2).await?;
    let normals = queue_jobs(pool, project.id, normal, step, 2..6).await?;
    setup.advance(std::time::Duration::from_secs(3601));

    let first = lease_ready_job(pool, worker.id, ttl).await?;
    let second = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!([first.job.id, second.job.id], [lows[0], normals[0]]);
    succeed_leased_job(pool, worker.id, first.job.id, first.lease_id, ttl).await?;
    let third = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(third.job.id, lows[1]);
    Ok(())
}

#[tokio::test]
async fn single_slot_ci_and_batch_queues_alternate_aged_and_high_priority_jobs()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let worker = fuzz_capable_worker(pool, "single-slot", "nix", 1).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))?;
    let low = database::types::ci::RunPriority::Low;
    let high = database::types::ci::RunPriority::High;
    let step = database::types::JobKind::Step;
    let mutation = database::types::JobKind::Mutation;
    let aged_ci = queue_jobs(pool, project.id, low, step, 0..3).await?;
    let aged_batch = queue_jobs(pool, project.id, low, mutation, 10..13).await?;
    setup.advance(std::time::Duration::from_secs(3601));
    let high_ci = queue_jobs(pool, project.id, high, step, 20..23).await?;
    let high_batch = queue_jobs(pool, project.id, high, mutation, 30..33).await?;

    for round in 0..3 {
        for (ci, batch) in
            [(aged_ci[round], aged_batch[round]), (high_ci[round], high_batch[round])]
        {
            let first = lease_ready_job(pool, worker.id, ttl).await?;
            let second = lease_ready_job(pool, worker.id, ttl).await?;
            assert_eq!([first.job.id, second.job.id], [ci, batch], "round {round}");
            for leased in [first, second] {
                succeed_leased_job(pool, worker.id, leased.job.id, leased.lease_id, ttl).await?;
            }
        }
    }
    Ok(())
}

const LEASE_AGING_AFTER: std::time::Duration = std::time::Duration::from_mins(45);
const AGING_HOLD_LEASES_MAX: usize = 3;
const AGED_LEASE_GAP_MAX: usize = 2 * AGING_HOLD_LEASES_MAX + 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum History {
    Short,
    Missing,
    Long,
}

impl History {
    const ALL: [Self; 3] = [Self::Short, Self::Missing, Self::Long];

    const fn check(self) -> &'static str {
        match self {
            Self::Short => "short",
            Self::Missing => "missing",
            Self::Long => "long",
        }
    }

    const fn expected_seconds(self) -> u64 {
        match self {
            Self::Short => 10,
            Self::Missing => u64::midpoint(Self::Short.expected_seconds(), 1_800),
            Self::Long => 1_800,
        }
    }
}

#[derive(Debug, Clone)]
struct AgingRun {
    priority: database::types::ci::RunPriority,
    branch: u8,
    jobs: Vec<History>,
}

#[derive(Debug, Clone)]
struct AgingStep {
    arrival: Option<AgingRun>,
    elapsed_minutes: u64,
    finished: proptest::sample::Index,
}

#[derive(Debug, Clone)]
struct AgingCase {
    batch: bool,
    max_concurrency: i16,
    backlog: Vec<AgingRun>,
    steps: Vec<AgingStep>,
}

fn aging_cases(batch: bool) -> impl proptest::strategy::Strategy<Value = AgingCase> {
    use proptest::strategy::Strategy as _;
    let any_priority = || proptest::sample::select(database::types::ci::RunPriority::ALL).boxed();
    let high = proptest::strategy::Just(database::types::ci::RunPriority::High).boxed();
    let run = move |priority: proptest::strategy::BoxedStrategy<_>| {
        let jobs_max = if batch { 1 } else { History::ALL.len() };
        let jobs = proptest::sample::subsequence(History::ALL.to_vec(), 1..=jobs_max);
        let jobs = jobs.prop_shuffle();
        (priority, 0_u8..4, jobs).prop_map(|(priority, branch, jobs)| AgingRun {
            priority,
            branch,
            jobs,
        })
    };
    let arrival = proptest::prop_oneof![
        4 => run(high).prop_map(Some),
        3 => run(any_priority()).prop_map(Some),
        1 => proptest::strategy::Just(None),
    ];
    let step =
        (arrival, 0_u64..=14, proptest::arbitrary::any::<proptest::sample::Index>()).prop_map(
            |(arrival, elapsed_minutes, finished)| AgingStep { arrival, elapsed_minutes, finished },
        );
    (
        1_i16..=3,
        proptest::collection::vec(run(any_priority()), 1..=5),
        proptest::collection::vec(step, 1..=12),
    )
        .prop_map(move |(max_concurrency, backlog, steps)| AgingCase {
            batch,
            max_concurrency,
            backlog,
            steps,
        })
}

#[derive(Clone, Copy)]
struct UnfinishedJob {
    id: database::types::JobId,
    run_id: database::types::RunId,
    branch: u8,
    priority: database::types::ci::RunPriority,
    history: History,
    queued_at: time::OffsetDateTime,
}

struct WaitingJob {
    job: UnfinishedJob,
    leased_by: Option<usize>,
}

struct HeldJob {
    job: UnfinishedJob,
    leased: Box<database::queries::ci_runs::LeasedJob>,
    aged: bool,
    leases_since: usize,
}

fn work_left(unfinished: &[UnfinishedJob], run_id: database::types::RunId) -> u64 {
    let of_run = unfinished.iter().filter(|job| job.run_id == run_id);
    of_run.map(|job| job.history.expected_seconds()).sum()
}

fn turn(
    unfinished: &[UnfinishedJob],
    job: UnfinishedJob,
) -> (u64, database::types::RunId, database::types::JobId) {
    let least_work_left = unfinished
        .iter()
        .filter(|other| other.branch == job.branch && other.run_id >= job.run_id)
        .map(|other| work_left(unfinished, other.run_id))
        .min();
    (least_work_left.unwrap_or_else(|| unreachable!("the job itself")), job.run_id, job.id)
}

#[derive(Default)]
struct AgingCoverage {
    cases: usize,
    queued: usize,
    overtakes: usize,
    capped: usize,
    aged_arrivals: usize,
    less_work_first: usize,
    longer_job_first: usize,
    older_of_branch_first: usize,
    aged_before_less_work: usize,
}

async fn queue_aging_run(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    kind: database::types::JobKind,
    label: &str,
    run: &AgingRun,
    sha_seed: usize,
    queued_at: time::OffsetDateTime,
) -> Result<Vec<UnfinishedJob>, Box<dyn std::error::Error>> {
    let mut jobs = Vec::new();
    for history in &run.jobs {
        let mut job = job_spec(history.check(), kind, vec![], 1)?;
        job.required_labels = database::types::ci::Labels::parse(vec![label.to_owned()])?;
        jobs.push(job);
    }
    let ref_name = format!("refs/heads/{label}-{}", run.branch);
    let created = queue_run(pool, project_id, run.priority, &ref_name, sha_seed, jobs).await?;
    let queued = created.jobs.iter().zip(&run.jobs).map(|(job, &history)| UnfinishedJob {
        id: job.id,
        run_id: created.run.id,
        branch: run.branch,
        priority: run.priority,
        history,
        queued_at,
    });
    Ok(queued.collect())
}

async fn check_aging_case(
    setup: &Setup,
    project_id: database::types::ProjectId,
    case: &AgingCase,
    coverage: &mut AgingCoverage,
) -> Result<(), Box<dyn std::error::Error>> {
    let pool = &setup.database;
    coverage.cases += 1;
    let label = format!("aging-{}", coverage.cases);
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_hours(1))?;
    let worker = fuzz_capable_worker(pool, &label, &label, case.max_concurrency).await?;
    let (kind, slots) = if case.batch {
        (database::types::JobKind::Mutation, 1)
    } else {
        (database::types::JobKind::Step, usize::try_from(case.max_concurrency)?)
    };
    let now = || *setup.clock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let is_aged = |job: &UnfinishedJob| now() - job.queued_at > LEASE_AGING_AFTER;
    for history in [History::Short, History::Long] {
        coverage.queued += 1;
        let past = PastAttempt { seconds: history.expected_seconds(), ..PastAttempt::SUCCEEDED };
        let check = (history.check(), database::types::JobKind::Step);
        record_history(pool, project_id, worker.id, check, coverage.queued, &[past]).await?;
    }
    let mut waiting: Vec<WaitingJob> = Vec::new();
    let mut held: Vec<HeldJob> = Vec::new();
    for run in &case.backlog {
        setup.advance(std::time::Duration::from_secs(1));
        coverage.queued += 1;
        let seed = coverage.queued;
        for job in queue_aging_run(pool, project_id, kind, &label, run, seed, now()).await? {
            let leased_by = Some(1 + waiting.len() * AGED_LEASE_GAP_MAX);
            waiting.push(WaitingJob { job, leased_by });
        }
    }
    setup.advance(LEASE_AGING_AFTER + std::time::Duration::from_secs(1));
    let leases_max = (waiting.len() + 1) * AGED_LEASE_GAP_MAX;
    let mut last_overtook = false;
    for (lease_number, step) in (1..=leases_max).zip(case.steps.iter().cycle()) {
        if let Some(run) = &step.arrival {
            coverage.queued += 1;
            let seed = coverage.queued;
            let jobs = queue_aging_run(pool, project_id, kind, &label, run, seed, now()).await?;
            waiting.extend(jobs.into_iter().map(|job| WaitingJob { job, leased_by: None }));
        }
        if waiting.is_empty() {
            break;
        }
        for (older, waiting) in waiting.iter_mut().enumerate() {
            if waiting.leased_by.is_none() && is_aged(&waiting.job) {
                waiting.leased_by = Some(lease_number - 1 + (older + 1) * AGED_LEASE_GAP_MAX);
                coverage.aged_arrivals += 1;
            }
        }
        while held.len() >= slots
            || held.first().is_some_and(|job| job.leases_since >= AGING_HOLD_LEASES_MAX)
        {
            let overdue = held[0].leases_since >= AGING_HOLD_LEASES_MAX;
            let finished = held.remove(if overdue { 0 } else { step.finished.index(held.len()) });
            let database::queries::ci_runs::LeasedJob { job, lease_id, .. } = *finished.leased;
            succeed_leased_job(pool, worker.id, job.id, lease_id, ttl).await?;
        }

        let unfinished: Vec<UnfinishedJob> = waiting
            .iter()
            .map(|waiting| waiting.job)
            .chain(held.iter().map(|held| held.job))
            .collect();
        let leased = lease_ready_job(pool, worker.id, ttl).await?;
        let position = waiting
            .iter()
            .position(|waiting| waiting.job.id == leased.job.id)
            .ok_or("leased a job that was not waiting")?;
        let chosen = waiting.remove(position).job;
        let aged = is_aged(&chosen);
        let best = waiting.iter().map(|waiting| waiting.job.priority).min();
        let best = best.unwrap_or(chosen.priority);
        let overtook = chosen.priority > best;
        let aged_slot_taken = held.iter().any(|held| held.aged && held.job.priority > best);
        if overtook {
            assert!(aged, "only aging lets a job overtake: {case:?}");
            assert!(!aged_slot_taken, "a second aged job overtook: {case:?}");
            assert!(!last_overtook, "aged jobs overtook twice in a row: {case:?}");
            coverage.overtakes += 1;
        } else if aged_slot_taken {
            coverage.capped += 1;
        }
        last_overtook = overtook;
        let work = |job: UnfinishedJob| work_left(&unfinished, job.run_id);
        for &WaitingJob { job, .. } in &waiting {
            if job.priority != chosen.priority {
                continue;
            }
            if case.batch {
                assert!(chosen.id < job.id, "a newer batch job went first: {case:?}");
                continue;
            }
            if aged {
                assert!(chosen.id < job.id, "a newer aged job went first: {case:?}");
                coverage.aged_before_less_work += usize::from(work(job) < work(chosen));
                continue;
            }
            assert!(!is_aged(&job), "a fresh job passed an aged one of its priority: {case:?}");
            assert!(
                turn(&unfinished, chosen) < turn(&unfinished, job),
                "a run with more work left, or a newer run of a branch, went first: {case:?}"
            );
            coverage.less_work_first += usize::from(chosen.id > job.id);
            coverage.longer_job_first += usize::from(
                chosen.history.expected_seconds() > job.history.expected_seconds()
                    && chosen.run_id > job.run_id,
            );
            coverage.older_of_branch_first +=
                usize::from(chosen.branch == job.branch && work(job) < work(chosen));
        }
        for waiting in &waiting {
            assert!(
                waiting.leased_by.is_none_or(|bound| lease_number < bound),
                "job {:?} still waits after {lease_number} leases: {case:?}",
                waiting.job.id
            );
        }
        for job in &mut held {
            job.leases_since += 1;
        }
        held.push(HeldJob { job: chosen, leased, aged, leases_since: 0 });
        setup.advance(std::time::Duration::from_mins(step.elapsed_minutes));
    }
    let unfinished_runs: std::collections::BTreeSet<database::types::RunId> = waiting
        .iter()
        .map(|waiting| waiting.job.run_id)
        .chain(held.iter().map(|held| held.job.run_id))
        .collect();
    if !unfinished_runs.is_empty() {
        pool.write(async |connection| {
            for &run_id in &unfinished_runs {
                let cancelled = database::queries::ci_runs::cancel_run(
                    connection,
                    run_id,
                    database::types::RunCancelReason::UserRequested,
                )
                .await?;
                assert!(matches!(
                    cancelled,
                    database::queries::ci_runs::CancelRunOutcome::Cancelled(_)
                ));
            }
            Ok::<_, database::Error>(())
        })
        .await?;
    }
    Ok(())
}

fn check_aging_cases(batch: bool) -> Result<AgingCoverage, Box<dyn std::error::Error>> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let config = proptest::test_runner::Config {
        cases: proptest::test_runner::Config::default().cases.div_ceil(16),
        failure_persistence: None,
        ..proptest::test_runner::Config::default()
    };
    let mut runner = proptest::test_runner::TestRunner::new(config);
    let coverage = std::cell::RefCell::new(AgingCoverage::default());
    let setup = runtime.block_on(Setup::new());
    let project_id = runtime.block_on(create_sample_project(&setup.database))?.id;
    runner.run(&aging_cases(batch), |case| {
        runtime
            .block_on(check_aging_case(&setup, project_id, &case, &mut coverage.borrow_mut()))
            .map_err(|error| proptest::test_runner::TestCaseError::fail(error.to_string()))
    })?;
    Ok(coverage.into_inner())
}

#[test]
fn every_aged_ci_job_is_leased_within_a_bounded_number_of_leases()
-> Result<(), Box<dyn std::error::Error>> {
    let AgingCoverage {
        overtakes,
        capped,
        aged_arrivals,
        less_work_first,
        longer_job_first,
        older_of_branch_first,
        aged_before_less_work,
        ..
    } = check_aging_cases(false)?;
    assert!(overtakes > 0 && capped > 0 && aged_arrivals > 0);
    assert!(less_work_first > 0 && longer_job_first > 0 && older_of_branch_first > 0);
    assert!(aged_before_less_work > 0);
    Ok(())
}

#[test]
fn every_aged_batch_job_is_leased_within_a_bounded_number_of_leases()
-> Result<(), Box<dyn std::error::Error>> {
    let AgingCoverage { overtakes, aged_arrivals, .. } = check_aging_cases(true)?;
    assert!(overtakes > 0 && aged_arrivals > 0);
    Ok(())
}

#[derive(Clone, Copy)]
struct PastAttempt {
    seconds: u64,
    outcome: database::queries::job_resources::RecordableAttemptOutcome,
    is_default_branch: bool,
    from_cache: bool,
}

impl PastAttempt {
    const SUCCEEDED: Self = Self {
        seconds: 1,
        outcome: database::queries::job_resources::RecordableAttemptOutcome::Succeeded,
        is_default_branch: true,
        from_cache: false,
    };
}

async fn record_history(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    worker_id: database::types::WorkerId,
    (name, kind): (&str, database::types::JobKind),
    sha_seed: usize,
    attempts: &[PastAttempt],
) -> Result<(), Box<dyn std::error::Error>> {
    let spec = job_spec(name, kind, vec![], 1)?;
    let created = create_run_with_jobs(pool, project_id, sha_seed, vec![spec]).await?;
    let job = &created.jobs[0];
    for (number, past) in (1_i16..).zip(attempts) {
        let attempt = database::types::PositiveSmallint::try_from(number)?;
        let usage = database::queries::job_resources::JobResourceUsage::try_from_raw(
            None,
            None,
            None,
            Some(past.seconds * 1_000),
        )?;
        pool.write(async |connection| {
            let recorded_at = connection.now().get();
            database::queries::job_resources::record_job_attempt_resources(
                connection,
                &database::queries::job_resources::RecordJobAttemptResourcesInput {
                    job_id: job.id,
                    attempt,
                    project_id,
                    job_name: &job.name,
                    required_arch: job.required_arch,
                    job_kind: job.kind,
                    worker_id,
                    outcome: past.outcome,
                    is_default_branch: past.is_default_branch,
                    from_cache: past.from_cache,
                    usage,
                    recorded_at,
                },
            )
            .await
        })
        .await?;
    }
    let cancelled = pool
        .write(async |connection| {
            database::queries::ci_runs::cancel_run(
                connection,
                created.run.id,
                database::types::RunCancelReason::UserRequested,
            )
            .await
        })
        .await?;
    assert!(matches!(cancelled, database::queries::ci_runs::CancelRunOutcome::Cancelled(_)));
    Ok(())
}

async fn leased_checks(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    lane: database::queries::ci_runs::LeaseRequestLane,
) -> Result<Vec<(database::types::ProjectId, String)>, Box<dyn std::error::Error>> {
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_mins(1))?;
    let mut leased = Vec::new();
    while let database::queries::ci_runs::LeaseJobOutcome::Leased(lease) =
        lease_in_lane(pool, worker_id, ttl, lane).await?
    {
        leased.push((lease.run.project_id, lease.job.name.as_str().to_owned()));
        succeed_leased_job(pool, worker_id, lease.job.id, lease.lease_id, ttl).await?;
    }
    Ok(leased)
}

#[tokio::test]
async fn the_run_with_the_least_work_left_goes_first_and_an_unknown_job_counts_as_average()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let rust = create_sample_project(pool).await?.id;
    let infra = create_project(pool, "infra", "infra", 43).await?.id;
    let (worker, _) = pair_named_worker(pool, "homelab-2", vec!["nix".to_owned()], 1).await?;
    let step = database::types::JobKind::Step;
    let past = |seconds| PastAttempt { seconds, ..PastAttempt::SUCCEEDED };
    for (seed, (project, name, history)) in (900..).zip([
        (rust, "test", [past(1_100), past(1_300)]),
        (rust, "lint", [past(800), past(1_000)]),
        (infra, "lint", [past(4), past(6)]),
    ]) {
        record_history(pool, project, worker.id, (name, step), seed, &history).await?;
    }

    let normal = database::types::ci::RunPriority::Normal;
    let high = database::types::ci::RunPriority::High;
    for (seed, (project, names, priority)) in (1..).zip([
        (rust, ["lint", "test"].as_slice(), normal),
        (rust, &["test"], normal),
        (rust, &["new"], normal),
        (infra, &["lint", "new"], normal),
        (infra, &["lint"], normal),
        (infra, &["new"], normal),
        (rust, &["lint", "test"], high),
    ]) {
        let jobs = names.iter().map(|name| job_spec(name, step, vec![], 1));
        let branch = format!("refs/heads/run-{seed}");
        queue_run(pool, project, priority, &branch, seed, jobs.collect::<Result<_, _>>()?).await?;
        setup.advance(std::time::Duration::from_secs(1));
    }

    let build = database::queries::ci_runs::LeaseRequestLane::Build;
    let expected = [
        (rust, "lint"),
        (rust, "test"),
        (infra, "lint"),
        (rust, "new"),
        (infra, "new"),
        (infra, "lint"),
        (infra, "new"),
        (rust, "test"),
        (rust, "lint"),
        (rust, "test"),
    ]
    .map(|(project, name)| (project, name.to_owned()));
    assert_eq!(leased_checks(pool, worker.id, build).await?, expected);
    Ok(())
}

#[tokio::test]
async fn work_left_counts_every_unfinished_job_of_a_run() -> Result<(), Box<dyn std::error::Error>>
{
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?.id;
    let (worker, _) = pair_named_worker(pool, "homelab-2", vec!["nix".to_owned()], 2).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_mins(30))?;
    let step = database::types::JobKind::Step;
    let normal = database::types::ci::RunPriority::Normal;
    for (seed, (name, seconds)) in (900..).zip([("long", 1_000), ("middle", 300), ("short", 10)]) {
        let past = PastAttempt { seconds, ..PastAttempt::SUCCEEDED };
        record_history(pool, project, worker.id, (name, step), seed, &[past]).await?;
    }
    let queue = async |seed: usize, jobs: &[(&str, &[&str])]| {
        let jobs = jobs.iter().map(|(name, needs)| job_spec(name, step, needs.to_vec(), 1));
        let branch = format!("refs/heads/run-{seed}");
        let jobs = jobs.collect::<Result<_, _>>()?;
        queue_run(pool, project, normal, &branch, seed, jobs).await
    };
    let running = queue(1, &[("long", &[]), ("short", &[])]).await?.run.id;
    let long = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!((long.run.id, long.job.name.as_str()), (running, "long"));
    let blocked = queue(2, &[("short", &[]), ("long", &["short"]), ("middle", &["long"])]).await?;
    let blocked = blocked.run.id;
    let started = queue(3, &[("middle", &[]), ("long", &[])]).await?.run.id;
    let small = queue(4, &[("middle", &[])]).await?.run.id;
    let mut leased = Vec::new();
    for _ in 0..5 {
        let lease = lease_and_start_job(pool, worker.id, ttl).await?;
        succeed_leased_job(pool, worker.id, lease.job.id, lease.lease_id, ttl).await?;
        leased.push((lease.run.id, lease.job.name.as_str().to_owned()));
    }
    let expected = [
        (small, "middle"),
        (running, "short"),
        (started, "middle"),
        (started, "long"),
        (blocked, "short"),
    ];
    assert_eq!(leased, expected.map(|(run, name)| (run, name.to_owned())));
    Ok(())
}

#[tokio::test]
async fn a_newer_run_of_a_branch_never_goes_before_an_older_one()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?.id;
    let infra = create_project(pool, "infra", "infra", 43).await?.id;
    let (worker, _) = pair_named_worker(pool, "homelab-2", vec!["nix".to_owned()], 1).await?;
    let step = database::types::JobKind::Step;
    let high = database::types::ci::RunPriority::High;
    let mut seeds = 900..;
    for project in [project, infra] {
        for (name, seconds) in [("deploy", 60), ("report", 600), ("quick", 120)] {
            let seed = seeds.next().ok_or("seeds never end")?;
            let past = PastAttempt { seconds, ..PastAttempt::SUCCEEDED };
            record_history(pool, project, worker.id, (name, step), seed, &[past]).await?;
        }
    }
    for (seed, (project, branch, names)) in (1..).zip([
        (infra, "main", ["report"].as_slice()),
        (project, "topic", &["quick"]),
        (project, "main", &["deploy", "report"]),
        (project, "main", &["deploy"]),
    ]) {
        let jobs = names.iter().map(|name| job_spec(name, step, vec![], 1));
        let branch = format!("refs/heads/{branch}");
        queue_run(pool, project, high, &branch, seed, jobs.collect::<Result<_, _>>()?).await?;
    }
    let mut leased = Vec::new();
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_mins(1))?;
    for _ in 0..5 {
        let lease = lease_ready_job(pool, worker.id, ttl).await?;
        succeed_leased_job(pool, worker.id, lease.job.id, lease.lease_id, ttl).await?;
        let sha = lease.run.head_sha.as_str().trim_start_matches('0').to_owned();
        leased.push((sha, lease.job.name.as_str().to_owned()));
    }
    let expected =
        [("3", "deploy"), ("3", "report"), ("4", "deploy"), ("2", "quick"), ("1", "report")];
    assert_eq!(leased, expected.map(|(sha, name)| (sha.to_owned(), name.to_owned())));
    Ok(())
}

#[tokio::test]
async fn only_recent_successes_of_the_default_branch_make_a_job_look_short()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?.id;
    let (worker, _) = pair_named_worker(pool, "homelab-2", vec!["nix".to_owned()], 1).await?;
    let step = database::types::JobKind::Step;
    let build = database::queries::ci_runs::LeaseRequestLane::Build;
    let quick = PastAttempt::SUCCEEDED;
    let slow = PastAttempt { seconds: 600, ..quick };
    record_history(pool, project, worker.id, ("expired", step), 900, &[quick]).await?;
    setup.advance(std::time::Duration::from_hours(24 * 31));
    send_budget_heartbeat(pool, worker.id, 8_000, 8_192, None, false).await?;
    let failed = PastAttempt {
        outcome: database::queries::job_resources::RecordableAttemptOutcome::Failed,
        ..quick
    };
    let long_ago = [[quick; 5].as_slice(), &[slow; 20]].concat();
    for (seed, (name, history)) in (901..).zip([
        ("failed", vec![slow, failed]),
        ("cached", vec![slow, PastAttempt { from_cache: true, ..quick }]),
        ("branch", vec![slow, PastAttempt { is_default_branch: false, ..quick }]),
        ("pull-request", vec![slow]),
        ("faster-long-ago", long_ago),
        ("middle", vec![PastAttempt { seconds: 400, ..quick }]),
    ]) {
        record_history(pool, project, worker.id, (name, step), seed, &history).await?;
    }

    let on_pull_request = async |number: usize, name: &str| {
        let trigger = pull_request_by(i32::try_from(number)?, false)?;
        let jobs = vec![job_spec(name, step, vec![], 1)?];
        let ref_name = format!("refs/pull/{number}/head");
        run_on_ref(pool, project, trigger, &ref_name, number, jobs).await
    };
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_mins(1))?;
    on_pull_request(1, "pull-request").await?;
    let own = lease_and_start_job(pool, worker.id, ttl).await?;
    setup.advance(std::time::Duration::from_secs(1));
    succeed_leased_job(pool, worker.id, own.job.id, own.lease_id, ttl).await?;

    let slow_checks = ["failed", "cached", "branch", "pull-request", "faster-long-ago"];
    for (number, name) in (2..).zip(slow_checks.into_iter().chain(["expired", "middle"])) {
        on_pull_request(number, name).await?;
    }
    let leased = leased_checks(pool, worker.id, build).await?;
    let names: Vec<&str> = leased.iter().map(|(_, name)| name.as_str()).collect();
    assert_eq!(names, [["middle", "expired"].as_slice(), &slow_checks].concat());
    Ok(())
}

async fn demote_next_download(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
) -> Result<(), Box<dyn std::error::Error>> {
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_mins(1))?;
    let lane = database::queries::ci_runs::LeaseRequestLane::CachedBuild;
    let outcome = lease_in_lane(pool, worker_id, ttl, lane).await?;
    let database::queries::ci_runs::LeaseJobOutcome::Leased(lease) = outcome else {
        return Err(format!("expected a download, got {outcome:?}").into());
    };
    let demoted = pool
        .write(async |connection| {
            database::queries::ci_runs::release_lease_with_mode(
                connection,
                worker_id,
                lease.job.id,
                lease.lease_id,
                database::queries::ci_runs::ReleaseLeaseMode::DemoteToBuildSlot,
            )
            .await
        })
        .await?;
    assert!(matches!(demoted, database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { .. }));
    Ok(())
}

#[tokio::test]
async fn builds_downloads_and_evaluations_are_compared_only_with_their_own_kind()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?.id;
    let (worker, _) = pair_named_worker(pool, "homelab-2", vec!["nix".to_owned()], 1).await?;
    let built = |seconds| PastAttempt { seconds, ..PastAttempt::SUCCEEDED };
    let cached = |seconds| PastAttempt { from_cache: true, ..built(seconds) };
    let nix_build = database::types::JobKind::NixBuild;
    let nix_eval = database::types::JobKind::NixEval;
    for (seed, (check, history)) in (900..).zip([
        (("small-closure", nix_build), vec![built(900), cached(2)]),
        (("large-closure", nix_build), vec![built(700), cached(60)]),
        (("evaluation", nix_eval), vec![built(9_000)]),
    ]) {
        record_history(pool, project, worker.id, check, seed, &history).await?;
    }
    let downloads = database::queries::ci_runs::LeaseRequestLane::CachedBuild;
    let builds = database::queries::ci_runs::LeaseRequestLane::Build;
    let quickest_download_first = ["small-closure", "new", "large-closure"];
    let quickest_build_first = ["large-closure", "new", "small-closure"];
    for (cache_status, rebuild, is_demoted, lane, order) in [
        (Some("cached"), false, false, downloads, quickest_download_first),
        (Some("local"), false, false, downloads, quickest_download_first),
        (Some("not_built"), false, false, builds, quickest_build_first),
        (None, false, false, builds, quickest_build_first),
        (Some("cached"), true, false, builds, quickest_build_first),
        (Some("cached"), false, true, builds, quickest_build_first),
    ] {
        for (number, name) in (1..).zip(order.into_iter().rev()) {
            let trigger = pull_request_by(number, false)?;
            let jobs = vec![nix_build_spec(name, cache_status, Some(rebuild))?];
            let (ref_name, seed) = (format!("refs/pull/{number}/head"), usize::try_from(number)?);
            run_on_ref(pool, project, trigger, &ref_name, seed, jobs).await?;
            if is_demoted {
                demote_next_download(pool, worker.id).await?;
            }
        }
        let expected = order.map(|name| (project, name.to_owned()));
        let leased = leased_checks(pool, worker.id, lane).await?;
        assert_eq!(leased, expected, "{cache_status:?}, {rebuild}, {is_demoted}");
    }
    let evaluation_first =
        [job_spec("new-evaluation", nix_eval, vec![], 1)?, nix_build_spec("new", None, None)?];
    for (number, job) in (1..).zip(evaluation_first) {
        let trigger = pull_request_by(number, false)?;
        let (ref_name, seed) = (format!("refs/pull/{number}/head"), usize::try_from(number)?);
        run_on_ref(pool, project, trigger, &ref_name, seed, vec![job]).await?;
    }
    let every_lane = database::queries::ci_runs::LeaseRequestLane::Any;
    let expected = ["new", "new-evaluation"].map(|name| (project, name.to_owned()));
    assert_eq!(leased_checks(pool, worker.id, every_lane).await?, expected);
    Ok(())
}

#[tokio::test]
async fn shorter_runs_pass_a_long_one_until_it_is_aged() -> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?.id;
    let (worker, _) = pair_named_worker(pool, "homelab-2", vec!["nix".to_owned()], 1).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_mins(30))?;
    let step = database::types::JobKind::Step;
    let normal = database::types::ci::RunPriority::Normal;
    for (seed, (name, seconds)) in (900..).zip([("long", 3_000), ("short", 600)]) {
        let past = PastAttempt { seconds, ..PastAttempt::SUCCEEDED };
        record_history(pool, project, worker.id, (name, step), seed, &[past]).await?;
    }
    let long = queue_check(pool, project, normal, ("long", step), "nix", 1).await?;
    let mut newest = None;
    for seed in 2..=6 {
        let short = queue_check(pool, project, normal, ("short", step), "nix", seed).await?;
        let leased = lease_and_start_job(pool, worker.id, ttl).await?;
        assert_eq!(leased.job.id, short, "the long job is not aged yet");
        setup.advance(LEASE_AGING_AFTER / 4);
        succeed_leased_job(pool, worker.id, leased.job.id, leased.lease_id, ttl).await?;
        newest = Some(leased.queued_at);
    }
    let short = queue_check(pool, project, normal, ("short", step), "nix", 7).await?;
    let aged = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(aged.job.id, long);
    assert_eq!(newest, Some(aged.queued_at + LEASE_AGING_AFTER));
    succeed_leased_job(pool, worker.id, aged.job.id, aged.lease_id, ttl).await?;
    assert_eq!(lease_ready_job(pool, worker.id, ttl).await?.job.id, short);
    Ok(())
}

struct SupersededRuns(Vec<database::queries::ci_runs::SupersededRun>);

impl database::queries::ci_runs::SupersessionReporter for SupersededRuns {
    fn report(
        &mut self,
        _: &mut database::WriteConnection<'_>,
        cancelled: database::queries::ci_runs::SupersededRun,
    ) -> impl Future<Output = Result<(), database::Error>> + Send {
        self.0.push(cancelled);
        std::future::ready(Ok(()))
    }
}

async fn supersede(
    pool: &database::Pool,
    replacing_run_id: database::types::RunId,
    event_ref: &str,
    head_branch: Option<&str>,
) -> Result<Vec<database::queries::ci_runs::SupersededRun>, Box<dyn std::error::Error>> {
    let event_ref = database::types::GitRefName::try_from(event_ref)?;
    Ok(pool
        .write(async |connection| {
            let replacing = database::queries::ci_runs::get_run(connection, replacing_run_id)
                .await?
                .unwrap_or_else(|| unreachable!("replacement run exists"))
                .run;
            let update = database::queries::ci_runs::prepare_webhook_ref(
                connection,
                replacing.project_id,
                &event_ref,
                head_branch,
                replacing.head_sha,
                None,
            )
            .await?
            .unwrap_or_else(|| unreachable!("no previous SHA in this delivery"));
            let mut reporter = SupersededRuns(Vec::new());
            database::queries::ci_runs::observe_webhook_ref(
                connection,
                replacing_run_id,
                update,
                &mut reporter,
            )
            .await?;
            Ok(reporter.0)
        })
        .await?)
}

const fn push_trigger() -> database::queries::ci_runs::RunTrigger {
    database::queries::ci_runs::RunTrigger::Push { base_sha: None }
}

#[tokio::test]
async fn a_preexisting_shared_run_stays_queued_until_both_branches_move() {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await.unwrap();
    let push = database::queries::ci_runs::RunTrigger::Push { base_sha: None };
    let one = "refs/heads/one";
    let two = "refs/heads/two";
    let shared = create_triggered_run(pool, project.id, push.clone(), one, 1).await.unwrap();
    assert_eq!(supersede(pool, shared.run.id, one, None).await.unwrap(), []);
    assert_eq!(supersede(pool, shared.run.id, two, None).await.unwrap(), []);

    let next = create_triggered_run(pool, project.id, push, one, 2).await.unwrap();
    assert_eq!(supersede(pool, next.run.id, one, None).await.unwrap(), []);
    let cancelled = supersede(pool, next.run.id, two, None).await.unwrap();
    let [previous] = &cancelled[..] else { panic!("expected one superseded run") };
    assert_eq!(previous.run.run.id, shared.run.id);
}

#[tokio::test]
async fn supersede_clears_a_default_branch_backlog_larger_than_one_page()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let branch = "refs/heads/main";
    let mut backlog = Vec::new();
    for seed in 1..=65 {
        let run = create_triggered_run(pool, project.id, push_trigger(), branch, seed).await?;
        backlog.push(run.run.id);
    }
    let newest = create_triggered_run(pool, project.id, push_trigger(), branch, 66).await?;
    let cancelled = supersede(pool, newest.run.id, branch, None).await?;
    assert_eq!(cancelled.iter().map(|old| old.run.run.id).collect::<Vec<_>>(), backlog);
    let reopened = pool
        .write(async |connection| {
            database::queries::ci_runs::rerun_run(
                connection,
                backlog[0],
                database::queries::ci_runs::RerunRunMode::All,
            )
            .await
        })
        .await?;
    let database::queries::ci_runs::RerunRunOutcome::Requeued(run) = reopened else {
        panic!("expected the superseded run to reopen");
    };
    assert_eq!(run.run.lifecycle, database::queries::ci_runs::RunLifecycle::Pending);
    assert_eq!(run.run.id, backlog[0]);
    Ok(())
}

#[tokio::test]
async fn supersede_cancels_only_older_webhook_runs_on_the_given_refs() {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await.unwrap();
    let (worker, _) = pair_named_worker(pool, "solo", vec!["nix".to_owned()], 1).await.unwrap();
    let branch = "refs/heads/feat";
    let pull_request_ref = "refs/pull/7/head";
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();

    let leased = create_triggered_run(pool, project.id, push_trigger(), branch, 1).await.unwrap();
    let lease = pool
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    assert!(
        matches!(
            lease,
            database::queries::ci_runs::LeaseJobOutcome::Leased(ref job)
                if job.run.id == leased.run.id
        ),
        "{lease:?}"
    );

    let queued_push =
        create_triggered_run(pool, project.id, push_trigger(), branch, 2).await.unwrap();
    let pull_request = database::queries::ci_runs::RunTrigger::PullRequest {
        sender_is_bot: None,
        base_sha: database::types::Commit::try_from("9".repeat(40)).unwrap(),
        pr_number: database::types::PositiveInteger::try_from(7).unwrap(),
    };
    let queued_pull_request =
        create_triggered_run(pool, project.id, pull_request, pull_request_ref, 3).await.unwrap();
    let manual = database::queries::ci_runs::RunTrigger::Manual {
        base_sha: None,
        inputs: database::types::ci::RunInputs::empty(),
    };
    let manual_run = create_triggered_run(pool, project.id, manual, branch, 4).await.unwrap();
    let other_ref = create_triggered_run(pool, project.id, push_trigger(), "refs/heads/other", 5)
        .await
        .unwrap();
    let replacing =
        create_triggered_run(pool, project.id, push_trigger(), branch, 6).await.unwrap();
    let newer = create_triggered_run(pool, project.id, push_trigger(), branch, 7).await.unwrap();

    let superseded =
        supersede(pool, replacing.run.id, pull_request_ref, Some(branch)).await.unwrap();
    let superseded_ids: Vec<_> = superseded.iter().map(|cancelled| cancelled.run.run.id).collect();
    assert_eq!(superseded_ids, [leased.run.id, queued_push.run.id, queued_pull_request.run.id]);
    for cancelled in &superseded {
        let database::queries::ci_runs::RunLifecycle::Cancelled { started_at, .. } =
            cancelled.run.run.lifecycle
        else {
            panic!("expected a superseded run, got {cancelled:?}");
        };
        assert_eq!(cancelled.run.run.lifecycle.superseded_by(), Some(replacing.run.id));
        assert_eq!(started_at.is_some(), cancelled.run.run.id == leased.run.id);
        assert_eq!(cancelled.newly_cancelled, cancelled.run.jobs);
        let [ref job] = cancelled.newly_cancelled[..] else {
            panic!("expected one cancelled job, got {cancelled:?}");
        };
        let database::queries::ci_runs::JobLifecycle::Cancelled {
            summary_markdown: Some(ref summary),
            ..
        } = job.lifecycle
        else {
            panic!("expected a cancelled job with a summary, got {job:?}");
        };
        assert_eq!(
            summary.as_str(),
            format!(
                "Superseded by run #{} for newer commit `{}`.",
                *replacing.run.id,
                replacing.run.head_sha.as_str()
            )
        );
    }

    for (run_id, expected) in [
        (manual_run.run.id, database::types::RunState::Pending),
        (other_ref.run.id, database::types::RunState::Pending),
        (replacing.run.id, database::types::RunState::Pending),
        (newer.run.id, database::types::RunState::Pending),
    ] {
        let run = pool
            .read(async |connection| database::queries::ci_runs::get_run(connection, run_id).await)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(run.run.lifecycle.state(), expected, "run {}", *run_id);
    }
    assert_eq!(
        supersede(pool, replacing.run.id, pull_request_ref, Some(branch)).await.unwrap(),
        []
    );

    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    for (run, replacement, constraint) in [
        (queued_push.run.id, manual_run.run.id, "runs_check_supersession"),
        (queued_push.run.id, queued_push.run.id, "runs_check_supersession"),
        (newer.run.id, replacing.run.id, "runs_superseded_by"),
    ] {
        let error = client
            .execute(
                "UPDATE runs SET superseded_by_run_id = $1 WHERE id = $2",
                &[&*replacement, &*run],
            )
            .await
            .unwrap_err();
        assert_eq!(error.as_db_error().unwrap().constraint(), Some(constraint));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn supersede_racing_a_default_branch_lease_preserves_the_running_run() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let branch = "refs/heads/main";
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();

    for round in 0_usize..16 {
        let worker_name = format!("race-{round}");
        let (worker, _) =
            pair_named_worker(&setup.database, &worker_name, vec!["nix".to_owned()], 1)
                .await
                .unwrap();
        let older = create_triggered_run(
            &setup.database,
            project.id,
            push_trigger(),
            branch,
            2 * round + 1,
        )
        .await
        .unwrap();
        let replacing = create_triggered_run(
            &setup.database,
            project.id,
            push_trigger(),
            branch,
            2 * round + 2,
        )
        .await
        .unwrap();

        let barrier = tokio::sync::Barrier::new(2);
        let lease_once = async || {
            setup
                .database
                .write(async |connection| {
                    database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl)
                        .await
                })
                .await
                .unwrap()
        };
        let lease = async {
            barrier.wait().await;
            lease_once().await
        };
        let cancel = async {
            barrier.wait().await;
            supersede(&setup.database, replacing.run.id, branch, None).await.unwrap()
        };
        let (lease, superseded) = tokio::join!(lease, cancel);
        let superseded_ids: Vec<_> =
            superseded.iter().map(|cancelled| cancelled.run.run.id).collect();
        let lease = match lease {
            database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob => {
                assert_eq!(superseded_ids, [older.run.id], "round {round}: both runs locked");
                lease_once().await
            },
            outcome => outcome,
        };
        let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = lease else {
            panic!("round {round}: expected a lease after both transactions, got {lease:?}");
        };
        if leased.run.id == older.run.id {
            assert_eq!(superseded_ids, [], "round {round}: a leased run must not be cancelled");
            let leftover = setup
                .database
                .write(async |connection| {
                    database::queries::ci_runs::cancel_run(
                        connection,
                        replacing.run.id,
                        database::types::RunCancelReason::UserRequested,
                    )
                    .await
                })
                .await
                .unwrap();
            assert!(matches!(leftover, database::queries::ci_runs::CancelRunOutcome::Cancelled(_)));
        } else {
            assert_eq!(leased.run.id, replacing.run.id);
            assert_eq!(superseded_ids, [older.run.id], "round {round}");
        }
    }
}

#[tokio::test]
async fn report_run_flake_checks_requires_completed_lease_and_survives_later_completion() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) =
        pair_named_worker(&setup.database, "flake-async-worker", vec!["nix".to_owned()], 2)
            .await
            .unwrap();
    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: database::types::Commit::try_from("c".repeat(40)).unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![
            job_spec("first", database::types::JobKind::Step, vec![], 2).unwrap(),
            job_spec("last", database::types::JobKind::Step, vec!["first"], 2).unwrap(),
        ],
    };
    let created = match setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap()
    {
        database::queries::ci_runs::CreateRunOutcome::Created(created) => created,
        other => panic!("expected Created, got {other:?}"),
    };
    let run_id = created.run.id;

    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60)).unwrap();
    let leased = match setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap()
    {
        database::queries::ci_runs::LeaseJobOutcome::Leased(leased) => leased,
        other => panic!("expected Leased, got {other:?}"),
    };
    let renewed = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker.id,
                leased.job.id,
                leased.lease_id,
                lease_ttl,
                true,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));

    let job_id = leased.job.id;
    let lease_id = leased.lease_id;
    let report = async |worker_id, lease_id, observed| {
        setup
            .database
            .write(async move |connection| {
                database::queries::ci_runs::report_run_flake_checks(
                    connection, worker_id, job_id, lease_id, observed,
                )
                .await
            })
            .await
            .unwrap()
    };
    assert_eq!(
        report(worker.id, lease_id, true).await,
        database::queries::ci_runs::ReportRunFlakeChecksOutcome::Unchanged
    );

    let completed = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                leased.job.id,
                leased.lease_id,
                &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
                None,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(completed, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));

    let (other, _) = pair_named_worker(&setup.database, "other", Vec::new(), 1).await.unwrap();
    assert_eq!(
        report(other.id, lease_id, false).await,
        database::queries::ci_runs::ReportRunFlakeChecksOutcome::Unchanged
    );
    assert_eq!(
        report(worker.id, lease_id.next().unwrap(), false).await,
        database::queries::ci_runs::ReportRunFlakeChecksOutcome::Unchanged
    );
    let (first, second) =
        tokio::join!(report(worker.id, lease_id, true), report(worker.id, lease_id, true));
    assert_ne!(first, second, "exactly one concurrent report updates the run");
    assert_eq!(
        report(worker.id, lease_id, false).await,
        database::queries::ci_runs::ReportRunFlakeChecksOutcome::Unchanged
    );

    let retained: Option<bool> = setup
        .database
        .write(async |connection| {
            use database::Run as _;
            use diesel::expression_methods::ExpressionMethods as _;
            use diesel::query_dsl::QueryDsl as _;

            diesel::update(
                database::schema::runs::table.filter(database::schema::runs::id.eq(run_id)),
            )
            .set(database::schema::runs::root_flake_has_x86_64_linux_checks.eq(Some(false)))
            .returning(database::schema::runs::root_flake_has_x86_64_linux_checks)
            .get_one(connection)
            .await
        })
        .await
        .unwrap();
    assert_eq!(retained, Some(true), "preserve an observation across a legacy writer");
    let last = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(last) = last else {
        panic!("expected second lease");
    };
    assert_eq!(last.run.id, run_id);
    let finished = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                last.job.id,
                last.lease_id,
                &database::queries::ci_runs::JobCompletion::Failed {
                    exit_code: None,
                    summary_markdown: None,
                },
                Some(false),
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::CompleteJobOutcome::Completed { run, .. } = finished else {
        panic!("expected second completion");
    };
    assert_eq!(run.root_flake_has_x86_64_linux_checks, Some(true));

    let limit = std::num::NonZeroU16::new(10).unwrap();
    let projects = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::list_projects(connection, limit).await
        })
        .await
        .unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].last_run_has_x86_64_linux_checks, Some(true));
}

#[tokio::test]
async fn list_runs_pages_newest_first_by_id_until_the_oldest_run() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    for sha in ["a", "b", "c", "d", "e"] {
        let run_input = database::queries::ci_runs::CreateRunInput {
            project_id: project.id,
            trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
            ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
            head_sha: database::types::Commit::try_from(sha.repeat(40)).unwrap(),
            actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
            jobs: vec![job_spec("nix-eval", database::types::JobKind::NixEval, vec![], 1).unwrap()],
        };
        let created = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::create_run(connection, &run_input).await
            })
            .await
            .unwrap();
        assert!(matches!(created, database::queries::ci_runs::CreateRunOutcome::Created(_)));
    }

    let limit = std::num::NonZeroU16::new(2).unwrap();
    let mut before_id = None;
    let mut pages: Vec<Vec<database::types::RunId>> = Vec::new();
    for _ in 0..4 {
        let page = setup
            .database
            .read(async |connection| {
                database::queries::ci_runs::list_runs(
                    connection,
                    &database::queries::ci_runs::RunListFilters::default(),
                    before_id,
                    limit,
                )
                .await
            })
            .await
            .unwrap();
        pages.push(page.rows().iter().map(|run| run.id).collect());
        before_id = page.more_after().map(|run| run.id);
        if before_id.is_none() {
            break;
        }
    }
    let page_sizes: Vec<usize> = pages.iter().map(Vec::len).collect();
    assert_eq!(page_sizes, vec![2, 2, 1]);
    let all: Vec<database::types::RunId> = pages.concat();
    let mut sorted = all.clone();
    sorted.sort_by(|left, right| right.cmp(left));
    sorted.dedup();
    assert_eq!(all, sorted, "pages run newest first with no repeats or gaps");

    let other_filters = database::queries::ci_runs::RunListFilters {
        project_id: Some(database::types::ProjectId::try_from(*project.id + 1).unwrap()),
        ..Default::default()
    };
    let other = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::list_runs(connection, &other_filters, None, limit).await
        })
        .await
        .unwrap();
    assert_eq!(other.rows().len(), 0);
    assert!(other.more_after().is_none());
}

#[tokio::test]
async fn list_runs_filters_by_state_ref_trigger_actor_and_sha_prefix_with_cursor_paging() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let specs = [
        (
            "refs/heads/main",
            "deadbeef00000000000000000000000000000001",
            "alice",
            database::queries::ci_runs::RunTrigger::Push { base_sha: None },
            true,
        ),
        (
            "refs/heads/main",
            "deadbeef00000000000000000000000000000002",
            "alice",
            database::queries::ci_runs::RunTrigger::Push { base_sha: None },
            true,
        ),
        (
            "refs/heads/main",
            "deadbeef00000000000000000000000000000003",
            "alice",
            database::queries::ci_runs::RunTrigger::Push { base_sha: None },
            true,
        ),
        (
            "refs/pull/12/head",
            "cafebabe00000000000000000000000000000004",
            "bob",
            database::queries::ci_runs::RunTrigger::PullRequest {
                sender_is_bot: None,
                pr_number: database::types::PositiveInteger::try_from(12).unwrap(),
                base_sha: database::types::Commit::try_from(
                    "1111111111111111111111111111111111111111",
                )
                .unwrap(),
            },
            false,
        ),
        (
            "refs/heads/main",
            "dead000000000000000000000000000000000005",
            "alice",
            database::queries::ci_runs::RunTrigger::Manual {
                base_sha: None,
                inputs: database::types::ci::RunInputs::empty(),
            },
            false,
        ),
    ];

    let mut run_ids = Vec::new();
    for (ref_name, head_sha, actor, trigger, cancel) in specs {
        let input = database::queries::ci_runs::CreateRunInput {
            project_id: project.id,
            trigger,
            ref_name: database::types::GitRefName::try_from(ref_name).unwrap(),
            head_sha: database::types::Commit::try_from(head_sha).unwrap(),
            actor: database::types::GithubActor::try_from(actor).unwrap(),
            jobs: vec![job_spec("nix-eval", database::types::JobKind::NixEval, vec![], 1).unwrap()],
        };
        let created = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::create_run(connection, &input).await
            })
            .await
            .unwrap();
        let database::queries::ci_runs::CreateRunOutcome::Created(created) = created else {
            panic!("expected created run");
        };
        let id = created.run.id;
        if cancel {
            let outcome = setup
                .database
                .write(async |connection| {
                    database::queries::ci_runs::cancel_run(
                        connection,
                        id,
                        database::types::RunCancelReason::UserRequested,
                    )
                    .await
                })
                .await
                .unwrap();
            assert!(matches!(outcome, database::queries::ci_runs::CancelRunOutcome::Cancelled(_)));
        }
        run_ids.push(id);
    }

    let combined = database::queries::ci_runs::RunListFilters {
        project_id: Some(project.id),
        state: Some(database::types::RunState::Cancelled),
        ref_name: Some(database::types::GitRefName::try_from("refs/heads/main").unwrap()),
        trigger_event: Some(database::types::RunTriggerEvent::Push),
        actor: Some(database::types::GithubActor::try_from("alice").unwrap()),
        head_sha: Some(database::types::CommitPrefix::new("deadbeef").unwrap()),
    };
    let page_limit = std::num::NonZeroU16::new(2).unwrap();
    let first = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::list_runs(connection, &combined, None, page_limit).await
        })
        .await
        .unwrap();
    let first_ids: Vec<database::types::RunId> = first.rows().iter().map(|run| run.id).collect();
    assert_eq!(first_ids, vec![run_ids[2], run_ids[1]]);
    let cursor = first.more_after().map(|run| run.id);
    assert_eq!(cursor, Some(run_ids[1]));

    let second = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::list_runs(connection, &combined, cursor, page_limit).await
        })
        .await
        .unwrap();
    let second_ids: Vec<database::types::RunId> = second.rows().iter().map(|run| run.id).collect();
    assert_eq!(second_ids, vec![run_ids[0]]);
    assert!(second.more_after().is_none());

    let pr_filter = database::queries::ci_runs::RunListFilters {
        trigger_event: Some(database::types::RunTriggerEvent::PullRequest),
        actor: Some(database::types::GithubActor::try_from("bob").unwrap()),
        head_sha: Some(
            database::types::CommitPrefix::new("cafebabe00000000000000000000000000000004").unwrap(),
        ),
        ..Default::default()
    };
    let pr_page = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::list_runs(connection, &pr_filter, None, page_limit).await
        })
        .await
        .unwrap();
    let pr_ids: Vec<database::types::RunId> = pr_page.rows().iter().map(|run| run.id).collect();
    assert_eq!(pr_ids, vec![run_ids[3]]);
    assert!(pr_page.more_after().is_none());
}

#[tokio::test]
async fn infra_failure_requeues_within_max_attempts_and_terminates_as_worker_lost_after_limit() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) = pair_named_worker(&setup.database, "infra-worker", vec!["nix".to_owned()], 2)
        .await
        .unwrap();
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60)).unwrap();

    let create_input = |head_sha: &str, jobs: Vec<database::queries::ci_runs::NewJobSpec>| {
        database::queries::ci_runs::CreateRunInput {
            project_id: project.id,
            trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
            ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
            head_sha: database::types::Commit::try_from(head_sha).unwrap(),
            actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
            jobs,
        }
    };

    let run_input = create_input(
        &"a".repeat(40),
        vec![
            job_spec("build", database::types::JobKind::Step, vec![], 2).unwrap(),
            job_spec("after-build", database::types::JobKind::Step, vec!["build"], 2).unwrap(),
        ],
    );
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Created");
    };
    let build_job_id = created.jobs[0].id;

    let first_lease = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(first_lease) = first_lease else {
        panic!("expected first lease");
    };
    assert_eq!(first_lease.job.id, build_job_id);
    assert_eq!(*first_lease.job.attempt, 1);

    let infra_summary = database::types::SummaryMarkdown::try_from(
        "Infrastructure failure: Nix daemon disconnected unexpectedly".to_owned(),
    )
    .unwrap();
    let first_complete = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                first_lease.job.id,
                first_lease.lease_id,
                &database::queries::ci_runs::JobCompletion::InfraFailed {
                    summary_markdown: Some(infra_summary.clone()),
                },
                None,
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::CompleteJobOutcome::Requeued {
        job: requeued,
        run: mid_run,
        ..
    } = first_complete
    else {
        panic!("expected Requeued on attempt 1 of 2, got {first_complete:?}");
    };
    assert_eq!(requeued.lifecycle.state(), database::types::JobState::Queued);
    assert_eq!(*requeued.attempt, 1);
    assert_eq!(mid_run.lifecycle.state(), database::types::RunState::Waiting);

    let second_lease = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(second_lease) = second_lease else {
        panic!("expected second lease after infra requeue");
    };
    assert_eq!(second_lease.job.id, build_job_id);
    assert_eq!(*second_lease.job.attempt, 2);
    assert!(second_lease.lease_id.get() > first_lease.lease_id.get());

    let network_failed = database::queries::ci_runs::JobCompletion::NetworkFailed {
        summary_markdown: infra_summary.clone(),
    };
    let second_complete =
        finish_step(&setup.database, worker.id, &second_lease, network_failed.clone())
            .await
            .unwrap();
    assert!(
        matches!(second_complete, database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }),
        "{second_complete:?}"
    );
    setup.advance(std::time::Duration::from_mins(2));
    let third_lease = lease_ready_job(&setup.database, worker.id, lease_ttl).await.unwrap();
    assert_eq!(*third_lease.job.attempt, 3);
    let third_complete =
        finish_step(&setup.database, worker.id, &third_lease, network_failed).await.unwrap();
    let database::queries::ci_runs::CompleteJobOutcome::Completed {
        job: exhausted,
        run: final_run,
        cascaded,
    } = third_complete
    else {
        panic!("expected Completed after two automatic retries, got {third_complete:?}");
    };
    assert_eq!(exhausted.lifecycle.state(), database::types::JobState::WorkerLost);
    assert_eq!(final_run.lifecycle.state(), database::types::RunState::Failed);
    assert_eq!(cascaded.len(), 1);
    assert_eq!(cascaded[0].job_name.as_str(), "after-build");
    assert_eq!(cascaded[0].state, database::types::TerminalJobState::Cancelled);
    assert!(exhausted.failed_on_the_network());
    let database::queries::ci_runs::JobLifecycle::WorkerLost {
        reason: database::queries::ci_runs::WorkerLostReason::NetworkFailed { summary_markdown },
        ..
    } = exhausted.lifecycle
    else {
        panic!("expected WorkerLost NetworkFailed lifecycle");
    };
    assert_eq!(summary_markdown, infra_summary);

    let real_fail_input = create_input(
        &"b".repeat(40),
        vec![job_spec("real-fail", database::types::JobKind::Step, vec![], 3).unwrap()],
    );
    let database::queries::ci_runs::CreateRunOutcome::Created(real_fail_run) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &real_fail_input).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Created for real-fail run");
    };
    let fail_lease = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(fail_lease) = fail_lease else {
        panic!("expected lease for real-fail job");
    };
    assert_eq!(fail_lease.job.id, real_fail_run.jobs[0].id);
    assert_eq!(*fail_lease.job.attempt, 1);

    let fail_complete = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                fail_lease.job.id,
                fail_lease.lease_id,
                &database::queries::ci_runs::JobCompletion::Failed {
                    exit_code: std::num::NonZeroI32::new(1),
                    summary_markdown: None,
                },
                None,
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::CompleteJobOutcome::Completed {
        job: failed_job,
        run: failed_run,
        ..
    } = fail_complete
    else {
        panic!("expected immediate Completed on real build failure, got {fail_complete:?}");
    };
    assert_eq!(failed_job.lifecycle.state(), database::types::JobState::Failed);
    assert_eq!(*failed_job.attempt, 1);
    assert_eq!(failed_run.lifecycle.state(), database::types::RunState::Failed);
}

#[tokio::test]
async fn sum_protected_artifact_bytes_aggregates_in_sql_above_i64_max() {
    let setup = Setup::new().await;
    let initial = setup
        .database
        .read(async |connection| {
            database::queries::runs::sum_protected_artifact_bytes(connection).await
        })
        .await
        .unwrap();
    assert_eq!(initial, 0);

    let project = create_sample_project(&setup.database).await.unwrap();
    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: database::types::Commit::try_from("a".repeat(40)).unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![job_spec("step-check", database::types::JobKind::Step, Vec::new(), 1).unwrap()],
    };
    let created = match setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap()
    {
        database::queries::ci_runs::CreateRunOutcome::Created(created) => created,
        other => panic!("expected Created, got {other:?}"),
    };
    let job_id = created.jobs[0].id;
    let zero_size = database::types::NonNegativeBigint::try_from(0_i64).unwrap();
    setup
        .database
        .write(async move |connection| {
            database::queries::runs::insert_job_artifact(
                connection,
                &database::queries::runs::NewJobArtifact {
                    job_id,
                    kind: database::types::ArtifactKind::CorpusSummary,
                    relative_path: "corpus/empty.json".parse().unwrap(),
                    size_bytes: zero_size,
                    sha256: database::types::Sha256Digest::from([0x01; 32]),
                    metadata_json: serde_json::json!({}),
                },
            )
            .await?;
            Ok(())
        })
        .await
        .unwrap();
    let zero_total = setup
        .database
        .read(async |connection| {
            database::queries::runs::sum_protected_artifact_bytes(connection).await
        })
        .await
        .unwrap();
    assert_eq!(zero_total, 0);

    let corpus_size = database::types::NonNegativeBigint::try_from(i64::MAX).unwrap();
    let crash_size = database::types::NonNegativeBigint::try_from(10_000).unwrap();
    let acked_crash_size = database::types::NonNegativeBigint::try_from(500).unwrap();
    let report_size = database::types::NonNegativeBigint::try_from(700).unwrap();

    let (unacked_crash_public_id, acked_crash_public_id) = setup
        .database
        .write(async move |connection| {
            database::queries::runs::insert_job_artifact(
                connection,
                &database::queries::runs::NewJobArtifact {
                    job_id,
                    kind: database::types::ArtifactKind::CorpusSummary,
                    relative_path: "corpus/summary.json".parse().unwrap(),
                    size_bytes: corpus_size,
                    sha256: database::types::Sha256Digest::from([0x11; 32]),
                    metadata_json: serde_json::json!({}),
                },
            )
            .await?;
            let unacked = database::queries::runs::insert_job_artifact(
                connection,
                &database::queries::runs::NewJobArtifact {
                    job_id,
                    kind: database::types::ArtifactKind::Crash,
                    relative_path: "crashes/unacked".parse().unwrap(),
                    size_bytes: crash_size,
                    sha256: database::types::Sha256Digest::from([0x22; 32]),
                    metadata_json: serde_json::json!({}),
                },
            )
            .await?;
            let acked = database::queries::runs::insert_job_artifact(
                connection,
                &database::queries::runs::NewJobArtifact {
                    job_id,
                    kind: database::types::ArtifactKind::Crash,
                    relative_path: "crashes/acked".parse().unwrap(),
                    size_bytes: acked_crash_size,
                    sha256: database::types::Sha256Digest::from([0x33; 32]),
                    metadata_json: serde_json::json!({}),
                },
            )
            .await?;
            database::queries::runs::acknowledge_crash(connection, acked.public_id).await?;
            database::queries::runs::insert_job_artifact(
                connection,
                &database::queries::runs::NewJobArtifact {
                    job_id,
                    kind: database::types::ArtifactKind::MutationReport,
                    relative_path: "reports/mutants.json".parse().unwrap(),
                    size_bytes: report_size,
                    sha256: database::types::Sha256Digest::from([0x44; 32]),
                    metadata_json: serde_json::json!({}),
                },
            )
            .await?;
            Ok((unacked.public_id, acked.public_id))
        })
        .await
        .unwrap();
    assert_ne!(unacked_crash_public_id, acked_crash_public_id);

    let max_i64 = u64::try_from(i64::MAX).unwrap();
    let total = setup
        .database
        .read(async |connection| {
            database::queries::runs::sum_protected_artifact_bytes(connection).await
        })
        .await
        .unwrap();
    assert_eq!(total, max_i64 + 10_000);

    setup
        .database
        .write(async move |connection| {
            database::queries::runs::acknowledge_crash(connection, unacked_crash_public_id).await?;
            Ok(())
        })
        .await
        .unwrap();

    let after_ack = setup
        .database
        .read(async |connection| {
            database::queries::runs::sum_protected_artifact_bytes(connection).await
        })
        .await
        .unwrap();
    assert_eq!(after_ack, max_i64);
}

#[tokio::test]
async fn reconcile_git_projects_batches_multi_entry_matching_without_cross_product_false_matches() {
    let setup = Setup::new().await;
    let cross_input = database::queries::ci_projects::UpsertProjectInput {
        slug: database::types::ProjectSlug::try_from("cross").unwrap(),
        github_owner: database::types::GithubLogin::try_from("org-a").unwrap(),
        github_repo: database::types::GithubRepoName::try_from("repo-b").unwrap(),
        github_repo_id: database::types::PositiveBigint::try_from(3001).unwrap(),
        installation_id: database::types::PositiveBigint::try_from(99).unwrap(),
        create_only: false,
        default_branch: None,
        visibility: database::types::ProjectVisibility::Private,
        mode: None,
        trust_policy: database::types::ci::TrustPolicy::trusted_only(
            database::types::ci::TrustedAuthors::parse(vec!["lorenzolfm".to_owned()]).unwrap(),
        ),
        default_labels: database::types::ci::Labels::empty(),
        config_override_toml: None,
        enabled: true,
        cache_name: None,
    };
    let database::queries::ci_projects::UpsertProjectOutcome::Upserted(cross_project) = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::upsert_project(connection, &cross_input).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Upserted for cross-product neighbor");
    };

    let mut beta = declared_project("beta", "org-b", "repo-b", 3003).unwrap();
    beta.github_repo_id = database::queries::ci_projects::DeclaredGithubRepoId::Unresolved;
    let first_batch = database::queries::ci_projects::DeclaredProjects::try_new(vec![
        declared_project("alpha", "org-a", "repo-a", 3002).unwrap(),
        beta.clone(),
    ])
    .unwrap();
    let database::queries::ci_projects::ReconcileGitProjectsOutcome::Reconciled {
        upserted: first_upserted,
        disabled: first_disabled,
    } = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::reconcile_git_projects(connection, &first_batch).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Reconciled for first batch");
    };
    assert_eq!(first_upserted.len(), 2);
    assert_eq!(first_disabled.len(), 0);
    let alpha_id = first_upserted[0].id;
    let beta_id = first_upserted[1].id;
    assert_ne!(alpha_id, cross_project.id);
    assert_ne!(beta_id, cross_project.id);

    let second_batch = database::queries::ci_projects::DeclaredProjects::try_new(vec![
        declared_project("alpha-renamed", "org-a", "repo-a-renamed", 3002).unwrap(),
        beta,
    ])
    .unwrap();
    let database::queries::ci_projects::ReconcileGitProjectsOutcome::Reconciled {
        upserted: second_upserted,
        disabled: second_disabled,
    } = setup
        .database
        .write(async |connection| {
            database::queries::ci_projects::reconcile_git_projects(connection, &second_batch).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Reconciled for second batch");
    };
    assert_eq!(second_upserted.len(), 2);
    assert_eq!(second_disabled.len(), 0);
    assert_eq!(second_upserted[0].id, alpha_id);
    assert_eq!(second_upserted[0].slug.as_str(), "alpha-renamed");
    assert_eq!(second_upserted[1].id, beta_id);
    assert_eq!(second_upserted[1].github_repo_id, None);

    let unchanged_cross = setup
        .database
        .read(async |connection| {
            database::queries::ci_projects::get_project(connection, cross_project.id).await
        })
        .await
        .unwrap();
    assert!(!unchanged_cross.managed_in_git);
    assert!(unchanged_cross.enabled);
}

#[tokio::test]
async fn run_check_run_id_can_be_recorded_even_after_run_succeeds() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) =
        pair_named_worker(&setup.database, "run-check-worker", vec!["nix".to_owned()], 2)
            .await
            .unwrap();
    let created = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(
                connection,
                &database::queries::ci_runs::CreateRunInput {
                    project_id: project.id,
                    trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
                    ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
                    head_sha: database::types::Commit::try_from("e".repeat(40)).unwrap(),
                    actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
                    jobs: vec![
                        job_spec("nix-eval", database::types::JobKind::NixEval, vec![], 1).unwrap(),
                    ],
                },
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = created else {
        panic!("expected Created");
    };
    let run_id = created.run.id;
    let job_id = created.jobs[0].id;
    let ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60)).unwrap();

    let leased = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = leased else {
        panic!("expected Leased");
    };
    assert!(leased.run_started);
    let lease_id = match leased.job.lifecycle {
        database::queries::ci_runs::JobLifecycle::Leased { lease_id, .. } => lease_id,
        other => panic!("expected Leased lifecycle, got {other:?}"),
    };

    let renewed = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection, worker.id, job_id, lease_id, ttl, true,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));

    let completed = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                job_id,
                lease_id,
                &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
                None,
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::CompleteJobOutcome::Completed { run, .. } = completed else {
        panic!("expected Completed");
    };
    assert_eq!(run.lifecycle.state(), database::types::RunState::Succeeded);

    let check_run_id = database::types::PositiveBigint::try_from(777).unwrap();
    let first = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::set_run_github_check_run_id(
                connection,
                run_id,
                check_run_id,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(first, database::queries::ci_runs::SetCheckRunIdOutcome::Updated);

    let second = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::set_run_github_check_run_id(
                connection,
                run_id,
                database::types::PositiveBigint::try_from(888).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(second, database::queries::ci_runs::SetCheckRunIdOutcome::AlreadySet(check_run_id));

    let context = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::get_run_check_context(connection, run_id).await
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(context.run.github_check_run_id, Some(check_run_id));
    assert_eq!(context.jobs.len(), 1);
}

#[tokio::test]
async fn report_eval_jobs_is_idempotent_on_exact_retry_and_rejects_reserved_all() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) =
        pair_named_worker(&setup.database, "idempotent-eval-worker", vec!["nix".to_owned()], 2)
            .await
            .unwrap();
    let created = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(
                connection,
                &database::queries::ci_runs::CreateRunInput {
                    project_id: project.id,
                    trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
                    ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
                    head_sha: database::types::Commit::try_from("f".repeat(40)).unwrap(),
                    actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
                    jobs: vec![
                        job_spec("nix-eval", database::types::JobKind::NixEval, vec![], 1).unwrap(),
                    ],
                },
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = created else {
        panic!("expected Created");
    };
    let eval_job_id = created.jobs[0].id;
    let ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60)).unwrap();

    let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, ttl).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Leased");
    };
    let database::queries::ci_runs::JobLifecycle::Leased { lease_id, .. } = leased.job.lifecycle
    else {
        panic!("expected Leased lifecycle");
    };
    assert!(matches!(
        setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::renew_lease(
                    connection,
                    worker.id,
                    eval_job_id,
                    lease_id,
                    ttl,
                    true,
                )
                .await
            })
            .await
            .unwrap(),
        database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }
    ));

    let reserved = vec![job_spec("all", database::types::JobKind::Step, vec![], 1).unwrap()];
    let reserved_outcome = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::report_eval_jobs(
                connection,
                worker.id,
                eval_job_id,
                lease_id,
                None,
                &reserved,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(reserved_outcome, database::queries::ci_runs::ReportEvalJobsOutcome::InvalidDag);

    let batch = vec![
        job_spec("fmtRust", database::types::JobKind::NixBuild, vec![], 1).unwrap(),
        job_spec("lint", database::types::JobKind::Step, vec!["fmtRust"], 1).unwrap(),
    ];
    let first = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::report_eval_jobs(
                connection,
                worker.id,
                eval_job_id,
                lease_id,
                None,
                &batch,
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::ReportEvalJobsOutcome::Inserted { jobs: first_jobs, .. } =
        first
    else {
        panic!("expected Inserted, got {first:?}");
    };

    let retry = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::report_eval_jobs(
                connection,
                worker.id,
                eval_job_id,
                lease_id,
                None,
                &batch,
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::ReportEvalJobsOutcome::AlreadyReported {
        jobs: retry_jobs, ..
    } = retry
    else {
        panic!("expected AlreadyReported on exact retry, got {retry:?}");
    };
    assert_eq!(retry_jobs.len(), first_jobs.len());
    assert_eq!(
        retry_jobs.iter().map(|job| job.id).collect::<Vec<_>>(),
        first_jobs.iter().map(|job| job.id).collect::<Vec<_>>()
    );

    let conflicting = vec![
        job_spec("fmtRust", database::types::JobKind::Step, vec![], 1).unwrap(),
        job_spec("lint", database::types::JobKind::Step, vec!["fmtRust"], 1).unwrap(),
    ];
    let conflict = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::report_eval_jobs(
                connection,
                worker.id,
                eval_job_id,
                lease_id,
                None,
                &conflicting,
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::ReportEvalJobsOutcome::DifferentJobs(difference) = conflict
    else {
        panic!("expected DifferentJobs, got {conflict:?}");
    };
    assert_eq!(difference.to_string(), "`fmtRust` is a step and was a nix_build");
}

async fn start_evaluation(
    pool: &database::Pool,
    worker: database::types::WorkerId,
) -> Result<Box<database::queries::ci_runs::LeasedJob>, Box<dyn std::error::Error>> {
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))?;
    let lane = database::queries::ci_runs::LeaseRequestLane::NixEval;
    let outcome = lease_in_lane(pool, worker, ttl, lane).await?;
    let database::queries::ci_runs::LeaseJobOutcome::Leased(eval) = outcome else {
        return Err(format!("expected a lease, got {outcome:?}").into());
    };
    start_leased_job(pool, worker, &eval, ttl).await?;
    Ok(eval)
}

async fn report_evaluation(
    pool: &database::Pool,
    worker: database::types::WorkerId,
    eval: &database::queries::ci_runs::LeasedJob,
    jobs: &[database::queries::ci_runs::NewJobSpec],
) -> Result<database::queries::ci_runs::ReportEvalJobsOutcome, database::Error> {
    pool.write(async |connection| {
        database::queries::ci_runs::report_eval_jobs(
            connection,
            worker,
            eval.job.id,
            eval.lease_id,
            None,
            jobs,
        )
        .await
    })
    .await
}

#[tokio::test]
async fn an_evaluation_repeated_on_another_worker_keeps_the_first_jobs_and_their_cache_status()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (first, _) = pair_named_worker(pool, "first", vec!["nix".to_owned()], 2).await?;
    let (second, _) = pair_named_worker(pool, "second", vec!["nix".to_owned()], 2).await?;
    let eval = job_spec("nix-eval", database::types::JobKind::NixEval, vec![], 3)?;
    let run = create_run_with_jobs(pool, project.id, 1, vec![eval]).await?;
    setup.advance(std::time::Duration::from_secs(1));

    let jobs = |statuses: [&str; 2], needs| -> Result<Vec<_>, Box<dyn std::error::Error>> {
        Ok(vec![
            nix_build_spec("lint", Some(statuses[0]), Some(false))?,
            nix_build_spec("release-eval", Some(statuses[1]), Some(false))?,
            ci_step("release", needs, 1, serde_json::json!({}))?,
        ])
    };
    let eval = start_evaluation(pool, first.id).await?;
    let before = jobs(["not_built", "cached"], vec!["lint", "release-eval"])?;
    let reported = report_evaluation(pool, first.id, &eval, &before).await?;
    let database::queries::ci_runs::ReportEvalJobsOutcome::Inserted { jobs: stored, .. } = reported
    else {
        return Err(format!("expected Inserted, got {reported:?}").into());
    };
    let lost = database::queries::ci_runs::JobCompletion::InfraFailed { summary_markdown: None };
    let requeued = finish_step(pool, first.id, &eval, lost).await?;
    assert!(matches!(requeued, database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }));
    setup.advance(std::time::Duration::from_secs(1));

    let eval = start_evaluation(pool, second.id).await?;
    let mut now = jobs(["cached", "local"], vec!["release-eval", "lint"])?;
    now[0].reuse_key = Some(database::types::Sha256Digest::try_from(vec![7; 32])?);
    let reported = report_evaluation(pool, second.id, &eval, &now).await?;
    let database::queries::ci_runs::ReportEvalJobsOutcome::AlreadyReported { jobs: kept, .. } =
        reported
    else {
        return Err(format!("expected AlreadyReported, got {reported:?}").into());
    };
    assert_eq!(kept, stored);
    for (job, spec) in kept.iter().zip(&before) {
        assert_eq!(job.spec_json, spec.spec_json);
    }

    let succeeded = database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None };
    drop(finish_step(pool, second.id, &eval, succeeded.clone()).await?);
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))?;
    for _ in &kept {
        let leased = lease_and_start_job(pool, second.id, ttl).await?;
        drop(finish_step(pool, second.id, &leased, succeeded.clone()).await?);
    }
    let finished = read_run(pool, run.run.id).await?;
    assert_eq!(finished.jobs.len(), 4);
    assert_eq!(finished.run.lifecycle.state(), database::types::RunState::Succeeded);
    Ok(())
}

#[tokio::test]
async fn a_repeated_evaluation_with_other_jobs_is_refused_with_the_first_difference()
-> Result<(), Box<dyn std::error::Error>> {
    type Change = fn(
        &mut Vec<database::queries::ci_runs::NewJobSpec>,
    ) -> Result<(), Box<dyn std::error::Error>>;

    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "worker", vec!["nix".to_owned()], 2).await?;
    let eval = job_spec("nix-eval", database::types::JobKind::NixEval, vec![], 1)?;
    let run = create_run_with_jobs(pool, project.id, 1, vec![eval]).await?;
    setup.advance(std::time::Duration::from_secs(1));

    let mut deploy = ci_step("deploy", vec!["test"], 1, serde_json::json!({}))?;
    deploy.required_labels =
        database::types::ci::Labels::parse(vec!["nix".to_owned(), "big".to_owned()])?;
    let jobs = vec![
        nix_build_spec("lint", Some("local"), Some(false))?,
        nix_build_spec("test", Some("local"), Some(false))?,
        deploy,
    ];
    let eval = start_evaluation(pool, worker.id).await?;
    let reported = report_evaluation(pool, worker.id, &eval, &jobs).await?;
    assert!(matches!(reported, database::queries::ci_runs::ReportEvalJobsOutcome::Inserted { .. }));
    let stored = read_run(pool, run.run.id).await?;

    let cases: [(&str, Change); 11] = [
        ("`deploy` no longer depends on `test`", |jobs| {
            jobs[2].depends_on = database::types::ci::JobDependencies::empty();
            Ok(())
        }),
        ("`deploy` now depends on `lint`", |jobs| {
            let needs = vec!["lint".to_owned(), "test".to_owned()];
            jobs[2].depends_on = database::types::ci::JobDependencies::parse(needs, &jobs[2].name)?;
            Ok(())
        }),
        ("`lint` needs aarch64 and needed x86_64", |jobs| {
            jobs[0].required_arch = database::types::WorkerArch::Aarch64;
            Ok(())
        }),
        ("`lint` now requires the label `big`", |jobs| {
            jobs[0].required_labels = database::types::ci::Labels::parse(vec!["big".to_owned()])?;
            Ok(())
        }),
        ("`deploy` no longer requires the label `big`", |jobs| {
            jobs[2].required_labels = database::types::ci::Labels::empty();
            Ok(())
        }),
        ("`test` has another `rebuild`", |jobs| {
            jobs[1] = nix_build_spec("test", Some("cached"), Some(true))?;
            Ok(())
        }),
        ("`deploy` has another `allow_failure`", |jobs| {
            let spec = serde_json::json!({ "ci_toml_step": "deploy", "allow_failure": true });
            jobs[2].spec_json = database::types::ci::JobSpecJson::try_new(spec)?;
            Ok(())
        }),
        ("`deploy` has another `max_attempts`", |jobs| {
            jobs[2].max_attempts = database::types::ci::MaxAttempts::try_new(2)?;
            Ok(())
        }),
        ("`lint` is missing", |jobs| {
            jobs.remove(0);
            Ok(())
        }),
        ("`docs` is new", |jobs| {
            jobs.push(nix_build_spec("docs", None, None)?);
            Ok(())
        }),
        ("`docs` is new", |jobs| {
            *jobs = vec![nix_build_spec("docs", None, None)?];
            Ok(())
        }),
    ];
    for (expected, change) in cases {
        let mut changed = jobs.clone();
        change(&mut changed)?;
        let reported = report_evaluation(pool, worker.id, &eval, &changed).await?;
        let database::queries::ci_runs::ReportEvalJobsOutcome::DifferentJobs(difference) = reported
        else {
            return Err(format!("{expected}: expected DifferentJobs, got {reported:?}").into());
        };
        assert_eq!(difference.to_string(), expected);
    }
    assert_eq!(read_run(pool, run.run.id).await?, stored);

    let twice = [jobs[0].clone(), jobs[0].clone()];
    let reported = report_evaluation(pool, worker.id, &eval, &twice).await?;
    assert_eq!(reported, database::queries::ci_runs::ReportEvalJobsOutcome::InvalidDag);
    let reported = report_evaluation(pool, worker.id, &eval, &jobs).await?;
    assert!(matches!(
        reported,
        database::queries::ci_runs::ReportEvalJobsOutcome::AlreadyReported { .. }
    ));
    Ok(())
}

#[tokio::test]
async fn a_repeated_evaluation_does_not_miss_jobs_that_it_never_reported()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "worker", vec!["nix".to_owned()], 2).await?;
    let eval = |name| job_spec(name, database::types::JobKind::NixEval, vec![], 1);
    let smoke = job_spec("smoke", database::types::JobKind::Step, vec!["right"], 1)?;

    for (seed, evaluations) in [(1, vec!["right"]), (2, vec!["left", "right"])] {
        let mut jobs = evaluations.iter().map(|name| eval(name)).collect::<Result<Vec<_>, _>>()?;
        jobs.push(smoke.clone());
        create_run_with_jobs(pool, project.id, seed, jobs).await?;
        for name in evaluations {
            setup.advance(std::time::Duration::from_secs(1));
            let leased = start_evaluation(pool, worker.id).await?;
            assert_eq!(leased.job.name.as_str(), name);
            let jobs = [nix_build_spec(&format!("{name}-test"), Some("local"), Some(false))?];
            let reported = report_evaluation(pool, worker.id, &leased, &jobs).await?;
            assert!(matches!(
                reported,
                database::queries::ci_runs::ReportEvalJobsOutcome::Inserted { .. }
            ));
            let reported = report_evaluation(pool, worker.id, &leased, &jobs).await?;
            assert!(matches!(
                reported,
                database::queries::ci_runs::ReportEvalJobsOutcome::AlreadyReported { ref jobs, .. }
                    if jobs.len() == 1
            ));
            let succeeded =
                database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None };
            drop(finish_step(pool, worker.id, &leased, succeeded).await?);
        }
    }
    Ok(())
}

#[tokio::test]
async fn count_overdue_job_leases_handles_empty_boundary_and_stopping_states() {
    let setup = Setup::new().await;
    let threshold =
        database::queries::metrics::OverdueAfter::new(std::time::Duration::from_secs(60));
    let empty = setup
        .database
        .read(async |connection| {
            database::queries::metrics::count_overdue_job_leases(connection, threshold).await
        })
        .await
        .unwrap();
    assert_eq!(empty, database::queries::metrics::OverdueJobLeases::None);

    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) =
        pair_named_worker(&setup.database, "overdue-boundary-worker", vec![], 4).await.unwrap();
    let new_run = database::queries::runs::NewRun {
        project_id: project.id,
        trigger_event: database::types::RunTriggerEvent::Manual,
        ref_name: "refs/heads/main".parse().unwrap(),
        head_sha: "4".repeat(40).parse().unwrap(),
        base_sha: None,
        pr_number: None,
        actor: "lorenzolfm".parse().unwrap(),
    };
    let job_id = setup
        .database
        .write(async |connection| {
            let run = database::queries::runs::insert_run(connection, &new_run).await?;
            let job = database::queries::runs::NewJob {
                run_id: run.id,
                target_id: None,
                name: "fuzz-job".parse().unwrap(),
                kind: database::types::JobKind::Fuzz,
                depends_on: Vec::new(),
                required_arch: database::types::WorkerArch::X86_64,
                required_labels: Vec::new(),
                spec_json: serde_json::json!({}),
                max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
            };
            let inserted = database::queries::runs::insert_jobs(connection, &[job]).await?;
            Ok(inserted[0].id)
        })
        .await
        .unwrap();
    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    client
        .batch_execute(&format!(
            "UPDATE jobs
                SET state = 'leased', worker_id = {}, lease_id = 1, attempt = 1,
                    lease_expires_at = created_at + INTERVAL '30 seconds', updated_at = created_at
              WHERE id = {};
             UPDATE jobs
                SET state = 'running', started_at = created_at, updated_at = created_at
              WHERE id = {};",
            *worker.id, *job_id, *job_id
        ))
        .await
        .unwrap();

    setup.advance(std::time::Duration::from_secs(30));
    let ticked = setup
        .database
        .write(async |connection| {
            database::queries::runs::tick_expired_batch_jobs(
                connection,
                std::time::Duration::from_secs(30),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(ticked.moved_to_stopping, 1);

    setup.advance(std::time::Duration::from_secs(90));
    let at_boundary = setup
        .database
        .read(async |connection| {
            database::queries::metrics::count_overdue_job_leases(connection, threshold).await
        })
        .await
        .unwrap();
    assert_eq!(at_boundary, database::queries::metrics::OverdueJobLeases::None);

    setup.advance(std::time::Duration::from_micros(1));
    let one_micro_past = setup
        .database
        .read(async |connection| {
            database::queries::metrics::count_overdue_job_leases(connection, threshold).await
        })
        .await
        .unwrap();
    assert_eq!(
        one_micro_past,
        database::queries::metrics::OverdueJobLeases::Some {
            count: std::num::NonZeroU64::new(1).unwrap(),
            oldest_overdue_seconds: 60,
        }
    );

    setup.advance(std::time::Duration::from_secs(1));
    let past_boundary = setup
        .database
        .read(async |connection| {
            database::queries::metrics::count_overdue_job_leases(connection, threshold).await
        })
        .await
        .unwrap();
    assert_eq!(
        past_boundary,
        database::queries::metrics::OverdueJobLeases::Some {
            count: std::num::NonZeroU64::new(1).unwrap(),
            oldest_overdue_seconds: 61,
        }
    );
}

#[tokio::test]
async fn release_lease_requeues_final_attempt_leased_and_running_jobs_and_bounds_at_cap() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) =
        pair_named_worker(&setup.database, "shutdown-worker", vec!["nix".to_owned()], 2)
            .await
            .unwrap();
    let ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60)).unwrap();

    let created = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(
                connection,
                &database::queries::ci_runs::CreateRunInput {
                    project_id: project.id,
                    trigger: database::queries::ci_runs::RunTrigger::Manual {
                        base_sha: None,
                        inputs: database::types::ci::RunInputs::empty(),
                    },
                    ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
                    head_sha: database::types::Commit::try_from(
                        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    )
                    .unwrap(),
                    actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
                    jobs: vec![
                        job_spec("final-attempt", database::types::JobKind::Step, vec![], 1)
                            .unwrap(),
                        job_spec("multi-attempt", database::types::JobKind::Step, vec![], 3)
                            .unwrap(),
                    ],
                },
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = created else {
        panic!("expected Created run");
    };
    let final_job_id =
        created.jobs.iter().find(|job| job.name.as_str() == "final-attempt").unwrap().id;

    let lease1 = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(lease1) = lease1 else {
        panic!("expected first lease");
    };
    assert_eq!(lease1.job.id, final_job_id);
    assert_eq!(*lease1.job.attempt, 1);
    assert_eq!(lease1.job.max_attempts.get(), 1);

    let released_leased = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::release_lease(
                connection,
                worker.id,
                lease1.job.id,
                lease1.lease_id,
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { job, run, retried } =
        released_leased
    else {
        panic!("expected Requeued for Leased job, got {released_leased:?}");
    };
    assert!(retried.is_some(), "ConsumeAttempt must return a RetriedAttempt");
    assert_eq!(job.lifecycle.state(), database::types::JobState::Queued);
    assert_eq!(*job.attempt, 1);
    assert_eq!(job.max_attempts.get(), 2);
    assert_eq!(run.lifecycle.state(), database::types::RunState::Waiting);

    let stale = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::release_lease(
                connection,
                worker.id,
                lease1.job.id,
                lease1.lease_id,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(stale, database::queries::ci_runs::ReleaseLeaseOutcome::StaleLease);

    let lease2 = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(lease2) = lease2 else {
        panic!("expected second lease");
    };
    assert_eq!(lease2.job.id, final_job_id);
    assert_eq!(*lease2.job.attempt, 2);
    assert_eq!(lease2.job.max_attempts.get(), 2);

    let renewed = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker.id,
                lease2.job.id,
                lease2.lease_id,
                ttl,
                true,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));

    let released_running = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::release_lease(
                connection,
                worker.id,
                lease2.job.id,
                lease2.lease_id,
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { job, .. } = released_running
    else {
        panic!("expected Requeued for Running job, got {released_running:?}");
    };
    assert_eq!(job.lifecycle.state(), database::types::JobState::Queued);
    assert_eq!(*job.attempt, 2);
    assert_eq!(job.max_attempts.get(), 3);

    let lease3 = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(lease3) = lease3 else {
        panic!("expected third lease");
    };
    assert_eq!(lease3.job.id, final_job_id);
    assert_eq!(*lease3.job.attempt, 3);
    assert_eq!(lease3.job.max_attempts.get(), 3);

    let renewed3 = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker.id,
                lease3.job.id,
                lease3.lease_id,
                ttl,
                true,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(renewed3, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));

    let completed = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                lease3.job.id,
                lease3.lease_id,
                &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
                None,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(completed, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));

    let multi_lease = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, ttl).await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(multi_lease) = multi_lease else {
        panic!("expected multi-attempt lease");
    };
    assert_eq!(multi_lease.job.name.as_str(), "multi-attempt");
    assert_eq!(*multi_lease.job.attempt, 1);
    assert_eq!(multi_lease.job.max_attempts.get(), 3);

    let multi_released = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::release_lease(
                connection,
                worker.id,
                multi_lease.job.id,
                multi_lease.lease_id,
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { job: multi_job, .. } =
        multi_released
    else {
        panic!("expected multi-attempt requeue");
    };
    assert_eq!(multi_job.max_attempts.get(), 3);

    let capped_run = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(
                connection,
                &database::queries::ci_runs::CreateRunInput {
                    project_id: project.id,
                    trigger: database::queries::ci_runs::RunTrigger::Manual {
                        base_sha: None,
                        inputs: database::types::ci::RunInputs::empty(),
                    },
                    ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
                    head_sha: database::types::Commit::try_from(
                        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                    )
                    .unwrap(),
                    actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
                    jobs: vec![
                        job_spec("capped", database::types::JobKind::Step, vec![], 100).unwrap(),
                    ],
                },
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::CreateRunOutcome::Created(capped_run) = capped_run else {
        panic!("expected Created capped run");
    };
    let capped_id = capped_run.jobs[0].id;
    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    client
        .batch_execute(&format!(
            "UPDATE runs
                SET state = 'running', started_at = created_at, version = version + 1,
                    updated_at = created_at
              WHERE id = {};
             DO $$
             DECLARE
               i SMALLINT;
             BEGIN
               FOR i IN 1..99 LOOP
                 UPDATE jobs
                    SET state = 'leased', worker_id = {}, lease_id = i, attempt = i,
                        lease_expires_at = created_at + INTERVAL '60 seconds',
                        updated_at = created_at
                  WHERE id = {};
                 UPDATE jobs
                    SET state = 'queued', worker_id = NULL, lease_expires_at = NULL,
                        updated_at = created_at
                  WHERE id = {};
               END LOOP;
               UPDATE jobs
                  SET state = 'leased', worker_id = {}, lease_id = 100, attempt = 100,
                      lease_expires_at = created_at + INTERVAL '60 seconds',
                      updated_at = created_at
                WHERE id = {};
             END $$;",
            *capped_run.run.id, *worker.id, *capped_id, *capped_id, *worker.id, *capped_id
        ))
        .await
        .unwrap();

    let capped_release = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::release_lease(
                connection,
                worker.id,
                capped_id,
                database::types::LeaseId::try_from(100_i64).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    let database::queries::ci_runs::ReleaseLeaseOutcome::WorkerLost { job, run, .. } =
        capped_release
    else {
        panic!("expected WorkerLost when release reaches max_attempts cap, got {capped_release:?}");
    };
    assert_eq!(job.lifecycle.state(), database::types::JobState::WorkerLost);
    assert_eq!(run.lifecycle.state(), database::types::RunState::Failed);
}

#[tokio::test]
async fn rerun_job_requeues_transitive_dependents_and_waits_for_diamond_parents() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) =
        pair_named_worker(&setup.database, "dag-worker", vec!["nix".to_owned()], 4).await.unwrap();
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();
    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: database::types::Commit::try_from("e".repeat(40)).unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![
            job_spec("left", database::types::JobKind::NixEval, vec![], 1).unwrap(),
            job_spec("right", database::types::JobKind::NixEval, vec![], 1).unwrap(),
            job_spec("build", database::types::JobKind::NixBuild, vec!["left"], 1).unwrap(),
            job_spec("test", database::types::JobKind::Step, vec!["build"], 1).unwrap(),
            job_spec("join", database::types::JobKind::Step, vec!["left", "right"], 1).unwrap(),
        ],
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Created");
    };
    let left_id = created.jobs[0].id;
    let right_id = created.jobs[1].id;

    for _ in 0..2 {
        let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
            })
            .await
            .unwrap()
        else {
            panic!("expected root job leased");
        };
        let completed = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::complete_job(
                    connection,
                    worker.id,
                    leased.job.id,
                    leased.lease_id,
                    &database::queries::ci_runs::JobCompletion::Failed {
                        exit_code: std::num::NonZeroI32::new(1),
                        summary_markdown: None,
                    },
                    None,
                )
                .await
            })
            .await
            .unwrap();
        assert!(matches!(
            completed,
            database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
        ));
    }

    let rerun_left = setup
        .database
        .write(async |connection| database::queries::ci_runs::rerun_job(connection, left_id).await)
        .await
        .unwrap();
    assert!(matches!(rerun_left, database::queries::ci_runs::RerunJobOutcome::Requeued { .. }));

    let after_left = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::get_run(connection, created.run.id).await
        })
        .await
        .unwrap()
        .unwrap();
    let state_of = |name: &str| {
        after_left.jobs.iter().find(|job| job.name.as_str() == name).unwrap().lifecycle.state()
    };
    assert_eq!(state_of("left"), database::types::JobState::Queued);
    assert_eq!(state_of("build"), database::types::JobState::Queued);
    assert_eq!(state_of("test"), database::types::JobState::Queued);
    assert_eq!(state_of("right"), database::types::JobState::Failed);
    assert_eq!(state_of("join"), database::types::JobState::Cancelled);

    let rerun_right = setup
        .database
        .write(async |connection| database::queries::ci_runs::rerun_job(connection, right_id).await)
        .await
        .unwrap();
    assert!(matches!(rerun_right, database::queries::ci_runs::RerunJobOutcome::Requeued { .. }));

    let after_right = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::get_run(connection, created.run.id).await
        })
        .await
        .unwrap()
        .unwrap();
    for job in &after_right.jobs {
        assert_eq!(
            job.lifecycle.state(),
            database::types::JobState::Queued,
            "job {}",
            job.name.as_str(),
        );
    }
}

#[tokio::test]
async fn rerun_run_failed_only_and_all_reopen_runs_and_enforce_guards() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) = pair_named_worker(&setup.database, "rerun-worker", vec!["nix".to_owned()], 4)
        .await
        .unwrap();
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();
    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: database::types::Commit::try_from("f".repeat(40)).unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![
            job_spec("lint", database::types::JobKind::Step, vec![], 1).unwrap(),
            job_spec("eval", database::types::JobKind::NixEval, vec![], 1).unwrap(),
            job_spec("build", database::types::JobKind::NixBuild, vec!["eval"], 1).unwrap(),
            job_spec("test", database::types::JobKind::Step, vec!["build"], 1).unwrap(),
        ],
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Created");
    };
    let run_id = created.run.id;

    let missing = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::rerun_run(
                connection,
                database::types::RunId::try_from(999_999_i64).unwrap(),
                database::queries::ci_runs::RerunRunMode::All,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(missing, database::queries::ci_runs::RerunRunOutcome::NotFound);

    let active = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::rerun_run(
                connection,
                run_id,
                database::queries::ci_runs::RerunRunMode::All,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(active, database::queries::ci_runs::RerunRunOutcome::RunActive);

    for _ in 0..2 {
        let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
            })
            .await
            .unwrap()
        else {
            panic!("expected job leased");
        };
        let completion = if leased.job.name.as_str() == "lint" {
            let renewed = setup
                .database
                .write(async |connection| {
                    database::queries::ci_runs::renew_lease(
                        connection,
                        worker.id,
                        leased.job.id,
                        leased.lease_id,
                        lease_ttl,
                        true,
                    )
                    .await
                })
                .await
                .unwrap();
            assert!(matches!(
                renewed,
                database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }
            ));
            database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None }
        } else {
            database::queries::ci_runs::JobCompletion::Failed {
                exit_code: std::num::NonZeroI32::new(1),
                summary_markdown: None,
            }
        };
        let completed = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::complete_job(
                    connection,
                    worker.id,
                    leased.job.id,
                    leased.lease_id,
                    &completion,
                    None,
                )
                .await
            })
            .await
            .unwrap();
        assert!(matches!(
            completed,
            database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
        ));
    }

    let database::queries::ci_runs::RerunRunOutcome::Requeued(reopened) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::rerun_run(
                connection,
                run_id,
                database::queries::ci_runs::RerunRunMode::FailedOnly,
            )
            .await
        })
        .await
        .unwrap()
    else {
        panic!("expected Requeued for FailedOnly");
    };
    assert_eq!(reopened.run.lifecycle.state(), database::types::RunState::Waiting);
    assert_eq!(reopened.jobs[0].lifecycle.state(), database::types::JobState::Succeeded);
    assert_eq!(reopened.jobs[1].lifecycle.state(), database::types::JobState::Queued);
    assert_eq!(*reopened.jobs[1].attempt, 1);
    assert_eq!(reopened.jobs[1].max_attempts.get(), 2);
    assert_eq!(reopened.jobs[2].lifecycle.state(), database::types::JobState::Queued);
    assert_eq!(reopened.jobs[3].lifecycle.state(), database::types::JobState::Queued);

    for _ in 0..3 {
        let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
            })
            .await
            .unwrap()
        else {
            panic!("expected retried job leased");
        };
        let renewed = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::renew_lease(
                    connection,
                    worker.id,
                    leased.job.id,
                    leased.lease_id,
                    lease_ttl,
                    true,
                )
                .await
            })
            .await
            .unwrap();
        assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
        let completed = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::complete_job(
                    connection,
                    worker.id,
                    leased.job.id,
                    leased.lease_id,
                    &database::queries::ci_runs::JobCompletion::Succeeded {
                        summary_markdown: None,
                    },
                    None,
                )
                .await
            })
            .await
            .unwrap();
        assert!(matches!(
            completed,
            database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
        ));
    }

    let succeeded_run = setup
        .database
        .read(async |connection| database::queries::ci_runs::get_run(connection, run_id).await)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(succeeded_run.run.lifecycle.state(), database::types::RunState::Succeeded);

    let no_failed = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::rerun_run(
                connection,
                run_id,
                database::queries::ci_runs::RerunRunMode::FailedOnly,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(no_failed, database::queries::ci_runs::RerunRunOutcome::NoFailedJobs);

    let database::queries::ci_runs::RerunRunOutcome::Requeued(all_reopened) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::rerun_run(
                connection,
                run_id,
                database::queries::ci_runs::RerunRunMode::All,
            )
            .await
        })
        .await
        .unwrap()
    else {
        panic!("expected Requeued for All on Succeeded run");
    };
    assert_eq!(all_reopened.run.lifecycle.state(), database::types::RunState::Waiting);
    for job in &all_reopened.jobs {
        assert_eq!(job.lifecycle.state(), database::types::JobState::Queued);
    }

    let cancelled = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::cancel_run(
                connection,
                run_id,
                database::types::RunCancelReason::UserRequested,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(cancelled, database::queries::ci_runs::CancelRunOutcome::Cancelled(_)));

    let database::queries::ci_runs::RerunRunOutcome::Requeued(from_cancelled) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::rerun_run(
                connection,
                run_id,
                database::queries::ci_runs::RerunRunMode::All,
            )
            .await
        })
        .await
        .unwrap()
    else {
        panic!("expected Requeued for All on Cancelled run");
    };
    assert!(matches!(
        from_cancelled.run.lifecycle,
        database::queries::ci_runs::RunLifecycle::Waiting { .. }
    ));

    let capped_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: database::types::Commit::try_from("1".repeat(40)).unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![
            job_spec("capped", database::types::JobKind::Step, vec![], 100).unwrap(),
            job_spec("sibling", database::types::JobKind::Step, vec![], 1).unwrap(),
        ],
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(capped_run) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &capped_input).await
        })
        .await
        .unwrap()
    else {
        panic!("expected Created capped_run");
    };
    let (pg_client, pg_conn) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(pg_conn);
    pg_client
        .batch_execute(&format!(
            "UPDATE runs
                SET state = 'running', started_at = created_at, version = version + 1,
                    updated_at = created_at
              WHERE id = {};
             DO $$
             DECLARE
               i SMALLINT;
             BEGIN
               FOR i IN 1..99 LOOP
                 UPDATE jobs
                    SET state = 'leased', worker_id = {}, lease_id = i, attempt = i,
                        lease_expires_at = created_at + INTERVAL '60 seconds',
                        updated_at = created_at
                  WHERE id = {};
                 UPDATE jobs
                    SET state = 'queued', worker_id = NULL, lease_expires_at = NULL,
                        updated_at = created_at
                  WHERE id = {};
               END LOOP;
               UPDATE jobs
                  SET state = 'leased', worker_id = {}, lease_id = 100, attempt = 100,
                      lease_expires_at = created_at + INTERVAL '60 seconds',
                      updated_at = created_at
                WHERE id = {};
               UPDATE jobs
                  SET state = 'failed', lease_expires_at = NULL, finished_at = created_at,
                      updated_at = created_at
                WHERE id = {};
             END $$;
             UPDATE jobs
                SET state = 'leased', worker_id = {}, lease_id = 1, attempt = 1,
                    lease_expires_at = created_at + INTERVAL '60 seconds',
                    updated_at = created_at
              WHERE id = {};
             UPDATE jobs
                SET state = 'failed', lease_expires_at = NULL, finished_at = created_at,
                    updated_at = created_at
              WHERE id = {};
             UPDATE runs
                SET state = 'failed', finished_at = created_at, version = version + 1,
                    updated_at = created_at
              WHERE id = {};",
            *capped_run.run.id,
            *worker.id,
            *capped_run.jobs[0].id,
            *capped_run.jobs[0].id,
            *worker.id,
            *capped_run.jobs[0].id,
            *capped_run.jobs[0].id,
            *worker.id,
            *capped_run.jobs[1].id,
            *capped_run.jobs[1].id,
            *capped_run.run.id,
        ))
        .await
        .unwrap();

    let capped_outcome = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::rerun_run(
                connection,
                capped_run.run.id,
                database::queries::ci_runs::RerunRunMode::FailedOnly,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(capped_outcome, database::queries::ci_runs::RerunRunOutcome::MaxAttemptsReached);
    let unchanged = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::get_run(connection, capped_run.run.id).await
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unchanged.run.lifecycle.state(), database::types::RunState::Failed);
    assert_eq!(unchanged.jobs[1].lifecycle.state(), database::types::JobState::Failed);

    let (run, retried) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::rerun_eligible_jobs(connection, capped_run.run.id).await
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(run.lifecycle.state(), database::types::RunState::Waiting);
    assert_eq!(retried.len(), 1);
    assert_eq!(retried[0].id, capped_run.jobs[1].id);
    assert_eq!(retried[0].lifecycle.state(), database::types::JobState::Queued);
}

#[tokio::test]
async fn rerun_checks_every_target_before_reopening_a_cancelled_run() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (run_id, root_id, target) = setup
        .database
        .write(async |connection| {
            let run = database::queries::runs::insert_run(
                connection,
                &database::queries::runs::NewRun {
                    project_id: project.id,
                    trigger_event: database::types::RunTriggerEvent::Manual,
                    ref_name: "refs/heads/main".parse().unwrap(),
                    head_sha: "1".repeat(40).parse().unwrap(),
                    base_sha: None,
                    pr_number: None,
                    actor: "lorenzolfm".parse().unwrap(),
                },
            )
            .await?;
            let target = database::queries::projects::upsert_target(
                connection,
                &database::queries::projects::UpsertTarget {
                    project_id: project.id,
                    name: "reader".parse().unwrap(),
                    kind: database::types::JobKind::Fuzz,
                    image: None,
                    cpu_millicores: database::types::PositiveInteger::try_from(1000).unwrap(),
                    memory_mib: database::types::PositiveInteger::try_from(1024).unwrap(),
                    default_duration_seconds: database::types::PositiveInteger::try_from(60)
                        .unwrap(),
                    enabled: true,
                },
            )
            .await?;
            let root = database::queries::runs::NewJob {
                run_id: run.id,
                target_id: None,
                name: "root".parse().unwrap(),
                kind: database::types::JobKind::Step,
                depends_on: Vec::new(),
                required_arch: database::types::WorkerArch::X86_64,
                required_labels: Vec::new(),
                spec_json: serde_json::json!({}),
                max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
            };
            let child = database::queries::runs::NewJob {
                target_id: Some(target.id),
                name: "child".parse().unwrap(),
                kind: database::types::JobKind::Fuzz,
                depends_on: vec!["root".to_owned()],
                ..root.clone()
            };
            let jobs = database::queries::runs::insert_jobs(connection, &[child, root]).await?;
            let cancelled = database::queries::ci_runs::cancel_run(
                connection,
                run.id,
                database::types::RunCancelReason::UserRequested,
            )
            .await?;
            assert!(matches!(
                cancelled,
                database::queries::ci_runs::CancelRunOutcome::Cancelled(_)
            ));
            database::queries::projects::set_target_enabled(connection, target.public_id, false)
                .await?
                .unwrap();
            Ok((run.id, jobs[1].id, target.public_id))
        })
        .await
        .unwrap();

    let refused = setup
        .database
        .write(async |connection| database::queries::ci_runs::rerun_job(connection, root_id).await)
        .await
        .unwrap();
    assert_eq!(refused, database::queries::ci_runs::RerunJobOutcome::Disabled);
    let retry = async || {
        setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::rerun_run(
                    connection,
                    run_id,
                    database::queries::ci_runs::RerunRunMode::FailedOnly,
                )
                .await
            })
            .await
            .unwrap()
    };
    assert_eq!(retry().await, database::queries::ci_runs::RerunRunOutcome::Disabled);
    setup
        .database
        .write(async |connection| {
            let unchanged = database::queries::ci_runs::get_run(connection, run_id).await?.unwrap();
            assert_eq!(*unchanged.run.version, 2);
            assert_eq!(unchanged.run.lifecycle.state(), database::types::RunState::Cancelled);
            for job in unchanged.jobs {
                assert_eq!(job.lifecycle.state(), database::types::JobState::Cancelled);
            }
            database::queries::projects::set_target_enabled(connection, target, true)
                .await?
                .unwrap();
            Ok(())
        })
        .await
        .unwrap();

    let (a, b) = tokio::join!(retry(), retry());
    let reopened = match (a, b) {
        (
            database::queries::ci_runs::RerunRunOutcome::RunActive,
            database::queries::ci_runs::RerunRunOutcome::Requeued(run),
        )
        | (
            database::queries::ci_runs::RerunRunOutcome::Requeued(run),
            database::queries::ci_runs::RerunRunOutcome::RunActive,
        ) => run,
        outcomes => panic!("expected exactly one successful rerun, got {outcomes:?}"),
    };
    assert_eq!(reopened.run.lifecycle, database::queries::ci_runs::RunLifecycle::Pending);
    assert_eq!(*reopened.run.version, 3);
    assert_eq!(reopened.jobs[1].id, root_id);
    for job in reopened.jobs {
        assert_eq!(job.lifecycle.state(), database::types::JobState::Queued);
        assert_eq!(*job.attempt, 0);
    }
}

#[tokio::test]
async fn rerun_refuses_to_reopen_unleasable_dependency_graphs() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    for parent in ["missing", "child"] {
        let run = create_run_with_jobs(
            &setup.database,
            project.id,
            1,
            vec![job_spec("ready", database::types::JobKind::Step, vec![], 1).unwrap()],
        )
        .await
        .unwrap();
        let job = |name: &str, dependency: &str| database::queries::runs::NewJob {
            run_id: run.run.id,
            target_id: None,
            name: name.parse().unwrap(),
            kind: database::types::JobKind::Step,
            depends_on: vec![dependency.to_owned()],
            required_arch: database::types::WorkerArch::X86_64,
            required_labels: Vec::new(),
            spec_json: serde_json::json!({}),
            max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
        };
        setup
            .database
            .write(async |connection| {
                let jobs = [job("parent", parent), job("child", "parent")];
                database::queries::runs::insert_jobs(connection, &jobs).await?;
                let cancelled = database::queries::ci_runs::cancel_run(
                    connection,
                    run.run.id,
                    database::types::RunCancelReason::UserRequested,
                )
                .await?;
                assert!(matches!(
                    cancelled,
                    database::queries::ci_runs::CancelRunOutcome::Cancelled(_)
                ));
                let outcome = database::queries::ci_runs::rerun_run(
                    connection,
                    run.run.id,
                    database::queries::ci_runs::RerunRunMode::All,
                )
                .await?;
                assert_eq!(outcome, database::queries::ci_runs::RerunRunOutcome::InvalidDag);
                let stored =
                    database::queries::ci_runs::get_run(connection, run.run.id).await?.unwrap();
                assert_eq!(stored.run.lifecycle.state(), database::types::RunState::Cancelled);
                Ok(())
            })
            .await
            .unwrap();
    }
}

fn ci_step(
    name: &str,
    needs: Vec<&str>,
    attempts: i16,
    mut spec: serde_json::Value,
) -> Result<database::queries::ci_runs::NewJobSpec, Box<dyn std::error::Error>> {
    let mut job = job_spec(name, database::types::JobKind::Step, needs, attempts)?;
    spec["ci_toml_step"] = serde_json::json!(name);
    job.spec_json = database::types::ci::JobSpecJson::try_new(spec)?;
    Ok(job)
}

async fn finish_step(
    pool: &database::Pool,
    worker: database::types::WorkerId,
    lease: &database::queries::ci_runs::LeasedJob,
    completion: database::queries::ci_runs::JobCompletion,
) -> Result<database::queries::ci_runs::CompleteJobOutcome, database::Error> {
    pool.write(async |connection| {
        database::queries::ci_runs::complete_job(
            connection,
            worker,
            lease.job.id,
            lease.lease_id,
            &completion,
            None,
        )
        .await
    })
    .await
}

fn failed_step() -> database::queries::ci_runs::JobCompletion {
    database::queries::ci_runs::JobCompletion::Failed {
        exit_code: std::num::NonZeroI32::new(1),
        summary_markdown: None,
    }
}

#[tokio::test]
async fn delayed_retries_release_capacity_and_stop_on_success_or_exhaustion()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "retry", vec!["nix".to_owned()], 1).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let flaky = create_run_with_jobs(
        pool,
        project.id,
        1,
        vec![ci_step("flaky", vec![], 3, serde_json::json!({"retries":2}))?],
    )
    .await?;
    let first = lease_and_start_job(pool, worker.id, ttl).await?;
    let append = async |lease_id, line: &str| -> Result<(), Box<dyn std::error::Error>> {
        let chunk = database::queries::ci_runs::LogChunkInput {
            received_at: None,
            stream: database::types::JobLogStream::Stdout,
            data: database::types::ci::JobLogChunkData::try_new(line.as_bytes().to_vec())?,
            position: Some(database::queries::ci_runs::LogPosition::try_new(0, 0).unwrap()),
        };
        let result = pool
            .write(async |connection| {
                database::queries::ci_runs::append_log_chunks(
                    connection,
                    worker.id,
                    first.job.id,
                    lease_id,
                    std::slice::from_ref(&chunk),
                )
                .await
            })
            .await?;
        assert!(matches!(result, database::queries::ci_runs::AppendLogChunksOutcome::Appended(_)));
        Ok(())
    };
    append(first.lease_id, "failed").await?;
    assert!(matches!(
        finish_step(pool, worker.id, &first, failed_step()).await?,
        database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }
    ));
    setup.advance(std::time::Duration::from_secs(59));
    assert!(next_lease(pool, worker.id).await?.is_none());
    let broken = create_run_with_jobs(
        pool,
        project.id,
        2,
        vec![ci_step("broken", vec![], 3, serde_json::json!({"retries":2}))?],
    )
    .await?;
    let other = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(other.run.id, broken.run.id);
    assert!(matches!(
        finish_step(pool, worker.id, &other, failed_step()).await?,
        database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }
    ));
    setup.advance(std::time::Duration::from_secs(1));
    let second = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(second.job.id, first.job.id);
    assert_eq!(second.queued_at, *setup.clock.lock().unwrap());
    assert_eq!(*second.job.attempt, 2);
    append(second.lease_id, "passed").await?;
    let success = database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None };
    assert!(matches!(
        finish_step(pool, worker.id, &second, success).await?,
        database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
    ));
    let passed = read_run(pool, flaky.run.id).await?;
    assert_eq!(passed.run.lifecycle.state(), database::types::RunState::Succeeded);

    let logs = pool
        .read(async |connection| {
            database::queries::ci_runs::read_log_chunks(
                connection,
                first.job.id,
                None,
                std::num::NonZeroU16::MAX,
            )
            .await
        })
        .await?;
    assert_eq!(logs.len(), 2);
    assert_eq!(logs[0].data.as_bytes(), b"failed");
    assert_eq!(logs[1].data.as_bytes(), b"passed");

    setup.advance(std::time::Duration::from_secs(59));
    let retry = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(retry.job.id, other.job.id);
    assert!(matches!(
        finish_step(pool, worker.id, &retry, failed_step()).await?,
        database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }
    ));
    setup.advance(std::time::Duration::from_secs(299));
    assert!(next_lease(pool, worker.id).await?.is_none());
    setup.advance(std::time::Duration::from_secs(1));
    let last = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(last.queued_at, *setup.clock.lock().unwrap());
    assert_eq!(*last.job.attempt, 3);
    assert!(matches!(
        finish_step(pool, worker.id, &last, failed_step()).await?,
        database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
    ));
    let failed = read_run(pool, broken.run.id).await?;
    assert_eq!(failed.run.lifecycle.state(), database::types::RunState::Failed);
    assert!(next_lease(pool, worker.id).await?.is_none());
    Ok(())
}

#[tokio::test]
async fn delayed_retries_wait_after_timeouts_but_not_infrastructure_failures()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "retry", vec!["nix".to_owned()], 1).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let run = create_run_with_jobs(
        pool,
        project.id,
        1,
        vec![ci_step("slow", vec![], 4, serde_json::json!({"retries":3}))?],
    )
    .await?;
    let timeout = database::queries::ci_runs::JobCompletion::TimedOut { summary_markdown: None };
    let infrastructure =
        database::queries::ci_runs::JobCompletion::InfraFailed { summary_markdown: None };
    for (outcome, wait_seconds) in [(timeout.clone(), 60), (infrastructure, 0), (timeout, 300)] {
        let lease = lease_and_start_job(pool, worker.id, ttl).await?;
        assert_eq!(lease.run.id, run.run.id);
        assert!(matches!(
            finish_step(pool, worker.id, &lease, outcome).await?,
            database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }
        ));
        if wait_seconds > 0 {
            setup.advance(std::time::Duration::from_secs(wait_seconds - 1));
            assert!(next_lease(pool, worker.id).await?.is_none());
            setup.advance(std::time::Duration::from_secs(1));
        }
    }
    let last = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(*last.job.attempt, 4);
    assert_eq!(last.queued_at, *setup.clock.lock().unwrap());
    Ok(())
}

#[tokio::test]
async fn delayed_retries_respect_cancellation_and_newer_deploys()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    store_secret(pool, project.id, "TOKEN", "refs/heads/main").await?;
    let (worker, _) =
        pair_named_worker(pool, "deployer", vec!["nix".into(), "deploy".into()], 1).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let cancelled = deploy_push(pool, project.id, 1, false, true).await?;
    let first = lease_and_start_job(pool, worker.id, ttl).await?;
    assert!(matches!(
        finish_step(pool, worker.id, &first, failed_step()).await?,
        database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }
    ));
    let _ = pool
        .write(async |connection| {
            database::queries::ci_runs::cancel_run(
                connection,
                cancelled.run.id,
                database::types::RunCancelReason::UserRequested,
            )
            .await
        })
        .await?;
    let old = deploy_push(pool, project.id, 2, false, true).await?;
    let second = lease_and_start_job(pool, worker.id, ttl).await?;
    assert!(matches!(
        finish_step(pool, worker.id, &second, failed_step()).await?,
        database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }
    ));
    let new = deploy_push(pool, project.id, 3, false, true).await?;
    setup.advance(std::time::Duration::from_secs(60));
    let leased = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(leased.run.id, new.run.id);
    let skipped = read_run(pool, old.run.id).await?;
    assert!(matches!(skipped.jobs[0].lifecycle,
        database::queries::ci_runs::JobLifecycle::Skipped {
            reason: database::queries::ci_runs::SkipReason::Replaced(by), ..
        } if by == new.run.id
    ));
    assert_eq!(*skipped.jobs[0].attempt, 1);
    let stopped = read_run(pool, cancelled.run.id).await?;
    assert_eq!(stopped.run.lifecycle.state(), database::types::RunState::Cancelled);
    Ok(())
}

#[tokio::test]
async fn step_retries_allow_failure_and_when_status_reconcile_correctly()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "retry", vec!["nix".to_owned()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(
        database::queries::ci_runs::LEASE_TTL_DEFAULT,
    )?;
    let run = create_run_with_jobs(
        pool,
        project.id,
        1,
        vec![
            ci_step("flaky", vec![], 3, serde_json::json!({}))?,
            ci_step("report", vec!["flaky"], 1, serde_json::json!({"when_status":"on_failure"}))?,
            ci_step("follow", vec!["report"], 1, serde_json::json!({}))?,
            ci_step("nested", vec!["follow"], 1, serde_json::json!({"when_status":"on_failure"}))?,
            ci_step("cleanup", vec!["nested"], 1, serde_json::json!({"when_status":"always"}))?,
        ],
    )
    .await?;
    let first = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(*first.job.attempt, 1);
    let failure = database::queries::ci_runs::JobCompletion::Failed {
        exit_code: std::num::NonZeroI32::new(1),
        summary_markdown: None,
    };
    let database::queries::ci_runs::CompleteJobOutcome::Requeued { job, run: active, .. } =
        finish_step(pool, worker.id, &first, failure.clone()).await?
    else {
        panic!("expected a retry");
    };
    assert_eq!(job.lifecycle.state(), database::types::JobState::Queued);
    assert_eq!(active.lifecycle.state(), database::types::RunState::Waiting);
    let second = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(*second.job.attempt, 2);
    assert_eq!(second.job.id, first.job.id);
    assert!(second.lease_id > first.lease_id);
    assert_eq!(
        finish_step(pool, worker.id, &first, failure).await?,
        database::queries::ci_runs::CompleteJobOutcome::StaleLease,
    );
    succeed_leased_job(pool, worker.id, second.job.id, second.lease_id, ttl).await?;
    let cleanup = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(cleanup.job.name.as_str(), "cleanup");
    succeed_leased_job(pool, worker.id, cleanup.job.id, cleanup.lease_id, ttl).await?;
    let stored = pool
        .read(async |connection| database::queries::ci_runs::get_run(connection, run.run.id).await)
        .await?
        .unwrap();
    assert_eq!(stored.run.lifecycle.state(), database::types::RunState::Succeeded);
    for job in &stored.jobs[1..4] {
        assert!(matches!(job.lifecycle, database::queries::ci_runs::JobLifecycle::Skipped { .. }));
        assert_eq!(*job.attempt, 0);
    }
    let failed_only = pool
        .write(async |connection| {
            database::queries::ci_runs::rerun_run(
                connection,
                run.run.id,
                database::queries::ci_runs::RerunRunMode::FailedOnly,
            )
            .await
        })
        .await?;
    assert_eq!(failed_only, database::queries::ci_runs::RerunRunOutcome::NoFailedJobs);

    let all = pool
        .write(async |connection| {
            database::queries::ci_runs::rerun_run(
                connection,
                run.run.id,
                database::queries::ci_runs::RerunRunMode::All,
            )
            .await
        })
        .await?;
    assert!(matches!(all, database::queries::ci_runs::RerunRunOutcome::Requeued(_)));
    let last = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(*last.job.attempt, 3);
    let timeout = database::queries::ci_runs::JobCompletion::TimedOut { summary_markdown: None };
    let database::queries::ci_runs::CompleteJobOutcome::Completed { job, cascaded, .. } =
        finish_step(pool, worker.id, &last, timeout).await?
    else {
        panic!("expected the final attempt to fail");
    };
    assert_eq!(cascaded, []);
    assert_eq!(job.lifecycle.state(), database::types::JobState::TimedOut);
    let report = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(report.job.name.as_str(), "report");
    Ok(())
}

#[tokio::test]
async fn requeued_jobs_keep_the_outcome_of_each_finished_attempt()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "attempts", vec!["nix".to_owned()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(
        database::queries::ci_runs::LEASE_TTL_DEFAULT,
    )?;
    let steps = vec![ci_step("flaky", vec![], 3, serde_json::json!({}))?];
    let run = create_run_with_jobs(pool, project.id, 1, steps).await?.run;
    let attempts = || async {
        let jobs = pool
            .read(async |connection| {
                let now = connection.now().get();
                database::queries::performance::list_project_jobs_in_window(
                    connection,
                    project.id,
                    start_time(),
                    now,
                )
                .await
            })
            .await?;
        assert_eq!(jobs.len(), 1);
        Ok::<_, database::Error>(
            jobs[0]
                .earlier_attempts
                .iter()
                .map(|attempt| {
                    let summary = attempt.summary_markdown.as_deref().map(str::to_owned);
                    (attempt.state, summary)
                })
                .collect::<Vec<_>>(),
        )
    };
    let rerun_all = || {
        pool.write(async |connection| {
            database::queries::ci_runs::rerun_run(
                connection,
                run.id,
                database::queries::ci_runs::RerunRunMode::All,
            )
            .await
        })
    };
    let failed = |summary: &str| {
        Ok::<_, Box<dyn std::error::Error>>(database::queries::ci_runs::JobCompletion::Failed {
            exit_code: std::num::NonZeroI32::new(1),
            summary_markdown: Some(database::types::SummaryMarkdown::try_from(summary)?),
        })
    };
    let pause = std::time::Duration::from_secs(5);
    let first = (database::types::JobState::Failed, Some("first".to_owned()));
    let third = (database::types::JobState::Failed, Some("third".to_owned()));
    let retried = [first.clone(), third.clone()];
    let passed = (database::types::JobState::Succeeded, None);

    let lease = lease_ready_job(pool, worker.id, ttl).await?;
    setup.advance(pause);
    assert!(matches!(
        finish_step(pool, worker.id, &lease, failed("first")?).await?,
        database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }
    ));
    assert_eq!(attempts().await?, std::slice::from_ref(&first));

    let lease = lease_ready_job(pool, worker.id, ttl).await?;
    setup.advance(pause);
    let timed_out = database::queries::ci_runs::JobCompletion::TimedOut { summary_markdown: None };
    assert!(matches!(
        finish_step(pool, worker.id, &lease, timed_out).await?,
        database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }
    ));
    assert_eq!(attempts().await?, std::slice::from_ref(&first));

    let lease = lease_ready_job(pool, worker.id, ttl).await?;
    setup.advance(pause);
    assert!(matches!(
        finish_step(pool, worker.id, &lease, failed("third")?).await?,
        database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
    ));
    assert_eq!(attempts().await?, std::slice::from_ref(&first));

    setup.advance(pause);
    assert!(matches!(rerun_all().await?, database::queries::ci_runs::RerunRunOutcome::Requeued(_)));
    assert_eq!(attempts().await?, retried);
    let cancelled = pool
        .write(async |connection| {
            database::queries::ci_runs::cancel_run(
                connection,
                run.id,
                database::types::RunCancelReason::UserRequested,
            )
            .await
        })
        .await?;
    assert!(matches!(cancelled, database::queries::ci_runs::CancelRunOutcome::Cancelled { .. }));
    assert!(matches!(rerun_all().await?, database::queries::ci_runs::RerunRunOutcome::Requeued(_)));
    assert_eq!(attempts().await?, retried);

    let lease = lease_ready_job(pool, worker.id, ttl).await?;
    setup.advance(pause);
    succeed_leased_job(pool, worker.id, lease.job.id, lease.lease_id, ttl).await?;
    assert_eq!(attempts().await?, retried);
    assert!(matches!(rerun_all().await?, database::queries::ci_runs::RerunRunOutcome::Requeued(_)));
    assert_eq!(attempts().await?, [first, third, passed]);
    Ok(())
}

#[tokio::test]
async fn allowed_failures_unblock_dependents_and_skip_hooks_only_after_exhaustion()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "advisory", vec!["nix".to_owned()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(
        database::queries::ci_runs::LEASE_TTL_DEFAULT,
    )?;
    for (index, completion) in [
        database::queries::ci_runs::JobCompletion::Failed {
            exit_code: std::num::NonZeroI32::new(2),
            summary_markdown: None,
        },
        database::queries::ci_runs::JobCompletion::TimedOut { summary_markdown: None },
    ]
    .into_iter()
    .enumerate()
    {
        let run = create_run_with_jobs(
            pool,
            project.id,
            index + 1,
            vec![
                ci_step("advisory", vec![], 2, serde_json::json!({"allow_failure":true}))?,
                ci_step("downstream", vec!["advisory"], 1, serde_json::json!({}))?,
                ci_step(
                    "on-fail",
                    vec!["advisory"],
                    1,
                    serde_json::json!({"when_status":"on_failure"}),
                )?,
            ],
        )
        .await?;
        let first = lease_ready_job(pool, worker.id, ttl).await?;
        assert_eq!(first.job.name.as_str(), "advisory");
        assert!(matches!(
            finish_step(pool, worker.id, &first, completion.clone()).await?,
            database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }
        ));
        let last = lease_ready_job(pool, worker.id, ttl).await?;
        assert_eq!(last.job.id, first.job.id);
        assert_eq!(*last.job.attempt, 2);
        let database::queries::ci_runs::CompleteJobOutcome::Completed {
            job,
            run: active,
            cascaded,
        } = finish_step(pool, worker.id, &last, completion).await?
        else {
            panic!("expected the second attempt to be final");
        };
        assert!(job.is_allowed_failure());
        assert_eq!(active.lifecycle.state(), database::types::RunState::Waiting);
        assert_eq!(cascaded.len(), 1);
        assert_eq!(cascaded[0].job_name.as_str(), "on-fail");
        let downstream = lease_ready_job(pool, worker.id, ttl).await?;
        assert_eq!(downstream.job.name.as_str(), "downstream");
        succeed_leased_job(pool, worker.id, downstream.job.id, downstream.lease_id, ttl).await?;
        let stored = pool
            .read(async |connection| {
                database::queries::ci_runs::get_run(connection, run.run.id).await
            })
            .await?
            .unwrap();
        assert_eq!(stored.run.lifecycle.state(), database::types::RunState::Succeeded);
    }
    Ok(())
}

#[tokio::test]
async fn failure_hooks_wait_for_every_dependency_and_can_rerun_after_failure()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "hooks", vec!["nix".to_owned()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(
        database::queries::ci_runs::LEASE_TTL_DEFAULT,
    )?;
    let run = create_run_with_jobs(
        pool,
        project.id,
        3,
        vec![
            ci_step("test", vec![], 1, serde_json::json!({}))?,
            ci_step("deploy", vec!["test"], 1, serde_json::json!({}))?,
            ci_step("other", vec![], 1, serde_json::json!({}))?,
            ci_step("skip", vec!["other"], 1, serde_json::json!({"when_status":"on_failure"}))?,
            ci_step(
                "on-fail",
                vec!["skip", "test"],
                1,
                serde_json::json!({"when_status":"on_failure"}),
            )?,
            ci_step("cleanup", vec!["test"], 1, serde_json::json!({"when_status":"always"}))?,
        ],
    )
    .await?;
    let test = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(test.job.name.as_str(), "test");
    let failure = database::queries::ci_runs::JobCompletion::Failed {
        exit_code: std::num::NonZeroI32::new(1),
        summary_markdown: None,
    };
    let database::queries::ci_runs::CompleteJobOutcome::Completed { run: active, cascaded, .. } =
        finish_step(pool, worker.id, &test, failure.clone()).await?
    else {
        panic!("expected test failure");
    };
    assert_eq!(active.lifecycle.state(), database::types::RunState::Waiting);
    assert_eq!(cascaded.len(), 1);
    assert_eq!(cascaded[0].job_name.as_str(), "deploy");
    let other = lease_ready_job(pool, worker.id, ttl).await?;
    let cleanup = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(cleanup.job.name.as_str(), "cleanup");
    succeed_leased_job(pool, worker.id, cleanup.job.id, cleanup.lease_id, ttl).await?;
    succeed_leased_job(pool, worker.id, other.job.id, other.lease_id, ttl).await?;
    let hook = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(hook.job.name.as_str(), "on-fail");
    let database::queries::ci_runs::CompleteJobOutcome::Completed { run: failed, .. } =
        finish_step(pool, worker.id, &hook, failure.clone()).await?
    else {
        panic!("expected hook failure");
    };
    assert_eq!(failed.lifecycle.state(), database::types::RunState::Failed);
    let skipped = pool
        .write(async |connection| {
            database::queries::ci_runs::rerun_job(connection, run.jobs[3].id).await
        })
        .await?;
    assert_eq!(skipped, database::queries::ci_runs::RerunJobOutcome::BlockedByDependency);
    let retry = pool
        .write(async |connection| {
            database::queries::ci_runs::rerun_job(connection, hook.job.id).await
        })
        .await?;
    assert!(matches!(retry, database::queries::ci_runs::RerunJobOutcome::Requeued { .. }));
    let retried = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(retried.job.id, hook.job.id);
    assert!(matches!(
        finish_step(pool, worker.id, &retried, failure).await?,
        database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
    ));
    let parent = pool
        .write(async |connection| {
            database::queries::ci_runs::rerun_job(connection, test.job.id).await
        })
        .await?;
    let database::queries::ci_runs::RerunJobOutcome::Requeued { requeued_dependents, .. } = parent
    else {
        panic!("expected a parent rerun");
    };
    assert_eq!(requeued_dependents.len(), 2);
    let fixed = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(fixed.job.id, test.job.id);
    succeed_leased_job(pool, worker.id, fixed.job.id, fixed.lease_id, ttl).await?;
    let deploy = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(deploy.job.name.as_str(), "deploy");
    succeed_leased_job(pool, worker.id, deploy.job.id, deploy.lease_id, ttl).await?;
    let stored = pool
        .read(async |connection| database::queries::ci_runs::get_run(connection, run.run.id).await)
        .await?
        .unwrap();
    assert_eq!(stored.run.lifecycle.state(), database::types::RunState::Succeeded);
    assert!(matches!(
        stored.jobs[4].lifecycle,
        database::queries::ci_runs::JobLifecycle::Skipped { .. }
    ));
    Ok(())
}

#[test]
fn only_ci_steps_can_set_valid_recovery_policies() -> Result<(), Box<dyn std::error::Error>> {
    for invalid in [
        serde_json::json!({"when_status": "never"}),
        serde_json::json!({"when_status": null}),
        serde_json::json!({"when_status": "on_failure"}),
        serde_json::json!({"allow_failure": "true"}),
        serde_json::json!({"retries": 1}),
        serde_json::json!({"retries": "2"}),
        serde_json::json!({"allow_failure": true, "command": ["echo"]}),
        serde_json::json!({"skip_reason": "other"}),
        serde_json::json!({"skip_if_newer_ready": true}),
        serde_json::json!({"skip_if_newer_ready": "true", "secrets": ["TOKEN"]}),
        serde_json::json!({"skip_if_newer_ready": true, "secrets": []}),
        serde_json::json!({"skip_if_newer_ready": true, "secrets": [null]}),
        serde_json::json!({"prepare": true}),
        serde_json::json!({"prepare": "true", "secrets": ["TOKEN"]}),
        serde_json::json!({"prepare": true, "secrets": []}),
        serde_json::json!({"skip_reason": "paths", "allow_failure": true}),
        serde_json::json!({"safe_to_retry": "true"}),
        serde_json::json!({"safe_to_retry": null}),
    ] {
        assert!(!ci_step("invalid", vec![], 1, invalid)?.valid_step_policy());
    }
    assert!(ci_step("build", vec![], 4, serde_json::json!({"retries":3}))?.valid_step_policy());
    assert!(!ci_step("build", vec![], 5, serde_json::json!({"retries":4}))?.valid_step_policy());
    for (safe, valid) in [(true, true), (false, false)] {
        let spec = serde_json::json!({"retries": 1, "safe_to_retry": safe});
        assert_eq!(ci_step("build", vec![], 2, spec)?.valid_step_policy(), valid);
        let spec = serde_json::json!({"safe_to_retry": safe});
        assert_eq!(ci_step("build", vec![], 2, spec.clone())?.valid_step_policy(), valid);
        assert!(ci_step("build", vec![], 1, spec)?.valid_step_policy());
    }
    let mut job = ci_step("build", vec![], 1, serde_json::json!({"allow_failure":true}))?;
    assert!(job.valid_step_policy());
    job.kind = database::types::JobKind::NixBuild;
    assert!(!job.valid_step_policy());
    job.kind = database::types::JobKind::Step;
    job.spec_json =
        database::types::ci::JobSpecJson::parse_str(r#"{"when_status":"always"}"#).unwrap();
    assert!(!job.valid_step_policy());
    Ok(())
}

fn skipped_check(
    name: &str,
    reason: &str,
) -> Result<database::queries::ci_runs::NewJobSpec, Box<dyn std::error::Error>> {
    let mut job = job_spec(name, database::types::JobKind::NixBuild, vec![], 1)?;
    job.spec_json = database::types::ci::JobSpecJson::try_new(serde_json::json!({
        "flake_attr": format!("checks.x86_64-linux.{name}"),
        "skip_reason": reason,
    }))?;
    Ok(job)
}

#[test]
fn a_check_can_be_skipped_only_for_a_known_reason() -> Result<(), Box<dyn std::error::Error>> {
    for reason in ["event", "branch", "paths"] {
        let mut job = skipped_check("boot", reason)?;
        assert!(job.valid_step_policy(), "{reason}");
        job.kind = database::types::JobKind::Mutation;
        assert!(!job.valid_step_policy(), "{reason}");
    }
    assert!(!skipped_check("boot", "other")?.valid_step_policy());
    for spec in [
        serde_json::json!({"skip_reason": "event"}),
        serde_json::json!({"skip_reason": "event", "flake_attr": 1}),
        serde_json::json!({"skip_reason": "event", "flake_attr": "a", "drv_path": "b"}),
    ] {
        let mut job = skipped_check("boot", "event")?;
        job.spec_json = database::types::ci::JobSpecJson::try_new(spec)?;
        assert!(!job.valid_step_policy());
    }
    assert!(
        !ci_step("ios", vec![], 1, serde_json::json!({"skip_reason": "event"}))?
            .valid_step_policy()
    );
    Ok(())
}

#[tokio::test]
async fn planned_skips_never_queue_and_survive_reruns() -> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "paths", vec!["nix".to_owned()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(
        database::queries::ci_runs::LEASE_TTL_DEFAULT,
    )?;
    let skip = ci_step("ios", vec![], 1, serde_json::json!({"skip_reason": "paths"}))?;
    assert!(skip.valid_step_policy());
    let rejected = pool
        .write(async |connection| {
            database::queries::ci_runs::create_run(
                connection,
                &database::queries::ci_runs::CreateRunInput {
                    project_id: project.id,
                    trigger: database::queries::ci_runs::RunTrigger::Push { base_sha: None },
                    ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
                    head_sha: database::types::Commit::try_from("e".repeat(40)).unwrap(),
                    actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
                    jobs: vec![skip.clone()],
                },
            )
            .await
        })
        .await?;
    assert_eq!(rejected, database::queries::ci_runs::CreateRunOutcome::InvalidDag);

    let run = create_run_with_jobs(
        pool,
        project.id,
        1,
        vec![job_spec("nix-eval", database::types::JobKind::NixEval, vec![], 1)?],
    )
    .await?;
    let batch = [
        ci_step("lint", vec![], 1, serde_json::json!({}))?,
        skip,
        skipped_check("boot", "branch")?,
    ];
    for round in 0..2 {
        let eval = lease_and_start_job(pool, worker.id, ttl).await?;
        assert_eq!(eval.job.name.as_str(), "nix-eval");
        let reported = pool
            .write(async |connection| {
                database::queries::ci_runs::report_eval_jobs(
                    connection,
                    worker.id,
                    eval.job.id,
                    eval.lease_id,
                    None,
                    &batch,
                )
                .await
            })
            .await?;
        let jobs =
            match reported {
                database::queries::ci_runs::ReportEvalJobsOutcome::Inserted { jobs, .. }
                    if round == 0 =>
                {
                    jobs
                },
                database::queries::ci_runs::ReportEvalJobsOutcome::AlreadyReported {
                    jobs, ..
                } if round == 1 => jobs,
                other => panic!("unexpected outcome in round {round}: {other:?}"),
            };
        assert!(matches!(
            jobs[1].lifecycle,
            database::queries::ci_runs::JobLifecycle::Skipped {
                reason: database::queries::ci_runs::SkipReason::Paths,
                ..
            }
        ));
        assert!(matches!(
            jobs[2].lifecycle,
            database::queries::ci_runs::JobLifecycle::Skipped {
                reason: database::queries::ci_runs::SkipReason::Branch,
                ..
            }
        ));
        let succeeded =
            database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None };
        drop(finish_step(pool, worker.id, &eval, succeeded.clone()).await?);
        let lint = lease_and_start_job(pool, worker.id, ttl).await?;
        assert_eq!(lint.job.name.as_str(), "lint");
        let completion = if round == 0 {
            database::queries::ci_runs::JobCompletion::Failed {
                exit_code: None,
                summary_markdown: None,
            }
        } else {
            succeeded.clone()
        };
        let finished = finish_step(pool, worker.id, &lint, completion).await?;
        let database::queries::ci_runs::CompleteJobOutcome::Completed { run: finished, .. } =
            finished
        else {
            panic!("expected Completed");
        };
        if round == 1 {
            assert_eq!(finished.lifecycle.state(), database::types::RunState::Succeeded);
            break;
        }
        assert_eq!(finished.lifecycle.state(), database::types::RunState::Failed);
        for skipped in &jobs[1..] {
            let alone = pool
                .write(async |connection| {
                    database::queries::ci_runs::rerun_job(connection, skipped.id).await
                })
                .await?;
            assert_eq!(alone, database::queries::ci_runs::RerunJobOutcome::NotRerunnable);
        }
        let rerun = pool
            .write(async |connection| {
                database::queries::ci_runs::rerun_run(
                    connection,
                    run.run.id,
                    database::queries::ci_runs::RerunRunMode::All,
                )
                .await
            })
            .await?;
        let database::queries::ci_runs::RerunRunOutcome::Requeued(rerun) = rerun else {
            panic!("expected Requeued");
        };
        let states: Vec<_> = rerun.jobs.iter().map(|job| job.lifecycle.state()).collect();
        assert_eq!(
            states,
            [
                database::types::JobState::Queued,
                database::types::JobState::Queued,
                database::types::JobState::Cancelled,
                database::types::JobState::Cancelled,
            ]
        );
    }
    Ok(())
}

#[tokio::test]
async fn stored_step_policies_and_skips_are_constrained() -> Result<(), Box<dyn std::error::Error>>
{
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let run = create_run_with_jobs(
        pool,
        project.id,
        1,
        vec![ci_step("build", vec![], 1, serde_json::json!({}))?],
    )
    .await?;
    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    let id = *run.jobs[0].id;
    let skipped = client
        .execute("UPDATE jobs SET condition_skipped = TRUE WHERE id = $1", &[&id])
        .await
        .unwrap_err();
    assert_eq!(skipped.as_db_error().unwrap().constraint(), Some("jobs_condition_skipped"));
    let invalid = client
        .execute(
            r#"INSERT INTO jobs (
                public_id, run_id, name, kind, depends_on, required_arch, required_labels,
                spec_json, state, attempt, max_attempts, lease_id, summary_json,
                created_at, updated_at
            ) SELECT '01950000-0000-7000-8000-000000000009', run_id, 'hook', kind, depends_on,
                required_arch, required_labels,
                '{"ci_toml_step":"hook","when_status":"on_failure"}',
                state, attempt, max_attempts, lease_id, summary_json, created_at, updated_at
              FROM jobs WHERE id = $1"#,
            &[&id],
        )
        .await
        .unwrap_err();
    assert_eq!(invalid.as_db_error().unwrap().constraint(), Some("jobs_step_policy"));
    let queued = client
        .execute(
            r#"INSERT INTO jobs (
                public_id, run_id, name, kind, depends_on, required_arch, required_labels,
                spec_json, state, attempt, max_attempts, lease_id, summary_json,
                created_at, updated_at
            ) SELECT '01950000-0000-7000-8000-000000000009', run_id, 'ios', kind, depends_on,
                required_arch, required_labels, '{"ci_toml_step":"ios","skip_reason":"paths"}',
                state, attempt, max_attempts, lease_id, summary_json, created_at, updated_at
              FROM jobs WHERE id = $1"#,
            &[&id],
        )
        .await
        .unwrap_err();
    assert_eq!(queued.as_db_error().unwrap().constraint(), Some("jobs_skip_reason"));
    let queued = ("queued", "NULL");
    let cancelled = ("cancelled", "TRUE");
    for (kind, spec, (state, skipped), constraint) in [
        ("nix_build", r#"{"flake_attr":"a","skip_reason":"event"}"#, queued, "jobs_skip_reason"),
        ("nix_build", r#"{"flake_attr":"a","skip_reason":"other"}"#, cancelled, "jobs_skip_reason"),
        ("nix_build", r#"{"flake_attr":"a","skip_reason":null}"#, cancelled, "jobs_skip_reason"),
        ("nix_build", r#"{"flake_attr":1,"skip_reason":"event"}"#, cancelled, "jobs_skip_reason"),
        ("nix_build", r#"{"skip_reason":"event"}"#, cancelled, "jobs_skip_reason"),
        ("nix_build", r#"{"flake_attr":"a"}"#, cancelled, "jobs_condition_skipped"),
        ("nix_eval", r#"{"flake_attr":"a","skip_reason":"event"}"#, queued, "jobs_skip_reason"),
    ] {
        let check = client
            .execute(
                &format!(
                    "INSERT INTO jobs (
                        public_id, run_id, name, kind, depends_on, required_arch, required_labels,
                        spec_json, state, condition_skipped, finished_at, attempt, max_attempts,
                        lease_id, summary_json, created_at, updated_at
                    ) SELECT '01950000-0000-7000-8000-000000000009', run_id, 'boot', '{kind}',
                        depends_on, required_arch, required_labels, '{spec}', '{state}', {skipped},
                        CASE WHEN {skipped} THEN created_at END, attempt, max_attempts, lease_id,
                        summary_json, created_at, updated_at
                      FROM jobs WHERE id = $1"
                ),
                &[&id],
            )
            .await
            .unwrap_err();
        assert_eq!(
            check.as_db_error().unwrap().constraint(),
            Some(constraint),
            "{kind} {spec} {state}"
        );
    }
    let policy: bool = client
        .query_one(
            r#"SELECT job_step_policy('nix_build',
                '{"ci_toml_step":"build","allow_failure":true}') = '{}'"#,
            &[],
        )
        .await?
        .get(0);
    assert!(policy);
    Ok(())
}

async fn store_step_artifact(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    lease: &database::queries::ci_runs::LeasedJob,
    path: &str,
    payload: &[u8],
) -> Result<database::queries::runs::RecordJobArtifactOutcome, Box<dyn std::error::Error>> {
    let input = database::queries::runs::NewJobArtifact {
        job_id: lease.job.id,
        kind: database::types::ArtifactKind::StepArtifact,
        relative_path: path.parse()?,
        size_bytes: database::types::NonNegativeBigint::try_from(i64::try_from(payload.len())?)?,
        sha256: database::types::Sha256Digest::try_from(vec![payload[0]; 32])?,
        metadata_json: serde_json::json!({}),
    };
    Ok(pool
        .write(async |connection| {
            database::queries::runs::record_job_artifact_for_lease(
                connection,
                worker_id,
                lease.lease_id,
                &input,
                Some(payload),
            )
            .await
        })
        .await?)
}

#[tokio::test]
async fn one_lease_stores_its_concurrent_step_artifacts() -> Result<(), Box<dyn std::error::Error>>
{
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "uploads", vec!["nix".to_owned()], 1).await?;
    let build = ci_step("build", vec![], 1, serde_json::json!({}))?;
    let created = create_run_with_jobs(pool, project.id, 1, vec![build]).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(
        database::queries::ci_runs::LEASE_TTL_DEFAULT,
    )?;
    let lease = lease_ready_job(pool, worker.id, ttl).await?;

    let payload = vec![7; database::queries::runs::ARTIFACT_PAYLOAD_BYTES_MAX];
    let store = async |index: u8| {
        let path = format!("step-artifacts/attempt-1/files/{index}");
        store_step_artifact(pool, worker.id, &lease, &path, &payload).await
    };
    let (first, second, third, fourth) = tokio::join!(store(0), store(1), store(2), store(3));
    for stored in [first?, second?, third?, fourth?] {
        assert!(matches!(stored, database::queries::runs::RecordJobArtifactOutcome::Created(_)));
    }

    let stored = pool
        .read(async |connection| {
            database::queries::runs::list_artifacts_for_run(connection, created.run.id, None, false)
                .await
        })
        .await?;
    assert_eq!(stored.len(), 4);
    Ok(())
}

#[tokio::test]
async fn step_artifacts_belong_to_one_attempt_and_reach_only_dependents()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "artifacts", vec!["nix".to_owned()], 2).await?;
    let created = create_run_with_jobs(
        pool,
        project.id,
        1,
        vec![
            ci_step("build", vec![], 2, serde_json::json!({}))?,
            ci_step("test", vec!["build"], 1, serde_json::json!({}))?,
        ],
    )
    .await?;

    let ttl = database::queries::ci_runs::LeaseTtl::try_new(
        database::queries::ci_runs::LEASE_TTL_DEFAULT,
    )?;
    let first = lease_ready_job(pool, worker.id, ttl).await?;
    for index in 0..database::queries::runs::ARTIFACTS_PER_JOB_MAX {
        let path = format!("step-artifacts/attempt-1/files/{index}");
        let stored = store_step_artifact(pool, worker.id, &first, &path, b"old").await?;
        assert!(matches!(stored, database::queries::runs::RecordJobArtifactOutcome::Created(_)));
    }
    assert_eq!(
        store_step_artifact(pool, worker.id, &first, "step-artifacts/attempt-1/files/x", b"old")
            .await?,
        database::queries::runs::RecordJobArtifactOutcome::TooManyArtifacts
    );
    let stale = pool
        .read(async |connection| {
            database::queries::runs::list_artifacts_for_run(connection, created.run.id, None, false)
                .await
        })
        .await?
        .first()
        .map(|artifact| artifact.public_id)
        .unwrap();
    let failed = database::queries::ci_runs::JobCompletion::Failed {
        exit_code: std::num::NonZeroI32::new(1),
        summary_markdown: None,
    };
    assert!(matches!(
        finish_step(pool, worker.id, &first, failed).await?,
        database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }
    ));

    let second = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(second.job.id, first.job.id);
    for path in ["step-artifacts/attempt-1/files/0", "files/0"] {
        assert_eq!(
            store_step_artifact(pool, worker.id, &second, path, b"new").await?,
            database::queries::runs::RecordJobArtifactOutcome::OutsideLeasedAttempt
        );
    }
    let path = "step-artifacts/attempt-2/files/0";
    let stored = store_step_artifact(pool, worker.id, &second, path, b"new").await?;
    let database::queries::runs::RecordJobArtifactOutcome::Created(current) = stored else {
        panic!("expected the second attempt to store its artifact, got {stored:?}");
    };
    succeed_leased_job(pool, worker.id, second.job.id, second.lease_id, ttl).await?;

    let dependent = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(&*dependent.job.name, "test");
    let list = async |name: &str| {
        let name: database::types::JobName = name.parse().unwrap();
        pool.read(async |connection| {
            database::queries::runs::list_upstream_step_artifacts_for_lease(
                connection,
                worker.id,
                dependent.lease_id,
                dependent.job.id,
                &name,
            )
            .await
        })
        .await
    };
    assert_eq!(
        list("build").await?,
        database::queries::runs::ListUpstreamStepArtifactsOutcome::Listed {
            job_name: "build".parse()?,
            artifacts: vec![(*current).clone()],
        }
    );
    assert_eq!(
        list("test").await?,
        database::queries::runs::ListUpstreamStepArtifactsOutcome::NotInDependsOn
    );
    let fetch = async |lease: &database::queries::ci_runs::LeasedJob, public_id| {
        pool.read(async |connection| {
            database::queries::runs::get_upstream_step_artifact_payload_for_lease(
                connection,
                worker.id,
                lease.lease_id,
                lease.job.id,
                public_id,
            )
            .await
        })
        .await
    };
    assert_eq!(
        fetch(&dependent, current.public_id).await?,
        database::queries::runs::GetUpstreamStepArtifactPayloadOutcome::Found {
            job_name: "build".parse()?,
            artifact: current.clone(),
            payload: Some(b"new".to_vec()),
        }
    );
    assert_eq!(
        fetch(&dependent, stale).await?,
        database::queries::runs::GetUpstreamStepArtifactPayloadOutcome::NotFound
    );
    assert_eq!(
        fetch(&second, current.public_id).await?,
        database::queries::runs::GetUpstreamStepArtifactPayloadOutcome::StaleLease
    );
    Ok(())
}

#[tokio::test]
async fn stopped_mutation_flush_grace_fences_and_records_partial_once()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "mut-flush-w1", vec!["nix".to_owned()], 1).await?;
    let (other_worker, _) =
        pair_named_worker(pool, "mut-flush-w2", vec!["nix".to_owned()], 1).await?;
    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    client
        .execute(
            "UPDATE workers SET cap_fuzz = TRUE WHERE id IN ($1, $2)",
            &[&*worker.id, &*other_worker.id],
        )
        .await?;

    let created = create_run_with_jobs(
        pool,
        project.id,
        1,
        vec![job_spec("mutation:core", database::types::JobKind::Mutation, vec![], 1)?],
    )
    .await?;
    let job_id = created.jobs[0].id;
    let run_id = created.run.id;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))?;
    let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = pool
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, ttl).await
        })
        .await?
    else {
        panic!("expected mutation job leased");
    };
    assert_eq!(leased.job.id, job_id);
    let lease_id = leased.lease_id;
    let started = pool
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection, worker.id, job_id, lease_id, ttl, true,
            )
            .await
        })
        .await?;
    assert!(matches!(started, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));

    let killed = pool
        .write(async |connection| {
            database::queries::schedules::force_kill_run_for_slot(connection, run_id).await
        })
        .await?;
    assert_eq!(killed.preempted_count, 1);

    let renew_within = pool
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection, worker.id, job_id, lease_id, ttl, false,
            )
            .await
        })
        .await?;
    assert_eq!(renew_within, database::queries::ci_runs::RenewLeaseOutcome::Cancelled);

    let payload =
        br#"{"caught":2,"unviable":0,"timeout":0,"baseline_failed":false,"missed_mutants":[]}"#;
    let digest = database::types::Sha256Digest::try_from(vec![0x11_u8; 32])?;
    let report_path = database::types::ArtifactRelativePath::try_from(
        "projects/sample/reports/r1/report.json".to_owned(),
    )?;
    let artifact_input = database::queries::runs::NewJobArtifact {
        job_id,
        kind: database::types::ArtifactKind::MutationReport,
        relative_path: report_path.clone(),
        size_bytes: database::types::NonNegativeBigint::try_from(
            i64::try_from(payload.len()).unwrap(),
        )?,
        sha256: digest,
        metadata_json: serde_json::json!({"caught": 2, "missed": 0}),
    };

    let wrong_worker_upload = pool
        .write(async |connection| {
            database::queries::runs::record_job_artifact_for_lease(
                connection,
                other_worker.id,
                lease_id,
                &artifact_input,
                Some(payload),
            )
            .await
        })
        .await?;
    assert_eq!(wrong_worker_upload, database::queries::runs::RecordJobArtifactOutcome::StaleLease);

    let wrong_kind_input = database::queries::runs::NewJobArtifact {
        kind: database::types::ArtifactKind::Crash,
        ..artifact_input.clone()
    };
    let wrong_kind_upload = pool
        .write(async |connection| {
            database::queries::runs::record_job_artifact_for_lease(
                connection,
                worker.id,
                lease_id,
                &wrong_kind_input,
                Some(payload),
            )
            .await
        })
        .await?;
    assert_eq!(wrong_kind_upload, database::queries::runs::RecordJobArtifactOutcome::StaleLease);

    let uploaded = pool
        .write(async |connection| {
            database::queries::runs::record_job_artifact_for_lease(
                connection,
                worker.id,
                lease_id,
                &artifact_input,
                Some(payload),
            )
            .await
        })
        .await?;
    assert!(matches!(uploaded, database::queries::runs::RecordJobArtifactOutcome::Created(_)));

    let summary_json = serde_json::json!({
        "target": "core",
        "tested": 2,
        "total": 5,
        "caught": 2,
        "missed": 0,
        "timeout": 0,
        "unviable": 0,
        "report_path": &*report_path,
    });
    let summary_md = database::types::SummaryMarkdown::try_from("2 / 5 tested".to_owned())?;
    let recorded = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job_with_summary(
                connection,
                worker.id,
                job_id,
                lease_id,
                &database::queries::ci_runs::JobCompletion::Incomplete {
                    summary_markdown: Some(summary_md.clone()),
                },
                None,
                Some(&summary_json),
                None,
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(
        recorded,
        database::queries::ci_runs::CompleteJobOutcome::PartialRecorded { .. }
    ));

    let second_write = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job_with_summary(
                connection,
                worker.id,
                job_id,
                lease_id,
                &database::queries::ci_runs::JobCompletion::Incomplete {
                    summary_markdown: Some(summary_md.clone()),
                },
                None,
                Some(&summary_json),
                None,
                None,
            )
            .await
        })
        .await?;
    assert_eq!(second_write, database::queries::ci_runs::CompleteJobOutcome::StaleLease);

    let latest = pool
        .read(async |connection| {
            database::queries::runs::latest_mutation_jobs(connection, project.id).await
        })
        .await?;
    assert_eq!(latest.len(), 1);
    assert_eq!(latest[0].id, job_id);
    assert_eq!(latest[0].state, database::types::JobState::Preempted);
    assert_eq!(latest[0].summary_json["caught"], 2);

    setup.advance(std::time::Duration::from_secs(121));
    let renew_after = pool
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection, worker.id, job_id, lease_id, ttl, false,
            )
            .await
        })
        .await?;
    assert_eq!(renew_after, database::queries::ci_runs::RenewLeaseOutcome::StaleLease);

    let late_artifact = database::queries::runs::NewJobArtifact {
        relative_path: database::types::ArtifactRelativePath::try_from(
            "projects/sample/reports/r1/outcomes.json".to_owned(),
        )?,
        ..artifact_input
    };
    let late_upload = pool
        .write(async |connection| {
            database::queries::runs::record_job_artifact_for_lease(
                connection,
                worker.id,
                lease_id,
                &late_artifact,
                Some(payload),
            )
            .await
        })
        .await?;
    assert_eq!(late_upload, database::queries::runs::RecordJobArtifactOutcome::StaleLease);

    Ok(())
}

#[tokio::test]
async fn jobs_state_transition_allows_fuzz_duration_update_only_on_lease()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "trigger-worker", vec![], 1).await?;
    let (fuzz_id, step_id) = pool
        .write(async |connection| {
            let run = database::queries::runs::insert_run(
                connection,
                &database::queries::runs::NewRun {
                    project_id: project.id,
                    trigger_event: database::types::RunTriggerEvent::Manual,
                    ref_name: "refs/heads/main".parse().unwrap(),
                    head_sha: "1".repeat(40).parse().unwrap(),
                    base_sha: None,
                    pr_number: None,
                    actor: "lorenzolfm".parse().unwrap(),
                },
            )
            .await?;
            let jobs = database::queries::runs::insert_jobs(
                connection,
                &[
                    database::queries::runs::NewJob {
                        run_id: run.id,
                        target_id: None,
                        name: "fuzz:reader".parse().unwrap(),
                        kind: database::types::JobKind::Fuzz,
                        depends_on: Vec::new(),
                        required_arch: database::types::WorkerArch::X86_64,
                        required_labels: Vec::new(),
                        spec_json: serde_json::json!({"binary": "/bin/reader"}),
                        max_attempts: database::types::PositiveSmallint::try_from(2).unwrap(),
                    },
                    database::queries::runs::NewJob {
                        run_id: run.id,
                        target_id: None,
                        name: "step-job".parse().unwrap(),
                        kind: database::types::JobKind::Step,
                        depends_on: Vec::new(),
                        required_arch: database::types::WorkerArch::X86_64,
                        required_labels: Vec::new(),
                        spec_json: serde_json::json!({}),
                        max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
                    },
                ],
            )
            .await?;
            Ok((*jobs[0].id, *jobs[1].id))
        })
        .await?;

    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    let worker_id = *worker.id;

    let step_mutated = client
        .execute(
            "UPDATE jobs
             SET state = 'leased', attempt = 1, lease_id = 1, worker_id = $1,
                 lease_expires_at = updated_at + INTERVAL '60 seconds',
                 spec_json = '{\"duration_seconds\": 120}'::jsonb
             WHERE id = $2",
            &[&worker_id, &step_id],
        )
        .await
        .unwrap_err();
    assert_eq!(step_mutated.as_db_error().unwrap().constraint(), Some("jobs_state_transition"));

    let bad_key = client
        .execute(
            "UPDATE jobs
             SET state = 'leased', attempt = 1, lease_id = 1, worker_id = $1,
                 lease_expires_at = updated_at + INTERVAL '60 seconds',
                 spec_json = '{\"binary\": \"/bin/evil\", \"duration_seconds\": 120}'::jsonb
             WHERE id = $2",
            &[&worker_id, &fuzz_id],
        )
        .await
        .unwrap_err();
    assert_eq!(bad_key.as_db_error().unwrap().constraint(), Some("jobs_state_transition"));

    let zero_duration = client
        .execute(
            "UPDATE jobs
             SET state = 'leased', attempt = 1, lease_id = 1, worker_id = $1,
                 lease_expires_at = updated_at + INTERVAL '60 seconds',
                 spec_json = '{\"binary\": \"/bin/reader\", \"duration_seconds\": 0}'::jsonb
             WHERE id = $2",
            &[&worker_id, &fuzz_id],
        )
        .await
        .unwrap_err();
    assert_eq!(zero_duration.as_db_error().unwrap().constraint(), Some("jobs_state_transition"));

    let leased_rows = client
        .execute(
            "UPDATE jobs
             SET state = 'leased', attempt = 1, lease_id = 1, worker_id = $1,
                 lease_expires_at = updated_at + INTERVAL '60 seconds',
                 spec_json = '{\"binary\": \"/bin/reader\", \"duration_seconds\": 120}'::jsonb
             WHERE id = $2",
            &[&worker_id, &fuzz_id],
        )
        .await?;
    assert_eq!(leased_rows, 1);

    let mutated_after_lease = client
        .execute(
            "UPDATE jobs
             SET state = 'running', started_at = updated_at,
                 spec_json = '{\"binary\": \"/bin/reader\", \"duration_seconds\": 90}'::jsonb
             WHERE id = $1",
            &[&fuzz_id],
        )
        .await
        .unwrap_err();
    assert_eq!(
        mutated_after_lease.as_db_error().unwrap().constraint(),
        Some("jobs_state_transition")
    );
    Ok(())
}

#[tokio::test]
async fn two_leases_renewed_at_once_do_not_conflict() {
    use database::Run as _;
    use diesel::expression_methods::ExpressionMethods as _;
    use diesel::query_dsl::QueryDsl as _;

    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) =
        pair_named_worker(&setup.database, "renewer", vec!["nix".to_owned()], 2).await.unwrap();
    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: database::types::Commit::try_from("b".repeat(40)).unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: ["first", "second"]
            .map(|name| job_spec(name, database::types::JobKind::Step, vec![], 2).unwrap())
            .to_vec(),
    };
    let created = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap();
    assert!(matches!(created, database::queries::ci_runs::CreateRunOutcome::Created(_)));
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();
    let mut leases = Vec::new();
    for _ in 0..2 {
        let outcome = setup
            .database
            .write(async |connection| {
                database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
            })
            .await
            .unwrap();
        let database::queries::ci_runs::LeaseJobOutcome::Leased(granted) = outcome else {
            panic!("expected Leased, got {outcome:?}");
        };
        leases.push((granted.job.id, granted.lease_id));
    }
    setup.advance(std::time::Duration::from_secs(10));
    let renew = async |connection: &mut database::WriteConnection<'_>, (job_id, lease_id)| {
        database::queries::ci_runs::renew_lease(
            connection, worker.id, job_id, lease_id, lease_ttl, false,
        )
        .await
    };

    let attempts = std::sync::atomic::AtomicU32::new(0);
    let renewed = setup
        .database
        .write(async |connection| {
            let held: database::types::JobId = database::schema::jobs::table
                .filter(database::schema::jobs::id.eq(leases[0].0))
                .select(database::schema::jobs::id)
                .load_one(connection)
                .await?;
            assert_eq!(held, leases[0].0);
            if attempts.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                let other = setup
                    .database
                    .write(async |connection| renew(connection, leases[1]).await)
                    .await?;
                assert!(matches!(
                    other,
                    database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }
                ));
            }
            renew(connection, leases[0]).await
        })
        .await
        .unwrap();

    assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
    assert_eq!(attempts.into_inner(), 1);
}

#[tokio::test]
async fn positioned_log_chunks_are_stored_once_and_each_lease_counts_from_zero() {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await.unwrap();
    let (worker, _) =
        pair_named_worker(pool, "positions", vec!["nix".to_owned()], 2).await.unwrap();
    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: database::types::Commit::try_from("c".repeat(40)).unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![job_spec("logs", database::types::JobKind::Step, vec![], 2).unwrap()],
    };
    let created = pool
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap();
    assert!(matches!(created, database::queries::ci_runs::CreateRunOutcome::Created(_)));
    let ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();
    let chunk = |data: &str, offset, lost_before| database::queries::ci_runs::LogChunkInput {
        received_at: None,
        stream: database::types::JobLogStream::Stdout,
        data: database::types::ci::JobLogChunkData::try_new(data.as_bytes().to_vec()).unwrap(),
        position: Some(
            database::queries::ci_runs::LogPosition::try_new(offset, lost_before).unwrap(),
        ),
    };
    let first = lease_ready_job(pool, worker.id, ttl).await.unwrap();
    let job_id = first.job.id;
    let append = async |lease_id, chunks: &[database::queries::ci_runs::LogChunkInput]| {
        pool.write(async |connection| {
            database::queries::ci_runs::append_log_chunks(
                connection, worker.id, job_id, lease_id, chunks,
            )
            .await
        })
        .await
        .unwrap()
    };
    let appended = |accepted, stored, last_seq: i64, total: i32| {
        database::queries::ci_runs::AppendLogChunksOutcome::Appended(
            database::queries::ci_runs::AppendedLogChunks {
                chunks_accepted: accepted,
                chunks_stored: stored,
                last_seq: Some(database::types::NonNegativeBigint::try_from(last_seq).unwrap()),
                total_bytes: database::types::NonNegativeInteger::try_from(total).unwrap(),
                truncated: false,
            },
        )
    };

    let batch = [chunk("ab", 0, 0), chunk("ab", 2, 0)];
    assert_eq!(append(first.lease_id, &batch[..1]).await, appended(1, 1, 0, 2));
    assert_eq!(append(first.lease_id, &batch).await, appended(2, 1, 1, 4));
    assert_eq!(append(first.lease_id, &batch).await, appended(2, 0, 1, 4));

    let mut stderr = chunk("ab", 2, 0);
    stderr.stream = database::types::JobLogStream::Stderr;
    for (refused, refusal) in [
        (
            chunk("e", 5, 0),
            database::queries::ci_runs::LogPositionRefusal::Gap { offset: 5, stored_end: 4 },
        ),
        (
            chunk("xy", 2, 0),
            database::queries::ci_runs::LogPositionRefusal::Overlap { offset: 2, stored_end: 4 },
        ),
        (
            stderr,
            database::queries::ci_runs::LogPositionRefusal::Overlap { offset: 2, stored_end: 4 },
        ),
    ] {
        let batch = [chunk("ab", 0, 0), refused];
        assert_eq!(
            append(first.lease_id, &batch).await,
            database::queries::ci_runs::AppendLogChunksOutcome::Refused(refusal)
        );
    }

    let notice = "[garimpo-worker] 6 bytes of log were lost to a failed upload\n";
    let total = 4 + i32::try_from(notice.len()).unwrap() + 1;
    let after_loss = [chunk("z", 10, 8)];
    assert_eq!(append(first.lease_id, &after_loss).await, appended(1, 2, 3, total));
    assert_eq!(append(first.lease_id, &after_loss).await, appended(1, 0, 3, total));

    setup.advance(std::time::Duration::from_secs(31));
    let expired = pool
        .write(async |connection| {
            database::queries::ci_runs::expire_lease(connection, job_id, first.lease_id).await
        })
        .await
        .unwrap();
    assert!(matches!(expired, database::queries::ci_runs::ExpireLeaseOutcome::Requeued(_)));
    let second = lease_ready_job(pool, worker.id, ttl).await.unwrap();
    assert_eq!(second.job.id, job_id);
    assert_eq!(
        append(first.lease_id, &batch).await,
        database::queries::ci_runs::AppendLogChunksOutcome::StaleLease
    );
    assert_eq!(append(second.lease_id, &batch[..1]).await, appended(1, 1, 4, total + 2));
    assert_eq!(append(second.lease_id, &batch[..1]).await, appended(1, 0, 4, total + 2));
}

#[tokio::test]
async fn an_append_of_log_chunks_commits_without_a_notification_and_the_jobs_end_sends_one()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "quiet", vec!["nix".to_owned()], 1).await?;
    let trigger = database::queries::ci_runs::RunTrigger::Manual {
        base_sha: None,
        inputs: database::types::ci::RunInputs::empty(),
    };
    let jobs = vec![job_spec("logs", database::types::JobKind::Step, vec![], 1)?];
    run_on_ref(pool, project.id, trigger, "refs/heads/main", 1, jobs).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let leased = lease_and_start_job(pool, worker.id, ttl).await?;
    let job_id = leased.job.id;

    let (sessions, _close) = database_runtime::Sessions::new(setup.test_database.database_url());
    let mut listener = sessions.listen(database::listen::Channel::Watch).await?;
    let chunk = database::queries::ci_runs::LogChunkInput {
        received_at: None,
        stream: database::types::JobLogStream::Stdout,
        data: database::types::ci::JobLogChunkData::try_new(b"line\n".to_vec())?,
        position: None,
    };
    let appended = pool
        .write(async |connection| {
            database::queries::ci_runs::append_log_chunks(
                connection,
                worker.id,
                job_id,
                leased.lease_id,
                std::slice::from_ref(&chunk),
            )
            .await
        })
        .await?;
    assert!(matches!(
        appended,
        database::queries::ci_runs::AppendLogChunksOutcome::Appended(appended)
            if appended.chunks_stored == 1
    ));
    pool.write(async |connection| {
        let watch = database::listen::Channel::Watch;
        database::listen::notify(connection, watch, "after the append").await
    })
    .await?;
    let completion =
        database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None };
    let completed = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                job_id,
                leased.lease_id,
                &completion,
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(completed, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));

    let ended = format!("job-logs {}", *job_id);
    let mut heard = Vec::new();
    while heard.last() != Some(&ended) {
        heard.push(tokio::time::timeout(CONNECTION_WAIT_MAX.get(), listener.next()).await??);
    }
    assert_eq!(heard.first().map(String::as_str), Some("after the append"), "{heard:?}");
    Ok(())
}

fn pull_request_trigger()
-> Result<database::queries::ci_runs::RunTrigger, Box<dyn std::error::Error>> {
    Ok(database::queries::ci_runs::RunTrigger::PullRequest {
        sender_is_bot: None,
        pr_number: database::types::PositiveInteger::try_from(7)?,
        base_sha: database::types::Commit::try_from("b".repeat(40))?,
    })
}

async fn store_secret(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    name: &str,
    pattern: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let sealed: seal::Ciphertext<seal::Sensitive> = seal::testing::cipher().seal(b"fake")?;
    let stored = database::types::SealedBytea::from(&sealed);
    let name = database::types::ci::SecretName::parse(name)?;
    let pattern = database::types::ci::BranchPattern::parse(pattern)?;
    let _ = pool
        .write(async |connection| {
            database::queries::ci_projects::upsert_project_secret(
                connection,
                project_id,
                &name,
                &pattern,
                database::queries::ci_projects::ProjectSecretWrite::Upsert,
                &stored,
            )
            .await
        })
        .await?;
    Ok(())
}

async fn run_on_ref(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    trigger: database::queries::ci_runs::RunTrigger,
    ref_name: &str,
    sha_seed: usize,
    jobs: Vec<database::queries::ci_runs::NewJobSpec>,
) -> Result<database::queries::ci_runs::RunWithJobs, Box<dyn std::error::Error>> {
    let input = database::queries::ci_runs::CreateRunInput {
        project_id,
        trigger,
        ref_name: database::types::GitRefName::try_from(ref_name)?,
        head_sha: database::types::Commit::try_from(format!("{sha_seed:040x}"))?,
        actor: database::types::GithubActor::try_from("lorenzolfm")?,
        jobs,
    };
    let created = pool
        .write(async |connection| database::queries::ci_runs::create_run(connection, &input).await)
        .await?;
    let database::queries::ci_runs::CreateRunOutcome::Created(run) = created else {
        return Err(format!("expected Created, got {created:?}").into());
    };
    Ok(*run)
}

fn secret_step(
    name: &str,
    needs: Vec<&str>,
    secrets: &[&str],
) -> Result<database::queries::ci_runs::NewJobSpec, Box<dyn std::error::Error>> {
    ci_step(name, needs, 1, serde_json::json!({ "secrets": secrets }))
}

async fn next_lease(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
) -> Result<Option<Box<database::queries::ci_runs::LeasedJob>>, Box<dyn std::error::Error>> {
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let outcome = pool
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker_id, ttl).await
        })
        .await?;
    match outcome {
        database::queries::ci_runs::LeaseJobOutcome::Leased(leased) => Ok(Some(leased)),
        database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob => Ok(None),
        other => Err(format!("expected a lease or no eligible job, got {other:?}").into()),
    }
}

async fn read_run(
    pool: &database::Pool,
    run_id: database::types::RunId,
) -> Result<database::queries::ci_runs::RunWithJobs, Box<dyn std::error::Error>> {
    pool.read(async |connection| database::queries::ci_runs::get_run(connection, run_id).await)
        .await?
        .ok_or_else(|| "no run".into())
}

async fn refuse_steps(
    pool: &database::Pool,
) -> Result<database::queries::ci_runs::RefusedSteps, Box<dyn std::error::Error>> {
    let batch = std::num::NonZeroU16::new(64).ok_or("zero batch")?;
    let refused = pool
        .write(async |connection| {
            database::queries::ci_runs::refuse_steps_without_secrets(connection, batch).await
        })
        .await?;
    Ok(refused)
}

fn failure_summary(job: &database::queries::ci_runs::JobRecord) -> Option<&str> {
    let database::queries::ci_runs::JobLifecycle::Refused { summary_markdown: summary, .. } =
        &job.lifecycle
    else {
        return None;
    };
    Some(summary.as_str())
}

#[tokio::test]
async fn steps_with_secrets_go_only_to_deploy_workers_and_wait_for_one() {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await.unwrap();
    store_secret(pool, project.id, "DEPLOY_TOKEN", "refs/heads/main").await.unwrap();
    let labels = |labels: &[&str]| labels.iter().map(|&label| label.to_owned()).collect();
    let (ordinary, _) = pair_named_worker(pool, "ordinary", labels(&["nix"]), 4).await.unwrap();
    let run = run_on_ref(
        pool,
        project.id,
        push_trigger(),
        "refs/heads/main",
        1,
        vec![
            ci_step("build", vec![], 1, serde_json::json!({})).unwrap(),
            secret_step("deploy", vec!["build"], &["DEPLOY_TOKEN"]).unwrap(),
        ],
    )
    .await
    .unwrap();
    let deploy_id = run.jobs.iter().find(|job| job.name.as_str() == "deploy").unwrap().id;
    assert!(run.deploy_waits.is_empty(), "a step waits for its needs first");
    let wait = async || {
        let found = read_run(pool, run.run.id).await.unwrap();
        found.wait_reasons.get(&deploy_id).cloned()
    };
    assert_eq!(wait().await.as_deref(), Some("waiting for job build"));

    let build = next_lease(pool, ordinary.id).await.unwrap().unwrap();
    assert_eq!(build.job.name.as_str(), "build");
    let ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();
    succeed_leased_job(pool, ordinary.id, build.job.id, build.lease_id, ttl).await.unwrap();
    assert!(next_lease(pool, ordinary.id).await.unwrap().is_none());
    assert_eq!(
        refuse_steps(pool).await.unwrap(),
        database::queries::ci_runs::RefusedSteps::default()
    );

    let waiting = read_run(pool, run.run.id).await.unwrap();
    assert_eq!(waiting.deploy_waits, [deploy_id].into());
    let begun = pool
        .read(async |connection| {
            database::queries::ci_runs::deploy_waits_begun_by(
                connection,
                run.run.id,
                std::slice::from_ref(&build.job.name),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(begun.iter().map(|wait| wait.id).collect::<Vec<_>>(), [deploy_id]);
    let check = pool
        .read(async |connection| {
            database::queries::ci_runs::get_job_check_context(connection, deploy_id).await
        })
        .await
        .unwrap()
        .unwrap();
    assert!(check.waits_for_deploy_worker);
    assert_eq!(
        check.wait_reason.as_deref(),
        Some("no x86_64 deploy worker with labels nix is configured"),
    );

    let (deployer, _) =
        pair_named_worker(pool, "deployer", labels(&["nix", "deploy"]), 1).await.unwrap();
    let accept = async |code_rule| {
        let patch = database::queries::ci_workers::WorkerUpdate {
            code_rule: Some(code_rule),
            ..Default::default()
        };
        let outcome = pool
            .write(async |connection| {
                database::queries::ci_workers::update_worker(connection, deployer.id, &patch).await
            })
            .await
            .unwrap();
        assert!(matches!(outcome, database::queries::ci_workers::UpdateWorkerOutcome::Updated(_)));
    };
    accept(database::types::ci::CodeRule::default()).await;
    assert!(next_lease(pool, deployer.id).await.unwrap().is_none());
    assert_eq!(
        wait().await.as_deref(),
        Some("deployer does not accept this commit: it accepts nothing yet"),
    );

    accept(database::types::ci::CodeRule::AnyRun).await;
    assert_eq!(wait().await.as_deref(), Some("waiting for next worker poll on deployer"));
    let deploy = next_lease(pool, deployer.id).await.unwrap().unwrap();
    assert_eq!(deploy.job.id, deploy_id);
    assert_eq!(wait().await, None);
    let again = secret_step("deploy", vec![], &["DEPLOY_TOKEN"]).unwrap();
    let next = run_on_ref(pool, project.id, push_trigger(), "refs/heads/main", 2, vec![again])
        .await
        .unwrap();
    assert_eq!(
        next.wait_reasons.get(&next.jobs[0].id).map(String::as_str),
        Some("no free deploy slot on deployer"),
    );
    assert!(read_run(pool, run.run.id).await.unwrap().deploy_waits.is_empty());
}

#[tokio::test]
async fn a_deploy_worker_leases_nothing_but_steps_with_secrets() {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await.unwrap();
    store_secret(pool, project.id, "DEPLOY_TOKEN", "refs/heads/*").await.unwrap();
    let deployer = fuzz_capable_worker(pool, "deployer", "deploy", 4).await.unwrap();
    let both: Vec<String> = vec!["nix".to_owned(), "deploy".to_owned()];
    let caps = database::types::ci::WorkerCapabilities::new(
        database::types::ci::NixCapability::Available { eval_jobs: true },
        true,
        false,
    )
    .with_fuzz(true);
    let labelled = pair_worker_with_caps(pool, "labelled", both, caps, 4).await.unwrap();
    let ordinary = fuzz_capable_worker(pool, "ordinary", "nix", 4).await.unwrap();
    let deploy_label = || database::types::ci::Labels::parse(vec!["deploy".to_owned()]).unwrap();

    let mut seed = 1;
    for trigger in [push_trigger(), pull_request_trigger().unwrap()] {
        let ref_name = if trigger.event() == database::types::RunTriggerEvent::PullRequest {
            "refs/pull/7/head"
        } else {
            "refs/heads/main"
        };
        let mut jobs = Vec::new();
        for (name, kind) in [
            ("eval", database::types::JobKind::NixEval),
            ("flake-check", database::types::JobKind::NixBuild),
            ("fuzz", database::types::JobKind::Fuzz),
            ("mutants", database::types::JobKind::Mutation),
            ("command", database::types::JobKind::Step),
        ] {
            let mut job = job_spec(name, kind, vec![], 1).unwrap();
            job.required_labels = deploy_label();
            job.spec_json = database::types::ci::JobSpecJson::try_new(
                serde_json::json!({ "attr": name, "secrets": ["DEPLOY_TOKEN"] }),
            )
            .unwrap();
            jobs.push(job);
        }
        let mut plain = ci_step("plain", vec![], 1, serde_json::json!({})).unwrap();
        plain.required_labels = deploy_label();
        jobs.push(plain);
        run_on_ref(pool, project.id, trigger, ref_name, seed, jobs).await.unwrap();
        seed += 1;
    }
    for worker in [&deployer, &labelled, &ordinary] {
        assert!(next_lease(pool, worker.id).await.unwrap().is_none());
    }
    assert_eq!(
        refuse_steps(pool).await.unwrap(),
        database::queries::ci_runs::RefusedSteps::default()
    );

    let mut release = secret_step("release", vec![], &["DEPLOY_TOKEN"]).unwrap();
    release.required_labels = deploy_label();
    run_on_ref(pool, project.id, push_trigger(), "refs/heads/main", seed, vec![release])
        .await
        .unwrap();
    assert!(next_lease(pool, ordinary.id).await.unwrap().is_none());
    let leased = next_lease(pool, deployer.id).await.unwrap().unwrap();
    assert_eq!(leased.job.name.as_str(), "release");
    assert!(next_lease(pool, labelled.id).await.unwrap().is_none());
}

#[tokio::test]
async fn a_pull_request_that_asks_for_the_deploy_label_and_secrets_fails_without_a_worker() {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await.unwrap();
    store_secret(pool, project.id, "DEPLOY_TOKEN", "refs/heads/*").await.unwrap();
    let both = vec!["nix".to_owned(), "deploy".to_owned()];
    let (deployer, _) = pair_named_worker(pool, "deployer", both, 4).await.unwrap();
    let (ordinary, _) =
        pair_named_worker(pool, "ordinary", vec!["nix".to_owned()], 4).await.unwrap();
    let mut steal = secret_step("steal", vec![], &["DEPLOY_TOKEN"]).unwrap();
    steal.required_labels =
        database::types::ci::Labels::parse(vec!["nix".to_owned(), "deploy".to_owned()]).unwrap();
    let run = run_on_ref(
        pool,
        project.id,
        pull_request_trigger().unwrap(),
        "refs/pull/7/head",
        1,
        vec![steal, secret_step("after", vec!["steal"], &["DEPLOY_TOKEN"]).unwrap()],
    )
    .await
    .unwrap();
    assert!(run.deploy_waits.is_empty());
    for worker in [&deployer, &ordinary] {
        assert!(next_lease(pool, worker.id).await.unwrap().is_none());
    }

    let refused = refuse_steps(pool).await.unwrap();
    assert_eq!(refused.refused.len(), 1);
    assert_eq!(refused.terminated.len(), 2);
    assert!(refused.terminated.iter().all(|ended| ended.worker.is_none()));
    let ended = read_run(pool, run.run.id).await.unwrap();
    assert_eq!(ended.run.lifecycle.state(), database::types::RunState::Failed);
    assert_eq!(
        failure_summary(&ended.jobs[0]).unwrap(),
        "Step `steal` needs secrets, which a pull request run never gets."
    );
    assert_eq!(
        ended.jobs.iter().map(|job| job.failure_cause).collect::<Vec<_>>(),
        [
            Some(database::types::FailureCause::Code),
            Some(database::types::FailureCause::Dependency),
        ]
    );
    assert_eq!(ended.jobs[1].lifecycle.state(), database::types::JobState::Cancelled);
    assert_eq!(
        refuse_steps(pool).await.unwrap(),
        database::queries::ci_runs::RefusedSteps::default()
    );
}

#[tokio::test]
async fn a_push_that_no_secret_matches_fails_the_step_by_name_and_honours_allow_failure() {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await.unwrap();
    store_secret(pool, project.id, "DEPLOY_TOKEN", "refs/heads/main").await.unwrap();
    store_secret(pool, project.id, "OTHER_TOKEN", "refs/heads/*").await.unwrap();
    let both = vec!["nix".to_owned(), "deploy".to_owned()];
    let (deployer, _) = pair_named_worker(pool, "deployer", both, 4).await.unwrap();
    let (ordinary, _) =
        pair_named_worker(pool, "ordinary", vec!["nix".to_owned()], 4).await.unwrap();
    let optional = ci_step(
        "optional",
        vec![],
        1,
        serde_json::json!({ "secrets": ["MISSING_TOKEN"], "allow_failure": true }),
    )
    .unwrap();
    let run = run_on_ref(
        pool,
        project.id,
        push_trigger(),
        "refs/heads/topic",
        1,
        vec![
            secret_step("partial", vec![], &["OTHER_TOKEN", "DEPLOY_TOKEN"]).unwrap(),
            optional,
            ci_step("report", vec!["optional"], 1, serde_json::json!({})).unwrap(),
        ],
    )
    .await
    .unwrap();
    for worker in [&deployer, &ordinary] {
        assert!(next_lease(pool, worker.id).await.unwrap().is_none());
    }
    let refused = refuse_steps(pool).await.unwrap();
    assert_eq!(refused.refused.len(), 2);
    let waiting = read_run(pool, run.run.id).await.unwrap();
    assert_eq!(waiting.run.lifecycle.state(), database::types::RunState::Waiting);
    assert_eq!(
        failure_summary(&waiting.jobs[0]).unwrap(),
        "Step `partial` needs secret `DEPLOY_TOKEN`, which the project does not have for \
         `refs/heads/topic`."
    );
    assert!(failure_summary(&waiting.jobs[1]).unwrap().contains("`MISSING_TOKEN`"));
    let report = next_lease(pool, ordinary.id).await.unwrap().unwrap();
    assert_eq!(report.job.name.as_str(), "report");

    store_secret(pool, project.id, "DEPLOY_TOKEN", "refs/heads/topic").await.unwrap();
    let rerun = pool
        .write(async |connection| {
            database::queries::ci_runs::rerun_job(connection, waiting.jobs[0].id).await
        })
        .await
        .unwrap();
    assert!(matches!(rerun, database::queries::ci_runs::RerunJobOutcome::Requeued { .. }));
    assert_eq!(read_run(pool, run.run.id).await.unwrap().deploy_waits, [waiting.jobs[0].id].into());
    assert_eq!(next_lease(pool, deployer.id).await.unwrap().unwrap().job.name.as_str(), "partial");
}

#[tokio::test]
async fn the_lease_query_matches_secret_patterns_like_the_secret_lookup() {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await.unwrap();
    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    let refs = [
        "refs/heads/main",
        "refs/heads/release_1",
        "refs/heads/releaseX1",
        "refs/heads/release/1.2",
        "refs/heads/a-b-a-b",
        "refs/tags/v1",
        "refs/tags/main",
        "refs/pull/7/head",
    ];
    let patterns = [
        "refs/heads/main",
        "refs/heads/release_1",
        "refs/heads/release*",
        "refs/heads/*",
        "refs/heads/*-b",
        "refs/heads/a*a*",
        "refs/heads/**",
        "refs/tags/v*",
        "refs/tags/*",
    ];
    let events = [
        (database::types::RunTriggerEvent::Push, "push"),
        (database::types::RunTriggerEvent::PullRequest, "pull_request"),
        (database::types::RunTriggerEvent::Manual, "manual"),
    ];
    for pattern in patterns {
        client.execute("DELETE FROM project_secrets", &[]).await.unwrap();
        store_secret(pool, project.id, "TOKEN", pattern).await.unwrap();
        let parsed = database::types::ci::BranchPattern::parse(pattern).unwrap();
        for ref_name in refs {
            let git_ref = database::types::GitRefName::try_from(ref_name).unwrap();
            for (event, stored) in events {
                let expected = database::types::ci::DeployRef::for_trigger_and_ref(event, &git_ref)
                    .is_some_and(|deploy_ref| parsed.matches_deploy_ref(&deploy_ref));
                let sql = format!(
                    "SELECT run_may_receive_secrets({}, '{stored}', '{ref_name}', '{{TOKEN}}')",
                    *project.id,
                );
                let allowed: bool = client.query_one(&sql, &[]).await.unwrap().get(0);
                assert_eq!(allowed, expected, "{pattern} against {ref_name} on {stored}");
            }
        }
    }
}

async fn deploy_push(
    pool: &database::Pool,
    project: database::types::ProjectId,
    seed: usize,
    check: bool,
    opt_in: bool,
) -> Result<database::queries::ci_runs::RunWithJobs, Box<dyn std::error::Error>> {
    let deploy =
        serde_json::json!({"secrets": ["TOKEN"], "skip_if_newer_ready": opt_in, "retries": 2});
    push_with_deploy(pool, project, seed, check, deploy).await
}

async fn push_with_deploy(
    pool: &database::Pool,
    project: database::types::ProjectId,
    seed: usize,
    check: bool,
    deploy: serde_json::Value,
) -> Result<database::queries::ci_runs::RunWithJobs, Box<dyn std::error::Error>> {
    let mut jobs = Vec::new();
    if check {
        jobs.push(ci_step("build", vec![], 1, serde_json::json!({}))?);
    }
    jobs.push(ci_step("deploy", if check { vec!["build"] } else { vec![] }, 3, deploy)?);
    let base_sha = Some(database::types::Commit::try_from(format!("{:040x}", seed - 1))?);
    let trigger = database::queries::ci_runs::RunTrigger::Push { base_sha };
    let input = database::queries::ci_runs::CreateRunInput {
        project_id: project,
        trigger,
        ref_name: database::types::GitRefName::try_from("refs/heads/main")?,
        head_sha: database::types::Commit::try_from(format!("{seed:040x}"))?,
        actor: database::types::GithubActor::try_from("lorenzolfm")?,
        jobs,
    };
    let run = pool
        .write(async |connection| {
            match database::queries::ci_runs::create_webhook_run(connection, &input).await? {
                database::queries::ci_runs::CreateWebhookRunOutcome::Created(created) => {
                    match database::queries::ci_runs::get_run(connection, created.run.id).await? {
                        Some(run) => Ok(Ok(run)),
                        None => Ok(Err("created webhook run disappeared".to_owned())),
                    }
                },
                other => Ok(Err(format!("expected Created, got {other:?}"))),
            }
        })
        .await??;
    Ok(run)
}

#[tokio::test]
async fn ready_deploys_skip_waiting_merges_and_preserve_the_running_deploy()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    store_secret(pool, project.id, "TOKEN", "refs/heads/main").await?;
    let (worker, _) = pair_named_worker(pool, "worker", vec!["nix".into()], 1).await?;
    let (deployer, _) =
        pair_named_worker(pool, "deployer", vec!["nix".into(), "deploy".into()], 1).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    deploy_push(pool, project.id, 1, false, true).await?;
    let first = lease_and_start_job(pool, deployer.id, ttl).await?;
    let mut ids = Vec::new();
    for seed in 2..=4 {
        let run = deploy_push(pool, project.id, seed, true, true).await?;
        ids.push(run.run.id);
        let build = lease_ready_job(pool, worker.id, ttl).await?;
        succeed_leased_job(pool, worker.id, build.job.id, build.lease_id, ttl).await?;
    }
    let success = database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None };
    let outcome = finish_step(pool, deployer.id, &first, success).await?;
    assert!(matches!(outcome, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));
    let (second, _) =
        pair_named_worker(pool, "second", vec!["nix".into(), "deploy".into()], 1).await?;
    let (left, right) = tokio::join!(next_lease(pool, deployer.id), next_lease(pool, second.id));
    let leases = [left?, right?];
    let leased_runs: Vec<_> = leases.iter().flatten().map(|lease| lease.run.id).collect();
    assert_eq!(leased_runs, [ids[2]]);
    for id in &ids[..2] {
        let run = read_run(pool, *id).await?;
        assert_eq!(run.run.lifecycle.state(), database::types::RunState::Succeeded);
        assert!(run.jobs.iter().any(|job| matches!(job.lifecycle,
            database::queries::ci_runs::JobLifecycle::Skipped {
                reason: database::queries::ci_runs::SkipReason::Replaced(by), ..
            } if by == ids[2]
        )));
    }
    Ok(())
}

async fn prepared_push(
    pool: &database::Pool,
    project: database::types::ProjectId,
    seed: usize,
    check: bool,
) -> Result<database::queries::ci_runs::RunWithJobs, Box<dyn std::error::Error>> {
    let deploy = serde_json::json!({
        "secrets": ["TOKEN"], "prepare": true, "skip_if_newer_ready": true, "retries": 2,
    });
    push_with_deploy(pool, project, seed, check, deploy).await
}

async fn waiting_prepares(
    pool: &database::Pool,
    worker: &database::queries::ci_workers::Worker,
) -> Result<Vec<database::types::JobId>, database::Error> {
    pool.read(async |connection| {
        database::queries::ci_runs::list_waiting_prepares(connection, worker.id).await
    })
    .await
}

fn deploy_job(
    run: &database::queries::ci_runs::RunWithJobs,
) -> Result<database::types::JobId, &'static str> {
    let deploy = run.jobs.iter().find(|job| job.name.as_str() == "deploy");
    deploy.map(|job| job.id).ok_or("the run has no deploy")
}

#[tokio::test]
async fn a_deploy_worker_prepares_the_oldest_waiting_deploys_until_they_are_leased_or_cancelled()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    store_secret(pool, project.id, "TOKEN", "refs/heads/main").await?;
    let (worker, _) = pair_named_worker(pool, "worker", vec!["nix".into()], 1).await?;
    let (deployer, _) =
        pair_named_worker(pool, "deployer", vec!["nix".into(), "deploy".into()], 1).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;

    let first = prepared_push(pool, project.id, 1, true).await?;
    let second = prepared_push(pool, project.id, 2, true).await?;
    let both = [deploy_job(&first)?, deploy_job(&second)?];
    assert_eq!(waiting_prepares(pool, &deployer).await?, both);
    assert_eq!(waiting_prepares(pool, &worker).await?, []);
    assert!(next_lease(pool, deployer.id).await?.is_none(), "preparing is not leasing");

    let build = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(build.run.id, first.run.id);
    assert_eq!(waiting_prepares(pool, &deployer).await?, both);
    let _ = finish_step(pool, worker.id, &build, failed_step()).await?;
    assert_eq!(waiting_prepares(pool, &deployer).await?, both[1..], "a failed check ends it");

    let build = lease_ready_job(pool, worker.id, ttl).await?;
    succeed_leased_job(pool, worker.id, build.job.id, build.lease_id, ttl).await?;
    assert_eq!(waiting_prepares(pool, &deployer).await?, both[1..], "it is ready but not leased");
    assert_eq!(next_lease(pool, deployer.id).await?.unwrap().job.id, both[1]);
    assert_eq!(waiting_prepares(pool, &deployer).await?, []);

    let third = prepared_push(pool, project.id, 3, true).await?;
    assert_eq!(waiting_prepares(pool, &deployer).await?, [deploy_job(&third)?]);
    let cancelled = pool
        .write(async |connection| {
            let reason = database::types::RunCancelReason::UserRequested;
            database::queries::ci_runs::cancel_run(connection, third.run.id, reason).await
        })
        .await?;
    assert!(matches!(cancelled, database::queries::ci_runs::CancelRunOutcome::Cancelled(_)));
    assert_eq!(waiting_prepares(pool, &deployer).await?, []);
    Ok(())
}

#[tokio::test]
async fn a_newer_ready_deploy_ends_the_prepare_command_that_it_replaces()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    store_secret(pool, project.id, "TOKEN", "refs/heads/main").await?;
    let (deployer, _) =
        pair_named_worker(pool, "deployer", vec!["nix".into(), "deploy".into()], 1).await?;
    let old = prepared_push(pool, project.id, 1, false).await?;
    assert_eq!(waiting_prepares(pool, &deployer).await?, [deploy_job(&old)?]);
    let checking = prepared_push(pool, project.id, 2, true).await?;
    let both = [deploy_job(&old)?, deploy_job(&checking)?];
    assert_eq!(waiting_prepares(pool, &deployer).await?, both, "its checks still run");
    let ready = prepared_push(pool, project.id, 3, false).await?;
    assert_eq!(waiting_prepares(pool, &deployer).await?, [deploy_job(&ready)?]);
    Ok(())
}

#[tokio::test]
async fn only_a_push_to_the_default_branch_that_may_get_its_secrets_is_prepared()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    store_secret(pool, project.id, "TOKEN", "refs/heads/*").await?;
    store_secret(pool, project.id, "TOKEN", "refs/tags/*").await?;
    store_secret(pool, project.id, "RELEASE", "refs/heads/release").await?;
    let (deployer, _) =
        pair_named_worker(pool, "deployer", vec!["nix".into(), "deploy".into()], 1).await?;
    let push = || database::queries::ci_runs::RunTrigger::Push { base_sha: None };
    let deploy = |spec: serde_json::Value| ci_step("deploy", vec!["build"], 1, spec);
    let prepared = || serde_json::json!({"secrets": ["TOKEN"], "prepare": true});
    let cases = [
        (push(), "refs/heads/main", prepared(), true),
        (push(), "refs/heads/release", prepared(), false),
        (push(), "refs/tags/v1", prepared(), false),
        (pull_request_trigger()?, "refs/pull/7/head", prepared(), false),
        (
            database::queries::ci_runs::RunTrigger::Manual {
                base_sha: None,
                inputs: database::types::ci::RunInputs::empty(),
            },
            "refs/heads/main",
            prepared(),
            false,
        ),
        (push(), "refs/heads/main", serde_json::json!({"secrets": ["TOKEN"]}), false),
        (
            push(),
            "refs/heads/main",
            serde_json::json!({"secrets": ["TOKEN"], "prepare": false}),
            false,
        ),
        (
            push(),
            "refs/heads/main",
            serde_json::json!({"secrets": ["TOKEN", "RELEASE"], "prepare": true}),
            false,
        ),
    ];
    let mut expected = Vec::new();
    for (index, (trigger, ref_name, spec, listed)) in cases.into_iter().enumerate() {
        let jobs = vec![ci_step("build", vec![], 1, serde_json::json!({}))?, deploy(spec)?];
        let run = run_on_ref(pool, project.id, trigger, ref_name, index + 1, jobs).await?;
        if listed {
            expected.push(deploy_job(&run)?);
        }
        assert_eq!(waiting_prepares(pool, &deployer).await?, expected, "case {index}");
    }
    assert_eq!(expected.len(), 1);
    Ok(())
}

#[tokio::test]
async fn a_worker_prepares_only_what_it_could_lease() -> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    store_secret(pool, project.id, "TOKEN", "refs/heads/main").await?;
    let (deployer, _) =
        pair_named_worker(pool, "deployer", vec!["nix".into(), "deploy".into()], 1).await?;
    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    let most = usize::from(database::queries::ci_runs::WAITING_PREPARES_MAX.get());
    let mut expected = Vec::new();
    for seed in 1..=most + 1 {
        expected.push(deploy_job(&prepared_push(pool, project.id, seed, true).await?)?);
    }
    expected.truncate(most);
    assert_eq!(waiting_prepares(pool, &deployer).await?, expected);
    for (stop, resume) in [
        ("UPDATE workers SET paused = TRUE", "UPDATE workers SET paused = FALSE"),
        ("UPDATE workers SET accepting_work = FALSE", "UPDATE workers SET accepting_work = TRUE"),
        ("UPDATE workers SET labels = '{nix}'", "UPDATE workers SET labels = '{nix,deploy}'"),
        ("UPDATE workers SET labels = '{deploy}'", "UPDATE workers SET labels = '{nix,deploy}'"),
        ("UPDATE projects SET enabled = FALSE", "UPDATE projects SET enabled = TRUE"),
        ("DELETE FROM project_secrets", "SELECT 1"),
    ] {
        client.execute(stop, &[]).await?;
        assert_eq!(waiting_prepares(pool, &deployer).await?, [], "{stop}");
        client.execute(resume, &[]).await?;
        if resume != "SELECT 1" {
            assert_eq!(waiting_prepares(pool, &deployer).await?, expected, "{resume}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn ready_deploys_require_passed_checks_and_explicit_opt_in()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    store_secret(pool, project.id, "TOKEN", "refs/heads/main").await?;
    let (worker, _) = pair_named_worker(pool, "worker", vec!["nix".into()], 1).await?;
    let (deployer, _) =
        pair_named_worker(pool, "deployer", vec!["nix".into(), "deploy".into()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    for seed in [1, 3] {
        let old = deploy_push(pool, project.id, seed, false, true).await?;
        deploy_push(pool, project.id, seed + 1, true, true).await?;
        let build = lease_and_start_job(pool, worker.id, ttl).await?;
        let failure = database::queries::ci_runs::JobCompletion::Failed {
            exit_code: std::num::NonZeroI32::new(1),
            summary_markdown: None,
        };
        if seed == 1 {
            let _ = finish_step(pool, worker.id, &build, failure.clone()).await?;
        }
        assert_eq!(lease_ready_job(pool, deployer.id, ttl).await?.run.id, old.run.id);
        if seed == 3 {
            let _ = finish_step(pool, worker.id, &build, failure).await?;
        }
    }
    let release = deploy_push(pool, project.id, 5, false, false).await?;
    deploy_push(pool, project.id, 6, false, true).await?;
    assert_eq!(lease_ready_job(pool, deployer.id, ttl).await?.run.id, release.run.id);
    Ok(())
}

#[tokio::test]
async fn ready_deploys_follow_push_history_across_late_delivery_and_rerun()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    store_secret(pool, project.id, "TOKEN", "refs/heads/main").await?;
    let (deployer, _) =
        pair_named_worker(pool, "deployer", vec!["nix".into(), "deploy".into()], 4).await?;
    let newest = deploy_push(pool, project.id, 3, false, true).await?;
    let older = deploy_push(pool, project.id, 2, false, true).await?;
    assert_eq!(next_lease(pool, deployer.id).await?.unwrap().run.id, newest.run.id);
    assert!(next_lease(pool, deployer.id).await?.is_none());
    let rerun = pool
        .write(async |connection| {
            database::queries::ci_runs::rerun_run(
                connection,
                older.run.id,
                database::queries::ci_runs::RerunRunMode::All,
            )
            .await
        })
        .await?;
    assert!(matches!(rerun, database::queries::ci_runs::RerunRunOutcome::Requeued(_)));
    assert!(next_lease(pool, deployer.id).await?.is_none());
    assert_eq!(
        read_run(pool, newest.run.id).await?.jobs[0].lifecycle.state(),
        database::types::JobState::Leased
    );
    Ok(())
}

#[tokio::test]
async fn ready_deploys_bound_replacements_and_roll_back_without_dependencies()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    store_secret(pool, project.id, "TOKEN", "refs/heads/main").await?;
    let (deployer, _) =
        pair_named_worker(pool, "deployer", vec!["nix".into(), "deploy".into()], 1).await?;
    let limit = database::queries::ci_runs::REPLACEMENTS_PER_LEASE_MAX;
    let first = deploy_push(pool, project.id, 1, false, true).await?;
    for seed in 2..=limit {
        deploy_push(pool, project.id, seed, false, true).await?;
    }
    let last = deploy_push(pool, project.id, limit + 1, false, true).await?;
    assert!(next_lease(pool, deployer.id).await?.is_none());
    assert_eq!(
        read_run(pool, last.run.id).await?.run.lifecycle.state(),
        database::types::RunState::Pending
    );
    assert_eq!(next_lease(pool, deployer.id).await?.unwrap().run.id, last.run.id);
    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    let id = *first.jobs[0].id;
    let error = client
        .execute("UPDATE jobs SET replaced_by_run_id = NULL WHERE id = $1", &[&id])
        .await
        .unwrap_err();
    assert_eq!(error.as_db_error().unwrap().constraint(), Some("jobs_check_replacement"));
    client
        .batch_execute(include_str!(
            "../../migrations/2026-12-20-193000-0000_skip_waiting_deploy/down.sql"
        ))
        .await?;
    let row = client
        .query_one("SELECT condition_skipped IS NULL FROM jobs WHERE id = $1", &[&id])
        .await?;
    assert!(row.get::<_, bool>(0));
    Ok(())
}

#[tokio::test]
async fn ready_deploys_do_not_follow_obsolete_pushes_past_a_reset()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    store_secret(pool, project.id, "TOKEN", "refs/heads/main").await?;
    let (deployer, _) =
        pair_named_worker(pool, "deployer", vec!["nix".into(), "deploy".into()], 1).await?;
    let tip = deploy_push(pool, project.id, 1, false, true).await?;
    let previous = deploy_push(pool, project.id, 2, false, true).await?;
    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    let rows = client.execute(
        "INSERT INTO github_ref_heads (project_id, ref_name, source_ref, head_sha, previous_sha)
         SELECT a.project_id, a.ref_name, a.ref_name, a.head_sha, b.head_sha
         FROM runs a, runs b WHERE a.id = $1 AND b.id = $2",
        &[&*tip.run.id, &*previous.run.id]
    ).await?;
    assert_eq!(rows, 1);
    let leased = next_lease(pool, deployer.id).await?.unwrap();
    assert_eq!(leased.run.id, tip.run.id);
    let (second, _) =
        pair_named_worker(pool, "second", vec!["nix".into(), "deploy".into()], 1).await?;
    assert!(next_lease(pool, second.id).await?.is_none());
    let replaced = read_run(pool, previous.run.id).await?;
    assert!(matches!(
        replaced.jobs[0].lifecycle,
        database::queries::ci_runs::JobLifecycle::Skipped {
            reason: database::queries::ci_runs::SkipReason::Replaced(by), ..
        } if by == tip.run.id
    ));
    Ok(())
}

#[tokio::test]
async fn ready_deploys_exclude_independent_pushes_from_history()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    store_secret(pool, project.id, "TOKEN", "refs/heads/main").await?;
    let (deployer, _) =
        pair_named_worker(pool, "deployer", vec!["nix".into(), "deploy".into()], 3).await?;
    let first = deploy_push(pool, project.id, 1, false, true).await?;
    let direct = run_on_ref(
        pool,
        project.id,
        database::queries::ci_runs::RunTrigger::Push { base_sha: Some(first.run.head_sha) },
        "refs/heads/main",
        2,
        vec![ci_step(
            "deploy",
            vec![],
            1,
            serde_json::json!({
                "secrets": ["TOKEN"], "skip_if_newer_ready": true
            }),
        )?],
    )
    .await?;
    let last = deploy_push(pool, project.id, 3, false, true).await?;
    for expected in [first, direct, last] {
        let lease = next_lease(pool, deployer.id).await?.unwrap();
        assert_eq!(lease.run.id, expected.run.id);
        assert_eq!(lease.job.id, expected.jobs[0].id);
    }
    Ok(())
}

async fn set_worker_fallback(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    fallback: bool,
) -> Result<database::queries::ci_workers::Worker, Box<dyn std::error::Error>> {
    let outcome = pool
        .write(async |connection| {
            database::queries::ci_workers::update_worker(
                connection,
                worker_id,
                &database::queries::ci_workers::WorkerUpdate {
                    paused: None,
                    max_concurrency: None,
                    labels: None,
                    drain: None,
                    fallback: Some(fallback),
                    code_rule: None,
                    scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::Keep,
                },
            )
            .await
        })
        .await?;
    let database::queries::ci_workers::UpdateWorkerOutcome::Updated(worker) = outcome else {
        return Err(format!("expected Updated, got {outcome:?}").into());
    };
    assert_eq!(worker.fallback, fallback);
    Ok(worker)
}

#[tokio::test]
async fn lost_lease_requeues_check_to_pass_and_step_failure_is_not_retried()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker_a, _) = pair_named_worker(pool, "flaky-box", vec!["nix".into()], 2).await?;
    let (worker_b, _) = pair_named_worker(pool, "steady-box", vec!["nix".into()], 2).await?;
    let ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();

    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main")?,
        head_sha: "a".repeat(40).parse()?,
        actor: database::types::GithubActor::try_from("lorenzolfm")?,
        jobs: vec![
            job_spec("flake-check", database::types::JobKind::NixBuild, vec![], 1)?,
            ci_step("lint", vec![], 1, serde_json::json!({}))?,
        ],
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = pool
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await?
    else {
        panic!("expected Created");
    };
    let check_id = created.jobs[0].id;
    let step_id = created.jobs[1].id;

    let first_check = lease_ready_job(pool, worker_a.id, ttl).await?;
    assert_eq!(first_check.job.id, check_id);
    assert_eq!(first_check.job.max_attempts.get(), 1);
    let first_step = lease_ready_job(pool, worker_a.id, ttl).await?;
    assert_eq!(first_step.job.id, step_id);

    setup.advance(std::time::Duration::from_secs(31));
    let batch = std::num::NonZeroU16::new(32).unwrap();
    let expired = pool
        .write(async |connection| {
            database::queries::ci_runs::expire_stale_leases_detailed(connection, batch).await
        })
        .await?;
    assert_eq!(expired.total(), 2);
    assert_eq!(expired.terminated, []);

    let retry_check = lease_ready_job(pool, worker_b.id, ttl).await?;
    assert_eq!(retry_check.job.id, check_id);
    assert_eq!(*retry_check.job.attempt, 2);
    assert_eq!(retry_check.job.max_attempts.get(), 2);
    assert_eq!(
        retry_check.job.lost_on_workers.as_ref().unwrap().as_slice(),
        std::slice::from_ref(&worker_a.name)
    );
    let started = pool
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker_b.id,
                check_id,
                retry_check.lease_id,
                ttl,
                true,
            )
            .await
        })
        .await?;
    assert!(matches!(started, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
    let passed = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker_b.id,
                check_id,
                retry_check.lease_id,
                &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(
        passed,
        database::queries::ci_runs::CompleteJobOutcome::Completed { ref job, .. }
            if job.lifecycle.state() == database::types::JobState::Succeeded
    ));

    let retry_step = lease_ready_job(pool, worker_b.id, ttl).await?;
    assert_eq!(retry_step.job.id, step_id);
    assert_eq!(*retry_step.job.attempt, 2);
    assert_eq!(retry_step.job.max_attempts.get(), 2);
    let failed = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker_b.id,
                step_id,
                retry_step.lease_id,
                &database::queries::ci_runs::JobCompletion::Failed {
                    exit_code: std::num::NonZeroI32::new(1),
                    summary_markdown: None,
                },
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(
        failed,
        database::queries::ci_runs::CompleteJobOutcome::Completed { ref job, .. }
            if job.lifecycle.state() == database::types::JobState::Failed
    ));

    let direct_fail_run = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main")?,
        head_sha: "b".repeat(40).parse()?,
        actor: database::types::GithubActor::try_from("lorenzolfm")?,
        jobs: vec![ci_step("unit", vec![], 1, serde_json::json!({}))?],
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(direct) = pool
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &direct_fail_run).await
        })
        .await?
    else {
        panic!("expected Created");
    };
    let leased = lease_ready_job(pool, worker_b.id, ttl).await?;
    assert_eq!(leased.job.id, direct.jobs[0].id);
    let direct_failed = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker_b.id,
                leased.job.id,
                leased.lease_id,
                &database::queries::ci_runs::JobCompletion::Failed {
                    exit_code: std::num::NonZeroI32::new(1),
                    summary_markdown: None,
                },
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(
        direct_failed,
        database::queries::ci_runs::CompleteJobOutcome::Completed { ref job, .. }
            if job.lifecycle.state() == database::types::JobState::Failed
    ));
    Ok(())
}

#[tokio::test]
async fn lost_lease_limit_ends_as_worker_lost_with_worker_names_even_when_max_attempts_is_high()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker_a, _) = pair_named_worker(pool, "alpha-box", vec!["nix".into()], 1).await?;
    let (worker_b, _) = pair_named_worker(pool, "beta-box", vec!["nix".into()], 1).await?;
    let (worker_c, _) = pair_named_worker(pool, "gamma-box", vec!["nix".into()], 1).await?;
    let ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();

    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main")?,
        head_sha: "c".repeat(40).parse()?,
        actor: database::types::GithubActor::try_from("lorenzolfm")?,
        jobs: vec![job_spec("oom-check", database::types::JobKind::NixBuild, vec![], 5)?],
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = pool
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await?
    else {
        panic!("expected Created");
    };
    let job_id = created.jobs[0].id;
    let batch = std::num::NonZeroU16::new(32).unwrap();

    for (index, worker) in [&worker_a, &worker_b, &worker_c].into_iter().enumerate() {
        let leased = lease_ready_job(pool, worker.id, ttl).await?;
        assert_eq!(leased.job.id, job_id);
        setup.advance(std::time::Duration::from_secs(31));
        let expired = pool
            .write(async |connection| {
                database::queries::ci_runs::expire_stale_leases_detailed(connection, batch).await
            })
            .await?;
        assert_eq!(expired.total(), 1);
        if index < 2 {
            assert_eq!(expired.terminated, []);
        } else {
            assert_eq!(expired.terminated.len(), 1);
            assert_eq!(expired.terminated[0].state, database::types::TerminalJobState::WorkerLost);
        }
    }

    let final_run = read_run(pool, created.run.id).await?;
    assert_eq!(final_run.run.lifecycle.state(), database::types::RunState::Failed);
    let lost = &final_run.jobs[0];
    assert!(lost.ended_by_lost_lease());
    let database::queries::ci_runs::JobLifecycle::WorkerLost { reason, .. } = &lost.lifecycle
    else {
        panic!("expected WorkerLost LeaseLost with summary, got {:?}", lost.lifecycle);
    };
    let database::queries::ci_runs::WorkerLostReason::LeaseLost { summary_markdown } = reason
    else {
        panic!("expected LeaseLost with summary, got {reason:?}");
    };
    let summary = summary_markdown.as_ref().expect("lost-lease summary must be present");
    assert!(summary.as_str().contains("alpha-box"), "{}", summary.as_str());
    assert!(summary.as_str().contains("beta-box"), "{}", summary.as_str());
    assert!(summary.as_str().contains("gamma-box"), "{}", summary.as_str());
    assert_eq!(
        lost.lost_on_workers.as_ref().unwrap().as_slice(),
        &[worker_a.name, worker_b.name, worker_c.name]
    );
    Ok(())
}

#[tokio::test]
async fn lost_lease_retry_routes_to_fallback_unless_fallback_is_unavailable()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (flaky, _) = pair_named_worker(pool, "desktop", vec!["nix".into()], 2).await?;
    let (reliable, _) = pair_named_worker(pool, "homelab-2", vec!["nix".into()], 2).await?;
    set_worker_fallback(pool, reliable.id, true).await?;
    let ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();
    let batch = std::num::NonZeroU16::new(32).unwrap();

    let make_run = |hex: &str| {
        let input = database::queries::ci_runs::CreateRunInput {
            project_id: project.id,
            trigger: database::queries::ci_runs::RunTrigger::Manual {
                base_sha: None,
                inputs: database::types::ci::RunInputs::empty(),
            },
            ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
            head_sha: hex.repeat(40).parse().unwrap(),
            actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
            jobs: vec![job_spec("check", database::types::JobKind::NixBuild, vec![], 1).unwrap()],
        };
        async move {
            let database::queries::ci_runs::CreateRunOutcome::Created(created) = pool
                .write(async |connection| {
                    database::queries::ci_runs::create_run(connection, &input).await
                })
                .await
                .unwrap()
            else {
                panic!("expected Created");
            };
            created
        }
    };

    let run1 = make_run("1").await;
    let first = lease_ready_job(pool, flaky.id, ttl).await?;
    assert_eq!(first.job.id, run1.jobs[0].id);
    setup.advance(std::time::Duration::from_secs(31));
    let expired = pool
        .write(async |connection| {
            database::queries::ci_runs::expire_stale_leases_detailed(connection, batch).await
        })
        .await?;
    assert_eq!(expired.total(), 1);

    assert!(
        next_lease(pool, flaky.id).await?.is_none(),
        "non-fallback worker must not take retry while matching fallback worker is online"
    );
    let fallback_lease = lease_ready_job(pool, reliable.id, ttl).await?;
    assert_eq!(fallback_lease.job.id, run1.jobs[0].id);
    assert_eq!(fallback_lease.worker_name, reliable.name);

    setup.advance(std::time::Duration::from_secs(31));
    pool.write(async |connection| {
        database::queries::ci_runs::expire_stale_leases_detailed(connection, batch).await
    })
    .await?;

    let paused = pool
        .write(async |connection| {
            database::queries::ci_workers::update_worker(
                connection,
                reliable.id,
                &database::queries::ci_workers::WorkerUpdate {
                    paused: Some(true),
                    max_concurrency: None,
                    labels: None,
                    drain: None,
                    fallback: None,
                    code_rule: None,
                    scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::Keep,
                },
            )
            .await
        })
        .await?;
    assert!(matches!(paused, database::queries::ci_workers::UpdateWorkerOutcome::Updated(_)));
    let taken_while_paused = lease_ready_job(pool, flaky.id, ttl).await?;
    assert_eq!(taken_while_paused.job.id, run1.jobs[0].id);

    let resumed = pool
        .write(async |connection| {
            database::queries::ci_workers::update_worker(
                connection,
                reliable.id,
                &database::queries::ci_workers::WorkerUpdate {
                    paused: Some(false),
                    max_concurrency: None,
                    labels: None,
                    drain: None,
                    fallback: None,
                    code_rule: None,
                    scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::Keep,
                },
            )
            .await
        })
        .await?;
    assert!(matches!(resumed, database::queries::ci_workers::UpdateWorkerOutcome::Updated(_)));
    let run2 = make_run("2").await;
    let leased2 = lease_ready_job(pool, flaky.id, ttl).await?;
    assert_eq!(leased2.job.id, run2.jobs[0].id);
    setup.advance(std::time::Duration::from_secs(40));
    let offline = pool
        .write(async |connection| {
            database::queries::ci_workers::mark_stale_workers_offline(
                connection,
                database::queries::ci_workers::WORKER_OFFLINE_AFTER_DEFAULT,
                batch,
            )
            .await
        })
        .await?;
    assert!(offline >= 1);
    pool.write(async |connection| {
        database::queries::ci_runs::expire_stale_leases_detailed(connection, batch).await
    })
    .await?;
    let hb = pool
        .write(async |connection| {
            database::queries::ci_workers::heartbeat(
                connection,
                flaky.id,
                *flaky.hardware,
                flaky.capabilities,
                true,
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(hb, database::queries::ci_workers::HeartbeatOutcome::Recorded(_)));
    let taken_while_offline = lease_ready_job(pool, flaky.id, ttl).await?;
    assert_eq!(taken_while_offline.job.id, run2.jobs[0].id);
    Ok(())
}

#[tokio::test]
async fn cancelled_run_jobs_are_not_requeued_and_batch_jobs_keep_current_behaviour()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "batch-and-ci", vec!["nix".into()], 4).await?;
    let fuzz_caps = worker.capabilities.with_fuzz(true);
    let hb = pool
        .write(async |connection| {
            database::queries::ci_workers::heartbeat(
                connection,
                worker.id,
                *worker.hardware,
                fuzz_caps,
                true,
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(hb, database::queries::ci_workers::HeartbeatOutcome::Recorded(_)));
    let (fallback, _) = pair_named_worker(pool, "fallback-box", vec!["nix".into()], 2).await?;
    set_worker_fallback(pool, fallback.id, true).await?;
    let ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();
    let batch = std::num::NonZeroU16::new(32).unwrap();

    let ci_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main")?,
        head_sha: "d".repeat(40).parse()?,
        actor: database::types::GithubActor::try_from("lorenzolfm")?,
        jobs: vec![job_spec("check", database::types::JobKind::NixBuild, vec![], 1)?],
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(ci_run) = pool
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &ci_input).await
        })
        .await?
    else {
        panic!("expected Created");
    };
    let leased_ci = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(leased_ci.job.id, ci_run.jobs[0].id);

    let cancelled = pool
        .write(async |connection| {
            database::queries::ci_runs::cancel_run(
                connection,
                ci_run.run.id,
                database::types::RunCancelReason::UserRequested,
            )
            .await
        })
        .await?;
    assert!(matches!(cancelled, database::queries::ci_runs::CancelRunOutcome::Cancelled(_)));

    setup.advance(std::time::Duration::from_secs(31));
    let expired = pool
        .write(async |connection| {
            database::queries::ci_runs::expire_stale_leases_detailed(connection, batch).await
        })
        .await?;
    assert_eq!(expired.total(), 0);
    let after_cancel = read_run(pool, ci_run.run.id).await?;
    assert_eq!(after_cancel.jobs[0].lifecycle.state(), database::types::JobState::Cancelled);
    assert!(next_lease(pool, fallback.id).await?.is_none());

    let batch_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main")?,
        head_sha: "e".repeat(40).parse()?,
        actor: database::types::GithubActor::try_from("lorenzolfm")?,
        jobs: vec![
            job_spec("fuzz-one", database::types::JobKind::Fuzz, vec![], 1)?,
            job_spec("mutate-one", database::types::JobKind::Mutation, vec![], 1)?,
        ],
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(batch_run) = pool
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &batch_input).await
        })
        .await?
    else {
        panic!("expected Created");
    };
    for expected in &batch_run.jobs {
        let leased = lease_ready_job(pool, worker.id, ttl).await?;
        assert_eq!(leased.job.id, expected.id);
        setup.advance(std::time::Duration::from_secs(31));
        let expired = pool
            .write(async |connection| {
                database::queries::ci_runs::expire_stale_leases_detailed(connection, batch).await
            })
            .await?;
        assert_eq!(expired.total(), 1);
        assert_eq!(expired.terminated.len(), 1);
        assert_eq!(expired.terminated[0].state, database::types::TerminalJobState::WorkerLost);
    }
    let finished_batch = read_run(pool, batch_run.run.id).await?;
    for job in &finished_batch.jobs {
        assert_eq!(job.lifecycle.state(), database::types::JobState::WorkerLost);
        assert!(job.ended_by_lost_lease());
        assert!(job.lost_on_workers.is_none());
        let database::queries::ci_runs::JobLifecycle::WorkerLost {
            reason: database::queries::ci_runs::WorkerLostReason::LeaseLost { summary_markdown },
            ..
        } = &job.lifecycle
        else {
            panic!("expected WorkerLost LeaseLost");
        };
        let summary = summary_markdown.as_ref().expect("the summary names the worker");
        assert!(summary.as_str().contains("did not report this run's results"));
    }
    Ok(())
}

#[tokio::test]
async fn lost_lease_preserves_delayed_retry_budget_and_non_matching_fallback_does_not_block()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) =
        pair_named_worker(pool, "general-box", vec!["nix".into(), "gpu".into()], 2).await?;
    let (other_fallback, _) =
        pair_named_worker(pool, "no-gpu-fallback", vec!["nix".into()], 2).await?;
    set_worker_fallback(pool, other_fallback.id, true).await?;
    let (deploy_fallback, _) = pair_named_worker(
        pool,
        "deploy-fallback",
        vec!["nix".into(), "gpu".into(), "deploy".into()],
        2,
    )
    .await?;
    set_worker_fallback(pool, deploy_fallback.id, true).await?;
    let ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();
    let batch = std::num::NonZeroU16::new(32).unwrap();

    let mut step = ci_step("flaky", vec![], 2, serde_json::json!({ "retries": 1 }))?;
    step.required_labels = database::types::ci::Labels::parse(vec!["nix".into(), "gpu".into()])?;
    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main")?,
        head_sha: "f".repeat(40).parse()?,
        actor: database::types::GithubActor::try_from("lorenzolfm")?,
        jobs: vec![step],
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = pool
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await?
    else {
        panic!("expected Created");
    };
    let job_id = created.jobs[0].id;

    let first = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(first.job.id, job_id);
    setup.advance(std::time::Duration::from_secs(31));
    pool.write(async |connection| {
        database::queries::ci_runs::expire_stale_leases_detailed(connection, batch).await
    })
    .await?;

    let second = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(second.job.id, job_id);
    assert_eq!(*second.job.attempt, 2);
    assert_eq!(second.job.max_attempts.get(), 3);

    let failed = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                job_id,
                second.lease_id,
                &database::queries::ci_runs::JobCompletion::Failed {
                    exit_code: std::num::NonZeroI32::new(1),
                    summary_markdown: None,
                },
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(failed, database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }));

    setup.advance(std::time::Duration::from_secs(59));
    assert!(next_lease(pool, worker.id).await?.is_none());
    setup.advance(std::time::Duration::from_secs(1));
    let third = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(third.job.id, job_id);
    assert_eq!(*third.job.attempt, 3);

    let final_fail = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                job_id,
                third.lease_id,
                &database::queries::ci_runs::JobCompletion::Failed {
                    exit_code: std::num::NonZeroI32::new(1),
                    summary_markdown: None,
                },
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(
        final_fail,
        database::queries::ci_runs::CompleteJobOutcome::Completed { ref job, .. }
            if job.lifecycle.state() == database::types::JobState::Failed
    ));

    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    let err = client
        .execute(
            "UPDATE jobs SET lost_on_workers = ARRAY['a', 'b', 'c'] WHERE id = $1",
            &[&*job_id],
        )
        .await
        .unwrap_err();
    assert_eq!(err.as_db_error().and_then(|e| e.constraint()), Some("jobs_lost_on_workers"));
    let terminal_err = client
        .execute("UPDATE jobs SET lost_on_workers = ARRAY['other-box'] WHERE id = $1", &[&*job_id])
        .await
        .unwrap_err();
    assert_eq!(
        terminal_err.as_db_error().and_then(|e| e.constraint()),
        Some("jobs_check_lost_leases"),
    );
    Ok(())
}

#[tokio::test]
async fn infra_failed_after_lost_lease_is_not_spoofed_and_revoke_requeues_for_fallback()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (flaky, _) = pair_named_worker(pool, "flaky-worker", vec!["nix".into()], 2).await?;
    let (fallback, _) = pair_named_worker(pool, "fallback-worker", vec!["nix".into()], 2).await?;
    set_worker_fallback(pool, fallback.id, true).await?;
    let ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();

    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main")?,
        head_sha: "9".repeat(40).parse()?,
        actor: database::types::GithubActor::try_from("lorenzolfm")?,
        jobs: vec![job_spec("check", database::types::JobKind::NixBuild, vec![], 1)?],
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = pool
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await?
    else {
        panic!("expected Created");
    };
    let job_id = created.jobs[0].id;

    let first = lease_ready_job(pool, flaky.id, ttl).await?;
    assert_eq!(first.job.id, job_id);

    let revoked = pool
        .write(async |connection| {
            database::queries::ci_workers::revoke_worker_detailed(connection, flaky.id).await
        })
        .await?;
    let database::queries::ci_workers::RevokeWorkerDetailedOutcome::Revoked {
        requeued_jobs,
        terminated_jobs,
        terminated_runs,
        ..
    } = revoked
    else {
        panic!("expected Revoked, got {revoked:?}");
    };
    assert_eq!(requeued_jobs, vec![(created.run.id, created.jobs[0].name.clone())]);
    assert_eq!(terminated_jobs, []);
    assert_eq!(terminated_runs, []);

    let second = lease_ready_job(pool, fallback.id, ttl).await?;
    assert_eq!(second.job.id, job_id);
    let lost = second.job.lost_on_workers.clone().expect("lost_on_workers recorded on revoke");
    assert_eq!(lost.as_slice(), std::slice::from_ref(&flaky.name));

    let spoofed = database::types::SummaryMarkdown::try_from(
        database::queries::ci_runs::lost_lease_summary_text(&lost),
    )?;
    let infra_failed = database::queries::ci_runs::JobCompletion::InfraFailed {
        summary_markdown: Some(spoofed.clone()),
    };
    let retried = finish_step(pool, fallback.id, &second, infra_failed.clone()).await?;
    assert!(
        matches!(retried, database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }),
        "{retried:?}"
    );
    let third = lease_ready_job(pool, fallback.id, ttl).await?;
    assert_eq!(third.job.id, job_id);
    let completed = finish_step(pool, fallback.id, &third, infra_failed).await?;
    let database::queries::ci_runs::CompleteJobOutcome::Completed { job, .. } = completed else {
        panic!("expected Completed, got {completed:?}");
    };
    assert!(!job.ended_by_lost_lease());
    assert!(matches!(
        &job.lifecycle,
        database::queries::ci_runs::JobLifecycle::WorkerLost {
            reason: database::queries::ci_runs::WorkerLostReason::InfraFailed { summary_markdown },
            ..
        } if summary_markdown == &spoofed
    ));
    Ok(())
}

#[tokio::test]
async fn rerun_job_with_options_enforces_scope_and_active_dependent_guard()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "scope-worker", vec!["nix".into()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let run = create_run_with_jobs(
        pool,
        project.id,
        4,
        vec![
            ci_step("build", vec![], 1, serde_json::json!({}))?,
            ci_step("deploy", vec!["build"], 1, serde_json::json!({}))?,
            ci_step("cleanup", vec!["build"], 1, serde_json::json!({"when_status": "always"}))?,
        ],
    )
    .await?;
    let build = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(build.job.name.as_str(), "build");
    let failure = database::queries::ci_runs::JobCompletion::Failed {
        exit_code: std::num::NonZeroI32::new(1),
        summary_markdown: None,
    };
    let database::queries::ci_runs::CompleteJobOutcome::Completed { .. } =
        finish_step(pool, worker.id, &build, failure.clone()).await?
    else {
        panic!("expected build failure");
    };

    let cleanup = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(cleanup.job.name.as_str(), "cleanup");

    for scope in [
        database::queries::ci_runs::RerunJobScope::JobOnly,
        database::queries::ci_runs::RerunJobScope::WithDownstream,
    ] {
        let active = pool
            .write(async |connection| {
                database::queries::ci_runs::rerun_job_with_options(connection, build.job.id, scope)
                    .await
            })
            .await?;
        assert_eq!(active, database::queries::ci_runs::RerunJobOutcome::ActiveDependent);
    }

    succeed_leased_job(pool, worker.id, cleanup.job.id, cleanup.lease_id, ttl).await?;

    let job_only = pool
        .write(async |connection| {
            database::queries::ci_runs::rerun_job_with_options(
                connection,
                build.job.id,
                database::queries::ci_runs::RerunJobScope::JobOnly,
            )
            .await
        })
        .await?;
    let database::queries::ci_runs::RerunJobOutcome::Requeued { requeued_dependents, .. } =
        job_only
    else {
        panic!("expected JobOnly requeue");
    };
    assert_eq!(requeued_dependents.len(), 0);

    let after_job_only = read_run(pool, run.run.id).await?;
    assert_eq!(after_job_only.jobs[0].lifecycle.state(), database::types::JobState::Queued);
    assert_eq!(after_job_only.jobs[1].lifecycle.state(), database::types::JobState::Cancelled);
    assert_eq!(after_job_only.jobs[2].lifecycle.state(), database::types::JobState::Succeeded);

    let retry = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(retry.job.id, build.job.id);
    let database::queries::ci_runs::CompleteJobOutcome::Completed { .. } =
        finish_step(pool, worker.id, &retry, failure).await?
    else {
        panic!("expected retry failure");
    };

    let with_downstream = pool
        .write(async |connection| {
            database::queries::ci_runs::rerun_job_with_options(
                connection,
                build.job.id,
                database::queries::ci_runs::RerunJobScope::WithDownstream,
            )
            .await
        })
        .await?;
    let database::queries::ci_runs::RerunJobOutcome::Requeued { requeued_dependents, .. } =
        with_downstream
    else {
        panic!("expected WithDownstream requeue");
    };
    assert_eq!(requeued_dependents.len(), 1);
    assert_eq!(requeued_dependents[0].name.as_str(), "deploy");
    let after_cascade = read_run(pool, run.run.id).await?;
    assert_eq!(after_cascade.jobs[2].lifecycle.state(), database::types::JobState::Succeeded);
    Ok(())
}

fn matrix_step(
    name: &str,
    group: &str,
    fail_fast: bool,
    max_parallel: Option<i16>,
    max_attempts: i16,
    allow_failure: bool,
) -> Result<database::queries::ci_runs::NewJobSpec, Box<dyn std::error::Error>> {
    let mut spec =
        ci_step(name, vec![], max_attempts, serde_json::json!({ "allow_failure": allow_failure }))?;
    spec.matrix = Some(database::queries::ci_runs::JobMatrixSpec {
        group: database::types::JobName::try_from(group)?,
        fail_fast,
        max_parallel: max_parallel.map(database::types::PositiveSmallint::try_from).transpose()?,
    });
    Ok(spec)
}

#[tokio::test]
async fn matrix_max_parallel_limits_concurrent_leases_and_releases_on_completion()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (w1, _) = pair_named_worker(pool, "m-w1", vec!["nix".into()], 2).await?;
    let (w2, _) = pair_named_worker(pool, "m-w2", vec!["nix".into()], 2).await?;
    let (w3, _) = pair_named_worker(pool, "m-w3", vec!["nix".into()], 2).await?;
    let (w4, _) = pair_named_worker(pool, "m-w4", vec!["nix".into()], 2).await?;

    let created = create_run_with_jobs(
        pool,
        project.id,
        101,
        vec![
            matrix_step("test-a", "test", true, Some(2), 1, false)?,
            matrix_step("test-b", "test", true, Some(2), 1, false)?,
            matrix_step("test-c", "test", true, Some(2), 1, false)?,
            matrix_step("test-d", "test", true, Some(2), 1, false)?,
        ],
    )
    .await?;

    let (l1, l2, l3, l4) = tokio::join!(
        next_lease(pool, w1.id),
        next_lease(pool, w2.id),
        next_lease(pool, w3.id),
        next_lease(pool, w4.id),
    );
    let mut leased = Vec::new();
    for (worker_id, outcome) in [(w1.id, l1?), (w2.id, l2?), (w3.id, l3?), (w4.id, l4?)] {
        if let Some(job) = outcome {
            leased.push((worker_id, job));
        }
    }
    assert_eq!(leased.len(), 2);

    let (first_worker, first_lease) = leased.remove(0);
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let started = pool
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                first_worker,
                first_lease.job.id,
                first_lease.lease_id,
                lease_ttl,
                true,
            )
            .await
        })
        .await?;
    assert!(matches!(started, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));

    let completed = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                first_worker,
                first_lease.job.id,
                first_lease.lease_id,
                &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(completed, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));

    let third = next_lease(pool, w3.id).await?;
    assert!(third.is_some());
    assert!(next_lease(pool, w4.id).await?.is_none());

    let run = read_run(pool, created.run.id).await?;
    let active = run
        .jobs
        .iter()
        .filter(|job| {
            matches!(
                job.lifecycle.state(),
                database::types::JobState::Leased
                    | database::types::JobState::Running
                    | database::types::JobState::Stopping
            )
        })
        .count();
    assert_eq!(active, 2);

    let other_run = create_run_with_jobs(
        pool,
        project.id,
        102,
        vec![
            matrix_step("test-x", "test", true, Some(1), 1, false)?,
            matrix_step("test-y", "test", true, Some(1), 1, false)?,
            job_spec("lint", database::types::JobKind::Step, vec![], 1)?,
        ],
    )
    .await?;
    let (w5, _) = pair_named_worker(pool, "m-w5", vec!["nix".into()], 3).await?;
    let mut other_leased = Vec::new();
    while let Some(job) = next_lease(pool, w5.id).await? {
        if job.run.id == other_run.run.id {
            other_leased.push(job.job.name.as_str().to_owned());
        }
    }
    assert_eq!(other_leased.len(), 2);
    assert!(other_leased.contains(&"lint".to_owned()));
    Ok(())
}

#[tokio::test]
async fn matrix_fail_fast_cancels_queued_and_active_siblings_and_signals_renew_lease()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (w1, _) = pair_named_worker(pool, "ff-w1", vec!["nix".into()], 3).await?;
    let (w2, _) = pair_named_worker(pool, "ff-w2", vec!["nix".into()], 3).await?;
    let (w3, _) = pair_named_worker(pool, "ff-w3", vec!["nix".into()], 3).await?;

    let created = create_run_with_jobs(
        pool,
        project.id,
        201,
        vec![
            matrix_step("test-a", "test", true, Some(2), 1, false)?,
            matrix_step("test-b", "test", true, Some(2), 1, false)?,
            matrix_step("test-c", "test", true, Some(2), 1, false)?,
            job_spec("after-test", database::types::JobKind::Step, vec!["test-a"], 1)?,
            job_spec("unrelated", database::types::JobKind::Step, vec![], 1)?,
        ],
    )
    .await?;

    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let l1 = next_lease(pool, w1.id).await?.unwrap();
    let l2 = next_lease(pool, w2.id).await?.unwrap();
    let l3 = next_lease(pool, w3.id).await?.unwrap();
    let leases = [(w1.id, l1), (w2.id, l2), (w3.id, l3)];

    for (worker_id, lease) in &leases {
        let started = pool
            .write(async |connection| {
                database::queries::ci_runs::renew_lease(
                    connection,
                    *worker_id,
                    lease.job.id,
                    lease.lease_id,
                    lease_ttl,
                    true,
                )
                .await
            })
            .await?;
        assert!(matches!(started, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
    }

    let (fail_worker, fail_lease) = leases
        .iter()
        .find(|(_, l)| l.job.name.as_str() == "test-a")
        .ok_or("missing test-a lease")?;
    let (sibling_worker, sibling_lease) = leases
        .iter()
        .find(|(_, l)| l.job.name.as_str() == "test-b")
        .ok_or("missing test-b lease")?;
    let (unrelated_worker, unrelated_lease) = leases
        .iter()
        .find(|(_, l)| l.job.name.as_str() == "unrelated")
        .ok_or("missing unrelated lease")?;

    let failed = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                *fail_worker,
                fail_lease.job.id,
                fail_lease.lease_id,
                &database::queries::ci_runs::JobCompletion::Failed {
                    exit_code: std::num::NonZeroI32::new(1),
                    summary_markdown: None,
                },
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(failed, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));

    let run = read_run(pool, created.run.id).await?;
    let state_of = |name: &str| {
        run.jobs.iter().find(|job| job.name.as_str() == name).unwrap().lifecycle.state()
    };
    assert_eq!(state_of("test-a"), database::types::JobState::Failed);
    assert_eq!(state_of("test-b"), database::types::JobState::Cancelled);
    assert_eq!(state_of("test-c"), database::types::JobState::Cancelled);
    assert_eq!(state_of("after-test"), database::types::JobState::Cancelled);
    assert_eq!(state_of("unrelated"), database::types::JobState::Running);

    let sibling_renew = pool
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                *sibling_worker,
                sibling_lease.job.id,
                sibling_lease.lease_id,
                lease_ttl,
                false,
            )
            .await
        })
        .await?;
    assert_eq!(sibling_renew, database::queries::ci_runs::RenewLeaseOutcome::Cancelled);

    let unrelated_renew = pool
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                *unrelated_worker,
                unrelated_lease.job.id,
                unrelated_lease.lease_id,
                lease_ttl,
                false,
            )
            .await
        })
        .await?;
    assert!(matches!(
        unrelated_renew,
        database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }
    ));
    Ok(())
}

#[tokio::test]
async fn matrix_fail_fast_respects_false_allow_failure_and_retries()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "ff-opt-w1", vec!["nix".into()], 8).await?;
    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;

    let run_disabled = create_run_with_jobs(
        pool,
        project.id,
        301,
        vec![
            matrix_step("no-ff-a", "no-ff", false, None, 1, false)?,
            matrix_step("no-ff-b", "no-ff", false, None, 1, false)?,
        ],
    )
    .await?;
    let l1 = next_lease(pool, worker.id).await?.unwrap();
    let _l2 = next_lease(pool, worker.id).await?.unwrap();
    let s1 = pool
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker.id,
                l1.job.id,
                l1.lease_id,
                lease_ttl,
                true,
            )
            .await
        })
        .await?;
    assert!(matches!(s1, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
    let c1 = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                l1.job.id,
                l1.lease_id,
                &database::queries::ci_runs::JobCompletion::Failed {
                    exit_code: std::num::NonZeroI32::new(1),
                    summary_markdown: None,
                },
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(c1, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));
    let after_disabled = read_run(pool, run_disabled.run.id).await?;
    let other_disabled = after_disabled.jobs.iter().find(|j| j.id != l1.job.id).unwrap();
    assert_eq!(other_disabled.lifecycle.state(), database::types::JobState::Leased);

    let run_allowed = create_run_with_jobs(
        pool,
        project.id,
        302,
        vec![
            matrix_step("allow-a", "allow", true, Some(1), 1, true)?,
            matrix_step("allow-b", "allow", true, Some(1), 1, false)?,
        ],
    )
    .await?;
    let la = next_lease(pool, worker.id).await?.unwrap();
    let sa = pool
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker.id,
                la.job.id,
                la.lease_id,
                lease_ttl,
                true,
            )
            .await
        })
        .await?;
    assert!(matches!(sa, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
    let ca = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                la.job.id,
                la.lease_id,
                &database::queries::ci_runs::JobCompletion::Failed {
                    exit_code: std::num::NonZeroI32::new(1),
                    summary_markdown: None,
                },
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(ca, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));
    let after_allowed = read_run(pool, run_allowed.run.id).await?;
    let sibling_allowed = after_allowed.jobs.iter().find(|j| j.id != la.job.id).unwrap();
    assert_eq!(sibling_allowed.lifecycle.state(), database::types::JobState::Queued);
    let lb = next_lease(pool, worker.id).await?.unwrap();
    assert_eq!(lb.job.id, sibling_allowed.id);

    let run_retry = create_run_with_jobs(
        pool,
        project.id,
        303,
        vec![
            matrix_step("retry-a", "retry", true, Some(2), 2, false)?,
            matrix_step("retry-b", "retry", true, Some(2), 1, false)?,
        ],
    )
    .await?;
    let r_lease_1 = next_lease(pool, worker.id).await?.unwrap();
    let r_lease_2 = next_lease(pool, worker.id).await?.unwrap();
    let (lr1, lr_sib) = if r_lease_1.job.name.as_str() == "retry-a" {
        (r_lease_1, r_lease_2)
    } else {
        (r_lease_2, r_lease_1)
    };
    let sr1 = pool
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker.id,
                lr1.job.id,
                lr1.lease_id,
                lease_ttl,
                true,
            )
            .await
        })
        .await?;
    assert!(matches!(sr1, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
    let sr_sib = pool
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker.id,
                lr_sib.job.id,
                lr_sib.lease_id,
                lease_ttl,
                true,
            )
            .await
        })
        .await?;
    assert!(matches!(sr_sib, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
    let cr1 = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                lr1.job.id,
                lr1.lease_id,
                &database::queries::ci_runs::JobCompletion::Failed {
                    exit_code: std::num::NonZeroI32::new(1),
                    summary_markdown: None,
                },
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(cr1, database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }));
    let after_first_fail = read_run(pool, run_retry.run.id).await?;
    let sibling_retry = after_first_fail.jobs.iter().find(|j| j.id == lr_sib.job.id).unwrap();
    assert_eq!(sibling_retry.lifecycle.state(), database::types::JobState::Running);

    setup.advance(std::time::Duration::from_secs(60));
    let lr2 = next_lease(pool, worker.id).await?.ok_or("expected retry lease for retry (a)")?;
    assert_eq!(lr2.job.id, lr1.job.id);
    let sr2 = pool
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker.id,
                lr2.job.id,
                lr2.lease_id,
                lease_ttl,
                true,
            )
            .await
        })
        .await?;
    assert!(matches!(sr2, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
    let cr2 = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                lr2.job.id,
                lr2.lease_id,
                &database::queries::ci_runs::JobCompletion::Failed {
                    exit_code: std::num::NonZeroI32::new(1),
                    summary_markdown: None,
                },
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(cr2, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));
    let after_terminal_fail = read_run(pool, run_retry.run.id).await?;
    let sibling_after_terminal =
        after_terminal_fail.jobs.iter().find(|j| j.id == lr_sib.job.id).unwrap();
    assert_eq!(sibling_after_terminal.lifecycle.state(), database::types::JobState::Cancelled);
    Ok(())
}

fn nix_build_spec(
    name: &str,
    cache_status: Option<&str>,
    rebuild: Option<bool>,
) -> Result<database::queries::ci_runs::NewJobSpec, Box<dyn std::error::Error>> {
    let mut job = job_spec(name, database::types::JobKind::NixBuild, vec![], 1)?;
    let mut map = serde_json::Map::new();
    map.insert("flake_ref".to_owned(), serde_json::json!("."));
    map.insert("flake_attr".to_owned(), serde_json::json!(format!("checks.x86_64-linux.{name}")));
    map.insert(
        "drv_path".to_owned(),
        serde_json::json!(format!("/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-{name}.drv")),
    );
    map.insert("derivation_name".to_owned(), serde_json::json!(name));
    map.insert("system".to_owned(), serde_json::json!("x86_64-linux"));
    map.insert(
        "outputs".to_owned(),
        serde_json::json!({
            "out": format!("/nix/store/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-{name}")
        }),
    );
    if let Some(status) = cache_status {
        map.insert("cache_status".to_owned(), serde_json::json!(status));
    }
    if let Some(rebuild) = rebuild {
        map.insert("rebuild".to_owned(), serde_json::json!(rebuild));
    }
    job.spec_json = database::types::ci::JobSpecJson::try_new(serde_json::Value::Object(map))?;
    Ok(job)
}

async fn lease_in_lane(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    ttl: database::queries::ci_runs::LeaseTtl,
    lane: database::queries::ci_runs::LeaseRequestLane,
) -> Result<database::queries::ci_runs::LeaseJobOutcome, Box<dyn std::error::Error>> {
    Ok(pool
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job_in_lane(connection, worker_id, ttl, lane)
                .await
        })
        .await?)
}

#[tokio::test]
async fn cached_run_finishes_while_four_long_builds_hold_all_build_slots()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "homelab-2", vec!["nix".into()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(180))?;

    let long_run = run_on_ref(
        pool,
        project.id,
        push_trigger(),
        "refs/heads/main",
        1,
        vec![
            nix_build_spec("long-1", Some("not_built"), Some(false))?,
            nix_build_spec("long-2", Some("not_built"), Some(false))?,
            nix_build_spec("long-3", Some("not_built"), Some(false))?,
            nix_build_spec("long-4", Some("not_built"), Some(false))?,
            nix_build_spec("long-5", Some("not_built"), Some(false))?,
        ],
    )
    .await?;

    let mut held_builds = Vec::new();
    for _ in 0..4 {
        let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = lease_in_lane(
            pool,
            worker.id,
            ttl,
            database::queries::ci_runs::LeaseRequestLane::Build,
        )
        .await?
        else {
            panic!("expected build slot lease");
        };
        assert_eq!(leased.lease_lane, database::types::JobLeaseLane::Build);
        let renewed = pool
            .write(async |connection| {
                database::queries::ci_runs::renew_lease(
                    connection,
                    worker.id,
                    leased.job.id,
                    leased.lease_id,
                    ttl,
                    true,
                )
                .await
            })
            .await?;
        assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
        held_builds.push(leased.job.id);
    }
    assert_eq!(
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::Build)
            .await?,
        database::queries::ci_runs::LeaseJobOutcome::AtCapacity
    );

    let cached_run = run_on_ref(
        pool,
        project.id,
        pull_request_trigger()?,
        "refs/pull/524/head",
        2,
        vec![job_spec("nix-eval", database::types::JobKind::NixEval, vec![], 1)?],
    )
    .await?;
    let extra_eval_run = run_on_ref(
        pool,
        project.id,
        pull_request_trigger()?,
        "refs/pull/525/head",
        3,
        vec![job_spec("nix-eval", database::types::JobKind::NixEval, vec![], 1)?],
    )
    .await?;

    let database::queries::ci_runs::LeaseJobOutcome::Leased(eval_lease) =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::NixEval)
            .await?
    else {
        panic!("expected nix_eval to start while all 4 build slots are held");
    };
    assert_eq!(eval_lease.run.id, cached_run.run.id);
    assert_eq!(eval_lease.lease_lane, database::types::JobLeaseLane::NixEval);
    assert_eq!(
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::NixEval)
            .await?,
        database::queries::ci_runs::LeaseJobOutcome::AtCapacity,
        "at most one nix_eval runs at once"
    );

    let eval_started = pool
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker.id,
                eval_lease.job.id,
                eval_lease.lease_id,
                ttl,
                true,
            )
            .await
        })
        .await?;
    assert!(matches!(eval_started, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));

    let evaluated_jobs = vec![
        nix_build_spec("fmt-rust", Some("local"), Some(false))?,
        nix_build_spec("fmt-nix", Some("local"), Some(false))?,
        nix_build_spec("clippy", Some("cached"), Some(false))?,
        nix_build_spec("web-check", Some("cached"), Some(false))?,
    ];
    let reported = pool
        .write(async |connection| {
            database::queries::ci_runs::report_eval_jobs(
                connection,
                worker.id,
                eval_lease.job.id,
                eval_lease.lease_id,
                None,
                &evaluated_jobs,
            )
            .await
        })
        .await?;
    assert!(matches!(reported, database::queries::ci_runs::ReportEvalJobsOutcome::Inserted { .. }));

    let eval_done = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                eval_lease.job.id,
                eval_lease.lease_id,
                &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(eval_done, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));

    let database::queries::ci_runs::LeaseJobOutcome::Leased(first_cached) = lease_in_lane(
        pool,
        worker.id,
        ttl,
        database::queries::ci_runs::LeaseRequestLane::CachedBuild,
    )
    .await?
    else {
        panic!("expected first cached build lease while build slots are full");
    };
    let database::queries::ci_runs::LeaseJobOutcome::Leased(second_cached) = lease_in_lane(
        pool,
        worker.id,
        ttl,
        database::queries::ci_runs::LeaseRequestLane::CachedBuild,
    )
    .await?
    else {
        panic!("expected second cached build lease up to lane concurrency 2");
    };
    assert_eq!(first_cached.lease_lane, database::types::JobLeaseLane::CachedBuild);
    assert_eq!(second_cached.lease_lane, database::types::JobLeaseLane::CachedBuild);
    assert_eq!(
        lease_in_lane(
            pool,
            worker.id,
            ttl,
            database::queries::ci_runs::LeaseRequestLane::CachedBuild,
        )
        .await?,
        database::queries::ci_runs::LeaseJobOutcome::AtCapacity,
        "cached_build lane must cap concurrency at 2"
    );

    succeed_leased_job(pool, worker.id, first_cached.job.id, first_cached.lease_id, ttl).await?;
    succeed_leased_job(pool, worker.id, second_cached.job.id, second_cached.lease_id, ttl).await?;

    for _ in 0..2 {
        let database::queries::ci_runs::LeaseJobOutcome::Leased(cached) = lease_in_lane(
            pool,
            worker.id,
            ttl,
            database::queries::ci_runs::LeaseRequestLane::CachedBuild,
        )
        .await?
        else {
            panic!("expected remaining cached build lease");
        };
        assert_eq!(cached.run.id, cached_run.run.id);
        succeed_leased_job(pool, worker.id, cached.job.id, cached.lease_id, ttl).await?;
    }

    let finished_cached = read_run(pool, cached_run.run.id).await?;
    assert_eq!(finished_cached.run.lifecycle.state(), database::types::RunState::Succeeded);
    assert_eq!(finished_cached.jobs.len(), 5);
    assert!(
        finished_cached
            .jobs
            .iter()
            .all(|job| job.lifecycle.state() == database::types::JobState::Succeeded)
    );

    let still_busy = read_run(pool, long_run.run.id).await?;
    assert_eq!(still_busy.run.lifecycle.state(), database::types::RunState::Running);
    for held_id in held_builds {
        let job = still_busy.jobs.iter().find(|job| job.id == held_id).unwrap();
        assert_eq!(job.lifecycle.state(), database::types::JobState::Running);
    }

    let perf_jobs = pool
        .read(async |connection| {
            let now = connection.now().get();
            database::queries::performance::list_project_jobs_in_window(
                connection,
                project.id,
                now - time::Duration::hours(1),
                now + time::Duration::hours(1),
            )
            .await
        })
        .await?;
    let cached_perf: Vec<_> = perf_jobs
        .iter()
        .filter(|job| {
            job.run_id == cached_run.run.id && job.kind == database::types::JobKind::NixBuild
        })
        .collect();
    assert_eq!(cached_perf.len(), 4);
    assert!(cached_perf.iter().all(|job| job.output_existed && job.started_at.is_some()));

    let next_eval =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::NixEval)
            .await?;
    assert!(matches!(
        next_eval,
        database::queries::ci_runs::LeaseJobOutcome::Leased(ref leased)
            if leased.run.id == extra_eval_run.run.id
    ));
    Ok(())
}

#[tokio::test]
async fn cached_build_lane_demotes_to_build_slot_and_enforces_partition_and_bounds()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "homelab-2", vec!["nix".into()], 8).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))?;

    let run = run_on_ref(
        pool,
        project.id,
        push_trigger(),
        "refs/heads/main",
        10,
        vec![
            nix_build_spec("local-ok", Some("local"), Some(false))?,
            nix_build_spec("cached-demote", Some("cached"), Some(false))?,
            nix_build_spec("not-built", Some("not_built"), Some(false))?,
            nix_build_spec("unknown-status", Some("unknown"), None)?,
            nix_build_spec("no-status", None, None)?,
            nix_build_spec("rebuild-local", Some("local"), Some(true))?,
            ci_step("ci-step", vec![], 1, serde_json::json!({}))?,
        ],
    )
    .await?;

    let mut cached_leased = Vec::new();
    while let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = lease_in_lane(
        pool,
        worker.id,
        ttl,
        database::queries::ci_runs::LeaseRequestLane::CachedBuild,
    )
    .await?
    {
        cached_leased.push(leased);
    }
    let cached_names: Vec<&str> = cached_leased.iter().map(|l| l.job.name.as_str()).collect();
    assert_eq!(cached_names, vec!["local-ok", "cached-demote"]);

    let demote_target = &cached_leased[1];
    let demoted = pool
        .write(async |connection| {
            database::queries::ci_runs::release_lease_with_mode(
                connection,
                worker.id,
                demote_target.job.id,
                demote_target.lease_id,
                database::queries::ci_runs::ReleaseLeaseMode::DemoteToBuildSlot,
            )
            .await
        })
        .await?;
    let database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { job: demoted_job, .. } =
        demoted
    else {
        panic!("expected demoted job to be requeued, got {demoted:?}");
    };
    assert_eq!(*demoted_job.attempt, 0);
    assert_eq!(demoted_job.max_attempts.get(), 1);

    assert_eq!(
        lease_in_lane(
            pool,
            worker.id,
            ttl,
            database::queries::ci_runs::LeaseRequestLane::CachedBuild,
        )
        .await?,
        database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob,
        "demoted job must never be leased in cached_build again"
    );

    let mut build_leased = Vec::new();
    while let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::Build)
            .await?
    {
        build_leased.push(leased);
    }
    let build_names: Vec<&str> = build_leased.iter().map(|l| l.job.name.as_str()).collect();
    assert_eq!(
        build_names,
        vec![
            "cached-demote",
            "not-built",
            "unknown-status",
            "no-status",
            "rebuild-local",
            "ci-step"
        ]
    );

    let rejected_demote = pool
        .write(async |connection| {
            database::queries::ci_runs::release_lease_with_mode(
                connection,
                worker.id,
                build_leased[0].job.id,
                build_leased[0].lease_id,
                database::queries::ci_runs::ReleaseLeaseMode::DemoteToBuildSlot,
            )
            .await
        })
        .await?;
    assert_eq!(rejected_demote, database::queries::ci_runs::ReleaseLeaseOutcome::RefundUnsupported);

    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    let step_id = run.jobs.iter().find(|job| job.name.as_str() == "ci-step").unwrap().id;
    let err = client
        .execute("UPDATE jobs SET require_build_slot = TRUE WHERE id = $1", &[&*step_id])
        .await
        .unwrap_err();
    assert_eq!(err.as_db_error().and_then(|e| e.constraint()), Some("jobs_state_transition"));
    let unset_err = client
        .execute("UPDATE jobs SET require_build_slot = NULL WHERE id = $1", &[&*demoted_job.id])
        .await
        .unwrap_err();
    assert_eq!(unset_err.as_db_error().and_then(|e| e.constraint()), Some("jobs_state_transition"));
    let unleased_run = run_on_ref(
        pool,
        project.id,
        push_trigger(),
        "refs/heads/main",
        2,
        vec![job_spec("never-leased", database::types::JobKind::Step, vec![], 1)?],
    )
    .await?;
    let unleased_id = unleased_run.jobs[0].id;
    let cancel_lane_err = client
        .execute(
            "UPDATE jobs SET state = 'cancelled', finished_at = NOW(), lease_lane = 'build' \
             WHERE id = $1",
            &[&*unleased_id],
        )
        .await
        .unwrap_err();
    assert_eq!(
        cancel_lane_err.as_db_error().and_then(|e| e.constraint()),
        Some("jobs_state_transition")
    );
    let insert_lane_public_id = database::types::Uuidv7::new(setup.database.now()).to_string();
    let insert_lane_err = client
        .execute(
            "INSERT INTO jobs ( \
               public_id, run_id, name, kind, depends_on, required_arch, required_labels, \
               spec_json, state, attempt, max_attempts, worker_id, lease_lane, lease_id, \
               summary_json, created_at, finished_at, updated_at \
             ) \
             SELECT \
               $1::text::uuid, run_id, 'cancelled-with-lane', kind, depends_on, required_arch, \
               required_labels, spec_json, 'cancelled', 0, max_attempts, NULL, 'build', 0, \
               summary_json, created_at, created_at, updated_at \
             FROM jobs WHERE id = $2",
            &[&insert_lane_public_id, &*unleased_id],
        )
        .await
        .unwrap_err();
    assert_eq!(
        insert_lane_err.as_db_error().and_then(|e| e.constraint()),
        Some("jobs_lease_lane_requires_worker")
    );
    Ok(())
}

#[tokio::test]
async fn dedicated_lanes_preserve_priority_aging_roots_batch_holds_and_legacy_workers()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let worker = fuzz_capable_worker(pool, "homelab-2", "nix", 4).await?;
    let (legacy, _) = pair_named_worker(pool, "macbook-old", vec!["legacy".into()], 2).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))?;

    let mut legacy_eval = job_spec("nix-eval", database::types::JobKind::NixEval, vec![], 1)?;
    legacy_eval.required_labels = database::types::ci::Labels::parse(vec!["legacy".into()])?;
    let mut legacy_cached = nix_build_spec("cached-job", Some("local"), Some(false))?;
    legacy_cached.required_labels = database::types::ci::Labels::parse(vec!["legacy".into()])?;
    run_on_ref(
        pool,
        project.id,
        push_trigger(),
        "refs/heads/main",
        20,
        vec![legacy_eval, legacy_cached],
    )
    .await?;

    let database::queries::ci_runs::LeaseJobOutcome::Leased(old_first) =
        lease_in_lane(pool, legacy.id, ttl, database::queries::ci_runs::LeaseRequestLane::Any)
            .await?
    else {
        panic!("legacy worker must lease eval");
    };
    let database::queries::ci_runs::LeaseJobOutcome::Leased(old_second) =
        lease_in_lane(pool, legacy.id, ttl, database::queries::ci_runs::LeaseRequestLane::Any)
            .await?
    else {
        panic!("legacy worker must lease cached build into its build slot");
    };
    assert_eq!(old_first.lease_lane, database::types::JobLeaseLane::Build);
    assert_eq!(old_second.lease_lane, database::types::JobLeaseLane::Build);
    assert_eq!(
        lease_in_lane(pool, legacy.id, ttl, database::queries::ci_runs::LeaseRequestLane::Any)
            .await?,
        database::queries::ci_runs::LeaseJobOutcome::AtCapacity
    );

    let bot_pr_trigger = |pr: i32| database::queries::ci_runs::RunTrigger::PullRequest {
        sender_is_bot: Some(true),
        pr_number: database::types::PositiveInteger::try_from(pr).unwrap(),
        base_sha: database::types::Commit::try_from("b".repeat(40)).unwrap(),
    };
    let low_aged = run_on_ref(
        pool,
        project.id,
        bot_pr_trigger(101),
        "refs/pull/101/head",
        21,
        vec![nix_build_spec("aged-low-1", Some("local"), Some(false))?],
    )
    .await?;
    let low_aged_2 = run_on_ref(
        pool,
        project.id,
        bot_pr_trigger(102),
        "refs/pull/102/head",
        22,
        vec![nix_build_spec("aged-low-2", Some("local"), Some(false))?],
    )
    .await?;

    setup.advance(std::time::Duration::from_secs(3605));

    let high_cached = run_on_ref(
        pool,
        project.id,
        push_trigger(),
        "refs/heads/main",
        23,
        vec![nix_build_spec("high-cached", Some("local"), Some(false))?],
    )
    .await?;

    let database::queries::ci_runs::LeaseJobOutcome::Leased(first) = lease_in_lane(
        pool,
        worker.id,
        ttl,
        database::queries::ci_runs::LeaseRequestLane::CachedBuild,
    )
    .await?
    else {
        panic!("expected aged low cached job to promote once");
    };
    assert_eq!(first.run.id, low_aged.run.id);

    let database::queries::ci_runs::LeaseJobOutcome::Leased(second) = lease_in_lane(
        pool,
        worker.id,
        ttl,
        database::queries::ci_runs::LeaseRequestLane::CachedBuild,
    )
    .await?
    else {
        panic!("expected high cached job next after aging promotion");
    };
    assert_eq!(second.run.id, high_cached.run.id);
    succeed_leased_job(pool, worker.id, first.job.id, first.lease_id, ttl).await?;
    succeed_leased_job(pool, worker.id, second.job.id, second.lease_id, ttl).await?;

    let database::queries::ci_runs::LeaseJobOutcome::Leased(third) = lease_in_lane(
        pool,
        worker.id,
        ttl,
        database::queries::ci_runs::LeaseRequestLane::CachedBuild,
    )
    .await?
    else {
        panic!("expected second aged low job after high completed");
    };
    assert_eq!(third.run.id, low_aged_2.run.id);
    succeed_leased_job(pool, worker.id, third.job.id, third.lease_id, ttl).await?;

    let batch_run = run_on_ref(
        pool,
        project.id,
        push_trigger(),
        "refs/heads/main",
        24,
        vec![job_spec("mutate", database::types::JobKind::Mutation, vec![], 1)?],
    )
    .await?;
    let database::queries::ci_runs::LeaseJobOutcome::Leased(batch_lease) =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::Build)
            .await?
    else {
        panic!("expected batch lease when build queue is empty");
    };
    assert_eq!(batch_lease.run.id, batch_run.run.id);
    assert_eq!(batch_lease.lease_lane, database::types::JobLeaseLane::Batch);

    let held = database::queries::ci_workers::BlockedCiSlots::try_new(
        3,
        database::types::JobName::try_from("mutation:garimpo-mutants")?,
    )?;
    let beat = pool
        .write(async |connection| {
            database::queries::ci_workers::heartbeat(
                connection,
                worker.id,
                *worker.hardware,
                worker.capabilities,
                true,
                Some(&held),
            )
            .await
        })
        .await?;
    assert!(matches!(beat, database::queries::ci_workers::HeartbeatOutcome::Recorded(_)));

    run_on_ref(
        pool,
        project.id,
        push_trigger(),
        "refs/heads/main",
        25,
        vec![
            nix_build_spec("real-1", Some("not_built"), Some(false))?,
            nix_build_spec("real-2", Some("not_built"), Some(false))?,
            job_spec("eval-during-batch", database::types::JobKind::NixEval, vec![], 1)?,
            nix_build_spec("cached-during-batch", Some("local"), Some(false))?,
        ],
    )
    .await?;

    let database::queries::ci_runs::LeaseJobOutcome::Leased(real_one) =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::Build)
            .await?
    else {
        panic!("one CI build slot stays available during heavy batch");
    };
    assert_eq!(real_one.job.name.as_str(), "real-1");
    assert_eq!(
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::Build)
            .await?,
        database::queries::ci_runs::LeaseJobOutcome::AtCapacity,
        "heavy batch hold must still cap build slots at 1"
    );
    let database::queries::ci_runs::LeaseJobOutcome::Leased(eval_during) =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::NixEval)
            .await?
    else {
        panic!("nix_eval still runs during heavy batch hold");
    };
    assert_eq!(eval_during.job.name.as_str(), "eval-during-batch");
    let database::queries::ci_runs::LeaseJobOutcome::Leased(cached_during) = lease_in_lane(
        pool,
        worker.id,
        ttl,
        database::queries::ci_runs::LeaseRequestLane::CachedBuild,
    )
    .await?
    else {
        panic!("cached_build still runs during heavy batch hold");
    };
    assert_eq!(cached_during.job.name.as_str(), "cached-during-batch");
    Ok(())
}

#[tokio::test]
async fn replay_homelab_2_burst_measures_queue_skip_share_and_cached_run_latency()
-> Result<(), Box<dyn std::error::Error>> {
    struct ReplayStats {
        total_nix_builds: usize,
        skipped_build_queue: usize,
        cached_run_wall_secs: Vec<u64>,
        eval_wait_secs: Vec<u64>,
    }

    async fn run_replay(
        use_dedicated_lanes: bool,
    ) -> Result<ReplayStats, Box<dyn std::error::Error>> {
        let setup = Setup::new().await;
        let pool = &setup.database;
        let project = create_sample_project(pool).await?;
        let (worker, _) = pair_named_worker(pool, "homelab-2", vec!["nix".into()], 4).await?;
        let ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(3600))?;

        let mut active: Vec<(
            u64,
            database::types::JobId,
            database::types::LeaseId,
            database::types::RunId,
            database::types::JobKind,
        )> = Vec::new();
        let mut run_jobs_plan: std::collections::BTreeMap<
            database::types::RunId,
            Vec<database::queries::ci_runs::NewJobSpec>,
        > = std::collections::BTreeMap::new();
        let mut cached_run_ids = std::collections::BTreeSet::new();
        let mut run_created_at: std::collections::BTreeMap<database::types::RunId, u64> =
            std::collections::BTreeMap::new();
        let mut run_finished_at: std::collections::BTreeMap<database::types::RunId, u64> =
            std::collections::BTreeMap::new();
        let mut job_durations: std::collections::BTreeMap<(database::types::RunId, String), u64> =
            std::collections::BTreeMap::new();
        let mut eval_created_at: std::collections::BTreeMap<database::types::JobId, u64> =
            std::collections::BTreeMap::new();
        let mut eval_wait_secs = Vec::new();
        let mut total_nix_builds = 0_usize;
        let mut skipped_build_queue = 0_usize;

        let mut now_sec: u64 = 0;

        let human_pr = |pr: i32| database::queries::ci_runs::RunTrigger::PullRequest {
            sender_is_bot: Some(false),
            pr_number: database::types::PositiveInteger::try_from(pr).unwrap(),
            base_sha: database::types::Commit::try_from("b".repeat(40)).unwrap(),
        };

        for run_idx in 0_usize..10 {
            let is_heavy = run_idx < 4;
            let pr_num = i32::try_from(500 + run_idx).unwrap();
            if is_heavy {
                let real_builds = if run_idx < 3 { 5 } else { 4 };
                let cached_builds = 10 - real_builds;
                let mut jobs = Vec::with_capacity(10);
                for j in 0..real_builds {
                    jobs.push(nix_build_spec(
                        &format!("build-{j}"),
                        Some("not_built"),
                        Some(false),
                    )?);
                }
                for j in 0..cached_builds {
                    jobs.push(nix_build_spec(&format!("cached-{j}"), Some("local"), Some(false))?);
                }
                let created = run_on_ref(
                    pool,
                    project.id,
                    human_pr(pr_num),
                    &format!("refs/pull/{pr_num}/head"),
                    100 + run_idx,
                    jobs,
                )
                .await?;
                let run_id = created.run.id;
                run_created_at.insert(run_id, now_sec);
                for j in 0..real_builds {
                    job_durations.insert((run_id, format!("build-{j}")), 240);
                    total_nix_builds += 1;
                }
                for j in 0..cached_builds {
                    job_durations.insert((run_id, format!("cached-{j}")), 1);
                    total_nix_builds += 1;
                }
            } else {
                let eval_job = job_spec("nix-eval", database::types::JobKind::NixEval, vec![], 1)?;
                let created = run_on_ref(
                    pool,
                    project.id,
                    human_pr(pr_num),
                    &format!("refs/pull/{pr_num}/head"),
                    100 + run_idx,
                    vec![eval_job],
                )
                .await?;
                let run_id = created.run.id;
                run_created_at.insert(run_id, now_sec);
                eval_created_at.insert(created.jobs[0].id, now_sec);
                cached_run_ids.insert(run_id);
                let mut children = Vec::with_capacity(10);
                for j in 0..10 {
                    let name = format!("cached-{j}");
                    let status = if j < 8 { "local" } else { "cached" };
                    children.push(nix_build_spec(&name, Some(status), Some(false))?);
                    job_durations.insert((run_id, name), if j < 8 { 1 } else { 3 });
                    total_nix_builds += 1;
                }
                run_jobs_plan.insert(run_id, children);
            }
        }

        let lanes: &[database::queries::ci_runs::LeaseRequestLane] = if use_dedicated_lanes {
            &[
                database::queries::ci_runs::LeaseRequestLane::NixEval,
                database::queries::ci_runs::LeaseRequestLane::CachedBuild,
                database::queries::ci_runs::LeaseRequestLane::Build,
            ]
        } else {
            &[database::queries::ci_runs::LeaseRequestLane::Any]
        };

        for _tick in 0..5000 {
            let mut leased_any = true;
            while leased_any {
                leased_any = false;
                for &lane in lanes {
                    while let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) =
                        lease_in_lane(pool, worker.id, ttl, lane).await?
                    {
                        leased_any = true;
                        let started = pool
                            .write(async |connection| {
                                database::queries::ci_runs::renew_lease(
                                    connection,
                                    worker.id,
                                    leased.job.id,
                                    leased.lease_id,
                                    ttl,
                                    true,
                                )
                                .await
                            })
                            .await?;
                        assert!(matches!(
                            started,
                            database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }
                        ));
                        if leased.lease_lane == database::types::JobLeaseLane::CachedBuild {
                            skipped_build_queue += 1;
                        }
                        if leased.job.kind == database::types::JobKind::NixEval
                            && let Some(&created_at) = eval_created_at.get(&leased.job.id)
                        {
                            eval_wait_secs.push(now_sec.saturating_sub(created_at));
                        }
                        let dur = if leased.job.kind == database::types::JobKind::NixEval {
                            15
                        } else {
                            *job_durations
                                .get(&(leased.run.id, leased.job.name.as_str().to_owned()))
                                .unwrap_or(&1)
                        };
                        active.push((
                            now_sec + dur,
                            leased.job.id,
                            leased.lease_id,
                            leased.run.id,
                            leased.job.kind,
                        ));
                    }
                }
            }

            if active.is_empty() {
                break;
            }
            let next_finish = active.iter().map(|entry| entry.0).min().unwrap();
            let delta = next_finish.saturating_sub(now_sec);
            if delta > 0 {
                setup.advance(std::time::Duration::from_secs(delta));
                now_sec = next_finish;
            }
            let mut remaining = Vec::new();
            let mut finishing = Vec::new();
            for entry in active {
                if entry.0 <= now_sec {
                    finishing.push(entry);
                } else {
                    remaining.push(entry);
                }
            }
            active = remaining;

            for (_, job_id, lease_id, run_id, kind) in finishing {
                if kind == database::types::JobKind::NixEval
                    && let Some(specs) = run_jobs_plan.remove(&run_id)
                {
                    let reported = pool
                        .write(async |connection| {
                            database::queries::ci_runs::report_eval_jobs(
                                connection, worker.id, job_id, lease_id, None, &specs,
                            )
                            .await
                        })
                        .await?;
                    assert!(matches!(
                        reported,
                        database::queries::ci_runs::ReportEvalJobsOutcome::Inserted { .. }
                    ));
                }
                let completed = pool
                    .write(async |connection| {
                        database::queries::ci_runs::complete_job(
                            connection,
                            worker.id,
                            job_id,
                            lease_id,
                            &database::queries::ci_runs::JobCompletion::Succeeded {
                                summary_markdown: None,
                            },
                            None,
                        )
                        .await
                    })
                    .await?;
                if let database::queries::ci_runs::CompleteJobOutcome::Completed { run, .. } =
                    completed
                    && run.lifecycle.state() == database::types::RunState::Succeeded
                {
                    run_finished_at.insert(run.id, now_sec);
                }
            }
        }

        let mut cached_run_wall_secs = Vec::new();
        for run_id in cached_run_ids {
            let started = run_created_at[&run_id];
            let finished = run_finished_at[&run_id];
            cached_run_wall_secs.push(finished.saturating_sub(started));
        }
        cached_run_wall_secs.sort_unstable();
        eval_wait_secs.sort_unstable();
        Ok(ReplayStats {
            total_nix_builds,
            skipped_build_queue,
            cached_run_wall_secs,
            eval_wait_secs,
        })
    }

    let baseline = run_replay(false).await?;
    let dedicated = run_replay(true).await?;

    assert_eq!(baseline.total_nix_builds, 100);
    assert_eq!(dedicated.total_nix_builds, 100);
    assert_eq!(baseline.skipped_build_queue, 0);
    assert_eq!(dedicated.skipped_build_queue, 81);

    let baseline_max_cached_run = *baseline.cached_run_wall_secs.last().unwrap();
    let dedicated_max_cached_run = *dedicated.cached_run_wall_secs.last().unwrap();

    assert!(
        baseline_max_cached_run >= 480,
        "baseline cached runs must queue behind heavy builds (got {baseline_max_cached_run}s)"
    );
    assert!(
        dedicated_max_cached_run < 120,
        "dedicated lanes must finish all cached runs without waiting for heavy builds \
         (got {dedicated_max_cached_run}s)"
    );
    assert_eq!(baseline.cached_run_wall_secs, [1018, 1032, 1046, 1060, 1074, 1088]);
    assert_eq!(dedicated.cached_run_wall_secs, [22, 37, 52, 67, 82, 97]);
    assert_eq!(baseline.eval_wait_secs, [0, 0, 0, 0, 15, 15]);
    assert_eq!(dedicated.eval_wait_secs, [0, 15, 30, 45, 60, 75]);
    Ok(())
}

async fn send_budget_heartbeat(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    cores_free_millicores: u32,
    memory_available_mib: u32,
    blocked: Option<&database::queries::ci_workers::BlockedCiSlots>,
    supports_budget_leasing: bool,
) -> Result<database::queries::ci_workers::Worker, Box<dyn std::error::Error>> {
    let hw = database::queries::ci_workers::WorkerHardware {
        cpu_cores: database::types::PositiveInteger::try_from(18)?,
        ..hardware()?
    };
    let headroom = database::queries::ci_workers::WorkerHeadroom::try_from_raw(
        Some(cores_free_millicores),
        Some(memory_available_mib),
        Some(200_000),
        Some(200_000),
        Some(false),
    )?;
    let outcome = pool
        .write(async |connection| {
            database::queries::ci_workers::heartbeat_with_gate_and_budget(
                connection,
                worker_id,
                hw,
                database::types::ci::WorkerCapabilities::new(
                    database::types::ci::NixCapability::Available { eval_jobs: true },
                    true,
                    false,
                )
                .with_fuzz(true),
                true,
                blocked,
                None,
                headroom.as_ref(),
                if supports_budget_leasing {
                    database::queries::ci_workers::WorkerBudgetReport::Supported { limit: None }
                } else {
                    database::queries::ci_workers::WorkerBudgetReport::Unsupported
                },
                database::queries::ci_workers::NixDaemonMemoryReport::Unlimited,
                None,
            )
            .await
        })
        .await?;
    let database::queries::ci_workers::HeartbeatOutcome::Recorded(worker) = outcome else {
        return Err(format!("expected Recorded heartbeat outcome, got {outcome:?}").into());
    };
    Ok(worker)
}

async fn report_budget_limit(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    limit: Option<(u32, u32)>,
) -> Result<database::queries::ci_workers::Worker, Box<dyn std::error::Error>> {
    let hw = hardware()?;
    let limit = limit
        .map(|(cores, memory)| {
            database::queries::ci_workers::WorkerBudgetLimit::try_from_raw(cores, memory)
        })
        .transpose()?;
    let outcome = pool
        .write(async |connection| {
            database::queries::ci_workers::heartbeat_with_gate_and_budget(
                connection,
                worker_id,
                hw,
                capabilities(),
                true,
                None,
                None,
                None,
                database::queries::ci_workers::WorkerBudgetReport::Supported { limit },
                database::queries::ci_workers::NixDaemonMemoryReport::Unlimited,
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

async fn schedule_worker(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    scheduling: database::queries::ci_workers::WorkerSchedulingUpdate,
) -> Result<Result<database::queries::ci_workers::Worker, String>, Box<dyn std::error::Error>> {
    let patch = database::queries::ci_workers::WorkerUpdate { scheduling, ..Default::default() };
    let outcome = pool
        .write(async |connection| {
            database::queries::ci_workers::update_worker(connection, worker_id, &patch).await
        })
        .await?;
    match outcome {
        database::queries::ci_workers::UpdateWorkerOutcome::Updated(worker) => Ok(Ok(worker)),
        database::queries::ci_workers::UpdateWorkerOutcome::InvalidScheduling(reason) => {
            Ok(Err(reason.into_owned()))
        },
        other => Err(format!("expected an update or a refusal, got {other:?}").into()),
    }
}

#[tokio::test]
async fn a_budget_larger_than_the_node_can_spare_is_refused()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let (worker, _) = pair_named_worker(pool, "homelab-2", Vec::new(), 2).await?;
    let budget = |cores, memory| {
        database::queries::ci_workers::WorkerBudget::try_from_raw(cores, memory, None, None)
    };
    let set = |budget, enable| database::queries::ci_workers::WorkerSchedulingUpdate::SetBudget {
        budget,
        enable: Some(enable),
    };
    let enable = database::queries::ci_workers::WorkerSchedulingUpdate::EnableBudget;

    let machine_mib = u32::try_from(*worker.hardware.memory_mib)?;
    let refusal = schedule_worker(pool, worker.id, set(budget(1_000, machine_mib + 1)?, true))
        .await?
        .unwrap_err();
    assert!(refusal.contains("of memory in this worker's machine"), "{refusal}");
    schedule_worker(pool, worker.id, set(budget(12_000, 12_288)?, false)).await??;

    let reported = report_budget_limit(pool, worker.id, Some((11_055, 9_391))).await?;
    assert_eq!(reported.budget_limit.unwrap().memory_mib_u32(), 9_391);
    assert_eq!(reported.scheduling.budget(), Some(budget(12_000, 12_288)?));
    for (update, asked) in [
        (enable, "12000m and 12288 MiB"),
        (set(budget(11_055, 9_392)?, true), "11055m and 9392 MiB"),
        (set(budget(11_056, 9_391)?, false), "11056m and 9391 MiB"),
    ] {
        let refusal = schedule_worker(pool, worker.id, update).await?.unwrap_err();
        assert_eq!(
            refusal,
            format!(
                "a budget of {asked} is larger than the 11055m and 9391 MiB that this worker's \
                 node can spare"
            )
        );
    }
    let updated = schedule_worker(pool, worker.id, set(budget(11_055, 9_391)?, true)).await??;
    assert!(updated.scheduling.is_budget_enabled());
    Ok(())
}

#[tokio::test]
async fn a_worker_leases_by_fixed_slots_once_its_node_can_no_longer_spare_the_budget()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let (worker, _) = pair_named_worker(pool, "homelab-2", Vec::new(), 2).await?;
    let budget =
        database::queries::ci_workers::WorkerBudget::try_from_raw(6_000, 8_192, Some(4), None)?;
    let scheduling = database::queries::ci_workers::WorkerSchedulingUpdate::SetBudget {
        budget,
        enable: Some(true),
    };
    schedule_worker(pool, worker.id, scheduling).await??;

    let same = report_budget_limit(pool, worker.id, Some((6_000, 8_192))).await?;
    assert!(same.scheduling.is_budget_enabled(), "a budget as large as the limit fits");

    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    let over = client
        .execute("UPDATE workers SET budget_limit_memory_mib = 8191 WHERE id = $1", &[&*worker.id])
        .await
        .unwrap_err();
    assert_eq!(
        over.as_db_error().and_then(tokio_postgres::error::DbError::constraint),
        Some("workers_budget_within_limit")
    );

    let shrunk = report_budget_limit(pool, worker.id, Some((6_000, 8_191))).await?;
    assert_eq!(
        *shrunk.scheduling,
        database::queries::ci_workers::WorkerScheduling::FixedSlots { saved_budget: Some(budget) }
    );
    let grown = report_budget_limit(pool, worker.id, Some((6_000, 8_192))).await?;
    assert!(!grown.scheduling.is_budget_enabled(), "only an operator turns the budget on again");
    let enable = database::queries::ci_workers::WorkerSchedulingUpdate::EnableBudget;
    assert!(schedule_worker(pool, worker.id, enable).await??.scheduling.is_budget_enabled());
    let undeclared = report_budget_limit(pool, worker.id, None).await?;
    assert_eq!(undeclared.budget_limit, None);
    assert!(undeclared.scheduling.is_budget_enabled());
    Ok(())
}

async fn seed_default_branch_job_size(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    worker_id: database::types::WorkerId,
    job_name: &str,
    peak_memory_mib: u32,
    cpu_cores_millicores: u32,
    outcome: database::queries::job_resources::RecordableAttemptOutcome,
    sha_seed: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let created = create_run_with_jobs(
        pool,
        project_id,
        sha_seed,
        vec![nix_build_spec(job_name, Some("not_built"), Some(false))?],
    )
    .await?;
    let job = &created.jobs[0];
    let attempt = database::types::PositiveSmallint::try_from(1)?;
    let usage = database::queries::job_resources::JobResourceUsage::try_from_raw(
        Some(peak_memory_mib),
        Some(u64::from(cpu_cores_millicores) * 10),
        Some(cpu_cores_millicores),
        Some(10_000),
    )?;
    pool.write(async |connection| {
        let now = connection.now().get();
        database::queries::job_resources::record_job_attempt_resources(
            connection,
            &database::queries::job_resources::RecordJobAttemptResourcesInput {
                job_id: job.id,
                attempt,
                project_id,
                job_name: &job.name,
                required_arch: job.required_arch,
                job_kind: job.kind,
                worker_id,
                outcome,
                is_default_branch: true,
                from_cache: false,
                usage,
                recorded_at: now,
            },
        )
        .await
    })
    .await?;
    let _ = pool
        .write(async |connection| {
            database::queries::ci_runs::cancel_run(
                connection,
                created.run.id,
                database::types::RunCancelReason::UserRequested,
            )
            .await
        })
        .await?;
    Ok(())
}

#[tokio::test]
async fn budget_leasing_bounds_oversized_solo_floor_outgrowth_batch_hold_and_rollback()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "homelab-2", vec!["nix".to_owned()], 4).await?;
    let (deploy_worker, _) =
        pair_named_worker(pool, "homelab-2-deploy", vec!["deploy".to_owned()], 1).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_mins(5))?;

    let budget = database::queries::ci_workers::WorkerBudget::try_from_raw(
        12_000,
        12_288,
        Some(8),
        Some(2_048),
    )?;
    let deploy_rejection = pool
        .write(async |connection| {
            database::queries::ci_workers::update_worker(
                connection,
                deploy_worker.id,
                &database::queries::ci_workers::WorkerUpdate {
                    scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::SetBudget {
                        budget,
                        enable: Some(true),
                    },
                    ..Default::default()
                },
            )
            .await
        })
        .await?;
    assert!(
        matches!(
            deploy_rejection,
            database::queries::ci_workers::UpdateWorkerOutcome::InvalidScheduling(_)
        ),
        "deploy worker must reject budget leasing, got {deploy_rejection:?}"
    );

    let (pg_client, pg_connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(pg_connection);
    let deploy_saved_budget_err = pg_client
        .execute(
            "UPDATE workers SET budget_cores_millicores = 12000, budget_memory_mib = 12288, \
             budget_max_jobs = 8, budget_memory_floor_mib = 2048 WHERE id = $1",
            &[&*deploy_worker.id],
        )
        .await
        .unwrap_err();
    assert_eq!(
        deploy_saved_budget_err.as_db_error().and_then(|e| e.constraint()),
        Some("workers_budget_leasing_requires_budget"),
        "Postgres must forbid even a saved budget on a deploy worker"
    );

    let updated = pool
        .write(async |connection| {
            database::queries::ci_workers::update_worker(
                connection,
                worker.id,
                &database::queries::ci_workers::WorkerUpdate {
                    scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::SetBudget {
                        budget,
                        enable: Some(true),
                    },
                    ..Default::default()
                },
            )
            .await
        })
        .await?;
    let database::queries::ci_workers::UpdateWorkerOutcome::Updated(updated_worker) = updated
    else {
        panic!("expected worker update to succeed");
    };
    assert!(updated_worker.scheduling.is_budget_enabled());
    assert_eq!(
        updated_worker.effective_build_concurrency(updated_worker.last_heartbeat_at),
        4,
        "older worker without supports_budget_leasing must stay on fixed slots"
    );

    let fresh_worker = send_budget_heartbeat(pool, worker.id, 12_000, 14_336, None, true).await?;
    assert_eq!(
        fresh_worker.effective_build_concurrency(fresh_worker.last_heartbeat_at),
        8,
        "worker with supports_budget_leasing and fresh headroom must advertise budget_max_jobs"
    );

    let unseen_run = create_run_with_jobs(
        pool,
        project.id,
        10,
        (0..5)
            .map(|i| nix_build_spec(&format!("unseen-{i}"), Some("not_built"), Some(false)))
            .collect::<Result<Vec<_>, _>>()?,
    )
    .await?;
    let mut unseen_leases = Vec::new();
    for _ in 0..4 {
        let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = lease_in_lane(
            pool,
            worker.id,
            ttl,
            database::queries::ci_runs::LeaseRequestLane::Build,
        )
        .await?
        else {
            panic!("expected 4 unseen jobs to fit in 4 fixed-slot shares");
        };
        assert_eq!(
            leased.budget_footprint.map(|footprint| footprint.assigned_cores.get()),
            Some(3)
        );
        unseen_leases.push(leased);
    }
    let fifth =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::Build)
            .await?;
    assert_eq!(
        fifth,
        database::queries::ci_runs::LeaseJobOutcome::AtCapacity,
        "5th unseen job must not exceed budget (4 * 3072 = 12288 MiB)"
    );
    for leased in unseen_leases {
        let _ = pool
            .write(async |connection| {
                database::queries::ci_runs::complete_job(
                    connection,
                    worker.id,
                    leased.job.id,
                    leased.lease_id,
                    &database::queries::ci_runs::JobCompletion::Cancelled {
                        summary_markdown: None,
                    },
                    None,
                )
                .await
            })
            .await?;
    }
    let _ = pool
        .write(async |connection| {
            database::queries::ci_runs::cancel_run(
                connection,
                unseen_run.run.id,
                database::types::RunCancelReason::UserRequested,
            )
            .await
        })
        .await?;

    seed_default_branch_job_size(
        pool,
        project.id,
        worker.id,
        "huge-build",
        16_384,
        14_000,
        database::queries::job_resources::RecordableAttemptOutcome::Succeeded,
        20,
    )
    .await?;
    seed_default_branch_job_size(
        pool,
        project.id,
        worker.id,
        "tiny-lint",
        256,
        500,
        database::queries::job_resources::RecordableAttemptOutcome::Succeeded,
        21,
    )
    .await?;

    send_budget_heartbeat(pool, worker.id, 12_000, 1_500, None, true).await?;
    let floor_run = create_run_with_jobs(
        pool,
        project.id,
        22,
        vec![
            nix_build_spec("huge-build", Some("not_built"), Some(false))?,
            nix_build_spec("tiny-lint", Some("not_built"), Some(false))?,
            nix_build_spec("cached-ok", Some("cached"), Some(false))?,
            custom_job_spec(
                "eval-ok",
                database::types::JobKind::NixEval,
                vec![],
                database::types::WorkerArch::X86_64,
                vec!["nix".to_owned()],
            )?,
        ],
    )
    .await?;
    let under_floor =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::Build)
            .await?;
    assert_eq!(
        under_floor,
        database::queries::ci_runs::LeaseJobOutcome::AtCapacity,
        "worker below memory floor (1500 < 2048 MiB) must take no new build job"
    );
    let database::queries::ci_runs::LeaseJobOutcome::Leased(eval_leased) =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::NixEval)
            .await?
    else {
        panic!("dedicated nix_eval lane must remain unaffected by build budget floor");
    };
    assert_eq!(eval_leased.job.name.as_str(), "eval-ok");
    let database::queries::ci_runs::LeaseJobOutcome::Leased(cached_leased) = lease_in_lane(
        pool,
        worker.id,
        ttl,
        database::queries::ci_runs::LeaseRequestLane::CachedBuild,
    )
    .await?
    else {
        panic!("dedicated cached_build lane must remain unaffected by build budget floor");
    };
    assert_eq!(cached_leased.job.name.as_str(), "cached-ok");
    for leased in [eval_leased, cached_leased] {
        let _ = pool
            .write(async |connection| {
                database::queries::ci_runs::complete_job(
                    connection,
                    worker.id,
                    leased.job.id,
                    leased.lease_id,
                    &database::queries::ci_runs::JobCompletion::Cancelled {
                        summary_markdown: None,
                    },
                    None,
                )
                .await
            })
            .await?;
    }

    send_budget_heartbeat(pool, worker.id, 12_000, 14_336, None, true).await?;
    let database::queries::ci_runs::LeaseJobOutcome::Leased(huge_leased) =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::Build)
            .await?
    else {
        panic!("oversized job must run alone when idle and above memory floor");
    };
    assert_eq!(huge_leased.job.name.as_str(), "huge-build");
    assert_eq!(
        huge_leased.budget_footprint.map(|footprint| footprint.assigned_cores.get()),
        Some(12),
        "oversized job assigned_cores must clamp to worker core budget"
    );
    let alongside_huge =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::Build)
            .await?;
    assert_eq!(
        alongside_huge,
        database::queries::ci_runs::LeaseJobOutcome::AtCapacity,
        "no second job may start alongside an oversized job"
    );
    let _ = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                huge_leased.job.id,
                huge_leased.lease_id,
                &database::queries::ci_runs::JobCompletion::Cancelled { summary_markdown: None },
                None,
            )
            .await
        })
        .await?;
    let database::queries::ci_runs::LeaseJobOutcome::Leased(tiny_leased) =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::Build)
            .await?
    else {
        panic!("tiny-lint should start after huge-build completes");
    };
    assert_eq!(tiny_leased.job.name.as_str(), "tiny-lint");
    assert_eq!(
        tiny_leased.budget_footprint.map(|footprint| footprint.assigned_cores.get()),
        Some(1)
    );
    let _ = pool
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                tiny_leased.job.id,
                tiny_leased.lease_id,
                &database::queries::ci_runs::JobCompletion::Cancelled { summary_markdown: None },
                None,
            )
            .await
        })
        .await?;
    let _ = pool
        .write(async |connection| {
            database::queries::ci_runs::cancel_run(
                connection,
                floor_run.run.id,
                database::types::RunCancelReason::UserRequested,
            )
            .await
        })
        .await?;

    let blocked = database::queries::ci_workers::BlockedCiSlots::try_new(
        2,
        database::types::JobName::try_from("mutants")?,
    )?;
    let batch_run = create_run_with_jobs(
        pool,
        project.id,
        24,
        vec![custom_job_spec(
            "mutants",
            database::types::JobKind::Mutation,
            vec![],
            database::types::WorkerArch::X86_64,
            vec!["nix".to_owned()],
        )?],
    )
    .await?;
    let database::queries::ci_runs::LeaseJobOutcome::Leased(batch_leased) =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::Any)
            .await?
    else {
        panic!("expected heavy batch job to lease in Batch lane");
    };
    assert_eq!(batch_leased.lease_lane, database::types::JobLeaseLane::Batch);
    let held_run = create_run_with_jobs(
        pool,
        project.id,
        25,
        vec![
            nix_build_spec("tiny-lint", Some("not_built"), Some(false))?,
            nix_build_spec("tiny-lint", Some("not_built"), Some(false)).map(|mut s| {
                s.name = database::types::JobName::try_from("tiny-lint-2").unwrap();
                s
            })?,
            nix_build_spec("tiny-lint", Some("not_built"), Some(false)).map(|mut s| {
                s.name = database::types::JobName::try_from("tiny-lint-3").unwrap();
                s
            })?,
        ],
    )
    .await?;
    send_budget_heartbeat(pool, worker.id, 12_000, 14_336, Some(&blocked), true).await?;
    let mut held_leases = Vec::new();
    for _ in 0..2 {
        let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = lease_in_lane(
            pool,
            worker.id,
            ttl,
            database::queries::ci_runs::LeaseRequestLane::Build,
        )
        .await?
        else {
            panic!("2 tiny jobs should lease under blocked_ci_slots=2");
        };
        held_leases.push(leased);
    }
    let third_held =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::Build)
            .await?;
    assert_eq!(
        third_held,
        database::queries::ci_runs::LeaseJobOutcome::AtCapacity,
        "3rd build must not lease when heavy batch holds 2 of 4 CI slots"
    );
    held_leases.push(batch_leased);
    let _ = pool
        .write(async |connection| {
            database::queries::ci_runs::cancel_run(
                connection,
                batch_run.run.id,
                database::types::RunCancelReason::UserRequested,
            )
            .await
        })
        .await?;
    for leased in held_leases {
        let _ = pool
            .write(async |connection| {
                database::queries::ci_runs::complete_job(
                    connection,
                    worker.id,
                    leased.job.id,
                    leased.lease_id,
                    &database::queries::ci_runs::JobCompletion::Cancelled {
                        summary_markdown: None,
                    },
                    None,
                )
                .await
            })
            .await?;
    }
    let _ = pool
        .write(async |connection| {
            database::queries::ci_runs::cancel_run(
                connection,
                held_run.run.id,
                database::types::RunCancelReason::UserRequested,
            )
            .await
        })
        .await?;
    send_budget_heartbeat(pool, worker.id, 12_000, 14_336, None, true).await?;

    for idx in 0..10_usize {
        seed_default_branch_job_size(
            pool,
            project.id,
            worker.id,
            "grow-job",
            1_024,
            1_000,
            database::queries::job_resources::RecordableAttemptOutcome::Succeeded,
            30 + idx,
        )
        .await?;
    }
    setup.advance(std::time::Duration::from_secs(5));
    seed_default_branch_job_size(
        pool,
        project.id,
        worker.id,
        "grow-job",
        7_000,
        3_500,
        database::queries::job_resources::RecordableAttemptOutcome::Failed,
        45,
    )
    .await?;
    let expected_grown: std::collections::BTreeMap<_, _> = pool
        .read(async |connection| {
            database::queries::job_resources::load_expected_sizes(
                connection,
                project.id,
                &[(
                    database::types::JobName::try_from("grow-job").unwrap(),
                    database::types::WorkerArch::X86_64,
                )],
            )
            .await
        })
        .await?;
    let grown_size = expected_grown
        .get(&(
            database::types::JobName::try_from("grow-job").unwrap(),
            database::types::WorkerArch::X86_64,
        ))
        .unwrap();
    assert_eq!(
        grown_size.memory_mib(),
        7_000,
        "outgrowing job must immediately update expected memory for the next attempt"
    );
    assert_eq!(
        grown_size.cores_millicores(),
        3_500,
        "outgrowing job must immediately update expected cores for the next attempt"
    );

    let rolled_back = pool
        .write(async |connection| {
            database::queries::ci_workers::update_worker(
                connection,
                worker.id,
                &database::queries::ci_workers::WorkerUpdate {
                    scheduling:
                        database::queries::ci_workers::WorkerSchedulingUpdate::SwitchToFixedSlots,
                    ..Default::default()
                },
            )
            .await
        })
        .await?;
    let database::queries::ci_workers::UpdateWorkerOutcome::Updated(fixed_worker) = rolled_back
    else {
        panic!("switching back to fixed slots must succeed without a release");
    };
    assert!(!fixed_worker.scheduling.is_budget_enabled());
    assert_eq!(fixed_worker.scheduling.budget(), Some(budget));
    assert_eq!(fixed_worker.effective_build_concurrency(fixed_worker.last_heartbeat_at), 4);

    let small_burst = create_run_with_jobs(
        pool,
        project.id,
        50,
        (0..5)
            .map(|i| {
                nix_build_spec("tiny-lint", Some("not_built"), Some(false)).map(|mut s| {
                    s.name =
                        database::types::JobName::try_from(format!("fixed-check-{i}")).unwrap();
                    s
                })
            })
            .collect::<Result<Vec<_>, _>>()?,
    )
    .await?;
    let mut fixed_leases = Vec::new();
    for _ in 0..4 {
        let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = lease_in_lane(
            pool,
            worker.id,
            ttl,
            database::queries::ci_runs::LeaseRequestLane::Build,
        )
        .await?
        else {
            panic!("fixed slots must lease 4 jobs");
        };
        assert_eq!(
            leased.budget_footprint, None,
            "fixed-slot mode must not override nix.conf cores"
        );
        fixed_leases.push(leased);
    }
    let fifth_fixed =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::Build)
            .await?;
    assert_eq!(fifth_fixed, database::queries::ci_runs::LeaseJobOutcome::AtCapacity);
    let _ = (small_burst, fixed_leases);
    Ok(())
}

#[tokio::test]
async fn budget_leasing_burst_short_builds_run_alongside_long_without_starving_large()
-> Result<(), Box<dyn std::error::Error>> {
    struct BurstMetrics {
        short_waits: Vec<u64>,
        large_wait: u64,
        peak_concurrent_builds: usize,
        peak_active_memory_mib: u32,
        peak_active_cores_millicores: u32,
        makespan_secs: u64,
    }

    async fn run_burst(budget_mode: bool) -> Result<BurstMetrics, Box<dyn std::error::Error>> {
        let setup = Setup::new().await;
        let pool = &setup.database;
        let project = create_sample_project(pool).await?;
        let (worker, _) = pair_named_worker(pool, "homelab-2", vec!["nix".to_owned()], 4).await?;
        let ttl =
            database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_mins(10))?;

        let budget_cores = 12_000_u32;
        let budget_mem = 12_288_u32;
        let budget_max_jobs = 8_u16;
        let budget_floor = 2_048_u32;
        if budget_mode {
            let budget = database::queries::ci_workers::WorkerBudget::try_from_raw(
                budget_cores,
                budget_mem,
                Some(budget_max_jobs),
                Some(budget_floor),
            )?;
            let _ = pool
                .write(async |connection| {
                    database::queries::ci_workers::update_worker(
                        connection,
                        worker.id,
                        &database::queries::ci_workers::WorkerUpdate {
                            scheduling:
                                database::queries::ci_workers::WorkerSchedulingUpdate::SetBudget {
                                    budget,
                                    enable: Some(true),
                                },
                            ..Default::default()
                        },
                    )
                    .await
                })
                .await?;
        }

        let profiles: &[(&str, u32, u32, u64)] = &[
            ("long-rust-a", 2_560, 2_500, 300),
            ("long-rust-b", 2_560, 2_500, 300),
            ("long-rust-c", 2_560, 2_500, 300),
            ("long-rust-d", 2_560, 2_500, 300),
            ("large-suite", 6_144, 4_000, 180),
            ("short-lint-0", 384, 600, 20),
            ("short-lint-1", 384, 600, 20),
            ("short-lint-2", 384, 600, 20),
            ("short-lint-3", 384, 600, 20),
            ("short-lint-4", 384, 600, 20),
            ("short-lint-5", 384, 600, 20),
            ("short-lint-6", 384, 600, 20),
            ("short-lint-7", 384, 600, 20),
            ("short-lint-8", 384, 600, 20),
            ("short-lint-9", 384, 600, 20),
            ("short-lint-10", 384, 600, 20),
            ("short-lint-11", 384, 600, 20),
        ];
        for (idx, &(name, mem, cores, _)) in profiles.iter().enumerate() {
            seed_default_branch_job_size(
                pool,
                project.id,
                worker.id,
                name,
                mem,
                cores,
                database::queries::job_resources::RecordableAttemptOutcome::Succeeded,
                100 + idx,
            )
            .await?;
        }

        let specs: Vec<_> = profiles
            .iter()
            .map(|&(name, _, _, _)| nix_build_spec(name, Some("not_built"), Some(false)))
            .collect::<Result<Vec<_>, _>>()?;
        let _burst_run = create_run_with_jobs(pool, project.id, 200, specs).await?;

        let profile_map: std::collections::BTreeMap<&str, (u32, u32, u64)> =
            profiles.iter().map(|&(name, mem, cores, dur)| (name, (mem, cores, dur))).collect();

        let mut now_sec: u64 = 0;
        let mut active: Vec<(
            u64,
            database::types::JobId,
            database::types::LeaseId,
            String,
            u32,
            u32,
        )> = Vec::new();
        let mut short_waits = Vec::new();
        let mut large_wait = None;
        let mut peak_concurrent_builds = 0_usize;
        let mut peak_active_memory_mib = 0_u32;
        let mut peak_active_cores_millicores = 0_u32;

        for _step in 0..500 {
            let used_mem: u32 = active.iter().map(|entry| entry.4).sum();
            let used_cores: u32 = active.iter().map(|entry| entry.5).sum();
            let live_mem = 16_384_u32.saturating_sub(used_mem);
            let live_cores = 18_000_u32.saturating_sub(used_cores);
            send_budget_heartbeat(pool, worker.id, live_cores, live_mem, None, budget_mode).await?;

            while let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = lease_in_lane(
                pool,
                worker.id,
                ttl,
                database::queries::ci_runs::LeaseRequestLane::Build,
            )
            .await?
            {
                let started = pool
                    .write(async |connection| {
                        database::queries::ci_runs::renew_lease(
                            connection,
                            worker.id,
                            leased.job.id,
                            leased.lease_id,
                            ttl,
                            true,
                        )
                        .await
                    })
                    .await?;
                assert!(matches!(
                    started,
                    database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }
                ));
                let name = leased.job.name.as_str().to_owned();
                let &(mem, cores, dur) = profile_map.get(name.as_str()).unwrap();
                if name.starts_with("short-lint-") {
                    short_waits.push(now_sec);
                } else if name == "large-suite" {
                    large_wait = Some(now_sec);
                }
                active.push((now_sec + dur, leased.job.id, leased.lease_id, name, mem, cores));

                let cur_mem: u32 = active.iter().map(|entry| entry.4).sum();
                let cur_cores: u32 = active.iter().map(|entry| entry.5).sum();
                peak_concurrent_builds = peak_concurrent_builds.max(active.len());
                peak_active_memory_mib = peak_active_memory_mib.max(cur_mem);
                peak_active_cores_millicores = peak_active_cores_millicores.max(cur_cores);
                if budget_mode {
                    assert!(
                        active.len() <= usize::from(budget_max_jobs),
                        "active builds {} exceeded budget_max_jobs {budget_max_jobs}",
                        active.len()
                    );
                    assert!(
                        cur_mem <= budget_mem,
                        "sum of active expected memory {cur_mem} exceeded budget {budget_mem}"
                    );
                    assert!(
                        cur_cores <= budget_cores,
                        "sum of active expected cores {cur_cores} exceeded budget {budget_cores}"
                    );
                }
            }

            if active.is_empty() {
                break;
            }
            let next_finish = active.iter().map(|entry| entry.0).min().unwrap();
            let delta = next_finish.saturating_sub(now_sec);
            if delta > 0 {
                setup.advance(std::time::Duration::from_secs(delta));
                now_sec = next_finish;
            }
            let mut remaining = Vec::new();
            let mut finishing = Vec::new();
            for entry in active {
                if entry.0 <= now_sec {
                    finishing.push(entry);
                } else {
                    remaining.push(entry);
                }
            }
            active = remaining;
            for (_, job_id, lease_id, _, _, _) in finishing {
                let _ = pool
                    .write(async |connection| {
                        database::queries::ci_runs::complete_job(
                            connection,
                            worker.id,
                            job_id,
                            lease_id,
                            &database::queries::ci_runs::JobCompletion::Succeeded {
                                summary_markdown: None,
                            },
                            None,
                        )
                        .await
                    })
                    .await?;
            }
        }

        short_waits.sort_unstable();
        Ok(BurstMetrics {
            short_waits,
            large_wait: large_wait.expect("large-suite must run and not starve"),
            peak_concurrent_builds,
            peak_active_memory_mib,
            peak_active_cores_millicores,
            makespan_secs: now_sec,
        })
    }

    let fixed = run_burst(false).await?;
    let budget = run_burst(true).await?;

    assert_eq!(fixed.short_waits.len(), 12);
    assert_eq!(budget.short_waits.len(), 12);
    assert_eq!(fixed.peak_concurrent_builds, 4);
    assert!(
        budget.peak_concurrent_builds > 4 && budget.peak_concurrent_builds <= 8,
        "budget mode must run short builds alongside long builds (peak {})",
        budget.peak_concurrent_builds
    );
    assert!(budget.peak_active_memory_mib <= 12_288);
    assert!(budget.peak_active_cores_millicores <= 12_000);

    let fixed_short_p50 = fixed.short_waits[fixed.short_waits.len() / 2];
    let budget_short_p50 = budget.short_waits[budget.short_waits.len() / 2];
    let fixed_short_p90 = fixed.short_waits[(fixed.short_waits.len() * 9) / 10];
    let budget_short_p90 = budget.short_waits[(budget.short_waits.len() * 9) / 10];
    let short_started_during_long = budget.short_waits.iter().filter(|&&w| w < 300).count();

    assert_eq!(
        fixed.short_waits.iter().filter(|&&w| w < 300).count(),
        0,
        "under fixed slots, zero short builds start before the first long build ends"
    );
    assert!(
        short_started_during_long >= 4,
        "under budget mode, short builds must start while long builds run \
         (started during long: {short_started_during_long}, waits: {:?})",
        budget.short_waits
    );
    assert!(
        budget.large_wait <= 300,
        "large-suite must not be starved (started at {}s, fixed was {}s)",
        budget.large_wait,
        fixed.large_wait
    );
    assert!(
        budget_short_p50 < fixed_short_p50 && budget_short_p90 < fixed_short_p90,
        "budget mode must cut short-build wait vs fixed slots (p50 {budget_short_p50}s vs \
         {fixed_short_p50}s, p90 {budget_short_p90}s vs {fixed_short_p90}s)"
    );
    assert_eq!(fixed.short_waits[0], 300);
    assert_eq!(fixed_short_p50, 340);
    assert_eq!(fixed_short_p90, 360);
    assert_eq!(fixed.short_waits[fixed.short_waits.len() - 1], 360);
    assert_eq!(fixed.large_wait, 300);
    assert_eq!(fixed.makespan_secs, 480);

    assert_eq!(budget.short_waits[0], 0);
    assert_eq!(budget_short_p50, 300);
    assert_eq!(budget_short_p90, 300);
    assert_eq!(budget.short_waits[budget.short_waits.len() - 1], 320);
    assert_eq!(short_started_during_long, 4);
    assert_eq!(budget.large_wait, 300);
    assert_eq!(budget.peak_concurrent_builds, 8);
    assert_eq!(budget.peak_active_memory_mib, 11_392);
    assert_eq!(budget.peak_active_cores_millicores, 11_800);
    assert_eq!(budget.makespan_secs, 480);
    Ok(())
}

#[tokio::test]
async fn budget_leasing_memory_floor_and_hard_reservation_block_batch_jobs()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "homelab-2", vec!["nix".to_owned()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_mins(5))?;
    let budget = database::queries::ci_workers::WorkerBudget::try_from_raw(
        10_000,
        10_000,
        Some(8),
        Some(2_048),
    )?;
    let _ = pool
        .write(async |connection| {
            database::queries::ci_workers::update_worker(
                connection,
                worker.id,
                &database::queries::ci_workers::WorkerUpdate {
                    scheduling: database::queries::ci_workers::WorkerSchedulingUpdate::SetBudget {
                        budget,
                        enable: Some(true),
                    },
                    ..Default::default()
                },
            )
            .await
        })
        .await?;

    seed_default_branch_job_size(
        pool,
        project.id,
        worker.id,
        "occupier",
        6_000,
        4_000,
        database::queries::job_resources::RecordableAttemptOutcome::Succeeded,
        300,
    )
    .await?;
    seed_default_branch_job_size(
        pool,
        project.id,
        worker.id,
        "reserved-head",
        6_000,
        4_000,
        database::queries::job_resources::RecordableAttemptOutcome::Succeeded,
        301,
    )
    .await?;
    seed_default_branch_job_size(
        pool,
        project.id,
        worker.id,
        "tiny-backfill",
        500,
        500,
        database::queries::job_resources::RecordableAttemptOutcome::Succeeded,
        302,
    )
    .await?;

    let batch_run = create_run_with_jobs(
        pool,
        project.id,
        310,
        vec![custom_job_spec(
            "mutants",
            database::types::JobKind::Mutation,
            vec![],
            database::types::WorkerArch::X86_64,
            vec!["nix".to_owned()],
        )?],
    )
    .await?;
    send_budget_heartbeat(pool, worker.id, 10_000, 1_500, None, true).await?;
    let under_floor =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::Build)
            .await?;
    assert_eq!(
        under_floor,
        database::queries::ci_runs::LeaseJobOutcome::AtCapacity,
        "below memory floor must block batch jobs as well as build jobs"
    );

    send_budget_heartbeat(pool, worker.id, 12_000, 14_000, None, true).await?;
    let mut specs = vec![
        nix_build_spec("occupier", Some("not_built"), Some(false))?,
        nix_build_spec("reserved-head", Some("not_built"), Some(false))?,
    ];
    for idx in 0..5 {
        let mut s = nix_build_spec("tiny-backfill", Some("not_built"), Some(false))?;
        s.name = database::types::JobName::try_from(format!("tiny-backfill-{idx}"))?;
        seed_default_branch_job_size(
            pool,
            project.id,
            worker.id,
            s.name.as_str(),
            500,
            500,
            database::queries::job_resources::RecordableAttemptOutcome::Succeeded,
            320 + idx,
        )
        .await?;
        specs.push(s);
    }
    let _ci_run = create_run_with_jobs(pool, project.id, 330, specs).await?;
    let database::queries::ci_runs::LeaseJobOutcome::Leased(occ) =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::Build)
            .await?
    else {
        panic!("occupier must lease first");
    };
    assert_eq!(occ.job.name.as_str(), "occupier");
    for idx in 0..4 {
        let database::queries::ci_runs::LeaseJobOutcome::Leased(bf) = lease_in_lane(
            pool,
            worker.id,
            ttl,
            database::queries::ci_runs::LeaseRequestLane::Build,
        )
        .await?
        else {
            panic!("backfill {idx} must lease");
        };
        assert_eq!(bf.job.name.as_str(), format!("tiny-backfill-{idx}"));
    }
    let while_reserved =
        lease_in_lane(pool, worker.id, ttl, database::queries::ci_runs::LeaseRequestLane::Build)
            .await?;
    assert_eq!(
        while_reserved,
        database::queries::ci_runs::LeaseJobOutcome::AtCapacity,
        "hard reservation draining for reserved-head must not lease a batch job"
    );
    let _ = batch_run;
    Ok(())
}

#[tokio::test]
async fn annotations_version_tracks_only_annotation_writes_and_watch_skips_annotations() {
    let setup = Setup::new().await;
    let project = create_sample_project(&setup.database).await.unwrap();
    let (worker, _) =
        pair_named_worker(&setup.database, "ann-worker", vec!["nix".to_owned()], 2).await.unwrap();

    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Schedule {
            base_sha: None,
            ci_schedule: None,
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
        head_sha: database::types::Commit::try_from("a".repeat(40)).unwrap(),
        actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
        jobs: vec![job_spec("step-a", database::types::JobKind::Step, vec![], 1).unwrap()],
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await
        .unwrap()
    else {
        panic!("expected run creation");
    };
    let run_id = created.run.id;
    let job_id = created.jobs[0].id;
    assert_eq!(*created.run.version, 1);
    assert_eq!(*created.run.annotations_version, 0);

    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30)).unwrap();
    let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::lease_next_job(connection, worker.id, lease_ttl).await
        })
        .await
        .unwrap()
    else {
        panic!("expected lease");
    };

    let after_lease = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::read_runs_for_watch(connection, &[run_id]).await
        })
        .await
        .unwrap();
    assert_eq!(after_lease.len(), 1);
    assert!(*after_lease[0].run.version > *created.run.version);
    assert_eq!(*after_lease[0].run.annotations_version, 0);
    let version_after_lease = *after_lease[0].run.version;

    let started = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::renew_lease(
                connection,
                worker.id,
                job_id,
                leased.lease_id,
                lease_ttl,
                true,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(started, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));

    let after_start = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::read_runs_for_watch(connection, &[run_id]).await
        })
        .await
        .unwrap();
    assert!(*after_start[0].run.version > version_after_lease);
    assert_eq!(*after_start[0].run.annotations_version, 0);
    let version_after_start = *after_start[0].run.version;

    let inputs = vec![
        database::queries::ci_runs::UpsertRunAnnotationInput {
            context: database::types::AnnotationContext::try_from("first-ctx").unwrap(),
            style: database::types::AnnotationStyle::Info,
            markdown: database::types::AnnotationMarkdown::try_from("hello").unwrap(),
        },
        database::queries::ci_runs::UpsertRunAnnotationInput {
            context: database::types::AnnotationContext::try_from("second-ctx").unwrap(),
            style: database::types::AnnotationStyle::Success,
            markdown: database::types::AnnotationMarkdown::try_from("world").unwrap(),
        },
    ];
    let stored = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::upsert_run_annotations(
                connection,
                worker.id,
                job_id,
                leased.lease_id,
                &inputs,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(stored, database::queries::ci_runs::UpsertRunAnnotationsOutcome::Stored(_)));

    let after_annotate = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::read_runs_for_watch(connection, &[run_id]).await
        })
        .await
        .unwrap();
    assert!(*after_annotate[0].run.version > version_after_start);
    assert_eq!(*after_annotate[0].run.annotations_version, 1);
    let version_after_annotate = *after_annotate[0].run.version;

    let completed = setup
        .database
        .write(async |connection| {
            database::queries::ci_runs::complete_job(
                connection,
                worker.id,
                job_id,
                leased.lease_id,
                &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
                None,
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(completed, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));

    let after_complete = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::read_runs_for_watch(connection, &[run_id]).await
        })
        .await
        .unwrap();
    assert!(*after_complete[0].run.version > version_after_annotate);
    assert_eq!(*after_complete[0].run.annotations_version, 1);

    let snapshot = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::get_run_annotations(connection, run_id).await
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(*snapshot.annotations_version, 1);
    let contexts: Vec<&str> =
        snapshot.annotations.iter().map(|item| item.context.as_str()).collect();
    assert_eq!(contexts, vec!["first-ctx", "second-ctx"]);

    let missing_id = database::types::RunId::try_from(999_999_i64).unwrap();
    let missing = setup
        .database
        .read(async |connection| {
            database::queries::ci_runs::get_run_annotations(connection, missing_id).await
        })
        .await
        .unwrap();
    assert!(missing.is_none());

    let detail = setup
        .database
        .read(async |connection| database::queries::ci_runs::get_run(connection, run_id).await)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(*detail.run.annotations_version, 1);
    assert_eq!(detail.annotations.len(), 2);
}

async fn reconcile_projects(
    pool: &database::Pool,
    declared: Vec<database::queries::ci_projects::DeclaredProject>,
) -> Result<Vec<database::queries::ci_projects::Project>, Box<dyn std::error::Error>> {
    let declared = database::queries::ci_projects::DeclaredProjects::try_new(declared)
        .map_err(|error| format!("{error:?}"))?;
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
    assert_eq!(upserted.len(), declared.as_slice().len());
    Ok(upserted)
}

async fn project_that_holds_bots(
    pool: &database::Pool,
    hold: bool,
) -> Result<database::types::ProjectId, Box<dyn std::error::Error>> {
    let mut declared = declared_project("holds-bots", "lorenzolfm", "holds-bots", 560)?;
    declared.hold_bot_pull_requests = hold;
    let upserted = reconcile_projects(pool, vec![declared]).await?;
    assert_eq!(upserted[0].hold_bot_pull_requests, hold);
    Ok(upserted[0].id)
}

fn pull_request_by(
    number: i32,
    sender_is_bot: bool,
) -> Result<database::queries::ci_runs::RunTrigger, Box<dyn std::error::Error>> {
    Ok(database::queries::ci_runs::RunTrigger::PullRequest {
        sender_is_bot: Some(sender_is_bot),
        pr_number: database::types::PositiveInteger::try_from(number)?,
        base_sha: database::types::Commit::try_from("a".repeat(40))?,
    })
}

async fn release(
    pool: &database::Pool,
    run_id: database::types::RunId,
) -> Result<Option<database::queries::ci_runs::RunWithJobs>, database::Error> {
    pool.write(async |connection| {
        let start = database::queries::ci_runs::HeldRunStart::ByPerson;
        database::queries::ci_runs::release_held_run(connection, run_id, start).await
    })
    .await
}

#[tokio::test]
async fn a_held_run_leases_nothing_until_it_is_released_at_a_persons_priority()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = project_that_holds_bots(pool, true).await?;
    let (worker, _) = pair_named_worker(pool, "worker", vec!["nix".into()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let bot = "example-bot[bot]";

    let held = create_triggered_run_as(
        pool,
        project,
        pull_request_by(1, true)?,
        "refs/pull/1/head",
        1,
        bot,
    )
    .await?;
    assert_eq!(held.run.lifecycle, database::queries::ci_runs::RunLifecycle::Held);
    assert_eq!(held.run.activity.released_at, None);
    let person =
        create_triggered_run(pool, project, pull_request_by(2, false)?, "refs/pull/2/head", 2)
            .await?;
    assert_eq!(person.run.lifecycle, database::queries::ci_runs::RunLifecycle::Pending);
    let push =
        create_triggered_run_as(pool, project, push_trigger(), "refs/heads/main", 3, bot).await?;
    assert_eq!(push.run.lifecycle, database::queries::ci_runs::RunLifecycle::Pending);

    let mut leased = [
        lease_ready_job(pool, worker.id, ttl).await?.run.id,
        lease_ready_job(pool, worker.id, ttl).await?.run.id,
    ];
    leased.sort_unstable();
    assert_eq!(leased, [person.run.id, push.run.id]);
    assert!(next_lease(pool, worker.id).await?.is_none());

    let held_for = std::time::Duration::from_secs(7_200);
    setup.advance(held_for);
    let released = release(pool, held.run.id).await?.ok_or("the run was held")?;
    assert_eq!(released.run.lifecycle, database::queries::ci_runs::RunLifecycle::Pending);
    assert_eq!(released.run.priority, database::types::ci::RunPriority::Normal);
    assert_eq!(released.run.activity.held, held_for);
    let released_at = released.run.activity.released_at.ok_or("the run was released")?;
    assert_eq!(release(pool, held.run.id).await?, None);

    setup.advance(std::time::Duration::from_secs(3));
    let lease = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(lease.run.id, held.run.id);
    assert_eq!(lease.queued_at, released_at);
    assert_eq!(lease.run.activity.held, held_for);
    assert_eq!(lease.run.activity.waiting, std::time::Duration::from_secs(3));
    Ok(())
}

#[tokio::test]
async fn bot_pull_requests_run_at_once_without_the_setting()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = project_that_holds_bots(pool, false).await?;
    let run = create_triggered_run_as(
        pool,
        project,
        pull_request_by(1, true)?,
        "refs/pull/1/head",
        1,
        "example-bot[bot]",
    )
    .await?;
    assert_eq!(run.run.lifecycle, database::queries::ci_runs::RunLifecycle::Pending);
    Ok(())
}

#[tokio::test]
async fn a_held_run_cannot_finish_or_start_without_being_released()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = project_that_holds_bots(pool, true).await?;
    let held = create_triggered_run_as(
        pool,
        project,
        pull_request_by(1, true)?,
        "refs/pull/1/head",
        1,
        "example-bot[bot]",
    )
    .await?;
    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    for state in ["succeeded", "failed", "running", "waiting"] {
        let update = format!(
            "UPDATE runs SET state = '{state}', version = version + 1, started_at = updated_at, \
             finished_at = CASE WHEN '{state}' IN ('succeeded', 'failed') THEN updated_at END \
             WHERE id = $1"
        );
        let error = client.execute(&update, &[&*held.run.id]).await.unwrap_err();
        let message = error.as_db_error().ok_or("a database error")?.message().to_owned();
        assert!(message.contains("held"), "{state}: {message}");
    }
    let stored = read_run(pool, held.run.id).await?;
    assert_eq!(stored.run.lifecycle, database::queries::ci_runs::RunLifecycle::Held);
    Ok(())
}

#[tokio::test]
async fn a_run_waits_while_its_jobs_are_queued_and_its_times_add_up_to_wall_time()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "worker", vec!["nix".into()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(300))?;
    let seconds = std::time::Duration::from_secs;
    let state = async |run_id| -> Result<_, Box<dyn std::error::Error>> {
        Ok(read_run(pool, run_id).await?.run.lifecycle.state())
    };
    let webhook = NixEvalWebhook::Push { branch: "main", actor: "lorenzolfm" };
    let run = create_nix_eval_run(pool, project.id, webhook, 1).await?.run;
    assert_eq!(state(run.id).await?, database::types::RunState::Pending);

    setup.advance(seconds(10));
    let eval = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(state(run.id).await?, database::types::RunState::Running);
    let builds = ["first", "second"]
        .map(|name| job_spec(name, database::types::JobKind::NixBuild, vec![], 1))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    report_eval_builds(pool, worker.id, &eval, &builds).await?;
    assert_eq!(state(run.id).await?, database::types::RunState::Running);

    setup.advance(seconds(20));
    succeed_leased_job(pool, worker.id, eval.job.id, eval.lease_id, ttl).await?;
    assert_eq!(state(run.id).await?, database::types::RunState::Waiting);

    setup.advance(seconds(40));
    let first = lease_ready_job(pool, worker.id, ttl).await?;
    assert_eq!(state(run.id).await?, database::types::RunState::Running);

    setup.advance(seconds(80));
    succeed_leased_job(pool, worker.id, first.job.id, first.lease_id, ttl).await?;
    assert_eq!(state(run.id).await?, database::types::RunState::Waiting);

    setup.advance(seconds(100));
    let second = lease_ready_job(pool, worker.id, ttl).await?;
    setup.advance(seconds(200));
    succeed_leased_job(pool, worker.id, second.job.id, second.lease_id, ttl).await?;

    let finished = read_run(pool, run.id).await?.run;
    let database::queries::ci_runs::RunLifecycle::Succeeded { finished_at, .. } =
        finished.lifecycle
    else {
        return Err(format!("expected Succeeded, got {:?}", finished.lifecycle).into());
    };
    let activity = finished.activity;
    assert_eq!(activity.held, std::time::Duration::ZERO);
    assert_eq!(activity.waiting, seconds(10 + 40 + 100));
    assert_eq!(activity.running, seconds(20 + 80 + 200));
    assert_eq!(activity.waiting + activity.running, finished_at - finished.created_at);
    Ok(())
}

struct RaisedProjects {
    raised: database::types::ProjectId,
    normal: database::types::ProjectId,
    raised_shadow: database::types::ProjectId,
}

async fn raised_projects(
    pool: &database::Pool,
) -> Result<RaisedProjects, Box<dyn std::error::Error>> {
    let mut raised = declared_project("homelab", "lorenzolfm", "homelab", 682)?;
    raised.raise_pull_requests = true;
    raised.hold_bot_pull_requests = true;
    let normal = declared_project("elo", "lorenzolfm", "elo", 683)?;
    let mut raised_shadow = declared_project("lune", "lorenzolfm", "lune", 684)?;
    raised_shadow.raise_pull_requests = true;
    raised_shadow.mode = database::types::ProjectMode::Shadow;
    let upserted = reconcile_projects(pool, vec![raised, normal, raised_shadow]).await?;
    let [raised, normal, raised_shadow] = <[_; 3]>::try_from(upserted)
        .map_err(|projects| format!("expected three projects, got {projects:?}"))?
        .map(|project| project.id);
    Ok(RaisedProjects { raised, normal, raised_shadow })
}

async fn push_to_pull_request(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    number: i32,
    sender_is_bot: bool,
) -> Result<database::queries::ci_runs::RunWithJobs, Box<dyn std::error::Error>> {
    create_triggered_run_as(
        pool,
        project_id,
        pull_request_by(number, sender_is_bot)?,
        &format!("refs/pull/{number}/head"),
        usize::try_from(number)?,
        if sender_is_bot { "example-bot[bot]" } else { "lorenzolfm" },
    )
    .await
}

#[tokio::test]
async fn a_persons_pull_request_in_a_raised_project_goes_before_an_older_one()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let projects = raised_projects(pool).await?;
    let (worker, _) = pair_named_worker(pool, "worker", vec!["nix".into()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;

    let shadow = push_to_pull_request(pool, projects.raised_shadow, 1, false).await?;
    setup.advance(std::time::Duration::from_secs(60));
    let normal = push_to_pull_request(pool, projects.normal, 2, false).await?;
    setup.advance(std::time::Duration::from_secs(60));
    let raised = push_to_pull_request(pool, projects.raised, 3, false).await?;

    for (run, priority, reason) in [
        (
            &shadow,
            database::types::ci::RunPriority::Normal,
            database::types::ci::RunPriorityReason::HumanSender,
        ),
        (
            &normal,
            database::types::ci::RunPriority::Normal,
            database::types::ci::RunPriorityReason::HumanSender,
        ),
        (
            &raised,
            database::types::ci::RunPriority::High,
            database::types::ci::RunPriorityReason::ProjectSetting,
        ),
    ] {
        assert_eq!((run.run.priority, run.run.priority_reason()), (priority, reason));
    }
    for expected in [&raised, &normal, &shadow] {
        assert_eq!(lease_ready_job(pool, worker.id, ttl).await?.run.id, expected.run.id);
    }
    Ok(())
}

#[tokio::test]
async fn a_raised_project_raises_only_the_runs_that_a_person_started()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let raised = raised_projects(pool).await?.raised;
    let decided =
        |run: &database::queries::ci_runs::RunRecord| (run.priority, run.priority_reason());
    let by_project = (
        database::types::ci::RunPriority::High,
        database::types::ci::RunPriorityReason::ProjectSetting,
    );

    let bot = push_to_pull_request(pool, raised, 1, true).await?;
    assert_eq!(bot.run.lifecycle, database::queries::ci_runs::RunLifecycle::Held);
    assert_eq!(
        decided(&bot.run),
        (database::types::ci::RunPriority::Low, database::types::ci::RunPriorityReason::BotSender)
    );
    let released = release(pool, bot.run.id).await?.ok_or("the run was held")?;
    assert_eq!(decided(&released.run), by_project);

    let person = push_to_pull_request(pool, raised, 2, false).await?;
    assert_eq!(decided(&person.run), by_project);
    let bot_after_person = create_triggered_run_as(
        pool,
        raised,
        pull_request_by(2, true)?,
        "refs/pull/2/head",
        3,
        "example-bot[bot]",
    )
    .await?;
    assert_eq!(decided(&bot_after_person.run), by_project);

    let schedule =
        database::queries::ci_runs::RunTrigger::Schedule { base_sha: None, ci_schedule: None };
    let manual = database::queries::ci_runs::RunTrigger::Manual {
        base_sha: None,
        inputs: database::types::ci::RunInputs::empty(),
    };
    for (seed, trigger, actor, expected) in [
        (
            4,
            schedule,
            "example-bot[bot]",
            (
                database::types::ci::RunPriority::Low,
                database::types::ci::RunPriorityReason::BotActor,
            ),
        ),
        (
            5,
            manual,
            "lorenzolfm",
            (
                database::types::ci::RunPriority::Normal,
                database::types::ci::RunPriorityReason::Default,
            ),
        ),
        (
            6,
            push_trigger(),
            "lorenzolfm",
            (database::types::ci::RunPriority::High, database::types::ci::RunPriorityReason::Push),
        ),
    ] {
        let run =
            create_triggered_run_as(pool, raised, trigger, "refs/heads/main", seed, actor).await?;
        assert_eq!(decided(&run.run), expected, "{actor}");
    }
    Ok(())
}

async fn cancel_and_rerun(
    pool: &database::Pool,
    run_id: database::types::RunId,
) -> Result<database::queries::ci_runs::RunRecord, Box<dyn std::error::Error>> {
    let cancelled = pool
        .write(async |connection| {
            let reason = database::types::RunCancelReason::UserRequested;
            database::queries::ci_runs::cancel_run(connection, run_id, reason).await
        })
        .await?;
    assert!(matches!(cancelled, database::queries::ci_runs::CancelRunOutcome::Cancelled(_)));
    let rerun = pool
        .write(async |connection| {
            let mode = database::queries::ci_runs::RerunRunMode::All;
            database::queries::ci_runs::rerun_run(connection, run_id, mode).await
        })
        .await?;
    let database::queries::ci_runs::RerunRunOutcome::Requeued(rerun) = rerun else {
        return Err(format!("expected Requeued, got {rerun:?}").into());
    };
    assert_eq!(rerun.run.lifecycle, database::queries::ci_runs::RunLifecycle::Pending);
    Ok(rerun.run)
}

#[tokio::test]
async fn the_setting_decides_when_a_person_starts_a_held_run_and_a_rerun_keeps_the_priority()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let declare = async |raise| -> Result<_, Box<dyn std::error::Error>> {
        let mut declared = declared_project("homelab", "lorenzolfm", "homelab", 682)?;
        declared.hold_bot_pull_requests = true;
        declared.raise_pull_requests = raise;
        Ok(reconcile_projects(pool, vec![declared]).await?[0].id)
    };
    let priority_when = |raised| {
        if raised {
            database::types::ci::RunPriority::High
        } else {
            database::types::ci::RunPriority::Normal
        }
    };

    for (number, raised) in [(1, true), (2, false)] {
        let project = declare(raised).await?;
        let held = push_to_pull_request(pool, project, number, true).await?.run.id;
        setup.advance(std::time::Duration::from_secs(1));
        let released = release(pool, held).await?.ok_or("the run was held")?;
        assert_eq!(released.run.priority, priority_when(raised));

        declare(!raised).await?;
        setup.advance(std::time::Duration::from_secs(1));
        let rerun = cancel_and_rerun(pool, held).await?;
        assert_eq!(rerun.priority, priority_when(raised), "the rerun of run {number}");
    }

    for (number, raised) in [(3, true), (4, false)] {
        let project = declare(!raised).await?;
        let held = push_to_pull_request(pool, project, number, true).await?.run;
        assert_eq!(held.lifecycle, database::queries::ci_runs::RunLifecycle::Held);
        setup.advance(std::time::Duration::from_secs(1));
        declare(raised).await?;
        let started = cancel_and_rerun(pool, held.id).await?;
        assert_eq!(started.priority, priority_when(raised), "the first start of run {number}");
    }
    Ok(())
}

#[tokio::test]
async fn a_steady_stream_of_raised_runs_leaves_every_aged_job_its_bounded_turn()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let projects = raised_projects(pool).await?;
    let (worker, _) = pair_named_worker(pool, "single-slot", vec!["nix".into()], 1).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))?;
    let mut aged = Vec::new();
    for number in 1..=3 {
        aged.push(push_to_pull_request(pool, projects.normal, number, false).await?.run.id);
        setup.advance(std::time::Duration::from_secs(1));
    }
    setup.advance(std::time::Duration::from_secs(3_601));

    let active_leases_max = 1;
    let leases_max = aged.len() * (2 * active_leases_max + 1);
    let mut leased_after = Vec::new();
    for (number, lease) in (100..).zip(1..=leases_max) {
        push_to_pull_request(pool, projects.raised, number, false).await?;
        push_to_pull_request(pool, projects.raised, number + 1_000, false).await?;
        let leased = lease_ready_job(pool, worker.id, ttl).await?;
        if leased.run.project_id == projects.normal {
            assert_eq!(leased.run.id, aged[leased_after.len()]);
            leased_after.push(lease);
        }
        succeed_leased_job(pool, worker.id, leased.job.id, leased.lease_id, ttl).await?;
        setup.advance(std::time::Duration::from_secs(30));
    }
    assert_eq!(leased_after.len(), aged.len(), "{leased_after:?} within {leases_max} leases");
    for (older, lease) in leased_after.iter().enumerate() {
        assert!(*lease <= (older + 1) * (2 * active_leases_max + 1), "{leased_after:?}");
    }
    Ok(())
}

struct RootedStream<'a> {
    pool: &'a database::Pool,
    project_id: database::types::ProjectId,
    worker_id: database::types::WorkerId,
    ttl: database::queries::ci_runs::LeaseTtl,
}

impl RootedStream<'_> {
    async fn queue(
        &self,
        number: i32,
    ) -> Result<database::types::RunId, Box<dyn std::error::Error>> {
        let webhook = NixEvalWebhook::PullRequest {
            number: database::types::PositiveInteger::try_from(number)?,
            sender_is_bot: false,
            actor: "lorenzolfm",
        };
        let sha_seed = usize::try_from(number)?;
        Ok(create_nix_eval_run(self.pool, self.project_id, webhook, sha_seed).await?.run.id)
    }

    async fn evaluate(&self) -> Result<Option<database::types::RunId>, Box<dyn std::error::Error>> {
        let lane = database::queries::ci_runs::LeaseRequestLane::NixEval;
        let eval = match lease_in_lane(self.pool, self.worker_id, self.ttl, lane).await? {
            database::queries::ci_runs::LeaseJobOutcome::Leased(eval) => eval,
            database::queries::ci_runs::LeaseJobOutcome::NoEligibleJob => return Ok(None),
            other => return Err(format!("expected an evaluation or none, got {other:?}").into()),
        };
        let (worker_id, ttl) = (self.worker_id, self.ttl);
        let renewed = self
            .pool
            .write(async |connection| {
                let (job_id, lease_id) = (eval.job.id, eval.lease_id);
                database::queries::ci_runs::renew_lease(
                    connection, worker_id, job_id, lease_id, ttl, true,
                )
                .await
            })
            .await?;
        assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
        let build = job_spec("build", database::types::JobKind::NixBuild, vec![], 1)?;
        report_eval_builds(self.pool, self.worker_id, &eval, &[build]).await?;
        succeed_leased_job(self.pool, self.worker_id, eval.job.id, eval.lease_id, self.ttl).await?;
        Ok(Some(eval.run.id))
    }

    async fn free_one_root(&self) -> Result<(), Box<dyn std::error::Error>> {
        let lane = database::queries::ci_runs::LeaseRequestLane::Build;
        let leased = lease_in_lane(self.pool, self.worker_id, self.ttl, lane).await?;
        let database::queries::ci_runs::LeaseJobOutcome::Leased(build) = leased else {
            return Err(format!("expected a build, got {leased:?}").into());
        };
        succeed_leased_job(self.pool, self.worker_id, build.job.id, build.lease_id, self.ttl).await
    }
}

#[tokio::test]
async fn raised_runs_share_the_normal_root_limit_so_an_aged_evaluation_gets_its_turn()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let projects = raised_projects(pool).await?;
    let (worker, _) = pair_named_worker(pool, "rooted", vec!["nix".into()], 4).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_hours(1))?;
    let stream = RootedStream { pool, project_id: projects.raised, worker_id: worker.id, ttl };
    let normal_max = i32::try_from(database::queries::ci_runs::NIX_ROOTED_RUNS_NORMAL_MAX)?;

    for number in 1..=normal_max {
        let run_id = stream.queue(number).await?;
        assert_eq!(stream.evaluate().await?, Some(run_id));
    }
    let waiting = RootedStream { project_id: projects.normal, ..stream }.queue(1_000).await?;
    setup.advance(std::time::Duration::from_secs(3_601));
    let next_raised = stream.queue(2_000).await?;
    assert_eq!(stream.evaluate().await?, None, "raised runs took a root reserved for pushes");

    let push = NixEvalWebhook::Push { branch: "main", actor: "lorenzolfm" };
    let push = create_nix_eval_run(pool, projects.normal, push, 3_000).await?.run.id;
    assert_eq!(stream.evaluate().await?, Some(push));
    stream.free_one_root().await?;

    let leases_max = 3;
    let mut evaluated = Vec::new();
    for number in 1..=leases_max {
        stream.queue(2_000 + number).await?;
        stream.free_one_root().await?;
        evaluated.push(stream.evaluate().await?.ok_or("a root is free")?);
    }
    assert!(evaluated.contains(&waiting), "{waiting:?} not in {evaluated:?}");
    assert!(evaluated.contains(&next_raised), "{next_raised:?} not in {evaluated:?}");
    Ok(())
}

async fn add_job_annotation(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    job_id: database::types::JobId,
    lease_id: database::types::LeaseId,
    context: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let input = database::queries::ci_runs::UpsertRunAnnotationInput {
        context: database::types::AnnotationContext::try_from(context)?,
        style: database::types::AnnotationStyle::Info,
        markdown: database::types::AnnotationMarkdown::try_from(format!("note for {context}"))?,
    };
    let outcome = pool
        .write(async |connection| {
            database::queries::ci_runs::upsert_run_annotations(
                connection,
                worker_id,
                job_id,
                lease_id,
                std::slice::from_ref(&input),
            )
            .await
        })
        .await?;
    assert!(matches!(outcome, database::queries::ci_runs::UpsertRunAnnotationsOutcome::Stored(_)));
    Ok(())
}

#[tokio::test]
async fn each_new_attempt_that_clears_annotations_bumps_their_version()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "annotator", vec!["nix".into()], 2).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let steps = vec![ci_step("a", vec![], 5, serde_json::json!({}))?];
    let run_id = create_run_with_jobs(pool, project.id, 1, steps).await?.run.id;
    let annotate = async |lease: &database::queries::ci_runs::LeasedJob| {
        add_job_annotation(pool, worker.id, lease.job.id, lease.lease_id, "note").await
    };
    let version_and_count = async || -> Result<(i64, usize), Box<dyn std::error::Error>> {
        let run = read_run(pool, run_id).await?;
        Ok((*run.run.annotations_version, run.annotations.len()))
    };

    let unstarted = lease_ready_job(pool, worker.id, ttl).await?;
    annotate(&unstarted).await?;
    assert_eq!(version_and_count().await?, (1, 1));
    let released = pool
        .write(async |connection| {
            database::queries::ci_runs::release_unstarted_lease(
                connection,
                worker.id,
                unstarted.job.id,
                unstarted.lease_id,
            )
            .await
        })
        .await?;
    assert_eq!(released, database::queries::ci_runs::ReleaseUnstartedLeaseOutcome::Requeued);
    assert_eq!(version_and_count().await?, (2, 0));

    let given_back = lease_and_start_job(pool, worker.id, ttl).await?;
    annotate(&given_back).await?;
    assert_eq!(version_and_count().await?, (3, 1));
    let released = give_back(pool, worker.id, &given_back).await?;
    assert!(matches!(released, database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { .. }));
    assert_eq!(version_and_count().await?, (4, 0));

    let without_annotations = lease_and_start_job(pool, worker.id, ttl).await?;
    let released = give_back(pool, worker.id, &without_annotations).await?;
    assert!(matches!(released, database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { .. }));
    assert_eq!(version_and_count().await?, (4, 0));

    let failed = lease_and_start_job(pool, worker.id, ttl).await?;
    annotate(&failed).await?;
    assert_eq!(version_and_count().await?, (5, 1));
    retried(finish_step(pool, worker.id, &failed, failed_step()).await?)?;
    assert_eq!(version_and_count().await?, (6, 0));

    let succeeded = lease_and_start_job(pool, worker.id, ttl).await?;
    annotate(&succeeded).await?;
    let completion =
        database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None };
    let completed = finish_step(pool, worker.id, &succeeded, completion).await?;
    assert!(matches!(completed, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));
    assert_eq!(version_and_count().await?, (7, 1));
    let rerun = pool
        .write(async |connection| {
            let mode = database::queries::ci_runs::RerunRunMode::All;
            database::queries::ci_runs::rerun_run(connection, run_id, mode).await
        })
        .await?;
    let database::queries::ci_runs::RerunRunOutcome::Requeued(rerun) = rerun else {
        return Err(format!("expected Requeued, got {rerun:?}").into());
    };
    assert_eq!(*rerun.run.annotations_version, 8);
    assert_eq!(rerun.annotations, Vec::new());
    assert_eq!(version_and_count().await?, (8, 0));
    Ok(())
}

async fn enable_worker_fuzz(
    pool: &database::Pool,
    worker: &database::queries::ci_workers::Worker,
) -> Result<(), Box<dyn std::error::Error>> {
    let fuzz_caps = worker.capabilities.with_fuzz(true);
    let hb = pool
        .write(async |connection| {
            database::queries::ci_workers::heartbeat(
                connection,
                worker.id,
                *worker.hardware,
                fuzz_caps,
                true,
                None,
            )
            .await
        })
        .await?;
    assert!(matches!(hb, database::queries::ci_workers::HeartbeatOutcome::Recorded(_)));
    Ok(())
}

#[tokio::test]
async fn expire_stale_leases_detailed_uses_bounded_queries_for_mixed_32_job_reap()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let mut workers = Vec::with_capacity(4);
    for idx in 0..4usize {
        let (worker, _) =
            pair_named_worker(pool, &format!("reap-worker-{idx}"), vec!["nix".into()], 32).await?;
        enable_worker_fuzz(pool, &worker).await?;
        workers.push(worker);
    }
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;

    let mut jobs = Vec::with_capacity(32);
    for idx in 0..2usize {
        jobs.push(job_spec(
            &format!("batch-requeue-{idx}"),
            database::types::JobKind::Fuzz,
            vec![],
            2,
        )?);
    }
    for idx in 0..2usize {
        jobs.push(job_spec(
            &format!("batch-lost-{idx}"),
            database::types::JobKind::Mutation,
            vec![],
            1,
        )?);
    }
    for idx in 0..14usize {
        let max_attempts = i16::try_from(2 + (idx % 3)).unwrap();
        jobs.push(job_spec(
            &format!("step-requeue-{idx}"),
            database::types::JobKind::Step,
            vec![],
            max_attempts,
        )?);
    }
    for idx in 0..14usize {
        jobs.push(job_spec(
            &format!("step-lost-{idx}"),
            database::types::JobKind::Step,
            vec![],
            3,
        )?);
    }

    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main")?,
        head_sha: "a".repeat(40).parse()?,
        actor: database::types::GithubActor::try_from("lorenzolfm")?,
        jobs,
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = pool
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await?
    else {
        return Err("expected Created".into());
    };
    let run_id = created.run.id;

    let mut active_by_name: std::collections::BTreeMap<
        String,
        (database::types::JobId, database::types::LeaseId, database::types::WorkerId),
    > = std::collections::BTreeMap::new();
    for idx in 0..32usize {
        let picker = workers[idx % workers.len()].id;
        let leased = lease_ready_job(pool, picker, ttl).await?;
        let name = leased.job.name.as_str().to_owned();
        if name.starts_with("batch-requeue-")
            || (name.starts_with("step-requeue-")
                && name != "step-requeue-0"
                && name != "step-requeue-1")
        {
            add_job_annotation(pool, picker, leased.job.id, leased.lease_id, &name).await?;
        }
        active_by_name.insert(name, (leased.job.id, leased.lease_id, picker));
    }

    for round in 0..2usize {
        setup.advance(std::time::Duration::from_secs(31));
        let mut expired_count = 0usize;
        for (name, &(job_id, lease_id, _)) in &active_by_name {
            let expire_now = name.starts_with("step-lost-")
                || (round == 0 && (name == "step-requeue-0" || name == "step-requeue-1"));
            if expire_now {
                let expired = pool
                    .write(async |connection| {
                        database::queries::ci_runs::expire_lease(connection, job_id, lease_id).await
                    })
                    .await?;
                assert!(matches!(
                    expired,
                    database::queries::ci_runs::ExpireLeaseOutcome::Requeued(_)
                ));
                expired_count += 1;
            }
        }
        for idx in 0..expired_count {
            let picker = workers[(idx + round) % workers.len()].id;
            let leased = lease_ready_job(pool, picker, ttl).await?;
            let name = leased.job.name.as_str().to_owned();
            if (round == 0 && (name == "step-requeue-0" || name == "step-requeue-1"))
                || (round == 1 && name == "step-lost-0")
            {
                add_job_annotation(pool, picker, leased.job.id, leased.lease_id, &name).await?;
            }
            active_by_name.insert(name, (leased.job.id, leased.lease_id, picker));
        }
    }

    setup.advance(std::time::Duration::from_secs(31));
    let annotations_version_before = *read_run(pool, run_id).await?.run.annotations_version;
    let recorded = RecordedSpans::start();
    recorded.reset();
    let batch = std::num::NonZeroU16::new(32).unwrap();
    let expired = pool
        .write(async |connection| {
            database::queries::ci_runs::expire_stale_leases_detailed(connection, batch).await
        })
        .await?;
    let summary = recorded.last_write_transaction()?;

    assert_eq!(expired.total(), 32);
    assert_eq!(expired.terminated.len(), 16);
    assert!(
        summary.update_count <= 3,
        "expected <= 3 UPDATE statements (requeued, lost, run), got {} (total={})",
        summary.update_count,
        summary.total_count,
    );
    assert_eq!(
        summary.delete_count, 1,
        "expected exactly 1 batched DELETE FROM run_annotations, got {}",
        summary.delete_count,
    );

    let after = read_run(pool, run_id).await?;
    for job in &after.jobs {
        let name = job.name.as_str();
        if name.starts_with("batch-requeue-") {
            assert_eq!(job.lifecycle.state(), database::types::JobState::Queued);
            assert!(job.lost_on_workers.is_none());
        } else if name.starts_with("batch-lost-") {
            assert_eq!(job.lifecycle.state(), database::types::JobState::WorkerLost);
            assert!(job.ended_by_lost_lease());
            assert!(job.lost_on_workers.is_none());
            let database::queries::ci_runs::JobLifecycle::WorkerLost { reason, .. } =
                &job.lifecycle
            else {
                return Err(format!("expected LeaseLost for {name}").into());
            };
            let database::queries::ci_runs::WorkerLostReason::LeaseLost { summary_markdown } =
                reason
            else {
                return Err(format!("expected LeaseLost reason for {name}").into());
            };
            assert!(
                summary_markdown.as_ref().is_some_and(|text| text
                    .as_str()
                    .contains("did not report this run's results"))
            );
        } else if name.starts_with("step-requeue-") {
            assert_eq!(job.lifecycle.state(), database::types::JobState::Queued);
            let lost = job.lost_on_workers.as_ref().expect("step requeue records lost_on_workers");
            let expected_len =
                if name == "step-requeue-0" || name == "step-requeue-1" { 2 } else { 1 };
            assert_eq!(lost.len(), expected_len, "unexpected lost_on_workers for {name}");
        } else if name.starts_with("step-lost-") {
            assert_eq!(job.lifecycle.state(), database::types::JobState::WorkerLost);
            assert!(job.ended_by_lost_lease());
            let lost = job.lost_on_workers.as_ref().expect("step lost records lost_on_workers");
            assert_eq!(lost.len(), 3, "unexpected lost_on_workers for {name}");
        } else {
            return Err(format!("unexpected job {name}").into());
        }
    }
    let snapshot = pool
        .read(async |connection| {
            database::queries::ci_runs::get_run_annotations(connection, run_id).await
        })
        .await?
        .expect("run should exist");
    assert_eq!(snapshot.annotations.len(), 1);
    assert_eq!(snapshot.annotations[0].context.as_str(), "step-lost-0");
    assert_eq!(*snapshot.annotations_version, annotations_version_before + 1);
    Ok(())
}

#[tokio::test]
async fn revoke_worker_detailed_uses_bounded_queries_for_mixed_multi_job_run()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) =
        pair_named_worker(pool, "revoke-mixed-worker", vec!["nix".into()], 32).await?;
    enable_worker_fuzz(pool, &worker).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(300))?;

    let mut jobs = Vec::with_capacity(16);
    jobs.push(job_spec("rev-batch-lost-0", database::types::JobKind::Mutation, vec![], 1)?);
    for idx in 0..8usize {
        let max_attempts = i16::try_from(2 + (idx % 3)).unwrap();
        jobs.push(job_spec(
            &format!("rev-step-rq-{idx}"),
            database::types::JobKind::Step,
            vec![],
            max_attempts,
        )?);
    }
    for idx in 0..7usize {
        jobs.push(job_spec(
            &format!("rev-step-lost-{idx}"),
            database::types::JobKind::Step,
            vec![],
            3,
        )?);
    }

    let run_input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: database::queries::ci_runs::RunTrigger::Manual {
            base_sha: None,
            inputs: database::types::ci::RunInputs::empty(),
        },
        ref_name: database::types::GitRefName::try_from("refs/heads/main")?,
        head_sha: "b".repeat(40).parse()?,
        actor: database::types::GithubActor::try_from("lorenzolfm")?,
        jobs,
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(created) = pool
        .write(async |connection| {
            database::queries::ci_runs::create_run(connection, &run_input).await
        })
        .await?
    else {
        return Err("expected Created".into());
    };
    let run_id = created.run.id;

    let mut active_by_name: std::collections::BTreeMap<
        String,
        (database::types::JobId, database::types::LeaseId),
    > = std::collections::BTreeMap::new();
    for _ in 0..16usize {
        let leased = lease_ready_job(pool, worker.id, ttl).await?;
        let name = leased.job.name.as_str().to_owned();
        if name.starts_with("rev-step-rq-") {
            add_job_annotation(pool, worker.id, leased.job.id, leased.lease_id, &name).await?;
        }
        active_by_name.insert(name, (leased.job.id, leased.lease_id));
    }

    for _ in 0..2usize {
        setup.advance(std::time::Duration::from_secs(301));
        for (name, &(job_id, lease_id)) in &active_by_name {
            if name.starts_with("rev-step-lost-") {
                let expired = pool
                    .write(async |connection| {
                        database::queries::ci_runs::expire_lease(connection, job_id, lease_id).await
                    })
                    .await?;
                assert!(matches!(
                    expired,
                    database::queries::ci_runs::ExpireLeaseOutcome::Requeued(_)
                ));
            }
        }
        for _ in 0..7usize {
            let leased = lease_ready_job(pool, worker.id, ttl).await?;
            active_by_name
                .insert(leased.job.name.as_str().to_owned(), (leased.job.id, leased.lease_id));
        }
    }

    let annotations_version_before = *read_run(pool, run_id).await?.run.annotations_version;
    let recorded = RecordedSpans::start();
    recorded.reset();
    let outcome = pool
        .write(async |connection| {
            database::queries::ci_workers::revoke_worker_detailed(connection, worker.id).await
        })
        .await?;
    let summary = recorded.last_write_transaction()?;

    let database::queries::ci_workers::RevokeWorkerDetailedOutcome::Revoked {
        requeued_jobs,
        terminated_jobs,
        ..
    } = outcome
    else {
        return Err("expected Revoked".into());
    };
    assert_eq!(requeued_jobs.len(), 8);
    assert_eq!(terminated_jobs.len(), 8);
    assert!(
        summary.update_count <= 4,
        "expected <= 4 UPDATE statements (worker, requeued, lost, run), got {} (total={})",
        summary.update_count,
        summary.total_count,
    );
    assert!(
        summary.delete_count <= 2,
        "expected <= 2 DELETE statements (1 gate releases + 1 annotations), got {}",
        summary.delete_count,
    );

    let snapshot = pool
        .read(async |connection| {
            database::queries::ci_runs::get_run_annotations(connection, run_id).await
        })
        .await?
        .expect("run should exist");
    assert_eq!(snapshot.annotations, Vec::new());
    assert_eq!(*snapshot.annotations_version, annotations_version_before + 1);
    Ok(())
}

fn infra_failed() -> Result<database::queries::ci_runs::JobCompletion, Box<dyn std::error::Error>> {
    Ok(database::queries::ci_runs::JobCompletion::InfraFailed {
        summary_markdown: Some("\nThe disk is full.\nFree some space.".try_into()?),
    })
}

fn network_failed() -> Result<database::queries::ci_runs::JobCompletion, Box<dyn std::error::Error>>
{
    Ok(database::queries::ci_runs::JobCompletion::NetworkFailed {
        summary_markdown: "Connection reset by peer".try_into()?,
    })
}

async fn attempt_job(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    completion: database::queries::ci_runs::JobCompletion,
) -> Result<database::queries::ci_runs::CompleteJobOutcome, Box<dyn std::error::Error>> {
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let lease = lease_and_start_job(pool, worker_id, ttl).await?;
    Ok(finish_step(pool, worker_id, &lease, completion).await?)
}

async fn give_back(
    pool: &database::Pool,
    worker_id: database::types::WorkerId,
    lease: &database::queries::ci_runs::LeasedJob,
) -> Result<database::queries::ci_runs::ReleaseLeaseOutcome, database::Error> {
    pool.write(async |connection| {
        database::queries::ci_runs::release_lease(
            connection,
            worker_id,
            lease.job.id,
            lease.lease_id,
        )
        .await
    })
    .await
}

fn retried(
    outcome: database::queries::ci_runs::CompleteJobOutcome,
) -> Result<database::queries::retries::RetriedAttempt, Box<dyn std::error::Error>> {
    let database::queries::ci_runs::CompleteJobOutcome::Requeued { retried, .. } = outcome else {
        return Err(format!("expected a retry, got {outcome:?}").into());
    };
    Ok(*retried)
}

fn summary_of(
    job: &database::queries::ci_runs::JobRecord,
) -> Result<String, Box<dyn std::error::Error>> {
    let summary = match &job.lifecycle {
        database::queries::ci_runs::JobLifecycle::Failed { summary_markdown, .. }
        | database::queries::ci_runs::JobLifecycle::TimedOut { summary_markdown, .. } => {
            summary_markdown.as_ref()
        },
        database::queries::ci_runs::JobLifecycle::WorkerLost { reason, .. } => {
            reason.summary_markdown()
        },
        other => return Err(format!("expected a job that failed, got {other:?}").into()),
    };
    Ok(summary.map_or_default(|text| text.as_str().to_owned()))
}

fn final_summary(
    outcome: database::queries::ci_runs::CompleteJobOutcome,
) -> Result<String, Box<dyn std::error::Error>> {
    let database::queries::ci_runs::CompleteJobOutcome::Completed { job, .. } = outcome else {
        return Err(format!("expected no retry, got {outcome:?}").into());
    };
    summary_of(&job)
}

fn earlier(
    run: &database::queries::ci_runs::RunWithJobs,
) -> Vec<(i16, &'static str, &'static str, Option<&str>, &str)> {
    run.earlier_attempts
        .values()
        .flatten()
        .map(|attempt| {
            (
                *attempt.attempt,
                attempt.kind.as_str(),
                attempt.cause.as_str(),
                attempt.line.as_deref(),
                attempt.worker_name.as_str(),
            )
        })
        .collect()
}

#[tokio::test]
async fn an_infrastructure_failure_is_retried_twice_and_each_time_on_another_worker()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (first, _) = pair_named_worker(pool, "first", vec!["nix".into()], 2).await?;
    let (second, _) = pair_named_worker(pool, "second", vec!["nix".into()], 2).await?;
    let run = create_run_with_jobs(
        pool,
        project.id,
        1,
        vec![ci_step("a", vec![], 1, serde_json::json!({}))?],
    )
    .await?;

    let retry = retried(attempt_job(pool, first.id, infra_failed()?).await?)?;
    assert_eq!(retry.job_id, run.jobs[0].id);
    assert_eq!(retry.worker_id, first.id);
    assert_eq!(retry.state, database::types::TerminalJobState::WorkerLost);
    assert_eq!(retry.cause, database::types::FailureCause::Infrastructure);
    assert_eq!(retry.kind, database::types::RetryKind::Automatic);
    assert!(next_lease(pool, first.id).await?.is_none());

    retried(attempt_job(pool, second.id, infra_failed()?).await?)?;
    assert!(next_lease(pool, second.id).await?.is_none());

    assert_eq!(
        final_summary(attempt_job(pool, first.id, infra_failed()?).await?)?,
        "\nThe disk is full.\nFree some space."
    );
    let run = read_run(pool, run.run.id).await?;
    assert_eq!(run.run.lifecycle.state(), database::types::RunState::Failed);
    assert_eq!(*run.jobs[0].attempt, 3);
    let line = Some("The disk is full.");
    assert_eq!(
        earlier(&run),
        [
            (1, "automatic", "infrastructure", line, "first"),
            (2, "automatic", "infrastructure", line, "second"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn a_retry_stays_on_the_worker_that_failed_when_no_other_takes_it()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (failing, _) = pair_named_worker(pool, "failing", vec!["nix".into()], 2).await?;
    let step = || ci_step("a", vec![], 1, serde_json::json!({}));
    create_run_with_jobs(pool, project.id, 1, vec![step()?]).await?;
    pair_named_worker(pool, "deploys", vec!["nix".into(), "deploy".into()], 2).await?;
    pair_named_worker(pool, "other-labels", vec!["mac".into()], 2).await?;
    retried(attempt_job(pool, failing.id, infra_failed()?).await?)?;
    let alone = next_lease(pool, failing.id).await?.expect("no other worker can take the job");
    final_summary(finish_step(pool, failing.id, &alone, failed_step()).await?)?;

    create_run_with_jobs(pool, project.id, 2, vec![step()?]).await?;
    pair_named_worker(pool, "busy", vec!["nix".into()], 2).await?;
    retried(attempt_job(pool, failing.id, infra_failed()?).await?)?;
    setup.advance(std::time::Duration::from_secs(5 * 60 - 1));
    assert!(next_lease(pool, failing.id).await?.is_none());
    setup.advance(std::time::Duration::from_secs(1));
    assert!(next_lease(pool, failing.id).await?.is_some());
    Ok(())
}

#[tokio::test]
async fn a_worker_that_gives_a_retry_back_doesnt_keep_it_longer_from_the_one_that_failed()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (failing, _) = pair_named_worker(pool, "failing", vec!["nix".into()], 2).await?;
    let (other, _) = pair_named_worker(pool, "other", vec!["nix".into()], 2).await?;
    let step = ci_step("a", vec![], 1, serde_json::json!({}))?;
    create_run_with_jobs(pool, project.id, 1, vec![step]).await?;
    retried(attempt_job(pool, failing.id, infra_failed()?).await?)?;

    setup.advance(std::time::Duration::from_mins(4));
    let lease = next_lease(pool, other.id).await?.expect("the other worker takes the retry");
    let given_back = give_back(pool, other.id, &lease).await?;
    assert!(
        matches!(given_back, database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { .. }),
        "{given_back:?}"
    );
    assert!(next_lease(pool, failing.id).await?.is_none());
    setup.advance(std::time::Duration::from_mins(1));
    assert!(next_lease(pool, failing.id).await?.is_some());
    Ok(())
}

#[tokio::test]
async fn an_infrastructure_retry_prefers_the_fallback_unless_the_fallback_failed()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (failing, _) = pair_named_worker(pool, "failing", vec!["nix".into()], 2).await?;
    let (other, _) = pair_named_worker(pool, "other", vec!["nix".into()], 2).await?;
    let (fallback, _) = pair_named_worker(pool, "fallback", vec!["nix".into()], 2).await?;
    set_worker_fallback(pool, fallback.id, true).await?;
    let step = ci_step("a", vec![], 1, serde_json::json!({}))?;
    create_run_with_jobs(pool, project.id, 1, vec![step]).await?;

    retried(attempt_job(pool, failing.id, infra_failed()?).await?)?;
    assert!(next_lease(pool, failing.id).await?.is_none());
    assert!(next_lease(pool, other.id).await?.is_none());
    retried(attempt_job(pool, fallback.id, infra_failed()?).await?)?;
    assert!(next_lease(pool, fallback.id).await?.is_none());
    assert!(next_lease(pool, other.id).await?.is_some());
    Ok(())
}

#[tokio::test]
async fn a_network_failure_is_retried_after_30_seconds_and_then_after_2_minutes()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "first", vec!["nix".into()], 2).await?;
    pair_named_worker(pool, "second", vec!["nix".into()], 2).await?;
    let step = ci_step("a", vec![], 1, serde_json::json!({}))?;
    let run = create_run_with_jobs(pool, project.id, 1, vec![step]).await?;

    for delay in [30, 120] {
        let retry = retried(attempt_job(pool, worker.id, network_failed()?).await?)?;
        assert_eq!(retry.cause, database::types::FailureCause::Network);
        assert_eq!(retry.kind, database::types::RetryKind::Automatic);
        setup.advance(std::time::Duration::from_secs(delay - 1));
        assert!(next_lease(pool, worker.id).await?.is_none());
        setup.advance(std::time::Duration::from_secs(1));
    }
    assert_eq!(
        final_summary(attempt_job(pool, worker.id, network_failed()?).await?)?,
        "Connection reset by peer"
    );
    let run = read_run(pool, run.run.id).await?;
    assert_eq!(run.run.lifecycle.state(), database::types::RunState::Failed);
    let line = Some("Connection reset by peer");
    assert_eq!(
        earlier(&run),
        [(1, "automatic", "network", line, "first"), (2, "automatic", "network", line, "first"),]
    );
    Ok(())
}

#[tokio::test]
async fn only_infrastructure_and_network_failures_are_retried()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "worker", vec!["nix".into()], 2).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let mut retried_causes = Vec::new();
    for (index, &cause) in database::types::FailureCause::ALL.iter().enumerate() {
        let step = ci_step("a", vec![], 1, serde_json::json!({}))?;
        let run = create_run_with_jobs(pool, project.id, 1 + index, vec![step]).await?;
        let lease = lease_and_start_job(pool, worker.id, ttl).await?;
        assert_eq!(lease.run.id, run.run.id);
        let line = database::types::NonEmptyText::try_from("the line".to_owned())?;
        let reading = database::queries::failures::Reading {
            cause,
            line: Some(line),
            patterns: 1.try_into()?,
        };
        let outcome = pool
            .write(async |connection| {
                database::queries::ci_runs::complete_job_with_summary(
                    connection,
                    worker.id,
                    lease.job.id,
                    lease.lease_id,
                    &failed_step(),
                    Some(&reading),
                    None,
                    None,
                    None,
                )
                .await
            })
            .await?;
        if matches!(outcome, database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }) {
            let run = read_run(pool, run.run.id).await?;
            assert_eq!(
                earlier(&run),
                [(1, "automatic", cause.as_str(), Some("the line"), "worker")]
            );
            retried_causes.push(cause);
            let cancelled = pool
                .write(async |connection| {
                    database::queries::ci_runs::cancel_run(
                        connection,
                        run.run.id,
                        database::types::RunCancelReason::UserRequested,
                    )
                    .await
                })
                .await?;
            assert!(matches!(
                cancelled,
                database::queries::ci_runs::CancelRunOutcome::Cancelled(_)
            ));
        } else {
            assert_eq!(final_summary(outcome)?, "");
        }
    }
    assert_eq!(
        retried_causes,
        [database::types::FailureCause::Infrastructure, database::types::FailureCause::Network]
    );

    let step = ci_step("slow", vec![], 1, serde_json::json!({}))?;
    create_run_with_jobs(pool, project.id, 90, vec![step]).await?;
    let timed_out = database::queries::ci_runs::JobCompletion::TimedOut { summary_markdown: None };
    assert_eq!(final_summary(attempt_job(pool, worker.id, timed_out).await?)?, "");
    Ok(())
}

#[derive(Debug, Clone, Copy)]
enum AttemptEnd {
    InfraFailed,
    LeaseLost,
    GivenBack,
}

#[tokio::test]
async fn a_step_that_may_have_side_effects_runs_again_only_if_it_had_not_started()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    store_secret(pool, project.id, "TOKEN", "refs/heads/main").await?;
    let (builder, _) = pair_named_worker(pool, "builder", vec!["nix".into()], 2).await?;
    let labels = vec!["nix".into(), "deploy".into()];
    let (deployer, _) = pair_named_worker(pool, "deployer", labels, 2).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(30))?;
    let secrets = serde_json::json!(["TOKEN"]);
    let cases = [
        (serde_json::json!({"secrets": secrets}), false),
        (serde_json::json!({"secrets": secrets, "safe_to_retry": false}), false),
        (serde_json::json!({"secrets": secrets, "safe_to_retry": true}), true),
        (serde_json::json!({"secrets": secrets, "retries": 1}), true),
        (serde_json::json!({"safe_to_retry": false}), false),
        (serde_json::json!({}), true),
    ];
    let note = "Not retried: this step had started, and `ci.toml` doesn't say that it is safe to \
                run again.";
    let mut seed = 0;
    for (spec, safe) in cases {
        let worker = if spec.get("secrets").is_some() { &deployer } else { &builder };
        for started in [true, false] {
            for end in [AttemptEnd::InfraFailed, AttemptEnd::LeaseLost, AttemptEnd::GivenBack] {
                seed += 1;
                let case = format!("{spec} started={started} end={end:?}");
                let attempts = 1 + i16::from(spec.get("retries").is_some());
                let step = ci_step("deploy", vec![], attempts, spec.clone())?;
                let run = create_run_with_jobs(pool, project.id, seed, vec![step]).await?;
                let lease = if started {
                    lease_and_start_job(pool, worker.id, ttl).await?
                } else {
                    lease_ready_job(pool, worker.id, ttl).await?
                };
                assert_eq!(lease.run.id, run.run.id, "{case}");
                match end {
                    AttemptEnd::InfraFailed => {
                        let _ = finish_step(pool, worker.id, &lease, infra_failed()?).await?;
                    },
                    AttemptEnd::LeaseLost => {
                        setup.advance(std::time::Duration::from_secs(31));
                        let batch = std::num::NonZeroU16::new(1).unwrap();
                        let expired = pool
                            .write(async |connection| {
                                database::queries::ci_runs::expire_stale_leases_detailed(
                                    connection, batch,
                                )
                                .await
                            })
                            .await?;
                        assert_eq!(expired.total(), 1, "{case}");
                        assert_eq!(expired.retried.len(), usize::from(safe || !started), "{case}");
                    },
                    AttemptEnd::GivenBack => {
                        let _ = give_back(pool, worker.id, &lease).await?;
                    },
                }
                let job = read_run(pool, run.run.id).await?.jobs.remove(0);
                if safe || !started {
                    assert_eq!(job.lifecycle.state(), database::types::JobState::Queued, "{case}");
                    let again = lease_ready_job(pool, worker.id, ttl).await?;
                    assert_eq!(again.job.id, job.id, "{case}");
                    let _ = finish_step(pool, worker.id, &again, failed_step()).await?;
                    let _ = pool
                        .write(async |connection| {
                            database::queries::ci_runs::cancel_run(
                                connection,
                                run.run.id,
                                database::types::RunCancelReason::UserRequested,
                            )
                            .await
                        })
                        .await?;
                } else {
                    assert_eq!(
                        job.lifecycle.state(),
                        database::types::JobState::WorkerLost,
                        "{case}"
                    );
                    let summary = summary_of(&job)?;
                    assert!(summary.ends_with(&format!("\n\n{note}")), "{case}: {summary}");
                    assert_eq!(
                        job.ended_by_lost_lease(),
                        matches!(end, AttemptEnd::LeaseLost),
                        "{case}"
                    );
                }
            }
        }
    }
    Ok(())
}

#[tokio::test]
async fn a_run_and_a_project_stop_retrying_when_their_budget_is_used()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let other = create_project(pool, "other", "other", 43).await?;
    let (worker, _) = pair_named_worker(pool, "worker", vec!["nix".into()], 2).await?;
    let (late, _) = pair_named_worker(pool, "late", vec!["late".into()], 2).await?;
    let steps = |count: usize| {
        (0..count)
            .map(|index| ci_step(&format!("step-{index}"), vec![], 1, serde_json::json!({})))
            .collect::<Result<Vec<_>, _>>()
    };
    let run_max = usize::from(database::queries::retries::PER_RUN_MAX);
    let project_max = usize::from(database::queries::retries::PER_PROJECT_HOUR_MAX);

    let first = create_run_with_jobs(pool, project.id, 1, steps(run_max + 1)?).await?;
    for _ in 0..run_max {
        retried(attempt_job(pool, worker.id, network_failed()?).await?)?;
    }
    assert_eq!(
        final_summary(attempt_job(pool, worker.id, network_failed()?).await?)?,
        "Connection reset by peer\n\n\
         Not retried: this run already used its 20 automatic retries."
    );
    let first = read_run(pool, first.run.id).await?;
    assert_eq!(first.earlier_attempts.len(), run_max);

    for seed in 2..=project_max / run_max {
        create_run_with_jobs(pool, project.id, seed, steps(run_max)?).await?;
        for _ in 0..run_max {
            retried(attempt_job(pool, worker.id, network_failed()?).await?)?;
        }
    }
    create_run_with_jobs(pool, project.id, 50, steps(1)?).await?;
    assert_eq!(
        final_summary(attempt_job(pool, worker.id, network_failed()?).await?)?,
        "Connection reset by peer\n\n\
         Not retried: this project already used its 60 automatic retries of the last hour."
    );
    create_run_with_jobs(pool, other.id, 51, steps(1)?).await?;
    retried(attempt_job(pool, worker.id, network_failed()?).await?)?;

    let mut next = steps(1)?;
    next[0].required_labels = database::types::ci::Labels::parse(vec!["late".to_owned()])?;
    create_run_with_jobs(pool, project.id, 52, next.clone()).await?;
    create_run_with_jobs(pool, project.id, 53, next).await?;
    setup.advance(std::time::Duration::from_secs(60 * 60 - 1));
    assert!(
        final_summary(attempt_job(pool, late.id, network_failed()?).await?)?
            .contains("this project already used")
    );
    setup.advance(std::time::Duration::from_secs(1));
    retried(attempt_job(pool, late.id, network_failed()?).await?)?;
    Ok(())
}

#[tokio::test]
async fn jobs_that_a_worker_gives_back_leave_the_budget_alone()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "worker", vec!["nix".into()], 2).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))?;
    let step = ci_step("a", vec![], 1, serde_json::json!({}))?;
    let run = create_run_with_jobs(pool, project.id, 1, vec![step]).await?;
    let project_max = usize::from(database::queries::retries::PER_PROJECT_HOUR_MAX);
    for _ in 0..project_max {
        let lease = lease_and_start_job(pool, worker.id, ttl).await?;
        let released = pool
            .write(async |connection| {
                database::queries::ci_runs::release_lease(
                    connection,
                    worker.id,
                    lease.job.id,
                    lease.lease_id,
                )
                .await
            })
            .await?;
        let database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { job, .. } = released else {
            panic!("expected Requeued, got {released:?}");
        };
        assert_eq!(job.automatic_retries, None);
    }
    let retry = retried(attempt_job(pool, worker.id, infra_failed()?).await?)?;
    assert_eq!(retry.kind, database::types::RetryKind::Automatic);

    let run = read_run(pool, run.run.id).await?;
    let kinds: Vec<_> = earlier(&run).iter().map(|attempt| attempt.1).collect();
    assert_eq!(kinds[..project_max], vec!["given_back"; project_max]);
    assert_eq!(kinds[project_max..], ["automatic"]);
    Ok(())
}

#[tokio::test]
async fn a_rerun_by_hand_is_listed_and_gives_the_job_its_automatic_retries_back()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "worker", vec!["nix".into()], 2).await?;
    let step = ci_step("a", vec![], 1, serde_json::json!({}))?;
    let run = create_run_with_jobs(pool, project.id, 1, vec![step]).await?;
    retried(attempt_job(pool, worker.id, infra_failed()?).await?)?;
    retried(attempt_job(pool, worker.id, infra_failed()?).await?)?;
    final_summary(attempt_job(pool, worker.id, infra_failed()?).await?)?;

    let rerun = pool
        .write(async |connection| {
            database::queries::ci_runs::rerun_job_with_options(
                connection,
                run.jobs[0].id,
                database::queries::ci_runs::RerunJobScope::JobOnly,
            )
            .await
        })
        .await?;
    assert!(matches!(rerun, database::queries::ci_runs::RerunJobOutcome::Requeued { .. }));
    let before = read_run(pool, run.run.id).await?;
    assert_eq!(before.jobs[0].automatic_retries, None);
    let kinds: Vec<_> = earlier(&before).iter().map(|attempt| (attempt.0, attempt.1)).collect();
    assert_eq!(kinds, [(1, "automatic"), (2, "automatic"), (3, "manual")]);

    retried(attempt_job(pool, worker.id, infra_failed()?).await?)?;
    let after = read_run(pool, run.run.id).await?;
    assert_eq!(
        earlier(&after).last().map(|attempt| (attempt.0, attempt.1)),
        Some((4, "automatic"))
    );
    Ok(())
}

#[tokio::test]
async fn the_retries_of_a_step_still_apply_and_are_listed_as_a_setting()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "worker", vec!["nix".into()], 2).await?;
    let spec = serde_json::json!({"retries": 1, "safe_to_retry": true});
    let run =
        create_run_with_jobs(pool, project.id, 1, vec![ci_step("flaky", vec![], 2, spec)?]).await?;
    retried(attempt_job(pool, worker.id, infra_failed()?).await?)?;
    let retry = retried(attempt_job(pool, worker.id, infra_failed()?).await?)?;
    assert_eq!(retry.kind, database::types::RetryKind::Automatic);
    final_summary(attempt_job(pool, worker.id, failed_step()).await?)?;

    let spec = serde_json::json!({"retries": 1, "safe_to_retry": true});
    let own =
        create_run_with_jobs(pool, project.id, 2, vec![ci_step("flaky", vec![], 2, spec)?]).await?;
    let retry = retried(attempt_job(pool, worker.id, failed_step()).await?)?;
    assert_eq!(retry.kind, database::types::RetryKind::Setting);
    assert_eq!(retry.state, database::types::TerminalJobState::Failed);
    setup.advance(std::time::Duration::from_secs(59));
    assert!(next_lease(pool, worker.id).await?.is_none());
    setup.advance(std::time::Duration::from_secs(1));
    retried(attempt_job(pool, worker.id, infra_failed()?).await?)?;
    final_summary(attempt_job(pool, worker.id, failed_step()).await?)?;

    let line = Some("The disk is full.");
    assert_eq!(
        earlier(&read_run(pool, run.run.id).await?),
        [
            (1, "automatic", "infrastructure", line, "worker"),
            (2, "automatic", "infrastructure", line, "worker"),
        ]
    );
    assert_eq!(
        earlier(&read_run(pool, own.run.id).await?),
        [
            (1, "setting", "unknown", None, "worker"),
            (2, "automatic", "infrastructure", line, "worker"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn latest_mutation_jobs_keeps_failed_run_with_tested_mutants_and_skips_zero_tested()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "mutants-worker", vec![], 1).await?;
    let (client, connection) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    client.execute("UPDATE workers SET cap_fuzz = TRUE WHERE id = $1", &[&*worker.id]).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_mins(1))?;
    let run_mutation = |seed: u8,
                        completion: database::queries::ci_runs::JobCompletion,
                        summary_json: serde_json::Value| {
        let pool = pool.clone();
        let project_id = project.id;
        let worker_id = worker.id;
        async move {
            let created = pool
                .write(async |connection| {
                    let run = database::queries::runs::insert_run(
                        connection,
                        &database::queries::runs::NewRun {
                            project_id,
                            trigger_event: database::types::RunTriggerEvent::Schedule,
                            ref_name: "refs/heads/main".parse().unwrap(),
                            head_sha: format!("{seed:040x}").parse().unwrap(),
                            base_sha: None,
                            pr_number: None,
                            actor: "lorenzolfm".parse().unwrap(),
                        },
                    )
                    .await?;
                    let jobs = database::queries::runs::insert_jobs(
                        connection,
                        &[database::queries::runs::NewJob {
                            run_id: run.id,
                            target_id: None,
                            name: "mutation:garimpo-mutants".parse().unwrap(),
                            kind: database::types::JobKind::Mutation,
                            depends_on: Vec::new(),
                            required_arch: database::types::WorkerArch::X86_64,
                            required_labels: Vec::new(),
                            spec_json: serde_json::json!({ "target": "garimpo-mutants" }),
                            max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
                        }],
                    )
                    .await?;
                    Ok::<_, database::Error>(jobs[0].clone())
                })
                .await?;
            let database::queries::ci_runs::LeaseJobOutcome::Leased(leased) = pool
                .write(async |connection| {
                    database::queries::ci_runs::lease_next_job(connection, worker_id, ttl).await
                })
                .await?
            else {
                panic!("expected mutation job to be leased");
            };
            assert_eq!(leased.job.id, created.id);
            let started = pool
                .write(async |connection| {
                    database::queries::ci_runs::renew_lease(
                        connection,
                        worker_id,
                        created.id,
                        leased.lease_id,
                        ttl,
                        true,
                    )
                    .await
                })
                .await?;
            assert!(matches!(
                started,
                database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }
            ));
            let done = pool
                .write(async |connection| {
                    database::queries::ci_runs::complete_job_with_summary(
                        connection,
                        worker_id,
                        created.id,
                        leased.lease_id,
                        &completion,
                        None,
                        Some(&summary_json),
                        None,
                        None,
                    )
                    .await
                })
                .await?;
            assert!(matches!(
                done,
                database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
            ));
            Ok::<_, Box<dyn std::error::Error>>(created)
        }
    };

    let succeeded = run_mutation(
        1,
        database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        serde_json::json!({
            "target": "garimpo-mutants",
            "tested": 10,
            "total": 10,
            "caught": 10,
            "missed": 0,
            "timeout": 0,
            "unviable": 0,
            "report_path": "projects/sample/reports/r1/report.json",
        }),
    )
    .await?;
    let _failed_zero = run_mutation(
        2,
        database::queries::ci_runs::JobCompletion::Failed {
            exit_code: None,
            summary_markdown: Some(
                database::types::SummaryMarkdown::try_from(
                    "The kernel stopped the run: it needed more than its 1536 MiB of memory."
                        .to_owned(),
                )
                .unwrap(),
            ),
        },
        serde_json::json!({
            "target": "garimpo-mutants",
            "tested": 0,
            "total": 874,
            "caught": 0,
            "missed": 0,
            "timeout": 0,
            "unviable": 0,
            "report_path": "projects/sample/reports/r2/report.json",
        }),
    )
    .await?;
    let latest_after_zero = pool
        .read(async |connection| {
            database::queries::runs::latest_mutation_jobs(connection, project.id).await
        })
        .await?;
    assert_eq!(latest_after_zero.len(), 1);
    assert_eq!(latest_after_zero[0].id, succeeded.id);

    for (seed, bad_summary) in [
        (
            10,
            serde_json::json!({
                "target": "garimpo-mutants",
                "tested": 0.0,
                "report_path": "projects/sample/reports/r10/report.json",
            }),
        ),
        (
            11,
            serde_json::json!({
                "target": "garimpo-mutants",
                "tested": -1,
                "report_path": "projects/sample/reports/r11/report.json",
            }),
        ),
        (
            12,
            serde_json::json!({
                "target": "garimpo-mutants",
                "tested": "",
                "report_path": "projects/sample/reports/r12/report.json",
            }),
        ),
        (
            13,
            serde_json::json!({
                "target": "garimpo-mutants",
                "tested": 5,
                "report_path": "",
            }),
        ),
    ] {
        let _bad = run_mutation(
            seed,
            database::queries::ci_runs::JobCompletion::Failed {
                exit_code: None,
                summary_markdown: None,
            },
            bad_summary,
        )
        .await?;
    }
    let latest_after_invalid = pool
        .read(async |connection| {
            database::queries::runs::latest_mutation_jobs(connection, project.id).await
        })
        .await?;
    assert_eq!(latest_after_invalid.len(), 1);
    assert_eq!(latest_after_invalid[0].id, succeeded.id);

    let failed_partial = run_mutation(
        3,
        database::queries::ci_runs::JobCompletion::Failed {
            exit_code: None,
            summary_markdown: Some(
                database::types::SummaryMarkdown::try_from(
                    "The kernel stopped the run: it needed more than its 1536 MiB of memory."
                        .to_owned(),
                )
                .unwrap(),
            ),
        },
        serde_json::json!({
            "target": "garimpo-mutants",
            "tested": 42,
            "total": 874,
            "caught": 0,
            "missed": 42,
            "timeout": 0,
            "unviable": 0,
            "report_path": "projects/sample/reports/r3/report.json",
        }),
    )
    .await?;
    let latest_after_partial = pool
        .read(async |connection| {
            database::queries::runs::latest_mutation_jobs(connection, project.id).await
        })
        .await?;
    assert_eq!(latest_after_partial.len(), 1);
    assert_eq!(latest_after_partial[0].id, failed_partial.id);
    assert_eq!(latest_after_partial[0].state, database::types::JobState::Failed);
    assert_eq!(latest_after_partial[0].summary_json["missed"], 42);

    let followup = run_mutation(
        4,
        database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        serde_json::json!({
            "target": "garimpo-mutants",
            "tested": 50,
            "total": 874,
            "caught": 8,
            "missed": 42,
            "timeout": 0,
            "unviable": 0,
            "report_path": "projects/sample/reports/r4/report.json",
        }),
    )
    .await?;
    let previous = pool
        .read(async |connection| {
            database::queries::runs::previous_mutation_job(connection, project.id, &followup).await
        })
        .await?;
    assert_eq!(previous.map(|job| job.id), Some(failed_partial.id));
    Ok(())
}

#[tokio::test]
async fn release_lease_records_consume_attempt_retries_and_check_contexts_load_them()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "retry-worker", vec!["nix".into()], 8).await?;
    let ttl = database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60))?;

    let run = run_on_ref(
        pool,
        project.id,
        push_trigger(),
        "refs/heads/main",
        10,
        vec![
            nix_build_spec("cached-demote", Some("cached"), Some(false))?,
            ci_step("consume-step", vec![], 1, serde_json::json!({}))?,
        ],
    )
    .await?;
    let run_id = run.run.id;
    let demote_id = run.jobs[0].id;
    let consume_id = run.jobs[1].id;

    let database::queries::ci_runs::LeaseJobOutcome::Leased(demote_lease) = lease_in_lane(
        pool,
        worker.id,
        ttl,
        database::queries::ci_runs::LeaseRequestLane::CachedBuild,
    )
    .await?
    else {
        panic!("expected cached build lease");
    };
    assert_eq!(demote_lease.job.id, demote_id);
    let demoted = pool
        .write(async |connection| {
            database::queries::ci_runs::release_lease_with_mode(
                connection,
                worker.id,
                demote_id,
                demote_lease.lease_id,
                database::queries::ci_runs::ReleaseLeaseMode::DemoteToBuildSlot,
            )
            .await
        })
        .await?;
    let database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { retried, .. } = demoted else {
        panic!("expected Requeued for DemoteToBuildSlot, got {demoted:?}");
    };
    assert!(retried.is_none());

    let demote_ctx = pool
        .read(async |connection| {
            database::queries::ci_runs::get_job_check_context(connection, demote_id).await
        })
        .await?
        .expect("demoted job check context");
    assert_eq!(demote_ctx.earlier_attempts, Vec::new());

    let eval_run = run_on_ref(
        pool,
        project.id,
        push_trigger(),
        "refs/heads/eval-refund",
        10,
        vec![job_spec("nix-eval", database::types::JobKind::NixEval, vec![], 3)?],
    )
    .await?;
    let eval_run_id = eval_run.run.id;
    let eval_id = eval_run.jobs[0].id;
    let eval_lease = lease_and_start_job(pool, worker.id, ttl).await?;
    assert_eq!(eval_lease.job.id, eval_id);
    let refunded = pool
        .write(async |connection| {
            database::queries::ci_runs::release_lease_with_mode(
                connection,
                worker.id,
                eval_id,
                eval_lease.lease_id,
                database::queries::ci_runs::ReleaseLeaseMode::RefundAttempt,
            )
            .await
        })
        .await?;
    let database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { retried, .. } = refunded else {
        panic!("expected Requeued for RefundAttempt, got {refunded:?}");
    };
    assert!(retried.is_none());
    let eval_run_ctx = pool
        .read(async |connection| {
            database::queries::ci_runs::get_run_check_context(connection, eval_run_id).await
        })
        .await?
        .expect("eval run check context");
    assert_eq!(eval_run_ctx.earlier_attempts, database::queries::retries::EarlierAttempts::new());

    let consume_lease = loop {
        let leased = lease_and_start_job(pool, worker.id, ttl).await?;
        if leased.job.id == consume_id {
            break leased;
        }
    };

    let consumed = pool
        .write(async |connection| {
            database::queries::ci_runs::release_lease(
                connection,
                worker.id,
                consume_id,
                consume_lease.lease_id,
            )
            .await
        })
        .await?;
    let database::queries::ci_runs::ReleaseLeaseOutcome::Requeued { job, retried, .. } = consumed
    else {
        panic!("expected Requeued for ConsumeAttempt, got {consumed:?}");
    };
    assert_eq!(*job.attempt, 1);
    let retried = retried.expect("ConsumeAttempt must return RetriedAttempt");
    assert_eq!(retried.job_id, consume_id);
    assert_eq!(retried.run_id, run_id);
    assert_eq!(retried.state, database::types::TerminalJobState::WorkerLost);
    assert_eq!(retried.cause, database::types::FailureCause::Infrastructure);
    assert_eq!(retried.kind, database::types::RetryKind::GivenBack);
    assert_eq!(retried.worker_id, worker.id);

    let job_ctx = pool
        .read(async |connection| {
            database::queries::ci_runs::get_job_check_context(connection, consume_id).await
        })
        .await?
        .expect("consume job check context");
    assert_eq!(job_ctx.earlier_attempts.len(), 1);
    let earlier = &job_ctx.earlier_attempts[0];
    assert_eq!(earlier.job_id, consume_id);
    assert_eq!(*earlier.attempt, 1);
    assert_eq!(earlier.kind, database::types::RetryKind::GivenBack);
    assert_eq!(earlier.cause, database::types::FailureCause::Infrastructure);
    assert_eq!(earlier.worker_name.as_str(), "retry-worker");
    assert_eq!(earlier.line.as_deref(), Some("The worker stopped this step before it ended."));

    let run_ctx = pool
        .read(async |connection| {
            database::queries::ci_runs::get_run_check_context(connection, run_id).await
        })
        .await?
        .expect("run check context");
    assert_eq!(run_ctx.earlier_attempts.get(&consume_id), Some(&job_ctx.earlier_attempts));
    assert!(!run_ctx.earlier_attempts.contains_key(&demote_id));
    Ok(())
}

#[tokio::test]
async fn a_webhook_run_does_not_conflict_with_a_concurrent_worker_update()
-> Result<(), Box<dyn std::error::Error>> {
    let setup = Setup::new().await;
    let pool = &setup.database;
    let project = create_sample_project(pool).await?;
    let (worker, _) = pair_named_worker(pool, "busy-worker", vec!["nix".into()], 2).await?;

    let (mut worker_tx_client, worker_tx_conn) =
        tokio_postgres::connect(setup.test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(worker_tx_conn);

    let worker_tx = worker_tx_client
        .build_transaction()
        .isolation_level(tokio_postgres::IsolationLevel::Serializable)
        .start()
        .await?;
    let queued_jobs: i64 =
        worker_tx.query_one("SELECT count(*) FROM jobs WHERE state = 'queued'", &[]).await?.get(0);
    assert_eq!(queued_jobs, 0);
    worker_tx
        .execute(
            "UPDATE workers SET disk_free_mib = disk_free_mib + 1 WHERE id = $1",
            &[&*worker.id],
        )
        .await?;

    let input = database::queries::ci_runs::CreateRunInput {
        project_id: project.id,
        trigger: push_trigger(),
        ref_name: database::types::GitRefName::try_from("refs/heads/main")?,
        head_sha: database::types::Commit::try_from("a".repeat(40))?,
        actor: database::types::GithubActor::try_from("lorenzolfm")?,
        jobs: vec![job_spec("nix-eval", database::types::JobKind::NixEval, vec![], 1)?],
    };
    let created = pool
        .write(async |connection| {
            database::queries::ci_runs::create_webhook_run(connection, &input).await
        })
        .await?;
    let database::queries::ci_runs::CreateWebhookRunOutcome::Created(created) = created else {
        return Err(format!("expected Created, got {created:?}").into());
    };
    assert_eq!(created.run.project_id, project.id);
    assert_eq!(created.jobs.len(), 1);

    worker_tx.commit().await?;
    Ok(())
}
