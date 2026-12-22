#[must_use]
pub fn format_timestamp(ts: Option<&prost_types::Timestamp>) -> Option<String> {
    let ts = ts?;
    let nanos =
        i128::from(ts.seconds).checked_mul(1_000_000_000)?.checked_add(i128::from(ts.nanos))?;
    let dt = time::OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?;
    dt.format(&time::format_description::well_known::Rfc3339).ok()
}

#[must_use]
pub fn run_state_label(raw: i32) -> &'static str {
    match crate::proto::RunState::try_from(raw) {
        Ok(crate::proto::RunState::Held) => "held",
        Ok(crate::proto::RunState::Pending) => "pending",
        Ok(crate::proto::RunState::Waiting) => "waiting",
        Ok(crate::proto::RunState::Running) => "running",
        Ok(crate::proto::RunState::Succeeded) => "succeeded",
        Ok(crate::proto::RunState::Failed) => "failed",
        Ok(crate::proto::RunState::Cancelled) => "cancelled",
        Ok(crate::proto::RunState::Unspecified) | Err(_) => "unspecified",
    }
}

#[must_use]
pub fn trigger_event_label(raw: i32) -> &'static str {
    match crate::proto::RunTriggerEvent::try_from(raw) {
        Ok(crate::proto::RunTriggerEvent::Push) => "push",
        Ok(crate::proto::RunTriggerEvent::PullRequest) => "pull_request",
        Ok(crate::proto::RunTriggerEvent::Manual) => "manual",
        Ok(crate::proto::RunTriggerEvent::Schedule) => "schedule",
        Ok(crate::proto::RunTriggerEvent::Idle) => "idle",
        Ok(crate::proto::RunTriggerEvent::Unspecified) | Err(_) => "unspecified",
    }
}

#[must_use]
pub fn cancel_reason_label(raw: i32) -> &'static str {
    match crate::proto::RunCancelReason::try_from(raw) {
        Ok(crate::proto::RunCancelReason::UserRequested) => "user_requested",
        Ok(crate::proto::RunCancelReason::Superseded) => "superseded",
        Ok(crate::proto::RunCancelReason::Timeout) => "timeout",
        Ok(crate::proto::RunCancelReason::Untrusted) => "untrusted",
        Ok(crate::proto::RunCancelReason::Unspecified) | Err(_) => "unspecified",
    }
}

#[must_use]
pub fn run_priority_label(raw: i32) -> &'static str {
    match crate::proto::RunPriority::try_from(raw) {
        Ok(crate::proto::RunPriority::High) => "high",
        Ok(crate::proto::RunPriority::Normal) => "normal",
        Ok(crate::proto::RunPriority::Low) => "low",
        Ok(crate::proto::RunPriority::Unspecified) | Err(_) => "unspecified",
    }
}

#[must_use]
pub fn job_kind_label(raw: i32) -> &'static str {
    match crate::proto::JobKind::try_from(raw) {
        Ok(crate::proto::JobKind::NixEval) => "nix_eval",
        Ok(crate::proto::JobKind::NixBuild) => "nix_build",
        Ok(crate::proto::JobKind::Step) => "step",
        Ok(crate::proto::JobKind::Fuzz) => "fuzz",
        Ok(crate::proto::JobKind::Mutation) => "mutation",
        Ok(crate::proto::JobKind::Unspecified) | Err(_) => "unspecified",
    }
}

#[must_use]
pub fn job_state_label(raw: i32) -> &'static str {
    match crate::proto::JobState::try_from(raw) {
        Ok(crate::proto::JobState::Queued) => "queued",
        Ok(crate::proto::JobState::Leased) => "leased",
        Ok(crate::proto::JobState::Running) => "running",
        Ok(crate::proto::JobState::Succeeded) => "succeeded",
        Ok(crate::proto::JobState::Failed) => "failed",
        Ok(crate::proto::JobState::Cancelled) => "cancelled",
        Ok(crate::proto::JobState::TimedOut) => "timed_out",
        Ok(crate::proto::JobState::WorkerLost) => "worker_lost",
        Ok(crate::proto::JobState::Stopping) => "stopping",
        Ok(crate::proto::JobState::Crashed) => "crashed",
        Ok(crate::proto::JobState::Incomplete) => "incomplete",
        Ok(crate::proto::JobState::Preempted) => "preempted",
        Ok(crate::proto::JobState::Skipped) => "skipped",
        Ok(crate::proto::JobState::Unspecified) | Err(_) => "unspecified",
    }
}

#[must_use]
pub fn worker_arch_label(raw: i32) -> &'static str {
    match crate::proto::WorkerArch::try_from(raw) {
        Ok(crate::proto::WorkerArch::X8664) => "x86_64",
        Ok(crate::proto::WorkerArch::Aarch64) => "aarch64",
        Ok(crate::proto::WorkerArch::I686) => "i686",
        Ok(crate::proto::WorkerArch::Unspecified) | Err(_) => "unspecified",
    }
}

#[must_use]
pub fn log_stream_label(raw: i32) -> &'static str {
    match crate::proto::JobLogStream::try_from(raw) {
        Ok(crate::proto::JobLogStream::Stdout) => "stdout",
        Ok(crate::proto::JobLogStream::Stderr) => "stderr",
        Ok(crate::proto::JobLogStream::System) => "system",
        Ok(crate::proto::JobLogStream::Unspecified) | Err(_) => "unspecified",
    }
}

#[derive(Debug, serde::Serialize)]
pub struct RunJson {
    pub id: i64,
    pub project_id: i64,
    pub trigger_event: &'static str,
    pub ref_name: String,
    pub head_sha: String,
    pub base_sha: Option<String>,
    pub pr_number: Option<u32>,
    pub actor: String,
    pub state: &'static str,
    pub cancel_reason: Option<&'static str>,
    pub priority: &'static str,
    pub version: i64,
    pub created_at: Option<String>,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub updated_at: Option<String>,
}

impl From<&crate::proto::Run> for RunJson {
    fn from(run: &crate::proto::Run) -> Self {
        Self {
            id: run.id,
            project_id: run.project_id,
            trigger_event: trigger_event_label(run.trigger_event),
            ref_name: run.ref_name.clone(),
            head_sha: run.head_sha.clone(),
            base_sha: run.base_sha.clone(),
            pr_number: run.pr_number,
            actor: run.actor.clone(),
            state: run_state_label(run.state),
            cancel_reason: run.cancel_reason.map(cancel_reason_label),
            priority: run_priority_label(run.priority),
            version: run.version,
            created_at: format_timestamp(run.created_at.as_ref()),
            started_at: format_timestamp(run.started_at.as_ref()),
            finished_at: format_timestamp(run.finished_at.as_ref()),
            updated_at: format_timestamp(run.updated_at.as_ref()),
        }
    }
}

#[derive(Debug, serde::Serialize)]
pub struct JobJson {
    pub id: i64,
    pub run_id: i64,
    pub name: String,
    pub kind: &'static str,
    pub depends_on: Vec<String>,
    pub required_arch: &'static str,
    pub required_labels: Vec<String>,
    pub state: &'static str,
    pub attempt: u32,
    pub max_attempts: u32,
    pub worker_id: Option<i64>,
    pub exit_code: Option<i32>,
    pub summary_markdown: Option<String>,
    pub public_id: Option<String>,
    pub created_at: Option<String>,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub updated_at: Option<String>,
}

impl From<&crate::proto::Job> for JobJson {
    fn from(job: &crate::proto::Job) -> Self {
        Self {
            id: job.id,
            run_id: job.run_id,
            name: job.name.clone(),
            kind: job_kind_label(job.kind),
            depends_on: job.depends_on.clone(),
            required_arch: worker_arch_label(job.required_arch),
            required_labels: job.required_labels.clone(),
            state: job_state_label(job.state),
            attempt: job.attempt,
            max_attempts: job.max_attempts,
            worker_id: job.worker_id,
            exit_code: job.exit_code,
            summary_markdown: job.summary_markdown.clone(),
            public_id: job.public_id.clone(),
            created_at: format_timestamp(job.created_at.as_ref()),
            started_at: format_timestamp(job.started_at.as_ref()),
            finished_at: format_timestamp(job.finished_at.as_ref()),
            updated_at: format_timestamp(job.updated_at.as_ref()),
        }
    }
}

#[derive(Debug, serde::Serialize)]
pub struct McpActionJson {
    pub tool: String,
    pub token_name: String,
    pub at: Option<String>,
}

impl From<&crate::proto::McpRunAction> for McpActionJson {
    fn from(action: &crate::proto::McpRunAction) -> Self {
        Self {
            tool: action.tool.clone(),
            token_name: action.token_name.clone(),
            at: format_timestamp(action.at.as_ref()),
        }
    }
}

#[derive(Debug, serde::Serialize)]
struct ListRunsJson {
    runs: Vec<RunJson>,
    next_before_id: Option<i64>,
}

#[derive(Debug, serde::Serialize)]
struct GetRunJson {
    run: Option<RunJson>,
    jobs: Vec<JobJson>,
    mcp_actions: Vec<McpActionJson>,
}

#[derive(Debug, serde::Serialize)]
struct RunJobsJson {
    run: Option<RunJson>,
    jobs: Vec<JobJson>,
}

#[derive(Debug, serde::Serialize)]
struct RerunJobJson {
    job: Option<JobJson>,
    run: Option<RunJson>,
}

#[derive(Debug, serde::Serialize)]
struct LogChunkJson<'a> {
    job_id: i64,
    seq: i64,
    stream: &'static str,
    byte_offset: u32,
    created_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    received_at: Option<String>,
    data: std::borrow::Cow<'a, str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    data_bytes: Option<&'a [u8]>,
}

fn short_sha(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

fn write_json_line<T: serde::Serialize>(
    out: &mut dyn std::io::Write,
    value: &T,
) -> std::io::Result<()> {
    let encoded = serde_json::to_string(value)
        .map_err(|error| std::io::Error::other(format!("failed to encode JSON: {error}")))?;
    writeln!(out, "{encoded}")?;
    out.flush()
}

pub fn write_run_list(
    out: &mut dyn std::io::Write,
    response: &crate::proto::ListRunsResponse,
    json: bool,
) -> std::io::Result<()> {
    if json {
        let payload = ListRunsJson {
            runs: response.runs.iter().map(RunJson::from).collect(),
            next_before_id: response.next_before_id,
        };
        return write_json_line(out, &payload);
    }

    if response.runs.is_empty() {
        writeln!(out, "no runs found")?;
        return out.flush();
    }

    writeln!(
        out,
        "{:<8} {:<10} {:<12} {:<10} {:<24} {:<16} CREATED",
        "ID", "STATE", "EVENT", "SHA", "REF", "ACTOR"
    )?;
    for run in &response.runs {
        let created = format_timestamp(run.created_at.as_ref()).unwrap_or_else(|| "-".to_owned());
        writeln!(
            out,
            "{:<8} {:<10} {:<12} {:<10} {:<24} {:<16} {}",
            run.id,
            run_state_label(run.state),
            trigger_event_label(run.trigger_event),
            short_sha(&run.head_sha),
            run.ref_name,
            run.actor,
            created,
        )?;
    }
    if let Some(next_before_id) = response.next_before_id {
        writeln!(out, "next_before_id: {next_before_id}")?;
    }
    out.flush()
}

pub fn write_run_view(
    out: &mut dyn std::io::Write,
    response: &crate::proto::GetRunResponse,
    json: bool,
) -> std::io::Result<()> {
    if json {
        let payload = GetRunJson {
            run: response.run.as_ref().map(RunJson::from),
            jobs: response.jobs.iter().map(JobJson::from).collect(),
            mcp_actions: response.mcp_actions.iter().map(McpActionJson::from).collect(),
        };
        return write_json_line(out, &payload);
    }

    if let Some(run) = response.run.as_ref() {
        write_run_header(out, run)?;
    }
    write_jobs_table(out, &response.jobs)?;
    if !response.mcp_actions.is_empty() {
        writeln!(out, "mcp_actions:")?;
        for action in &response.mcp_actions {
            let at = format_timestamp(action.at.as_ref()).unwrap_or_else(|| "-".to_owned());
            writeln!(out, "  - {} ({}) at {}", action.tool, action.token_name, at)?;
        }
    }
    out.flush()
}

pub fn write_watch_event(
    out: &mut dyn std::io::Write,
    response: &crate::proto::WatchRunResponse,
    json: bool,
) -> std::io::Result<()> {
    if json {
        let payload = RunJobsJson {
            run: response.run.as_ref().map(RunJson::from),
            jobs: response.jobs.iter().map(JobJson::from).collect(),
        };
        return write_json_line(out, &payload);
    }

    if let Some(run) = response.run.as_ref() {
        writeln!(
            out,
            "run #{} [{}] ref={} sha={}",
            run.id,
            run_state_label(run.state),
            run.ref_name,
            short_sha(&run.head_sha)
        )?;
    }
    for job in &response.jobs {
        let worker = job.worker_id.map_or_else(|| "-".to_owned(), |id| id.to_string());
        let exit = job.exit_code.map_or_else(|| "-".to_owned(), |code| code.to_string());
        writeln!(
            out,
            "  job #{} {:<24} {:<11} attempt={}/{} worker={} exit={}",
            job.id,
            job.name,
            job_state_label(job.state),
            job.attempt,
            job.max_attempts,
            worker,
            exit,
        )?;
    }
    out.flush()
}

pub struct LogOutput {
    timestamps: bool,
    stdout_partial: bool,
    stderr_partial: bool,
}

impl LogOutput {
    #[must_use]
    pub const fn new(timestamps: bool) -> Self {
        Self { timestamps, stdout_partial: false, stderr_partial: false }
    }

    pub fn write_chunk(
        &mut self,
        stdout: &mut dyn std::io::Write,
        stderr: &mut dyn std::io::Write,
        chunk: &crate::proto::JobLogChunk,
        json: bool,
    ) -> std::io::Result<()> {
        let received_at =
            if self.timestamps { format_timestamp(chunk.received_at.as_ref()) } else { None };
        if json {
            let data = String::from_utf8_lossy(&chunk.data);
            let payload = LogChunkJson {
                job_id: chunk.job_id,
                seq: chunk.seq,
                stream: log_stream_label(chunk.stream),
                byte_offset: chunk.byte_offset,
                created_at: format_timestamp(chunk.created_at.as_ref()),
                received_at,
                data_bytes: matches!(data, std::borrow::Cow::Owned(_)).then_some(&chunk.data),
                data,
            };
            return write_json_line(stdout, &payload);
        }

        match chunk.stream() {
            crate::proto::JobLogStream::Stderr | crate::proto::JobLogStream::System => {
                Self::write_text(&mut self.stderr_partial, stderr, chunk, received_at.as_deref())
            },
            _ => Self::write_text(&mut self.stdout_partial, stdout, chunk, received_at.as_deref()),
        }
    }

    fn write_text(
        partial: &mut bool,
        out: &mut dyn std::io::Write,
        chunk: &crate::proto::JobLogChunk,
        received_at: Option<&str>,
    ) -> std::io::Result<()> {
        let system = chunk.stream() == crate::proto::JobLogStream::System;
        if chunk.data.is_empty() {
            return out.flush();
        }
        if let Some(at) = received_at {
            if system && *partial {
                out.write_all(b"\n")?;
                *partial = false;
            }
            for part in chunk.data.split_inclusive(|byte| *byte == b'\n') {
                if !*partial {
                    write!(out, "[{at}] ")?;
                    if system {
                        out.write_all(b"[system] ")?;
                    }
                }
                out.write_all(part)?;
                *partial = !part.ends_with(b"\n");
            }
        } else {
            if system {
                out.write_all(b"[system] ")?;
            }
            out.write_all(&chunk.data)?;
            *partial = !chunk.data.ends_with(b"\n");
        }
        if system && *partial {
            out.write_all(b"\n")?;
            *partial = false;
        }
        out.flush()
    }
}

pub fn write_run_mutation(
    out: &mut dyn std::io::Write,
    action: &str,
    run: Option<&crate::proto::Run>,
    jobs: &[crate::proto::Job],
    json: bool,
) -> std::io::Result<()> {
    if json {
        let payload = RunJobsJson {
            run: run.map(RunJson::from),
            jobs: jobs.iter().map(JobJson::from).collect(),
        };
        return write_json_line(out, &payload);
    }

    writeln!(out, "{action}:")?;
    if let Some(run) = run {
        write_run_header(out, run)?;
    }
    write_jobs_table(out, jobs)?;
    out.flush()
}

pub fn write_rerun_job(
    out: &mut dyn std::io::Write,
    response: &crate::proto::RerunJobResponse,
    json: bool,
) -> std::io::Result<()> {
    if json {
        let payload = RerunJobJson {
            job: response.job.as_ref().map(JobJson::from),
            run: response.run.as_ref().map(RunJson::from),
        };
        return write_json_line(out, &payload);
    }

    writeln!(out, "job requeued:")?;
    if let Some(run) = response.run.as_ref() {
        write_run_header(out, run)?;
    }
    if let Some(job) = response.job.as_ref() {
        write_jobs_table(out, std::slice::from_ref(job))?;
    }
    out.flush()
}

fn write_run_header(out: &mut dyn std::io::Write, run: &crate::proto::Run) -> std::io::Result<()> {
    writeln!(out, "run:           #{}", run.id)?;
    writeln!(out, "project_id:    {}", run.project_id)?;
    writeln!(out, "state:         {}", run_state_label(run.state))?;
    writeln!(out, "event:         {}", trigger_event_label(run.trigger_event))?;
    writeln!(out, "ref:           {}", run.ref_name)?;
    writeln!(out, "head_sha:      {}", run.head_sha)?;
    if let Some(base_sha) = run.base_sha.as_deref() {
        writeln!(out, "base_sha:      {base_sha}")?;
    }
    if let Some(pr_number) = run.pr_number {
        writeln!(out, "pr_number:     #{pr_number}")?;
    }
    writeln!(out, "actor:         {}", run.actor)?;
    if let Some(reason) = run.cancel_reason {
        writeln!(out, "cancel_reason: {}", cancel_reason_label(reason))?;
    }
    writeln!(out, "priority:      {}", run_priority_label(run.priority))?;
    writeln!(
        out,
        "created_at:    {}",
        format_timestamp(run.created_at.as_ref()).unwrap_or_else(|| "-".to_owned())
    )?;
    if let Some(started) = format_timestamp(run.started_at.as_ref()) {
        writeln!(out, "started_at:    {started}")?;
    }
    if let Some(finished) = format_timestamp(run.finished_at.as_ref()) {
        writeln!(out, "finished_at:   {finished}")?;
    }
    Ok(())
}

fn write_jobs_table(
    out: &mut dyn std::io::Write,
    jobs: &[crate::proto::Job],
) -> std::io::Result<()> {
    if jobs.is_empty() {
        writeln!(out, "jobs:          (none)")?;
        return Ok(());
    }
    writeln!(
        out,
        "{:<8} {:<24} {:<10} {:<11} {:<8} {:<8} {:<6} FINISHED",
        "JOB_ID", "NAME", "KIND", "STATE", "ATTEMPT", "WORKER", "EXIT"
    )?;
    for job in jobs {
        let worker = job.worker_id.map_or_else(|| "-".to_owned(), |id| id.to_string());
        let exit = job.exit_code.map_or_else(|| "-".to_owned(), |code| code.to_string());
        let finished = format_timestamp(job.finished_at.as_ref()).unwrap_or_else(|| "-".to_owned());
        writeln!(
            out,
            "{:<8} {:<24} {:<10} {:<11} {:<8} {:<8} {:<6} {}",
            job.id,
            job.name,
            job_kind_label(job.kind),
            job_state_label(job.state),
            format!("{}/{}", job.attempt, job.max_attempts),
            worker,
            exit,
            finished,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn interleaved_log_destinations_keep_independent_line_starts() {
        let mut writer = super::LogOutput::new(true);
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        for (stream, data) in [
            (crate::proto::JobLogStream::Stdout, "out"),
            (crate::proto::JobLogStream::Stderr, "err"),
            (crate::proto::JobLogStream::Stdout, "put\n"),
            (crate::proto::JobLogStream::Stderr, "or"),
            (crate::proto::JobLogStream::System, "notice"),
        ] {
            let chunk = crate::proto::JobLogChunk {
                stream: i32::from(stream),
                received_at: Some(prost_types::Timestamp::default()),
                data: data.as_bytes().to_vec(),
                ..Default::default()
            };
            writer.write_chunk(&mut stdout, &mut stderr, &chunk, false).unwrap();
        }
        assert_eq!(stdout, b"[1970-01-01T00:00:00Z] output\n");
        assert_eq!(
            stderr,
            b"[1970-01-01T00:00:00Z] error\n[1970-01-01T00:00:00Z] [system] notice\n"
        );
    }

    #[test]
    fn log_times_prefix_each_line_once_across_chunks() {
        let mut writer = super::LogOutput::new(true);
        let mut out = Vec::new();
        for (seconds, data) in [(0, "first"), (2, " line\nsecond\nthird\n")] {
            let chunk = crate::proto::JobLogChunk {
                received_at: Some(prost_types::Timestamp { seconds, nanos: 0 }),
                data: data.as_bytes().to_vec(),
                ..Default::default()
            };
            writer.write_chunk(&mut out, &mut Vec::new(), &chunk, false).unwrap();
        }
        assert_eq!(
            out,
            b"[1970-01-01T00:00:00Z] first line\n\
            [1970-01-01T00:00:02Z] second\n[1970-01-01T00:00:02Z] third\n"
        );
    }

    #[test]
    fn json_preserves_the_bytes_of_split_utf8_sequences() {
        for data in [vec![0xe2], vec![0x82, 0xac], b"hello".to_vec()] {
            let chunk = crate::proto::JobLogChunk { data, ..Default::default() };
            let mut output = Vec::new();
            super::LogOutput::new(false)
                .write_chunk(&mut output, &mut Vec::new(), &chunk, true)
                .unwrap();
            let json: serde_json::Value = serde_json::from_slice(&output).unwrap();
            if chunk.data == b"hello" {
                assert!(json.get("data_bytes").is_none());
                assert_eq!(json["data"], "hello");
            } else {
                assert_eq!(json["data_bytes"], serde_json::json!(chunk.data));
            }
        }
    }
}
