const CONNECTION_WAIT_MAX: database::WaitTimeout =
    database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();

fn database_at(
    url: &str,
    now_ref: std::sync::Arc<std::sync::Mutex<time::OffsetDateTime>>,
) -> (database_runtime::Database, database_runtime::Closer) {
    database_with_clock(url, move || *now_ref.lock().unwrap())
}

fn database_with_clock(
    url: &str,
    clock: impl Fn() -> time::OffsetDateTime + Send + Sync + 'static,
) -> (database_runtime::Database, database_runtime::Closer) {
    let clock = std::sync::Arc::new(clock);
    let connections = std::num::NonZeroU16::new(4).unwrap();
    let parsed: database_runtime::Url = url.parse().unwrap();
    database_runtime::Database::build_with_clock(
        &parsed,
        database_runtime::PoolOptions::new("insights-test", connections, CONNECTION_WAIT_MAX),
        clock,
        database::Budgeting::Required,
    )
}

fn fixed_sha(seed: u32) -> database::types::Commit {
    format!("{seed:040x}").parse().unwrap()
}

struct FakeIssueFetcher {
    states: std::collections::BTreeMap<i32, features::insights::IssueState>,
}

impl features::insights::IssueStatusFetcher for FakeIssueFetcher {
    fn fetch_issue_state<'a>(
        &'a self,
        _owner: &'a database::types::GithubLogin,
        _repo: &'a database::types::GithubRepoName,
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

async fn seed_project(
    pool: &database::Pool,
    slug: &str,
    repo_id: i64,
) -> database::types::ProjectId {
    let project = database::within(
        database::Budget::of(1),
        features::ci_projects::upsert_project(
            pool,
            &database::queries::ci_projects::UpsertProjectInput {
                slug: database::types::ProjectSlug::try_from(slug).unwrap(),
                github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
                github_repo: database::types::GithubRepoName::try_from(slug).unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(repo_id).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(7_001).unwrap(),
                create_only: false,
                default_branch: None,
                visibility: database::types::ProjectVisibility::Public,
                mode: None,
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
    match project {
        database::queries::ci_projects::UpsertProjectOutcome::Upserted(p) => p.id,
        other => panic!("expected upserted project, got {other:?}"),
    }
}

async fn seed_project_and_worker(
    pool: &database::Pool,
) -> (database::types::ProjectId, database::types::WorkerId) {
    let project_id = seed_project(pool, "garimpo", 42_001).await;
    let worker_name = database::types::WorkerName::try_from("ci-server").unwrap();
    let ttl =
        database::queries::ci_workers::PairingTokenTtl::try_new(std::time::Duration::from_mins(15))
            .unwrap();
    let issued = database::within(
        database::Budget::of(1),
        features::ci_workers::create_pairing_token(
            pool,
            &database::types::ci::Labels::empty(),
            &database::types::ci::CodeRule::AnyRun,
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
async fn performance_signals_for_garimpo_on_ci_server() {
    let test_db = database::testing::test_database().await;
    let base_now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(base_now - time::Duration::days(10)));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();

    let (project_id, worker_id) = seed_project_and_worker(&pool).await;
    *clock.lock().unwrap() = base_now;

    let check_main = database::types::JobName::try_from("nix-flake-check").unwrap();
    let check_clippy = database::types::JobName::try_from("clippy").unwrap();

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
                database::types::SummaryMarkdown::try_from(
                    "Pushing build outputs to Garimpo cache failed: HTTP 503 Service Unavailable",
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
            head_sha: flaky_sha,
            check_name: check_clippy.clone(),
            job_state: database::types::JobState::Failed,
            exit_code: Some(101),
            summary_markdown: Some(
                database::types::SummaryMarkdown::try_from("test timing_sensitive ... FAILED")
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
    assert_eq!(perf.worker_utilisation[0].worker_name, "ci-server");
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
    let project_slug = database::types::ProjectSlug::try_from("garimpo").unwrap();

    let check_improve = database::types::JobName::try_from("check-improve").unwrap();
    let check_steady = database::types::JobName::try_from("check-steady").unwrap();
    let check_slower = database::types::JobName::try_from("check-slower").unwrap();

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

    let make_input = |check: &database::types::JobName, issue: i32, title: &str| {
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
        database::Budget::of(features::insights::REFLECT_TRANSACTIONS_MAX),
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
        database::Budget::of(features::insights::REFLECT_TRANSACTIONS_MAX),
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
        database::Budget::of(features::insights::REFLECT_TRANSACTIONS_MAX),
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
    let project_slug = database::types::ProjectSlug::try_from("garimpo").unwrap();
    let check_tracked = database::types::JobName::try_from("check-tracked").unwrap();
    let check_other = database::types::JobName::try_from("check-other").unwrap();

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
        database::Budget::of(features::insights::REFLECT_TRANSACTIONS_MAX),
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

struct MergedAt(time::OffsetDateTime);

impl features::fixes::tracking::IssueTracker for MergedAt {
    fn track_issue<'a>(
        &'a self,
        _: &'a database::types::GithubLogin,
        _: &'a database::types::GithubRepoName,
        _: Option<database::types::PositiveBigint>,
        _: database::types::PositiveInteger,
    ) -> features::fixes::tracking::Tracking<'a> {
        let merge = database::queries::fixes::Merge {
            pull_request: 8.try_into().unwrap(),
            at: self.0,
            commit: Some(fixed_sha(8)),
        };
        let pull = features::fixes::tracking::ClosingPullRequest::Merged(merge);
        let issue =
            features::fixes::tracking::TrackedIssue { is_open: false, closed_by: vec![pull] };
        Box::pin(std::future::ready(Ok(issue)))
    }
}

#[tokio::test]
async fn a_fix_of_an_insight_is_compared_with_the_days_before_its_merge() {
    for (has_enough_runs, seconds_after, expected) in [
        (true, 200, features::check::Verdict::NotFixed),
        (true, 400, features::check::Verdict::Worse),
        (true, 50, features::check::Verdict::Fixed),
        (false, 400, features::check::Verdict::NotFixed),
    ] {
        let test_db = database::testing::test_database().await;
        let t0 = time::OffsetDateTime::from_unix_timestamp(1_796_000_000).unwrap();
        let clock = std::sync::Arc::new(std::sync::Mutex::new(t0));
        let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
        let pool = db.pool();
        let day = |days: i64| t0 + time::Duration::days(days);
        let (project_id, worker_id) = seed_project_and_worker(&pool).await;
        let check = database::types::JobName::try_from("check").unwrap();
        let runs = [(1, 100), (4, 200), (5, 200), (8, seconds_after), (9, seconds_after)];
        let seeds = runs.map(|(at, seconds)| database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: fixed_sha(7_000 + u32::try_from(at).unwrap()),
            check_name: check.clone(),
            job_state: database::types::JobState::Succeeded,
            exit_code: Some(0),
            summary_markdown: None,
            created_at: day(at),
            started_at: day(at),
            finished_at: day(at) + time::Duration::seconds(seconds),
        });
        let seed = async |seeds: &[database::queries::performance::SeedCompletedRun]| {
            let seeds = seeds.to_vec();
            let seeding = pool.write(async move |connection| {
                for seed in &seeds {
                    let _ = database::queries::performance::seed_completed_run(connection, seed)
                        .await?;
                }
                Ok(())
            });
            database::within(database::Budget::of(1), seeding).await.unwrap();
        };
        seed(&seeds[..1]).await;
        *clock.lock().unwrap() = day(2);
        let metric = database::types::insights::InsightMetric::JobDurationP95;
        let scope = database::types::insights::InsightScope::Check(check.clone());
        let title = "Speed up the check".to_owned();
        let input = features::insights::CreateInsightInput {
            project_slug: database::types::ProjectSlug::try_from("garimpo").unwrap(),
            target: database::types::insights::InsightTarget::try_new(metric, scope).unwrap(),
            title: database::types::insights::InsightTitle::parse(title).unwrap(),
            action: database::types::insights::InsightAction::parse("Cache".to_owned()).unwrap(),
            github_issue_number: None,
            baseline_days: features::insights::BaselineDays::DEFAULT,
            threshold_ratio: database::types::insights::ThresholdRatio::DEFAULT,
            reflect_window_days: database::types::insights::ReflectWindowDays::try_new(7).unwrap(),
            reflect_min_runs: database::types::insights::ReflectMinRuns::try_new(2).unwrap(),
        };
        let creating = features::insights::create_insight_for_project(&pool, &input);
        let created = database::within(database::Budget::of(1), creating).await.unwrap();
        let features::insights::CreateInsightOutcome::Created(insight) = created else {
            panic!("the project exists");
        };
        let id = features::inbox::item::ItemId::Insight(insight.id);
        let around = features::inbox::detail::Around { base_url: None, can_file: true };
        let preparing = features::fixes::acts::prepare(&pool, around, id.clone(), None);
        let prepared = Box::pin(database::within(database::Budget::of(1), preparing)).await;
        let features::fixes::acts::PrepareOutcome::Prepared(prepared) = prepared.unwrap() else {
            panic!("an insight has a plan");
        };
        let plan = prepared.plan.unwrap();
        let opening = features::fixes::acts::open(&pool, id.clone(), &plan, None, None);
        let opened = database::within(database::Budget::of(1), opening).await.unwrap();
        assert_eq!(opened, features::fixes::acts::OpenOutcome::Opened);
        let (client, connection) =
            tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(connection);
        let link = "UPDATE insights SET github_issue_number = 201";
        assert_eq!(client.execute(link, &[]).await.unwrap(), 1);

        let merged = MergedAt(day(6));
        let look = async || {
            let sources = features::fixes::Sources { pool: &pool, github: Some(&merged) };
            let budget = database::Budget::of(features::fixes::watch::LOOK_TRANSACTIONS_MAX);
            let looking = features::fixes::watch::look_at_due(sources, || false);
            let looked = Box::pin(database::within(budget, looking)).await.unwrap();
            assert_eq!(looked.errors, 0);
            looked.judged
        };
        look().await;
        if has_enough_runs {
            seed(&seeds[1..3]).await;
        }
        *clock.lock().unwrap() = day(6);
        look().await;
        seed(&seeds[3..]).await;
        *clock.lock().unwrap() = day(14);
        let closed = features::insights::IssueState::Closed { closed_at: day(6) };
        let fetcher = FakeIssueFetcher { states: [(201, closed)].into() };
        let reflecting = features::insights::reflect_once(&pool, Some(&fetcher));
        let budget = database::Budget::of(features::insights::REFLECT_TRANSACTIONS_MAX);
        let summary = database::within(budget, reflecting).await.unwrap();
        assert_eq!((summary.started_tracking, summary.evaluated), (1, 1));
        let mut judged = 0;
        for _ in 0..3 {
            judged += look().await;
        }
        assert_eq!(judged, 1);
        let of = database::queries::inbox::Item::Insight(insight.id);
        let reading = pool.read(async move |connection| {
            database::queries::fixes::watches_of(connection, &of).await
        });
        let watch = database::within(database::Budget::of(1), reading).await.unwrap().remove(0);
        assert_eq!(watch.merge.as_ref().map(|m| m.at), Some(day(6)));
        assert_eq!(watch.deployed().map(|d| d.at), Some(day(6)));
        let database::queries::fixes::Phase::Judged { judged, .. } = &watch.phase else {
            panic!("{watch:?}");
        };
        let verdict = features::fixes::verdict_from_db(judged.verdict);
        let reason: &str = &judged.reason;
        assert_eq!(verdict, expected, "{reason}");
        let before = if has_enough_runs { "200 just before the merge" } else { "100 at the start" };
        let before = format!("{before}, {seconds_after} now.");
        assert!(reason.contains(&before), "{reason}");
        close.close();
    }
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
            "INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind, \
             scope_value, title, action, evidence_json, options_json, confidence, rank_score, \
             baseline_value, baseline_window_start, baseline_window_end, baseline_sample_count, \
             threshold_ratio, reflect_window_days, reflect_min_runs, github_issue_number, state, \
             tracking_started_at, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000001', {}, 'ci', 'job_duration_p95', \
             'check', 'clippy', 't', 'a', '{{}}'::jsonb, '[]'::jsonb, 0.5, 0.0, 10.0, \
             '2026-12-01T00:00:00Z', '2026-12-10T00:00:00Z', 5, 0.1, 7, 50, NULL, 'tracking', \
             '2026-12-11T00:00:00Z', '2026-12-10T00:00:00Z', '2026-12-10T00:00:00Z')",
            *project_id
        ),
        format!(
            "INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind, \
             scope_value, title, action, evidence_json, options_json, confidence, rank_score, \
             baseline_value, baseline_window_start, baseline_window_end, baseline_sample_count, \
             threshold_ratio, reflect_window_days, reflect_min_runs, github_issue_number, state, \
             tracking_started_at, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000002', {}, 'ci', 'job_duration_p95', \
             'check', 'clippy', 't', 'a', '{{}}'::jsonb, '[]'::jsonb, 0.5, 0.0, 10.0, \
             '2026-12-01T00:00:00Z', '2026-12-10T00:00:00Z', 5, 0.1, 7, 50, 42, 'tracking', \
             NULL, '2026-12-10T00:00:00Z', '2026-12-10T00:00:00Z')",
            *project_id
        ),
        format!(
            "INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind, \
             scope_value, title, action, evidence_json, options_json, confidence, rank_score, \
             baseline_value, baseline_window_start, baseline_window_end, baseline_sample_count, \
             threshold_ratio, reflect_window_days, reflect_min_runs, github_issue_number, state, \
             tracking_started_at, result_value, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000003', {}, 'ci', 'job_duration_p95', \
             'check', 'clippy', 't', 'a', '{{}}'::jsonb, '[]'::jsonb, 0.5, 0.0, 10.0, \
             '2026-12-01T00:00:00Z', '2026-12-10T00:00:00Z', 5, 0.1, 7, 50, 42, 'improved', \
             '2026-12-11T00:00:00Z', NULL, '2026-12-10T00:00:00Z', '2026-12-10T00:00:00Z')",
            *project_id
        ),
        format!(
            "INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind, \
             scope_value, title, action, evidence_json, options_json, confidence, rank_score, \
             baseline_value, baseline_window_start, baseline_window_end, baseline_sample_count, \
             threshold_ratio, reflect_window_days, reflect_min_runs, github_issue_number, state, \
             tracking_started_at, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000004', {}, 'ci', 'worker_utilisation', \
             'check', 'clippy', 't', 'a', '{{}}'::jsonb, '[]'::jsonb, 0.5, 0.0, 0.5, \
             '2026-12-01T00:00:00Z', '2026-12-10T00:00:00Z', 5, 0.1, 7, 50, NULL, 'open', NULL, \
             '2026-12-10T00:00:00Z', '2026-12-10T00:00:00Z')",
            *project_id
        ),
        format!(
            "INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind, \
             scope_value, title, action, evidence_json, options_json, confidence, rank_score, \
             baseline_value, baseline_window_start, baseline_window_end, baseline_sample_count, \
             threshold_ratio, reflect_window_days, reflect_min_runs, github_issue_number, state, \
             tracking_started_at, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000005', {}, 'ci', 'job_duration_p95', \
             'check', 'clippy', 't', 'a', '{{}}'::jsonb, '[]'::jsonb, 0.5, 0.0, 10.0, \
             '2026-12-01T00:00:00Z', '2026-12-11T00:00:00Z', 5, 0.1, 7, 50, NULL, 'open', NULL, \
             '2026-12-10T00:00:00Z', '2026-12-10T00:00:00Z')",
            *project_id
        ),
        format!(
            "INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind, \
             scope_value, title, action, evidence_json, options_json, confidence, rank_score, \
             baseline_value, baseline_window_start, baseline_window_end, baseline_sample_count, \
             threshold_ratio, reflect_window_days, reflect_min_runs, github_issue_number, state, \
             tracking_started_at, result_value, result_window_start, result_window_end, \
             result_sample_count, evaluated_at, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000006', {}, 'ci', 'job_duration_p95', \
             'check', 'clippy', 't', 'a', '{{}}'::jsonb, '[]'::jsonb, 0.5, 0.0, 10.0, \
             '2026-12-01T00:00:00Z', '2026-12-10T00:00:00Z', 5, 0.1, 7, 50, 42, 'improved', \
             '2026-12-11T00:00:00Z', 5.0, '2026-12-11T00:00:00Z', '2026-12-18T00:00:00Z', 10, \
             '2026-12-17T00:00:00Z', '2026-12-10T00:00:00Z', '2026-12-17T00:00:00Z')",
            *project_id
        ),
        format!(
            "INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind, \
             scope_value, title, action, evidence_json, options_json, confidence, rank_score, \
             baseline_value, baseline_window_start, baseline_window_end, baseline_sample_count, \
             threshold_ratio, reflect_window_days, reflect_min_runs, github_issue_number, state, \
             tracking_started_at, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000008', {}, 'ci', 'job_duration_p95', \
             'check', 'clippy', 't', 'a', '{{}}'::jsonb, '[]'::jsonb, 0.5, -1.0, 10.0, \
             '2026-12-01T00:00:00Z', '2026-12-10T00:00:00Z', 5, 0.1, 7, 50, NULL, 'open', NULL, \
             '2026-12-10T00:00:00Z', '2026-12-10T00:00:00Z')",
            *project_id
        ),
        format!(
            "INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind, \
             scope_value, title, action, evidence_json, options_json, confidence, rank_score, \
             chosen_option, baseline_value, baseline_window_start, baseline_window_end, \
             baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs, \
             github_issue_number, state, tracking_started_at, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000009', {}, 'ci', 'job_duration_p95', \
             'check', 'clippy', 't', 'a', '{{}}'::jsonb, '[]'::jsonb, 0.5, 0.0, 'opt', 10.0, \
             '2026-12-01T00:00:00Z', '2026-12-10T00:00:00Z', 5, 0.1, 7, 50, NULL, 'open', NULL, \
             '2026-12-10T00:00:00Z', '2026-12-10T00:00:00Z')",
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
            "INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind, \
             scope_value, title, action, evidence_json, options_json, confidence, rank_score, \
             baseline_value, baseline_window_start, baseline_window_end, baseline_sample_count, \
             threshold_ratio, reflect_window_days, reflect_min_runs, github_issue_number, state, \
             tracking_started_at, result_value, result_window_start, result_window_end, \
             result_sample_count, evaluated_at, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000007', {}, 'ci', 'job_duration_p95', \
             'check', 'clippy', 't', 'a', '{{}}'::jsonb, '[]'::jsonb, 0.5, 0.0, 10.0, \
             '2026-12-01T00:00:00Z', '2026-12-10T00:00:00Z', 5, 0.1, 7, 50, 42, 'improved', \
             '2026-12-11T00:00:00Z', 5.0, '2026-12-11T00:00:00Z', '2026-12-18T00:00:00Z', 10, \
             '2026-12-18T00:00:00Z', '2026-12-10T00:00:00Z', '2026-12-18T00:00:00Z')",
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

    client
        .batch_execute(&format!(
            "INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric, \
             scope_kind, scope_value, title, action, evidence_json, options_json, confidence, \
             rank_score, baseline_value, baseline_window_start, baseline_window_end, \
             baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs, \
             github_issue_number, state, tracking_started_at, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000010', {}, 'ci', 'fp:active-check', \
             'job_duration_p95', 'check', 'clippy', 't', 'a', '{{}}'::jsonb, '[]'::jsonb, 0.5, \
             10.0, 10.0, '2026-12-01T00:00:00Z', '2026-12-10T00:00:00Z', 5, 0.1, 7, 50, NULL, \
             'dismissed', NULL, '2026-12-10T00:00:00Z', '2026-12-10T00:00:00Z')",
            *project_id
        ))
        .await
        .unwrap();
    let duplicate_active = client
        .batch_execute(&format!(
            "INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric, \
             scope_kind, scope_value, title, action, evidence_json, options_json, confidence, \
             rank_score, baseline_value, baseline_window_start, baseline_window_end, \
             baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs, \
             github_issue_number, state, tracking_started_at, created_at, updated_at) \
             VALUES ('01945000-0000-7000-8000-000000000011', {}, 'ci', 'fp:active-check', \
             'job_duration_p95', 'check', 'clippy', 't', 'a', '{{}}'::jsonb, '[]'::jsonb, 0.5, \
             10.0, 10.0, '2026-12-01T00:00:00Z', '2026-12-10T00:00:00Z', 5, 0.1, 7, 50, NULL, \
             'open', NULL, '2026-12-10T00:00:00Z', '2026-12-10T00:00:00Z')",
            *project_id
        ))
        .await
        .unwrap_err();
    assert_eq!(
        duplicate_active.as_db_error().unwrap().code(),
        &tokio_postgres::error::SqlState::UNIQUE_VIOLATION
    );
    let update_dismissed = client
        .batch_execute(
            "UPDATE insights SET updated_at = '2026-12-19T00:00:00Z' \
             WHERE public_id = '01945000-0000-7000-8000-000000000010'",
        )
        .await
        .unwrap_err();
    assert_eq!(
        update_dismissed.as_db_error().unwrap().code(),
        &tokio_postgres::error::SqlState::CHECK_VIOLATION
    );

    close.close();
}

const TEST_GITHUB_PKCS1_BODY: &str = concat!(
    "MIIEowIBAAKCAQEAsLlVmiqtgAiSOIzJwUXwnNgXTW7g9ylwlWY9cif/Iws20EJ5",
    "6uYBxto4b1eq6VjHeb/OHVyk3Aq/LkOqC3zVJ0IvRTIK2xAU4o6OhAoSY1nb0wdd",
    "kIox2uPp3Zji9WnfuZ6Qr7zsCEKAEvLOE2KMcvp+865SCk/UBC1KjFbgnRDOM5yF",
    "DAFIIh3Qlg3MwajY5iq+VDFHblDcZXCocbmQFk1Q138tpPYYDN5srXYpzBp+r4TH",
    "qDyL9iihactCn4I0wgSDWCSZpYMpbXO/6CwqubPwIBoHZneKbqdwgm/z4KvSnjN3",
    "fXUip0aR2hncJ6Sq2Miz+eY/EkjqQG7InzYNBwIDAQABAoIBABf0x7niVyqn/spT",
    "q3XbuUZJtL72bOCUaYKXHXVAHsHtXzzUBhrlmxANvOC7DZwcQM4sRhCM4nxBqLDo",
    "00BDZ9GukyHaKsaPY4VitccIZn25TKdKtFBHq4J0qtszQnDqLT3IVOy9u3FTMnFf",
    "ILhX/5oGgvcdhlmHgMIgMZ7cmA4yYwz7oa0ogXjtbFYp/edh5kEqcai7pNt8h/M4",
    "ZmOu0bnwf5ucHxtK5WvkywZzh63bru3M0+XNuJ2tkLb96zvTkqcAqylX3cQu6g3O",
    "ztClFMcZJoxOD5S4qIpzJ72P4ahwMklS3xKnUQngC2LQksP/ubznaEI+dYTBlyLh",
    "2sQ7KsECgYEA6wz35Qo9S4nbezstJT+GR7MVWRccF4MPPQElwbSAnP/dJnx7XuCX",
    "gQ+62ark0ZPnFINkc9MtXxZD1xO+BgFbZBHnFhCPQFPVioAhWOqp64OA/H3ZRsOn",
    "7yIgPLqzUq2bzvarq9ygtQc4LbDxUcajtzbv3BaqAtIpeRY22YLc7w8CgYEAwHmO",
    "L/K37Gqlie1Pa6WkTn0thPWyedPu4TbeZF+1gjkRfVeQlM50eCITH2wwzska9Mqe",
    "1ncSrcGhwN5VGNX5Nve2jLBFRDl0CjdpUl+3V6RzViReJd9RPdiU+IOghyQGXnAr",
    "sERR1/qfPbIXqqLc0v6Z4EEYvbbBKOGS8dEkAokCgYAh7qRWz0yb/BHQT3Gr/+it",
    "rx+01c47YrMvdlvyA9HRWGqfpLbWsouMmS27QJ151+UzI+i7g8/3+yneAb6b9VQx",
    "NRhsKgXUHoYkUWz+/hl7o2dai/xy58n1jrKisb0zgVaN4TRVQit9Fsa4aePcj1WR",
    "HIAyAJ+Yeqh8D4XpjqfAZwKBgQCR55NxpXznKrDyLYLXB2nWVe37rITu9UlQUFel",
    "nyfo33nymj5vj1Ga/7mfSFR3bNuSVUazLPBr5yzHF8NKYGna0U0AuV7IqQTd+cNN",
    "PmGtfmwwEMGN1Aux5kyHVsCJsTViwYVcyW2BW+r6ydZG886R446iALbQmYkzhEvw",
    "I6o4gQKBgH6mGwLYH0ri8WNrOwlGp1yZKR1Yh49nDcWbgB3vWeqHgpnqm0d2Tme9",
    "gHMD4cnG+pdSSXpZHVLyuy2tIzPbtzotLfnB739WS+IH/kJvw/3sMSYtsA40q05t",
    "0XeOVQY63S8dsNCZuRLu5H6f1AquwhM+Ht62I2QyPsaLvSQVFPK4",
);

fn test_github_private_key() -> garimpo::github::AppPrivateKey {
    let pem = format!(
        "-----BEGIN {}-----\n{}\n-----END {}-----\n",
        "RSA PRIVATE KEY", TEST_GITHUB_PKCS1_BODY, "RSA PRIVATE KEY"
    );
    garimpo::github::AppPrivateKey::from_pem(&pem).unwrap()
}

struct ConcurrencyTrackingFetcher {
    in_flight: std::sync::atomic::AtomicUsize,
    max_in_flight: std::sync::atomic::AtomicUsize,
    closed_at: time::OffsetDateTime,
}

impl features::insights::IssueStatusFetcher for ConcurrencyTrackingFetcher {
    fn fetch_issue_state<'a>(
        &'a self,
        _owner: &'a database::types::GithubLogin,
        _repo: &'a database::types::GithubRepoName,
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
        let issue = *issue_number;
        Box::pin(async move {
            let active = self.in_flight.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            self.max_in_flight.fetch_max(active, std::sync::atomic::Ordering::SeqCst);
            tokio::task::yield_now().await;
            self.in_flight.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            if issue <= 20 {
                Ok(features::insights::IssueState::Closed {
                    closed_at: self.closed_at + time::Duration::seconds(i64::from(issue)),
                })
            } else if issue <= 22 {
                Ok(features::insights::IssueState::Open)
            } else {
                Err(features::insights::IssueFetchError::new(format!(
                    "simulated failure for issue {issue}"
                )))
            }
        })
    }
}

async fn seed_open_insights(pool: &database::Pool, issue_numbers: std::ops::RangeInclusive<i32>) {
    let check = database::types::JobName::try_from("clippy").unwrap();
    for issue in issue_numbers {
        let input = features::insights::CreateInsightInput {
            project_slug: database::types::ProjectSlug::try_from("garimpo").unwrap(),
            target: database::types::insights::InsightTarget::try_new(
                database::types::insights::InsightMetric::JobDurationP95,
                database::types::insights::InsightScope::Check(check.clone()),
            )
            .unwrap(),
            title: database::types::insights::InsightTitle::parse(format!("Insight #{issue}"))
                .unwrap(),
            action: database::types::insights::InsightAction::parse(format!(
                "Resolve issue #{issue}"
            ))
            .unwrap(),
            github_issue_number: Some(database::types::PositiveInteger::try_from(issue).unwrap()),
            baseline_days: features::insights::BaselineDays::DEFAULT,
            threshold_ratio: database::types::insights::ThresholdRatio::try_new(0.10).unwrap(),
            reflect_window_days: database::types::insights::ReflectWindowDays::try_new(7).unwrap(),
            reflect_min_runs: database::types::insights::ReflectMinRuns::try_new(10).unwrap(),
        };
        let outcome = database::within(
            database::Budget::of(1),
            features::insights::create_insight_for_project(pool, &input),
        )
        .await
        .unwrap();
        assert!(matches!(outcome, features::insights::CreateInsightOutcome::Created(_)));
    }
}

#[tokio::test]
async fn reflect_once_bounds_issue_fetch_concurrency_to_eight_and_handles_errors() {
    let test_db = database::testing::test_database().await;
    let base_now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(base_now));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();
    let (project_id, _) = seed_project_and_worker(&pool).await;

    seed_open_insights(&pool, 1..=24).await;

    let fetcher = ConcurrencyTrackingFetcher {
        in_flight: std::sync::atomic::AtomicUsize::new(0),
        max_in_flight: std::sync::atomic::AtomicUsize::new(0),
        closed_at: base_now + time::Duration::hours(1),
    };

    *clock.lock().unwrap() = base_now + time::Duration::hours(2);
    let summary = database::within(
        database::Budget::of(features::insights::REFLECT_TRANSACTIONS_MAX),
        features::insights::reflect_once(&pool, Some(&fetcher)),
    )
    .await
    .unwrap();

    assert_eq!(summary.started_tracking, 20);
    assert_eq!(summary.fetch_errors, 2);
    assert_eq!(fetcher.in_flight.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert_eq!(fetcher.max_in_flight.load(std::sync::atomic::Ordering::SeqCst), 8);
    let limit = std::num::NonZeroU16::new(24).unwrap();
    let insights = database::within(
        database::Budget::of(1),
        features::insights::list_insights(&pool, Some(project_id), limit),
    )
    .await
    .unwrap();
    assert_eq!(insights.len(), 24);
    for insight in insights {
        let issue = *insight.lifecycle.github_issue_number().unwrap();
        let expected =
            (issue <= 20).then(|| fetcher.closed_at + time::Duration::seconds(i64::from(issue)));
        assert_eq!(insight.lifecycle.tracking_started_at(), expected);
    }

    close.close();
}

#[tokio::test]
async fn reflect_once_overlaps_issue_reads_and_reuses_one_token_across_batches() {
    let test_db = database::testing::test_database().await;
    let base_now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(base_now));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();
    let _ = seed_project_and_worker(&pool).await;

    seed_open_insights(&pool, 1..=32).await;

    let token_mints = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let issue_gets = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let first_pair = std::sync::Arc::new(tokio::sync::Barrier::new(2));
    let mints = std::sync::Arc::clone(&token_mints);
    let gets = std::sync::Arc::clone(&issue_gets);
    let app = axum::Router::new()
        .route(
            "/app/installations/7001/access_tokens",
            axum::routing::post(move || async move {
                mints.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                axum::Json(serde_json::json!({ "token": "ghs_batch" }))
            }),
        )
        .route(
            "/repos/lorenzolfm/garimpo/issues/{number}",
            axum::routing::get(move |headers: http::HeaderMap| async move {
                assert_eq!(headers[http::header::AUTHORIZATION], "Bearer ghs_batch");
                if gets.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < 2 {
                    first_pair.wait().await;
                }
                axum::Json(serde_json::json!({
                    "state": "closed",
                    "closed_at": "2026-12-13T12:00:00Z"
                }))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let api_base: garimpo::github::ApiBaseUrl =
        format!("http://127.0.0.1:{}", addr.port()).parse().unwrap();
    let details_base: garimpo::github::DetailsBaseUrl =
        "https://garimpo.example.test".parse().unwrap();
    let github_client = garimpo::github::Client::new(
        database::types::PositiveBigint::try_from(123_456).unwrap(),
        test_github_private_key(),
        api_base,
        details_base,
        None,
    )
    .unwrap();

    *clock.lock().unwrap() = base_now + time::Duration::hours(2);
    let summary = database::within(
        database::Budget::of(features::insights::REFLECT_TRANSACTIONS_MAX),
        features::insights::reflect_once(&pool, Some(&github_client)),
    )
    .await
    .unwrap();

    assert_eq!(summary.started_tracking, 32);
    assert_eq!(summary.fetch_errors, 0);
    assert_eq!(issue_gets.load(std::sync::atomic::Ordering::SeqCst), 32);
    assert_eq!(token_mints.load(std::sync::atomic::Ordering::SeqCst), 1);

    seed_open_insights(&pool, 33..=40).await;
    let second_summary = database::within(
        database::Budget::of(features::insights::REFLECT_TRANSACTIONS_MAX),
        features::insights::reflect_once(&pool, Some(&github_client)),
    )
    .await
    .unwrap();
    assert_eq!(second_summary.started_tracking, 8);
    assert_eq!(second_summary.fetch_errors, 0);
    assert_eq!(issue_gets.load(std::sync::atomic::Ordering::SeqCst), 40);
    assert_eq!(
        token_mints.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "warm issue token cache must mint 0 additional tokens"
    );

    server.abort();
    close.close();
}

#[tokio::test]
async fn worker_jobs_window_query_handles_history_overlap_inflight_and_multiday() {
    let test_db = database::testing::test_database().await;
    let day0 = time::Date::from_calendar_date(2026, time::Month::December, 10).unwrap();
    let window_start = day0.with_hms(0, 0, 0).unwrap().assume_utc();
    let window_end = window_start + time::Duration::days(7);
    let clock = std::sync::Arc::new(std::sync::Mutex::new(window_start - time::Duration::days(30)));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();

    let (project_id, worker_id) = seed_project_and_worker(&pool).await;
    *clock.lock().unwrap() = window_end;

    let check_name = database::types::JobName::try_from("clippy").unwrap();
    let old_start = window_start - time::Duration::days(15);
    let old_end = window_start - time::Duration::days(15) + time::Duration::hours(2);
    let overlap_start = window_start - time::Duration::hours(3);
    let overlap_end = window_start + time::Duration::hours(2);
    let multiday_start = window_start + time::Duration::hours(22);
    let multiday_end = window_start + time::Duration::days(2) + time::Duration::hours(4);
    let inflight_start = window_start + time::Duration::days(6) + time::Duration::hours(20);

    let completed_seeds = vec![
        database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: fixed_sha(501),
            check_name: check_name.clone(),
            job_state: database::types::JobState::Succeeded,
            exit_code: Some(0),
            summary_markdown: None,
            created_at: old_start,
            started_at: old_start,
            finished_at: old_end,
        },
        database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: fixed_sha(502),
            check_name: check_name.clone(),
            job_state: database::types::JobState::Succeeded,
            exit_code: Some(0),
            summary_markdown: None,
            created_at: overlap_start,
            started_at: overlap_start,
            finished_at: overlap_end,
        },
        database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: fixed_sha(503),
            check_name: check_name.clone(),
            job_state: database::types::JobState::Succeeded,
            exit_code: Some(0),
            summary_markdown: None,
            created_at: multiday_start,
            started_at: multiday_start,
            finished_at: multiday_end,
        },
        database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: fixed_sha(506),
            check_name: check_name.clone(),
            job_state: database::types::JobState::Succeeded,
            exit_code: Some(0),
            summary_markdown: None,
            created_at: inflight_start,
            started_at: inflight_start,
            finished_at: inflight_start,
        },
    ];

    database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            for seed in &completed_seeds {
                let _ =
                    database::queries::performance::seed_completed_run(connection, seed).await?;
            }
            Ok(())
        }),
    )
    .await
    .unwrap();

    let (client, pg_conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(pg_conn);
    let inflight_start_str =
        inflight_start.format(&time::format_description::well_known::Rfc3339).unwrap();
    let inflight_lease_str = (inflight_start + time::Duration::hours(1))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let run_id: i64 = client
        .query_one(
            "INSERT INTO runs (
               public_id, project_id, trigger_event, ref_name, head_sha, base_sha, pr_number,
               actor, state, cancel_reason, version, created_at, started_at, finished_at,
               updated_at
             ) VALUES (
               '01945000-0000-7000-8000-000000000504', $1, 'push', 'refs/heads/main',
               repeat('5', 40), NULL, NULL, 'lorenzolfm', 'running', NULL, 1,
               $2::text::timestamptz, $2::text::timestamptz, NULL, $2::text::timestamptz
             ) RETURNING id",
            &[&*project_id, &inflight_start_str],
        )
        .await
        .unwrap()
        .get(0);
    client
        .execute(
            "INSERT INTO jobs (
               public_id, run_id, target_id, name, kind, depends_on, required_arch,
               required_labels, spec_json, state, attempt, max_attempts, worker_id, lease_id,
               lease_expires_at, github_check_run_id, summary_markdown, summary_json, exit_code,
               created_at, started_at, stopping_at, finished_at, updated_at
             ) VALUES (
               '01945000-0000-7000-8000-000000000505', $1, NULL, 'clippy', 'step',
               ARRAY[]::text[], 'x86_64', ARRAY[]::text[], '{}'::jsonb, 'running', 1, 3, $2, 1,
               $3::text::timestamptz, NULL, NULL, '{}'::jsonb, NULL,
               $4::text::timestamptz, $4::text::timestamptz, NULL, NULL, $4::text::timestamptz
             )",
            &[&run_id, &*worker_id, &inflight_lease_str, &inflight_start_str],
        )
        .await
        .unwrap();

    let slices = database::within(
        database::Budget::of(1),
        pool.read(async move |connection| {
            database::queries::performance::list_worker_jobs_in_window(
                connection,
                &[worker_id],
                window_start,
                window_end,
            )
            .await
        }),
    )
    .await
    .unwrap();

    assert_eq!(slices.len(), 4);
    assert_eq!(slices[0].started_at, inflight_start);
    assert_eq!(slices[0].finished_at, None);
    assert_eq!(slices[1].started_at, inflight_start);
    assert_eq!(slices[1].finished_at, Some(inflight_start));
    assert_eq!(slices[2].started_at, multiday_start);
    assert_eq!(slices[2].finished_at, Some(multiday_end));
    assert_eq!(slices[3].started_at, overlap_start);
    assert_eq!(slices[3].finished_at, Some(overlap_end));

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
    assert_eq!(perf.worker_utilisation.len(), 1);
    let series = &perf.worker_utilisation[0];
    let expected_busy = 36.0 * 3600.0;
    assert!((series.total_busy_seconds - expected_busy).abs() < 1e-6);
    let expected_util = expected_busy / (7.0 * 24.0 * 3600.0 * 4.0);
    assert!((series.overall_utilisation - expected_util).abs() < 1e-9);
    assert!((series.daily[0].busy_seconds - 4.0 * 3600.0).abs() < 1e-6);
    assert!((series.daily[1].busy_seconds - 24.0 * 3600.0).abs() < 1e-6);
    assert!((series.daily[2].busy_seconds - 4.0 * 3600.0).abs() < 1e-6);
    assert!((series.daily[6].busy_seconds - 4.0 * 3600.0).abs() < 1e-6);

    close.close();
}

#[tokio::test]
async fn worker_jobs_window_cap_keeps_the_most_recent_starts() {
    const LIMIT: i32 = 20_000;
    let test_db = database::testing::test_database().await;
    let start = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let end = start + time::Duration::days(1);
    let (db, close) = database_at(test_db.url(), std::sync::Arc::new(std::sync::Mutex::new(start)));
    let pool = db.pool();
    let (project_id, worker_id) = seed_project_and_worker(&pool).await;
    let seed = database::queries::performance::SeedCompletedRun {
        project_id,
        worker_id,
        head_sha: fixed_sha(507),
        check_name: database::types::JobName::try_from("long").unwrap(),
        job_state: database::types::JobState::Succeeded,
        exit_code: Some(0),
        summary_markdown: None,
        created_at: start,
        started_at: start,
        finished_at: end,
    };
    let (_, long_job_id) = database::within(
        database::Budget::of(1),
        pool.write(async |connection| {
            database::queries::performance::seed_completed_run(connection, &seed).await
        }),
    )
    .await
    .unwrap();

    let (client, pg_conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(pg_conn);
    let inserted = client
        .execute(
            "INSERT INTO jobs (
               public_id, run_id, name, kind, depends_on, required_arch, required_labels,
               spec_json, state, attempt, max_attempts, worker_id, lease_id, summary_json,
               exit_code, created_at, started_at, finished_at, updated_at
             ) SELECT uuidv7(), run_id, 'short-' || n, kind, depends_on, required_arch,
               required_labels, spec_json, state, attempt, max_attempts, worker_id, lease_id,
               summary_json, exit_code, created_at, started_at + n * interval '1 second',
               started_at + (n + 1) * interval '1 second',
               started_at + (n + 1) * interval '1 second'
             FROM jobs CROSS JOIN generate_series(1, $1::int) AS n WHERE id = $2",
            &[&LIMIT, &*long_job_id],
        )
        .await
        .unwrap();
    assert_eq!(inserted, u64::try_from(LIMIT).unwrap());

    let slices = database::within(
        database::Budget::of(1),
        pool.read(async move |connection| {
            database::queries::performance::list_worker_jobs_in_window(
                connection,
                &[worker_id],
                start,
                end,
            )
            .await
        }),
    )
    .await
    .unwrap();
    assert_eq!(slices.len(), usize::try_from(LIMIT).unwrap());
    for (slice, second) in slices.iter().zip((1..=LIMIT).rev()) {
        assert_eq!(slice.started_at, start + time::Duration::seconds(i64::from(second)));
    }
    close.close();
}

async fn seed_evaluated_run(
    client: &tokio_postgres::Client,
    project_id: database::types::ProjectId,
    (event, ref_name): (&str, &str),
    at: time::OffsetDateTime,
    eval_state: &str,
    checks: &[&str],
) {
    let at = f64::from(u32::try_from(at.unix_timestamp()).unwrap());
    client
        .execute(
            "WITH run AS (INSERT INTO runs (public_id, project_id, trigger_event, ref_name, \
             head_sha, base_sha, pr_number, actor, state, version, priority, created_at, \
             started_at, finished_at, updated_at) \
             VALUES (uuidv7(), $1, $2::text::run_trigger_event, $3::text, repeat('e', 40), \
             CASE WHEN $2::text = 'pull_request' THEN repeat('f', 40) END, \
             CASE WHEN $2::text = 'pull_request' THEN 1 END, 'lorenzolfm', \
             CASE WHEN $5::text = 'succeeded' THEN 'succeeded' ELSE 'failed' END::run_state, \
             1, 'normal', to_timestamp($4), to_timestamp($4), to_timestamp($4), \
             to_timestamp($4)) RETURNING id, created_at) \
             INSERT INTO jobs (public_id, run_id, name, kind, depends_on, required_arch, \
             required_labels, spec_json, state, attempt, max_attempts, worker_id, lease_id, \
             summary_json, exit_code, created_at, started_at, finished_at, updated_at) \
             SELECT uuidv7(), id, name, \
             CASE WHEN name = 'nix-eval' THEN 'nix_eval' ELSE 'step' END::job_kind, \
             ARRAY[]::text[], 'x86_64', ARRAY[]::text[], '{}', \
             CASE WHEN name = 'nix-eval' THEN $5::text ELSE 'cancelled' END::job_state, \
             2, 3, CASE WHEN name = 'nix-eval' THEN (SELECT min(id) FROM workers) END, 1, '{}', \
             CASE WHEN name = 'nix-eval' THEN ($5::text <> 'succeeded')::int END, created_at, \
             CASE WHEN name = 'nix-eval' THEN created_at END, created_at, created_at \
             FROM run, unnest(array_prepend('nix-eval', $6::text[])) AS name",
            &[&*project_id, &event, &ref_name, &at, &eval_state, &checks],
        )
        .await
        .unwrap();
}

#[derive(Default)]
struct RecordingIssueOpener {
    opened: std::sync::Mutex<Vec<(String, String, Vec<String>)>>,
    next_number: std::sync::atomic::AtomicI32,
}

impl features::insights::IssueOpener for RecordingIssueOpener {
    fn answer_issue<'a>(
        &'a self,
        _: &'a database::types::GithubLogin,
        _: &'a database::types::GithubRepoName,
        _: Option<database::types::PositiveBigint>,
        issue_number: database::types::PositiveInteger,
        _: features::insights::IssueAnswer<'a>,
    ) -> features::insights::Answering<'a> {
        unreachable!("nothing answers issue #{} here", *issue_number)
    }

    fn open_issue<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repo: &'a database::types::GithubRepoName,
        _installation_id: Option<database::types::PositiveBigint>,
        title: &'a str,
        body: &'a str,
        labels: &'a [String],
    ) -> std::pin::Pin<
        Box<
            dyn Future<
                    Output = Result<
                        features::insights::OpenedIssue,
                        features::insights::IssueOpenError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        let num = self.next_number.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.opened.lock().unwrap().push((title.to_owned(), body.to_owned(), labels.to_vec()));
        let url = format!("https://github.com/{}/{}/issues/{num}", owner.as_str(), repo.as_str());
        let number = database::types::PositiveInteger::try_from(num).unwrap();
        Box::pin(async move { Ok(features::insights::OpenedIssue { number, url }) })
    }
}

#[tokio::test]
async fn ci_sweep_groups_five_queues_expires_noise_and_links_recurrences() {
    let test_db = database::testing::test_database().await;
    let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(now - time::Duration::days(10)));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();
    let (client, conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(conn);
    for i in 0..64 {
        seed_project(&pool, &format!("disabled-{i}"), 43_000 + i).await;
    }
    client.execute("UPDATE projects SET enabled = false", &[]).await.unwrap();
    let (root, worker_id) = seed_project_and_worker(&pool).await;
    let mut projects = vec![root];
    for i in 2..=5 {
        projects.push(seed_project(&pool, &format!("app-{i}"), 42_000 + i).await);
    }
    *clock.lock().unwrap() = now;
    let mut legacy = Vec::new();
    for &project in &projects {
        legacy.push((project, "metrics:queue-wait:project".to_owned()));
    }
    for i in 0..9 {
        legacy.push((root, format!("metrics:slowest-check:gone-{i}")));
    }
    for key in [
        "slowest-check:rare",
        "cargo-cache-miss:tiny",
        "slowest-check:minor",
        "slowest-check:nix-flake-check",
        "slowest-check:tests",
    ] {
        legacy.push((root, format!("metrics:{key}")));
    }
    assert_eq!(legacy.len(), 19);
    let mut original = std::collections::BTreeSet::new();
    for (project, key) in legacy {
        let id: i64 = client
            .query_one(
                "INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric, \
             scope_kind, scope_value, title, action, evidence_json, options_json, confidence, \
             rank_score, baseline_value, baseline_window_start, baseline_window_end, \
             baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs, \
             state, created_at, updated_at) \
             VALUES (uuidv7(), $1, 'metrics', $2::text, \
             CASE WHEN $2::text = 'metrics:queue-wait:project' THEN 'queue_wait_p95' \
             ELSE 'job_duration_p95' END::insight_metric, \
             CASE WHEN $2::text = 'metrics:queue-wait:project' THEN 'project' \
             ELSE 'check' END::insight_scope_kind, \
             CASE WHEN $2::text <> 'metrics:queue-wait:project' \
             THEN split_part($2::text, ':', 3) END, 'Legacy', 'Original', \
             '{}', '[]', 0.5, 90, 400, '2026-12-01', '2026-12-10', 3, 0.1, 7, 50, 'open', \
             '2026-12-10', '2026-12-10') RETURNING id",
                &[&*project, &key],
            )
            .await
            .unwrap()
            .get(0);
        original.insert(id);
    }
    let current = ["queued", "nix-flake-check", "tests", "minor", "tiny", "rare"];
    let main = ("push", "refs/heads/main");
    seed_evaluated_run(&client, root, main, now, "succeeded", &current).await;
    let mut seeds = Vec::new();
    for i in 0..5_u32 {
        let at = now - time::Duration::days(i64::from(i) + 1);
        let mut add = |project_id, name: &str, wait, duration| {
            let started_at = at + time::Duration::seconds(wait);
            seeds.push(database::queries::performance::SeedCompletedRun {
                project_id,
                worker_id,
                head_sha: fixed_sha(u32::try_from(seeds.len()).unwrap() + 9000),
                check_name: database::types::JobName::try_from(name).unwrap(),
                job_state: database::types::JobState::Succeeded,
                exit_code: Some(0),
                summary_markdown: None,
                created_at: at,
                started_at,
                finished_at: started_at + time::Duration::seconds(duration),
            });
        };
        for &project in &projects {
            add(project, "queued", 120, 10);
        }
        add(root, "nix-flake-check", 0, 900);
        add(root, "tests", 0, 600);
        add(root, "minor", 0, 290);
        add(root, "tiny", 0, 25);
        if i < 3 {
            add(root, "rare", 0, 3600);
        }
    }
    database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            for seed in &seeds {
                database::queries::performance::seed_completed_run(connection, seed).await?;
            }
            Ok(())
        }),
    )
    .await
    .unwrap();
    let log = concat!(
        "test-deps> Finished `dev` profile target(s) in 12s\n",
        "workspace-tests> Finished `test` profile target(s) in 8m 30s\n",
    );
    let tiny = concat!(
        "build> copying cargo artifacts from /nix/store/abc-deps\n",
        "build> Compiling serde v1.0.0\nbuild> Compiling tokio v1.0.0\n",
        "build> Compiling hyper v1.0.0\nbuild> Compiling tonic v1.0.0\n",
        "build> Compiling diesel v2.0.0\nbuild> Finished `dev` profile target(s) in 20s\n",
    );
    for (name, output) in [("nix-flake-check", log), ("tiny", tiny)] {
        client
            .execute(
                "INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at) \
             SELECT id, 0, 'stderr', $1::bytea, 0, finished_at FROM jobs WHERE name = $2::text",
                &[&output.as_bytes(), &name],
            )
            .await
            .unwrap();
    }
    let sweep = |days| {
        database::within(
            database::Budget::of(features::insights::suggest::SWEEP_ALL_TRANSACTIONS_MAX),
            features::insights::suggest::sweep_all_projects(
                &pool,
                features::insights::BaselineDays::try_new(days).unwrap(),
            ),
        )
    };
    let list = |history| {
        database::within(
            database::Budget::of(1),
            features::insights::list_insights_filtered(
                &pool,
                None,
                None,
                history,
                None,
                database::queries::insights::LIST_LIMIT_MAX_NZ,
            ),
        )
    };
    let first = sweep(7).await.unwrap();
    assert_eq!((first.created, first.updated), (1, 2));
    let cards = list(false).await.unwrap();
    assert_eq!(cards.len(), 4);
    let (unverified, cards): (Vec<_>, Vec<_>) =
        cards.into_iter().partition(|card| card.recheck_note.is_some());
    assert_eq!(unverified.len(), 1);
    assert_eq!(unverified[0].target.scope().to_string(), "check:rare");
    assert!(unverified[0].recheck_note.as_deref().unwrap().contains("3 of the 5 needed"));
    assert_eq!(cards.iter().map(|c| c.rank_score.get()).collect::<Vec<_>>(), [75., 50., 50.]);
    let fleet =
        cards.iter().find(|c| c.title.as_str().starts_with("CI jobs of the fleet")).unwrap();
    for name in ["garimpo", "app-2", "app-3", "app-4", "app-5"] {
        assert!(fleet.evidence.affected_projects().iter().any(|(_, slug)| slug.as_str() == name));
    }
    assert!(fleet.summary.as_ref().unwrap().as_str().contains("4 job slots"));
    assert!(original.contains(&*fleet.previous_insight_id.unwrap()));
    let filtered = database::within(
        database::Budget::of(1),
        features::insights::list_insights(
            &pool,
            Some(projects[2]),
            database::queries::insights::LIST_LIMIT_MAX_NZ,
        ),
    )
    .await
    .unwrap();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].id, fleet.id);
    let affected = projects[2];
    let (mcp, _) = database::within(
        database::Budget::of(1),
        pool.read(async move |connection| {
            database::queries::mcp_read::list_insights_filtered(
                connection,
                database::queries::mcp_read::InsightsOf::ProjectAndFleet(affected),
                Some(database::types::insights::InsightState::Open),
                None,
                database::queries::mcp_read::PageLimit::DEFAULT,
            )
            .await
        }),
    )
    .await
    .unwrap();
    assert_eq!(mcp.len(), 1);
    assert_eq!(mcp[0].insight.id, fleet.id);
    assert!(fleet.action.as_str().contains("garimpo/nix-flake-check"));
    let (_, body, _) = features::insights::render_handoff_issue(
        fleet,
        &database::types::ProjectSlug::try_from("garimpo").unwrap(),
        None,
        None,
    );
    assert!(body.contains("on `fleet`"));
    for private_detail in ["app-2", "ci-server", "nix-flake-check"] {
        assert!(!body.contains(private_detail));
    }
    assert!(cards.iter().any(|c| c.action.as_str().contains("workspace-tests")));
    assert!(cards.iter().any(|c| c.action.as_str().contains("don't show which step")));
    for card in &cards {
        assert!(card.evidence.sample_count() >= 5);
        assert!(card.expected_impact.as_ref().unwrap().as_str().ends_with("lost a week"));
        if card.id != fleet.id {
            assert!(original.contains(&*card.id));
            let details = card.evidence.details();
            assert!(details.iter().any(|line| line.starts_with("The slowest runs of a day went")));
        }
    }
    let history = list(true).await.unwrap();
    assert_eq!(history.len(), 20);
    let removed = "The project's latest complete runs no longer include this check.";
    let expired: Vec<_> = history.iter().filter_map(|c| c.expiry_reason.as_deref()).collect();
    assert_eq!(expired.len(), 16);
    assert_eq!(expired.iter().filter(|reason| **reason == removed).count(), 9);
    assert_eq!(sweep(7).await.unwrap().updated, 3);
    *clock.lock().unwrap() = now + time::Duration::days(8);
    let fleet_id = fleet.id;
    let reserve = || {
        database::within(
            database::Budget::of(1),
            pool.write(async move |connection| {
                database::queries::insights::reserve_handoff(connection, fleet_id).await
            }),
        )
    };
    let until = reserve().await.unwrap().unwrap();
    assert!(reserve().await.unwrap().is_none());
    sweep(30).await.unwrap();
    let pending = list(false).await.unwrap();
    assert_eq!(pending.len(), 4);
    for card in &pending {
        assert_eq!(card.recheck_note.is_none(), card.id == fleet_id);
    }
    database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            database::queries::insights::release_handoff(connection, fleet_id, until).await
        }),
    )
    .await
    .unwrap();
    sweep(30).await.unwrap();
    let quiet = list(false).await.unwrap();
    assert_eq!(quiet.len(), 4);
    for card in &quiet {
        assert!(card.recheck_note.as_deref().unwrap().starts_with("No recent runs."));
    }
    let record = |from: time::OffsetDateTime, wait: i64, duration: i64| {
        let mut runs = Vec::new();
        for day in 0..5_u32 {
            for name in ["queued", "nix-flake-check", "tests", "rare"] {
                let created_at = from + time::Duration::days(i64::from(day));
                let wait = if name == "queued" { wait } else { 0 };
                let duration = if name == "queued" { 10 } else { duration };
                let started_at = created_at + time::Duration::seconds(wait);
                runs.push(database::queries::performance::SeedCompletedRun {
                    project_id: root,
                    worker_id,
                    head_sha: fixed_sha(day),
                    check_name: database::types::JobName::try_from(name).unwrap(),
                    job_state: database::types::JobState::Succeeded,
                    exit_code: Some(0),
                    summary_markdown: None,
                    created_at,
                    started_at,
                    finished_at: started_at + time::Duration::seconds(duration),
                });
            }
        }
        database::within(
            database::Budget::of(1),
            pool.write(async move |connection| {
                for run in &runs {
                    database::queries::performance::seed_completed_run(connection, run).await?;
                }
                Ok(())
            }),
        )
    };
    record(now + time::Duration::days(9), 0, 30).await.unwrap();
    *clock.lock().unwrap() = now + time::Duration::days(14);
    sweep(30).await.unwrap();
    assert_eq!(list(false).await.unwrap(), Vec::new());
    record(now + time::Duration::days(22), 600, 900).await.unwrap();
    *clock.lock().unwrap() = now + time::Duration::days(27);
    let returned = sweep(30).await.unwrap();
    assert_eq!(returned.created, 4);
    for card in list(false).await.unwrap() {
        let earlier = quiet.iter().find(|old| old.fingerprint == card.fingerprint).unwrap();
        assert_eq!(card.previous_insight_id, Some(earlier.id));
        assert_ne!(card.id, earlier.id);
    }
    let focused = database::within(
        database::Budget::of(1),
        features::insights::list_insights_filtered(
            &pool,
            None,
            None,
            true,
            Some(fleet.id),
            std::num::NonZeroU16::MIN,
        ),
    )
    .await
    .unwrap();
    assert_eq!(focused[0].id, fleet.id);
    assert!(focused[0].expiry_reason.is_some());
    let current = list(false).await.unwrap();
    let queue = current.iter().find(|card| card.fingerprint == fleet.fingerprint).unwrap();
    let dismissed = database::within(
        database::Budget::of(1),
        features::insights::dismiss_insight(&pool, queue.id),
    )
    .await
    .unwrap();
    assert!(matches!(dismissed, features::insights::DismissInsightOutcome::Dismissed(_)));
    assert_eq!(sweep(30).await.unwrap().skipped, 1);
    assert!(list(false).await.unwrap().iter().all(|card| card.fingerprint != fleet.fingerprint));
    close.close();
}

#[tokio::test]
async fn ci_sweep_confirms_from_recent_runs_and_drops_removed_checks() {
    let test_db = database::testing::test_database().await;
    let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(now - time::Duration::days(40)));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();
    let (project_id, worker_id) = seed_project_and_worker(&pool).await;
    let (client, conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(conn);

    let record = |name: &str, days_ago: i64, runs: u32, wait: i64, duration: i64| {
        let seeds: Vec<_> = (0..runs)
            .map(|index| {
                let created_at =
                    now - time::Duration::days(days_ago) + time::Duration::hours(i64::from(index));
                let started_at = created_at + time::Duration::seconds(wait);
                database::queries::performance::SeedCompletedRun {
                    project_id,
                    worker_id,
                    head_sha: fixed_sha(index),
                    check_name: database::types::JobName::try_from(name).unwrap(),
                    job_state: database::types::JobState::Succeeded,
                    exit_code: Some(0),
                    summary_markdown: None,
                    created_at,
                    started_at,
                    finished_at: started_at + time::Duration::seconds(duration),
                }
            })
            .collect();
        database::within(
            database::Budget::of(1),
            pool.write(async move |connection| {
                for seed in &seeds {
                    database::queries::performance::seed_completed_run(connection, seed).await?;
                }
                Ok(())
            }),
        )
    };
    let sweep = || {
        database::within(
            database::Budget::of(features::insights::suggest::SWEEP_ALL_TRANSACTIONS_MAX),
            features::insights::suggest::sweep_all_projects(
                &pool,
                features::insights::BaselineDays::DEFAULT,
            ),
        )
    };
    let list = |history| {
        database::within(
            database::Budget::of(1),
            features::insights::list_insights_filtered(
                &pool,
                None,
                None,
                history,
                None,
                database::queries::insights::LIST_LIMIT_MAX_NZ,
            ),
        )
    };
    let keys = |cards: &[database::queries::insights::Insight]| -> Vec<String> {
        let mut keys: Vec<_> = cards
            .iter()
            .map(|card| card.fingerprint.as_ref().unwrap().as_str().to_owned())
            .collect();
        keys.sort();
        keys
    };

    record("removed", 16, 10, 3_000, 900).await.unwrap();
    record("release", 16, 10, 0, 900).await.unwrap();
    record("regressed", 16, 30, 0, 30).await.unwrap();
    *clock.lock().unwrap() = now - time::Duration::days(14);
    sweep().await.unwrap();
    let before = list(false).await.unwrap();
    assert_eq!(
        keys(&before),
        [
            "metrics:queue-wait:fleet",
            "metrics:slowest-check:release",
            "metrics:slowest-check:removed",
        ]
    );

    let main = ("push", "refs/heads/main");
    let pull = ("pull_request", "refs/pull/1/head");
    let at = |days| now - time::Duration::days(days);
    let everything = ["removed", "release", "regressed"];
    seed_evaluated_run(&client, project_id, main, at(13), "succeeded", &everything).await;
    seed_evaluated_run(&client, project_id, main, at(12), "succeeded", &["release"]).await;
    seed_evaluated_run(&client, project_id, pull, at(13), "succeeded", &everything).await;
    record("regressed", 3, 6, 5, 900).await.unwrap();
    record("removed", 3, 6, 5, 900).await.unwrap();
    record("fuzz:parser", 3, 6, 5, 900).await.unwrap();
    *clock.lock().unwrap() = now;
    sweep().await.unwrap();
    let still_in_a_pull_request = list(false).await.unwrap();
    assert!(keys(&still_in_a_pull_request).contains(&"metrics:slowest-check:removed".to_owned()));

    let rest = ["regressed"];
    seed_evaluated_run(&client, project_id, pull, at(2), "succeeded", &rest).await;
    seed_evaluated_run(&client, project_id, pull, at(1), "failed", &[]).await;
    sweep().await.unwrap();
    let open = list(false).await.unwrap();
    assert_eq!(
        keys(&open),
        [
            "metrics:slowest-check:fuzz:parser",
            "metrics:slowest-check:regressed",
            "metrics:slowest-check:release",
        ]
    );
    let find = |key: &str| open.iter().find(|card| keys(&[(*card).clone()]) == [key]).unwrap();
    let release = find("metrics:slowest-check:release");
    assert!(before.iter().any(|card| card.id == release.id));
    assert!(release.recheck_note.as_deref().unwrap().starts_with("No recent runs."));
    let regressed = find("metrics:slowest-check:regressed");
    assert_eq!(regressed.recheck_note, None);
    assert_eq!(
        regressed.baseline_window_end - regressed.baseline_window_start,
        time::Duration::WEEK
    );
    assert!(regressed.evidence.summary().contains("from 2026-12-07 to 2026-12-14"));
    assert!(regressed.evidence.details().iter().any(|line| line.contains("2026-11-28")));

    let history = list(true).await.unwrap();
    let reason = |key: &str| {
        history
            .iter()
            .filter(|card| keys(&[(*card).clone()]) == [key])
            .find_map(|card| card.expiry_reason.clone())
            .unwrap()
    };
    assert!(reason("metrics:slowest-check:removed").contains("no longer include this check"));
    assert!(reason("metrics:queue-wait:fleet").contains("no longer confirm"));

    let recheck = |observed_at, verdict: database::queries::insights::RecheckVerdict| {
        database::within(
            database::Budget::of(1),
            pool.write(async move |connection| {
                database::queries::insights::recheck_open_suggestions(
                    connection,
                    database::queries::insights::RecheckScope::Project(project_id),
                    observed_at,
                    &|_| verdict.clone(),
                )
                .await
            }),
        )
    };
    let confirm = database::queries::insights::RecheckVerdict::Confirmed;
    recheck(now - time::Duration::SECOND, confirm.clone()).await.unwrap();
    assert_eq!(list(false).await.unwrap(), open);
    recheck(now, confirm).await.unwrap();
    let confirmed = list(false).await.unwrap();
    assert_eq!(keys(&confirmed), keys(&open));
    assert!(confirmed.iter().all(|card| card.recheck_note.is_none()));
    sweep().await.unwrap();

    let opener = RecordingIssueOpener {
        opened: std::sync::Mutex::new(Vec::new()),
        next_number: std::sync::atomic::AtomicI32::new(700),
    };
    let filed = database::within(
        database::Budget::of(2),
        features::insights::handoff_insight_to_github(&pool, Some(&opener), release.id, None),
    )
    .await
    .unwrap();
    let features::insights::HandoffInsightOutcome::Filed { insight, .. } = filed else {
        panic!("expected Filed outcome, got {filed:?}");
    };
    assert_eq!(insight.recheck_note, None);
    client
        .execute("UPDATE insights SET recheck_note = 'Stale' WHERE state = 'open'", &[])
        .await
        .unwrap();
    for card in list(true).await.unwrap() {
        let unfiled = matches!(
            card.lifecycle,
            database::types::insights::InsightLifecycle::Open { github_issue_number: None }
        );
        assert_eq!(card.recheck_note.is_some(), unfiled);
    }
    assert!(opener.opened.lock().unwrap()[0].1.contains("- No recent runs."));
    close.close();
}

async fn seed_run_with_jobs(
    client: &tokio_postgres::Client,
    project_id: database::types::ProjectId,
    at: time::OffsetDateTime,
    jobs: &[(&str, &str, i32, i32)],
) -> i64 {
    let at = f64::from(u32::try_from(at.unix_timestamp()).unwrap());
    let names: Vec<_> = jobs.iter().map(|(name, ..)| *name).collect();
    let cache: Vec<_> = jobs.iter().map(|(_, cache, ..)| *cache).collect();
    let starts: Vec<_> = jobs.iter().map(|(_, _, start, _)| *start).collect();
    let finishes: Vec<_> = jobs.iter().map(|(.., finish)| *finish).collect();
    client
        .query_one(
            "WITH run AS (INSERT INTO runs (public_id, project_id, trigger_event, ref_name, \
             head_sha, actor, state, version, priority, created_at, started_at, finished_at, \
             updated_at) \
             SELECT uuidv7(), $1, 'push', 'refs/heads/main', repeat('e', 40), 'lorenzolfm', \
             'succeeded', 1, 'normal', to_timestamp($2), to_timestamp($2), \
             to_timestamp($2 + max(finish)), to_timestamp($2 + max(finish)) \
             FROM unnest($6::int[]) AS finish RETURNING id), \
             added AS (INSERT INTO jobs (public_id, run_id, name, kind, depends_on, \
             required_arch, required_labels, spec_json, state, attempt, max_attempts, worker_id, \
             lease_id, summary_json, exit_code, created_at, started_at, finished_at, updated_at) \
             SELECT uuidv7(), run.id, name, 'nix_build', ARRAY[]::text[], 'x86_64', \
             ARRAY[]::text[], jsonb_build_object('cache_status', cache, 'rebuild', false), \
             'succeeded', 1, 3, (SELECT min(id) FROM workers), 1, '{}', 0, to_timestamp($2), \
             to_timestamp($2 + start), to_timestamp($2 + finish), to_timestamp($2 + finish) \
             FROM run, unnest($3::text[], $4::text[], $5::int[], $6::int[]) \
             AS job (name, cache, start, finish)) \
             SELECT id FROM run",
            &[&*project_id, &at, &names, &cache, &starts, &finishes],
        )
        .await
        .unwrap()
        .get(0)
}

#[tokio::test]
async fn sweep_follows_a_check_that_became_slow_and_expires_it_once_it_is_fast_again() {
    let test_db = database::testing::test_database().await;
    let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(now));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();
    let (project_id, _) = seed_project_and_worker(&pool).await;
    let (client, conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(conn);
    let cards = async || {
        database::within(
            database::Budget::of(features::insights::suggest::SWEEP_ALL_TRANSACTIONS_MAX),
            features::insights::suggest::sweep_all_projects(
                &pool,
                features::insights::BaselineDays::DEFAULT,
            ),
        )
        .await
        .unwrap();
        database::within(
            database::Budget::of(1),
            features::insights::list_insights_filtered(
                &pool,
                None,
                None,
                true,
                None,
                database::queries::insights::LIST_LIMIT_MAX_NZ,
            ),
        )
        .await
        .unwrap()
    };
    let record = async |since: time::OffsetDateTime, runs: i64, seconds: i32| {
        for run in 0..runs {
            let jobs = [("image", "not_built", 0, seconds), ("lint", "not_built", 0, 10)];
            let at = since + time::Duration::hours(run);
            seed_run_with_jobs(&client, project_id, at, &jobs).await;
        }
    };

    let slow_since = now - time::Duration::hours(12);
    record(now - time::Duration::days(3), 20, 90).await;
    record(slow_since, 10, 600).await;
    let slow = cards().await;
    assert_eq!(slow.len(), 1);
    assert_eq!(slow[0].expiry_reason, None);
    assert_eq!(slow[0].baseline_window_start, slow_since);
    assert_eq!(slow[0].baseline_window_end, now);
    let details = slow[0].evidence.details();
    assert!(details[0].contains("from 1.5 min to 10 min on 2026-12-13"), "{details:?}");

    record(now, 10, 90).await;
    *clock.lock().unwrap() = now + time::Duration::hours(10);
    let fast = cards().await;
    assert_eq!(fast.len(), 1);
    assert_eq!(fast[0].id, slow[0].id);
    assert!(fast[0].expiry_reason.as_deref().unwrap().contains("clearly faster"));
    close.close();
}

#[tokio::test]
async fn sweep_resolves_a_filed_card_once_its_problem_is_gone() {
    let test_db = database::testing::test_database().await;
    let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(now));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();
    let (project_id, _) = seed_project_and_worker(&pool).await;
    let (client, conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(conn);
    let sweep = async |at: time::OffsetDateTime| {
        *clock.lock().unwrap() = at;
        database::within(
            database::Budget::of(features::insights::suggest::SWEEP_ALL_TRANSACTIONS_MAX),
            features::insights::suggest::sweep_all_projects(
                &pool,
                features::insights::BaselineDays::DEFAULT,
            ),
        )
        .await
        .unwrap();
    };
    let list = async |history| {
        database::within(
            database::Budget::of(1),
            features::insights::list_insights_filtered(
                &pool,
                None,
                None,
                history,
                None,
                database::queries::insights::LIST_LIMIT_MAX_NZ,
            ),
        )
        .await
        .unwrap()
    };
    let record = async |since: time::OffsetDateTime, runs: i64, seconds: i32| {
        for run in 0..runs {
            let jobs = [("image", "not_built", 0, seconds), ("lint", "not_built", 0, 10)];
            let at = since + time::Duration::hours(run);
            seed_run_with_jobs(&client, project_id, at, &jobs).await;
        }
    };
    let hours = |count| now + time::Duration::hours(count);

    record(hours(-20), 20, 600).await;
    sweep(now).await;
    let card = list(false).await.remove(0);
    let opener = RecordingIssueOpener {
        opened: std::sync::Mutex::new(Vec::new()),
        next_number: std::sync::atomic::AtomicI32::new(700),
    };
    let filed = database::within(
        database::Budget::of(2),
        features::insights::handoff_insight_to_github(&pool, Some(&opener), card.id, None),
    )
    .await
    .unwrap();
    assert!(matches!(filed, features::insights::HandoffInsightOutcome::Filed { .. }));
    record(now, 3, 60).await;
    sweep(hours(3)).await;
    assert_eq!(list(false).await[0].resolution, None);

    record(hours(3), 10, 60).await;
    sweep(hours(13)).await;
    assert_eq!(list(false).await, []);
    let resolved = list(true).await.remove(0);
    let resolution = resolved.resolution.clone().unwrap();
    assert_eq!(resolved.id, card.id);
    assert_eq!(resolution.at, hours(13));
    let focused = database::within(
        database::Budget::of(1),
        features::insights::list_insights_filtered(
            &pool,
            None,
            None,
            false,
            Some(card.id),
            database::queries::insights::LIST_LIMIT_MAX_NZ,
        ),
    )
    .await
    .unwrap();
    assert_eq!(focused, [resolved]);
    assert!(resolution.reason.contains("clearly faster"));
    sweep(hours(14)).await;
    assert_eq!(list(true).await[0].resolution.as_ref(), Some(&resolution));

    let closed = database::queries::insights::StartTrackingUpdate {
        insight_id: card.id,
        tracking_started_at: hours(14),
    };
    let started = database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            database::queries::insights::start_tracking_insights_batch(connection, &[closed]).await
        }),
    )
    .await
    .unwrap();
    assert_eq!(started, 1);
    assert_eq!(list(false).await, []);
    assert_eq!(list(true).await[0].resolution.as_ref(), Some(&resolution));

    record(hours(14), 10, 600).await;
    sweep(hours(24)).await;
    let back = list(false).await;
    assert_eq!(back.iter().map(|card| card.id).collect::<Vec<_>>(), [card.id]);
    assert_eq!(back[0].resolution, None);
    assert_eq!(back[0].lifecycle.state(), database::types::insights::InsightState::Tracking);

    record(hours(24), 13, 60).await;
    sweep(hours(37)).await;
    assert_eq!(list(false).await, []);
    let again = list(true).await.remove(0);
    assert_eq!(again.resolution.unwrap().at, hours(37));
    assert_eq!(again.lifecycle.state(), database::types::insights::InsightState::Tracking);
    close.close();
}

#[tokio::test]
async fn a_resolved_card_the_last_release_dismissed_stays_readable() {
    let test_db = database::testing::test_database().await;
    let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let (db, close) = database_at(test_db.url(), std::sync::Arc::new(std::sync::Mutex::new(now)));
    let pool = db.pool();
    let (project_id, _) = seed_project_and_worker(&pool).await;
    let (client, conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(conn);
    client
        .execute(
            "INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind, \
             scope_value, title, action, evidence_json, options_json, confidence, rank_score, \
             baseline_value, baseline_window_start, baseline_window_end, baseline_sample_count, \
             threshold_ratio, reflect_window_days, reflect_min_runs, github_issue_number, state, \
             resolved_at, resolved_reason, created_at, updated_at) \
             VALUES (uuidv7(), $1, 'ci', 'job_duration_p95', 'check', 'image', 'Faster image', \
             'Split it', '{}', '[]', 0.5, 0, 600, now() - interval '7 days', now(), 20, 0.1, 7, \
             5, 12, 'open', now(), 'Gone.', now(), now())",
            &[&*project_id],
        )
        .await
        .unwrap();
    client.execute("UPDATE insights SET state = 'dismissed'", &[]).await.unwrap();
    let history = database::within(
        database::Budget::of(1),
        features::insights::list_insights_filtered(
            &pool,
            None,
            None,
            true,
            None,
            database::queries::insights::LIST_LIMIT_MAX_NZ,
        ),
    )
    .await
    .unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].resolution, None);
    assert_eq!(history[0].lifecycle.state(), database::types::insights::InsightState::Dismissed);
    close.close();
}

#[tokio::test]
async fn a_manual_card_leaves_the_list_once_it_improved_and_returns_when_it_got_worse() {
    let test_db = database::testing::test_database().await;
    let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(now));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();
    let (project_id, _) = seed_project_and_worker(&pool).await;
    let (client, conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(conn);
    let closed_at = now - time::Duration::days(8);
    let closed_at = f64::from(u32::try_from(closed_at.unix_timestamp()).unwrap());
    let card = client
        .query_one(
            "INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind, \
             scope_value, title, action, evidence_json, options_json, confidence, rank_score, \
             baseline_value, baseline_window_start, baseline_window_end, baseline_sample_count, \
             threshold_ratio, reflect_window_days, reflect_min_runs, github_issue_number, state, \
             tracking_started_at, created_at, updated_at) \
             VALUES (uuidv7(), $1, 'ci', 'job_duration_p95', 'check', 'image', 'Faster image', \
             'Split it', '{}', '[]', 0.5, 0, 600, to_timestamp($2) - interval '7 days', \
             to_timestamp($2), 20, 0.1, 7, 5, 12, 'tracking', to_timestamp($2), \
             to_timestamp($2), to_timestamp($2)) RETURNING id",
            &[&*project_id, &closed_at],
        )
        .await
        .unwrap()
        .get::<_, i64>(0);
    let jobs = |seconds| [("image", "not_built", 0, seconds)];
    for hour in 0..10 {
        let at = now - time::Duration::days(2) + time::Duration::hours(hour);
        seed_run_with_jobs(&client, project_id, at, &jobs(60)).await;
    }
    let reflect = async |at: time::OffsetDateTime| {
        *clock.lock().unwrap() = at;
        database::within(database::Budget::of(2), features::insights::reflect_once(&pool, None))
            .await
            .unwrap();
        let listed = database::within(
            database::Budget::of(1),
            features::insights::list_insights(
                &pool,
                Some(project_id),
                database::queries::insights::LIST_LIMIT_MAX_NZ,
            ),
        )
        .await
        .unwrap();
        let performance = database::within(
            database::Budget::of(1),
            features::performance::get_project_performance(
                &pool,
                project_id,
                features::performance::PerformanceWindowDays::DEFAULT,
            ),
        )
        .await
        .unwrap();
        let features::performance::GetProjectPerformanceOutcome::Found(performance) = performance
        else {
            panic!("project missing");
        };
        assert_eq!(performance.insights.len(), 1);
        (listed, performance.insights[0].clone())
    };

    let (listed, improved) = reflect(now).await;
    assert_eq!(listed, []);
    assert_eq!(*improved.id, card);
    assert_eq!(improved.lifecycle.state(), database::types::insights::InsightState::Improved);
    assert!(improved.resolution.unwrap().reason.contains("the metric improved"));

    for hour in 0..10 {
        let at = now + time::Duration::days(6) + time::Duration::hours(hour);
        seed_run_with_jobs(&client, project_id, at, &jobs(1_200)).await;
    }
    let (listed, worse) = reflect(now + time::Duration::days(8)).await;
    assert_eq!(listed, [worse]);
    assert_eq!(listed[0].lifecycle.state(), database::types::insights::InsightState::Worse);
    assert_eq!(listed[0].resolution, None);
    close.close();
}

#[tokio::test]
async fn sweep_ranks_queues_checks_and_shared_builds_by_how_much_later_runs_finish() {
    const APP: &str = "/nix/store/r7j1fasksn9h27h1gjzhma8q4sxnmkhv-app-tested-0.1.0.drv";
    let test_db = database::testing::test_database().await;
    let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(now));
    let (db, close) = database_at(test_db.url(), clock);
    let pool = db.pool();
    let (project_id, _) = seed_project_and_worker(&pool).await;
    let checks_project = seed_project(&pool, "checks", 42_002).await;
    let (client, conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(conn);

    let waiting: Vec<_> = (0..14).map(|index| format!("check-{index}")).collect();
    let waiting: Vec<_> =
        waiting.iter().map(|name| (name.as_str(), "not_built", 600, 610)).collect();
    for day in 1..=5 {
        let at = now - time::Duration::days(day);
        seed_run_with_jobs(&client, project_id, at, &waiting).await;
        let built = [
            ("image", "not_built", 0, 703),
            ("package", "not_built", 0, 700),
            ("clippy", "not_built", 0, 400),
        ];
        let run = seed_run_with_jobs(&client, checks_project, at, &built).await;
        let cached =
            [("image", "local", 0, 2), ("package", "cached", 0, 30), ("clippy", "local", 0, 1)];
        let later = at + time::Duration::hours(1);
        seed_run_with_jobs(&client, checks_project, later, &cached).await;
        let plan = format!("this derivation will be built:\n  {APP}\n");
        let logs = [
            ("image", 1, plan.clone()),
            ("image", 2, format!("building '{APP}'...\napp-tested> Running tests\n")),
            ("image", 602, "app-tested> Finished\n".to_owned()),
            ("package", 1, plan),
        ];
        for (name, seconds, text) in logs {
            client
                .execute(
                    "INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, \
                     created_at) SELECT id, (SELECT count(*) FROM job_log_chunks \
                     WHERE job_id = jobs.id), 'stderr', $1::bytea, \
                     (SELECT coalesce(sum(octet_length(data)), 0)::bigint \
                     FROM job_log_chunks WHERE job_id = jobs.id), \
                     started_at + make_interval(secs => $2) FROM jobs \
                     WHERE run_id = $3 AND name = $4::text",
                    &[&text.as_bytes(), &f64::from(seconds), &run, &name],
                )
                .await
                .unwrap();
        }
    }
    database::within(
        database::Budget::of(features::insights::suggest::SWEEP_ALL_TRANSACTIONS_MAX),
        features::insights::suggest::sweep_all_projects(
            &pool,
            features::insights::BaselineDays::DEFAULT,
        ),
    )
    .await
    .unwrap();
    let cards = database::within(
        database::Budget::of(1),
        features::insights::list_insights(
            &pool,
            None,
            database::queries::insights::LIST_LIMIT_MAX_NZ,
        ),
    )
    .await
    .unwrap();
    let ranks: Vec<_> = cards
        .iter()
        .map(|card| (card.fingerprint.as_ref().unwrap().as_str(), card.rank_score.get()))
        .collect();
    assert_eq!(
        ranks,
        [
            ("metrics:queue-wait:fleet", 50.0),
            ("metrics:shared-derivation:app-tested-0.1.0", 5.0 * 303.0 / 60.0),
        ]
    );
    let shared = &cards[1];
    assert_eq!(
        shared.title.as_str(),
        "Building app-tested-0.1.0 holds up image and package of checks"
    );
    let details = shared.evidence.details();
    assert!(
        details.iter().any(|line| {
            line.contains("measured over 5 runs. Another 5 runs (50%) had nothing to build.")
        }),
        "{details:?}"
    );
    close.close();
}

#[tokio::test]
async fn sweep_counts_every_cargo_command_that_rebuilt_dependencies() {
    let test_db = database::testing::test_database().await;
    let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(now));
    let (db, close) = database_at(test_db.url(), clock);
    let pool = db.pool();
    let (project_id, worker_id) = seed_project_and_worker(&pool).await;
    let (client, conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(conn);

    let seeds: Vec<_> = (0..6_u32)
        .map(|day| {
            let created_at = now - time::Duration::days(i64::from(day) + 1);
            database::queries::performance::SeedCompletedRun {
                project_id,
                worker_id,
                head_sha: fixed_sha(day),
                check_name: database::types::JobName::try_from("clippy").unwrap(),
                job_state: database::types::JobState::Succeeded,
                exit_code: Some(0),
                summary_markdown: None,
                created_at,
                started_at: created_at,
                finished_at: created_at + time::Duration::seconds(280),
            }
        })
        .collect();
    database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            for seed in &seeds {
                database::queries::performance::seed_completed_run(connection, seed).await?;
            }
            Ok(())
        }),
    )
    .await
    .unwrap();
    let log = concat!(
        "app-clippy> decompressing cargo artifacts from /nix/store/abc-app-deps/target.tar.zst\n",
        "app-clippy> +++ command cargo clippy --locked --all-targets --workspace\n",
        "app-clippy>     Checking seal v0.1.0 (/build/source/seal)\n",
        "app-clippy>     Checking totp v0.1.0 (/build/source/totp)\n",
        "app-clippy>     Finished `dev` profile [unoptimized] target(s) in 20.00s\n",
        "app-clippy> +++ command cargo clippy --locked -p seal --lib\n",
        "app-clippy>     Checking aead v0.6.1\n",
        "app-clippy>     Checking aes v0.9.4\n",
        "app-clippy>    Compiling getrandom v0.4.3\n",
        "app-clippy>     Checking seal v0.1.0 (/build/source/seal)\n",
        "app-clippy>     Finished `dev` profile [unoptimized] target(s) in 2m 00s\n",
        "app-clippy> +++ command cargo clippy --locked -p totp --lib\n",
        "app-clippy>     Checking hmac v0.13.0\n",
        "app-clippy>     Checking sha1 v0.11.0\n",
        "app-clippy>     Checking digest v0.11.3\n",
        "app-clippy>     Checking totp v0.1.0 (/build/source/totp)\n",
        "app-clippy>     Finished `dev` profile [unoptimized] target(s) in 2m 00s\n",
    );
    client
        .execute(
            "INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at) \
             SELECT id, 0, 'stderr', $1::bytea, 0, finished_at FROM jobs",
            &[&log.as_bytes()],
        )
        .await
        .unwrap();

    database::within(
        database::Budget::of(features::insights::suggest::SWEEP_ALL_TRANSACTIONS_MAX),
        features::insights::suggest::sweep_all_projects(
            &pool,
            features::insights::BaselineDays::DEFAULT,
        ),
    )
    .await
    .unwrap();
    let cards = database::within(
        database::Budget::of(1),
        features::insights::list_insights(
            &pool,
            Some(project_id),
            database::queries::insights::LIST_LIMIT_MAX_NZ,
        ),
    )
    .await
    .unwrap();
    assert_eq!(cards.len(), 1);
    let card = &cards[0];
    assert_eq!(card.fingerprint.as_ref().unwrap().as_str(), "metrics:cargo-cache-miss:clippy");
    assert!((card.rank_score.get() - 18.0).abs() < 1e-6);
    let summary = card.summary.as_ref().unwrap().as_str();
    assert!(summary.contains("2 of its 3 Cargo commands"), "{summary}");
    assert!(summary.contains("built 6 dependencies again"), "{summary}");
    let option = card.options.as_slice().iter().find(|option| option.recommended()).unwrap();
    assert!(option.title().ends_with("for these packages too"));
    assert!(option.tradeoffs().contains("`-p seal --lib`, `-p totp --lib`"));
    close.close();
}

#[tokio::test]
async fn sweep_expires_a_flaky_check_whose_runs_had_other_events_or_bases() {
    const COMMITS: u32 = 8;
    const PUSHES_WITHOUT_BASE: u32 = 3;

    let test_db = database::testing::test_database().await;
    let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(now - time::Duration::days(10)));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();
    let (project_id, worker_id) = seed_project_and_worker(&pool).await;
    *clock.lock().unwrap() = now;

    let check = database::types::JobName::try_from("lint").unwrap();
    let seed = |commit: u32, hours: i64, job_state| {
        let at = now - time::Duration::days(3) + time::Duration::hours(hours);
        database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: fixed_sha(commit),
            check_name: check.clone(),
            job_state,
            exit_code: Some(i32::from(job_state != database::types::JobState::Succeeded)),
            summary_markdown: None,
            created_at: at,
            started_at: at,
            finished_at: at + time::Duration::seconds(280),
        }
    };
    let push = |commit: u32| database::queries::performance::SeedTrigger::Push {
        base_sha: (commit >= PUSHES_WITHOUT_BASE).then(|| fixed_sha(100 + commit)),
    };
    let mut recorded = Vec::new();
    let mut push_passes = Vec::new();
    for commit in 0..COMMITS {
        recorded.push((seed(commit, 0, database::types::JobState::Failed), push(commit)));
        recorded.push((
            seed(commit, 1, database::types::JobState::Succeeded),
            database::queries::performance::SeedTrigger::PullRequest { base_sha: fixed_sha(200) },
        ));
        push_passes.push((seed(commit, 2, database::types::JobState::Succeeded), push(commit)));
    }
    let save = |runs: Vec<_>| {
        database::within(
            database::Budget::of(1),
            pool.write(async move |connection| {
                for (run, trigger) in &runs {
                    database::queries::performance::seed_triggered_run(connection, run, trigger)
                        .await?;
                }
                Ok(())
            }),
        )
    };
    save(recorded).await.unwrap();

    let (client, conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(conn);
    let open_id: i64 = client
        .query_one(
            "INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric, \
             scope_kind, scope_value, title, action, evidence_json, options_json, confidence, \
             rank_score, baseline_value, baseline_window_start, baseline_window_end, \
             baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs, \
             state, created_at, updated_at) \
             VALUES (uuidv7(), $1, 'metrics', 'metrics:flaky-check:lint', 'flaky_rate', 'check', \
             'lint', 'Stabilize flaky check lint', 'Diagnose lint', '{}', '[]', 0.5, 50, 0.065, \
             '2026-12-01', '2026-12-10', 123, 0.1, 7, 50, 'open', '2026-12-10', '2026-12-10') \
             RETURNING id",
            &[&*project_id],
        )
        .await
        .unwrap()
        .get(0);

    let sweep = || {
        database::within(
            database::Budget::of(features::insights::suggest::SWEEP_ALL_TRANSACTIONS_MAX),
            features::insights::suggest::sweep_all_projects(
                &pool,
                features::insights::BaselineDays::try_new(7).unwrap(),
            ),
        )
    };
    let list = |history| {
        database::within(
            database::Budget::of(1),
            features::insights::list_insights_filtered(
                &pool,
                None,
                None,
                history,
                None,
                database::queries::insights::LIST_LIMIT_MAX_NZ,
            ),
        )
    };
    let measure = || async {
        let outcome = database::within(
            database::Budget::of(1),
            features::insights::create_insight_for_project(
                &pool,
                &features::insights::CreateInsightInput {
                    project_slug: database::types::ProjectSlug::try_from("garimpo").unwrap(),
                    target: database::types::insights::InsightTarget::try_new(
                        database::types::insights::InsightMetric::FlakyRate,
                        database::types::insights::InsightScope::Check(check.clone()),
                    )
                    .unwrap(),
                    title: database::types::insights::InsightTitle::parse("Lint".to_owned())
                        .unwrap(),
                    action: database::types::insights::InsightAction::parse("Measure".to_owned())
                        .unwrap(),
                    github_issue_number: None,
                    baseline_days: features::insights::BaselineDays::try_new(7).unwrap(),
                    threshold_ratio: database::types::insights::ThresholdRatio::try_new(0.10)
                        .unwrap(),
                    reflect_window_days: database::types::insights::ReflectWindowDays::try_new(7)
                        .unwrap(),
                    reflect_min_runs: database::types::insights::ReflectMinRuns::try_new(50)
                        .unwrap(),
                },
            ),
        )
        .await
        .unwrap();
        let features::insights::CreateInsightOutcome::Created(insight) = outcome else {
            panic!("expected a measured insight");
        };
        (insight.baseline_value.get(), *insight.baseline_sample_count)
    };

    sweep().await.unwrap();
    assert_eq!(list(false).await.unwrap(), Vec::new());
    let history = list(true).await.unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(*history[0].id, open_id);
    assert!(history[0].expiry_reason.is_some());
    assert_eq!(measure().await, (0.0, 8));

    save(push_passes).await.unwrap();
    sweep().await.unwrap();
    let current = list(false).await.unwrap();
    let flaky = current.iter().find(|card| card.previous_insight_id.is_some()).unwrap();
    assert_eq!(flaky.previous_insight_id.map(|id| *id), Some(open_id));
    assert!((flaky.baseline_value.get() - 1.0).abs() < 1e-9);
    assert_eq!(measure().await, (1.0, 8));
    close.close();
}

#[tokio::test]
async fn repeated_sweeps_update_one_insight_for_each_crash_mutant_and_slow_check() {
    let test_db = database::testing::test_database().await;
    let base_now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(base_now - time::Duration::days(10)));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();

    let (project_id, worker_id) = seed_project_and_worker(&pool).await;
    *clock.lock().unwrap() = base_now;

    let check_slow = database::types::JobName::try_from("nix-flake-check").unwrap();
    let check_clippy = database::types::JobName::try_from("clippy").unwrap();
    let mut seeds = Vec::new();
    for i in 0_u32..7 {
        let at = base_now - time::Duration::days(i64::from(i) + 1);
        seeds.push(database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: fixed_sha(7000 + i),
            check_name: check_slow.clone(),
            job_state: database::types::JobState::Succeeded,
            exit_code: Some(0),
            summary_markdown: None,
            created_at: at,
            started_at: at + time::Duration::seconds(90),
            finished_at: at + time::Duration::seconds(810),
        });
    }
    let flaky_sha = fixed_sha(7100);
    for (offset, state) in
        [(0_i64, database::types::JobState::Failed), (10, database::types::JobState::Succeeded)]
    {
        let at = base_now - time::Duration::days(2) + time::Duration::minutes(offset);
        seeds.push(database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: flaky_sha,
            check_name: check_clippy.clone(),
            job_state: state,
            exit_code: Some(if state == database::types::JobState::Succeeded { 0 } else { 101 }),
            summary_markdown: None,
            created_at: at,
            started_at: at + time::Duration::seconds(5),
            finished_at: at + time::Duration::seconds(55),
        });
    }
    for i in 0_u32..3 {
        let at = base_now - time::Duration::days(3) + time::Duration::hours(i64::from(i));
        seeds.push(database::queries::performance::SeedCompletedRun {
            project_id,
            worker_id,
            head_sha: fixed_sha(7200 + i),
            check_name: check_clippy.clone(),
            job_state: database::types::JobState::Succeeded,
            exit_code: Some(0),
            summary_markdown: None,
            created_at: at,
            started_at: at + time::Duration::seconds(5),
            finished_at: at + time::Duration::seconds(50),
        });
    }

    let clippy_job_id: Option<database::types::JobId> = database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            let mut found = None;
            for seed in &seeds {
                let (_, job_id) =
                    database::queries::performance::seed_completed_run(connection, seed).await?;
                if seed.check_name == check_clippy
                    && seed.job_state == database::types::JobState::Succeeded
                {
                    found = Some(job_id);
                }
            }
            Ok(found)
        }),
    )
    .await
    .unwrap();

    let (client, pg_conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(pg_conn);

    let base_now_secs = f64::from(u32::try_from(base_now.unix_timestamp()).unwrap());
    let cargo_miss_log = concat!(
        "garimpo-clippy> copying cargo artifacts from /nix/store/abc-deps\n",
        "garimpo-clippy> + cargo clippy --workspace\n",
        "garimpo-clippy>    Compiling serde v1.0.230\n",
        "garimpo-clippy>    Compiling tokio v1.54.1\n",
        "garimpo-clippy>    Compiling hyper v1.6.0\n",
        "garimpo-clippy>    Compiling tonic v0.13.0\n",
        "garimpo-clippy>    Compiling diesel v2.3.14\n",
        "garimpo-clippy>     Finished `dev` profile [unoptimized] target(s) in 1m 35.0s\n",
    );
    client
        .execute(
            "INSERT INTO job_log_chunks (job_id, seq, stream, data, byte_offset, created_at) \
             VALUES ($1, 0, 'stderr', $2::bytea, 0, to_timestamp($3))",
            &[&*clippy_job_id.unwrap(), &cargo_miss_log.as_bytes(), &base_now_secs],
        )
        .await
        .unwrap();

    let fuzz_run_id: i64 = client
        .query_one(
            "INSERT INTO runs (public_id, project_id, trigger_event, ref_name, head_sha, actor, \
             state, version, priority, created_at, started_at, finished_at, updated_at) \
             VALUES (uuidv7(), $1, 'schedule', 'refs/heads/main', $2::text, 'lorenzolfm', \
             'failed', 1, 'low', to_timestamp($3), to_timestamp($3), to_timestamp($3), \
             to_timestamp($3)) RETURNING id",
            &[&*project_id, &fixed_sha(8001).as_str(), &base_now_secs],
        )
        .await
        .unwrap()
        .get(0);
    let fuzz_job_id: i64 = client
        .query_one(
            "INSERT INTO jobs (public_id, run_id, name, kind, depends_on, required_arch, \
             required_labels, spec_json, state, attempt, max_attempts, worker_id, lease_id, \
             summary_json, created_at, started_at, finished_at, updated_at) \
             VALUES (uuidv7(), $1, 'fuzz:cbor_reader', 'fuzz', ARRAY[]::text[], 'x86_64', \
             ARRAY[]::text[], '{\"target\":\"cbor_reader\"}'::jsonb, 'crashed', 1, 1, $2, 1, \
             '{\"target\":\"cbor_reader\",\"crash_count\":1}'::jsonb, to_timestamp($3), \
             to_timestamp($3), to_timestamp($3), to_timestamp($3)) RETURNING id",
            &[&fuzz_run_id, &*worker_id, &base_now_secs],
        )
        .await
        .unwrap()
        .get(0);
    client
        .execute(
            "INSERT INTO job_artifacts (public_id, job_id, kind, relative_path, size_bytes, \
             sha256, metadata_json, created_at) \
             VALUES (uuidv7(), $1, 'crash', 'crashes/crash-cbor-01', 16, decode(repeat('ab', 32), \
             'hex'), '{\"target\":\"cbor_reader\",\"kind\":\"crash\",\"signature\":\"cbor:oob\",\
             \"error_summary\":\"slice index out of bounds\"}'::jsonb, to_timestamp($2))",
            &[&fuzz_job_id, &base_now_secs],
        )
        .await
        .unwrap();

    let mutation_report = serde_json::json!({
        "caught": 4,
        "unviable": 0,
        "timeout": 0,
        "baseline_failed": false,
        "missed_mutants": [
            {
                "package": "database",
                "file": "database/src/queries/insights.rs",
                "span": {"start": {"line": 42, "column": 5}, "end": {"line": 42, "column": 6}},
                "function_name": "check_bounds",
                "replacement": "replace > with >=",
                "genre": null,
                "diff_path": null,
                "diff": null
            },
            {
                "package": "database",
                "file": "database/src/queries/insights.rs",
                "span": {"start": {"line": 68, "column": 9}, "end": {"line": 68, "column": 11}},
                "function_name": "check_bounds",
                "replacement": "replace && with ||",
                "genre": null,
                "diff_path": null,
                "diff": null
            },
            {
                "package": "database",
                "file": "database/src/queries/insights.rs",
                "span": {"start": {"line": 91, "column": 12}, "end": {"line": 91, "column": 13}},
                "function_name": "check_bounds",
                "replacement": "delete !",
                "genre": null,
                "diff_path": null,
                "diff": null
            }
        ]
    });
    let mutation_bytes = serde_json::to_vec(&mutation_report).unwrap();
    let mut_run_id: i64 = client
        .query_one(
            "INSERT INTO runs (public_id, project_id, trigger_event, ref_name, head_sha, actor, \
             state, version, priority, created_at, started_at, finished_at, updated_at) \
             VALUES (uuidv7(), $1, 'schedule', 'refs/heads/main', $2::text, 'lorenzolfm', \
             'succeeded', 1, 'low', to_timestamp($3), to_timestamp($3), to_timestamp($3), \
             to_timestamp($3)) RETURNING id",
            &[&*project_id, &fixed_sha(8002).as_str(), &base_now_secs],
        )
        .await
        .unwrap()
        .get(0);
    let mut_job_id: i64 = client
        .query_one(
            "INSERT INTO jobs (public_id, run_id, name, kind, depends_on, required_arch, \
             required_labels, spec_json, state, attempt, max_attempts, worker_id, lease_id, \
             summary_json, created_at, started_at, finished_at, updated_at) \
             VALUES (uuidv7(), $1, 'mutation:database', 'mutation', ARRAY[]::text[], 'x86_64', \
             ARRAY[]::text[], '{}'::jsonb, 'succeeded', 1, 1, $2, 1, \
             '{\"report_path\":\"mutants/report.json\",\"tested\":7,\"total\":7}'::jsonb, \
             to_timestamp($3), to_timestamp($3), to_timestamp($3), to_timestamp($3)) RETURNING id",
            &[&mut_run_id, &*worker_id, &base_now_secs],
        )
        .await
        .unwrap()
        .get(0);
    let mut_art_id: i64 = client
        .query_one(
            "INSERT INTO job_artifacts (public_id, job_id, kind, relative_path, size_bytes, \
             sha256, metadata_json, created_at) \
             VALUES (uuidv7(), $1, 'mutation_report', 'mutants/report.json', $2::bigint, \
             decode(repeat('cd', 32), 'hex'), '{}'::jsonb, to_timestamp($3)) RETURNING id",
            &[&mut_job_id, &i64::try_from(mutation_bytes.len()).unwrap(), &base_now_secs],
        )
        .await
        .unwrap()
        .get(0);
    client
        .execute(
            "INSERT INTO job_artifact_payloads (artifact_id, content) VALUES ($1, $2)",
            &[&mut_art_id, &mutation_bytes],
        )
        .await
        .unwrap();

    let first_sweep = match database::within(
        database::Budget::of(features::insights::suggest::SWEEP_PROJECT_TRANSACTIONS_MAX),
        features::insights::suggest::sweep_project_suggestions(
            &pool,
            project_id,
            features::insights::BaselineDays::DEFAULT,
        ),
    )
    .await
    .unwrap()
    {
        features::insights::suggest::SweepProjectOutcome::Swept(summary) => summary,
        features::insights::suggest::SweepProjectOutcome::ProjectNotFound => {
            panic!("project exists")
        },
    };
    assert_eq!(first_sweep.created, 3, "a crash, a mutant and a slow check: {first_sweep:?}");
    assert_eq!(first_sweep.updated, 0);

    let second_sweep = match database::within(
        database::Budget::of(features::insights::suggest::SWEEP_PROJECT_TRANSACTIONS_MAX),
        features::insights::suggest::sweep_project_suggestions(
            &pool,
            project_id,
            features::insights::BaselineDays::DEFAULT,
        ),
    )
    .await
    .unwrap()
    {
        features::insights::suggest::SweepProjectOutcome::Swept(summary) => summary,
        features::insights::suggest::SweepProjectOutcome::ProjectNotFound => {
            panic!("project exists")
        },
    };
    assert_eq!(second_sweep.created, 0);
    assert_eq!(second_sweep.updated, first_sweep.created);

    let all_insights = database::within(
        database::Budget::of(1),
        features::insights::list_insights(
            &pool,
            Some(project_id),
            database::queries::insights::LIST_LIMIT_MAX_NZ,
        ),
    )
    .await
    .unwrap();
    let kinds: std::collections::BTreeSet<_> =
        all_insights.iter().map(|insight| insight.signal_kind).collect();
    let own = [
        database::types::insights::InsightSignalKind::Fuzz,
        database::types::insights::InsightSignalKind::Mutation,
        database::types::insights::InsightSignalKind::Metrics,
    ];
    assert_eq!(kinds, own.into());
    for insight in &all_insights {
        assert!((2..=3).contains(&insight.options.as_slice().len()));
        assert_ne!(insight.evidence.summary(), "");
    }
    let top_one = database::within(
        database::Budget::of(1),
        features::insights::list_insights(
            &pool,
            Some(project_id),
            std::num::NonZeroU16::new(1).unwrap(),
        ),
    )
    .await
    .unwrap();
    assert_eq!(top_one.len(), 1);
    assert_eq!(top_one[0].id, all_insights[0].id);

    let slowest_insight = all_insights
        .iter()
        .find(|i| {
            i.fingerprint
                .as_ref()
                .is_some_and(|fp| fp.as_str() == "metrics:slowest-check:nix-flake-check")
        })
        .expect("slowest check suggestion present");

    let opener = RecordingIssueOpener {
        opened: std::sync::Mutex::new(Vec::new()),
        next_number: std::sync::atomic::AtomicI32::new(456),
    };
    let handoff = database::within(
        database::Budget::of(2),
        features::insights::handoff_insight_to_github(
            &pool,
            Some(&opener),
            slowest_insight.id,
            Some(0),
        ),
    )
    .await
    .unwrap();
    let features::insights::HandoffInsightOutcome::Filed {
        insight: filed,
        issue_number,
        issue_url,
    } = handoff
    else {
        panic!("expected Filed outcome, got {handoff:?}");
    };
    assert_eq!(*issue_number, 456);
    assert_eq!(issue_url, "https://github.com/lorenzolfm/garimpo/issues/456");
    assert_eq!(filed.lifecycle.github_issue_number(), Some(issue_number));
    assert_eq!(
        filed.chosen_option.as_ref().map(database::types::insights::InsightTitle::as_str),
        Some(slowest_insight.options.as_slice()[0].title())
    );
    {
        let recorded = opener.opened.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert!(recorded[0].1.contains("## Why"));
        assert!(recorded[0].1.contains("## Scope"));
        assert!(recorded[0].1.contains("## Evidence"));
        assert!(recorded[0].1.contains("## Chosen Option"));
        assert!(recorded[0].1.contains("## Acceptance"));
        assert!(!recorded[0].1.contains("](/performance"));
        assert!(recorded[0].1.contains("`/performance?project=garimpo&check=nix-flake-check`"));
        assert!(recorded[0].2.contains(&"garimpo-insight".to_owned()));
        assert!(recorded[0].2.contains(&"signal:metrics".to_owned()));
    }

    let closed_at = base_now + time::Duration::hours(2);
    let mut states = std::collections::BTreeMap::new();
    states.insert(456, features::insights::IssueState::Closed { closed_at });
    let fetcher = FakeIssueFetcher { states };
    *clock.lock().unwrap() = closed_at + time::Duration::days(1);
    let reflect_track = database::within(
        database::Budget::of(features::insights::REFLECT_TRANSACTIONS_MAX),
        features::insights::reflect_once(&pool, Some(&fetcher)),
    )
    .await
    .unwrap();
    assert_eq!(reflect_track.started_tracking, 1);

    let to_dismiss = all_insights
        .iter()
        .find(|i| i.signal_kind == database::types::insights::InsightSignalKind::Mutation)
        .expect("mutation suggestion present");
    let dismissed = database::within(
        database::Budget::of(1),
        features::insights::dismiss_insight(&pool, to_dismiss.id),
    )
    .await
    .unwrap();
    assert!(matches!(dismissed, features::insights::DismissInsightOutcome::Dismissed(_)));

    let visible_after_dismiss = database::within(
        database::Budget::of(1),
        features::insights::list_insights(
            &pool,
            Some(project_id),
            database::queries::insights::LIST_LIMIT_MAX_NZ,
        ),
    )
    .await
    .unwrap();
    assert!(visible_after_dismiss.iter().all(|i| i.id != to_dismiss.id));

    let with_dismissed = database::within(
        database::Budget::of(1),
        features::insights::list_insights_filtered(
            &pool,
            Some(project_id),
            Some(database::types::insights::InsightSignalKind::Mutation),
            true,
            None,
            database::queries::insights::LIST_LIMIT_MAX_NZ,
        ),
    )
    .await
    .unwrap();
    assert_eq!(with_dismissed.len(), 1);
    assert_eq!(
        with_dismissed[0].lifecycle.state(),
        database::types::insights::InsightState::Dismissed
    );

    let third_sweep = match database::within(
        database::Budget::of(features::insights::suggest::SWEEP_PROJECT_TRANSACTIONS_MAX),
        features::insights::suggest::sweep_project_suggestions(
            &pool,
            project_id,
            features::insights::BaselineDays::DEFAULT,
        ),
    )
    .await
    .unwrap()
    {
        features::insights::suggest::SweepProjectOutcome::Swept(summary) => summary,
        features::insights::suggest::SweepProjectOutcome::ProjectNotFound => {
            panic!("project exists")
        },
    };
    assert_eq!(third_sweep.created, 0);
    assert!(third_sweep.skipped >= 2);

    close.close();
}

#[tokio::test]
async fn mutation_cluster_insights_deduplicate_exclude_cosmetic_and_reflect_improved() {
    let test_db = database::testing::test_database().await;
    let base_now = time::OffsetDateTime::from_unix_timestamp(1_797_300_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(base_now - time::Duration::days(5)));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();

    let (project_id, worker_id) = seed_project_and_worker(&pool).await;
    *clock.lock().unwrap() = base_now;

    let (client, pg_conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(pg_conn);

    let insert_mutation_report = |run_sha: u32,
                                  at: time::OffsetDateTime,
                                  report: serde_json::Value| {
        let client_ref = &client;
        async move {
            let bytes = serde_json::to_vec(&report).unwrap();
            let tested = i64::try_from(
                report["caught"].as_u64().unwrap()
                    + report["unviable"].as_u64().unwrap()
                    + report["timeout"].as_u64().unwrap()
                    + u64::try_from(report["missed_mutants"].as_array().unwrap().len()).unwrap(),
            )
            .unwrap();
            let at_secs = f64::from(u32::try_from(at.unix_timestamp()).unwrap());
            let run_id: i64 = client_ref
                .query_one(
                    "INSERT INTO runs (public_id, project_id, trigger_event, ref_name, head_sha, \
                     actor, state, version, priority, created_at, started_at, finished_at, \
                     updated_at) VALUES (uuidv7(), $1, 'schedule', 'refs/heads/main', $2::text, \
                     'lorenzolfm', 'succeeded', 1, 'low', to_timestamp($3), to_timestamp($3), \
                     to_timestamp($3), to_timestamp($3)) RETURNING id",
                    &[&*project_id, &fixed_sha(run_sha).as_str(), &at_secs],
                )
                .await
                .unwrap()
                .get(0);
            let summary_json = serde_json::json!({
                "report_path": "mutants/report.json",
                "tested": tested,
                "total": tested,
            })
            .to_string();
            let job_id: i64 = client_ref
                .query_one(
                    "INSERT INTO jobs (public_id, run_id, name, kind, depends_on, required_arch, \
                     required_labels, spec_json, state, attempt, max_attempts, worker_id, \
                     lease_id, summary_json, created_at, started_at, finished_at, updated_at) \
                     VALUES (uuidv7(), $1, 'mutation:workspace', 'mutation', ARRAY[]::text[], \
                     'x86_64', ARRAY[]::text[], '{}'::jsonb, 'succeeded', 1, 1, $2, 1, \
                     $3::text::jsonb, to_timestamp($4), to_timestamp($4), to_timestamp($4), \
                     to_timestamp($4)) RETURNING id",
                    &[&run_id, &*worker_id, &summary_json, &at_secs],
                )
                .await
                .unwrap()
                .get(0);
            let art_id: i64 = client_ref
                .query_one(
                    "INSERT INTO job_artifacts (public_id, job_id, kind, relative_path, \
                     size_bytes, sha256, metadata_json, created_at) VALUES (uuidv7(), $1, \
                     'mutation_report', 'mutants/report.json', $2::bigint, \
                     decode(repeat('ef', 32), 'hex'), '{}'::jsonb, to_timestamp($3)) RETURNING id",
                    &[&job_id, &i64::try_from(bytes.len()).unwrap(), &at_secs],
                )
                .await
                .unwrap()
                .get(0);
            client_ref
                .execute(
                    "INSERT INTO job_artifact_payloads (artifact_id, content) VALUES ($1, $2)",
                    &[&art_id, &bytes],
                )
                .await
                .unwrap();
        }
    };

    let make_mutant = |pkg: &str, file: &str, line: u32, func: &str, repl: &str, diff: &str| {
        serde_json::json!({
            "package": pkg,
            "file": file,
            "span": {"start": {"line": line, "column": 5}, "end": {"line": line, "column": 10}},
            "function_name": func,
            "replacement": repl,
            "genre": "BinaryOperator",
            "diff_path": null,
            "diff": diff
        })
    };

    let initial_report = serde_json::json!({
        "caught": 20,
        "unviable": 0,
        "timeout": 0,
        "baseline_failed": false,
        "missed_mutants": [
            make_mutant(
                "seal",
                "seal/src/lib.rs",
                20,
                "verify_tag",
                "replace == with !=",
                "-a == b\n+a != b"
            ),
            make_mutant(
                "seal",
                "seal/src/lib.rs",
                24,
                "verify_tag",
                "replace < with <=",
                "-a < b\n+a <= b"
            ),
            make_mutant(
                "seal",
                "seal/src/lib.rs",
                28,
                "verify_tag",
                "delete !",
                "-!ok\n+ok"
            ),
            make_mutant(
                "seal",
                "seal/src/lib.rs",
                32,
                "verify_tag",
                "replace && with ||",
                "-a && b\n+a || b"
            ),
            make_mutant(
                "seal",
                "seal/src/lib.rs",
                36,
                "verify_tag",
                "replace + with -",
                "-a + b\n+a - b"
            ),
            make_mutant(
                "seal",
                "seal/src/lib.rs",
                40,
                "verify_tag",
                "replace () with ()",
                "-tracing::warn!(\"tag mismatch\");\n+();"
            ),
            make_mutant(
                "database",
                "database/src/queries/insights.rs",
                50,
                "check_bounds",
                "replace > with >=",
                "-a > b\n+a >= b"
            ),
            make_mutant(
                "database",
                "database/src/queries/insights.rs",
                55,
                "check_bounds",
                "replace && with ||",
                "-a && b\n+a || b"
            ),
            make_mutant(
                "database",
                "database/src/queries/insights.rs",
                60,
                "check_bounds",
                "delete !",
                "-!valid\n+valid"
            ),
            make_mutant(
                "database",
                "database/src/error.rs",
                12,
                "<impl std::fmt::Display for Error>::fmt",
                "replace fmt with Ok(Default::default())",
                "-write!(f, \"err\")\n+Ok(Default::default())"
            ),
            make_mutant(
                "database",
                "database/src/error.rs",
                18,
                "<impl std::fmt::Display for Error>::fmt",
                "replace fmt with Ok(Default::default())",
                "-write!(f, \"err2\")\n+Ok(Default::default())"
            ),
            make_mutant(
                "database",
                "database/src/error.rs",
                24,
                "<impl std::fmt::Display for Error>::fmt",
                "replace fmt with Ok(Default::default())",
                "-write!(f, \"err3\")\n+Ok(Default::default())"
            ),
        ]
    });
    insert_mutation_report(9100, base_now - time::Duration::hours(1), initial_report).await;

    let sweep = match database::within(
        database::Budget::of(features::insights::suggest::SWEEP_PROJECT_TRANSACTIONS_MAX),
        features::insights::suggest::sweep_project_suggestions(
            &pool,
            project_id,
            features::insights::BaselineDays::DEFAULT,
        ),
    )
    .await
    .unwrap()
    {
        features::insights::suggest::SweepProjectOutcome::Swept(summary) => summary,
        features::insights::suggest::SweepProjectOutcome::ProjectNotFound => {
            panic!("project exists")
        },
    };
    assert_eq!(sweep.created, 2);

    let repeat_sweep = match database::within(
        database::Budget::of(features::insights::suggest::SWEEP_PROJECT_TRANSACTIONS_MAX),
        features::insights::suggest::sweep_project_suggestions(
            &pool,
            project_id,
            features::insights::BaselineDays::DEFAULT,
        ),
    )
    .await
    .unwrap()
    {
        features::insights::suggest::SweepProjectOutcome::Swept(summary) => summary,
        features::insights::suggest::SweepProjectOutcome::ProjectNotFound => {
            panic!("project exists")
        },
    };
    assert_eq!(repeat_sweep.created, 0);
    assert_eq!(repeat_sweep.updated, 2);

    let insights = database::within(
        database::Budget::of(1),
        features::insights::list_insights_filtered(
            &pool,
            Some(project_id),
            Some(database::types::insights::InsightSignalKind::Mutation),
            false,
            None,
            database::queries::insights::LIST_LIMIT_MAX_NZ,
        ),
    )
    .await
    .unwrap();
    assert_eq!(insights.len(), 2);

    let seal_insight = &insights[0];
    assert!(
        seal_insight.title.as_str().ends_with("miss 5 changes in verify_tag of seal/src/lib.rs")
    );
    assert_eq!(
        seal_insight.target.metric(),
        database::types::insights::InsightMetric::MutationClusterSurvivors
    );
    assert!((seal_insight.baseline_value.get() - 5.0).abs() < 1e-6);
    assert_eq!(seal_insight.options.as_slice().len(), 3);
    assert!(seal_insight.options.as_slice()[0].recommended());
    assert!(seal_insight.options.as_slice()[0].title().starts_with("Add a test"));
    assert!(seal_insight.options.as_slice()[1].title().starts_with("Remove the code"));
    assert!(seal_insight.options.as_slice()[2].title().starts_with("Exclude"));

    let db_insight = &insights[1];
    assert!(db_insight.title.as_str().ends_with("miss 3 changes in check_bounds of insights.rs"));
    assert!((db_insight.baseline_value.get() - 3.0).abs() < 1e-6);

    let opener = RecordingIssueOpener {
        opened: std::sync::Mutex::new(Vec::new()),
        next_number: std::sync::atomic::AtomicI32::new(701),
    };
    let filed = database::within(
        database::Budget::of(2),
        features::insights::handoff_insight_to_github(
            &pool,
            Some(&opener),
            seal_insight.id,
            Some(0),
        ),
    )
    .await
    .unwrap();
    assert!(matches!(filed, features::insights::HandoffInsightOutcome::Filed { .. }));

    let closed_at = base_now + time::Duration::hours(2);
    let mut issue_states = std::collections::BTreeMap::new();
    issue_states.insert(701, features::insights::IssueState::Closed { closed_at });
    let fetcher = FakeIssueFetcher { states: issue_states };

    let ci_only_at = closed_at + time::Duration::hours(12);
    let ci_seed = database::queries::performance::SeedCompletedRun {
        project_id,
        worker_id,
        head_sha: fixed_sha(9101),
        check_name: database::types::JobName::try_from("clippy").unwrap(),
        job_state: database::types::JobState::Succeeded,
        exit_code: Some(0),
        summary_markdown: None,
        created_at: ci_only_at,
        started_at: ci_only_at,
        finished_at: ci_only_at + time::Duration::seconds(30),
    };
    database::within(
        database::Budget::of(1),
        pool.write(async move |connection| {
            let _ =
                database::queries::performance::seed_completed_run(connection, &ci_seed).await?;
            Ok(())
        }),
    )
    .await
    .unwrap();

    *clock.lock().unwrap() = closed_at + time::Duration::days(2);
    let before_followup = database::within(
        database::Budget::of(features::insights::REFLECT_TRANSACTIONS_MAX),
        features::insights::reflect_once(&pool, Some(&fetcher)),
    )
    .await
    .unwrap();
    assert_eq!(before_followup.started_tracking, 1);
    assert_eq!(before_followup.evaluated, 0);

    let followup_report = serde_json::json!({
        "caught": 25,
        "unviable": 0,
        "timeout": 0,
        "baseline_failed": false,
        "missed_mutants": [
            make_mutant(
                "database",
                "database/src/queries/insights.rs",
                50,
                "check_bounds",
                "replace > with >=",
                "-a > b\n+a >= b"
            ),
            make_mutant(
                "database",
                "database/src/queries/insights.rs",
                55,
                "check_bounds",
                "replace && with ||",
                "-a && b\n+a || b"
            ),
            make_mutant(
                "database",
                "database/src/queries/insights.rs",
                60,
                "check_bounds",
                "delete !",
                "-!valid\n+valid"
            ),
        ]
    });
    insert_mutation_report(9102, closed_at + time::Duration::days(2), followup_report).await;

    *clock.lock().unwrap() = closed_at + time::Duration::days(2) + time::Duration::minutes(5);
    let after_followup = database::within(
        database::Budget::of(features::insights::REFLECT_TRANSACTIONS_MAX),
        features::insights::reflect_once(&pool, Some(&fetcher)),
    )
    .await
    .unwrap();
    assert_eq!(after_followup.evaluated, 1);

    let reflected = database::within(
        database::Budget::of(1),
        features::insights::list_insights_filtered(
            &pool,
            Some(project_id),
            Some(database::types::insights::InsightSignalKind::Mutation),
            true,
            None,
            database::queries::insights::LIST_LIMIT_MAX_NZ,
        ),
    )
    .await
    .unwrap();
    let updated_seal = reflected.into_iter().find(|item| item.id == seal_insight.id).unwrap();
    assert_eq!(updated_seal.lifecycle.state(), database::types::insights::InsightState::Improved);
    let eval = updated_seal.lifecycle.evaluation().expect("evaluation recorded");
    assert!((eval.result_value().get() - 0.0).abs() < 1e-6);

    close.close();
}

#[tokio::test]
async fn sharded_mutation_insights_aggregate_all_shards_and_wait_for_full_cycle() {
    let test_db = database::testing::test_database().await;
    let base_now = time::OffsetDateTime::from_unix_timestamp(1_797_400_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(base_now - time::Duration::days(5)));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();

    let (project_id, worker_id) = seed_project_and_worker(&pool).await;
    *clock.lock().unwrap() = base_now;

    let (client, pg_conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(pg_conn);

    let make_mutant = |file: &str, line: u32, fn_name: &str, replacement: &str, diff: &str| {
        serde_json::json!({
            "package": "seal",
            "file": file,
            "span": {"start": {"line": line, "column": 5}, "end": {"line": line, "column": 10}},
            "function_name": fn_name,
            "replacement": replacement,
            "genre": "BinaryOperator",
            "diff_path": null,
            "diff": diff
        })
    };

    let insert_job = |run_sha: u32,
                      name: &'static str,
                      spec_json: serde_json::Value,
                      created_at: time::OffsetDateTime,
                      finished_at: time::OffsetDateTime,
                      report: serde_json::Value| {
        let client_ref = &client;
        async move {
            let bytes = serde_json::to_vec(&report).unwrap();
            let tested = i64::try_from(
                report["caught"].as_u64().unwrap()
                    + report["unviable"].as_u64().unwrap()
                    + report["timeout"].as_u64().unwrap()
                    + u64::try_from(report["missed_mutants"].as_array().unwrap().len()).unwrap(),
            )
            .unwrap();
            let created_secs = f64::from(u32::try_from(created_at.unix_timestamp()).unwrap());
            let finished_secs = f64::from(u32::try_from(finished_at.unix_timestamp()).unwrap());
            let run_id: i64 = client_ref
                .query_one(
                    "INSERT INTO runs (public_id, project_id, trigger_event, ref_name, head_sha, \
                     actor, state, version, priority, created_at, started_at, finished_at, \
                     updated_at) VALUES (uuidv7(), $1, 'schedule', 'refs/heads/main', $2::text, \
                     'lorenzolfm', 'succeeded', 1, 'low', to_timestamp($3), to_timestamp($3), \
                     to_timestamp($4), to_timestamp($4)) RETURNING id",
                    &[&*project_id, &fixed_sha(run_sha).as_str(), &created_secs, &finished_secs],
                )
                .await
                .unwrap()
                .get(0);
            let summary_json = serde_json::json!({
                "report_path": "mutants/report.json",
                "tested": tested,
                "total": tested,
            })
            .to_string();
            let spec_text = spec_json.to_string();
            let job_id: i64 = client_ref
                .query_one(
                    "INSERT INTO jobs (public_id, run_id, name, kind, depends_on, required_arch, \
                     required_labels, spec_json, state, attempt, max_attempts, worker_id, \
                     lease_id, summary_json, created_at, started_at, finished_at, updated_at) \
                     VALUES (uuidv7(), $1, $2::text, 'mutation', ARRAY[]::text[], 'x86_64', \
                     ARRAY[]::text[], $3::text::jsonb, 'succeeded', 1, 1, $4, 1, \
                     $5::text::jsonb, to_timestamp($6), to_timestamp($6), to_timestamp($7), \
                     to_timestamp($7)) RETURNING id",
                    &[
                        &run_id,
                        &name,
                        &spec_text,
                        &*worker_id,
                        &summary_json,
                        &created_secs,
                        &finished_secs,
                    ],
                )
                .await
                .unwrap()
                .get(0);
            let art_id: i64 = client_ref
                .query_one(
                    "INSERT INTO job_artifacts (public_id, job_id, kind, relative_path, \
                     size_bytes, sha256, metadata_json, created_at) VALUES (uuidv7(), $1, \
                     'mutation_report', 'mutants/report.json', $2::bigint, decode(repeat('bb', \
                     32), 'hex'), '{}'::jsonb, to_timestamp($3)) RETURNING id",
                    &[&job_id, &i64::try_from(bytes.len()).unwrap(), &finished_secs],
                )
                .await
                .unwrap()
                .get(0);
            client_ref
                .execute(
                    "INSERT INTO job_artifact_payloads (artifact_id, content) VALUES ($1, $2)",
                    &[&art_id, &bytes],
                )
                .await
                .unwrap();
        }
    };

    insert_job(
        9201,
        "mutation:workspace",
        serde_json::json!({"shard_index": 0, "shard_count": 2}),
        base_now - time::Duration::days(1),
        base_now - time::Duration::days(1),
        serde_json::json!({
            "caught": 5,
            "unviable": 0,
            "timeout": 0,
            "baseline_failed": false,
            "missed_mutants": [
                make_mutant(
                    "seal/src/lib.rs",
                    10,
                    "open",
                    "replace == with !=",
                    "-a == b\n+a != b",
                ),
                make_mutant("seal/src/lib.rs", 12, "open", "replace < with <=", "-a < b\n+a <= b"),
            ]
        }),
    )
    .await;
    insert_job(
        9202,
        "mutation:workspace",
        serde_json::json!({"shard_index": 1, "shard_count": 2}),
        base_now - time::Duration::hours(2),
        base_now - time::Duration::hours(2),
        serde_json::json!({
            "caught": 5,
            "unviable": 0,
            "timeout": 0,
            "baseline_failed": false,
            "missed_mutants": [
                make_mutant("seal/src/lib.rs", 20, "open", "delete !", "-!ok\n+ok"),
                make_mutant(
                    "seal/src/lib.rs",
                    24,
                    "open",
                    "replace && with ||",
                    "-a && b\n+a || b",
                ),
            ]
        }),
    )
    .await;

    let sweep = database::within(
        database::Budget::of(features::insights::suggest::SWEEP_PROJECT_TRANSACTIONS_MAX),
        features::insights::suggest::sweep_project_suggestions(
            &pool,
            project_id,
            features::insights::BaselineDays::DEFAULT,
        ),
    )
    .await
    .unwrap();
    assert!(matches!(sweep, features::insights::suggest::SweepProjectOutcome::Swept(_)));

    let insights = database::within(
        database::Budget::of(1),
        features::insights::list_insights_filtered(
            &pool,
            Some(project_id),
            Some(database::types::insights::InsightSignalKind::Mutation),
            false,
            None,
            database::queries::insights::LIST_LIMIT_MAX_NZ,
        ),
    )
    .await
    .unwrap();
    assert_eq!(insights.len(), 1);
    let insight = &insights[0];
    assert!((insight.baseline_value.get() - 4.0).abs() < 1e-6);

    let opener = RecordingIssueOpener {
        opened: std::sync::Mutex::new(Vec::new()),
        next_number: std::sync::atomic::AtomicI32::new(711),
    };
    let filed = database::within(
        database::Budget::of(2),
        features::insights::handoff_insight_to_github(&pool, Some(&opener), insight.id, Some(0)),
    )
    .await
    .unwrap();
    assert!(matches!(filed, features::insights::HandoffInsightOutcome::Filed { .. }));

    let closed_at = base_now + time::Duration::hours(1);
    let mut issue_states = std::collections::BTreeMap::new();
    issue_states.insert(711, features::insights::IssueState::Closed { closed_at });
    let fetcher = FakeIssueFetcher { states: issue_states };

    insert_job(
        9203,
        "mutation:fast",
        serde_json::json!({}),
        closed_at - time::Duration::minutes(30),
        closed_at + time::Duration::minutes(10),
        serde_json::json!({
            "caught": 10,
            "unviable": 0,
            "timeout": 0,
            "baseline_failed": false,
            "missed_mutants": [
                make_mutant(
                    "seal/src/lib.rs",
                    10,
                    "open",
                    "replace == with !=",
                    "-a == b\n+a != b",
                ),
                make_mutant("seal/src/lib.rs", 12, "open", "replace < with <=", "-a < b\n+a <= b"),
                make_mutant("seal/src/lib.rs", 20, "open", "delete !", "-!ok\n+ok"),
                make_mutant(
                    "seal/src/lib.rs",
                    24,
                    "open",
                    "replace && with ||",
                    "-a && b\n+a || b",
                ),
            ]
        }),
    )
    .await;

    insert_job(
        9204,
        "mutation:fast",
        serde_json::json!({}),
        closed_at + time::Duration::hours(2),
        closed_at + time::Duration::hours(3),
        serde_json::json!({
            "caught": 10,
            "unviable": 0,
            "timeout": 0,
            "baseline_failed": false,
            "missed_mutants": []
        }),
    )
    .await;
    insert_job(
        9205,
        "mutation:workspace",
        serde_json::json!({"shard_index": 0, "shard_count": 2}),
        closed_at + time::Duration::days(1),
        closed_at + time::Duration::days(1) + time::Duration::minutes(10),
        serde_json::json!({
            "caught": 10,
            "unviable": 0,
            "timeout": 0,
            "baseline_failed": false,
            "missed_mutants": []
        }),
    )
    .await;

    *clock.lock().unwrap() = closed_at + time::Duration::days(2);
    let partial_reflect = database::within(
        database::Budget::of(features::insights::REFLECT_TRANSACTIONS_MAX),
        features::insights::reflect_once(&pool, Some(&fetcher)),
    )
    .await
    .unwrap();
    assert_eq!(partial_reflect.started_tracking, 1);
    assert_eq!(partial_reflect.evaluated, 0);

    insert_job(
        9206,
        "mutation:workspace",
        serde_json::json!({"shard_index": 1, "shard_count": 2}),
        closed_at + time::Duration::days(2) + time::Duration::hours(1),
        closed_at + time::Duration::days(2) + time::Duration::hours(2),
        serde_json::json!({
            "caught": 10,
            "unviable": 0,
            "timeout": 0,
            "baseline_failed": false,
            "missed_mutants": []
        }),
    )
    .await;

    *clock.lock().unwrap() = closed_at + time::Duration::days(2) + time::Duration::hours(3);
    let full_reflect = database::within(
        database::Budget::of(features::insights::REFLECT_TRANSACTIONS_MAX),
        features::insights::reflect_once(&pool, Some(&fetcher)),
    )
    .await
    .unwrap();
    assert_eq!(full_reflect.evaluated, 1);

    let after_eval = database::within(
        database::Budget::of(1),
        features::insights::list_insights_filtered(
            &pool,
            Some(project_id),
            Some(database::types::insights::InsightSignalKind::Mutation),
            true,
            None,
            database::queries::insights::LIST_LIMIT_MAX_NZ,
        ),
    )
    .await
    .unwrap();
    assert_eq!(after_eval[0].lifecycle.state(), database::types::insights::InsightState::Improved);

    let recheck_base = closed_at + time::Duration::days(10);
    insert_job(
        9207,
        "mutation:fast",
        serde_json::json!({}),
        recheck_base - time::Duration::days(3),
        recheck_base - time::Duration::days(3),
        serde_json::json!({
            "caught": 10,
            "unviable": 0,
            "timeout": 0,
            "baseline_failed": false,
            "missed_mutants": []
        }),
    )
    .await;
    insert_job(
        9208,
        "mutation:workspace",
        serde_json::json!({"shard_index": 0, "shard_count": 2}),
        recheck_base - time::Duration::days(3),
        recheck_base - time::Duration::days(3),
        serde_json::json!({
            "caught": 10,
            "unviable": 0,
            "timeout": 0,
            "baseline_failed": false,
            "missed_mutants": []
        }),
    )
    .await;
    insert_job(
        9209,
        "mutation:workspace",
        serde_json::json!({"shard_index": 1, "shard_count": 2}),
        recheck_base - time::Duration::days(2),
        recheck_base - time::Duration::days(2),
        serde_json::json!({
            "caught": 10,
            "unviable": 0,
            "timeout": 0,
            "baseline_failed": false,
            "missed_mutants": []
        }),
    )
    .await;

    *clock.lock().unwrap() = recheck_base;
    let recheck = database::within(
        database::Budget::of(features::insights::REFLECT_TRANSACTIONS_MAX),
        features::insights::reflect_once(&pool, Some(&fetcher)),
    )
    .await
    .unwrap();
    assert_eq!(recheck.rechecked, 1);
    assert_eq!(recheck.regressed, 0);

    close.close();
}

#[tokio::test]
async fn create_mutation_insight_sets_mutation_signal_kind() {
    let test_db = database::testing::test_database().await;
    let t0 = time::OffsetDateTime::from_unix_timestamp(1_797_000_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(t0));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();

    let (project_id, _worker_id) = seed_project_and_worker(&pool).await;
    let project_slug = database::types::ProjectSlug::try_from("garimpo").unwrap();

    let input = features::insights::CreateInsightInput {
        project_slug,
        target: database::types::insights::InsightTarget::try_new(
            database::types::insights::InsightMetric::MutationClusterSurvivors,
            database::types::insights::InsightScope::Project,
        )
        .unwrap(),
        title: database::types::insights::InsightTitle::parse(
            "Kill 2 survivors in auth/src/verify.rs::verify_token".to_owned(),
        )
        .unwrap(),
        action: database::types::insights::InsightAction::parse(
            "Add targeted behavioural tests for verify_token.".to_owned(),
        )
        .unwrap(),
        github_issue_number: None,
        baseline_days: features::insights::BaselineDays::DEFAULT,
        threshold_ratio: database::types::insights::ThresholdRatio::DEFAULT,
        reflect_window_days: database::types::insights::ReflectWindowDays::default_days(),
        reflect_min_runs: database::types::insights::ReflectMinRuns::default_runs(),
    };
    let created = match database::within(
        database::Budget::of(1),
        features::insights::create_insight_for_project(&pool, &input),
    )
    .await
    .unwrap()
    {
        features::insights::CreateInsightOutcome::Created(insight) => insight,
        features::insights::CreateInsightOutcome::ProjectNotFound => panic!("project exists"),
    };
    assert_eq!(created.signal_kind, database::types::insights::InsightSignalKind::Mutation);

    let mutation_insights = database::within(
        database::Budget::of(1),
        features::insights::list_insights_filtered(
            &pool,
            Some(project_id),
            Some(database::types::insights::InsightSignalKind::Mutation),
            false,
            None,
            database::queries::insights::LIST_LIMIT_MAX_NZ,
        ),
    )
    .await
    .unwrap();
    assert_eq!(mutation_insights.len(), 1);
    assert_eq!(mutation_insights[0].id, created.id);

    close.close();
}

fn unix_seconds(at: time::OffsetDateTime) -> f64 {
    f64::from(u32::try_from(at.unix_timestamp()).unwrap())
}

struct FuzzSeeder<'client> {
    client: &'client tokio_postgres::Client,
    project_id: database::types::ProjectId,
    worker_id: database::types::WorkerId,
}

impl FuzzSeeder<'_> {
    async fn add_target(&self, name: &str, enabled: bool, at: time::OffsetDateTime) {
        self.client
            .execute(
                "INSERT INTO targets (public_id, project_id, name, kind, cpu_millicores, \
                 memory_mib, default_duration_seconds, enabled, created_at, updated_at) \
                 VALUES (uuidv7(), $1, $2::text::target_name, 'fuzz', 1000, 512, 60, $3, \
                 to_timestamp($4), to_timestamp($4))",
                &[&*self.project_id, &name, &enabled, &unix_seconds(at)],
            )
            .await
            .unwrap();
    }

    async fn add_run(&self, at: time::OffsetDateTime) -> i64 {
        self.client
            .query_one(
                "INSERT INTO runs (public_id, project_id, trigger_event, ref_name, head_sha, \
                 actor, state, version, priority, created_at, started_at, finished_at, \
                 updated_at) VALUES (uuidv7(), $1, 'schedule', 'refs/heads/main', $2::text, \
                 'lorenzolfm', 'failed', 1, 'low', to_timestamp($3), to_timestamp($3), \
                 to_timestamp($3), to_timestamp($3)) RETURNING id",
                &[&*self.project_id, &fixed_sha(9001).as_str(), &unix_seconds(at)],
            )
            .await
            .unwrap()
            .get(0)
    }

    async fn add_job(
        &self,
        run_id: i64,
        target: &str,
        state: &str,
        summary: &str,
        at: time::OffsetDateTime,
    ) -> i64 {
        let (name, linked_target) = if state == "crashed" {
            ("triggered".to_owned(), Some(target))
        } else {
            (format!("fuzz:{target}"), None)
        };
        self.client
            .query_one(
                "INSERT INTO jobs (public_id, run_id, target_id, name, kind, depends_on, \
                 required_arch, required_labels, spec_json, state, attempt, max_attempts, \
                 worker_id, lease_id, summary_json, created_at, started_at, finished_at, \
                 updated_at) VALUES (uuidv7(), $1, (SELECT id FROM targets \
                 WHERE project_id = $7 AND name = $8::text), $2::text, 'fuzz', ARRAY[]::text[], \
                 'x86_64', ARRAY[]::text[], '{}'::jsonb, $3::text::job_state, 1, 1, $4, 1, \
                 $5::text::jsonb, to_timestamp($6), to_timestamp($6), to_timestamp($6), \
                 to_timestamp($6)) RETURNING id",
                &[
                    &run_id,
                    &name,
                    &state,
                    &*self.worker_id,
                    &summary,
                    &unix_seconds(at),
                    &*self.project_id,
                    &linked_target,
                ],
            )
            .await
            .unwrap()
            .get(0)
    }

    async fn add_night(&self, at: time::OffsetDateTime, results: &[(&str, u32, u32)]) {
        let run_id = self.add_run(at).await;
        for (target, speed, edges) in results {
            let summary = format!(
                r#"{{"executions":{speed}000,"execs_per_sec":{speed},"coverage_edges":{edges}}}"#
            );
            self.add_job(run_id, target, "succeeded", &summary, at).await;
        }
    }
}

async fn sweep_projects(
    pool: &database::Pool,
) -> Result<features::insights::suggest::SweepSummary, database::Error> {
    database::within(
        database::Budget::of(features::insights::suggest::SWEEP_ALL_TRANSACTIONS_MAX),
        features::insights::suggest::sweep_all_projects(
            pool,
            features::insights::BaselineDays::DEFAULT,
        ),
    )
    .await
}

async fn cards_by_fingerprint(
    pool: &database::Pool,
    history: bool,
) -> std::collections::BTreeMap<String, database::queries::insights::Insight> {
    database::within(
        database::Budget::of(1),
        features::insights::list_insights_filtered(
            pool,
            None,
            None,
            history,
            None,
            database::queries::insights::LIST_LIMIT_MAX_NZ,
        ),
    )
    .await
    .unwrap()
    .into_iter()
    .map(|card| (card.fingerprint.as_ref().unwrap().as_str().to_owned(), card))
    .collect()
}

#[tokio::test]
async fn fuzz_sweep_separates_crashes_from_runs_that_did_no_work() {
    const WORKED: &str = r#"{"executions":50000,"crash_count":0}"#;
    const NOTHING: &str = r#"{"corpus_files":0,"crash_count":0}"#;
    let test_db = database::testing::test_database().await;
    let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(now));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();
    let (project_id, worker_id) = seed_project_and_worker(&pool).await;
    let (client, conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(conn);

    let fuzzing = FuzzSeeder { client: &client, project_id, worker_id };
    let add_run = async |target: &str, state: &str, summary: &str, at: time::OffsetDateTime| {
        let run_id = fuzzing.add_run(at).await;
        fuzzing.add_job(run_id, target, state, summary, at).await
    };
    let sweep = || sweep_projects(&pool);
    let list = async |history| cards_by_fingerprint(&pool, history).await;
    let keys = |cards: &std::collections::BTreeMap<String, _>| -> Vec<String> {
        cards.keys().cloned().collect()
    };

    let earlier = now - time::Duration::days(1);
    for (name, enabled) in
        [("idle", true), ("busy", true), ("crasher", true), ("retired", false), ("second", true)]
    {
        fuzzing.add_target(name, enabled, now).await;
    }
    for state in ["failed", "timed_out", "timed_out"] {
        add_run("idle", state, NOTHING, earlier).await;
        add_run("retired", state, NOTHING, earlier).await;
        add_run("busy", "timed_out", WORKED, earlier).await;
    }
    add_run("crasher", "crashed", WORKED, earlier).await;
    let late_crash = add_run("crasher", "timed_out", WORKED, earlier).await;
    for state in ["succeeded", "timed_out", "timed_out"] {
        add_run("crasher", state, WORKED, earlier).await;
    }
    client
        .execute(
            "INSERT INTO job_artifacts (public_id, job_id, kind, relative_path, size_bytes, \
             sha256, metadata_json, created_at, acknowledged_at) \
             VALUES (uuidv7(), $1, 'crash', 'crashes/crash-01', 16, \
             decode(repeat('ab', 32), 'hex'), '{}'::jsonb, to_timestamp($2), to_timestamp($2))",
            &[&late_crash, &unix_seconds(earlier)],
        )
        .await
        .unwrap();
    client
        .execute(
            "INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric, \
             scope_kind, scope_value, title, action, evidence_json, options_json, confidence, \
             rank_score, baseline_value, baseline_window_start, baseline_window_end, \
             baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs, \
             state, created_at, updated_at) \
             SELECT uuidv7(), $1, 'fuzz', 'fuzz:crash-rate:' || name, 'failure_rate', 'check', \
             'fuzz:' || name, 'Reduce crash rate', 'Resolve crashes', '{}', '[]', 0.5, 50, \
             0.67, to_timestamp($2) - interval '30 days', to_timestamp($2), 3, 0.1, 7, 50, \
             'open', to_timestamp($2), to_timestamp($2) \
             FROM unnest(ARRAY['idle', 'busy', 'unknown']) AS name",
            &[&*project_id, &unix_seconds(earlier)],
        )
        .await
        .unwrap();

    sweep().await.unwrap();
    let open = list(false).await;
    assert_eq!(keys(&open), ["fuzz:crash-rate:crasher", "fuzz:crash-rate:unknown", "fuzz:no-work"]);
    assert!(open["fuzz:crash-rate:unknown"].recheck_note.is_some());
    let crasher = &open["fuzz:crash-rate:crasher"];
    assert!((crasher.baseline_value.get() - 0.4).abs() < 1e-9);
    assert!(
        crasher.evidence.summary().starts_with("2 of the 5 latest runs of fuzz target crasher")
    );
    let no_work = &open["fuzz:no-work"];
    assert_eq!(no_work.title.as_str(), "Fuzz target idle of garimpo ends before fuzzing starts");
    assert_eq!(
        no_work.evidence.summary(),
        "Fuzz target idle did not try a single input in the latest 3 runs: 2 timed out, 1 failed."
    );
    assert!((no_work.baseline_value.get() - 3.0 / 11.0).abs() < 1e-9);
    let history = list(true).await;
    for expired in ["fuzz:crash-rate:idle", "fuzz:crash-rate:busy"] {
        assert!(history[expired].expiry_reason.as_deref().unwrap().contains("without a crash"));
    }

    for _ in 0..3 {
        add_run("second", "timed_out", NOTHING, earlier).await;
    }
    sweep().await.unwrap();
    let shared = list(false).await;
    assert_eq!(keys(&shared), keys(&open));
    let no_work = &shared["fuzz:no-work"];
    assert_eq!(no_work.id, open["fuzz:no-work"].id);
    assert_eq!(no_work.title.as_str(), "2 fuzz targets of garimpo end before fuzzing starts");
    assert!(no_work.evidence.summary().contains("(idle, second)"));
    assert!(no_work.evidence.details().contains(&"second: latest 3 runs: 3 timed out".to_owned()));

    for target in ["idle", "second"] {
        add_run(target, "timed_out", WORKED, now - time::Duration::hours(1)).await;
    }
    sweep().await.unwrap();
    assert_eq!(keys(&list(false).await), ["fuzz:crash-rate:crasher", "fuzz:crash-rate:unknown"]);
    let reason = list(true).await["fuzz:no-work"].expiry_reason.clone().unwrap();
    assert!(reason.contains("no longer confirm"));

    client
        .execute(
            "INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric, \
             scope_kind, scope_value, title, action, evidence_json, options_json, confidence, \
             rank_score, baseline_value, baseline_window_start, baseline_window_end, \
             baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs, \
             state, github_issue_number, tracking_started_at, created_at, updated_at) \
             SELECT uuidv7(), $1, 'fuzz', card.fingerprint, 'failure_rate', \
             card.scope::insight_scope_kind, card.check_name, 'Fuzz card', 'Fix it', '{}', '[]', \
             0.5, 50, 1.0, to_timestamp($2) - interval '30 days', to_timestamp($2), 3, 0.1, 7, \
             1, 'tracking', card.issue, to_timestamp($2), to_timestamp($2), to_timestamp($2) \
             FROM (VALUES ('fuzz:crash-rate:idle', 'check', 'fuzz:idle', 701), \
             ('fuzz:no-work', 'project', NULL, 702)) \
             AS card (fingerprint, scope, check_name, issue)",
            &[&*project_id, &unix_seconds(now)],
        )
        .await
        .unwrap();
    let after = now + time::Duration::days(1);
    for (state, summary) in
        [("timed_out", WORKED), ("timed_out", NOTHING), ("failed", NOTHING), ("crashed", NOTHING)]
    {
        add_run("idle", state, summary, after).await;
    }
    *clock.lock().unwrap() = now + time::Duration::days(8);
    let reflected =
        database::within(database::Budget::of(2), features::insights::reflect_once(&pool, None))
            .await
            .unwrap();
    assert_eq!(reflected.evaluated, 2);
    let values: Vec<(String, f64, i32)> = client
        .query(
            "SELECT fingerprint, result_value, result_sample_count FROM insights \
             WHERE evaluated_at IS NOT NULL ORDER BY fingerprint",
            &[],
        )
        .await
        .unwrap()
        .iter()
        .map(|row| (row.get(0), row.get(1), row.get(2)))
        .collect();
    assert_eq!(
        values,
        [("fuzz:crash-rate:idle".to_owned(), 0.25, 4), ("fuzz:no-work".to_owned(), 0.5, 4)]
    );
    close.close();
}

#[tokio::test]
async fn stuck_and_slower_fuzz_targets_share_a_card_until_none_is_left() {
    let test_db = database::testing::test_database().await;
    let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(now));
    let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
    let pool = db.pool();
    let (project_id, worker_id) = seed_project_and_worker(&pool).await;
    let (client, conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(conn);
    let fuzzing = FuzzSeeder { client: &client, project_id, worker_id };
    let night = |number: i64| now - time::Duration::days(20 - number);
    let add_cards = async |state: &str, issue: Option<i32>, fingerprints: &[&str]| {
        client
            .execute(
                "INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, metric, \
                 scope_kind, scope_value, title, action, evidence_json, options_json, confidence, \
                 rank_score, baseline_value, baseline_window_start, baseline_window_end, \
                 baseline_sample_count, threshold_ratio, reflect_window_days, reflect_min_runs, \
                 state, github_issue_number, tracking_started_at, created_at, updated_at) \
                 SELECT uuidv7(), $1, 'fuzz', card.key, 'failure_rate', 'project', NULL, \
                 'Fuzz card', 'Fix it', '{}', '[]', 0.5, 50, 1.0, \
                 to_timestamp($2) - interval '30 days', to_timestamp($2), 3, 0.1, 7, 1, \
                 $3::text::insight_state, $4::int + card.position::int, \
                 CASE WHEN $3 = 'tracking' THEN to_timestamp($2) END, \
                 to_timestamp($2), to_timestamp($2) \
                 FROM unnest($5::text[]) WITH ORDINALITY AS card (key, position)",
                &[&*project_id, &unix_seconds(now), &state, &issue, &fingerprints],
            )
            .await
            .unwrap();
    };
    let targets_of = |card: &database::queries::insights::Insight| -> Vec<String> {
        let details = card.evidence.details().iter();
        details.map(|line| line.split(':').next().unwrap().to_owned()).collect()
    };

    for (name, enabled) in [("frame", true), ("parser", true), ("rpc", true), ("retired", false)] {
        fuzzing.add_target(name, enabled, night(0)).await;
    }
    for number in 1..=8 {
        let rpc = if number > 6 { 500 } else { 1_000 };
        let results = [
            ("frame", 3_000, 70),
            ("parser", 2_000, 50),
            ("rpc", rpc, 103),
            ("retired", 1_000, 10),
        ];
        fuzzing.add_night(night(number), &results).await;
    }
    let replaced = ["fuzz:stagnant-corpus:parser", "fuzz:exec-rate:frame"];
    add_cards("open", None, &replaced).await;
    add_cards("open", Some(800), &["fuzz:stagnant-corpus:frame"]).await;

    sweep_projects(&pool).await.unwrap();
    let open = cards_by_fingerprint(&pool, false).await;
    assert_eq!(
        open.keys().map(String::as_str).collect::<Vec<_>>(),
        ["fuzz:slower", "fuzz:stagnant-corpus:frame", "fuzz:stuck"]
    );
    assert_eq!(targets_of(&open["fuzz:slower"]), ["rpc"]);
    assert_eq!(open["fuzz:slower"].title.as_str(), "Fuzz target rpc of garimpo got 50% slower");
    assert_eq!(targets_of(&open["fuzz:stuck"]), ["frame", "parser", "rpc"]);
    let started = &open["fuzz:stagnant-corpus:frame"];
    assert!(started.resolution.is_none());
    assert_eq!(started.lifecycle.github_issue_number().map(|number| *number), Some(801));
    let closed = cards_by_fingerprint(&pool, true).await;
    for fingerprint in replaced {
        let reason = closed[fingerprint].expiry_reason.as_deref().unwrap();
        assert!(reason.contains("One card for the whole project"), "{reason}");
    }

    let results = [("frame", 3_000, 70), ("parser", 2_000, 51), ("rpc", 990, 103)];
    fuzzing.add_night(night(9), &results).await;
    sweep_projects(&pool).await.unwrap();
    let open_now = cards_by_fingerprint(&pool, false).await;
    assert!(!open_now.contains_key("fuzz:slower"));
    assert_eq!(open_now["fuzz:stuck"].id, open["fuzz:stuck"].id);
    assert_eq!(targets_of(&open_now["fuzz:stuck"]), ["frame", "rpc"]);

    let results = [("frame", 3_000, 71), ("parser", 2_000, 52), ("rpc", 990, 104)];
    fuzzing.add_night(night(10), &results).await;
    sweep_projects(&pool).await.unwrap();
    let open_now = cards_by_fingerprint(&pool, false).await;
    assert_eq!(open_now.into_keys().collect::<Vec<_>>(), ["fuzz:stagnant-corpus:frame"]);
    let closed = cards_by_fingerprint(&pool, true).await;
    for (fingerprint, why) in [("fuzz:slower", "clearly slower"), ("fuzz:stuck", "is stuck")] {
        let card = &closed[fingerprint];
        assert_eq!(card.id, open[fingerprint].id);
        let reason = card.expiry_reason.as_deref().unwrap();
        assert!(reason.contains(why), "{reason}");
    }

    add_cards("tracking", Some(900), &["fuzz:slower", "fuzz:stuck"]).await;
    for number in 21..=23 {
        let results = [("frame", 3_000, 71), ("parser", 900, 52)];
        fuzzing.add_night(night(number), &results).await;
    }
    *clock.lock().unwrap() = now + time::Duration::days(8);
    let reflected =
        database::within(database::Budget::of(2), features::insights::reflect_once(&pool, None))
            .await
            .unwrap();
    assert_eq!(reflected.evaluated, 2);
    let values: Vec<(String, f64, i32)> = client
        .query(
            "SELECT fingerprint, result_value, result_sample_count FROM insights \
             WHERE evaluated_at IS NOT NULL ORDER BY fingerprint",
            &[],
        )
        .await
        .unwrap()
        .iter()
        .map(|row| (row.get(0), row.get(1), row.get(2)))
        .collect();
    assert_eq!(values, [("fuzz:slower".to_owned(), 0.5, 2), ("fuzz:stuck".to_owned(), 1.0, 2)]);
    close.close();
}

#[tokio::test]
async fn a_disabled_fuzz_target_is_neither_listed_nor_compared_with() {
    let test_db = database::testing::test_database().await;
    let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let clock = std::sync::Arc::new(std::sync::Mutex::new(now));
    let (db, close) = database_at(test_db.url(), clock);
    let pool = db.pool();
    let (project_id, worker_id) = seed_project_and_worker(&pool).await;
    let (client, conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(conn);
    let fuzzing = FuzzSeeder { client: &client, project_id, worker_id };
    let night = |number: i64| now - time::Duration::days(20 - number);
    for (name, enabled) in [("parser", true), ("retired", false)] {
        fuzzing.add_target(name, enabled, night(0)).await;
    }
    for number in 1..=4 {
        let results = [("parser", 1_000, 50), ("retired", 1_000, 10)];
        fuzzing.add_night(night(number), &results).await;
    }
    for number in 5..=8 {
        let speed = if number > 6 { 400 } else { 1_000 };
        fuzzing.add_night(night(number), &[("parser", speed, 50)]).await;
    }

    sweep_projects(&pool).await.unwrap();
    let open = cards_by_fingerprint(&pool, false).await;
    assert_eq!(open.keys().collect::<Vec<_>>(), ["fuzz:slower", "fuzz:stuck"]);
    for card in open.values() {
        let details = card.evidence.details();
        assert_eq!(details.len(), 1, "{details:?}");
        assert!(details[0].starts_with("parser: "), "{details:?}");
        assert!(!details[0].contains("other targets"), "{details:?}");
        assert!((card.baseline_value.get() - 1.0).abs() < 1e-9);
    }
    close.close();
}

#[test]
fn multi_project_sweep_batches_queries_and_keeps_write_transactions_short() {
    use opentelemetry::trace::TracerProvider as _;
    use tracing_subscriber::layer::SubscriberExt as _;

    let exporter = opentelemetry_sdk::trace::InMemorySpanExporter::default();
    let provider = opentelemetry_sdk::trace::SdkTracerProvider::builder()
        .with_simple_exporter(exporter.clone())
        .build();
    let layer = tracing_opentelemetry::layer().with_tracer(provider.tracer("test"));
    let subscriber = tracing_subscriber::registry().with(layer);
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();

    tracing::subscriber::with_default(subscriber, || {
        runtime.block_on(async {
            let test_db = database::testing::test_database().await;
            let base_now = time::OffsetDateTime::from_unix_timestamp(1_797_800_000).unwrap();
            let ticks = std::sync::atomic::AtomicI64::new(0);
            let (db, close) = database_with_clock(test_db.url(), move || {
                let seconds = ticks.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                base_now + time::Duration::seconds(seconds)
            });
            let pool = db.pool();

            let (first_project_id, worker_id) = seed_project_and_worker(&pool).await;
            let second_project_id = seed_project(&pool, "alpha-svc", 42_002).await;
            let third_project_id = seed_project(&pool, "beta-svc", 42_003).await;
            let projects = [first_project_id, second_project_id, third_project_id];

            let (client, conn) =
                tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
            tokio::spawn(conn);

            let cargo_line = "   Compiling serde v1.0.200\n    Finished `dev` profile in 12.34s\n";
            let large_chunk = vec![b'x'; 65_536];
            let mut large_log_job_id = None;
            let mut retried_job_id = None;
            let mut mutation_ids = Vec::new();
            let mut sha_seed = 90_000_u32;

            for (proj_idx, &project_id) in projects.iter().enumerate() {
                for check_idx in 0_u32..4 {
                    let check_name = format!("check-{check_idx}");
                    for run_idx in 0_u32..5 {
                        sha_seed += 1;
                        let at = base_now
                            - time::Duration::hours(i64::from(run_idx) * 3 + i64::from(check_idx));
                        let at_secs = f64::from(i32::try_from(at.unix_timestamp()).unwrap());
                        let finish_secs = at_secs + 120.0;
                        let head_sha = fixed_sha(sha_seed);
                        let run_id: i64 = client
                            .query_one(
                                "INSERT INTO runs (public_id, project_id, trigger_event, \
                                 ref_name, head_sha, actor, state, version, priority, created_at, \
                                 started_at, finished_at, updated_at) \
                                 VALUES (uuidv7(), $1, 'push', 'refs/heads/main', $2::text, \
                                 'lorenzolfm', 'succeeded', 1, 'normal', to_timestamp($3), \
                                 to_timestamp($3), to_timestamp($4), to_timestamp($4)) \
                                 RETURNING id",
                                &[&*project_id, &head_sha.as_str(), &at_secs, &finish_secs],
                            )
                            .await
                            .unwrap()
                            .get(0);
                        let is_retried = proj_idx == 0 && check_idx == 0 && run_idx == 1;
                        let attempt: i16 = if is_retried { 2 } else { 1 };
                        let first_log_seq: Option<i64> = is_retried.then_some(2);
                        let job_id: i64 = client
                            .query_one(
                                "INSERT INTO jobs (public_id, run_id, name, kind, depends_on, \
                                 required_arch, required_labels, spec_json, state, attempt, \
                                 max_attempts, worker_id, lease_id, first_log_seq, summary_json, \
                                 created_at, started_at, finished_at, updated_at) \
                                 VALUES (uuidv7(), $1, $2::text, 'step', ARRAY[]::text[], \
                                 'x86_64', ARRAY[]::text[], '{}'::jsonb, 'succeeded', \
                                 $3::smallint, 2, $4, 1, $5::bigint, '{}'::jsonb, \
                                 to_timestamp($6), to_timestamp($6), to_timestamp($7), \
                                 to_timestamp($7)) RETURNING id",
                                &[
                                    &run_id,
                                    &check_name,
                                    &attempt,
                                    &*worker_id,
                                    &first_log_seq,
                                    &at_secs,
                                    &finish_secs,
                                ],
                            )
                            .await
                            .unwrap()
                            .get(0);

                        if proj_idx == 0 && check_idx == 0 && run_idx == 0 {
                            let parsed_id = database::types::JobId::try_from(job_id).unwrap();
                            large_log_job_id = Some(parsed_id);
                            for seq in 0_i64..12 {
                                let offset = i32::try_from(seq).unwrap() * 65_536;
                                client
                                    .execute(
                                        "INSERT INTO job_log_chunks (job_id, seq, stream, data, \
                                         byte_offset, created_at) \
                                         VALUES ($1, $2::bigint, 'stdout', $3::bytea, \
                                         $4::integer, to_timestamp($5))",
                                        &[&job_id, &seq, &large_chunk, &offset, &at_secs],
                                    )
                                    .await
                                    .unwrap();
                            }
                        } else if is_retried {
                            let parsed_id = database::types::JobId::try_from(job_id).unwrap();
                            retried_job_id = Some(parsed_id);
                            let mut offset = 0_i32;
                            for (seq, text) in [
                                (0_i64, "stale attempt line 0\n"),
                                (1_i64, "stale attempt line 1\n"),
                                (2_i64, cargo_line),
                            ] {
                                let bytes = text.as_bytes();
                                client
                                    .execute(
                                        "INSERT INTO job_log_chunks (job_id, seq, stream, data, \
                                         byte_offset, created_at) \
                                         VALUES ($1, $2::bigint, 'stdout', $3::bytea, \
                                         $4::integer, to_timestamp($5))",
                                        &[&job_id, &seq, &bytes, &offset, &at_secs],
                                    )
                                    .await
                                    .unwrap();
                                offset += i32::try_from(bytes.len()).unwrap();
                            }
                        } else {
                            let bytes = cargo_line.as_bytes();
                            client
                                .execute(
                                    "INSERT INTO job_log_chunks (job_id, seq, stream, data, \
                                     byte_offset, created_at) \
                                     VALUES ($1, 0, 'stdout', $2::bytea, 0, to_timestamp($3))",
                                    &[&job_id, &bytes, &at_secs],
                                )
                                .await
                                .unwrap();
                        }
                    }
                }

                let mut_ts = (base_now - time::Duration::hours(1)).unix_timestamp();
                let mut_at_secs = f64::from(i32::try_from(mut_ts).unwrap());
                for shard_idx in 0_u32..3 {
                    sha_seed += 1;
                    let mut_run_id: i64 = client
                        .query_one(
                            "INSERT INTO runs (public_id, project_id, trigger_event, ref_name, \
                             head_sha, actor, state, version, priority, created_at, started_at, \
                             finished_at, updated_at) \
                             VALUES (uuidv7(), $1, 'schedule', 'refs/heads/main', $2::text, \
                             'lorenzolfm', 'succeeded', 1, 'low', to_timestamp($3), \
                             to_timestamp($3), to_timestamp($3), to_timestamp($3)) RETURNING id",
                            &[&*project_id, &fixed_sha(sha_seed).as_str(), &mut_at_secs],
                        )
                        .await
                        .unwrap()
                        .get(0);
                    let spec_json = format!(
                        "{{\"mutation\":{{\"shard\":{{\"index\":{shard_idx},\"count\":3}}}}}}"
                    );
                    let report = serde_json::json!({
                        "caught": 1,
                        "timeout": 0,
                        "unviable": 0,
                        "baseline_failed": false,
                        "missed_mutants": [
                            {
                                "package": "pkg",
                                "file": format!("src/mod_{shard_idx}.rs"),
                                "span": {
                                    "start": { "line": 10, "column": 1 },
                                    "end": { "line": 10, "column": 5 }
                                },
                                "function_name": "run",
                                "replacement": "true",
                                "genre": "FnValue"
                            },
                            {
                                "package": "pkg",
                                "file": format!("src/mod_{shard_idx}.rs"),
                                "span": {
                                    "start": { "line": 14, "column": 1 },
                                    "end": { "line": 14, "column": 6 }
                                },
                                "function_name": "run",
                                "replacement": "false",
                                "genre": "FnValue"
                            }
                        ]
                    });
                    let report_bytes = serde_json::to_vec(&report).unwrap();
                    let mut_job_id: i64 = client
                        .query_one(
                            "INSERT INTO jobs (public_id, run_id, name, kind, depends_on, \
                             required_arch, required_labels, spec_json, state, attempt, \
                             max_attempts, worker_id, lease_id, summary_json, created_at, \
                             started_at, finished_at, updated_at) \
                             VALUES (uuidv7(), $1, 'mutation:core', 'mutation', ARRAY[]::text[], \
                             'x86_64', ARRAY[]::text[], $2::text::jsonb, 'succeeded', 1, 1, $3, \
                             1, '{\"report_path\":\"mutants/report.json\",\
                             \"tested\":3,\"total\":3}'::jsonb, \
                             to_timestamp($4), to_timestamp($4), to_timestamp($4), \
                             to_timestamp($4)) RETURNING id",
                            &[&mut_run_id, &spec_json, &*worker_id, &mut_at_secs],
                        )
                        .await
                        .unwrap()
                        .get(0);
                    mutation_ids.push(database::types::JobId::try_from(mut_job_id).unwrap());
                    let art_id: i64 = client
                        .query_one(
                            "INSERT INTO job_artifacts (public_id, job_id, kind, relative_path, \
                             size_bytes, sha256, metadata_json, created_at) \
                             VALUES (uuidv7(), $1, 'mutation_report', 'mutants/report.json', \
                             $2::bigint, decode(repeat('ef', 32), 'hex'), '{}'::jsonb, \
                             to_timestamp($3)) RETURNING id",
                            &[
                                &mut_job_id,
                                &i64::try_from(report_bytes.len()).unwrap(),
                                &mut_at_secs,
                            ],
                        )
                        .await
                        .unwrap()
                        .get(0);
                    client
                        .execute(
                            "INSERT INTO job_artifact_payloads (artifact_id, content) \
                             VALUES ($1, $2)",
                            &[&art_id, &report_bytes],
                        )
                        .await
                        .unwrap();
                }
            }

            let large_id = large_log_job_id.unwrap();
            let retried_id = retried_job_id.unwrap();
            tracing::callsite::rebuild_interest_cache();
            exporter.reset();
            let first = mutation_ids[0];
            let second = mutation_ids[1];
            let batch_chunks = database::within(
                database::Budget::of(1),
                pool.read(async move |connection| {
                    let reports = database::queries::runs::list_mutation_report_payloads(
                        connection,
                        &[
                            (first, "mutants/report.json".parse().unwrap()),
                            (second, "mutants/other.json".parse().unwrap()),
                        ],
                    )
                    .await?;
                    assert_eq!(reports.len(), 1);
                    assert_eq!(reports[0].job_id, first);
                    database::queries::insights::list_job_log_chunks_for_scan_batch(
                        connection,
                        &[large_id, retried_id],
                    )
                    .await
                }),
            )
            .await
            .unwrap();
            let large_bytes: usize =
                batch_chunks[&large_id].iter().map(|chunk| chunk.data.as_bytes().len()).sum();
            assert_eq!(large_bytes, 512 * 1024);
            assert_eq!(batch_chunks[&retried_id].len(), 1);
            assert_eq!(batch_chunks[&retried_id][0].data.as_bytes(), cargo_line.as_bytes());

            let query_site = |event: &opentelemetry::trace::Event| {
                let attribute = |name: &str| {
                    event
                        .attributes
                        .iter()
                        .find(|kv| kv.key.as_str() == name)
                        .unwrap()
                        .value
                        .to_string()
                };
                (attribute("code.file.path"), attribute("code.line.number"))
            };
            let probe = exporter.get_finished_spans().unwrap();
            let sites = |file: &str| {
                probe
                    .iter()
                    .filter(|span| span.name == "read transaction")
                    .flat_map(|span| &span.events.events)
                    .map(query_site)
                    .filter(|(path, _)| path.ends_with(file))
                    .collect::<std::collections::BTreeSet<_>>()
            };
            let log_sites = sites("database/src/queries/insights.rs");
            let mutation_sites = sites("database/ci/src/queries/runs.rs");
            assert_eq!(log_sites.len(), 3);
            assert_eq!(mutation_sites.len(), 1);
            exporter.reset();
            let sweep_start = std::time::Instant::now();
            let summary = database::within(
                database::Budget::of(features::insights::suggest::SWEEP_ALL_TRANSACTIONS_MAX),
                features::insights::suggest::sweep_all_projects(
                    &pool,
                    features::insights::BaselineDays::DEFAULT,
                ),
            )
            .await
            .unwrap();
            let sweep_elapsed = sweep_start.elapsed();
            assert_eq!(summary.projects_scanned, 3);
            assert!(summary.created >= 3);
            let windows = client
                .query_one(
                    "SELECT count(DISTINCT baseline_window_end), \
                     bool_and(baseline_window_end < created_at) FROM insights",
                    &[],
                )
                .await
                .unwrap();
            assert_eq!(windows.get::<_, i64>(0), 1);
            assert!(windows.get::<_, bool>(1));

            let spans = exporter.get_finished_spans().unwrap();
            let mut read_txs = 0_usize;
            let mut write_txs = 0_usize;
            let mut total_queries = 0_usize;
            let mut read_log_chunk_queries = 0_usize;
            let mut read_mutation_queries = 0_usize;
            let mut write_log_chunk_queries = 0_usize;
            let mut write_mutation_queries = 0_usize;
            let mut max_write_tx = std::time::Duration::ZERO;
            let mut max_read_tx = std::time::Duration::ZERO;

            for span in &spans {
                let duration = span
                    .end_time
                    .duration_since(span.start_time)
                    .unwrap_or(std::time::Duration::ZERO);
                let is_read = span.name.as_ref() == "read transaction";
                let is_write = span.name.as_ref() == "write transaction";
                if is_read {
                    read_txs += 1;
                    max_read_tx = max_read_tx.max(duration);
                } else if is_write {
                    write_txs += 1;
                    max_write_tx = max_write_tx.max(duration);
                } else {
                    continue;
                }
                for event in &span.events.events {
                    total_queries += 1;
                    let site = query_site(event);
                    let is_log_chunk_query = log_sites.contains(&site);
                    let is_mutation_payload_query = mutation_sites.contains(&site);
                    if is_read {
                        if is_log_chunk_query {
                            read_log_chunk_queries += 1;
                        }
                        if is_mutation_payload_query {
                            read_mutation_queries += 1;
                        }
                    } else if is_write {
                        if is_log_chunk_query {
                            write_log_chunk_queries += 1;
                        }
                        if is_mutation_payload_query {
                            write_mutation_queries += 1;
                        }
                    }
                }
            }

            assert_eq!(read_txs, 5);
            assert_eq!(write_txs, 5);
            assert_eq!(write_log_chunk_queries, 0);
            assert_eq!(write_mutation_queries, 0);
            assert_eq!(read_log_chunk_queries, 7);
            assert_eq!(
                read_mutation_queries, 3,
                "expected 1 batched mutation payload query per project across 9 shards, \
                 got {read_mutation_queries}"
            );
            assert!(
                max_write_tx < std::time::Duration::from_secs(1),
                "max write transaction took {max_write_tx:?}"
            );
            assert!(
                max_read_tx < std::time::Duration::from_secs(5),
                "max read transaction took {max_read_tx:?}"
            );
            assert!(
                total_queries <= 70,
                "expected batched multi-project sweep to stay <= 70 queries, got {total_queries}"
            );
            assert!(
                sweep_elapsed < std::time::Duration::from_secs(10),
                "multi-project sweep took {sweep_elapsed:?}"
            );

            close.close();
        });
    });
}

#[test]
fn reflect_once_idle_tick_completes_read_only_within_budget_of_one() {
    use opentelemetry::trace::TracerProvider as _;
    use tracing_subscriber::layer::SubscriberExt as _;

    let exporter = opentelemetry_sdk::trace::InMemorySpanExporter::default();
    let provider = opentelemetry_sdk::trace::SdkTracerProvider::builder()
        .with_simple_exporter(exporter.clone())
        .build();
    let layer = tracing_opentelemetry::layer().with_tracer(provider.tracer("test"));
    let subscriber = tracing_subscriber::registry().with(layer);
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();

    tracing::subscriber::with_default(subscriber, || {
        runtime.block_on(async {
            let test_db = database::testing::test_database().await;
            let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
            let clock = std::sync::Arc::new(std::sync::Mutex::new(now));
            let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
            let pool = db.pool();
            let (project_id, _worker_id) = seed_project_and_worker(&pool).await;
            let (client, conn) =
                tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
            tokio::spawn(conn);

            let tracked_at = unix_seconds(now - time::Duration::days(2));
            client
                .execute(
                    "INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind, \
                     scope_value, title, action, evidence_json, options_json, confidence, \
                     rank_score, baseline_value, baseline_window_start, baseline_window_end, \
                     baseline_sample_count, threshold_ratio, reflect_window_days, \
                     reflect_min_runs, github_issue_number, state, tracking_started_at, \
                     created_at, updated_at) \
                     VALUES (uuidv7(), $1, 'ci', 'job_duration_p95', 'check', 'build', \
                     'Faster build', 'Cache deps', '{}', '[]', 0.8, 10, 200, \
                     to_timestamp($2) - interval '7 days', to_timestamp($2), 20, 0.1, 7, 5, 42, \
                     'tracking', to_timestamp($2), to_timestamp($2), to_timestamp($2))",
                    &[&*project_id, &tracked_at],
                )
                .await
                .unwrap();

            let evaluated_tracked_at = unix_seconds(now - time::Duration::days(10));
            let evaluated_at = unix_seconds(now - time::Duration::days(2));
            client
                .execute(
                    "INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind, \
                     scope_value, title, action, evidence_json, options_json, confidence, \
                     rank_score, baseline_value, baseline_window_start, baseline_window_end, \
                     baseline_sample_count, threshold_ratio, reflect_window_days, \
                     reflect_min_runs, github_issue_number, state, tracking_started_at, \
                     result_value, result_window_start, result_window_end, result_sample_count, \
                     evaluated_at, created_at, updated_at) \
                     VALUES (uuidv7(), $1, 'ci', 'job_duration_p95', 'check', 'clippy', \
                     'Faster clippy', 'Cache target', '{}', '[]', 0.8, 10, 200, \
                     to_timestamp($2) - interval '7 days', to_timestamp($2), 20, 0.1, 7, 5, 44, \
                     'improved', to_timestamp($2), 100, to_timestamp($2), to_timestamp($3), 10, \
                     to_timestamp($3), to_timestamp($2), to_timestamp($3))",
                    &[&*project_id, &evaluated_tracked_at, &evaluated_at],
                )
                .await
                .unwrap();

            tracing::callsite::rebuild_interest_cache();
            exporter.reset();

            let summary = database::within(
                database::Budget::of(1),
                features::insights::reflect_once(&pool, None),
            )
            .await
            .unwrap();
            assert_eq!(summary, features::insights::ReflectSummary::default());

            let spans = exporter.get_finished_spans().unwrap();
            let read_txs = spans.iter().filter(|span| span.name == "read transaction").count();
            let write_txs = spans.iter().filter(|span| span.name == "write transaction").count();
            assert_eq!(read_txs, 1);
            assert_eq!(write_txs, 0);
            close.close();
        });
    });
}

#[test]
fn reflect_once_skips_state_changed_insight_between_read_and_write() {
    use opentelemetry::trace::TracerProvider as _;
    use tracing_subscriber::layer::SubscriberExt as _;

    let exporter = opentelemetry_sdk::trace::InMemorySpanExporter::default();
    let provider = opentelemetry_sdk::trace::SdkTracerProvider::builder()
        .with_simple_exporter(exporter.clone())
        .build();
    let layer = tracing_opentelemetry::layer().with_tracer(provider.tracer("test"));
    let subscriber = tracing_subscriber::registry().with(layer);
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();

    tracing::subscriber::with_default(subscriber, || {
        runtime.block_on(async {
            let test_db = database::testing::test_database().await;
            let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
            let clock = std::sync::Arc::new(std::sync::Mutex::new(now));
            let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
            let pool = db.pool();
            let (project_id, _worker_id) = seed_project_and_worker(&pool).await;
            let (locker, locker_conn) =
                tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
            tokio::spawn(locker_conn);
            let (observer, observer_conn) =
                tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
            tokio::spawn(observer_conn);

            let tracked_at = unix_seconds(now - time::Duration::days(10));
            let tracking_id: i64 = locker
                .query_one(
                    "INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind, \
                     scope_value, title, action, evidence_json, options_json, confidence, \
                     rank_score, baseline_value, baseline_window_start, baseline_window_end, \
                     baseline_sample_count, threshold_ratio, reflect_window_days, \
                     reflect_min_runs, github_issue_number, state, tracking_started_at, \
                     created_at, updated_at) \
                     VALUES (uuidv7(), $1, 'ci', 'job_duration_p95', 'check', 'build', \
                     'Faster build', 'Cache deps', '{}', '[]', 0.8, 10, 600, \
                     to_timestamp($2) - interval '7 days', to_timestamp($2), 20, 0.1, 7, 5, 43, \
                     'tracking', to_timestamp($2), to_timestamp($2), to_timestamp($2)) \
                     RETURNING id",
                    &[&*project_id, &tracked_at],
                )
                .await
                .unwrap()
                .get(0);

            let recheck_tracked_at = unix_seconds(now - time::Duration::days(20));
            let recheck_evaluated_at = unix_seconds(now - time::Duration::days(10));
            let recheck_id: i64 = locker
                .query_one(
                    "INSERT INTO insights (public_id, project_id, signal_kind, metric, scope_kind, \
                     scope_value, title, action, evidence_json, options_json, confidence, \
                     rank_score, baseline_value, baseline_window_start, baseline_window_end, \
                     baseline_sample_count, threshold_ratio, reflect_window_days, \
                     reflect_min_runs, github_issue_number, state, tracking_started_at, \
                     result_value, result_window_start, result_window_end, result_sample_count, \
                     evaluated_at, created_at, updated_at) \
                     VALUES (uuidv7(), $1, 'ci', 'job_duration_p95', 'check', 'build', \
                     'Keep build fast', 'Keep cache', '{}', '[]', 0.8, 10, 600, \
                     to_timestamp($2) - interval '7 days', to_timestamp($2), 20, 0.1, 7, 5, 45, \
                     'improved', to_timestamp($2), 60, to_timestamp($2), to_timestamp($3), 10, \
                     to_timestamp($3), to_timestamp($2), to_timestamp($3)) \
                     RETURNING id",
                    &[&*project_id, &recheck_tracked_at, &recheck_evaluated_at],
                )
                .await
                .unwrap()
                .get(0);

            let jobs = [("build", "not_built", 0, 60)];
            for hour in 0..8 {
                let at = now - time::Duration::days(2) + time::Duration::hours(hour);
                seed_run_with_jobs(&locker, project_id, at, &jobs).await;
            }

            locker.batch_execute("BEGIN").await.unwrap();
            let locked_ids: Vec<i64> = locker
                .query(
                    "SELECT id FROM insights WHERE id = ANY($1) ORDER BY id FOR UPDATE",
                    &[&vec![tracking_id, recheck_id]],
                )
                .await
                .unwrap()
                .into_iter()
                .map(|row| row.get(0))
                .collect();
            assert_eq!(locked_ids, vec![tracking_id, recheck_id]);

            tracing::callsite::rebuild_interest_cache();
            exporter.reset();

            let reflect_pool = pool.clone();
            let reflect_task = tokio::spawn(async move {
                database::within(
                    database::Budget::of(2),
                    features::insights::reflect_once(&reflect_pool, None),
                )
                .await
            });

            let mut blocked_on_update = false;
            for _ in 0..500 {
                let waiting: i64 = observer
                    .query_one(
                        "SELECT count(*) FROM pg_stat_activity \
                         WHERE datname = current_database() \
                           AND wait_event_type = 'Lock' \
                           AND query LIKE 'UPDATE \"insights\"%'",
                        &[],
                    )
                    .await
                    .unwrap()
                    .get(0);
                if waiting > 0 {
                    blocked_on_update = true;
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            assert!(blocked_on_update, "reflect_once write transaction did not wait on row lock");

            let now_secs = unix_seconds(now);
            let tracking_changed = locker
                .execute(
                    "UPDATE insights \
                     SET state = 'no_change', \
                         result_value = 999.0, \
                         result_window_start = tracking_started_at, \
                         result_window_end = to_timestamp($2), \
                         result_sample_count = 1, \
                         evaluated_at = to_timestamp($2), \
                         updated_at = to_timestamp($2) \
                     WHERE id = $1",
                    &[&tracking_id, &now_secs],
                )
                .await
                .unwrap();
            assert_eq!(tracking_changed, 1);

            let recheck_changed = locker
                .execute(
                    "UPDATE insights \
                     SET state = 'improved', \
                         result_value = 777.0, \
                         result_window_start = tracking_started_at, \
                         result_window_end = to_timestamp($2), \
                         result_sample_count = 2, \
                         evaluated_at = to_timestamp($2), \
                         updated_at = to_timestamp($2) \
                     WHERE id = $1",
                    &[&recheck_id, &now_secs],
                )
                .await
                .unwrap();
            assert_eq!(recheck_changed, 1);
            locker.batch_execute("COMMIT").await.unwrap();

            let summary = reflect_task.await.unwrap().unwrap();
            assert_eq!(summary, features::insights::ReflectSummary::default());

            let tracking_row = observer
                .query_one(
                    "SELECT state::text, result_value, result_sample_count \
                     FROM insights WHERE id = $1",
                    &[&tracking_id],
                )
                .await
                .unwrap();
            assert_eq!(tracking_row.get::<_, String>(0), "no_change");
            assert_eq!(tracking_row.get::<_, Option<f64>>(1), Some(999.0));
            assert_eq!(tracking_row.get::<_, Option<i32>>(2), Some(1));

            let recheck_row = observer
                .query_one(
                    "SELECT state::text, result_value, result_sample_count \
                     FROM insights WHERE id = $1",
                    &[&recheck_id],
                )
                .await
                .unwrap();
            assert_eq!(recheck_row.get::<_, String>(0), "improved");
            assert_eq!(recheck_row.get::<_, Option<f64>>(1), Some(777.0));
            assert_eq!(recheck_row.get::<_, Option<i32>>(2), Some(2));

            let spans = exporter.get_finished_spans().unwrap();
            let read_txs = spans.iter().filter(|span| span.name == "read transaction").count();
            let write_txs = spans.iter().filter(|span| span.name == "write transaction").count();
            let write_performance_queries = spans
                .iter()
                .filter(|span| span.name == "write transaction")
                .flat_map(|span| &span.events.events)
                .filter(|event| {
                    event.attributes.iter().any(|kv| {
                        kv.key.as_str() == "code.file.path"
                            && kv
                                .value
                                .to_string()
                                .ends_with("database/ci/src/queries/performance.rs")
                    })
                })
                .count();
            assert_eq!(read_txs, 1);
            assert!(write_txs >= 1);
            assert_eq!(write_performance_queries, 0);
            close.close();
        });
    });
}

#[test]
fn reflect_once_batches_fleet_reads_and_bulk_writes_across_projects() {
    use opentelemetry::trace::TracerProvider as _;
    use tracing_subscriber::layer::SubscriberExt as _;

    let exporter = opentelemetry_sdk::trace::InMemorySpanExporter::default();
    let provider = opentelemetry_sdk::trace::SdkTracerProvider::builder()
        .with_simple_exporter(exporter.clone())
        .build();
    let layer = tracing_opentelemetry::layer().with_tracer(provider.tracer("test"));
    let subscriber = tracing_subscriber::registry().with(layer);
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();

    tracing::subscriber::with_default(subscriber, || {
        runtime.block_on(async {
            let test_db = database::testing::test_database().await;
            let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
            let clock = std::sync::Arc::new(std::sync::Mutex::new(now - time::Duration::days(30)));
            let (db, close) = database_at(test_db.url(), std::sync::Arc::clone(&clock));
            let pool = db.pool();
            let (p1, _worker_id) = seed_project_and_worker(&pool).await;
            let p2 = seed_project(&pool, "fleet-alpha", 42_002).await;
            let p3 = seed_project(&pool, "fleet-beta", 42_003).await;
            let p4 = seed_project(&pool, "fleet-gamma", 42_004).await;
            *clock.lock().unwrap() = now;
            let (client, conn) =
                tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
            tokio::spawn(conn);

            let jobs = [("build", "not_built", 10, 60), ("lint", "not_built", 10, 120)];
            for (index, project_id) in [p1, p2, p3, p4].into_iter().enumerate() {
                let offset = i64::try_from(index).unwrap() * 3;
                for run_idx in 0..2 {
                    let at =
                        now - time::Duration::days(2) + time::Duration::hours(offset + run_idx);
                    seed_run_with_jobs(&client, project_id, at, &jobs).await;
                }
            }

            let dependent = client
                .execute(
                    "INSERT INTO jobs (public_id, run_id, name, kind, depends_on, required_arch, \
                     required_labels, spec_json, state, attempt, max_attempts, worker_id, \
                     lease_id, summary_json, exit_code, created_at, started_at, finished_at, \
                     updated_at) SELECT uuidv7(), run_id, 'test', kind, ARRAY['build'], \
                     required_arch, required_labels, spec_json, state, attempt, max_attempts, \
                     worker_id, lease_id, summary_json, exit_code, created_at, \
                     finished_at + interval '20 seconds', finished_at + interval '40 seconds', \
                     finished_at + interval '40 seconds' FROM jobs WHERE name = 'build' \
                     AND run_id IN (SELECT id FROM runs WHERE project_id = $1)",
                    &[&*p4],
                )
                .await
                .unwrap();
            assert_eq!(dependent, 2);

            let created_at = unix_seconds(now - time::Duration::days(15));
            let mut open_ids = Vec::new();
            for (idx, issue_number) in [(0, 101_i32), (1, 102_i32), (2, 103_i32)] {
                let id: i64 = client
                    .query_one(
                        "INSERT INTO insights (public_id, project_id, signal_kind, metric, \
                         scope_kind, scope_value, title, action, evidence_json, options_json, \
                         confidence, rank_score, baseline_value, baseline_window_start, \
                         baseline_window_end, baseline_sample_count, threshold_ratio, \
                         reflect_window_days, reflect_min_runs, github_issue_number, state, \
                         created_at, updated_at) \
                         VALUES (uuidv7(), $1, 'ci', 'job_duration_p95', 'check', \
                         $2::text::non_empty_text, \
                         'Open card', 'Fix build', '{}', '[]', 0.8, 10, 200, \
                         to_timestamp($3) - interval '7 days', to_timestamp($3), 10, 0.1, 7, 5, \
                         $4::int4::positive_integer, 'open', to_timestamp($3), to_timestamp($3)) \
                         RETURNING id",
                        &[&*p1, &format!("check-{idx}"), &created_at, &issue_number],
                    )
                    .await
                    .unwrap()
                    .get(0);
                open_ids.push(id);
            }

            let tracked_at = unix_seconds(now - time::Duration::days(10));
            let fleet_improved_id: i64 = client
                .query_one(
                    "INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, \
                     metric, scope_kind, title, action, evidence_json, options_json, confidence, \
                     rank_score, baseline_value, baseline_window_start, baseline_window_end, \
                     baseline_sample_count, threshold_ratio, reflect_window_days, \
                     reflect_min_runs, github_issue_number, state, tracking_started_at, \
                     created_at, updated_at) \
                     VALUES (uuidv7(), $1, 'ci', $2::text::insight_fingerprint, 'queue_wait_p95', \
                     'project', 'Fleet queue improved', 'Add worker', '{}', '[]', 0.8, 10, 200, \
                     to_timestamp($3) - interval '7 days', to_timestamp($3), 20, 0.1, 7, 5, \
                     201, 'tracking', to_timestamp($3), to_timestamp($3), to_timestamp($3)) \
                     RETURNING id",
                    &[&*p1, &database::queries::insights::FLEET_QUEUE, &tracked_at],
                )
                .await
                .unwrap()
                .get(0);

            let project_no_change_id: i64 = client
                .query_one(
                    "INSERT INTO insights (public_id, project_id, signal_kind, metric, \
                     scope_kind, title, action, evidence_json, options_json, confidence, \
                     rank_score, baseline_value, baseline_window_start, baseline_window_end, \
                     baseline_sample_count, threshold_ratio, reflect_window_days, \
                     reflect_min_runs, github_issue_number, state, tracking_started_at, \
                     created_at, updated_at) \
                     VALUES (uuidv7(), $1, 'ci', 'queue_wait_p95', \
                     'project', 'Project queue steady', 'Tune scheduler', '{}', '[]', 0.8, 10, \
                     10, to_timestamp($2) - interval '7 days', to_timestamp($2), 20, 0.1, 7, 2, \
                     202, 'tracking', to_timestamp($2), to_timestamp($2), to_timestamp($2)) \
                     RETURNING id",
                    &[&*p2, &tracked_at],
                )
                .await
                .unwrap()
                .get(0);

            let machine_improved_id: i64 = client
                .query_one(
                    "INSERT INTO insights (public_id, project_id, signal_kind, metric, \
                     scope_kind, scope_value, title, action, evidence_json, options_json, \
                     confidence, rank_score, baseline_value, baseline_window_start, \
                     baseline_window_end, baseline_sample_count, threshold_ratio, \
                     reflect_window_days, reflect_min_runs, github_issue_number, state, \
                     tracking_started_at, created_at, updated_at) \
                     VALUES (uuidv7(), $1, 'ci', 'worker_utilisation', 'machine', 'ci-server', \
                     'Worker load down', 'Balance jobs', '{}', '[]', 0.8, 10, 0.9, \
                     to_timestamp($2) - interval '7 days', to_timestamp($2), 20, 0.1, 7, 2, \
                     203, 'tracking', to_timestamp($2), to_timestamp($2), to_timestamp($2)) \
                     RETURNING id",
                    &[&*p1, &tracked_at],
                )
                .await
                .unwrap()
                .get(0);

            let machine_worse_id: i64 = client
                .query_one(
                    "INSERT INTO insights (public_id, project_id, signal_kind, metric, \
                     scope_kind, scope_value, title, action, evidence_json, options_json, \
                     confidence, rank_score, baseline_value, baseline_window_start, \
                     baseline_window_end, baseline_sample_count, threshold_ratio, \
                     reflect_window_days, reflect_min_runs, github_issue_number, state, \
                     tracking_started_at, created_at, updated_at) \
                     VALUES (uuidv7(), $1, 'ci', 'worker_utilisation', 'machine', 'ci-server', \
                     'Worker load up', 'Add capacity', '{}', '[]', 0.8, 10, 0.00001, \
                     to_timestamp($2) - interval '7 days', to_timestamp($2), 20, 0.1, 7, 2, \
                     204, 'tracking', to_timestamp($2), to_timestamp($2), to_timestamp($2)) \
                     RETURNING id",
                    &[&*p2, &tracked_at],
                )
                .await
                .unwrap()
                .get(0);

            let recheck_tracked_at = unix_seconds(now - time::Duration::days(20));
            let recheck_evaluated_at = unix_seconds(now - time::Duration::days(10));
            let regressed_id: i64 = client
                .query_one(
                    "INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, \
                     metric, scope_kind, title, action, evidence_json, options_json, confidence, \
                     rank_score, baseline_value, baseline_window_start, baseline_window_end, \
                     baseline_sample_count, threshold_ratio, reflect_window_days, \
                     reflect_min_runs, github_issue_number, state, tracking_started_at, \
                     result_value, result_window_start, result_window_end, result_sample_count, \
                     evaluated_at, resolved_at, resolved_reason, created_at, updated_at) \
                     VALUES (uuidv7(), $1, 'ci', $2::text::insight_fingerprint, 'queue_wait_p95', \
                     'project', 'Fleet queue regressed', 'Investigate queue', '{}', '[]', 0.8, \
                     10, 5, to_timestamp($3) - interval '7 days', to_timestamp($3), 20, 0.1, 7, \
                     5, 205, 'improved', to_timestamp($3), 1, to_timestamp($3), to_timestamp($4), \
                     10, to_timestamp($4), to_timestamp($4), 'Previously improved', \
                     to_timestamp($3), to_timestamp($4)) \
                     RETURNING id",
                    &[
                        &*p3,
                        &database::queries::insights::FLEET_QUEUE,
                        &recheck_tracked_at,
                        &recheck_evaluated_at,
                    ],
                )
                .await
                .unwrap()
                .get(0);

            let stayed_improved_id: i64 = client
                .query_one(
                    "INSERT INTO insights (public_id, project_id, signal_kind, fingerprint, \
                     metric, scope_kind, title, action, evidence_json, options_json, confidence, \
                     rank_score, baseline_value, baseline_window_start, baseline_window_end, \
                     baseline_sample_count, threshold_ratio, reflect_window_days, \
                     reflect_min_runs, github_issue_number, state, tracking_started_at, \
                     result_value, result_window_start, result_window_end, result_sample_count, \
                     evaluated_at, resolved_at, resolved_reason, created_at, updated_at) \
                     VALUES (uuidv7(), $1, 'ci', $2::text::insight_fingerprint, 'queue_wait_p95', \
                     'project', 'Fleet queue stayed fast', 'Keep capacity', '{}', '[]', 0.8, 10, \
                     200, to_timestamp($3) - interval '7 days', to_timestamp($3), 20, 0.1, 7, 5, \
                     206, 'improved', to_timestamp($3), 10, to_timestamp($3), to_timestamp($4), \
                     10, to_timestamp($4), to_timestamp($4), 'Original resolution', \
                     to_timestamp($3), to_timestamp($4)) \
                     RETURNING id",
                    &[
                        &*p4,
                        &database::queries::insights::FLEET_QUEUE,
                        &recheck_tracked_at,
                        &recheck_evaluated_at,
                    ],
                )
                .await
                .unwrap()
                .get(0);

            let closed_at = now - time::Duration::hours(6);
            let fetcher = FakeIssueFetcher {
                states: std::collections::BTreeMap::from([
                    (101, features::insights::IssueState::Closed { closed_at }),
                    (102, features::insights::IssueState::Closed { closed_at }),
                    (103, features::insights::IssueState::Closed { closed_at }),
                ]),
            };

            tracing::callsite::rebuild_interest_cache();
            exporter.reset();

            let summary = database::within(
                database::Budget::of(features::insights::REFLECT_TRANSACTIONS_MAX),
                features::insights::reflect_once(&pool, Some(&fetcher)),
            )
            .await
            .unwrap();
            assert_eq!(
                summary,
                features::insights::ReflectSummary {
                    started_tracking: 3,
                    evaluated: 4,
                    rechecked: 2,
                    regressed: 1,
                    fetch_errors: 0,
                }
            );

            for id in open_ids {
                let state: String = client
                    .query_one("SELECT state::text FROM insights WHERE id = $1", &[&id])
                    .await
                    .unwrap()
                    .get(0);
                assert_eq!(state, "tracking");
            }

            let row = client
                .query_one(
                    "SELECT state::text, resolved_at IS NOT NULL, resolved_reason::text, \
                     result_value, result_sample_count FROM insights WHERE id = $1",
                    &[&fleet_improved_id],
                )
                .await
                .unwrap();
            assert_eq!(row.get::<_, String>(0), "improved");
            assert!(row.get::<_, bool>(1));
            assert!(row.get::<_, Option<String>>(2).is_some());
            assert_eq!(row.get::<_, Option<f64>>(3), Some(20.0));
            assert_eq!(row.get::<_, Option<i32>>(4), Some(8));

            let row = client
                .query_one(
                    "SELECT state::text, resolved_at IS NULL, resolved_reason IS NULL \
                     FROM insights WHERE id = $1",
                    &[&project_no_change_id],
                )
                .await
                .unwrap();
            assert_eq!(row.get::<_, String>(0), "no_change");
            assert!(row.get::<_, bool>(1));
            assert!(row.get::<_, bool>(2));

            let row = client
                .query_one(
                    "SELECT state::text, resolved_at IS NOT NULL, resolved_reason IS NOT NULL \
                     FROM insights WHERE id = $1",
                    &[&machine_improved_id],
                )
                .await
                .unwrap();
            assert_eq!(row.get::<_, String>(0), "improved");
            assert!(row.get::<_, bool>(1));
            assert!(row.get::<_, bool>(2));

            let row = client
                .query_one(
                    "SELECT state::text, resolved_at IS NULL, resolved_reason IS NULL \
                     FROM insights WHERE id = $1",
                    &[&machine_worse_id],
                )
                .await
                .unwrap();
            assert_eq!(row.get::<_, String>(0), "worse");
            assert!(row.get::<_, bool>(1));
            assert!(row.get::<_, bool>(2));

            let row = client
                .query_one(
                    "SELECT state::text, resolved_at IS NULL, resolved_reason IS NULL \
                     FROM insights WHERE id = $1",
                    &[&regressed_id],
                )
                .await
                .unwrap();
            assert_eq!(row.get::<_, String>(0), "worse");
            assert!(row.get::<_, bool>(1));
            assert!(row.get::<_, bool>(2));

            let row = client
                .query_one(
                    "SELECT state::text, resolved_reason::text FROM insights WHERE id = $1",
                    &[&stayed_improved_id],
                )
                .await
                .unwrap();
            assert_eq!(row.get::<_, String>(0), "improved");
            assert_eq!(row.get::<_, Option<String>>(1).as_deref(), Some("Original resolution"));

            let spans = exporter.get_finished_spans().unwrap();
            let read_spans: Vec<_> =
                spans.iter().filter(|span| span.name == "read transaction").collect();
            let write_spans: Vec<_> =
                spans.iter().filter(|span| span.name == "write transaction").collect();
            assert_eq!(read_spans.len(), 2);
            assert_eq!(write_spans.len(), 2);

            let write_updates: Vec<usize> = write_spans
                .iter()
                .map(|span| {
                    span.events.events.iter().filter(|event| event.name == "UPDATE").count()
                })
                .collect();
            assert_eq!(
                write_updates,
                vec![1, 1],
                "expected 1 bulk UPDATE per write transaction, got {write_updates:?}"
            );

            let ci_project_selects = read_spans
                .iter()
                .flat_map(|span| &span.events.events)
                .filter(|event| {
                    event.name == "SELECT"
                        && event.attributes.iter().any(|kv| {
                            kv.key.as_str() == "code.file.path"
                                && kv.value.to_string().ends_with("queries/ci_projects.rs")
                        })
                })
                .count();
            assert_eq!(
                ci_project_selects, 1,
                "expected list_insight_projects once per read tx, got {ci_project_selects}"
            );

            let measurement_read_selects: usize = read_spans
                .iter()
                .map(|span| {
                    span.events.events.iter().filter(|event| event.name == "SELECT").count()
                })
                .max()
                .unwrap();
            assert_eq!(
                measurement_read_selects, 17,
                "expected batched multi-project read tx to run 17 SELECTs, \
                 got {measurement_read_selects}"
            );

            close.close();
        });
    });
}

#[tokio::test]
async fn fleet_queue_keeps_each_projects_newest_jobs_across_pages() {
    let test_db = database::testing::test_database().await;
    let now = time::OffsetDateTime::from_unix_timestamp(1_797_240_000).unwrap();
    let (db, close) = database_with_clock(test_db.url(), move || now);
    let pool = db.pool();
    let (busy, _) = seed_project_and_worker(&pool).await;
    let split = seed_project(&pool, "split", 42_002).await;
    let quiet = seed_project(&pool, "quiet", 42_003).await;
    let (client, conn) =
        tokio_postgres::connect(test_db.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(conn);

    let from = now - time::Duration::days(2);
    let single = [("build", "not_built", 10, 60)];
    let oldest = seed_run_with_jobs(&client, busy, from, &single).await;
    let only = seed_run_with_jobs(&client, quiet, from, &single).await;
    let names: Vec<_> = (0..200).map(|i| format!("build-{i}")).collect();
    let jobs: Vec<_> = names.iter().map(|name| (name.as_str(), "not_built", 10, 60)).collect();
    for project in [busy, split] {
        for minute in 0..100 {
            seed_run_with_jobs(&client, project, from + time::Duration::minutes(minute), &jobs)
                .await;
        }
    }

    let windows = database::within(
        database::Budget::of(1),
        pool.read(async move |connection| {
            let mut windows = Vec::new();
            database::queries::performance::for_each_project_queue_window(
                connection,
                &[busy, split, quiet],
                from,
                now,
                |jobs| {
                    assert!(jobs.iter().all(|job| *job.run_id != oldest));
                    assert!(jobs.is_sorted_by_key(|job| std::cmp::Reverse(job.created_at)));
                    let runs: std::collections::BTreeSet<_> =
                        jobs.iter().map(|job| *job.run_id).collect();
                    windows.push((jobs.len(), runs.len(), runs.contains(&only)));
                },
            )
            .await?;
            Ok(windows)
        }),
    )
    .await
    .unwrap();
    assert_eq!(windows, [(20_000, 100, false), (20_000, 100, false), (1, 1, true)]);
    close.close();
}
