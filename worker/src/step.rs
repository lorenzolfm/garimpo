const CONTAINER_PIDS_LIMIT: &str = "2048";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepError {
    MissingSecret { step: String, secret: String },
    SecretNotAllowedForPullRequest { step: String, secret: String },
    SecretMasker(crate::secrets::SecretMaskerError),
    InvalidWorkspacePath(String),
    InvalidWorkingDirectory { path: String, reason: &'static str },
    Io(String),
}

impl std::fmt::Display for StepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingSecret { step, secret } => {
                write!(f, "step {step:?} requires unavailable secret {secret:?}")
            },
            Self::SecretNotAllowedForPullRequest { step, secret } => {
                write!(f, "step {step:?} cannot access secret {secret:?} on pull_request events")
            },
            Self::SecretMasker(error) => std::fmt::Display::fmt(error, f),
            Self::InvalidWorkspacePath(path) => {
                write!(f, "workspace path {path:?} cannot be safely mounted into container")
            },
            Self::InvalidWorkingDirectory { path, reason } => {
                write!(f, "invalid working_directory {path:?}: {reason}")
            },
            Self::Io(message) => write!(f, "step execution I/O error: {message}"),
        }
    }
}

impl std::error::Error for StepError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::SecretMasker(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepSkipReason {
    ConditionNotMet,
    ArchMismatch { required: crate::config::StepArch, host: crate::NixSystem },
    MissingLabel(String),
    DependencyFailed(String),
    DependencySkipped(String),
}

impl std::fmt::Display for StepSkipReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ConditionNotMet => f.write_str("when condition did not match"),
            Self::ArchMismatch { required, host } => {
                write!(f, "requires arch {} (host is {host})", required.as_str())
            },
            Self::MissingLabel(label) => write!(f, "worker is missing required label {label:?}"),
            Self::DependencyFailed(dep) => write!(f, "upstream dependency {dep:?} failed"),
            Self::DependencySkipped(dep) => write!(f, "upstream dependency {dep:?} was skipped"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepStatus {
    Succeeded,
    Failed { exit_code: Option<i32> },
    TimedOut,
    Skipped(StepSkipReason),
}

impl StepStatus {
    #[must_use]
    pub const fn is_success(&self) -> bool {
        matches!(self, Self::Succeeded)
    }

    #[must_use]
    pub const fn is_skipped(&self) -> bool {
        matches!(self, Self::Skipped(_))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepOutcome {
    pub name: String,
    pub status: StepStatus,
    pub attempts: u32,
    pub allow_failure: bool,
    pub duration: std::time::Duration,
    pub log_summary: crate::logs::LogSummary,
    pub summary_markdown: String,
    pub annotations: Vec<crate::annotations::DiagnosticAnnotation>,
    pub step_annotations: Vec<crate::step_summary::CollectedAnnotation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepExecutorConfig {
    pub nix_binary: String,
    pub shell_binary: String,
    pub container_binary: String,
    pub unshare_binary: String,
    pub host_system: crate::NixSystem,
    pub worker_labels: Vec<crate::config::Label>,
    pub enforce_labels: bool,
    pub runtime_env: crate::secrets::WorkerRuntimeEnv,
    pub log_budget: crate::logs::LogBudget,
}

impl StepExecutorConfig {
    #[must_use]
    pub fn new(
        host_system: crate::NixSystem,
        runtime_env: crate::secrets::WorkerRuntimeEnv,
    ) -> Self {
        Self {
            nix_binary: "nix".to_owned(),
            shell_binary: "/bin/sh".to_owned(),
            container_binary: "podman".to_owned(),
            unshare_binary: "unshare".to_owned(),
            host_system,
            worker_labels: Vec::new(),
            enforce_labels: false,
            runtime_env,
            log_budget: crate::logs::LogBudget::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandInvocation {
    pub program: String,
    pub args: Vec<String>,
    pub include_nix_vars: bool,
}

#[must_use]
pub fn build_step_invocation(
    step: &crate::config::StepConfig,
    repo_dir: &std::path::Path,
    config: &StepExecutorConfig,
    forwarded_env_keys: &[String],
) -> CommandInvocation {
    build_step_invocation_with_summary(step, repo_dir, config, forwarded_env_keys, None)
}

#[must_use]
pub fn build_step_invocation_with_summary(
    step: &crate::config::StepConfig,
    repo_dir: &std::path::Path,
    config: &StepExecutorConfig,
    forwarded_env_keys: &[String],
    summary_mount: Option<&str>,
) -> CommandInvocation {
    let offline = matches!(step.sandbox, crate::config::SandboxMode::NetworkNone);
    let (inner_program, inner_args, include_nix_vars) = match &step.action {
        crate::config::StepAction::Command(command) => {
            let (prog, args) = expand_command_spec(command, step.shell, &config.shell_binary);
            (prog, args, false)
        },
        crate::config::StepAction::NixRun(nix_run) => {
            let mut args = vec!["run".to_owned()];
            push_offline_substitute_flags(&mut args, offline);
            args.push(nix_run.installable.as_str().to_owned());
            if !nix_run.args.is_empty() {
                args.push("--".to_owned());
                args.extend(nix_run.args.iter().cloned());
            }
            (config.nix_binary.clone(), args, true)
        },
        crate::config::StepAction::NixShell(nix_shell) => {
            let (cmd_prog, cmd_args) =
                expand_command_spec(&nix_shell.command, step.shell, &config.shell_binary);
            let mut args = Vec::new();
            match &nix_shell.environment {
                crate::config::NixShellEnvironment::DefaultDevShell => {
                    args.push("develop".to_owned());
                    push_offline_substitute_flags(&mut args, offline);
                    args.push(".".to_owned());
                },
                crate::config::NixShellEnvironment::DevShell(shell) => {
                    args.push("develop".to_owned());
                    push_offline_substitute_flags(&mut args, offline);
                    args.push(shell.as_str().to_owned());
                },
                crate::config::NixShellEnvironment::Packages { first, rest } => {
                    args.push("shell".to_owned());
                    push_offline_substitute_flags(&mut args, offline);
                    args.push(first.as_str().to_owned());
                    for package in rest {
                        args.push(package.as_str().to_owned());
                    }
                },
            }
            args.push("--command".to_owned());
            args.push(cmd_prog);
            args.extend(cmd_args);
            (config.nix_binary.clone(), args, true)
        },
    };

    match &step.sandbox {
        crate::config::SandboxMode::Default | crate::config::SandboxMode::ReadOnly => {
            CommandInvocation { program: inner_program, args: inner_args, include_nix_vars }
        },
        crate::config::SandboxMode::NetworkNone => {
            let mut args = vec![
                "--user".to_owned(),
                "--net".to_owned(),
                "--map-root-user".to_owned(),
                "--".to_owned(),
                inner_program,
            ];
            args.extend(inner_args);
            CommandInvocation { program: config.unshare_binary.clone(), args, include_nix_vars }
        },
        crate::config::SandboxMode::Container(container) => {
            let mount_mode = if container.read_only_workspace { "ro" } else { "rw" };
            let container_workdir = match &step.working_directory {
                Some(dir) => format!("/workspace/{}", dir.as_str()),
                None => "/workspace".to_owned(),
            };
            let mut args = vec![
                "run".to_owned(),
                "--rm".to_owned(),
                "--init".to_owned(),
                "--cap-drop=ALL".to_owned(),
                "--security-opt=no-new-privileges:true".to_owned(),
                format!("--pids-limit={CONTAINER_PIDS_LIMIT}"),
                "--workdir".to_owned(),
                container_workdir,
                "--volume".to_owned(),
                format!("{}:/workspace:{mount_mode}", repo_dir.display()),
            ];
            if let Some(mount) = summary_mount {
                args.push("--volume".to_owned());
                args.push(mount.to_owned());
            }
            if container.network == crate::config::ContainerNetwork::None {
                args.push("--network=none".to_owned());
            }
            for key in forwarded_env_keys {
                args.push("--env".to_owned());
                args.push(key.clone());
            }
            args.push(container.image.clone());
            args.push(inner_program);
            args.extend(inner_args);
            CommandInvocation {
                program: config.container_binary.clone(),
                args,
                include_nix_vars: false,
            }
        },
    }
}

fn push_offline_substitute_flags(args: &mut Vec<String>, offline: bool) {
    if offline {
        args.push("--option".to_owned());
        args.push("substitute".to_owned());
        args.push("false".to_owned());
    }
}

fn expand_command_spec(
    command: &crate::config::CommandSpec,
    shell: Option<crate::config::StepShell>,
    default_shell_binary: &str,
) -> (String, Vec<String>) {
    match command {
        crate::config::CommandSpec::Shell(script) => match shell {
            Some(preset) => {
                let mut args: Vec<String> =
                    preset.flags().iter().map(|flag| (*flag).to_owned()).collect();
                args.push(script.clone());
                (preset.as_str().to_owned(), args)
            },
            None => (
                default_shell_binary.to_owned(),
                vec!["-eu".to_owned(), "-c".to_owned(), "--".to_owned(), script.clone()],
            ),
        },
        crate::config::CommandSpec::Argv { program, args } => (program.clone(), args.clone()),
    }
}

fn resolve_working_directory(
    repo_dir: &std::path::Path,
    working_directory: Option<&crate::config::WorkingDirectory>,
    is_container: bool,
) -> Result<std::path::PathBuf, StepError> {
    let Some(working_directory) = working_directory else {
        return Ok(repo_dir.to_path_buf());
    };
    let relative = working_directory.as_str();
    crate::step_artifacts::check_relative_path(relative).map_err(|reason| {
        StepError::InvalidWorkingDirectory { path: relative.to_owned(), reason }
    })?;
    let mut current = repo_dir.to_path_buf();
    for segment in relative.split('/') {
        current.push(segment);
        match std::fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(StepError::InvalidWorkingDirectory {
                    path: relative.to_owned(),
                    reason: "working_directory must not traverse a symbolic link",
                });
            },
            Ok(_) => {},
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(StepError::InvalidWorkingDirectory {
                    path: relative.to_owned(),
                    reason: "working_directory does not exist inside the repository",
                });
            },
            Err(error) => return Err(StepError::Io(error.to_string())),
        }
    }
    let meta = std::fs::metadata(&current).map_err(|error| StepError::Io(error.to_string()))?;
    if !meta.is_dir() {
        return Err(StepError::InvalidWorkingDirectory {
            path: relative.to_owned(),
            reason: "working_directory must be a directory",
        });
    }
    if is_container { Ok(repo_dir.to_path_buf()) } else { Ok(current) }
}

pub(crate) fn run_context_env(context: &crate::config::RunContext) -> Vec<(&'static str, String)> {
    let mut vars = Vec::with_capacity(4);
    vars.push(("GARIMPO_EVENT", context.event.as_str().to_owned()));
    if !context.ref_name.is_empty() {
        vars.push(("GARIMPO_REF", context.ref_name.clone()));
    }
    if let Some(short_ref) = context.short_ref_name() {
        vars.push(("GARIMPO_REF_NAME", short_ref.to_owned()));
    }
    if let Some(schedule) = &context.schedule {
        vars.push(("GARIMPO_SCHEDULE", schedule.clone()));
    }
    vars
}

pub(crate) fn extend_forwarded_env_keys<'a>(
    forwarded: &mut Vec<String>,
    keys: impl IntoIterator<Item = &'a str>,
) {
    for key in keys {
        if !forwarded.iter().any(|existing| existing == key) {
            forwarded.push(key.to_owned());
        }
    }
}

#[must_use]
pub fn check_step_eligibility(
    step: &crate::config::StepConfig,
    context: &crate::config::RunContext,
    config: &StepExecutorConfig,
) -> Option<StepSkipReason> {
    if !step.matches_context(context) {
        return Some(StepSkipReason::ConditionNotMet);
    }
    if let Some(required) = step.arch
        && !required.matches(config.host_system)
    {
        return Some(StepSkipReason::ArchMismatch { required, host: config.host_system });
    }
    if config.enforce_labels {
        for label in &step.labels {
            if !config.worker_labels.contains(label) {
                return Some(StepSkipReason::MissingLabel(label.as_str().to_owned()));
            }
        }
    }
    None
}

pub async fn execute_step(
    repo_dir: &std::path::Path,
    step: &crate::config::StepConfig,
    context: &crate::config::RunContext,
    config: &StepExecutorConfig,
    secret_store: &crate::secrets::SecretStore,
    log_sink: &dyn crate::logs::LogSink,
) -> Result<StepOutcome, StepError> {
    let masker = crate::secrets::SecretMasker::from_secrets(secret_store.all_values())
        .map_err(StepError::SecretMasker)?;
    execute_step_with_masker(repo_dir, step, context, config, secret_store, &masker, log_sink).await
}

pub(crate) async fn execute_step_with_masker(
    repo_dir: &std::path::Path,
    step: &crate::config::StepConfig,
    context: &crate::config::RunContext,
    config: &StepExecutorConfig,
    secret_store: &crate::secrets::SecretStore,
    masker: &crate::secrets::SecretMasker,
    log_sink: &dyn crate::logs::LogSink,
) -> Result<StepOutcome, StepError> {
    if let Some(reason) = check_step_eligibility(step, context, config) {
        return Ok(skipped_step(step, reason));
    }

    if context.event == crate::config::TriggerEvent::PullRequest
        && let Some(secret_name) = step.secrets.first()
    {
        return Err(StepError::SecretNotAllowedForPullRequest {
            step: step.name.as_str().to_owned(),
            secret: secret_name.as_str().to_owned(),
        });
    }

    let mut resolved_secrets = Vec::with_capacity(step.secrets.len());
    for secret_name in &step.secrets {
        let Some(value) = secret_store.get(secret_name) else {
            return Err(StepError::MissingSecret {
                step: step.name.as_str().to_owned(),
                secret: secret_name.as_str().to_owned(),
            });
        };
        resolved_secrets.push((secret_name.clone(), value));
    }

    if matches!(step.sandbox, crate::config::SandboxMode::Container(_)) {
        let rendered = repo_dir.display().to_string();
        if rendered.contains(':') || rendered.contains('\0') {
            return Err(StepError::InvalidWorkspacePath(rendered));
        }
    }

    let is_container = matches!(step.sandbox, crate::config::SandboxMode::Container(_));
    let context_env = run_context_env(context);
    let secret_keys: std::collections::BTreeSet<String> =
        resolved_secrets.iter().map(|(name, _)| name.as_str().to_owned()).collect();
    let dispatch_env_keys: Vec<String> = context
        .inputs
        .keys()
        .filter(|name| project_config::is_valid_dispatch_input_name(name))
        .map(|name| project_config::dispatch_input_env_key(name))
        .filter(|key| {
            !crate::config::is_reserved_env_key(key)
                && !secret_keys.contains(key)
                && !step.env.keys().any(|env_key| env_key.as_str() == key)
        })
        .collect();
    let mut forwarded_env_keys: Vec<String> = step
        .env
        .keys()
        .map(|k| k.as_str().to_owned())
        .chain(dispatch_env_keys)
        .chain(resolved_secrets.iter().map(|(name, _)| name.as_str().to_owned()))
        .collect();
    extend_forwarded_env_keys(&mut forwarded_env_keys, ["CI", "GARIMPO"]);
    extend_forwarded_env_keys(&mut forwarded_env_keys, context_env.iter().map(|(key, _)| *key));
    extend_forwarded_env_keys(
        &mut forwarded_env_keys,
        crate::step_summary::StepSummaryWorkspace::forwarded_env_keys(),
    );

    let recorder = crate::logs::BoundedLogRecorder::new(log_sink, config.log_budget);
    let max_attempts = step.max_attempts.get();
    assert!(max_attempts >= 1, "StepMaxAttempts must be at least 1");

    let started = std::time::Instant::now();
    let mut attempt = 0;
    let (status, collected_summary) = loop {
        assert!(attempt < max_attempts);
        attempt += 1;
        if attempt == 1 {
            recorder.push_system_line(masker, &format!("running step {}", step.name));
        } else {
            recorder.push_system_line(
                masker,
                &format!("retrying step {} (attempt {attempt}/{max_attempts})", step.name),
            );
        }

        let home_dir = crate::nix::TempDirGuard::create("garimpo-step-home")
            .map_err(|error| StepError::Io(error.to_string()))?;
        let tmp_dir = crate::nix::TempDirGuard::create("garimpo-step-tmp")
            .map_err(|error| StepError::Io(error.to_string()))?;
        let summary_dir = crate::nix::TempDirGuard::create("garimpo-step-summary")
            .map_err(|error| StepError::Io(error.to_string()))?;
        let summary_workspace =
            crate::step_summary::StepSummaryWorkspace::prepare(summary_dir.path())
                .map_err(|error| StepError::Io(error.to_string()))?;
        let summary_mount = if is_container {
            Some(summary_workspace.container_mount_arg().map_err(StepError::InvalidWorkspacePath)?)
        } else {
            None
        };
        let invocation = build_step_invocation_with_summary(
            step,
            repo_dir,
            config,
            &forwarded_env_keys,
            summary_mount.as_deref(),
        );

        let mut scrubbed = crate::secrets::ScrubbedEnv::build(
            &config.runtime_env,
            home_dir.path(),
            tmp_dir.path(),
            &step.env,
            &resolved_secrets,
            invocation.include_nix_vars,
        );
        scrubbed.insert_dispatch_inputs(&context.inputs, &secret_keys);
        if matches!(step.sandbox, crate::config::SandboxMode::ReadOnly) {
            scrubbed.set_worker_var("GARIMPO_SANDBOX", "read_only".to_owned());
        }
        for (key, value) in &context_env {
            scrubbed.set_worker_var(key, value.clone());
        }
        for (key, value) in summary_workspace.env_vars(is_container) {
            scrubbed.set_worker_var(key, value);
        }

        let spawn_cwd =
            resolve_working_directory(repo_dir, step.working_directory.as_ref(), is_container)?;
        let crate::process::PipedChild { mut child, stdout, stderr } =
            crate::process::spawn_scrubbed_piped(
                &invocation.program,
                &invocation.args,
                Some(spawn_cwd.as_path()),
                &scrubbed,
                crate::process::ProcessGroup::New,
            )
            .map_err(StepError::Io)?;

        let group = crate::process::ProcessGroupGuard::from_child(&child);
        let exit = crate::logs::record_child_output(
            &mut child,
            stdout,
            stderr,
            masker,
            &recorder,
            step.timeout.as_duration(),
        )
        .await
        .map_err(|error| StepError::Io(error.to_string()))?;
        drop(group);
        let status = match exit {
            crate::logs::ChildExit::Exited(exit_status) => {
                if exit_status.success() {
                    StepStatus::Succeeded
                } else {
                    StepStatus::Failed { exit_code: exit_status.code() }
                }
            },
            crate::logs::ChildExit::TimedOut => {
                recorder.push_system_line(
                    masker,
                    &format!("step timed out after {}s", step.timeout.as_duration().as_secs()),
                );
                StepStatus::TimedOut
            },
        };
        if status.is_success() || attempt == max_attempts {
            let collected = summary_workspace.collect(masker);
            break (status, collected);
        }
    };
    assert!((1..=max_attempts).contains(&attempt));

    let duration = started.elapsed();
    let log_summary = recorder.finish();
    let annotations = crate::annotations::extract_annotations(&log_summary.tail_text, masker);
    let base_summary_markdown = format_step_check_run_summary(
        step.name.as_str(),
        &status,
        attempt,
        duration,
        &log_summary,
        masker,
    );
    let summary_markdown = crate::step_summary::distill_check_run_summary(
        &base_summary_markdown,
        collected_summary.custom_summary.as_deref(),
        &collected_summary.annotations,
        masker,
    );
    let step_annotations = collected_summary.all_annotations_for_upload();

    Ok(StepOutcome {
        name: step.name.as_str().to_owned(),
        status,
        attempts: attempt,
        allow_failure: step.allow_failure,
        duration,
        log_summary,
        summary_markdown,
        annotations,
        step_annotations,
    })
}

pub(crate) fn skipped_step(
    step: &crate::config::StepConfig,
    reason: StepSkipReason,
) -> StepOutcome {
    StepOutcome { allow_failure: step.allow_failure, ..skipped_outcome(step.name.as_str(), reason) }
}

#[must_use]
pub fn skipped_outcome(step_name: &str, reason: StepSkipReason) -> StepOutcome {
    let empty_logs = crate::logs::LogSummary {
        chunks_emitted: 0,
        total_bytes: 0,
        dropped_bytes: 0,
        truncated: false,
        tail_text: String::new(),
    };
    let status = StepStatus::Skipped(reason);
    let summary_markdown = format_step_check_run_summary(
        step_name,
        &status,
        0,
        std::time::Duration::ZERO,
        &empty_logs,
        &crate::secrets::SecretMasker::empty(),
    );
    StepOutcome {
        name: step_name.to_owned(),
        status,
        attempts: 0,
        allow_failure: false,
        duration: std::time::Duration::ZERO,
        log_summary: empty_logs,
        summary_markdown,
        annotations: Vec::new(),
        step_annotations: Vec::new(),
    }
}

fn format_step_check_run_summary(
    step_name: &str,
    status: &StepStatus,
    attempts: u32,
    duration: std::time::Duration,
    logs: &crate::logs::LogSummary,
    masker: &crate::secrets::SecretMasker,
) -> String {
    let status_text = match status {
        StepStatus::Succeeded => "succeeded".to_owned(),
        StepStatus::Failed { exit_code: Some(code) } => format!("failed (exit {code})"),
        StepStatus::Failed { exit_code: None } => "failed (terminated by signal)".to_owned(),
        StepStatus::TimedOut => "timed out".to_owned(),
        StepStatus::Skipped(reason) => format!("skipped ({reason})"),
    };
    let attempts_line =
        if attempts > 1 { format!("- **Attempts:** {attempts}\n") } else { String::new() };
    let raw = format!(
        "### `{step_name}`\n\n- **Status:** {status_text}\n{attempts_line}- **Duration:** {:.2}s\n",
        duration.as_secs_f64(),
    );
    let failure_logs =
        (!status.is_success() && !status.is_skipped()).then_some(logs.tail_text.as_str());
    crate::secrets::finalize_check_run_summary(raw, failure_logs, masker)
}

#[cfg(test)]
mod tests {
    #[test]
    fn builds_invocations_for_nix_run_nix_shell_command_and_container_without_secret_values() {
        let toml = r#"
[[steps]]
name = "deny"
nix_run = ".#dev -- deny"

[[steps]]
name = "lint"
nix_run = { installable = ".#dev", args = ["lint", "--against", "HEAD^1"] }

[[steps]]
name = "publish"
secrets = ["GHCR_TOKEN"]
[steps.nix_shell]
packages = ["nixpkgs#skopeo"]
command = "skopeo copy docker-archive:result docker://ghcr.io/lorenzolfm/app:latest"

[[steps]]
name = "isolated-container"
env = { FOO = "bar" }
secrets = ["API_KEY"]
command = ["pytest", "-q"]
[steps.sandbox]
mode = "container"
image = "python:3.13-slim"
network = "none"
read_only_workspace = true
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let exec_cfg = crate::step::StepExecutorConfig::new(
            crate::NixSystem::X86_64Linux,
            crate::secrets::WorkerRuntimeEnv::default(),
        );
        let repo = std::path::Path::new("/work/repo");

        let deny = crate::step::build_step_invocation(&config.steps[0], repo, &exec_cfg, &[]);
        assert_eq!(deny.program, "nix");
        assert_eq!(deny.args, vec!["run", ".#dev", "--", "deny"]);

        let lint = crate::step::build_step_invocation(&config.steps[1], repo, &exec_cfg, &[]);
        assert_eq!(lint.args, vec!["run", ".#dev", "--", "lint", "--against", "HEAD^1"]);

        let publish = crate::step::build_step_invocation(&config.steps[2], repo, &exec_cfg, &[]);
        assert_eq!(publish.program, "nix");
        assert_eq!(
            publish.args,
            vec![
                "shell",
                "nixpkgs#skopeo",
                "--command",
                "/bin/sh",
                "-eu",
                "-c",
                "--",
                "skopeo copy docker-archive:result docker://ghcr.io/lorenzolfm/app:latest",
            ]
        );

        let container = crate::step::build_step_invocation(
            &config.steps[3],
            repo,
            &exec_cfg,
            &["FOO".to_owned(), "API_KEY".to_owned()],
        );
        assert_eq!(container.program, "podman");
        assert!(container.args.contains(&"--cap-drop=ALL".to_owned()));
        assert!(container.args.contains(&"--security-opt=no-new-privileges:true".to_owned()));
        assert!(container.args.contains(&"--pids-limit=2048".to_owned()));
        assert!(container.args.contains(&"--network=none".to_owned()));
        assert!(container.args.contains(&"/work/repo:/workspace:ro".to_owned()));
        assert!(container.args.contains(&"API_KEY".to_owned()));
        assert!(!container.args.iter().any(|arg| arg.contains("API_KEY=")));
    }

    #[tokio::test]
    async fn scrubs_host_environment_and_masks_secrets_in_logs_and_check_run_summary() {
        let toml = r#"
[[steps]]
name = "leak-check"
env = { ALLOWED_VAR = "visible_value" }
secrets = ["DEPLOY_SECRET"]
command = """
echo ALLOWED=$ALLOWED_VAR
echo SECRET=$DEPLOY_SECRET
echo HOST_USER=${USER:-unset}
echo LEAK_ERR=$DEPLOY_SECRET >&2
exit 1
"""
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let exec_cfg = crate::step::StepExecutorConfig::new(
            crate::NixSystem::X86_64Linux,
            crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
        );
        let mut store = crate::secrets::SecretStore::new();
        let secret_val = "ghp_VerySensitiveDeploySecret998877";
        store.insert(
            crate::config::SecretName::parse("DEPLOY_SECRET").unwrap(),
            crate::secrets::SecretValue::new(secret_val),
        );
        let sink = crate::logs::MemoryLogSink::new();
        let repo = std::env::temp_dir();

        let outcome = crate::step::execute_step(
            &repo,
            &config.steps[0],
            &crate::config::RunContext::push("refs/heads/main"),
            &exec_cfg,
            &store,
            &sink,
        )
        .await
        .unwrap();

        assert_eq!(outcome.status, crate::step::StepStatus::Failed { exit_code: Some(1) });
        let stdout = sink.stream_text(crate::logs::LogStream::Stdout);
        let stderr = sink.stream_text(crate::logs::LogStream::Stderr);
        let combined = sink.combined_text();
        assert!(stdout.contains("ALLOWED=visible_value"), "{stdout:?}");
        assert!(stdout.contains("HOST_USER=unset"), "{stdout:?}");
        assert!(stdout.contains("SECRET=[REDACTED]"), "{stdout:?}");
        assert!(stderr.contains("LEAK_ERR=[REDACTED]"), "{stderr:?}");
        assert!(!combined.contains(secret_val));
        assert!(!outcome.summary_markdown.contains(secret_val));
        assert!(outcome.summary_markdown.contains("[REDACTED]"));
    }

    #[tokio::test]
    async fn fails_closed_when_required_secret_is_missing() {
        let toml = r#"
[[steps]]
name = "publish"
secrets = ["GHCR_TOKEN"]
command = "true"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let exec_cfg = crate::step::StepExecutorConfig::new(
            crate::NixSystem::X86_64Linux,
            crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
        );
        let empty_store = crate::secrets::SecretStore::new();
        let sink = crate::logs::MemoryLogSink::new();

        let err = crate::step::execute_step(
            &std::env::temp_dir(),
            &config.steps[0],
            &crate::config::RunContext::push("refs/heads/main"),
            &exec_cfg,
            &empty_store,
            &sink,
        )
        .await
        .unwrap_err();

        assert!(matches!(
            err,
            crate::step::StepError::MissingSecret { ref step, ref secret }
                if step == "publish" && secret == "GHCR_TOKEN"
        ));
    }

    #[tokio::test]
    async fn times_out_step_and_keeps_the_output_the_masker_held_back() {
        let toml = r#"
[[steps]]
name = "slow"
timeout_secs = 1
command = "echo waiting for lock; sleep 30"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let exec_cfg = crate::step::StepExecutorConfig::new(
            crate::NixSystem::X86_64Linux,
            crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
        );
        let mut store = crate::secrets::SecretStore::new();
        store.insert(
            crate::config::SecretName::parse("DEPLOY_SECRET").unwrap(),
            crate::secrets::SecretValue::new("ghp_VerySensitiveDeploySecret998877"),
        );
        let sink = crate::logs::MemoryLogSink::new();

        let outcome = crate::step::execute_step(
            &std::env::temp_dir(),
            &config.steps[0],
            &crate::config::RunContext::push("refs/heads/main"),
            &exec_cfg,
            &store,
            &sink,
        )
        .await
        .unwrap();

        assert_eq!(outcome.status, crate::step::StepStatus::TimedOut);
        assert_eq!(sink.stream_text(crate::logs::LogStream::Stdout), "waiting for lock\n");
    }

    #[tokio::test]
    async fn blocks_secrets_on_pull_requests_even_if_store_is_populated() {
        let toml = r#"
[[steps]]
name = "publish"
secrets = ["GHCR_TOKEN"]
command = "true"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let exec_cfg = crate::step::StepExecutorConfig::new(
            crate::NixSystem::X86_64Linux,
            crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
        );
        let mut store = crate::secrets::SecretStore::new();
        store.insert(
            crate::config::SecretName::parse("GHCR_TOKEN").unwrap(),
            crate::secrets::SecretValue::new("ghp_should_never_leak_to_pr"),
        );
        let sink = crate::logs::MemoryLogSink::new();

        let err = crate::step::execute_step(
            &std::env::temp_dir(),
            &config.steps[0],
            &crate::config::RunContext::pull_request("refs/heads/main"),
            &exec_cfg,
            &store,
            &sink,
        )
        .await
        .unwrap_err();

        assert!(matches!(
            err,
            crate::step::StepError::SecretNotAllowedForPullRequest { ref step, ref secret }
                if step == "publish" && secret == "GHCR_TOKEN"
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn forwards_xdg_cache_home_to_nix_steps_only() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = crate::nix::TempDirGuard::create("garimpo-step-xdg").unwrap();
        let fake_nix = temp.path().join("fake-nix");
        std::fs::write(&fake_nix, "#!/bin/sh\necho XDG=${XDG_CACHE_HOME:-unset}\n").unwrap();
        std::fs::set_permissions(&fake_nix, std::fs::Permissions::from_mode(0o755)).unwrap();

        let toml = r#"
[[steps]]
name = "nix-run-step"
nix_run = ".#dev"

[[steps]]
name = "plain-cmd-step"
command = "echo XDG=${XDG_CACHE_HOME:-unset}"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv {
            xdg_cache_home: Some("/var/lib/garimpo-worker/cache".to_owned()),
            ..crate::secrets::WorkerRuntimeEnv::from_host_minimal()
        };
        let mut exec_cfg =
            crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env);
        exec_cfg.nix_binary = fake_nix.display().to_string();
        let store = crate::secrets::SecretStore::new();

        let nix_sink = crate::logs::MemoryLogSink::new();
        let nix_outcome = crate::step::execute_step(
            temp.path(),
            &config.steps[0],
            &crate::config::RunContext::push("refs/heads/main"),
            &exec_cfg,
            &store,
            &nix_sink,
        )
        .await
        .unwrap();
        assert_eq!(nix_outcome.status, crate::step::StepStatus::Succeeded);
        assert!(
            nix_sink
                .stream_text(crate::logs::LogStream::Stdout)
                .contains("XDG=/var/lib/garimpo-worker/cache")
        );

        let cmd_sink = crate::logs::MemoryLogSink::new();
        let cmd_outcome = crate::step::execute_step(
            temp.path(),
            &config.steps[1],
            &crate::config::RunContext::push("refs/heads/main"),
            &exec_cfg,
            &store,
            &cmd_sink,
        )
        .await
        .unwrap();
        assert_eq!(cmd_outcome.status, crate::step::StepStatus::Succeeded);
        assert!(cmd_sink.stream_text(crate::logs::LogStream::Stdout).contains("XDG=unset"));
    }

    #[test]
    fn network_none_sandbox_disables_nix_substituters_for_nix_steps() {
        let toml = r#"
[[steps]]
name = "offline-run"
sandbox = "network_none"
nix_run = ".#dev -- lint"

[[steps]]
name = "offline-default-shell"
sandbox = "network_none"
[steps.nix_shell]
command = "true"

[[steps]]
name = "offline-named-shell"
sandbox = "network_none"
[steps.nix_shell]
dev_shell = ".#ci"
command = "true"

[[steps]]
name = "offline-packages"
sandbox = "network_none"
[steps.nix_shell]
packages = ["nixpkgs#jq"]
command = "jq --version"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let exec_cfg = crate::step::StepExecutorConfig::new(
            crate::NixSystem::X86_64Linux,
            crate::secrets::WorkerRuntimeEnv::default(),
        );
        let repo = std::path::Path::new("/work/repo");

        let run = crate::step::build_step_invocation(&config.steps[0], repo, &exec_cfg, &[]);
        assert_eq!(run.program, "unshare");
        assert_eq!(
            run.args,
            vec![
                "--user",
                "--net",
                "--map-root-user",
                "--",
                "nix",
                "run",
                "--option",
                "substitute",
                "false",
                ".#dev",
                "--",
                "lint",
            ]
        );

        let default_shell =
            crate::step::build_step_invocation(&config.steps[1], repo, &exec_cfg, &[]);
        assert_eq!(
            default_shell.args[..10],
            [
                "--user",
                "--net",
                "--map-root-user",
                "--",
                "nix",
                "develop",
                "--option",
                "substitute",
                "false",
                ".",
            ]
        );

        let named_shell =
            crate::step::build_step_invocation(&config.steps[2], repo, &exec_cfg, &[]);
        assert_eq!(
            named_shell.args[..10],
            [
                "--user",
                "--net",
                "--map-root-user",
                "--",
                "nix",
                "develop",
                "--option",
                "substitute",
                "false",
                ".#ci",
            ]
        );

        let packages = crate::step::build_step_invocation(&config.steps[3], repo, &exec_cfg, &[]);
        assert_eq!(
            packages.args[..10],
            [
                "--user",
                "--net",
                "--map-root-user",
                "--",
                "nix",
                "shell",
                "--option",
                "substitute",
                "false",
                "nixpkgs#jq",
            ]
        );
    }

    #[tokio::test]
    async fn retries_flaky_and_timed_out_steps_up_to_max_attempts() {
        let temp = crate::nix::TempDirGuard::create("garimpo-step-retry").unwrap();
        let counter_path = temp.path().join("attempts.txt");
        let toml = format!(
            r#"
[[steps]]
name = "flaky"
max_attempts = 3
command = "echo x >> '{path}'; test $(wc -l < '{path}') -ge 2"

[[steps]]
name = "always-times-out"
timeout_secs = 1
max_attempts = 2
command = """
if test ! -f started; then
  touch started
  (sleep 1.5; touch leaked) &
  wait
else
  sleep 5
fi
"""
"#,
            path = counter_path.display(),
        );
        let config = crate::config::CiConfig::parse_toml(&toml).unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let exec_cfg =
            crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env);
        let ctx = crate::config::RunContext::push("refs/heads/main");
        let secrets = crate::secrets::SecretStore::new();
        let sink = crate::logs::MemoryLogSink::new();

        let flaky = crate::step::execute_step(
            temp.path(),
            &config.steps[0],
            &ctx,
            &exec_cfg,
            &secrets,
            &sink,
        )
        .await
        .unwrap();
        assert_eq!(flaky.status, crate::step::StepStatus::Succeeded);
        assert_eq!(flaky.attempts, 2);
        assert!(flaky.summary_markdown.contains("- **Attempts:** 2"));

        let timed_out = crate::step::execute_step(
            temp.path(),
            &config.steps[1],
            &ctx,
            &exec_cfg,
            &secrets,
            &sink,
        )
        .await
        .unwrap();
        assert_eq!(timed_out.status, crate::step::StepStatus::TimedOut);
        assert_eq!(timed_out.attempts, 2);
        assert!(temp.path().join("started").exists());
        assert!(!temp.path().join("leaked").exists());
    }

    #[tokio::test]
    async fn injects_step_summary_and_annotations_dir_with_secret_masking_and_container_mount() {
        let temp = crate::nix::TempDirGuard::create("garimpo-step-summary-test").unwrap();
        let toml = r#"
[[steps]]
name = "report"
secrets = ["API_KEY"]
command = """
test "$GARIMPO_STEP_SUMMARY" = "$GITHUB_STEP_SUMMARY"
printf '## Coverage\n\n| Crate | Pct |\n| --- | ---: |\n' >> "$GITHUB_STEP_SUMMARY"
printf '| worker | 88.4%% |\nsecret=%s\n' "$API_KEY" >> "$GITHUB_STEP_SUMMARY"
printf 'Detected drift for %s\n' "$API_KEY" > "$GARIMPO_ANNOTATIONS_DIR/warning.migration-drift.md"
"""

[[steps]]
name = "container-step"
command = ["true"]
[steps.sandbox]
mode = "container"
image = "alpine:3.21"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let exec_cfg =
            crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env);
        let ctx = crate::config::RunContext::push("refs/heads/main");
        let mut secrets = crate::secrets::SecretStore::new();
        secrets.insert(
            crate::config::SecretName::parse("API_KEY").unwrap(),
            crate::secrets::SecretValue::new("super-secret-value-12345"),
        );
        let sink = crate::logs::MemoryLogSink::new();

        let outcome = crate::step::execute_step(
            temp.path(),
            &config.steps[0],
            &ctx,
            &exec_cfg,
            &secrets,
            &sink,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, crate::step::StepStatus::Succeeded);
        assert!(outcome.summary_markdown.len() <= crate::secrets::CHECK_RUN_MAX_BYTES);
        assert!(outcome.summary_markdown.contains("## Coverage"));
        assert!(!outcome.summary_markdown.contains("super-secret-value-12345"));
        assert!(outcome.summary_markdown.contains("[REDACTED]"));
        assert_eq!(outcome.step_annotations.len(), 2);
        let drift =
            outcome.step_annotations.iter().find(|item| item.context == "migration-drift").unwrap();
        assert_eq!(drift.style, crate::step_summary::AnnotationStyle::Warning);
        assert!(!drift.markdown.contains("super-secret-value-12345"));
        assert!(drift.markdown.contains("[REDACTED]"));

        let forwarded: Vec<String> =
            crate::step_summary::StepSummaryWorkspace::forwarded_env_keys()
                .map(str::to_owned)
                .to_vec();
        let container_inv = crate::step::build_step_invocation_with_summary(
            &config.steps[1],
            temp.path(),
            &exec_cfg,
            &forwarded,
            Some("/tmp/s:/run/garimpo-summary:rw"),
        );
        assert!(container_inv.args.contains(&"/tmp/s:/run/garimpo-summary:rw".to_owned()));
        assert!(container_inv.args.contains(&"GARIMPO_STEP_SUMMARY".to_owned()));
        assert!(container_inv.args.contains(&"GITHUB_STEP_SUMMARY".to_owned()));
        assert!(container_inv.args.contains(&"GARIMPO_ANNOTATIONS_DIR".to_owned()));
    }

    #[tokio::test]
    async fn injects_local_run_context_vars_and_forwards_to_container_sandbox() {
        let temp = crate::nix::TempDirGuard::create("garimpo-step-context-test").unwrap();
        let toml = r#"
[[steps]]
name = "dump-context"
command = """
printf 'CI=%s\n' "${CI:-<unset>}"
printf 'GARIMPO=%s\n' "${GARIMPO:-<unset>}"
printf 'GARIMPO_EVENT=%s\n' "${GARIMPO_EVENT:-<unset>}"
printf 'GARIMPO_REF=%s\n' "${GARIMPO_REF:-<unset>}"
printf 'GARIMPO_REF_NAME=%s\n' "${GARIMPO_REF_NAME:-<unset>}"
printf 'GARIMPO_SCHEDULE=%s\n' "${GARIMPO_SCHEDULE:-<unset>}"
"""

[[steps]]
name = "container-context"
command = ["true"]
[steps.sandbox]
mode = "container"
image = "alpine:3.21"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let exec_cfg =
            crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env);
        let secrets = crate::secrets::SecretStore::new();

        let cases = [
            (
                crate::config::RunContext::push("refs/heads/main"),
                "push",
                "refs/heads/main",
                "main",
                "<unset>",
            ),
            (
                crate::config::RunContext::push("refs/tags/v2.0.0"),
                "tag",
                "refs/tags/v2.0.0",
                "v2.0.0",
                "<unset>",
            ),
            (
                crate::config::RunContext::pull_request("refs/pull/19/head"),
                "pull_request",
                "refs/pull/19/head",
                "refs/pull/19/head",
                "<unset>",
            ),
            (
                crate::config::RunContext::workflow_dispatch(
                    "refs/heads/release",
                    std::collections::BTreeMap::new(),
                ),
                "workflow_dispatch",
                "refs/heads/release",
                "release",
                "<unset>",
            ),
            (
                crate::config::RunContext {
                    event: crate::config::TriggerEvent::Schedule,
                    ref_name: String::new(),
                    inputs: std::collections::BTreeMap::new(),
                    schedule: None,
                },
                "schedule",
                "<unset>",
                "<unset>",
                "<unset>",
            ),
            (
                crate::config::RunContext {
                    event: crate::config::TriggerEvent::Schedule,
                    ref_name: "refs/heads/main".to_owned(),
                    inputs: std::collections::BTreeMap::new(),
                    schedule: Some("weekly checks".to_owned()),
                },
                "schedule",
                "refs/heads/main",
                "main",
                "weekly checks",
            ),
        ];

        for (ctx, expected_event, expected_ref, expected_ref_name, expected_schedule) in cases {
            let sink = crate::logs::MemoryLogSink::new();
            let outcome = crate::step::execute_step(
                temp.path(),
                &config.steps[0],
                &ctx,
                &exec_cfg,
                &secrets,
                &sink,
            )
            .await
            .unwrap();
            assert_eq!(outcome.status, crate::step::StepStatus::Succeeded);
            let output = sink.stream_text(crate::logs::LogStream::Stdout);
            assert!(output.contains("CI=true\n"), "output={output:?}");
            assert!(output.contains("GARIMPO=true\n"), "output={output:?}");
            assert!(
                output.contains(&format!("GARIMPO_EVENT={expected_event}\n")),
                "output={output:?}"
            );
            assert!(output.contains(&format!("GARIMPO_REF={expected_ref}\n")), "output={output:?}");
            assert!(
                output.contains(&format!("GARIMPO_REF_NAME={expected_ref_name}\n")),
                "output={output:?}"
            );
            assert!(
                output.contains(&format!("GARIMPO_SCHEDULE={expected_schedule}\n")),
                "output={output:?}"
            );
        }

        let fake_podman = temp.path().join("fake-podman");
        std::fs::write(&fake_podman, "#!/bin/sh\nprintf '%s\\n' \"$@\"\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&fake_podman, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let mut container_exec_cfg = exec_cfg;
        container_exec_cfg.container_binary = fake_podman.display().to_string();
        let container_sink = crate::logs::MemoryLogSink::new();
        let container_ctx = crate::config::RunContext::push("refs/heads/main");
        let container_outcome = crate::step::execute_step(
            temp.path(),
            &config.steps[1],
            &container_ctx,
            &container_exec_cfg,
            &secrets,
            &container_sink,
        )
        .await
        .unwrap();
        assert_eq!(container_outcome.status, crate::step::StepStatus::Succeeded);
        let args: Vec<String> = container_sink
            .stream_text(crate::logs::LogStream::Stdout)
            .lines()
            .map(str::to_owned)
            .collect();
        for key in ["CI", "GARIMPO", "GARIMPO_EVENT", "GARIMPO_REF", "GARIMPO_REF_NAME"] {
            assert!(
                args.windows(2).any(|pair| pair[0] == "--env" && pair[1] == key),
                "expected --env {key} in {args:?}"
            );
        }
    }

    #[tokio::test]
    async fn injects_dispatch_inputs_as_env_vars_and_keeps_secret_precedence() {
        let temp = crate::nix::TempDirGuard::create("garimpo-dispatch-inputs-test").unwrap();
        let toml = concat!(
            "[nix]\n",
            "enabled = false\n\n",
            "[[steps]]\n",
            "name = \"check\"\n",
            "secrets = [\"GARIMPO_INPUT_TOKEN\"]\n",
            "command = \"printf '%s|%s|%s\\n' ",
            "\\\"$GARIMPO_INPUT_ENVIRONMENT\\\" ",
            "\\\"$GARIMPO_INPUT_DRY_RUN\\\" ",
            "\\\"$GARIMPO_INPUT_TOKEN\\\"\"\n",
        );
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let runtime_env = crate::secrets::WorkerRuntimeEnv::from_host_minimal();
        let exec_cfg =
            crate::step::StepExecutorConfig::new(crate::NixSystem::X86_64Linux, runtime_env);
        let mut inputs = std::collections::BTreeMap::new();
        inputs.insert("environment".to_owned(), "staging".to_owned());
        inputs.insert("dry_run".to_owned(), "true".to_owned());
        inputs.insert("token".to_owned(), "override_attempt".to_owned());
        let ctx = crate::config::RunContext::workflow_dispatch("refs/heads/main", inputs);
        let mut secrets = crate::secrets::SecretStore::new();
        secrets.insert(
            crate::config::SecretName::parse("GARIMPO_INPUT_TOKEN").unwrap(),
            crate::secrets::SecretValue::new("super_secret_token_value"),
        );
        let sink = crate::logs::MemoryLogSink::new();

        let outcome = crate::step::execute_step(
            temp.path(),
            &config.steps[0],
            &ctx,
            &exec_cfg,
            &secrets,
            &sink,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, crate::step::StepStatus::Succeeded);
        let combined = sink.combined_text();
        assert!(combined.contains("staging|true|[REDACTED]"), "unexpected logs: {combined}");
        assert!(!combined.contains("super_secret_token_value"));
        assert!(!combined.contains("override_attempt"));
    }

    #[test]
    fn builds_invocations_for_shell_presets_and_container_working_directory() {
        let toml = r#"
[[steps]]
name = "default-shell"
command = "echo default"

[[steps]]
name = "bash-shell"
shell = "bash"
command = "echo bash"

[[steps]]
name = "dash-shell"
shell = "dash"
command = "echo dash"

[[steps]]
name = "zsh-nix-shell"
shell = "zsh"
nix_shell = "echo zsh"

[[steps]]
name = "container-subdir"
working_directory = "frontend/app"
command = ["npm", "test"]
[steps.sandbox]
mode = "container"
image = "node:22-slim"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let exec_cfg = crate::step::StepExecutorConfig::new(
            crate::NixSystem::X86_64Linux,
            crate::secrets::WorkerRuntimeEnv::default(),
        );
        let repo = std::path::Path::new("/work/repo");

        let default_inv =
            crate::step::build_step_invocation(&config.steps[0], repo, &exec_cfg, &[]);
        assert_eq!(default_inv.program, "/bin/sh");
        assert_eq!(default_inv.args, vec!["-eu", "-c", "--", "echo default"]);

        let bash_inv = crate::step::build_step_invocation(&config.steps[1], repo, &exec_cfg, &[]);
        assert_eq!(bash_inv.program, "bash");
        assert_eq!(bash_inv.args, vec!["-euo", "pipefail", "-c", "--", "echo bash"]);

        let dash_inv = crate::step::build_step_invocation(&config.steps[2], repo, &exec_cfg, &[]);
        assert_eq!(dash_inv.program, "dash");
        assert_eq!(dash_inv.args, vec!["-eu", "-c", "--", "echo dash"]);

        let zsh_inv = crate::step::build_step_invocation(&config.steps[3], repo, &exec_cfg, &[]);
        assert_eq!(zsh_inv.program, "nix");
        assert_eq!(
            zsh_inv.args,
            vec!["develop", ".", "--command", "zsh", "-euo", "pipefail", "-c", "--", "echo zsh"]
        );

        let container_inv =
            crate::step::build_step_invocation(&config.steps[4], repo, &exec_cfg, &[]);
        assert_eq!(container_inv.program, "podman");
        let workdir_pos = container_inv.args.iter().position(|arg| arg == "--workdir").unwrap();
        assert_eq!(container_inv.args[workdir_pos + 1], "/workspace/frontend/app");
    }

    #[tokio::test]
    async fn executes_host_step_in_working_directory_with_bash_pipefail() {
        let temp = crate::nix::TempDirGuard::create("garimpo-workdir-shell-test").unwrap();
        let subdir = temp.path().join("packages/web");
        std::fs::create_dir_all(&subdir).unwrap();
        std::fs::write(subdir.join("marker.txt"), "ok").unwrap();

        let toml = r#"
[nix]
enabled = false

[[steps]]
name = "check-dir"
working_directory = "packages/web"
shell = "bash"
command = "test -f marker.txt && test -n \"$BASH_VERSION\" && pwd"

[[steps]]
name = "pipefail-check"
working_directory = "packages/web"
shell = "bash"
command = "false | true"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let exec_cfg = crate::step::StepExecutorConfig::new(
            crate::NixSystem::X86_64Linux,
            crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
        );
        let secrets = crate::secrets::SecretStore::new();
        let ctx = crate::config::RunContext::push("refs/heads/main");

        let ok_sink = crate::logs::MemoryLogSink::new();
        let ok_outcome = crate::step::execute_step(
            temp.path(),
            &config.steps[0],
            &ctx,
            &exec_cfg,
            &secrets,
            &ok_sink,
        )
        .await
        .unwrap();
        assert_eq!(ok_outcome.status, crate::step::StepStatus::Succeeded);
        let expected_dir = std::fs::canonicalize(&subdir).unwrap();
        assert!(ok_sink.combined_text().contains(&expected_dir.display().to_string()));

        let fail_sink = crate::logs::MemoryLogSink::new();
        let fail_outcome = crate::step::execute_step(
            temp.path(),
            &config.steps[1],
            &ctx,
            &exec_cfg,
            &secrets,
            &fail_sink,
        )
        .await
        .unwrap();
        assert_eq!(fail_outcome.status, crate::step::StepStatus::Failed { exit_code: Some(1) });
    }

    #[tokio::test]
    async fn rejects_symlink_missing_and_file_working_directory_at_execution() {
        let temp = crate::nix::TempDirGuard::create("garimpo-workdir-reject-test").unwrap();
        let outside = crate::nix::TempDirGuard::create("garimpo-workdir-outside").unwrap();
        std::os::unix::fs::symlink(outside.path(), temp.path().join("link-dir")).unwrap();
        std::fs::write(temp.path().join("plain-file"), "not a dir").unwrap();

        let toml = r#"
[nix]
enabled = false

[[steps]]
name = "symlink-step"
working_directory = "link-dir"
command = "true"

[[steps]]
name = "missing-step"
working_directory = "does-not-exist"
command = "true"

[[steps]]
name = "file-step"
working_directory = "plain-file"
command = "true"
"#;
        let config = crate::config::CiConfig::parse_toml(toml).unwrap();
        let exec_cfg = crate::step::StepExecutorConfig::new(
            crate::NixSystem::X86_64Linux,
            crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
        );
        let secrets = crate::secrets::SecretStore::new();
        let ctx = crate::config::RunContext::push("refs/heads/main");
        let sink = crate::logs::MemoryLogSink::new();

        for step in &config.steps {
            let err =
                crate::step::execute_step(temp.path(), step, &ctx, &exec_cfg, &secrets, &sink)
                    .await
                    .unwrap_err();
            assert!(
                matches!(err, crate::step::StepError::InvalidWorkingDirectory { .. }),
                "expected InvalidWorkingDirectory for {}, got {err:?}",
                step.name
            );
        }
    }
}
