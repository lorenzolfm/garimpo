type ControlClient =
    crate::proto::control_service_client::ControlServiceClient<tonic::transport::Channel>;
type WorkerClient =
    crate::proto::worker_service_client::WorkerServiceClient<tonic::transport::Channel>;

const PATIENCE: std::time::Duration = std::time::Duration::from_secs(60);
const SECRET: &str = "fake-deploy-credential-07";

fn bearer_request<T>(message: T, token: &str) -> tonic::Request<T> {
    let mut request = tonic::Request::new(message);
    request.metadata_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
    request
}

fn git(directory: &std::path::Path, arguments: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .output()
        .unwrap();
    assert!(output.status.success(), "git {arguments:?} failed");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn host_arch() -> crate::proto::WorkerArchInput {
    let arch = if cfg!(target_arch = "x86_64") {
        crate::proto::worker_arch_input::Arch::X8664(())
    } else {
        crate::proto::worker_arch_input::Arch::Aarch64(())
    };
    crate::proto::WorkerArchInput { arch: Some(arch) }
}

struct Deploys {
    served: crate::testing::Served,
    control: ControlClient,
    admin_token: String,
    worker: WorkerClient,
    checker: String,
    project: i64,
    root: std::path::PathBuf,
}

impl Deploys {
    async fn start() -> Self {
        let served = crate::testing::Served::start().await.unwrap();
        let mut control = ControlClient::connect(served.admin_url.clone()).await.unwrap();
        let admin_token = crate::testing::control_admin_token(
            served.test_database.database_url(),
            &served.admin_url,
            &features::admin_permissions::Permission::CONTROL_PLANE,
        )
        .await;
        let mut worker = WorkerClient::connect(served.grpc_url.clone()).await.unwrap();
        let root = std::env::temp_dir().join(format!("garimpo-prepare-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("author")).unwrap();
        std::fs::create_dir_all(root.join("git/lorenzolfm")).unwrap();
        git(&root.join("author"), &["init", "--quiet", "--initial-branch=main"]);
        let bare = root.join("git/lorenzolfm/prepared.git");
        git(&root, &["init", "--quiet", "--bare", &bare.to_string_lossy()]);
        git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
        let project = control
            .upsert_project(bearer_request(
                crate::proto::UpsertProjectRequest {
                    slug: "prepared".to_owned(),
                    github_owner: "lorenzolfm".to_owned(),
                    github_repo: "prepared".to_owned(),
                    github_repo_id: 7_703,
                    installation_id: 2_002,
                    visibility: Some(crate::proto::upsert_project_request::Visibility::Private(())),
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
        control
            .upsert_project_secret(bearer_request(
                crate::proto::UpsertProjectSecretRequest {
                    project_id: project.id,
                    name: "DEPLOY_TOKEN".to_owned(),
                    branch_pattern: "refs/heads/main".to_owned(),
                    plaintext_value: SECRET.as_bytes().to_vec(),
                },
                &admin_token,
            ))
            .await
            .unwrap();
        let pairing_token = pairing_token(&mut control, &admin_token).await;
        let target = if cfg!(target_arch = "x86_64") {
            crate::proto::worker_target_input::Target::X8664Linux(())
        } else {
            crate::proto::worker_target_input::Target::Aarch64Linux(())
        };
        let checker = worker
            .pair(crate::proto::PairRequest {
                pairing_token,
                name: "checker".to_owned(),
                target: Some(crate::proto::WorkerTargetInput { target: Some(target) }),
                hardware: Some(crate::proto::WorkerHardware {
                    cpu_cores: 8,
                    memory_mib: 16_384,
                    disk_free_mib: 50_000,
                }),
                capabilities: Some(crate::proto::WorkerCapabilities {
                    nix: false,
                    nix_eval_jobs: false,
                    podman: false,
                    docker: false,
                    fuzz: false,
                    batch_lane: None,
                }),
                labels: Vec::new(),
                max_concurrency: 1,
                accepting_work: true,
                budget: None,
                supports_budget_leasing: false,
            })
            .await
            .unwrap()
            .into_inner()
            .bearer_token;
        Self { served, control, admin_token, worker, checker, project: project.id, root }
    }

    async fn deploy_worker(
        &mut self,
        shutdown: &tokio_util::sync::CancellationToken,
    ) -> tokio::task::JoinHandle<Result<(), garimpo_worker::agent::Error>> {
        let token_file = self.root.join("pairing-token");
        let token = pairing_token(&mut self.control, &self.admin_token).await;
        std::fs::write(&token_file, token).unwrap();
        let options = garimpo_worker::options::RunOptions {
            role: garimpo_worker::options::Role::Deploy,
            pause_file: None,
            server: self.served.grpc_url.clone(),
            name: "deployer".to_owned(),
            state_dir: self.root.join("state"),
            token_file: Some(token_file),
            github_token_file: None,
            max_concurrency: std::num::NonZeroU16::MIN,
            labels: vec!["deploy".to_owned()],
            command: vec!["true".to_owned()],
            git_base_url: format!("file://{}", self.root.join("git").display()),
            lease_ttl: std::time::Duration::from_secs(10),
            job_timeout: PATIENCE,
            nix_binary: "/nonexistent/garimpo-no-nix".to_owned(),
            nix_eval_jobs_binary: "/nonexistent/garimpo-no-nix-eval-jobs".to_owned(),
            memory_ceiling_mib: garimpo_worker::nix::HOMELAB_2_NIX_DAEMON_CEILING,
            ci_slot_memory_mib: garimpo_worker::options::CI_SLOT_MEMORY_DEFAULT,
            batch: None,
            gate: None,
            nix_daemon_cgroup: None,
            nix_daemon_observer: None,
            owner_active_cmd: None,
            nix_gc: None,
            budget: None,
        };
        tokio::spawn(garimpo_worker::agent::serve_with_runtime(
            options,
            garimpo_worker::secrets::WorkerRuntimeEnv::from_host_minimal(),
            std::time::Duration::from_millis(50),
            shutdown.clone(),
        ))
    }

    fn commit(&self, prepare_script: &str) -> String {
        let deploy = format!("[ \"$DEPLOY_TOKEN\" = {SECRET} ] || exit 9\necho the deploy ran\n");
        self.commit_scripts(prepare_script, &deploy)
    }

    fn commit_scripts(&self, prepare_script: &str, deploy_script: &str) -> String {
        let author = self.root.join("author");
        let ran = self.root.display();
        std::fs::write(
            author.join("ci.toml"),
            format!(
                r#"[[steps]]
name = "build"
command = "true"

[[steps]]
name = "deploy"
needs = ["build"]
secrets = ["DEPLOY_TOKEN"]
command = ["bash", "deploy.sh"]
env = {{ GARIMPO_PREPARE = "bash prepare.sh {ran}" }}
"#
            ),
        )
        .unwrap();
        std::fs::write(author.join("prepare.sh"), prepare_script).unwrap();
        std::fs::write(author.join("deploy.sh"), deploy_script).unwrap();
        git(&author, &["add", "."]);
        git(&author, &["commit", "--quiet", "-m", "push"]);
        let bare = self.root.join("git/lorenzolfm/prepared.git");
        git(&author, &["push", "--quiet", &bare.to_string_lossy(), "main"]);
        git(&author, &["rev-parse", "HEAD"])
    }

    async fn push(&mut self, head_sha: String) -> Push {
        let step =
            |name: &str, depends_on: &[&str], spec: serde_json::Value| crate::proto::NewJobInput {
                name: name.to_owned(),
                kind: Some(crate::proto::JobKindInput {
                    kind: Some(crate::proto::job_kind_input::Kind::Step(())),
                }),
                depends_on: depends_on.iter().map(|&need| need.to_owned()).collect(),
                required_arch: Some(host_arch()),
                required_labels: Vec::new(),
                spec_json: spec.to_string(),
                max_attempts: Some(1),
                reuse_key: None,
            };
        let deploy = serde_json::json!({
            "ci_toml_step": "deploy", "secrets": ["DEPLOY_TOKEN"], "prepare": true,
        });
        let triggered = self
            .control
            .trigger_run(bearer_request(
                crate::proto::TriggerRunRequest {
                    project_id: self.project,
                    trigger: Some(crate::proto::trigger_run_request::Trigger::Push(
                        crate::proto::PushTriggerInput { base_sha: None },
                    )),
                    ref_name: "refs/heads/main".to_owned(),
                    head_sha,
                    actor: "lorenzolfm".to_owned(),
                    jobs: vec![
                        step("build", &[], serde_json::json!({"ci_toml_step": "build"})),
                        step("deploy", &["build"], deploy),
                    ],
                },
                &self.admin_token,
            ))
            .await
            .unwrap()
            .into_inner();
        let id_of = |name: &str| triggered.jobs.iter().find(|job| job.name == name).unwrap().id;
        Push { run: triggered.run.unwrap().id, build: id_of("build"), deploy: id_of("deploy") }
    }

    async fn finish_checks(&mut self, push: &Push, passed: bool) {
        let lease = crate::proto::LeaseJobRequest { lease_ttl: None, lane: None };
        let lease = bearer_request(lease, &self.checker);
        let leased = self.worker.lease_job(lease).await.unwrap().into_inner().assignment.unwrap();
        let (job_id, lease_id) = (leased.job.unwrap().id, leased.lease_id);
        assert_eq!(job_id, push.build);
        let renewal = crate::proto::RenewLeaseRequest {
            job_id,
            lease_id,
            lease_ttl: None,
            mark_running: true,
        };
        self.worker.renew_lease(bearer_request(renewal, &self.checker)).await.unwrap();
        let outcome = if passed {
            crate::proto::complete_job_request::Outcome::Succeeded(
                crate::proto::JobSucceededInput { summary_markdown: None },
            )
        } else {
            crate::proto::complete_job_request::Outcome::Failed(crate::proto::JobFailedInput {
                exit_code: Some(1),
                summary_markdown: None,
            })
        };
        let completion = crate::proto::CompleteJobRequest {
            job_id,
            lease_id,
            outcome: Some(outcome),
            ..crate::proto::CompleteJobRequest::default()
        };
        self.worker.complete_job(bearer_request(completion, &self.checker)).await.unwrap();
    }

    async fn until<Found>(
        &mut self,
        push: &Push,
        found: impl Fn(crate::proto::GetRunResponse) -> Option<Found>,
    ) -> Found {
        tokio::time::timeout(PATIENCE, async {
            loop {
                let request = bearer_request(
                    crate::proto::GetRunRequest { run_id: push.run },
                    &self.admin_token,
                );
                let run = self.control.get_run(request).await.unwrap().into_inner();
                if let Some(found) = found(run) {
                    break found;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap()
    }

    async fn gate_reason(&mut self) -> String {
        tokio::time::timeout(PATIENCE, async {
            loop {
                let listed = self
                    .control
                    .list_workers(bearer_request(
                        crate::proto::ListWorkersRequest::default(),
                        &self.admin_token,
                    ))
                    .await
                    .unwrap()
                    .into_inner();
                let deployer = listed.workers.into_iter().find(|worker| worker.name == "deployer");
                if let Some(gate) = deployer.unwrap().gate {
                    break gate.reason;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap()
    }

    async fn deployed(&mut self, push: &Push) -> String {
        let run = self.until(push, |got| got.run.filter(|run| run.finished_at.is_some())).await;
        let mut stream = self
            .control
            .stream_job_logs(bearer_request(
                crate::proto::StreamJobLogsRequest {
                    job_id: push.deploy,
                    after_seq: None,
                    follow: false,
                },
                &self.admin_token,
            ))
            .await
            .unwrap()
            .into_inner();
        let mut log = Vec::new();
        while let Some(item) = stream.message().await.unwrap() {
            log.extend(item.chunk.unwrap().data);
        }
        let log = String::from_utf8(log).unwrap();
        assert_eq!(run.state(), crate::proto::RunState::Succeeded, "{log}");
        log
    }

    fn scratch_dirs(&self) -> Vec<std::ffi::OsString> {
        std::fs::read_dir(self.root.join("state/jobs"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect()
    }
}

async fn wait_until(what: &str, holds: impl Fn() -> bool) {
    tokio::time::timeout(PATIENCE, async {
        while !holds() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what} never happened"));
}

struct Push {
    run: i64,
    build: i64,
    deploy: i64,
}

async fn pairing_token(control: &mut ControlClient, admin_token: &str) -> String {
    control
        .create_pairing_token(bearer_request(
            crate::proto::CreatePairingTokenRequest {
                labels: Vec::new(),
                ttl: None,
                machine_name: None,
                code_rule: Some(crate::proto::WorkerCodeRule {
                    rule: Some(crate::proto::worker_code_rule::Rule::AnyRun(())),
                }),
            },
            admin_token,
        ))
        .await
        .unwrap()
        .into_inner()
        .token
}

fn assert_in_order(log: &str, expected: &[&str]) {
    let mut rest = log;
    for line in expected {
        let Some((_, after)) = rest.split_once(line) else {
            panic!("{line:?} is missing or out of order in:\n{log}");
        };
        rest = after;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deploy_worker_prepares_deploys_while_their_checks_run() {
    let mut deploys = Deploys::start().await;
    let first =
        deploys.commit("echo \"prepared with ${DEPLOY_TOKEN:-no secret}\"\ntouch \"$1/first\"\n");
    let second = deploys.commit(
        "if [ ! -e \"$1/blocked\" ]; then touch \"$1/blocked\"; sleep 600; fi\n\
         echo prepared again\ntouch \"$1/second\"\n",
    );
    let third = deploys
        .commit("touch \"$1/third\"\nwhile [ ! -e \"$1/go\" ]; do sleep 0.05; done\nexit 3\n");
    let fourth = deploys.commit("touch \"$1/fourth\"\nsleep 600\n");

    let shutdown = tokio_util::sync::CancellationToken::new();
    let worker = deploys.deploy_worker(&shutdown).await;
    let root = deploys.root.clone();
    let made = |file: &'static str| {
        let path = root.join(file);
        wait_until(file, move || path.exists())
    };

    let first = deploys.push(first).await;
    made("first").await;
    let second = deploys.push(second).await;
    made("blocked").await;

    deploys.finish_checks(&first, true).await;
    let log = deploys.deployed(&first).await;
    assert_in_order(
        &log,
        &[
            "prepared with no secret\n",
            "[garimpo-worker] this step's prepare command passed after ",
            "the deploy ran\n",
        ],
    );
    assert!(!log.contains(SECRET), "{log}");

    made("second").await;
    deploys.finish_checks(&second, true).await;
    assert_in_order(
        &deploys.deployed(&second).await,
        &["prepared again\n", "this step's prepare command passed after ", "the deploy ran\n"],
    );

    let third = deploys.push(third).await;
    made("third").await;
    deploys.finish_checks(&third, true).await;
    deploys
        .until(&third, |got| {
            let deploy = got.jobs.into_iter().find(|job| job.id == third.deploy)?;
            (deploy.state() != crate::proto::JobState::Queued).then_some(())
        })
        .await;
    std::fs::write(root.join("go"), "").unwrap();
    assert_in_order(
        &deploys.deployed(&third).await,
        &[
            "waiting for the prepare command that this worker runs to end\n",
            "this step's prepare command failed after ",
            "code 3",
            "the deploy ran\n",
        ],
    );

    let fourth = deploys.push(fourth).await;
    made("fourth").await;
    assert_eq!(deploys.scratch_dirs(), [&*format!("prepare-{}", fourth.deploy)]);
    deploys.finish_checks(&fourth, false).await;
    wait_until("the end of a pointless prepare command", || deploys.scratch_dirs().is_empty())
        .await;

    shutdown.cancel();
    worker.await.unwrap().unwrap();
    std::fs::remove_dir_all(&root).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deploy_behind_one_that_replaces_the_worker_runs_once_on_the_new_worker() {
    let mut deploys = Deploys::start().await;
    let root = deploys.root.clone();
    let files = root.display();
    let replacing = deploys.commit_scripts(
        "true\n",
        &format!(
            "touch '{files}/replacing'\nwhile [ ! -e '{files}/go' ]; do sleep 0.05; done\n\
             touch \"$GARIMPO_REPLACES_WORKER\"\n"
        ),
    );
    let waiting = deploys.commit_scripts("true\n", &format!("echo ran >>'{files}/waiting'\n"));

    let stop_old = tokio_util::sync::CancellationToken::new();
    let old_worker = deploys.deploy_worker(&stop_old).await;
    let replacing = deploys.push(replacing).await;
    deploys.finish_checks(&replacing, true).await;
    wait_until("the deploy that replaces the worker", || root.join("replacing").exists()).await;
    let waiting = deploys.push(waiting).await;
    deploys.finish_checks(&waiting, true).await;
    std::fs::write(root.join("go"), "").unwrap();
    let log = deploys.deployed(&replacing).await;
    assert!(log.contains("step deploy of prepared replaces this worker"), "{log}");
    let reason = deploys.gate_reason().await;
    assert!(reason.starts_with("step deploy of prepared replaces this worker"), "{reason}");

    stop_old.cancel();
    old_worker.await.unwrap().unwrap();
    let state = deploys
        .until(&waiting, |got| got.jobs.into_iter().find(|job| job.id == waiting.deploy))
        .await
        .state();
    assert_eq!(state, crate::proto::JobState::Queued);

    let stop_new = tokio_util::sync::CancellationToken::new();
    let new_worker = deploys.deploy_worker(&stop_new).await;
    deploys.deployed(&waiting).await;
    assert_eq!(std::fs::read_to_string(root.join("waiting")).unwrap(), "ran\n");

    stop_new.cancel();
    new_worker.await.unwrap().unwrap();
    std::fs::remove_dir_all(&root).unwrap();
}
