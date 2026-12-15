const CONNECTION_WAIT_MAX: database::WaitTimeout =
    database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();

fn database_at(
    url: &str,
    now_ref: std::sync::Arc<std::sync::Mutex<time::OffsetDateTime>>,
) -> (database_runtime::Database, database_runtime::Closer) {
    let clock = std::sync::Arc::new(move || *now_ref.lock().unwrap());
    let connections = std::num::NonZeroU16::new(4).unwrap();
    let parsed: database_runtime::Url = url.parse().unwrap();
    database_runtime::Database::build_with_clock(
        &parsed,
        database_runtime::PoolOptions::new("insights-test", connections, CONNECTION_WAIT_MAX),
        clock,
        database::Budgeting::Required,
    )
}

fn fixed_sha(seed: u32) -> database::types::ci::GitCommit {
    database::types::ci::GitCommit::parse(format!("{seed:040x}")).unwrap()
}

struct FakeIssueFetcher {
    states: std::collections::BTreeMap<i32, features::insights::IssueState>,
}

impl features::insights::IssueStatusFetcher for FakeIssueFetcher {
    fn fetch_issue_state<'a>(
        &'a self,
        _owner: &'a database::types::ci::GithubLogin,
        _repo: &'a database::types::ci::GithubRepoName,
        _installation_id: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
    ) -> std::pin::Pin<
        Box<
            dyn Future<
                    Output = Result<
                        features::insights::IssueState,
                        features::insights::IssueFetchError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        let result = self
            .states
            .get(&*issue_number)
            .copied()
            .ok_or_else(|| features::insights::IssueFetchError::new("issue not found"));
        Box::pin(async move { result })
    }
}

async fn seed_project_and_worker(
    pool: &database::Pool,
) -> (database::types::ProjectId, database::types::WorkerId) {
    let project = database::within(
        database::Budget::of(1),
        features::ci_projects::upsert_project(
            pool,
            &database::queries::ci_projects::UpsertProjectInput {
                slug: database::types::ci::CiSlug::parse("garimpo".to_owned()).unwrap(),
                github_owner: database::types::ci::GithubLogin::parse("lorenzolfm".to_owned())
                    .unwrap(),
                github_repo: database::types::ci::GithubRepoName::parse("garimpo".to_owned())
                    .unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(42_001).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(7_001).unwrap(),
                default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
                visibility: database::types::ci::ProjectVisibility::Public,
                mode: database::types::ProjectMode::Gate,
                trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
                default_labels: database::types::ci::Labels::empty(),
                config_override_toml: None,
                cache_name: None,
                enabled: true,
            },
        ),
    )
    .await
    .unwrap();
    let project_id = match project {
        database::queries::ci_projects::UpsertProjectOutcome::Upserted(p) => p.id,
        other => panic!("expected upserted project, got {other:?}"),
    };

    let worker_name = database::types::ci::WorkerName::parse("homelab-2".to_owned()).unwrap();
    let ttl =
        database::queries::ci_workers::PairingTokenTtl::try_new(std::time::Duration::from_mins(15))
            .unwrap();
    let issued = database::within(
        database::Budget::of(1),
        features::ci_workers::create_pairing_token(
            pool,
            &database::types::ci::Labels::empty(),
            Some(worker_name.clone()),
            ttl,
        ),
    )
    .await
    .unwrap();
    let paired = database::within(
        database::Budget::of(1),
        features::ci_workers::pair_worker(
            pool,
            &issued.token,
            worker_name,
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(16).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(32_768).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(102_400).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Available { eval_jobs: true },
                true,
                false,
                true,
            ),
            database::types::ci::Labels::empty(),
            database::types::ci::MaxConcurrency::try_new(4).unwrap(),
            true,
        ),
    )
    .await
    .unwrap();
    let worker_id = match paired {
        features::ci_workers::PairOutcome::Paired { worker, .. } => worker.id,
        _ => panic!("expected paired worker"),
    };
    (project_id, worker_id)
}

#[tokio::test]
async fn performance_signals_for_garimpo_on_homelab_2() {
    let test_db = database::testing::test_database().await;
    let base_now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(base_now - time::Duration::days(10)));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();

    let (project_id, worker_id) = seed_project_and_worker(&pool).await;
    *clock.lock().unwrap() = base_now;

    let check_main = database::types::ci::JobName::parse("nix-flake-check".to_owned()).unwrap();
    let check_clippy = database::types::ci::JobName::parse("clippy".to_owned()).unwrap();

    let day1 = base_now - time::Duration::days(2);
    let day2 = base_now - time::Duration::days(1);
    let flaky_sha = fixed_sha(100);

    let seeds = vec![
        database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: fixed_sha(1),
            check_name: check_main.clone(),
            job_state: database::types::JobState::Succeeded,
            exit_code: Some(0),
            summary_markdown: None,
            created_at: day1,
            started_at: day1 + time::Duration::seconds(5),
            finished_at: day1 + time::Duration::seconds(125),
        },
        database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: fixed_sha(2),
            check_name: check_main.clone(),
            job_state: database::types::JobState::Succeeded,
            exit_code: Some(0),
            summary_markdown: None,
            created_at: day1 + time::Duration::hours(1),
            started_at: day1 + time::Duration::hours(1) + time::Duration::seconds(15),
            finished_at: day1 + time::Duration::hours(1) + time::Duration::seconds(255),
        },
        database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: fixed_sha(3),
            check_name: check_main.clone(),
            job_state: database::types::JobState::WorkerLost,
            exit_code: None,
            summary_markdown: None,
            created_at: day1 + time::Duration::hours(2),
            started_at: day1 + time::Duration::hours(2) + time::Duration::seconds(4),
            finished_at: day1 + time::Duration::hours(2) + time::Duration::seconds(34),
        },
        database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: fixed_sha(4),
            check_name: check_main.clone(),
            job_state: database::types::JobState::Failed,
            exit_code: Some(1),
            summary_markdown: Some(
                database::types::ci::SummaryMarkdown::parse(
                    "Attic push failed: HTTP 503 Service Unavailable".to_owned(),
                )
                .unwrap(),
            ),
            created_at: day2,
            started_at: day2 + time::Duration::seconds(8),
            finished_at: day2 + time::Duration::seconds(68),
        },
        database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: flaky_sha.clone(),
            check_name: check_clippy.clone(),
            job_state: database::types::JobState::Failed,
            exit_code: Some(101),
            summary_markdown: Some(
                database::types::ci::SummaryMarkdown::parse(
                    "test timing_sensitive ... FAILED".to_owned(),
                )
                .unwrap(),
            ),
            created_at: day2 + time::Duration::hours(1),
            started_at: day2 + time::Duration::hours(1) + time::Duration::seconds(2),
            finished_at: day2 + time::Duration::hours(1) + time::Duration::seconds(42),
        },
        database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: flaky_sha,
            check_name: check_clippy.clone(),
            job_state: database::types::JobState::Succeeded,
            exit_code: Some(0),
            summary_markdown: None,
            created_at: day2 + time::Duration::hours(2),
            started_at: day2 + time::Duration::hours(2) + time::Duration::seconds(3),
            finished_at: day2 + time::Duration::hours(2) + time::Duration::seconds(43),
        },
    ];

    database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            for seed in &seeds {
                let _ =
                    database::queries::performance::seed_completed_run(connection, seed).await?;
            }
            Ok(())
        }),
    )
    .await
    .unwrap();

    let perf = database::within(
        database::Budget::of(1),
        features::performance::get_project_performance(
            &pool,
            project_id,
            features::performance::PerformanceWindowDays::try_new(7).unwrap(),
        ),
    )
    .await
    .unwrap();
    let features::performance::GetProjectPerformanceOutcome::Found(perf) = perf else {
        panic!("expected project performance");
    };

    assert_eq!(perf.project.slug.as_str(), "garimpo");
    assert_eq!(perf.summary.total_runs, 6);
    assert!(perf.summary.run_p50_seconds.unwrap() > 0.0);
    assert!(perf.summary.run_p95_seconds.unwrap() >= perf.summary.run_p50_seconds.unwrap());
    assert!(perf.summary.queue_wait_p50_seconds.unwrap() > 0.0);
    assert_eq!(perf.summary.infra_failures, 2);
    assert_eq!(perf.summary.code_failures, 1);
    assert_eq!(perf.summary.total_terminal_jobs, 6);
    assert_eq!(perf.summary.flaky_pairs, 1);
    assert_eq!(perf.summary.evaluated_pairs, 5);

    assert_eq!(perf.check_duration_series.len(), 2);
    assert_eq!(perf.check_duration_series[0].check_name, "nix-flake-check");
    assert_eq!(perf.check_duration_series[0].infra_failures, 2);
    assert_eq!(perf.check_duration_series[0].code_failures, 0);
    assert_eq!(perf.check_duration_series[1].check_name, "clippy");
    assert_eq!(perf.check_duration_series[1].flaky_commits, 1);

    assert_eq!(perf.worker_utilisation.len(), 1);
    assert_eq!(perf.worker_utilisation[0].worker_name, "homelab-2");
    assert!(perf.worker_utilisation[0].total_busy_seconds > 400.0);
    assert!(perf.worker_utilisation[0].overall_utilisation > 0.0);
    assert!(perf.worker_utilisation[0].overall_utilisation <= 1.0);

    close.close();
}

#[tokio::test]
async fn hand_made_insights_reach_improved_no_change_worse_and_weekly_regression() {
    let test_db = database::testing::test_database().await;
    let t_setup = time::OffsetDateTime::from_unix_timestamp(1_795_000_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(t_setup));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();

    let (project_id, worker_id) = seed_project_and_worker(&pool).await;
    let project_slug = database::types::ci::CiSlug::parse("garimpo".to_owned()).unwrap();

    let check_improve = database::types::ci::JobName::parse("check-improve".to_owned()).unwrap();
    let check_steady = database::types::ci::JobName::parse("check-steady".to_owned()).unwrap();
    let check_slower = database::types::ci::JobName::parse("check-slower".to_owned()).unwrap();

    let t_baseline_end = t_setup + time::Duration::days(10);
    let mut baseline_seeds = Vec::new();
    for i in 0_u32..6 {
        let at = t_setup + time::Duration::days(i64::from(i) + 1);
        for (check, offset) in [(&check_improve, 0_u32), (&check_steady, 1), (&check_slower, 2)] {
            baseline_seeds.push(database::queries::performance::SeedCompletedRun {
                project_id,
                worker_id,
                head_sha: fixed_sha(1000 + i * 10 + offset),
                check_name: check.clone(),
                job_state: database::types::JobState::Succeeded,
                exit_code: Some(0),
                summary_markdown: None,
                created_at: at + time::Duration::minutes(i64::from(offset) * 10),
                started_at: at + time::Duration::minutes(i64::from(offset) * 10),
                finished_at: at
                    + time::Duration::minutes(i64::from(offset) * 10)
                    + time::Duration::seconds(200),
            });
        }
    }
    database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            for seed in &baseline_seeds {
                let _ =
                    database::queries::performance::seed_completed_run(connection, seed).await?;
            }
            Ok(())
        }),
    )
    .await
    .unwrap();

    *clock.lock().unwrap() = t_baseline_end;

    let make_input = |check: &database::types::ci::JobName, issue: i32, title: &str| {
        features::insights::CreateInsightInput {
            project_slug: project_slug.clone(),
            target: database::types::insights::InsightTarget::try_new(
                database::types::insights::InsightMetric::JobDurationP95,
                database::types::insights::InsightScope::Check(check.clone()),
            )
            .unwrap(),
            title: database::types::insights::InsightTitle::parse(title.to_owned()).unwrap(),
            action: database::types::insights::InsightAction::parse("Optimize check".to_owned())
                .unwrap(),
            github_issue_number: Some(database::types::PositiveInteger::try_from(issue).unwrap()),
            baseline_days: features::insights::BaselineDays::DEFAULT,
            threshold_ratio: database::types::insights::ThresholdRatio::try_new(0.10).unwrap(),
            reflect_window_days: database::types::insights::ReflectWindowDays::try_new(7).unwrap(),
            reflect_min_runs: database::types::insights::ReflectMinRuns::try_new(50).unwrap(),
        }
    };

    let insight_improve = match database::within(
        database::Budget::of(1),
        features::insights::create_insight_for_project(
            &pool,
            &make_input(&check_improve, 101, "Speed up check-improve"),
        ),
    )
    .await
    .unwrap()
    {
        features::insights::CreateInsightOutcome::Created(i) => i,
        features::insights::CreateInsightOutcome::ProjectNotFound => panic!("project exists"),
    };
    let insight_steady = match database::within(
        database::Budget::of(1),
        features::insights::create_insight_for_project(
            &pool,
            &make_input(&check_steady, 102, "Tune check-steady"),
        ),
    )
    .await
    .unwrap()
    {
        features::insights::CreateInsightOutcome::Created(i) => i,
        features::insights::CreateInsightOutcome::ProjectNotFound => panic!("project exists"),
    };
    let insight_slower = match database::within(
        database::Budget::of(1),
        features::insights::create_insight_for_project(
            &pool,
            &make_input(&check_slower, 103, "Change check-slower"),
        ),
    )
    .await
    .unwrap()
    {
        features::insights::CreateInsightOutcome::Created(i) => i,
        features::insights::CreateInsightOutcome::ProjectNotFound => panic!("project exists"),
    };

    assert!((insight_improve.baseline_value.get() - 200.0).abs() < 1e-6);
    assert_eq!(insight_improve.lifecycle.state(), database::types::insights::InsightState::Open);

    let issue_closed_at = t_baseline_end + time::Duration::hours(1);
    let mut issue_states = std::collections::BTreeMap::new();
    for num in [101, 102, 103] {
        issue_states
            .insert(num, features::insights::IssueState::Closed { closed_at: issue_closed_at });
    }
    let fetcher = FakeIssueFetcher { states: issue_states };

    *clock.lock().unwrap() = issue_closed_at + time::Duration::days(8);
    let first_reflect = database::within(
        database::Budget::of(3),
        features::insights::reflect_once(&pool, Some(&fetcher)),
    )
    .await
    .unwrap();
    assert_eq!(first_reflect.started_tracking, 3);
    assert_eq!(first_reflect.evaluated, 0);

    let mut post_seeds = Vec::new();
    for i in 0_u32..18 {
        let at = issue_closed_at + time::Duration::hours(i64::from(i) * 8 + 1);
        for (offset, check, dur) in
            [(0_u32, &check_improve, 100_i64), (1, &check_steady, 195), (2, &check_slower, 260)]
        {
            post_seeds.push(database::queries::performance::SeedCompletedRun {
                project_id,
                worker_id,
                head_sha: fixed_sha(2000 + i * 10 + offset),
                check_name: check.clone(),
                job_state: database::types::JobState::Succeeded,
                exit_code: Some(0),
                summary_markdown: None,
                created_at: at + time::Duration::minutes(i64::from(offset)),
                started_at: at + time::Duration::minutes(i64::from(offset)),
                finished_at: at
                    + time::Duration::minutes(i64::from(offset))
                    + time::Duration::seconds(dur),
            });
        }
    }
    database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            for seed in &post_seeds {
                let _ =
                    database::queries::performance::seed_completed_run(connection, seed).await?;
            }
            Ok(())
        }),
    )
    .await
    .unwrap();

    let second_reflect = database::within(
        database::Budget::of(3),
        features::insights::reflect_once(&pool, Some(&fetcher)),
    )
    .await
    .unwrap();
    assert_eq!(second_reflect.evaluated, 3);
    assert_eq!(second_reflect.rechecked, 0);

    let perf = match database::within(
        database::Budget::of(1),
        features::performance::get_project_performance(
            &pool,
            project_id,
            features::performance::PerformanceWindowDays::DEFAULT,
        ),
    )
    .await
    .unwrap()
    {
        features::performance::GetProjectPerformanceOutcome::Found(perf) => perf,
        features::performance::GetProjectPerformanceOutcome::ProjectNotFound => panic!("exists"),
    };
    let by_id =
        |id: database::types::InsightId| perf.insights.iter().find(|i| i.id == id).unwrap().clone();

    let imp = by_id(insight_improve.id);
    assert_eq!(imp.lifecycle.state(), database::types::insights::InsightState::Improved);
    assert!((imp.baseline_value.get() - 200.0).abs() < 1e-6);
    assert!((imp.lifecycle.evaluation().unwrap().result_value().get() - 100.0).abs() < 1e-6);

    let steady = by_id(insight_steady.id);
    assert_eq!(steady.lifecycle.state(), database::types::insights::InsightState::NoChange);
    assert!((steady.lifecycle.evaluation().unwrap().result_value().get() - 195.0).abs() < 1e-6);

    let worse = by_id(insight_slower.id);
    assert_eq!(worse.lifecycle.state(), database::types::insights::InsightState::Worse);
    assert!((worse.lifecycle.evaluation().unwrap().result_value().get() - 260.0).abs() < 1e-6);

    let week_later = issue_closed_at + time::Duration::days(16);
    let mut regression_seeds = Vec::new();
    for i in 0_u32..5 {
        let at = week_later - time::Duration::days(i64::from(i) + 1);
        regression_seeds.push(database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: fixed_sha(3000 + i),
            check_name: check_improve.clone(),
            job_state: database::types::JobState::Succeeded,
            exit_code: Some(0),
            summary_markdown: None,
            created_at: at,
            started_at: at,
            finished_at: at + time::Duration::seconds(280),
        });
    }
    database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            for seed in &regression_seeds {
                let _ =
                    database::queries::performance::seed_completed_run(connection, seed).await?;
            }
            Ok(())
        }),
    )
    .await
    .unwrap();

    *clock.lock().unwrap() = week_later;
    let third_reflect = database::within(
        database::Budget::of(3),
        features::insights::reflect_once(&pool, Some(&fetcher)),
    )
    .await
    .unwrap();
    assert_eq!(third_reflect.rechecked, 1);
    assert_eq!(third_reflect.regressed, 1);

    let limit_one = std::num::NonZeroU16::new(1).unwrap();
    let listed_one = database::within(
        database::Budget::of(1),
        features::insights::list_insights(&pool, Some(project_id), limit_one),
    )
    .await
    .unwrap();
    assert_eq!(listed_one.len(), 1);

    let limit = std::num::NonZeroU16::new(32).unwrap();
    let listed = database::within(
        database::Budget::of(1),
        features::insights::list_insights(&pool, Some(project_id), limit),
    )
    .await
    .unwrap();
    let regressed = listed.into_iter().find(|i| i.id == insight_improve.id).unwrap();
    assert_eq!(regressed.lifecycle.state(), database::types::insights::InsightState::Worse);
    assert!((regressed.lifecycle.evaluation().unwrap().result_value().get() - 280.0).abs() < 1e-6);

    close.close();
}

#[tokio::test]
async fn reflect_does_not_mark_zero_sample_tracking_insight_as_improved() {
    let test_db = database::testing::test_database().await;
    let t0 = time::OffsetDateTime::from_unix_timestamp(1_796_000_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(t0));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();

    let (project_id, worker_id) = seed_project_and_worker(&pool).await;
    let project_slug = database::types::ci::CiSlug::parse("garimpo".to_owned()).unwrap();
    let check_tracked = database::types::ci::JobName::parse("check-tracked".to_owned()).unwrap();
    let check_other = database::types::ci::JobName::parse("check-other".to_owned()).unwrap();

    let baseline_at = t0 + time::Duration::days(1);
    let baseline_seed = database::queries::performance::SeedCompletedRun {
        project_id,
        worker_id,
        head_sha: fixed_sha(5001),
        check_name: check_tracked.clone(),
        job_state: database::types::JobState::Succeeded,
        exit_code: Some(0),
        summary_markdown: None,
        created_at: baseline_at,
        started_at: baseline_at,
        finished_at: baseline_at + time::Duration::seconds(200),
    };
    database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            let _ = database::queries::performance::seed_completed_run(connection, &baseline_seed)
                .await?;
            Ok(())
        }),
    )
    .await
    .unwrap();

    *clock.lock().unwrap() = t0 + time::Duration::days(2);
    let input = features::insights::CreateInsightInput {
        project_slug,
        target: database::types::insights::InsightTarget::try_new(
            database::types::insights::InsightMetric::JobDurationP95,
            database::types::insights::InsightScope::Check(check_tracked),
        )
        .unwrap(),
        title: database::types::insights::InsightTitle::parse("Speed up tracked check".to_owned())
            .unwrap(),
        action: database::types::insights::InsightAction::parse("Optimize".to_owned()).unwrap(),
        github_issue_number: Some(database::types::PositiveInteger::try_from(201).unwrap()),
        baseline_days: features::insights::BaselineDays::DEFAULT,
        threshold_ratio: database::types::insights::ThresholdRatio::DEFAULT,
        reflect_window_days: database::types::insights::ReflectWindowDays::try_new(7).unwrap(),
        reflect_min_runs: database::types::insights::ReflectMinRuns::try_new(3).unwrap(),
    };
    let created = match database::within(
        database::Budget::of(1),
        features::insights::create_insight_for_project(&pool, &input),
    )
    .await
    .unwrap()
    {
        features::insights::CreateInsightOutcome::Created(i) => i,
        features::insights::CreateInsightOutcome::ProjectNotFound => panic!("project exists"),
    };

    let closed_at = t0 + time::Duration::days(3);
    let mut issue_states = std::collections::BTreeMap::new();
    issue_states.insert(201, features::insights::IssueState::Closed { closed_at });
    let fetcher = FakeIssueFetcher { states: issue_states };

    let mut other_seeds = Vec::new();
    for i in 0_u32..4 {
        let at = closed_at + time::Duration::days(i64::from(i) + 1);
        other_seeds.push(database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: fixed_sha(6000 + i),
            check_name: check_other.clone(),
            job_state: database::types::JobState::Succeeded,
            exit_code: Some(0),
            summary_markdown: None,
            created_at: at,
            started_at: at,
            finished_at: at + time::Duration::seconds(50),
        });
    }
    database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            for seed in &other_seeds {
                let _ =
                    database::queries::performance::seed_completed_run(connection, seed).await?;
            }
            Ok(())
        }),
    )
    .await
    .unwrap();

    *clock.lock().unwrap() = closed_at + time::Duration::days(8);
    let summary = database::within(
        database::Budget::of(3),
        features::insights::reflect_once(&pool, Some(&fetcher)),
    )
    .await
    .unwrap();
    assert_eq!(summary.started_tracking, 1);
    assert_eq!(summary.evaluated, 0);

    let listed = database::within(
        database::Budget::of(1),
        features::insights::list_insights(
            &pool,
            Some(project_id),
            std::num::NonZeroU16::new(8).unwrap(),
        ),
    )
    .await
    .unwrap();
    let found = listed.into_iter().find(|i| i.id == created.id).unwrap();
    assert_eq!(found.lifecycle.state(), database::types::insights::InsightState::Tracking);

    close.close();
}

#[tokio::test]
async fn postgres_rejects_illegal_insight_states_and_transitions() {
    let test_db = database::testing::test_database().await;
    let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(now));
    let (db, close) = database_at(test_db.url(), clock);
    let pool = db.pool();
    let (project_id, _) = seed_project_and_worker(&pool).await;

    let (client, conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(conn);

    let bad_inserts = [
        format!(
            "INSERT INTO insights (public_id, project_id, metric, scope_kind, scope_value, title, \
             action, baseline_value, baseline_window_start, baseline_window_end, \
             baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs, \
             github_issue_number, state, tracking_started_at, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000001', {}, 'job_duration_p95', 'check', \
             'clippy', 't', 'a', 10.0, '2026-12-01T00:00:00Z', '2026-12-10T00:00:00Z', 5, 0.1, 7, \
             50, NULL, 'tracking', '2026-12-11T00:00:00Z', '2026-12-10T00:00:00Z', \
             '2026-12-10T00:00:00Z')",
            *project_id
        ),
        format!(
            "INSERT INTO insights (public_id, project_id, metric, scope_kind, scope_value, title, \
             action, baseline_value, baseline_window_start, baseline_window_end, \
             baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs, \
             github_issue_number, state, tracking_started_at, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000002', {}, 'job_duration_p95', 'check', \
             'clippy', 't', 'a', 10.0, '2026-12-01T00:00:00Z', '2026-12-10T00:00:00Z', 5, 0.1, 7, \
             50, 42, 'tracking', NULL, '2026-12-10T00:00:00Z', '2026-12-10T00:00:00Z')",
            *project_id
        ),
        format!(
            "INSERT INTO insights (public_id, project_id, metric, scope_kind, scope_value, title, \
             action, baseline_value, baseline_window_start, baseline_window_end, \
             baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs, \
             github_issue_number, state, tracking_started_at, result_value, created_at, \
             updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000003', {}, 'job_duration_p95', 'check', \
             'clippy', 't', 'a', 10.0, '2026-12-01T00:00:00Z', '2026-12-10T00:00:00Z', 5, 0.1, 7, \
             50, 42, 'improved', '2026-12-11T00:00:00Z', NULL, '2026-12-10T00:00:00Z', \
             '2026-12-10T00:00:00Z')",
            *project_id
        ),
        format!(
            "INSERT INTO insights (public_id, project_id, metric, scope_kind, scope_value, title, \
             action, baseline_value, baseline_window_start, baseline_window_end, \
             baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs, \
             github_issue_number, state, tracking_started_at, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000004', {}, 'worker_utilisation', 'check', \
             'clippy', 't', 'a', 0.5, '2026-12-01T00:00:00Z', '2026-12-10T00:00:00Z', 5, 0.1, 7, \
             50, NULL, 'open', NULL, '2026-12-10T00:00:00Z', '2026-12-10T00:00:00Z')",
            *project_id
        ),
        format!(
            "INSERT INTO insights (public_id, project_id, metric, scope_kind, scope_value, title, \
             action, baseline_value, baseline_window_start, baseline_window_end, \
             baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs, \
             github_issue_number, state, tracking_started_at, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000005', {}, 'job_duration_p95', 'check', \
             'clippy', 't', 'a', 10.0, '2026-12-01T00:00:00Z', '2026-12-11T00:00:00Z', 5, 0.1, 7, \
             50, NULL, 'open', NULL, '2026-12-10T00:00:00Z', '2026-12-10T00:00:00Z')",
            *project_id
        ),
        format!(
            "INSERT INTO insights (public_id, project_id, metric, scope_kind, scope_value, title, \
             action, baseline_value, baseline_window_start, baseline_window_end, \
             baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs, \
             github_issue_number, state, tracking_started_at, result_value, result_window_start, \
             result_window_end, result_sample_count, evaluated_at, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000006', {}, 'job_duration_p95', 'check', \
             'clippy', 't', 'a', 10.0, '2026-12-01T00:00:00Z', '2026-12-10T00:00:00Z', 5, 0.1, 7, \
             50, 42, 'improved', '2026-12-11T00:00:00Z', 5.0, '2026-12-11T00:00:00Z', \
             '2026-12-18T00:00:00Z', 10, '2026-12-17T00:00:00Z', '2026-12-10T00:00:00Z', \
             '2026-12-17T00:00:00Z')",
            *project_id
        ),
    ];

    for sql in bad_inserts {
        let err = client.batch_execute(&sql).await.unwrap_err();
        let db_err = err.as_db_error().unwrap();
        assert_eq!(db_err.code(), &tokio_postgres::error::SqlState::CHECK_VIOLATION, "{sql}");
    }

    client
        .batch_execute(&format!(
            "INSERT INTO insights (public_id, project_id, metric, scope_kind, scope_value, title, \
             action, baseline_value, baseline_window_start, baseline_window_end, \
             baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs, \
             github_issue_number, state, tracking_started_at, result_value, result_window_start, \
             result_window_end, result_sample_count, evaluated_at, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000007', {}, 'job_duration_p95', 'check', \
             'clippy', 't', 'a', 10.0, '2026-12-01T00:00:00Z', '2026-12-10T00:00:00Z', 5, 0.1, 7, \
             50, 42, 'improved', '2026-12-11T00:00:00Z', 5.0, '2026-12-11T00:00:00Z', \
             '2026-12-18T00:00:00Z', 10, '2026-12-18T00:00:00Z', '2026-12-10T00:00:00Z', \
             '2026-12-18T00:00:00Z')",
            *project_id
        ))
        .await
        .unwrap();
    let bad_transition = client
        .batch_execute(
            "UPDATE insights SET state = 'no_change', updated_at = '2026-12-19T00:00:00Z' \
             WHERE public_id = '01945000-0000-7000-8000-000000000007'",
        )
        .await
        .unwrap_err();
    assert_eq!(
        bad_transition.as_db_error().unwrap().code(),
        &tokio_postgres::error::SqlState::CHECK_VIOLATION
    );

    close.close();
}
