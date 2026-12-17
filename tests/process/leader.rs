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
        ("waiting", "github-check-run", 0),
        ("waiting", "github-sync-project-config", 0),
        ("waiting", "sentinel-github-write", 0),
        ("waiting", "sentinel-webhook-triage", 0),
    ]
    .map(|(state, address, count)| (vec![state.to_owned(), address.to_owned()], count));
    assert_eq!(outbox, each);

    let jobs = last_points("garimpo.jobs", &["project.slug", "check.name", "job.state"]);
    assert_eq!(
        jobs,
        [(vec!["leader-demo".to_owned(), "nix-flake-check".to_owned(), "queued".to_owned()], 1)]
    );

    let workers = last_points("garimpo.workers", &["worker.status"]);
    let statuses = [("draining", 0), ("offline", 0), ("online", 0), ("revoked", 0)]
        .map(|(status, count)| (vec![status.to_owned()], count));
    assert_eq!(workers, statuses);

    let overdue = last_points("garimpo.jobs.leases.overdue", &[]);
    assert_eq!(overdue, [(Vec::new(), 0)]);
}

fn run_git(dir: &std::path::Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args(["-c", "user.name=garimpo", "-c", "user.email=garimpo@example.invalid"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn create_bare_repo(root: &std::path::Path, owner: &str, repo: &str) -> String {
    let author = root.join("author");
    std::fs::create_dir_all(&author).unwrap();
    run_git(&author, &["init", "--quiet", "--initial-branch=main"]);
    std::fs::write(author.join("README.md"), "test repo\n").unwrap();
    run_git(&author, &["add", "README.md"]);
    run_git(&author, &["commit", "--quiet", "-m", "initial"]);
    let sha = run_git(&author, &["rev-parse", "HEAD"]);
    let owner_dir = root.join(owner);
    std::fs::create_dir_all(&owner_dir).unwrap();
    let bare = owner_dir.join(format!("{repo}.git"));
    run_git(
        root,
        &["clone", "--quiet", "--bare", &author.to_string_lossy(), &bare.to_string_lossy()],
    );
    sha
}

fn spawn_worker(
    grpc_url: &str,
    state_dir: &std::path::Path,
    token_file: Option<std::path::PathBuf>,
    git_root: &std::path::Path,
    command: Vec<String>,
) -> (
    tokio_util::sync::CancellationToken,
    tokio::task::JoinHandle<Result<(), garimpo_worker::agent::Error>>,
) {
    let options = garimpo_worker::options::RunOptions {
        server: grpc_url.to_owned(),
        name: "restart-worker".to_owned(),
        state_dir: state_dir.to_path_buf(),
        token_file,
        github_token_file: None,
        max_concurrency: std::num::NonZeroU16::new(2).unwrap(),
        labels: Vec::new(),
        command,
        git_base_url: format!("file://{}", git_root.display()),
        lease_ttl: std::time::Duration::from_secs(3),
        job_timeout: std::time::Duration::from_mins(1),
        nix_binary: "nix".to_owned(),
        nix_eval_jobs_binary: "nix-eval-jobs".to_owned(),
        memory_ceiling_mib: garimpo_worker::nix::HOMELAB_2_NIX_DAEMON_CEILING,
        batch: None,
    };
    let runtime_env = garimpo_worker::secrets::WorkerRuntimeEnv {
        nix_remote: Some("local".to_owned()),
        ..garimpo_worker::secrets::WorkerRuntimeEnv::from_host_minimal()
    };
    let shutdown = tokio_util::sync::CancellationToken::new();
    let worker_shutdown = shutdown.clone();
    let handle = tokio::spawn(garimpo_worker::agent::serve_with_runtime(
        options,
        runtime_env,
        std::time::Duration::from_millis(50),
        worker_shutdown,
    ));
    (shutdown, handle)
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

fn bearer_rpc<T>(message: T, token: &str) -> tonic::Request<T> {
    let mut request = tonic::Request::new(message);
    request.metadata_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
    request
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restarted_worker_with_lost_jobs_leases_new_work_with_no_crons_rows() {
    let test_database = database::testing::test_database().await;
    let look = look(test_database.url()).await;
    let name = "worker_restart_reap";
    let granter =
        crate::admin::run(name, test_database.url(), crate::admin::KEYS, "granter@example.com\n")
            .await;
    let operator =
        crate::admin::run(name, test_database.url(), crate::admin::KEYS, "operator@example.com\n")
            .await;
    assert!(granter.status.success(), "{granter:?}");
    assert!(operator.status.success(), "{operator:?}");
    let granter = String::from_utf8(granter.stdout).unwrap();
    let operator = String::from_utf8(operator.stdout).unwrap();
    let leader = crate::booted::Booted::start(name, test_database.url(), &[]).await;
    leader.line(LEADING).await;

    let crons_before: i64 = look.query_one("SELECT count(*) FROM crons", &[]).await.unwrap().get(0);
    let cron_runs_before: i64 =
        look.query_one("SELECT count(*) FROM cron_runs", &[]).await.unwrap().get(0);
    assert_eq!((crons_before, cron_runs_before), (0, 0));

    let temp = crate::directory("worker_restart_reap_work");
    let git_root = temp.join("git");
    let state_dir = temp.join("worker-state");
    std::fs::create_dir_all(&git_root).unwrap();
    std::fs::create_dir_all(&state_dir).unwrap();
    let head_sha = create_bare_repo(&git_root, "lorenzolfm", "reap-restart");

    let admin_channel =
        tonic::transport::Endpoint::from_shared(format!("http://{}", leader.admin_address))
            .unwrap()
            .connect()
            .await
            .unwrap();
    let mut admin =
        crate::admin_proto::admin_service_client::AdminServiceClient::new(admin_channel.clone());
    let granter_token =
        crate::admin::token_after_password_change(&mut admin, "granter@example.com", &granter)
            .await;
    let admin_token =
        crate::admin::token_after_password_change(&mut admin, "operator@example.com", &operator)
            .await;
    let operator_public_id = crate::admin::shown(&operator, "public id").to_owned();
    for method in [
        "/garimpo.v1.ControlService/UpsertProject",
        "/garimpo.v1.ControlService/CreatePairingToken",
        "/garimpo.v1.ControlService/TriggerRun",
    ] {
        let proof = crate::admin_proto::PasswordProof {
            password: crate::admin::CHANGED_PASSWORD.to_owned(),
            second_factor: Some(crate::admin_proto::password_proof::SecondFactor::None(())),
        };
        let grant = crate::admin_proto::GrantPermissionRequest {
            public_id: operator_public_id.clone(),
            method: method.to_owned(),
            expiry: Some(crate::admin_proto::grant_permission_request::Expiry::Never(())),
            proof: Some(crate::admin_proto::StepUpProof {
                by: Some(crate::admin_proto::step_up_proof::By::Password(proof)),
            }),
        };
        admin.grant_permission(bearer_rpc(grant, &granter_token)).await.unwrap();
    }

    let mut control =
        crate::proto::control_service_client::ControlServiceClient::new(admin_channel);
    let project = control
        .upsert_project(bearer_rpc(
            crate::proto::UpsertProjectRequest {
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
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .project
        .unwrap();
    let pairing = control
        .create_pairing_token(bearer_rpc(
            crate::proto::CreatePairingTokenRequest {
                labels: Vec::new(),
                ttl: Some(prost_types::Duration { seconds: 600, nanos: 0 }),
                machine_name: None,
            },
            &admin_token,
        ))
        .await
        .unwrap()
        .into_inner();
    let token_file = state_dir.join("pairing-token");
    std::fs::write(&token_file, format!("{}\n", pairing.token)).unwrap();

    let arch = match garimpo_worker::HostInfo::detect().unwrap().nix_system() {
        garimpo_worker::NixSystem::X86_64Linux
        | garimpo_worker::NixSystem::X86_64Darwin
        | garimpo_worker::NixSystem::I686Linux => crate::proto::worker_arch_input::Arch::X8664(()),
        garimpo_worker::NixSystem::Aarch64Linux | garimpo_worker::NixSystem::Aarch64Darwin => {
            crate::proto::worker_arch_input::Arch::Aarch64(())
        },
    };
    let make_job = |name: &str, max_attempts: u32| crate::proto::NewJobInput {
        name: name.to_owned(),
        kind: Some(crate::proto::JobKindInput {
            kind: Some(crate::proto::job_kind_input::Kind::Step(())),
        }),
        depends_on: Vec::new(),
        required_arch: Some(crate::proto::WorkerArchInput { arch: Some(arch) }),
        required_labels: Vec::new(),
        spec_json: "{}".to_owned(),
        max_attempts: Some(max_attempts),
    };

    control
        .trigger_run(bearer_rpc(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput { base_sha: None },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha: head_sha.clone(),
                actor: "lorenzolfm".to_owned(),
                jobs: vec![make_job("lost-requeue", 2), make_job("lost-terminal", 1)],
            },
            &admin_token,
        ))
        .await
        .unwrap();

    let grpc_url = format!("http://{}", leader.grpc_address);
    let started = temp.join("started");
    std::fs::create_dir(&started).unwrap();
    let (worker1_shutdown, worker1_handle) = spawn_worker(
        &grpc_url,
        &state_dir,
        Some(token_file),
        &git_root,
        vec![
            "sh".to_owned(),
            "-c".to_owned(),
            r#": > "$1/$$" && exec sleep 60"#.to_owned(),
            "wait-for-crash".to_owned(),
            started.to_str().unwrap().to_owned(),
        ],
    );

    until_job_states(&look, "both commands started after checkout on worker 1", |states| {
        states.get("lost-requeue").is_some_and(|(state, _)| state == "running")
            && states.get("lost-terminal").is_some_and(|(state, _)| state == "running")
            && std::fs::read_dir(&started).unwrap().count() == 2
    })
    .await;

    control
        .trigger_run(bearer_rpc(
            crate::proto::TriggerRunRequest {
                project_id: project.id,
                trigger: Some(crate::proto::trigger_run_request::Trigger::Manual(
                    crate::proto::ManualTriggerInput { base_sha: None },
                )),
                ref_name: "refs/heads/main".to_owned(),
                head_sha,
                actor: "lorenzolfm".to_owned(),
                jobs: vec![make_job("after-restart", 1)],
            },
            &admin_token,
        ))
        .await
        .unwrap();

    drop(worker1_shutdown);
    worker1_handle.abort();
    assert!(worker1_handle.await.unwrap_err().is_cancelled());

    let after_crash = job_states(&look).await;
    assert_eq!(after_crash.get("lost-requeue"), Some(&("running".to_owned(), 1)));
    assert_eq!(after_crash.get("lost-terminal"), Some(&("running".to_owned(), 1)));
    assert_eq!(after_crash.get("after-restart"), Some(&("queued".to_owned(), 0)));

    let (worker2_shutdown, mut worker2_handle) =
        spawn_worker(&grpc_url, &state_dir, None, &git_root, vec!["true".to_owned()]);

    let recovery = until_job_states(&look, "reaper frees slots and worker 2 finishes", |states| {
        states.get("lost-terminal").is_some_and(|(state, _)| state == "worker_lost")
            && states.get("lost-requeue").is_some_and(|(state, _)| state == "succeeded")
            && states.get("after-restart").is_some_and(|(state, _)| state == "succeeded")
    });
    let recovered = tokio::select! {
        states = recovery => states,
        result = &mut worker2_handle => panic!("worker 2 exited before recovery: {result:?}"),
    };
    assert_eq!(recovered.get("lost-terminal"), Some(&("worker_lost".to_owned(), 1)));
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
