use base64::Engine as _;
use std::os::unix::process::ExitStatusExt as _;
use tracing::Instrument as _;

const COMPLETE_ATTEMPTS: u32 = 5;
const COMPLETE_BACKOFF: std::time::Duration = std::time::Duration::from_secs(2);
const LOGS_WAIT: std::time::Duration = std::time::Duration::from_secs(60);
const RENEWS_PER_TTL: u32 = 3;

#[derive(Debug, Clone, PartialEq)]
pub enum Ending {
    Complete(crate::proto::complete_job_request::Outcome),
    Abandon(crate::process::StopCause),
}

#[must_use]
pub fn elapsed_text(elapsed: std::time::Duration) -> String {
    let secs = elapsed.as_secs();
    let (hours, minutes, seconds) = (secs / 3600, secs / 60 % 60, secs % 60);
    if hours > 0 {
        format!("{hours}h {minutes:02}m {seconds:02}s")
    } else if minutes > 0 {
        format!("{minutes}m {seconds:02}s")
    } else {
        format!("{}.{}s", seconds, elapsed.subsec_millis() / 100)
    }
}

fn failed(exit_code: Option<i32>, summary: String) -> Ending {
    Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(
        crate::proto::JobFailedInput { exit_code, summary_markdown: Some(summary) },
    ))
}

#[must_use]
pub fn exited(status: std::process::ExitStatus, command: &str, elapsed: &str) -> Ending {
    match (status.code(), status.signal()) {
        (Some(0), _) => Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(
            crate::proto::JobSucceededInput {
                summary_markdown: Some(format!("`{command}` passed in {elapsed}.")),
            },
        )),
        (Some(code), _) => {
            failed(Some(code), format!("`{command}` exited with code {code} after {elapsed}."))
        },
        (None, Some(signal)) => {
            failed(None, format!("`{command}` was killed by signal {signal} after {elapsed}."))
        },
        (None, None) => failed(None, format!("`{command}` ended with {status} after {elapsed}.")),
    }
}

fn stopped(cause: crate::process::StopCause, timeout: std::time::Duration) -> Ending {
    match cause {
        crate::process::StopCause::TimedOut => Ending::Complete(
            crate::proto::complete_job_request::Outcome::TimedOut(crate::proto::JobTimedOutInput {
                summary_markdown: Some(format!(
                    "Killed at garimpo-worker's job timeout of {}.",
                    elapsed_text(timeout)
                )),
            }),
        ),
        crate::process::StopCause::Cancelled
        | crate::process::StopCause::LeaseLost
        | crate::process::StopCause::Shutdown => Ending::Abandon(cause),
    }
}

#[must_use]
pub fn is_commit(sha: &str) -> bool {
    sha.len() == 40 && sha.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[must_use]
pub fn clone_url(base: &str, owner: &str, repo: &str) -> String {
    format!("{base}/{owner}/{repo}.git")
}

async fn keep_lease(
    mut client: crate::agent::Client,
    job_id: i64,
    lease_id: i64,
    ttl: std::time::Duration,
) -> crate::process::StopCause {
    let every = ttl / RENEWS_PER_TTL;
    let mut valid_until = tokio::time::Instant::now() + ttl;
    loop {
        let asked = tokio::time::Instant::now();
        let mut request = tonic::Request::new(crate::proto::RenewLeaseRequest {
            job_id,
            lease_id,
            lease_ttl: Some(prost_types::Duration {
                seconds: i64::try_from(ttl.as_secs()).unwrap_or(i64::MAX),
                nanos: 0,
            }),
            mark_running: true,
        });
        request.set_timeout(every.min(crate::agent::RPC_TIMEOUT));
        match client.renew_lease(request).await {
            Ok(response) if response.get_ref().cancel_requested => {
                tracing::info!("the run was cancelled");
                return crate::process::StopCause::Cancelled;
            },
            Ok(_) => valid_until = asked + ttl,
            Err(status) if status.code() == tonic::Code::FailedPrecondition => {
                tracing::warn!(%status, "garimpo no longer holds this lease");
                return crate::process::StopCause::LeaseLost;
            },
            Err(status) => {
                tracing::warn!(%status, "renewing the lease failed");
                if tokio::time::Instant::now() >= valid_until {
                    return crate::process::StopCause::LeaseLost;
                }
            },
        }
        tokio::time::sleep(every).await;
    }
}

struct Checkout<'a> {
    url: String,
    sha: &'a str,
    dir: &'a std::path::Path,
    env: &'a [(String, String)],
}

fn job_env(context: &crate::agent::Context, scratch: &std::path::Path) -> Vec<(String, String)> {
    let scrubbed = crate::secrets::ScrubbedEnv::build(
        &crate::secrets::WorkerRuntimeEnv::from_host_minimal(),
        &scratch.join("home"),
        &scratch.join("tmp"),
        &std::collections::BTreeMap::new(),
        &[],
        true,
    );
    let mut env: Vec<(String, String)> =
        scrubbed.vars().iter().map(|(key, value)| (key.clone(), value.clone())).collect();
    let cache = context.options.state_dir.join(crate::agent::CACHE_DIR);
    env.push(("XDG_CACHE_HOME".to_owned(), cache.to_string_lossy().into_owned()));
    env
}

fn git_env(context: &crate::agent::Context, job_env: &[(String, String)]) -> Vec<(String, String)> {
    let mut env = job_env.to_vec();
    env.push(("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned()));
    if let Some(token) = context.github_token.as_ref() {
        let basic = base64::engine::general_purpose::STANDARD
            .encode(format!("x-access-token:{}", token.as_str()));
        env.extend([
            ("GIT_CONFIG_COUNT".to_owned(), "1".to_owned()),
            (
                "GIT_CONFIG_KEY_0".to_owned(),
                format!("http.{}/.extraheader", context.options.git_base_url),
            ),
            ("GIT_CONFIG_VALUE_0".to_owned(), format!("AUTHORIZATION: basic {basic}")),
        ]);
    }
    env
}

async fn check_out(
    context: &crate::agent::Context,
    checkout: &Checkout<'_>,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Option<Ending> {
    let env = git_env(context, checkout.env);
    let dir = checkout.dir.to_string_lossy().into_owned();
    let steps: [(Vec<String>, &std::path::Path); 3] = [
        (
            vec!["git".to_owned(), "init".to_owned(), "--quiet".to_owned(), dir],
            context.jobs_dir.as_path(),
        ),
        (
            vec![
                "git".to_owned(),
                "fetch".to_owned(),
                "--no-tags".to_owned(),
                "--quiet".to_owned(),
                checkout.url.clone(),
                checkout.sha.to_owned(),
            ],
            checkout.dir,
        ),
        (
            vec![
                "git".to_owned(),
                "checkout".to_owned(),
                "--quiet".to_owned(),
                "--detach".to_owned(),
                checkout.sha.to_owned(),
            ],
            checkout.dir,
        ),
    ];
    for (argv, cwd) in &steps {
        let step = crate::process::Step {
            argv,
            cwd,
            env: &env,
            stdout: crate::upload::Stream::System,
            stderr: crate::upload::Stream::System,
        };
        let text = argv[..2].join(" ");
        match crate::process::run(&step, logs, stopper).await {
            crate::process::StepEnd::Exited(status) if status.success() => {},
            crate::process::StepEnd::Exited(status) => {
                return Some(failed(None, format!("`{text}` failed ({status}), see the log.")));
            },
            crate::process::StepEnd::SpawnFailed(error) => {
                return Some(failed(None, format!("Could not start `git`: {error}.")));
            },
            crate::process::StepEnd::WaitFailed(error) => {
                return Some(failed(None, format!("Lost track of `{text}`: {error}.")));
            },
            crate::process::StepEnd::Stopped(cause) => {
                return Some(stopped(cause, context.options.job_timeout));
            },
        }
    }
    None
}

async fn execute(
    context: &crate::agent::Context,
    assignment: &crate::proto::LeasedJobAssignment,
    job: &crate::proto::Job,
    scratch: &std::path::Path,
    logs: &crate::upload::Sender,
    stopper: &mut crate::process::Stopper,
) -> Ending {
    let (Some(run), Some(project)) = (assignment.run.as_ref(), assignment.project.as_ref()) else {
        return failed(
            None,
            "garimpo leased this job without its run or project; is it older than this \
             garimpo-worker?"
                .to_owned(),
        );
    };
    logs.system(&format!(
        "garimpo-worker {} on {}: job {} `{}` of run {}, {} {} at {}",
        crate::VERSION,
        context.options.name,
        job.id,
        job.name,
        run.id,
        project.slug,
        run.ref_name,
        run.head_sha
    ))
    .await;
    if !assignment.secrets.is_empty() {
        logs.system(&format!(
            "{} project secrets were resolved for this job; garimpo-worker does not hand \
             secrets to jobs yet",
            assignment.secrets.len()
        ))
        .await;
    }
    if job.kind != i32::from(crate::proto::JobKind::Step) {
        return failed(
            None,
            "garimpo-worker runs `step` jobs only; nix_eval and nix_build jobs come later."
                .to_owned(),
        );
    }
    if !is_commit(&run.head_sha) {
        return failed(None, format!("`{}` is not a full commit SHA.", run.head_sha));
    }
    for dir in [scratch.to_path_buf(), scratch.join("home"), scratch.join("tmp")] {
        if let Err(error) = std::fs::create_dir(&dir) {
            return failed(None, format!("Could not create {}: {error}.", dir.display()));
        }
    }
    let env = job_env(context, scratch);
    let source = scratch.join("src");
    let checkout = Checkout {
        url: clone_url(&context.options.git_base_url, &project.github_owner, &project.github_repo),
        sha: &run.head_sha,
        dir: &source,
        env: &env,
    };
    logs.system(&format!("fetching {} at {}", checkout.url, checkout.sha)).await;
    if let Some(ending) = check_out(context, &checkout, logs, stopper).await {
        return ending;
    }
    let command = context.options.command.join(" ");
    logs.system(&format!("running `{command}`")).await;
    let started = tokio::time::Instant::now();
    let step = crate::process::Step {
        argv: &context.options.command,
        cwd: &source,
        env: &env,
        stdout: crate::upload::Stream::Stdout,
        stderr: crate::upload::Stream::Stderr,
    };
    let end = crate::process::run(&step, logs, stopper).await;
    let elapsed = elapsed_text(started.elapsed());
    match end {
        crate::process::StepEnd::Exited(status) => exited(status, &command, &elapsed),
        crate::process::StepEnd::SpawnFailed(error) => {
            failed(None, format!("Could not start `{command}`: {error}."))
        },
        crate::process::StepEnd::WaitFailed(error) => {
            failed(None, format!("Lost track of `{command}`: {error}."))
        },
        crate::process::StepEnd::Stopped(cause) => stopped(cause, context.options.job_timeout),
    }
}

fn ending_line(ending: &Ending) -> String {
    match ending {
        Ending::Complete(crate::proto::complete_job_request::Outcome::Succeeded(input)) => {
            format!("succeeded: {}", input.summary_markdown.as_deref().unwrap_or_default())
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(input)) => {
            format!("failed: {}", input.summary_markdown.as_deref().unwrap_or_default())
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::Cancelled(input)) => {
            format!("cancelled: {}", input.summary_markdown.as_deref().unwrap_or_default())
        },
        Ending::Complete(crate::proto::complete_job_request::Outcome::TimedOut(input)) => {
            format!("timed out: {}", input.summary_markdown.as_deref().unwrap_or_default())
        },
        Ending::Abandon(cause) => format!("stopped ({cause:?}); not reporting an outcome"),
    }
}

async fn complete(
    context: &crate::agent::Context,
    job_id: i64,
    lease_id: i64,
    outcome: crate::proto::complete_job_request::Outcome,
) {
    let message = crate::proto::CompleteJobRequest { job_id, lease_id, outcome: Some(outcome) };
    for attempt in 1..=COMPLETE_ATTEMPTS {
        let mut request = tonic::Request::new(message.clone());
        request.set_timeout(crate::agent::RPC_TIMEOUT);
        match context.client.clone().complete_job(request).await {
            Ok(response) => {
                let response = response.into_inner();
                tracing::info!(
                    job_state = response.job.map(|job| job.state),
                    run_state = response.run.map(|run| run.state),
                    "reported the job's outcome"
                );
                return;
            },
            Err(status) if status.code() == tonic::Code::FailedPrecondition => {
                tracing::warn!(%status, "garimpo refused the outcome: the lease is gone");
                return;
            },
            Err(status) => {
                tracing::warn!(attempt, %status, "reporting the job's outcome failed");
                if attempt < COMPLETE_ATTEMPTS {
                    tokio::time::sleep(COMPLETE_BACKOFF * attempt).await;
                }
            },
        }
    }
    tracing::error!("gave up reporting the job's outcome; its lease will expire into worker_lost");
}

pub async fn run(context: &crate::agent::Context, assignment: crate::proto::LeasedJobAssignment) {
    let lease_id = assignment.lease_id;
    let Some(job) = assignment.job.clone() else {
        tracing::error!(lease_id, "garimpo leased a job without the job; leaving it to expire");
        return;
    };
    let span = tracing::info_span!("job", job_id = job.id, lease_id, run_id = job.run_id);
    async {
        tracing::info!(name = job.name, "leased a job");
        let scratch = context.jobs_dir.join(format!("job-{}-lease-{lease_id}", job.id));
        let (logs, uploaded) = crate::upload::start(context.client.clone(), job.id, lease_id);
        let keeper = tokio::spawn(keep_lease(
            context.client.clone(),
            job.id,
            lease_id,
            context.options.lease_ttl,
        ));
        let mut stopper = crate::process::Stopper::new(
            context.shutdown.clone(),
            tokio::time::Instant::now() + context.options.job_timeout,
            keeper,
        );
        let ending = execute(context, &assignment, &job, &scratch, &logs, &mut stopper).await;
        drop(assignment);
        let line = ending_line(&ending);
        tracing::info!(ending = line, "the job ended");
        logs.system(&line).await;
        drop(logs);
        match tokio::time::timeout(LOGS_WAIT, uploaded).await {
            Ok(Ok(summary)) if summary.dropped_bytes > 0 => {
                tracing::warn!(?summary, "some of the job's log did not reach garimpo");
            },
            Ok(Ok(_)) => {},
            Ok(Err(error)) => tracing::error!(%error, "the log upload task failed"),
            Err(_) => tracing::error!("the log upload did not finish in time"),
        }
        if let Ending::Complete(outcome) = ending {
            complete(context, job.id, lease_id, outcome).await;
        }
        drop(stopper);
        match crate::agent::remove_tree(&scratch) {
            Ok(_) => {},
            Err(error) => {
                let path = scratch.display();
                tracing::warn!(%error, %path, "could not remove the scratch dir");
            },
        }
    }
    .instrument(span)
    .await;
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt as _;

    fn summary(ending: &crate::job::Ending) -> (&'static str, Option<i32>, String) {
        match ending {
            crate::job::Ending::Complete(
                crate::proto::complete_job_request::Outcome::Succeeded(input),
            ) => ("succeeded", None, input.summary_markdown.clone().unwrap()),
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::Failed(
                input,
            )) => ("failed", input.exit_code, input.summary_markdown.clone().unwrap()),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn maps_exit_statuses_to_outcomes() {
        let ok =
            crate::job::exited(std::process::ExitStatus::from_raw(0), "nix flake check -L", "3.0s");
        assert_eq!(
            summary(&ok),
            ("succeeded", None, "`nix flake check -L` passed in 3.0s.".to_owned())
        );
        let code =
            crate::job::exited(std::process::ExitStatus::from_raw(1 << 8), "false", "1m 02s");
        assert_eq!(
            summary(&code),
            ("failed", Some(1), "`false` exited with code 1 after 1m 02s.".to_owned())
        );
        let killed = crate::job::exited(std::process::ExitStatus::from_raw(9), "sleep 9", "0.5s");
        assert_eq!(
            summary(&killed),
            ("failed", None, "`sleep 9` was killed by signal 9 after 0.5s.".to_owned())
        );
    }

    #[test]
    fn abandons_on_cancel_lease_loss_and_shutdown_but_reports_a_timeout() {
        let timeout = std::time::Duration::from_mins(90);
        for cause in [
            crate::process::StopCause::Cancelled,
            crate::process::StopCause::LeaseLost,
            crate::process::StopCause::Shutdown,
        ] {
            assert_eq!(crate::job::stopped(cause, timeout), crate::job::Ending::Abandon(cause));
        }
        assert_eq!(
            crate::job::stopped(crate::process::StopCause::TimedOut, timeout),
            crate::job::Ending::Complete(crate::proto::complete_job_request::Outcome::TimedOut(
                crate::proto::JobTimedOutInput {
                    summary_markdown: Some(
                        "Killed at garimpo-worker's job timeout of 1h 30m 00s.".to_owned()
                    ),
                }
            ))
        );
    }

    #[test]
    fn formats_elapsed_times() {
        assert_eq!(crate::job::elapsed_text(std::time::Duration::from_millis(1_250)), "1.2s");
        assert_eq!(crate::job::elapsed_text(std::time::Duration::from_secs(65)), "1m 05s");
        assert_eq!(crate::job::elapsed_text(std::time::Duration::from_secs(3_725)), "1h 02m 05s");
    }

    #[test]
    fn takes_only_full_lowercase_commits_and_builds_the_clone_url() {
        assert!(crate::job::is_commit(&"a".repeat(40)));
        assert!(!crate::job::is_commit(&"A".repeat(40)));
        assert!(!crate::job::is_commit("-uploadpack=evil"));
        assert!(!crate::job::is_commit(&"a".repeat(39)));
        assert_eq!(
            crate::job::clone_url("https://github.com", "lorenzolfm", "garimpo"),
            "https://github.com/lorenzolfm/garimpo.git"
        );
    }
}
