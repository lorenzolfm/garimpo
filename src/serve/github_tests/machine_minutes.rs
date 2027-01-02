const BASE_SHA: &str = "9999999999999999999999999999999999999999";
pub(super) const CHECK_NAME: &str = "garimpo / machine minutes";
const MINUTE_MS: u64 = 60_000;
const CONFIG: &str = r#"
[project]
slug = "garimpo"
repo_url = "https://github.com/lorenzolfm/garimpo"
default_branch = "main"

[[fuzz_targets]]
name = "parser"
image = "ghcr.io/lorenzolfm/garimpo-fuzz:main"
binary = "/targets/parser"
default_duration_seconds = 60
cpu_millicores = 500
memory_mib = 256

[machine_minutes]
max_increase = 10
accept_label = "costs-more"
"#;

#[derive(Clone, Copy)]
enum Build {
    Took { wall_minutes: u64, cpu_minutes: u64 },
    Cached,
    Skipped,
}

impl Build {
    fn spec(self, name: &str) -> serde_json::Value {
        let flake_attr = format!("checks.x86_64-linux.{name}");
        match self {
            Self::Took { .. } | Self::Cached => serde_json::json!({
                "flake_attr": flake_attr,
                "drv_path": format!("/nix/store/{}-{name}.drv", "a".repeat(32)),
            }),
            Self::Skipped => {
                serde_json::json!({ "flake_attr": flake_attr, "skip_reason": "paths" })
            },
        }
    }

    fn stats(self) -> crate::proto::JobExecutionStats {
        let (built, wall_time_ms, cpu_time_ms) = match self {
            Self::Took { wall_minutes, cpu_minutes } => {
                (1, wall_minutes * MINUTE_MS, cpu_minutes * MINUTE_MS)
            },
            Self::Cached => (0, 900, 100),
            Self::Skipped => unreachable!("no worker gets a skipped job"),
        };
        crate::proto::JobExecutionStats {
            nix_builds: Some(crate::proto::NixBuildCounts { built, cached: 1 - built }),
            resources: Some(crate::proto::JobResourceUsage {
                peak_memory_mib: None,
                cpu_time_ms: Some(cpu_time_ms),
                cpu_cores_millicores: None,
                wall_time_ms: Some(wall_time_ms),
            }),
            ..Default::default()
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Check {
    method: String,
    path: String,
    conclusion: String,
    title: String,
}

struct Leased {
    run_id: i64,
    job_id: i64,
    lease_id: i64,
    name: String,
}

struct Budget {
    harness: crate::serve::github_tests::WalkingHarness,
    control: crate::serve::github_tests::ControlClient,
    worker: crate::serve::github_tests::WorkerClient,
    bearer: String,
    deliveries: u32,
}

impl Budget {
    async fn start() -> Self {
        let harness = crate::serve::github_tests::WalkingHarness::start(false).await;
        let (control, worker, bearer) =
            crate::serve::github_tests::setup_push_worker(&harness).await;
        Self { harness, control, worker, bearer, deliveries: 0 }
    }

    async fn deliver(&mut self, number: u64, sha: &str, change: &serde_json::Value) {
        let repo = serde_json::json!({
            "id": crate::serve::github_tests::REPO_ID, "owner": { "login": "lorenzolfm" }
        });
        let opened = crate::serve::github_tests::pr_payload(
            crate::serve::github_tests::REPO_ID,
            &repo,
            "lorenzolfm",
            "lorenzolfm",
            number,
            sha,
            BASE_SHA,
        );
        let mut payload: serde_json::Value = serde_json::from_slice(&opened).unwrap();
        payload["action"] = change["action"].clone();
        payload["pull_request"]["state"] = change["state"].clone();
        payload["pull_request"]["merged"] = change["merged"].clone();
        payload["pull_request"]["updated_at"] = serde_json::json!("2026-12-26T00:00:00Z");
        self.deliveries += 1;
        let body = serde_json::to_vec(&payload).unwrap();
        let signature = crate::serve::github_tests::sign_webhook(
            crate::serve::github_tests::WEBHOOK_SECRET,
            &body,
        );
        let (status, answer) = crate::serve::github_tests::send_http(
            self.harness.webhook_addr,
            http::Method::POST,
            "/webhooks/github",
            &[
                ("x-github-delivery", &format!("del-budget-{}", self.deliveries)),
                ("x-github-event", "pull_request"),
                ("x-hub-signature-256", &signature),
            ],
            body,
        )
        .await;
        assert!(status.is_success(), "{status}: {}", String::from_utf8_lossy(&answer));
    }

    async fn push(&mut self, number: u64, action: &str, sha: &str, jobs: &[(&str, Build)]) {
        let change = serde_json::json!({ "action": action, "state": "open", "merged": false });
        self.deliver(number, sha, &change).await;
        let eval = self.lease(sha).await;
        let reported = jobs
            .iter()
            .map(|(name, build)| crate::proto::NewJobInput {
                name: (*name).to_owned(),
                kind: Some(crate::proto::JobKindInput {
                    kind: Some(crate::proto::job_kind_input::Kind::NixBuild(())),
                }),
                depends_on: Vec::new(),
                required_arch: Some(crate::proto::WorkerArchInput {
                    arch: Some(crate::proto::worker_arch_input::Arch::X8664(())),
                }),
                required_labels: vec!["ci-server".to_owned()],
                spec_json: build.spec(name).to_string(),
                max_attempts: Some(1),
                reuse_key: None,
            })
            .collect();
        self.worker
            .report_eval_jobs(crate::serve::github_tests::bearer_request(
                crate::proto::ReportEvalJobsRequest {
                    eval_job_id: eval.job_id,
                    lease_id: eval.lease_id,
                    jobs: reported,
                    head_tree: None,
                },
                &self.bearer,
            ))
            .await
            .unwrap();
        self.complete(&eval, Build::Took { wall_minutes: 1, cpu_minutes: 1 }).await;
        for _ in jobs.iter().filter(|(_, build)| !matches!(build, Build::Skipped)) {
            let leased = self.lease(sha).await;
            let (_, build) = jobs.iter().find(|(name, _)| *name == leased.name).unwrap();
            self.complete(&leased, *build).await;
        }
        crate::serve::github_tests::wait_until_handled::<features::github::ReportCheckRun>(
            &self.harness.public_db.pool(),
            features::github::MACHINE_MINUTES_RUN_FIELD,
            &eval.run_id.to_string(),
        )
        .await;
    }

    async fn lease(&mut self, sha: &str) -> Leased {
        let leased = crate::serve::github_tests::wait_for_lease(&mut self.worker, &self.bearer)
            .await
            .unwrap();
        let run = leased.run.unwrap();
        assert_eq!(run.head_sha, sha);
        let job = leased.job.unwrap();
        self.worker
            .renew_lease(crate::serve::github_tests::bearer_request(
                crate::proto::RenewLeaseRequest {
                    job_id: job.id,
                    lease_id: leased.lease_id,
                    lease_ttl: Some(prost_types::Duration { seconds: 60, nanos: 0 }),
                    mark_running: true,
                },
                &self.bearer,
            ))
            .await
            .unwrap();
        Leased { run_id: run.id, job_id: job.id, lease_id: leased.lease_id, name: job.name }
    }

    async fn complete(&mut self, leased: &Leased, build: Build) {
        self.worker
            .complete_job(crate::serve::github_tests::bearer_request(
                crate::proto::CompleteJobRequest {
                    job_id: leased.job_id,
                    lease_id: leased.lease_id,
                    outcome: Some(crate::proto::complete_job_request::Outcome::Succeeded(
                        crate::proto::JobSucceededInput { summary_markdown: Some("ok".to_owned()) },
                    )),
                    stats: Some(build.stats()),
                    summary_json: None,
                },
                &self.bearer,
            ))
            .await
            .unwrap();
    }

    async fn relabel(&mut self, number: u64, sha: &str, action: &str, labels: &[&str]) {
        let labels = labels.iter().map(|&label| label.to_owned()).collect();
        self.harness.mock_state.pull_request_labels.lock().await.insert(number, labels);
        let change = serde_json::json!({ "action": action, "state": "open", "merged": false });
        self.deliver(number, sha, &change).await;
    }

    async fn requests(&self) -> Vec<crate::serve::github_tests::RecordedRequest> {
        let recorded = self.harness.mock_state.recorded().await;
        recorded.into_iter().filter(|request| request.body["name"] == CHECK_NAME).collect()
    }

    async fn check(&self, nth: usize) -> Check {
        let request = tokio::time::timeout(crate::serve::github_tests::WAIT_MAX, async {
            loop {
                if let Some(request) = self.requests().await.into_iter().nth(nth) {
                    return request;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for machine minutes report {nth}"));
        assert_eq!(request.body["status"], "completed");
        Check {
            method: request.method,
            path: request.path,
            conclusion: request.body["conclusion"].as_str().unwrap().to_owned(),
            title: request.body["output"]["title"].as_str().unwrap().to_owned(),
        }
    }
}

pub(super) async fn configure(
    control: &mut crate::serve::github_tests::ControlClient,
    mode: crate::proto::ProjectMode,
) {
    configure_with_visibility(
        control,
        mode,
        crate::proto::upsert_project_request::Visibility::Private(()),
    )
    .await;
}

async fn configure_with_visibility(
    control: &mut crate::serve::github_tests::ControlClient,
    mode: crate::proto::ProjectMode,
    visibility: crate::proto::upsert_project_request::Visibility,
) {
    control
        .upsert_project(crate::proto::UpsertProjectRequest {
            slug: "garimpo".to_owned(),
            github_owner: "lorenzolfm".to_owned(),
            github_repo: "garimpo".to_owned(),
            github_repo_id: crate::serve::github_tests::REPO_ID,
            installation_id: crate::serve::github_tests::INSTALLATION_ID,
            visibility: Some(visibility),
            trust_policy: Some(
                crate::proto::upsert_project_request::TrustPolicy::TrustedAuthorsOnly(
                    crate::proto::TrustedAuthorsPolicyInput {
                        trusted_authors: vec!["lorenzolfm".to_owned()],
                        allow_forks: false,
                    },
                ),
            ),
            default_labels: vec!["ci-server".to_owned()],
            config_override_toml: Some(CONFIG.to_owned()),
            enabled: true,
            cache_name: None,
            create_only: false,
            mode: Some(i32::from(mode)),
            default_branch: None,
        })
        .await
        .unwrap();
}

fn sha(digit: char) -> String {
    digit.to_string().repeat(40)
}

#[tokio::test]
async fn a_pull_request_with_a_costly_new_check_fails_until_its_label_accepts_it() {
    let mut budget = Budget::start().await;
    let usual =
        [("test", Build::Took { wall_minutes: 4, cpu_minutes: 30 }), ("webCheck", Build::Skipped)];
    let merged = serde_json::json!({ "action": "closed", "state": "closed", "merged": true });

    budget.push(1, "opened", &sha('1'), &usual).await;
    budget.deliver(1, &sha('1'), &merged).await;
    configure(&mut budget.control, crate::proto::ProjectMode::Gate).await;
    for (number, digit) in [(2, '2'), (3, '3')] {
        budget.push(number, "opened", &sha(digit), &usual).await;
        budget.deliver(number, &sha(digit), &merged).await;
    }

    let costly = sha('4');
    let jobs = [
        ("test", Build::Cached),
        ("quickstart", Build::Took { wall_minutes: 14, cpu_minutes: 20 }),
        ("webCheck", Build::Took { wall_minutes: 25, cpu_minutes: 50 }),
    ];
    budget.push(4, "opened", &costly, &jobs).await;

    let created = "/repos/lorenzolfm/garimpo/check-runs";
    for nth in 0..2 {
        let check = budget.check(nth).await;
        assert_eq!(check.conclusion, "neutral");
        assert_eq!(check.title, "Too few merged pull requests to compare with");
    }
    let check = |method: &str, path: &str, conclusion: &str, title: &str| Check {
        method: method.to_owned(),
        path: path.to_owned(),
        conclusion: conclusion.to_owned(),
        title: title.to_owned(),
    };
    let over = "+14.0 machine minutes, over the limit of 10";
    assert_eq!(budget.check(2).await, check("POST", created, "failure", over));
    let requests = budget.requests().await;
    let heads: Vec<_> = requests.iter().map(|request| request.body["head_sha"].clone()).collect();
    assert_eq!(heads, [sha('2'), sha('3'), costly.clone()]);
    let output = &requests[2].body["output"];
    assert!(output["summary"].as_str().unwrap().contains("add the label `costs-more`"), "{output}");
    let text = output["text"].as_str().unwrap();
    assert!(text.contains("| `quickstart` | 14.0 | – | – | **+14.0** (new) |"), "{text}");
    assert!(text.contains("| `test` | cached | 4.0 | 4.0 | 0 |"), "{text}");
    assert!(text.contains("| `nix-eval` | 1.0 | 1.0 | 1.0 | 0 |"), "{text}");
    assert!(text.contains("| `webCheck` | 25.0 | – | – | 0 |"), "{text}");

    budget.relabel(4, &costly, "labeled", &["bug", "Costs-More"]).await;
    let accepted = budget.check(3).await;
    assert_eq!(accepted.method, "PATCH");
    assert!(accepted.path.starts_with(&format!("{created}/")), "{}", accepted.path);
    assert_eq!(accepted.conclusion, "success");
    assert_eq!(accepted.title, "+14.0 machine minutes, accepted by a label");

    budget.relabel(4, &costly, "unlabeled", &["bug"]).await;
    assert_eq!(budget.check(4).await, check("PATCH", &accepted.path, "failure", over));

    let docs_only = sha('5');
    let cached = [("test", Build::Cached), ("quickstart", Build::Cached)];
    budget.push(4, "synchronize", &docs_only, &cached).await;
    assert_eq!(budget.check(5).await, check("POST", created, "failure", over));

    configure(&mut budget.control, crate::proto::ProjectMode::Shadow).await;
    budget.relabel(4, &docs_only, "labeled", &["bug"]).await;
    let shadow = budget.check(6).await;
    assert_eq!((shadow.method.as_str(), shadow.conclusion.as_str()), ("PATCH", "neutral"));
    assert_ne!(shadow.path, accepted.path);
    assert_eq!(budget.requests().await.len(), 7);
}

#[tokio::test]
async fn public_project_machine_minutes_check_run_links_to_github_pull_request() {
    let mut budget = Budget::start().await;
    configure_with_visibility(
        &mut budget.control,
        crate::proto::ProjectMode::Gate,
        crate::proto::upsert_project_request::Visibility::Public(()),
    )
    .await;
    let usual = [("test", Build::Took { wall_minutes: 4, cpu_minutes: 30 })];
    budget.push(12, "opened", &sha('a'), &usual).await;

    let check = budget.check(0).await;
    assert_eq!(check.method, "POST");
    let requests = budget.requests().await;
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].body["details_url"], "https://github.com/lorenzolfm/garimpo/pull/12");

    let recorded = budget.harness.mock_state.recorded().await;
    let check_run_requests: Vec<_> =
        recorded.iter().filter(|request| request.path.contains("/check-runs")).collect();
    assert!(!check_run_requests.is_empty());
    for request in check_run_requests {
        let serialized = serde_json::to_string(&request.body).unwrap();
        assert!(
            !serialized.contains(crate::serve::github_tests::DETAILS_BASE),
            "private console URL leaked: {serialized}",
        );
    }
}
