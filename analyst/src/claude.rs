use base64::Engine as _;

pub const NAME: &str = "claude";

pub const READ_TOOLS: [&str; 20] = [
    "list_integrations",
    "run_saved_query",
    "query_database",
    "read_github",
    "read_page",
    "audit_page",
    "list_signals",
    "query_metrics",
    "query_logs",
    "query_traces",
    "list_projects",
    "list_runs",
    "get_run",
    "job_log",
    "list_crashes",
    "list_schedules",
    "list_fuzz_targets_and_runs",
    "list_mutation_runs",
    "list_insights",
    "get_project_observability",
];

pub const TOOL_CALL_MAX: std::time::Duration = std::time::Duration::from_mins(3);

const MCP_SERVER: &str = "garimpo";
const MCP_TOKEN_VARIABLE: &str = "GARIMPO_MCP_TOKEN";
const SUBSCRIPTION_LOGINS: [&str; 2] = ["claude.ai", "oauth_token"];
const FIRST_PARTY: &str = "firstParty";
const OUTPUT_BYTES_MAX: u64 = 64 * 1024 * 1024;
const STATUS_BYTES_MAX: u64 = 64 * 1024;
const STATUS_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const MODEL_BYTES_MAX: usize = 64;
const COST_USD_MAX: f64 = 10_000.0;
const PAUSE_DEFAULT: std::time::Duration = std::time::Duration::from_mins(15);
const PAUSE_MAX: std::time::Duration = std::time::Duration::from_hours(8 * 24);
const PROVIDER_DOWN_PAUSE: std::time::Duration = std::time::Duration::from_mins(5);

pub struct Claude {
    binary: String,
    model: Option<String>,
    environment: crate::harness::Environment,
    work_root: std::sync::Arc<crate::work_dir::WorkRoot>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Login {
    logged_in: bool,
    auth_method: Option<String>,
    api_provider: Option<String>,
    api_key_source: Option<String>,
}

fn refusal(status_json: &[u8]) -> Option<crate::harness::Pause> {
    let Ok(login) = serde_json::from_slice::<Login>(status_json) else {
        return Some(crate::harness::Pause::SignedOut);
    };
    if !login.logged_in {
        return Some(crate::harness::Pause::SignedOut);
    }
    let subscription =
        login.auth_method.is_some_and(|method| SUBSCRIPTION_LOGINS.contains(&method.as_str()))
            && login.api_provider.as_deref() == Some(FIRST_PARTY)
            && login.api_key_source.is_none();
    (!subscription).then_some(crate::harness::Pause::NotASubscription)
}

const fn paused(why: crate::harness::Pause, lasts: std::time::Duration) -> crate::harness::Outcome {
    crate::harness::Outcome::Paused { why, lasts }
}

fn until(resets_at: Option<u64>, now: std::time::Duration) -> std::time::Duration {
    resets_at
        .map(std::time::Duration::from_secs)
        .and_then(|at| at.checked_sub(now))
        .filter(|left| !left.is_zero())
        .map_or(PAUSE_DEFAULT, |left| left.min(PAUSE_MAX))
}

fn since_epoch() -> std::time::Duration {
    #[expect(
        clippy::disallowed_methods,
        reason = "a usage limit resets at a wall-clock time, and the runner has no database"
    )]
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or(std::time::Duration::ZERO)
}

fn usage(result: &serde_json::Value) -> crate::harness::Usage {
    let count = |name: &str| result["usage"][name].as_u64().unwrap_or(0);
    let is_model = |model: &str| {
        model.len() <= MODEL_BYTES_MAX
            && model.starts_with(|first: char| first.is_ascii_alphanumeric())
            && model.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"[]._:-".contains(&byte))
    };
    let model = result["modelUsage"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, _)| is_model(name))
        .max_by_key(|(_, used)| used["outputTokens"].as_u64().unwrap_or(0))
        .map(|(name, _)| name.clone());
    crate::harness::Usage {
        model,
        input_tokens: count("input_tokens")
            .saturating_add(count("cache_creation_input_tokens"))
            .saturating_add(count("cache_read_input_tokens")),
        output_tokens: count("output_tokens"),
        cost_microusd: result["total_cost_usd"].as_f64().and_then(microusd),
    }
}

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value was checked to be a small positive number"
)]
fn microusd(usd: f64) -> Option<u64> {
    (0.0..=COST_USD_MAX).contains(&usd).then(|| (usd * 1_000_000.0).round() as u64)
}

fn events(stdout: &[u8]) -> Option<Vec<serde_json::Value>> {
    if let Ok(events) = serde_json::from_slice(stdout) {
        return Some(events);
    }
    let lines = stdout.split(|byte| *byte == b'\n').filter(|line| !line.is_empty());
    lines.map(|line| serde_json::from_slice(line).ok()).collect()
}

fn message(ask: &crate::harness::Ask<'_>) -> String {
    let mut content = vec![serde_json::json!({ "type": "text", "text": ask.prompt })];
    for image in ask.images {
        let data = base64::engine::general_purpose::STANDARD.encode(&image.webp);
        content.push(serde_json::json!({ "type": "text", "text": image.label }));
        content.push(serde_json::json!({
            "type": "image",
            "source": { "type": "base64", "media_type": "image/webp", "data": data }
        }));
    }
    let message = serde_json::json!({
        "type": "user", "message": { "role": "user", "content": content }
    });
    format!("{message}\n")
}

fn outcome(stdout: &[u8], now: std::time::Duration) -> crate::harness::Outcome {
    let failed = crate::harness::Outcome::Failed { usage: None };
    let Some(events) = events(stdout) else {
        return failed;
    };
    let of_type = |kind: &'static str| events.iter().filter(move |event| event["type"] == kind);
    let Some(started) = of_type("system").find(|event| event["subtype"] == "init") else {
        return failed;
    };
    if started["apiKeySource"] != "none" {
        return paused(crate::harness::Pause::NotASubscription, PAUSE_DEFAULT);
    }
    let Some(result) = of_type("result").next_back() else {
        return failed;
    };
    let limits = || of_type("rate_limit_event").map(|event| &event["rate_limit_info"]);
    let rejected = limits().rfind(|limit| limit["status"] == "rejected");
    if result["is_error"] != false {
        let reset = || until(rejected.and_then(|limit| limit["resetsAt"].as_u64()), now);
        return match result["api_error_status"].as_u64() {
            Some(429) => paused(crate::harness::Pause::UsageLimit, reset()),
            _ if rejected.is_some() => paused(crate::harness::Pause::UsageLimit, reset()),
            Some(401 | 403) => paused(crate::harness::Pause::SignedOut, PAUSE_DEFAULT),
            Some(500..) => paused(crate::harness::Pause::ProviderDown, PROVIDER_DOWN_PAUSE),
            Some(_) | None => crate::harness::Outcome::Failed { usage: Some(usage(result)) },
        };
    }
    let used = usage(result);
    let connected = started["mcp_servers"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|server| server["name"] == MCP_SERVER && server["status"] == "connected");
    if !connected {
        tracing::warn!("claude didn't reach garimpo's MCP server");
        return crate::harness::Outcome::Failed { usage: Some(used) };
    }
    let answer = &result["structured_output"];
    if !answer.is_object() {
        return crate::harness::Outcome::InvalidAnswer { usage: used };
    }
    let extra = limits().rfind(|limit| limit["isUsingOverage"] == true);
    crate::harness::Outcome::Answered {
        result_json: answer.to_string(),
        usage: used,
        pause: extra.map(|limit| until(limit["resetsAt"].as_u64(), now)),
    }
}

fn allowed_tools() -> String {
    READ_TOOLS.map(|tool| format!("mcp__{MCP_SERVER}__{tool}")).join(",")
}

impl Claude {
    #[must_use]
    pub fn new(
        binary: String,
        model: Option<String>,
        environment: crate::harness::Environment,
        work_root: impl Into<std::sync::Arc<crate::work_dir::WorkRoot>>,
    ) -> Self {
        Self { binary, model, environment, work_root: work_root.into() }
    }

    fn command(&self, work_dir: &crate::work_dir::WorkDir) -> tokio::process::Command {
        let mut command = tokio::process::Command::new(&self.binary);
        self.environment.apply(&mut command);
        command
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
            .env("DISABLE_AUTOUPDATER", "1")
            .current_dir(work_dir.path());
        command
    }

    fn analysis(
        &self,
        ask: &crate::harness::Ask<'_>,
        work_dir: &crate::work_dir::WorkDir,
    ) -> tokio::process::Command {
        let mcp_config = serde_json::json!({ "mcpServers": { MCP_SERVER: {
            "type": "http",
            "url": ask.mcp_url,
            "timeout": u64::try_from(TOOL_CALL_MAX.as_millis()).unwrap_or(u64::MAX),
            "headers": { "Authorization": format!("Bearer ${{{MCP_TOKEN_VARIABLE}}}") }
        } } });
        let mut command = self.command(work_dir);
        command
            .env(MCP_TOKEN_VARIABLE, ask.mcp_token)
            .arg("-p")
            .args(["--tools", ""])
            .arg("--strict-mcp-config")
            .args(["--mcp-config", &mcp_config.to_string()])
            .args(["--allowedTools", &allowed_tools()])
            .args(["--permission-mode", "dontAsk"])
            .args(["--permission-prompts", "none"])
            .arg("--restricted")
            .arg("--disable-slash-commands")
            .arg("--no-session-persistence")
            .args(["--setting-sources", ""])
            .args(["--json-schema", ask.result_schema_json])
            .args(["--output-format", if ask.images.is_empty() { "json" } else { "stream-json" }])
            .arg("--verbose")
            .args(["--max-turns", &ask.turns_max.to_string()]);
        if !ask.images.is_empty() {
            command.args(["--input-format", "stream-json"]);
        }
        if let Some(model) = &self.model {
            command.args(["--model", model]);
        }
        command
    }

    async fn refuses(
        &self,
        work_dir: &crate::work_dir::WorkDir,
        cancel: &tokio_util::sync::CancellationToken,
    ) -> Option<crate::harness::Outcome> {
        let mut command = self.command(work_dir);
        command.args(["auth", "status", "--json"]);
        let asked = crate::process::run(&mut command, b"", STATUS_BYTES_MAX, cancel);
        let why = match tokio::time::timeout(STATUS_TIMEOUT, asked).await {
            Ok(crate::process::End::Finished(finished)) => refusal(&finished.stdout)?,
            Ok(crate::process::End::Cancelled) => {
                return Some(crate::harness::Outcome::Failed { usage: None });
            },
            Ok(crate::process::End::NotStarted(error)) => {
                tracing::warn!(binary = self.binary, %error, "claude didn't start");
                crate::harness::Pause::NotInstalled
            },
            Ok(crate::process::End::TooMuchOutput | crate::process::End::Broken(_)) | Err(_) => {
                crate::harness::Pause::NotInstalled
            },
        };
        Some(paused(why, PAUSE_DEFAULT))
    }

    async fn analyze(
        &self,
        ask: &crate::harness::Ask<'_>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> crate::harness::Outcome {
        let failed = crate::harness::Outcome::Failed { usage: None };
        let work_dir = match crate::work_dir::WorkDir::new(&self.work_root) {
            Ok(work_dir) => work_dir,
            Err(error) => {
                tracing::error!(%error, "failed to make an empty work folder");
                return failed;
            },
        };
        if let Some(refused) = self.refuses(&work_dir, &cancel).await {
            return refused;
        }
        let mut command = self.analysis(ask, &work_dir);
        let stdin = if ask.images.is_empty() { ask.prompt.to_owned() } else { message(ask) };
        let ended = crate::process::run(&mut command, stdin.as_bytes(), OUTPUT_BYTES_MAX, &cancel);
        match ended.await {
            crate::process::End::Finished(finished) => {
                let outcome = outcome(&finished.stdout, since_epoch());
                if !finished.status.success() {
                    tracing::warn!(status = %finished.status, "claude exited with an error");
                }
                outcome
            },
            crate::process::End::NotStarted(error) => {
                tracing::warn!(binary = self.binary, %error, "claude didn't start");
                paused(crate::harness::Pause::NotInstalled, PAUSE_DEFAULT)
            },
            crate::process::End::TooMuchOutput => {
                tracing::warn!("claude wrote more than {OUTPUT_BYTES_MAX} bytes");
                failed
            },
            crate::process::End::Broken(error) => {
                tracing::warn!(%error, "lost touch with claude");
                failed
            },
            crate::process::End::Cancelled => failed,
        }
    }
}

impl crate::harness::Harness for Claude {
    fn name(&self) -> &'static str {
        NAME
    }

    fn run<'a>(
        &'a self,
        ask: &'a crate::harness::Ask<'a>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> crate::harness::Running<'a> {
        Box::pin(self.analyze(ask, cancel))
    }
}

#[cfg(test)]
mod tests {
    const NOW: std::time::Duration = std::time::Duration::from_secs(1_000);

    fn init() -> serde_json::Value {
        serde_json::json!({
            "type": "system",
            "subtype": "init",
            "apiKeySource": "none",
            "mcp_servers": [{ "name": "garimpo", "status": "connected" }]
        })
    }

    fn result(more: &serde_json::Value) -> serde_json::Value {
        let mut result = serde_json::json!({
            "type": "result",
            "subtype": "success",
            "is_error": false,
            "api_error_status": null,
            "structured_output": { "summary": "ok" },
            "usage": {
                "input_tokens": 1,
                "cache_creation_input_tokens": 20,
                "cache_read_input_tokens": 300,
                "output_tokens": 4
            },
            "modelUsage": {
                "a-small-model": { "outputTokens": 1 },
                "claude-opus-5-5": { "outputTokens": 3 }
            }
        });
        for (name, value) in more.as_object().unwrap() {
            result[name] = value.clone();
        }
        result
    }

    fn outcome(events: &[serde_json::Value]) -> crate::harness::Outcome {
        crate::claude::outcome(&serde_json::to_vec(events).unwrap(), NOW)
    }

    fn used() -> crate::harness::Usage {
        crate::harness::Usage {
            model: Some("claude-opus-5-5".to_owned()),
            input_tokens: 321,
            output_tokens: 4,
            cost_microusd: None,
        }
    }

    fn limit(info: &serde_json::Value) -> serde_json::Value {
        serde_json::json!({ "type": "rate_limit_event", "rate_limit_info": info })
    }

    #[test]
    fn a_cost_is_whole_microdollars_or_missing() {
        let cost = |usd: serde_json::Value| {
            crate::claude::usage(&serde_json::json!({ "total_cost_usd": usd })).cost_microusd
        };
        assert_eq!(cost(serde_json::json!(0.123_456_7)), Some(123_457));
        assert_eq!(cost(serde_json::json!(0)), Some(0));
        assert_eq!(cost(serde_json::json!(-0.5)), None);
        assert_eq!(cost(serde_json::json!(crate::claude::COST_USD_MAX * 2.0)), None);
        assert_eq!(cost(serde_json::json!("1")), None);
    }

    #[test]
    fn an_answer_carries_its_model_and_every_token() {
        let none = serde_json::json!({});
        let allowed = limit(&serde_json::json!({ "status": "allowed", "isUsingOverage": false }));
        assert_eq!(
            outcome(&[init(), allowed, result(&none)]),
            crate::harness::Outcome::Answered {
                result_json: r#"{"summary":"ok"}"#.to_owned(),
                usage: used(),
                pause: None,
            }
        );
        let overage = limit(&serde_json::json!({
            "status": "allowed", "isUsingOverage": true, "resetsAt": 1_600
        }));
        let crate::harness::Outcome::Answered { pause, .. } =
            outcome(&[init(), overage, result(&none)])
        else {
            panic!("paid extra usage still gives an answer");
        };
        assert_eq!(pause, Some(std::time::Duration::from_mins(10)));
    }

    #[test]
    fn a_usage_limit_pauses_until_its_reset_and_is_no_failure() {
        let error = result(&serde_json::json!({ "is_error": true, "api_error_status": 429 }));
        let paused = |seconds| crate::harness::Outcome::Paused {
            why: crate::harness::Pause::UsageLimit,
            lasts: std::time::Duration::from_secs(seconds),
        };
        let reset = |at: u64| {
            let info = serde_json::json!({ "status": "rejected", "resetsAt": at });
            outcome(&[init(), limit(&info), error.clone()])
        };
        assert_eq!(reset(4_600), paused(3_600));
        assert_eq!(reset(999), paused(900));
        assert_eq!(reset(u64::MAX), paused(8 * 24 * 3_600));
        assert_eq!(outcome(&[init(), error.clone()]), paused(900));
    }

    #[test]
    fn other_errors_are_told_apart() {
        let error = |more: serde_json::Value| {
            let mut result = result(&more);
            result["is_error"] = true.into();
            outcome(&[init(), result])
        };
        let why = |outcome: crate::harness::Outcome| match outcome {
            crate::harness::Outcome::Paused { why, .. } => why,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            why(error(serde_json::json!({ "api_error_status": 401 }))),
            crate::harness::Pause::SignedOut
        );
        assert_eq!(
            why(error(serde_json::json!({ "api_error_status": 529 }))),
            crate::harness::Pause::ProviderDown
        );
        assert_eq!(
            error(serde_json::json!({ "subtype": "error_max_turns" })),
            crate::harness::Outcome::Failed { usage: Some(used()) }
        );

        let mut keyed = init();
        keyed["apiKeySource"] = "ANTHROPIC_API_KEY".into();
        assert_eq!(
            why(outcome(&[keyed, result(&serde_json::json!({}))])),
            crate::harness::Pause::NotASubscription
        );
        let mut apart = init();
        apart["mcp_servers"][0]["status"] = "failed".into();
        assert_eq!(
            outcome(&[apart, result(&serde_json::json!({}))]),
            crate::harness::Outcome::Failed { usage: Some(used()) }
        );
    }

    #[test]
    fn output_that_is_no_answer_is_never_taken_for_one() {
        for answer in [serde_json::Value::Null, "text".into(), serde_json::json!([])] {
            let result = result(&serde_json::json!({ "structured_output": answer }));
            assert_eq!(
                outcome(&[init(), result]),
                crate::harness::Outcome::InvalidAnswer { usage: used() }
            );
        }
        for garbage in ["", "{", "{}", "[]", "[1]", r#"[{"type":"result"}]"#] {
            assert_eq!(
                crate::claude::outcome(garbage.as_bytes(), NOW),
                crate::harness::Outcome::Failed { usage: None },
                "{garbage}"
            );
        }
    }

    #[test]
    fn only_a_subscription_login_may_run() {
        let login = |method: &str| {
            serde_json::json!({
                "loggedIn": true, "authMethod": method, "apiProvider": "firstParty"
            })
        };
        let refusal = |status: &serde_json::Value| {
            crate::claude::refusal(&serde_json::to_vec(status).unwrap())
        };
        assert_eq!(refusal(&login("claude.ai")), None);
        assert_eq!(refusal(&login("oauth_token")), None);

        let key = Some(crate::harness::Pause::NotASubscription);
        assert_eq!(refusal(&login("api_key")), key);
        assert_eq!(refusal(&login("a new method")), key);
        let mut keyed = login("claude.ai");
        keyed["apiKeySource"] = "ANTHROPIC_API_KEY".into();
        assert_eq!(refusal(&keyed), key);
        let mut elsewhere = login("claude.ai");
        elsewhere["apiProvider"] = "bedrock".into();
        assert_eq!(refusal(&elsewhere), key);

        let signed_out = Some(crate::harness::Pause::SignedOut);
        let mut out = login("none");
        out["loggedIn"] = false.into();
        assert_eq!(refusal(&out), signed_out);
        assert_eq!(crate::claude::refusal(b"not json"), signed_out);
    }
}
