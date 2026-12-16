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
        trust_policy: database::types::ci::TrustPolicy::trusted_only(
            database::types::ci::TrustedAuthors::parse(vec!["lorenzolfm".to_owned()]).unwrap(),
        ),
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

fn metric_attrs<'a>(
    attributes: impl Iterator<Item = &'a opentelemetry::KeyValue>,
) -> std::collections::BTreeMap<String, String> {
    attributes.map(|kv| (kv.key.as_str().to_owned(), kv.value.as_str().into_owned())).collect()
}

fn attr_set(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    pairs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect()
}

fn counter_points(
    exported: &opentelemetry_sdk::metrics::data::ResourceMetrics,
    name: &str,
) -> std::collections::BTreeMap<std::collections::BTreeMap<String, String>, u64> {
    exported
        .scope_metrics()
        .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
        .filter(|metric| metric.name() == name)
        .flat_map(|metric| {
            let opentelemetry_sdk::metrics::data::AggregatedMetrics::U64(
                opentelemetry_sdk::metrics::data::MetricData::Sum(sum),
            ) = metric.data()
            else {
                panic!("{name} must be a u64 counter");
            };
            sum.data_points()
                .map(|point| (metric_attrs(point.attributes()), point.value()))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn histogram_points(
    exported: &opentelemetry_sdk::metrics::data::ResourceMetrics,
    name: &str,
) -> std::collections::BTreeMap<std::collections::BTreeMap<String, String>, (u64, f64, Vec<f64>)> {
    exported
        .scope_metrics()
        .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
        .filter(|metric| metric.name() == name)
        .flat_map(|metric| {
            let opentelemetry_sdk::metrics::data::AggregatedMetrics::F64(
                opentelemetry_sdk::metrics::data::MetricData::Histogram(histogram),
            ) = metric.data()
            else {
                panic!("{name} must be an f64 histogram");
            };
            histogram
                .data_points()
                .map(|point| {
                    (
                        metric_attrs(point.attributes()),
                        (point.count(), point.sum(), point.bounds().collect()),
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

#[tokio::test]
async fn batch_e2e_sees_worker_cache_hit_and_phase_timing_metrics_and_handles_old_worker() {
    let exporter = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(exporter.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());

    let test_database = database::testing::test_database().await;
    let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
    let pool =
        database::testing::pool(test_database.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
            .unwrap();
    let cipher = std::sync::Arc::new(seal::testing::cipher());

    let database::queries::ci_projects::UpsertProjectOutcome::Upserted(project) =
        features::ci_projects::upsert_project(
            &pool,
            &database::queries::ci_projects::UpsertProjectInput {
                slug: database::types::ci::CiSlug::parse("elo").unwrap(),
                github_owner: database::types::ci::GithubLogin::parse("lorenzolfm").unwrap(),
                github_repo: database::types::ci::GithubRepoName::parse("elo").unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(9107).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(42).unwrap(),
                default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
                visibility: database::types::ci::ProjectVisibility::Private,
                mode: database::types::ProjectMode::Gate,
                trust_policy: database::types::ci::TrustPolicy::TrustedAuthorsOnly {
                    authors: database::types::ci::TrustedAuthors::parse(vec![
                        "lorenzolfm".to_owned(),
                    ])
                    .unwrap(),
                    allow_forks: false,
                },
                default_labels: database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
                config_override_toml: None,
                cache_name: None,
                enabled: true,
            },
        )
        .await
        .unwrap()
    else {
        panic!("project upsert must succeed");
    };

    let pair_worker = |name: &'static str| {
        let pool = pool.clone();
        async move {
            let issued = features::ci_workers::create_pairing_token(
                &pool,
                &database::types::ci::Labels::empty(),
                None,
                database::queries::ci_workers::PairingTokenTtl::try_new(
                    std::time::Duration::from_secs(600),
                )
                .unwrap(),
            )
            .await
            .unwrap();
            let features::ci_workers::PairOutcome::Paired { worker, .. } =
                features::ci_workers::pair_worker(
                    &pool,
                    issued.token.as_str(),
                    database::types::ci::WorkerName::parse(name).unwrap(),
                    database::types::ci::WorkerTarget::X86_64Linux,
                    database::queries::ci_workers::WorkerHardware {
                        cpu_cores: database::types::PositiveInteger::try_from(8).unwrap(),
                        memory_mib: database::types::PositiveInteger::try_from(16_384).unwrap(),
                        disk_free_mib: database::types::NonNegativeBigint::try_from(50_000)
                            .unwrap(),
                    },
                    database::types::ci::WorkerCapabilities::new(
                        database::types::ci::NixCapability::Available { eval_jobs: true },
                        false,
                        false,
                        true,
                    ),
                    database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
                    database::types::ci::MaxConcurrency::try_new(2).unwrap(),
                    true,
                )
                .await
                .unwrap()
            else {
                panic!("worker pairing must succeed");
            };
            worker
        }
    };
    let modern_worker = pair_worker("desktop-1").await;
    let old_worker = pair_worker("old-macbook").await;

    let make_job = |name: &str| {
        let job_name = database::types::ci::JobName::parse(name).unwrap();
        database::queries::ci_runs::NewJobSpec {
            name: job_name.clone(),
            kind: database::types::ci::JobKind::Step,
            depends_on: database::types::ci::JobDependencies::parse(Vec::new(), &job_name).unwrap(),
            required_arch: database::types::ci::WorkerArch::X86_64,
            required_labels: database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
            spec_json: database::types::ci::JobSpecJson::parse_str("{}").unwrap(),
            max_attempts: database::types::ci::MaxAttempts::try_new(1).unwrap(),
        }
    };
    let database::queries::ci_runs::CreateRunOutcome::Created(_) = features::ci_runs::trigger_run(
        &pool,
        &database::queries::ci_runs::CreateRunInput {
            project_id: project.id,
            trigger: database::queries::ci_runs::RunTrigger::Manual { base_sha: None },
            ref_name: database::types::ci::GitRefName::parse("refs/heads/main").unwrap(),
            head_sha: database::types::ci::GitCommit::parse(
                "0123456789abcdef0123456789abcdef01234567",
            )
            .unwrap(),
            actor: database::types::ci::GithubActor::parse("lorenzolfm").unwrap(),
            jobs: vec![make_job("nix-check"), make_job("legacy-check")],
        },
    )
    .await
    .unwrap() else {
        panic!("run creation must succeed");
    };

    let ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60)).unwrap();
    let features::ci_runs::LeaseAssignmentOutcome::Assigned { leased: modern_lease, .. } =
        features::ci_runs::lease_job(&pool, std::sync::Arc::clone(&cipher), modern_worker.id, ttl)
            .await
            .unwrap()
    else {
        panic!("modern worker must lease first job");
    };
    let renewed = features::ci_runs::renew_lease(
        &pool,
        modern_worker.id,
        modern_lease.job.id,
        modern_lease.lease_id,
        ttl,
        true,
    )
    .await
    .unwrap();
    assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));

    let stats = features::metrics::WorkerJobStats {
        nix_builds: Some(features::metrics::NixBuildCounts::try_new(2, 5).unwrap()),
        eval_cache_status: Some(
            features::metrics::EvalCacheStatusCounts::try_new(1, 4, 2, 1).unwrap(),
        ),
        checkout_duration: Some(
            features::metrics::PhaseDuration::try_new(std::time::Duration::from_millis(1_250))
                .unwrap(),
        ),
        eval_duration: Some(
            features::metrics::PhaseDuration::try_new(std::time::Duration::from_millis(3_500))
                .unwrap(),
        ),
        build_duration: Some(
            features::metrics::PhaseDuration::try_new(std::time::Duration::from_secs(42)).unwrap(),
        ),
        upload_duration: Some(
            features::metrics::PhaseDuration::try_new(std::time::Duration::from_millis(2_750))
                .unwrap(),
        ),
        log_bytes_lost: Some(features::metrics::LogBytesLost::try_new(1_024).unwrap()),
    };
    let completed = features::ci_runs::complete_job(
        &pool,
        modern_worker.id,
        modern_lease.job.id,
        modern_lease.lease_id,
        &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        Some(&stats),
        None,
    )
    .await
    .unwrap();
    assert!(matches!(completed, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));

    let stale = features::ci_runs::complete_job(
        &pool,
        modern_worker.id,
        modern_lease.job.id,
        modern_lease.lease_id,
        &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        Some(&stats),
        None,
    )
    .await
    .unwrap();
    assert!(matches!(stale, database::queries::ci_runs::CompleteJobOutcome::StaleLease));

    let features::ci_runs::LeaseAssignmentOutcome::Assigned { leased: old_lease, .. } =
        features::ci_runs::lease_job(&pool, cipher, old_worker.id, ttl).await.unwrap()
    else {
        panic!("old worker must lease second job");
    };
    let renewed_old = features::ci_runs::renew_lease(
        &pool,
        old_worker.id,
        old_lease.job.id,
        old_lease.lease_id,
        ttl,
        true,
    )
    .await
    .unwrap();
    assert!(matches!(renewed_old, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
    let completed_old = features::ci_runs::complete_job(
        &pool,
        old_worker.id,
        old_lease.job.id,
        old_lease.lease_id,
        &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        None,
        None,
    )
    .await
    .unwrap();
    assert!(matches!(
        completed_old,
        database::queries::ci_runs::CompleteJobOutcome::Completed { .. }
    ));

    meters.force_flush().unwrap();
    let snapshot = exporter.get_finished_metrics().unwrap().pop().unwrap();

    let nix_builds = counter_points(&snapshot, features::metrics::WORKER_NIX_BUILDS);
    assert_eq!(
        nix_builds,
        std::collections::BTreeMap::from([
            (
                attr_set(&[
                    (features::metrics::ATTR_WORKER_NAME, "desktop-1"),
                    (features::metrics::ATTR_PROJECT_SLUG, "elo"),
                    (features::metrics::ATTR_NIX_BUILD_RESULT, "built"),
                ]),
                2,
            ),
            (
                attr_set(&[
                    (features::metrics::ATTR_WORKER_NAME, "desktop-1"),
                    (features::metrics::ATTR_PROJECT_SLUG, "elo"),
                    (features::metrics::ATTR_NIX_BUILD_RESULT, "cached"),
                ]),
                5,
            ),
        ])
    );

    let eval_cache = counter_points(&snapshot, features::metrics::WORKER_EVAL_CACHE);
    assert_eq!(
        eval_cache,
        std::collections::BTreeMap::from([
            (
                attr_set(&[
                    (features::metrics::ATTR_WORKER_NAME, "desktop-1"),
                    (features::metrics::ATTR_PROJECT_SLUG, "elo"),
                    (features::metrics::ATTR_EVAL_CACHE_STATUS, "local"),
                ]),
                1,
            ),
            (
                attr_set(&[
                    (features::metrics::ATTR_WORKER_NAME, "desktop-1"),
                    (features::metrics::ATTR_PROJECT_SLUG, "elo"),
                    (features::metrics::ATTR_EVAL_CACHE_STATUS, "cached"),
                ]),
                4,
            ),
            (
                attr_set(&[
                    (features::metrics::ATTR_WORKER_NAME, "desktop-1"),
                    (features::metrics::ATTR_PROJECT_SLUG, "elo"),
                    (features::metrics::ATTR_EVAL_CACHE_STATUS, "not_built"),
                ]),
                2,
            ),
            (
                attr_set(&[
                    (features::metrics::ATTR_WORKER_NAME, "desktop-1"),
                    (features::metrics::ATTR_PROJECT_SLUG, "elo"),
                    (features::metrics::ATTR_EVAL_CACHE_STATUS, "unknown"),
                ]),
                1,
            ),
        ])
    );

    let phases = histogram_points(&snapshot, features::metrics::WORKER_PHASE_DURATION);
    assert_eq!(phases.len(), 4);
    for (phase, expected_secs) in
        [("checkout", 1.25), ("eval", 3.5), ("build", 42.0), ("upload", 2.75)]
    {
        let key = attr_set(&[
            (features::metrics::ATTR_WORKER_NAME, "desktop-1"),
            (features::metrics::ATTR_PROJECT_SLUG, "elo"),
            (features::metrics::ATTR_WORKER_PHASE, phase),
        ]);
        let (count, sum, bounds) = phases.get(&key).unwrap();
        assert_eq!(*count, 1, "{phase}");
        assert!((*sum - expected_secs).abs() < 1e-6, "{phase}: {sum} != {expected_secs}");
        assert_eq!(bounds.as_slice(), features::metrics::WORKER_PHASE_DURATION_BUCKETS);
    }

    let bytes_lost = counter_points(&snapshot, features::metrics::WORKER_LOG_BYTES_LOST);
    assert_eq!(
        bytes_lost,
        std::collections::BTreeMap::from([(
            attr_set(&[
                (features::metrics::ATTR_WORKER_NAME, "desktop-1"),
                (features::metrics::ATTR_PROJECT_SLUG, "elo"),
            ]),
            1_024,
        )])
    );
}
