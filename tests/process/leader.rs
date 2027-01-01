const LEADING: &str = " leading";
const STOPPED: &str = "the leader's tasks stopped, so its lock goes";

const PENDING_FOR: std::time::Duration = std::time::Duration::from_secs(1);

async fn look(database_url: &str) -> tokio_postgres::Client {
    let (client, connection) =
        tokio_postgres::connect(database_url, tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    client
}

const LOCKS: &str = "locktype = 'advisory' AND classid = 1396916550 AND objid IN (1, 2) \
                     AND objsubid = 1";

async fn advisory(client: &tokio_postgres::Client) -> (i64, i64) {
    let row = client
        .query_one(
            &format!(
                "SELECT count(*) FILTER (WHERE granted), count(*) FILTER (WHERE NOT granted)
                 FROM pg_locks
                 WHERE {LOCKS} AND database = (
                   SELECT oid FROM pg_database WHERE datname = current_database()
                 )"
            ),
            &[],
        )
        .await
        .unwrap();
    (row.get(0), row.get(1))
}

async fn until_advisory(client: &tokio_postgres::Client, expected: (i64, i64)) {
    let waited = tokio::time::timeout(crate::WAIT_MAX, async {
        while advisory(client).await != expected {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    });
    let found = || async { advisory(client).await };
    assert!(waited.await.is_ok(), "{:?}, where {expected:?} was waited for", found().await);
}

fn migrations_run(stdout: &str) -> Vec<String> {
    let versions = stdout.lines().filter_map(|line| {
        let (_, after) = line.split_once(" migration run version=")?;
        Some(after.trim().to_owned())
    });
    versions.collect()
}

fn written_at(line: &str) -> &str {
    line.split_whitespace().next().unwrap()
}

async fn leader_and_standby(
    name: &str,
    database_url: &str,
    environment: &[(&str, &str)],
    look: &tokio_postgres::Client,
) -> (crate::booted::Booted, crate::booted::Booted) {
    leader_and_standby_apart(name, database_url, environment, environment, look).await
}

async fn leader_and_standby_apart(
    name: &str,
    database_url: &str,
    leader_environment: &[(&str, &str)],
    standby_environment: &[(&str, &str)],
    look: &tokio_postgres::Client,
) -> (crate::booted::Booted, crate::booted::Booted) {
    let leader =
        crate::booted::Booted::start(&format!("{name}_leader"), database_url, leader_environment)
            .await;
    leader.line(LEADING).await;
    let standby =
        crate::booted::Booted::start(&format!("{name}_standby"), database_url, standby_environment)
            .await;
    until_advisory(look, (1, 1)).await;
    (leader, standby)
}

async fn end_the_session(look: &tokio_postgres::Client, granted: bool) {
    let ended = look
        .query_one(
            &format!(
                "SELECT pg_terminate_backend(pid) FROM pg_locks
                 WHERE {LOCKS} AND granted = $1 AND database = (
                   SELECT oid FROM pg_database WHERE datname = current_database()
                 )"
            ),
            &[&granted],
        )
        .await
        .unwrap();
    assert!(ended.get::<_, bool>(0));
}

#[tokio::test]
async fn two_that_boot_together_on_an_empty_database_both_get_ready_and_each_migration_ran_once() {
    let test_database = database::testing::empty_test_database().await;
    let (first, second) = tokio::join!(
        crate::booted::Booted::start("boot_together_first", test_database.url(), &[]),
        crate::booted::Booted::start("boot_together_second", test_database.url(), &[]),
    );

    let (first, second) = tokio::join!(first.terminate(), second.terminate());
    first.well();
    second.well();
    let (first, second) = (migrations_run(&first.stdout), migrations_run(&second.stdout));
    let recorded: Vec<String> = look(test_database.url())
        .await
        .query("SELECT version FROM __diesel_schema_migrations ORDER BY version", &[])
        .await
        .unwrap()
        .iter()
        .map(|row| row.get(0))
        .collect();
    assert_ne!(recorded.len(), 0);
    assert!(
        (first == recorded && second.is_empty()) || (first.is_empty() && second == recorded),
        "{first:?} and {second:?}, where {recorded:?} ran"
    );
}

#[tokio::test]
async fn one_that_boots_while_another_holds_the_migrations_lock_waits_then_runs_none() {
    let test_database = database::testing::test_database().await;
    let look = look(test_database.url()).await;
    let held = crate::hold(test_database.url(), database_runtime::lock::Lock::Migrations).await;

    let url = test_database.url().to_owned();
    let mut booting =
        tokio::spawn(
            async move { crate::booted::Booted::start("waits_to_migrate", &url, &[]).await },
        );
    until_advisory(&look, (1, 1)).await;
    assert!(
        tokio::time::timeout(PENDING_FOR, &mut booting).await.is_err(),
        "ready while the lock was held"
    );

    drop(held);
    let booted = booting.await.unwrap();
    let ended = booted.terminate().await;
    ended.well();
    assert_eq!(migrations_run(&ended.stdout), Vec::<String>::new());
    assert!(ended.stdout.contains(" migrated count=0\n"), "{}", ended.stdout);
}

#[tokio::test]
async fn one_that_cant_take_the_migrations_lock_before_its_deadline_exits_1() {
    let test_database = database::testing::test_database().await;
    let _held = crate::hold(test_database.url(), database_runtime::lock::Lock::Migrations).await;
    let directory = crate::directory("cant_take_the_migrations_lock");
    let environment = [
        ("GRPC_SOCKET", "127.0.0.1:0"),
        ("REST_SOCKET", "127.0.0.1:0"),
        crate::MCP_SOCKET,
        crate::ADMIN_SOCKET,
        crate::ADMIN_SLOTS,
        crate::ERROR_FLOOR,
        crate::TRUSTED,
        crate::RELYING_PARTY_ID,
        crate::ORIGIN,
        ("DATABASE_URL", test_database.url()),
        crate::SENSITIVE,
        crate::REGULAR,
        crate::TOTP,
        crate::ADMIN_LOG,
        crate::BLIND_INDEX,
        crate::LOG,
        crate::VERSION,
        crate::COMMIT,
        ("DRAIN_SECONDS", "0"),
        ("MIGRATE_WAIT_SECONDS", "1"),
    ];

    let started = tokio::time::Instant::now();
    let output =
        tokio::time::timeout(crate::WAIT_MAX, crate::binary(&directory, &environment).output())
            .await
            .unwrap();
    let output = output.unwrap();
    let took = started.elapsed();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1), "{}: {stdout}", output.status);
    assert!(took >= std::time::Duration::from_secs(1), "{took:?}");
    let line = "stopped error=MIGRATE_WAIT_SECONDS=1: the migrations' lock was held for all of it";
    assert!(stdout.contains(line), "{stdout}");
    assert!(!stdout.contains("listening"), "{stdout}");
    assert_eq!(output.stderr, b"");
}

#[tokio::test]
async fn of_two_that_run_one_holds_the_leaders_lock_and_both_are_ready() {
    let test_database = database::testing::test_database().await;
    let look = look(test_database.url()).await;
    let (leader, standby) = leader_and_standby("two_run", test_database.url(), &[], &look).await;

    for booted in [&leader, &standby] {
        let ready = crate::booted::rest(booted.rest_address, "GET", "/readyz", &[], "").await;
        assert!(ready.starts_with("HTTP/1.1 200 OK\r\n"), "{ready}");
    }
    assert_eq!(advisory(&look).await, (1, 1));

    let standby = standby.terminate().await;
    let leader = leader.terminate().await;
    leader.well();
    standby.well();
    assert!(!standby.stdout.contains(LEADING), "{}", standby.stdout);
}

#[tokio::test]
async fn at_sigterm_to_the_leader_the_standby_takes_the_lock_once_the_leaders_tasks_stopped() {
    let test_database = database::testing::test_database().await;
    let look = look(test_database.url()).await;
    let (leader, standby) = leader_and_standby("handover", test_database.url(), &[], &look).await;

    let ended = leader.terminate().await;
    ended.well();
    let took_over = standby.line(LEADING).await;
    let stopped = crate::line_of(&ended.stdout, STOPPED);
    assert!(written_at(stopped) < written_at(&took_over), "{stopped}\n{took_over}");
    until_advisory(&look, (1, 0)).await;

    standby.terminate().await.well();
}

#[tokio::test]
async fn at_sigterm_to_a_standby_it_exits_within_the_drain_window_and_never_takes_the_lock() {
    let drain = std::time::Duration::from_secs(2);
    let test_database = database::testing::test_database().await;
    let look = look(test_database.url()).await;
    let standby_environment = [("DRAIN_SECONDS", "2")];
    let (leader, mut standby) =
        leader_and_standby_apart("standby", test_database.url(), &[], &standby_environment, &look)
            .await;

    let signalled = standby.signal("TERM").await;
    standby.line(" draining").await;
    leader.terminate().await.well();
    until_advisory(&look, (0, 0)).await;
    assert!(standby.runs(), "exited after {:?}", signalled.elapsed());

    let ended = standby.ended(signalled).await;
    ended.well();
    assert!(ended.took >= drain, "{:?}", ended.took);
    assert!(ended.took < drain + std::time::Duration::from_secs(2), "{:?}", ended.took);
    assert!(!ended.stdout.contains(LEADING), "{}", ended.stdout);
}

#[tokio::test]
async fn a_leader_whose_session_ends_stops_its_tasks_and_exits_1() {
    let test_database = database::testing::test_database().await;
    let look = look(test_database.url()).await;
    let (leader, standby) =
        leader_and_standby("session_ends", test_database.url(), &[], &look).await;

    end_the_session(&look, true).await;
    standby.line(LEADING).await;
    let ended = leader.ended(tokio::time::Instant::now()).await;
    assert_eq!(ended.status.code(), Some(1), "{}: {}", ended.status, ended.stdout);
    crate::line_of(&ended.stdout, STOPPED);
    let stopped = crate::line_of(&ended.stdout, "stopped error=leader: the session that held");
    assert!(stopped.contains(" ERROR "), "{stopped}");
    until_advisory(&look, (1, 0)).await;

    standby.terminate().await.well();
}

#[tokio::test]
async fn a_standby_whose_wait_fails_waits_again() {
    let test_database = database::testing::test_database().await;
    let look = look(test_database.url()).await;
    let (leader, standby) = leader_and_standby("wait_fails", test_database.url(), &[], &look).await;

    end_the_session(&look, false).await;
    let failed = standby.line("no wait for the leader's lock").await;
    assert!(failed.contains(" WARN ") && failed.contains(" retry_seconds=5"), "{failed}");
    until_advisory(&look, (1, 0)).await;
    until_advisory(&look, (1, 1)).await;
    let ready = crate::booted::rest(standby.rest_address, "GET", "/readyz", &[], "").await;
    assert!(ready.starts_with("HTTP/1.1 200 OK\r\n"), "{ready}");

    let standby = standby.terminate().await;
    let leader = leader.terminate().await;
    leader.well();
    standby.well();
    assert!(!standby.stdout.contains(LEADING), "{}", standby.stdout);
}

#[tokio::test]
async fn at_sigkill_to_the_leader_the_standby_takes_the_lock_once_the_server_sees_it_gone() {
    let test_database = database::testing::test_database().await;
    let look = look(test_database.url()).await;
    let (leader, standby) = leader_and_standby("killed", test_database.url(), &[], &look).await;

    let killed = leader.signal("KILL").await;
    let ended = leader.ended(killed).await;
    assert_eq!(ended.status.code(), None, "{}", ended.status);
    assert!(!ended.stdout.contains(STOPPED), "{}", ended.stdout);
    standby.line(LEADING).await;
    until_advisory(&look, (1, 0)).await;

    standby.terminate().await.well();
}

#[tokio::test]
async fn the_gauges_come_from_the_leader_alone() {
    let test_database = database::testing::test_database().await;
    let collector = crate::collector::Collector::start().await;
    let endpoint = collector.endpoint();
    let environment = [("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.as_str())];
    let look = look(test_database.url()).await;
    let messages = "DELETE FROM outbox;
                    INSERT INTO outbox (
                      address, payload, created_at, attempts, available_at, last_error, dead_at,
                      expires_at, expired_at, tries_max, pause_first_ms, pause_max_ms, revivals,
                      kind, concurrency
                    ) VALUES
                      ('a-removed-message', '{}', now(), 0, now(), NULL, NULL, NULL, NULL, 12,
                       1000, 600000, 0, 'lasting', 'concurrent');
                    INSERT INTO projects (
                      public_id, slug, github_owner, github_repo, github_repo_id, installation_id,
                      default_branch, visibility, trusted_authors_only, trusted_authors,
                      allow_forks, default_labels, enabled, created_at, updated_at
                    ) VALUES (
                      '01950000-0000-7000-8000-000000000201', 'leader-demo', 'lorenzolfm',
                      'leader-demo', 555201, 555202, 'main', 'public', TRUE, '{lorenzolfm}',
                      FALSE, '{}', TRUE, now(), now()
                    );
                    INSERT INTO runs (
                      public_id, project_id, trigger_event, ref_name, head_sha, actor, state,
                      version, created_at, updated_at
                    ) VALUES (
                      '01950000-0000-7000-8000-000000000202',
                      (SELECT id FROM projects WHERE slug = 'leader-demo'),
                      'manual', 'refs/heads/main',
                      'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', 'lorenzolfm', 'pending', 1,
                      now(), now()
                    );
                    INSERT INTO jobs (
                      public_id, run_id, name, kind, depends_on, required_arch, required_labels,
                      spec_json, state, attempt, max_attempts, lease_id, summary_json, created_at,
                      updated_at
                    ) VALUES (
                      '01950000-0000-7000-8000-000000000203',
                      (SELECT id FROM runs
                       WHERE public_id = '01950000-0000-7000-8000-000000000202'),
                      'nix-flake-check', 'step', '{}', 'x86_64', '{}', '{}',
                      'queued', 0, 1, 0, '{}', now(), now()
                    )";
    look.batch_execute(messages).await.unwrap();
    let (leader, standby) =
        leader_and_standby("gauge", test_database.url(), &environment, &look).await;
    let health = crate::booted::rest(standby.rest_address, "GET", "/healthz", &[], "").await;
    assert!(health.starts_with("HTTP/1.1 204 No Content\r\n"), "{health}");
    standby.terminate().await.well();
    leader.terminate().await.well();

    let instance = |resource: &opentelemetry_proto::tonic::resource::v1::Resource| {
        crate::collector::attribute(&resource.attributes, "service.instance.id")
    };
    let logs = collector.logs();
    let leading = logs.iter().find(|(_, record)| crate::collector::body(record) == "leading");
    let leader_instance = instance(&leading.unwrap().0).unwrap();
    let metrics = collector.metrics();
    let instances: Vec<_> = metrics.iter().filter_map(|(resource, _)| instance(resource)).collect();
    assert!(instances.iter().any(|exported| *exported != leader_instance), "{instances:?}");

    let last_points = |name: &str, keys: &[&str]| {
        let gauges: Vec<_> = metrics.iter().filter(|(_, metric)| metric.name == name).collect();
        assert_ne!(gauges.len(), 0, "{name}: {metrics:?}");
        for (resource, _) in &gauges {
            assert_eq!(instance(resource).as_deref(), Some(leader_instance.as_str()), "{name}");
        }
        let (_, last) = gauges.last().unwrap();
        let Some(opentelemetry_proto::tonic::metrics::v1::metric::Data::Gauge(gauge)) = &last.data
        else {
            panic!("{last:?}")
        };
        let mut points: Vec<(Vec<String>, i64)> = gauge
            .data_points
            .iter()
            .map(|point| {
                let attribute = |key| crate::collector::attribute(&point.attributes, key).unwrap();
                let Some(opentelemetry_proto::tonic::metrics::v1::number_data_point::Value::AsInt(
                    count,
                )) = point.value
                else {
                    panic!("{point:?}")
                };
                (keys.iter().copied().map(attribute).collect(), count)
            })
            .collect();
        points.sort();
        points
    };
    let outbox = last_points("garimpo.outbox", &["message.state", "message.address"]);
    let each = [
        ("unhandled", "a-removed-message", 1),
        ("waiting", "deliver-notification", 0),
        ("waiting", "deliver-worker-gate-alert", 0),
        ("waiting", "github-before-merge", 0),
        ("waiting", "github-check-run", 0),
        ("waiting", "github-sync-project-config", 0),
    ]
    .map(|(state, address, count)| (vec![state.to_owned(), address.to_owned()], count));
    assert_eq!(outbox, each);

    let jobs = last_points("garimpo.jobs", &["project.slug", "check.name", "job.state"]);
    assert_eq!(
        jobs,
        [(vec!["leader-demo".to_owned(), "nix-flake-check".to_owned(), "queued".to_owned()], 1)]
    );

    let workers = last_points("garimpo.workers", &["worker.status"]);
    let statuses = [("draining", 0), ("gated", 0), ("offline", 0), ("online", 0), ("revoked", 0)]
        .map(|(status, count)| (vec![status.to_owned()], count));
    assert_eq!(workers, statuses);

    let overdue = last_points("garimpo.jobs.leases.overdue", &[]);
    assert_eq!(overdue, [(Vec::new(), 0)]);
}

async fn job_states(
    client: &tokio_postgres::Client,
) -> std::collections::BTreeMap<String, (String, i16)> {
    let rows = client
        .query("SELECT name::text, state::text, attempt::smallint FROM jobs ORDER BY id", &[])
        .await
        .unwrap();
    rows.into_iter()
        .map(|row| (row.get::<_, String>(0), (row.get::<_, String>(1), row.get::<_, i16>(2))))
        .collect()
}

async fn until_job_states(
    client: &tokio_postgres::Client,
    what: &str,
    ready: impl Fn(&std::collections::BTreeMap<String, (String, i16)>) -> bool,
) -> std::collections::BTreeMap<String, (String, i16)> {
    let waited = tokio::time::timeout(crate::WAIT_MAX, async {
        loop {
            let states = job_states(client).await;
            if ready(&states) {
                return states;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await;
    match waited {
        Ok(states) => states,
        Err(elapsed) => panic!("{what} ({elapsed}): {:?}", job_states(client).await),
    }
}

struct RestartProject {
    control: crate::proto::control_service_client::ControlServiceClient<crate::test_admin::Channel>,
    git_root: std::path::PathBuf,
    state_dir: std::path::PathBuf,
    token_file: std::path::PathBuf,
    project_id: i64,
    head_sha: String,
}

impl RestartProject {
    async fn new(
        test_database: &database::testing::TestDatabase,
        leader: &mut crate::booted::Booted,
        temp: &std::path::Path,
    ) -> Self {
        let git_root = temp.join("git");
        let state_dir = temp.join("worker-state");
        std::fs::create_dir_all(&git_root).unwrap();
        std::fs::create_dir_all(&state_dir).unwrap();
        let head_sha = crate::worker::create_bare_repo(&git_root, "lorenzolfm", "reap-restart");

        let channel = leader.channel().await;
        let mut control = crate::proto::control_service_client::ControlServiceClient::new(
            crate::test_admin::signed_in(test_database, channel).await,
        );
        let project = control
            .upsert_project(crate::proto::UpsertProjectRequest {
                slug: "reap-restart".to_owned(),
                github_owner: "lorenzolfm".to_owned(),
                github_repo: "reap-restart".to_owned(),
                github_repo_id: 246_001,
                installation_id: 246_002,
                visibility: Some(crate::proto::upsert_project_request::Visibility::Public(())),
                trust_policy: Some(
                    crate::proto::upsert_project_request::TrustPolicy::AnyAuthor(()),
                ),
                default_labels: Vec::new(),
                config_override_toml: None,
                enabled: true,
                cache_name: None,
                create_only: false,
                mode: None,
                default_branch: None,
            })
            .await
            .unwrap()
            .into_inner()
            .project
            .unwrap();
        let pairing = control
            .create_pairing_token(crate::proto::CreatePairingTokenRequest {
                labels: Vec::new(),
                ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                machine_name: None,
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            })
            .await
            .unwrap()
            .into_inner();
        let token_file = state_dir.join("pairing-token");
        std::fs::write(&token_file, format!("{}\n", pairing.token)).unwrap();

        Self { control, git_root, state_dir, token_file, project_id: project.id, head_sha }
    }

    async fn trigger(&mut self, jobs: &[(&str, u32)]) -> crate::proto::TriggerRunResponse {
        let job_count = jobs.len();
        assert!(job_count > 0);
        let arch = crate::worker::host_arch();
        let jobs = jobs
            .iter()
            .map(|&(name, max_attempts)| crate::proto::NewJobInput {
                name: name.to_owned(),
                kind: Some(crate::proto::JobKindInput {
                    kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                }),
                depends_on: Vec::new(),
                required_arch: Some(crate::proto::WorkerArchInput { arch: Some(arch) }),
                required_labels: Vec::new(),
                spec_json: "{}".to_owned(),
                max_attempts: Some(max_attempts),
                reuse_key: None,
            })
            .collect();

        let response = self
            .control
            .trigger_run(crate::proto::TriggerRunRequest {
                project_id: self.project_id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput {
                        base_sha: None,
                        inputs: std::collections::HashMap::new(),
                    },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: self.head_sha.clone(),
                actor: "lorenzolfm".to_owned(),
                jobs,
            })
            .await
            .unwrap()
            .into_inner();
        assert_eq!(response.jobs.len(), job_count);
        response
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restarted_worker_with_lost_jobs_leases_new_work_with_no_crons_rows() {
    let test_database = database::testing::test_database().await;
    let look = look(test_database.url()).await;
    let mut leader = crate::booted::Booted::start(
        "worker_restart_reap",
        test_database.url(),
        &[("GARIMPO_TEST_FAST_REAPER", "true")],
    )
    .await;
    leader.line(LEADING).await;

    let crons_before: i64 = look.query_one("SELECT count(*) FROM crons", &[]).await.unwrap().get(0);
    let cron_runs_before: i64 =
        look.query_one("SELECT count(*) FROM cron_runs", &[]).await.unwrap().get(0);
    assert_eq!((crons_before, cron_runs_before), (0, 0));

    let temp = crate::directory("worker_restart_reap_work");
    let mut project = RestartProject::new(&test_database, &mut leader, &temp).await;
    project.trigger(&[("lost-requeue", 2), ("lost-default", 1)]).await;
    let grpc_url = format!("http://{}", leader.grpc_address);
    let started = temp.join("started");
    std::fs::create_dir(&started).unwrap();
    let (worker1_shutdown, mut worker1_handle) = crate::worker::spawn_worker(
        &grpc_url,
        &project.state_dir,
        Some(project.token_file.clone()),
        &project.git_root,
        vec![
            "sh".to_owned(),
            "-c".to_owned(),
            r#": > "$1/$$" && exec sleep 60"#.to_owned(),
            "wait-for-crash".to_owned(),
            started.to_str().unwrap().to_owned(),
        ],
    );

    let starting =
        until_job_states(&look, "both commands started after checkout on worker 1", |states| {
            states.get("lost-requeue").is_some_and(|(state, _)| state == "running")
                && states.get("lost-default").is_some_and(|(state, _)| state == "running")
                && std::fs::read_dir(&started).unwrap().count() == 2
        });
    tokio::select! {
        _ = starting => {},
        result = &mut worker1_handle => panic!("worker 1 exited before checkout: {result:?}"),
    }

    project.trigger(&[("after-restart", 1)]).await;

    drop(worker1_shutdown);
    worker1_handle.abort();
    assert!(worker1_handle.await.unwrap_err().is_cancelled());

    let after_crash = job_states(&look).await;
    assert_eq!(after_crash.get("lost-requeue"), Some(&("running".to_owned(), 1)));
    assert_eq!(after_crash.get("lost-default"), Some(&("running".to_owned(), 1)));
    assert_eq!(after_crash.get("after-restart"), Some(&("queued".to_owned(), 0)));

    let (worker2_shutdown, mut worker2_handle) = crate::worker::spawn_worker(
        &grpc_url,
        &project.state_dir,
        None,
        &project.git_root,
        vec!["true".to_owned()],
    );

    let recovery = until_job_states(&look, "reaper frees slots and worker 2 finishes", |states| {
        states.get("lost-default").is_some_and(|(state, _)| state == "succeeded")
            && states.get("lost-requeue").is_some_and(|(state, _)| state == "succeeded")
            && states.get("after-restart").is_some_and(|(state, _)| state == "succeeded")
    });
    let recovered = tokio::select! {
        states = recovery => states,
        result = &mut worker2_handle => panic!("worker 2 exited before recovery: {result:?}"),
    };
    assert_eq!(recovered.get("lost-default"), Some(&("succeeded".to_owned(), 2)));
    assert_eq!(recovered.get("lost-requeue"), Some(&("succeeded".to_owned(), 2)));
    assert_eq!(recovered.get("after-restart"), Some(&("succeeded".to_owned(), 1)));

    let crons_after: i64 = look.query_one("SELECT count(*) FROM crons", &[]).await.unwrap().get(0);
    let cron_runs_after: i64 =
        look.query_one("SELECT count(*) FROM cron_runs", &[]).await.unwrap().get(0);
    assert_eq!((crons_after, cron_runs_after), (0, 0));

    worker2_shutdown.cancel();
    worker2_handle.await.unwrap().unwrap();
    leader.terminate().await.well();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worker_renews_the_same_lease_and_delivers_logs_across_a_server_restart() {
    let test_database = database::testing::test_database().await;
    let look = look(test_database.url()).await;
    let mut leader = crate::booted::Booted::start("before_restart", test_database.url(), &[]).await;
    leader.line(LEADING).await;
    let address = leader.grpc_address;
    let temp = crate::directory("server_restart_work");
    let mut project = RestartProject::new(&test_database, &mut leader, &temp).await;
    let job = project.trigger(&[("survivor", 1)]).await.jobs[0].id;
    let ttl = std::time::Duration::from_secs(18);
    let (shutdown, mut worker) = crate::worker::spawn_worker_with_ttl(
        "test-worker",
        &format!("http://{address}"),
        &project.state_dir,
        Some(project.token_file),
        &project.git_root,
        vec![
            "sh".to_owned(),
            "-ec".to_owned(),
            r#"echo before-restart
               until test -f "$1/down"; do sleep 0.1; done
               echo during-restart
               until test -f "$1/up"; do sleep 0.1; done
               echo after-restart"#
                .to_owned(),
            "restart".to_owned(),
            temp.to_str().unwrap().to_owned(),
        ],
        ttl,
    );

    let log = async || {
        let bytes: Vec<u8> = look
            .query_one(
                "SELECT coalesce(string_agg(data::bytea, ''::bytea ORDER BY seq), ''::bytea)
                 FROM job_log_chunks WHERE job_id = $1 AND stream = 'stdout'",
                &[&job],
            )
            .await
            .unwrap()
            .get(0);
        String::from_utf8(bytes).unwrap()
    };
    let started = tokio::time::timeout(crate::WAIT_MAX, async {
        while !log().await.contains("before-restart") {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    });
    tokio::select! {
        result = started => result.expect("worker did not upload its first log"),
        result = &mut worker => panic!("worker exited before restart: {result:?}"),
    }
    leader.terminate().await.well();
    let expiry: std::time::SystemTime = look
        .query_one("SELECT lease_expires_at FROM jobs WHERE id = $1 AND state = 'running'", &[&job])
        .await
        .unwrap()
        .get(0);
    std::fs::write(temp.join("down"), "").unwrap();
    tokio::time::sleep(ttl / 3 + std::time::Duration::from_millis(500)).await;

    let restarted = crate::booted::Booted::start(
        "after_restart",
        test_database.url(),
        &[("GRPC_SOCKET", &address.to_string())],
    )
    .await;
    restarted.line("deferring stale lease reaping").await;
    tokio::time::timeout(ttl, async {
        loop {
            let renewed: bool = look
                .query_one(
                    "SELECT EXISTS (SELECT 1 FROM jobs WHERE id = $1 AND state = 'running'
                     AND lease_id = 1 AND lease_expires_at > $2)",
                    &[&job, &expiry],
                )
                .await
                .unwrap()
                .get(0);
            if renewed {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the restarted server did not extend the original lease");
    std::fs::write(temp.join("up"), "").unwrap();
    let completed = until_job_states(&look, "worker finishes on its first lease", |states| {
        states.get("survivor").is_some_and(|(state, _)| state == "succeeded")
    })
    .await;
    assert_eq!(completed["survivor"].1, 1);
    assert_eq!(log().await, "before-restart\nduring-restart\nafter-restart\n");
    shutdown.cancel();
    tokio::time::timeout(crate::WAIT_MAX, worker).await.unwrap().unwrap().unwrap();
    restarted.terminate().await.well();
}
