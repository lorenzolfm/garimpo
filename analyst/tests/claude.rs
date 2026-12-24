#![cfg(test)]

use garimpo_analyst::harness::Harness as _;
use std::os::unix::fs::PermissionsExt as _;

const SIGNED_IN: &str = r#"{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty"}"#;

const ANSWERED: &str = r#"[
  {"type":"system","subtype":"init","apiKeySource":"none",
   "mcp_servers":[{"name":"garimpo","status":"connected"}]},
  {"type":"result","is_error":false,"structured_output":{"summary":"ok"}}
]"#;

struct Fake(std::path::PathBuf);

impl Fake {
    fn new(name: &str, status_json: &str, analysis: &str) -> Self {
        let home = std::env::temp_dir().join(format!("analyst-{name}-{}", std::process::id()));
        drop(std::fs::remove_dir_all(&home));
        std::fs::create_dir_all(&home).unwrap();
        let binary = home.join("claude");
        let script = format!(
            "#!/bin/sh\nset -eu\nif [ \"$1\" = auth ]; then\n  echo '{status_json}'\n  exit 0\nfi\n\
             {analysis}\n"
        );
        std::fs::write(&binary, script).unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).unwrap();
        Self(home)
    }

    fn harness(&self) -> garimpo_analyst::claude::Claude {
        #[expect(clippy::disallowed_methods, reason = "the fake needs the host's shell tools")]
        let path = std::env::var_os("PATH");
        let home = self.0.clone().into_os_string();
        let environment = garimpo_analyst::harness::Environment::from_lookup(|name| match name {
            "PATH" => path.clone(),
            "HOME" => Some(home.clone()),
            _ => None,
        });
        garimpo_analyst::claude::Claude::new(
            self.0.join("claude").to_str().unwrap().to_owned(),
            Some("sonnet".to_owned()),
            environment.unwrap(),
            garimpo_analyst::work_dir::WorkRoot::open(self.0.join("work")).unwrap(),
        )
    }

    fn wrote(&self, name: &str) -> String {
        std::fs::read_to_string(self.0.join(name)).unwrap()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.0));
    }
}

fn ask() -> garimpo_analyst::harness::Ask<'static> {
    garimpo_analyst::harness::Ask {
        prompt: "the prompt",
        images: &[],
        result_schema_json: r#"{"type":"object"}"#,
        mcp_url: "http://garimpo.test/mcp",
        mcp_token: "gmcp_secret",
        turns_max: 7,
    }
}

async fn run(
    fake: &Fake,
    cancel: tokio_util::sync::CancellationToken,
) -> garimpo_analyst::harness::Outcome {
    let harness = fake.harness();
    let limit = std::time::Duration::from_secs(20);
    tokio::time::timeout(limit, harness.run(&ask(), cancel)).await.unwrap()
}

#[tokio::test]
async fn claude_gets_only_the_read_tools_and_no_key() {
    let record = format!(
        "printf '%s\\n' \"$@\" > \"$HOME/args\"\nenv > \"$HOME/env\"\nls -A > \"$HOME/files\"\n\
         cat > \"$HOME/stdin\"\ncat <<'END'\n{ANSWERED}\nEND"
    );
    let fake = Fake::new("claude-args", SIGNED_IN, &record);
    let outcome = run(&fake, tokio_util::sync::CancellationToken::new()).await;
    let garimpo_analyst::harness::Outcome::Answered { result_json, .. } = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(result_json, r#"{"summary":"ok"}"#);
    assert_eq!(fake.wrote("stdin"), "the prompt");
    assert_eq!(fake.wrote("files"), "");

    let args = fake.wrote("args");
    let args: Vec<&str> = args.lines().collect();
    let value = |flag: &str| {
        let at = args.iter().position(|arg| *arg == flag).unwrap_or_else(|| panic!("{flag}"));
        args[at + 1]
    };
    assert_eq!(args[0], "-p");
    assert_eq!(value("--tools"), "");
    assert_eq!(value("--permission-mode"), "dontAsk");
    assert_eq!(value("--permission-prompts"), "none");
    assert_eq!(value("--setting-sources"), "");
    assert_eq!(value("--json-schema"), r#"{"type":"object"}"#);
    assert_eq!(value("--output-format"), "json");
    assert_eq!(value("--max-turns"), "7");
    assert_eq!(value("--model"), "sonnet");
    for flag in ["--strict-mcp-config", "--restricted", "--no-session-persistence"] {
        assert!(args.contains(&flag), "{flag}");
    }
    assert!(!args.iter().any(|arg| arg.contains("bare") || arg.contains("gmcp_secret")));
    let config: serde_json::Value = serde_json::from_str(value("--mcp-config")).unwrap();
    let servers = config["mcpServers"].as_object().unwrap();
    assert_eq!(servers.len(), 1);
    assert_eq!(servers["garimpo"]["url"], "http://garimpo.test/mcp");
    assert_eq!(servers["garimpo"]["timeout"], 180_000);
    let header = &servers["garimpo"]["headers"]["Authorization"];
    assert_eq!(*header, "Bearer ${GARIMPO_MCP_TOKEN}");
    let allowed: Vec<&str> = value("--allowedTools").split(',').collect();
    assert_eq!(allowed.len(), garimpo_analyst::claude::READ_TOOLS.len());
    assert!(allowed.iter().all(|tool| tool.starts_with("mcp__garimpo__")));

    let env = fake.wrote("env");
    let names: std::collections::BTreeSet<&str> =
        env.lines().filter_map(|line| line.split_once('=')).map(|(name, _)| name).collect();
    let of_the_shell = std::collections::BTreeSet::from(["OLDPWD", "PWD", "SHLVL", "_"]);
    assert_eq!(
        names.difference(&of_the_shell).copied().collect::<Vec<_>>(),
        [
            "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
            "DISABLE_AUTOUPDATER",
            "GARIMPO_MCP_TOKEN",
            "HOME",
            "PATH",
        ]
    );
}

#[tokio::test]
async fn claude_sees_the_images_beside_the_prompt() {
    let events: Vec<serde_json::Value> = serde_json::from_str(ANSWERED).unwrap();
    let lines: Vec<String> = events.iter().map(ToString::to_string).collect();
    let record = format!(
        "printf '%s\\n' \"$@\" > \"$HOME/args\"\ncat > \"$HOME/stdin\"\ncat <<'END'\n{}\nEND",
        lines.join("\n")
    );
    let fake = Fake::new("claude-images", SIGNED_IN, &record);
    let images = [garimpo_analyst::harness::Image {
        label: "The page at a desktop size".to_owned(),
        webp: b"RIFF".to_vec(),
    }];
    let seeing = garimpo_analyst::harness::Ask { images: &images, ..ask() };
    let harness = fake.harness();
    let cancel = tokio_util::sync::CancellationToken::new();
    let limit = std::time::Duration::from_secs(20);
    let outcome = tokio::time::timeout(limit, harness.run(&seeing, cancel)).await.unwrap();
    assert!(
        matches!(&outcome, garimpo_analyst::harness::Outcome::Answered { result_json, .. }
            if result_json == r#"{"summary":"ok"}"#),
        "{outcome:?}"
    );
    let args = fake.wrote("args");
    for pair in ["--output-format\nstream-json\n", "--input-format\nstream-json\n"] {
        assert!(args.contains(pair), "{args}");
    }
    let told = fake.wrote("stdin");
    assert_eq!(told.lines().count(), 1);
    let told: serde_json::Value = serde_json::from_str(&told).unwrap();
    let content = &told["message"]["content"];
    assert_eq!(content[0]["text"], "the prompt");
    assert_eq!(content[1]["text"], "The page at a desktop size");
    assert_eq!(content[2]["source"]["media_type"], "image/webp");
    assert_eq!(content[2]["source"]["data"], "UklGRg==");
}

#[tokio::test]
async fn claude_never_starts_an_analysis_without_a_subscription() {
    let key = r#"{"loggedIn":true,"authMethod":"api_key","apiProvider":"firstParty"}"#;
    let fake = Fake::new("claude-key", key, "touch \"$HOME/ran\"");
    let outcome = run(&fake, tokio_util::sync::CancellationToken::new()).await;
    assert!(
        matches!(
            outcome,
            garimpo_analyst::harness::Outcome::Paused {
                why: garimpo_analyst::harness::Pause::NotASubscription,
                ..
            }
        ),
        "{outcome:?}"
    );
    assert!(!fake.0.join("ran").exists());
}

#[tokio::test]
async fn cancelling_stops_claude_and_what_it_started() {
    let fake = Fake::new(
        "claude-cancel",
        SIGNED_IN,
        "sleep 600 &\necho $! > \"$HOME/child.partial\"\n\
         mv \"$HOME/child.partial\" \"$HOME/child\"\nwait",
    );
    let cancel = tokio_util::sync::CancellationToken::new();
    let started = async {
        while !fake.0.join("child").exists() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        cancel.cancel();
    };
    let (outcome, ()) = tokio::join!(run(&fake, cancel.clone()), started);
    assert_eq!(outcome, garimpo_analyst::harness::Outcome::Failed { usage: None });
    let child: i32 = fake.wrote("child").trim().parse().unwrap();
    let child = rustix::process::Pid::from_raw(child).unwrap();
    let gone = async {
        while rustix::process::test_kill_process(child).is_ok() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(10), gone).await.unwrap();
}

struct PredictedFile(std::path::PathBuf);

impl Drop for PredictedFile {
    fn drop(&mut self) {
        drop(std::fs::remove_file(&self.0));
    }
}

#[tokio::test]
async fn claude_uses_private_work_root_and_ignores_predicted_temp_path() {
    let predicted = std::env::temp_dir().join(format!("garimpo-analyst-{}-0", std::process::id()));
    std::fs::write(&predicted, b"keep").unwrap();
    let _guard = PredictedFile(predicted.clone());

    let record = format!("pwd > \"$HOME/cwd\"\ncat <<'END'\n{ANSWERED}\nEND");
    let fake = Fake::new("claude-work-root", SIGNED_IN, &record);
    let outcome = run(&fake, tokio_util::sync::CancellationToken::new()).await;
    let garimpo_analyst::harness::Outcome::Answered { result_json, .. } = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(result_json, r#"{"summary":"ok"}"#);

    let work_root = fake.0.join("work").canonicalize().unwrap();
    assert_eq!(std::fs::metadata(&work_root).unwrap().permissions().mode() & 0o777, 0o700);
    let cwd = std::path::PathBuf::from(fake.wrote("cwd").trim());
    assert_eq!(cwd.parent(), Some(work_root.as_path()));
    assert!(!cwd.exists());
    assert_eq!(std::fs::read(&predicted).unwrap(), b"keep");
}
