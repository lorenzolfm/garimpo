const ELO_CONFIG: &str = include_str!("../examples/elo-garimpo.toml");

#[tokio::test]
async fn server_syncs_elo_config_triggers_fuzz_run_records_artifacts_and_preserves_corpus() {
    let test_database = database::testing::test_database().await;
    let options = database_runtime::PoolOptions::new(
        "batch-e2e",
        std::num::NonZeroU16::new(4).unwrap(),
        database::WaitTimeout::new(std::time::Duration::from_secs(5)).unwrap(),
    );
    let (db, close_pool) = database_runtime::Database::build(test_database.database_url(), options);
    let pool = db.pool();

    let upsert = database::queries::projects::UpsertProject {
        slug: "elo".parse().unwrap(),
        github_owner: "lorenzolfm".parse().unwrap(),
        github_repo: "elo".parse().unwrap(),
        github_repo_id: database::types::PositiveBigint::try_from(9001).unwrap(),
        installation_id: database::types::PositiveBigint::try_from(42).unwrap(),
        default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
        visibility: database::types::ProjectVisibility::Private,
        trusted_authors_only: true,
        trusted_authors: vec!["lorenzolfm".to_owned()],
        allow_forks: false,
        default_labels: vec!["homelab".to_owned()],
        config_override_toml: None,
        enabled: true,
    };
    let outcome =
        database::within(database::Budget::of(1), features::projects::upsert(&pool, upsert))
            .await
            .unwrap();
    let features::projects::UpsertProjectOutcome::Upserted(project) = outcome else {
        panic!("expected project to upsert, got {outcome:?}");
    };
    assert_eq!(&*project.slug, "elo");

    let synced = database::within(
        database::Budget::of(1),
        features::projects::sync_config(&pool, project.slug.clone(), ELO_CONFIG),
    )
    .await
    .unwrap();
    let features::projects::SyncProjectConfigOutcome::Synced { project: synced_project, targets } =
        synced
    else {
        panic!("expected elo config to sync, got {synced:?}");
    };
    assert!(synced_project.synced_config_toml.is_some());
    assert_eq!(targets.len(), 8);
    let fuzz_target =
        targets.iter().find(|target| target.kind == database::types::JobKind::Fuzz).unwrap();

    let trigger_req = features::runs::TriggerRunRequest {
        project_public_id: synced_project.public_id,
        trigger_event: database::types::RunTriggerEvent::Schedule,
        ref_name: "refs/heads/main".parse().unwrap(),
        head_sha: "0123456789abcdef0123456789abcdef01234567".parse().unwrap(),
        base_sha: None,
        pr_number: None,
        actor: "lorenzolfm".parse().unwrap(),
        jobs: vec![features::runs::TriggerJobSpec {
            name: format!("fuzz:{}", &*fuzz_target.name).parse().unwrap(),
            kind: database::types::JobKind::Fuzz,
            target_public_id: Some(fuzz_target.public_id),
            depends_on: Vec::new(),
            required_arch: database::types::WorkerArch::X86_64,
            required_labels: vec!["homelab".to_owned()],
            spec_json: serde_json::json!({ "target": &*fuzz_target.name }),
            max_attempts: database::types::PositiveSmallint::try_from(1).unwrap(),
        }],
    };
    let created =
        database::within(database::Budget::of(1), features::runs::trigger_run(&pool, trigger_req))
            .await
            .unwrap();
    let features::runs::TriggerRunOutcome::Created { run, jobs, .. } = created else {
        panic!("expected Created run outcome, got {created:?}");
    };
    assert_eq!(jobs.len(), 1);
    let job = &jobs[0];

    let corpus_artifact = database::within(
        database::Budget::of(1),
        features::runs::record_artifact(
            &pool,
            database::queries::runs::NewJobArtifact {
                job_id: job.id,
                kind: database::types::ArtifactKind::CorpusSummary,
                relative_path: "projects/elo/corpus/machines/summary.json".parse().unwrap(),
                size_bytes: database::types::NonNegativeBigint::try_from(1024).unwrap(),
                sha256: database::types::Sha256Digest::from([0x11; 32]),
                metadata_json: serde_json::json!({ "files": 42 }),
            },
        ),
    )
    .await
    .unwrap();
    let crash_artifact = database::within(
        database::Budget::of(1),
        features::runs::record_artifact(
            &pool,
            database::queries::runs::NewJobArtifact {
                job_id: job.id,
                kind: database::types::ArtifactKind::Crash,
                relative_path: "projects/elo/crashes/machines-deadbeef-panic-aa".parse().unwrap(),
                size_bytes: database::types::NonNegativeBigint::try_from(64).unwrap(),
                sha256: database::types::Sha256Digest::from([0x22; 32]),
                metadata_json: serde_json::json!({ "kind": "panic" }),
            },
        ),
    )
    .await
    .unwrap();
    assert_eq!(corpus_artifact.kind, database::types::ArtifactKind::CorpusSummary);
    assert!(crash_artifact.acknowledged_at.is_none());

    let retention = database::within(
        database::Budget::of(1),
        features::batch::prune_expired_artifacts(
            &pool,
            artifacts::retention::RetentionPolicy::default(),
        ),
    )
    .await
    .unwrap();
    assert_eq!(retention.pruned_count, 0);
    assert_eq!(retention.kept_bytes, 1088);

    let acked = database::within(
        database::Budget::of(1),
        features::runs::acknowledge_crash(&pool, crash_artifact.public_id),
    )
    .await
    .unwrap();
    let features::runs::AcknowledgeCrashOutcome::Acknowledged { job_public_id, .. } = acked else {
        panic!("expected Acknowledged outcome, got {acked:?}");
    };
    assert_eq!(job_public_id, job.public_id);

    let toggled = database::within(
        database::Budget::of(1),
        features::projects::set_target_enabled(&pool, fuzz_target.public_id, false),
    )
    .await
    .unwrap();
    let features::projects::SetTargetEnabledOutcome::Updated { project_public_id, target } =
        toggled
    else {
        panic!("expected Updated target outcome, got {toggled:?}");
    };
    assert_eq!(project_public_id, synced_project.public_id);
    assert!(!target.enabled);

    let tick =
        database::within(database::Budget::of(1), features::batch::tick_batch_scheduler(&pool))
            .await
            .unwrap();
    assert_eq!(tick.moved_to_stopping, 0);
    assert_eq!(tick.preempted, 0);

    let listed = database::within(
        database::Budget::of(1),
        features::runs::list_artifacts(&pool, run.public_id, None, false),
    )
    .await
    .unwrap();
    let features::runs::ListArtifactsOutcome::Listed { artifacts, .. } = listed else {
        panic!("expected listed artifacts");
    };
    assert_eq!(artifacts.len(), 2);

    close_pool.close();
}
