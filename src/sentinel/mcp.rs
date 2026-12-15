pub const ACCEPT: &str = "application/json";
pub const RUN_DETAILS_MAX: usize = 3;

const MCP_PATH: &str = "/mcp";

const _: () = assert!(RUN_DETAILS_MAX > 0);
const _: () = assert!(RUN_DETAILS_MAX <= sentinel::explain::MCP_RUNS_MAX);

#[derive(Debug)]
pub enum Error {
    Http(crate::sentinel::http::Error),
    Json { what: &'static str, message: String },
    Rpc { code: i64, message: String },
    Tool { tool: &'static str, message: String },
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Http(error) => write!(formatter, "mcp: {error}"),
            Self::Json { what, message } => write!(formatter, "mcp: {what}: {message}"),
            Self::Rpc { code, message } => write!(formatter, "mcp: JSON-RPC {code}: {message}"),
            Self::Tool { tool, message } => write!(formatter, "mcp: {tool}: {message}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<crate::sentinel::http::Error> for Error {
    fn from(error: crate::sentinel::http::Error) -> Self {
        Self::Http(error)
    }
}

#[derive(Debug, Clone, Copy)]
enum ReadTool {
    ListRuns,
    GetRun,
    ListWorkers,
    ListCrashes,
}

impl ReadTool {
    const fn name(self) -> &'static str {
        match self {
            Self::ListRuns => "list_runs",
            Self::GetRun => "get_run",
            Self::ListWorkers => "list_workers",
            Self::ListCrashes => "list_crashes",
        }
    }
}

#[derive(serde::Deserialize)]
struct RpcResponse {
    #[serde(default)]
    result: Option<ToolCallResult>,
    #[serde(default)]
    error: Option<RpcError>,
}

#[derive(serde::Deserialize)]
struct RpcError {
    code: i64,
    message: String,
}

#[derive(serde::Deserialize)]
struct ToolCallResult {
    #[serde(default)]
    content: Vec<ContentBlock>,
    #[serde(rename = "isError", default)]
    is_error: bool,
}

#[derive(serde::Deserialize)]
struct ContentBlock {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: String,
}

#[derive(serde::Deserialize)]
struct ListRunsPayload {
    #[serde(default)]
    runs: Vec<RunItem>,
}

#[derive(serde::Deserialize)]
struct RunItem {
    public_id: String,
    project_slug: String,
    ref_name: String,
    state: String,
    #[serde(default)]
    cancel_reason: Option<String>,
    created_at: String,
    #[serde(default)]
    finished_at: Option<String>,
}

#[derive(serde::Deserialize)]
struct GetRunPayload {
    #[serde(default)]
    jobs: Vec<JobItem>,
}

#[derive(serde::Deserialize)]
struct JobItem {
    name: String,
    kind: String,
    state: String,
    attempt: i32,
    max_attempts: i32,
    #[serde(default)]
    worker_name: Option<String>,
    #[serde(default)]
    exit_code: Option<i32>,
}

#[derive(serde::Deserialize)]
struct ListWorkersPayload {
    #[serde(default)]
    workers: Vec<WorkerItem>,
}

#[derive(serde::Deserialize)]
struct WorkerItem {
    name: String,
    online: bool,
    status: String,
    arch: String,
    #[serde(default)]
    labels: Vec<String>,
    paused: bool,
    accepting_work: bool,
    #[serde(default)]
    current_jobs: Vec<serde_json::Value>,
    last_heartbeat_at: String,
}

#[derive(serde::Deserialize)]
struct ListCrashesPayload {
    #[serde(default)]
    crashes: Vec<CrashItem>,
}

#[derive(serde::Deserialize)]
struct CrashItem {
    project_slug: String,
    run_public_id: String,
    job_name: String,
    relative_path: String,
    created_at: String,
}

struct RunJobsOutcome {
    run_index: usize,
    result: Result<Vec<sentinel::explain::McpJob>, Error>,
}

#[derive(Debug, Clone)]
pub struct Mcp {
    client: crate::sentinel::http::Client,
    next_id: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl Mcp {
    #[must_use]
    pub fn new(client: crate::sentinel::http::Client) -> Self {
        Self { client, next_id: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(1)) }
    }

    pub async fn gather_context(&self) -> (sentinel::explain::McpContext, Vec<String>) {
        let ((runs, run_warnings), workers_result, crashes_result) = tokio::join!(
            self.gather_runs(),
            self.list_workers(sentinel::explain::MCP_WORKERS_MAX),
            self.list_crashes(sentinel::explain::MCP_CRASHES_MAX),
        );
        let mut context = sentinel::explain::McpContext { runs, ..Default::default() };
        let mut warnings = run_warnings;

        match workers_result {
            Ok(workers) => context.workers = workers,
            Err(error) => warnings.push(error.to_string()),
        }

        match crashes_result {
            Ok(crashes) => context.crashes = crashes,
            Err(error) => warnings.push(error.to_string()),
        }

        (context.bounded(), warnings)
    }

    async fn gather_runs(&self) -> (Vec<sentinel::explain::McpRun>, Vec<String>) {
        let mut runs = match self.list_runs(sentinel::explain::MCP_RUNS_MAX).await {
            Ok(runs) => runs,
            Err(error) => return (Vec::new(), vec![error.to_string()]),
        };
        let mut detail_indices: Vec<usize> = (0..runs.len()).collect();
        detail_indices.sort_by_key(|&index| run_priority(&runs[index].state));
        detail_indices.truncate(RUN_DETAILS_MAX);
        let detail_count = detail_indices.len();
        assert!(detail_count <= RUN_DETAILS_MAX);

        let mut tasks = tokio::task::JoinSet::new();
        for (slot, &run_index) in detail_indices.iter().enumerate() {
            let mcp = self.clone();
            let run_id = runs[run_index].public_id.clone();
            tasks.spawn(async move { (slot, run_index, mcp.get_run_jobs(&run_id).await) });
        }

        let mut outcomes: Vec<Option<RunJobsOutcome>> =
            std::iter::repeat_with(|| None).take(detail_count).collect();
        let mut completed: usize = 0;
        while let Some(joined) = tasks.join_next().await {
            let (slot, run_index, result) = match joined {
                Ok(triple) => triple,
                Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
                Err(_) => unreachable!("mcp get_run tasks are never aborted before join"),
            };
            assert!(slot < outcomes.len());
            assert!(outcomes[slot].is_none());
            assert!(run_index < runs.len());
            outcomes[slot] = Some(RunJobsOutcome { run_index, result });
            completed += 1;
        }
        assert_eq!(completed, detail_count);

        let mut warnings = Vec::new();
        for slot in outcomes {
            let Some(outcome) = slot else {
                unreachable!("every spawned mcp get_run task completed and populated its slot");
            };
            match outcome.result {
                Ok(jobs) => runs[outcome.run_index].jobs = jobs,
                Err(error) => warnings.push(error.to_string()),
            }
        }
        (runs, warnings)
    }

    async fn list_runs(&self, limit: usize) -> Result<Vec<sentinel::explain::McpRun>, Error> {
        assert!(limit > 0);
        assert!(limit <= sentinel::explain::MCP_RUNS_MAX);
        let payload: ListRunsPayload =
            self.call_tool(ReadTool::ListRuns, serde_json::json!({ "limit": limit })).await?;
        Ok(payload
            .runs
            .into_iter()
            .take(sentinel::explain::MCP_RUNS_MAX)
            .map(|run| sentinel::explain::McpRun {
                public_id: run.public_id,
                project_slug: run.project_slug,
                ref_name: run.ref_name,
                state: run.state,
                cancel_reason: run.cancel_reason,
                created_at: run.created_at,
                finished_at: run.finished_at,
                jobs: Vec::new(),
            })
            .collect())
    }

    async fn get_run_jobs(&self, run_id: &str) -> Result<Vec<sentinel::explain::McpJob>, Error> {
        let payload: GetRunPayload =
            self.call_tool(ReadTool::GetRun, serde_json::json!({ "run_id": run_id })).await?;
        Ok(payload
            .jobs
            .into_iter()
            .take(sentinel::explain::MCP_JOBS_PER_RUN_MAX)
            .map(|job| sentinel::explain::McpJob {
                name: job.name,
                kind: job.kind,
                state: job.state,
                attempt: job.attempt,
                max_attempts: job.max_attempts,
                worker_name: job.worker_name,
                exit_code: job.exit_code,
            })
            .collect())
    }

    async fn list_workers(&self, limit: usize) -> Result<Vec<sentinel::explain::McpWorker>, Error> {
        assert!(limit > 0);
        assert!(limit <= sentinel::explain::MCP_WORKERS_MAX);
        let payload: ListWorkersPayload =
            self.call_tool(ReadTool::ListWorkers, serde_json::json!({ "limit": limit })).await?;
        Ok(payload
            .workers
            .into_iter()
            .take(sentinel::explain::MCP_WORKERS_MAX)
            .map(|worker| sentinel::explain::McpWorker {
                name: worker.name,
                online: worker.online,
                status: worker.status,
                arch: worker.arch,
                labels: worker.labels,
                paused: worker.paused,
                accepting_work: worker.accepting_work,
                active_jobs: worker.current_jobs.len(),
                last_heartbeat_at: worker.last_heartbeat_at,
            })
            .collect())
    }

    async fn list_crashes(&self, limit: usize) -> Result<Vec<sentinel::explain::McpCrash>, Error> {
        assert!(limit > 0);
        assert!(limit <= sentinel::explain::MCP_CRASHES_MAX);
        let payload: ListCrashesPayload =
            self.call_tool(ReadTool::ListCrashes, serde_json::json!({ "limit": limit })).await?;
        Ok(payload
            .crashes
            .into_iter()
            .take(sentinel::explain::MCP_CRASHES_MAX)
            .map(|crash| sentinel::explain::McpCrash {
                project_slug: crash.project_slug,
                run_public_id: crash.run_public_id,
                job_name: crash.job_name,
                relative_path: crash.relative_path,
                created_at: crash.created_at,
            })
            .collect())
    }

    async fn call_tool<T: serde::de::DeserializeOwned>(
        &self,
        tool: ReadTool,
        arguments: serde_json::Value,
    ) -> Result<T, Error> {
        let id = self.next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        assert!(id > 0);
        let body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {
                "name": tool.name(),
                "arguments": arguments,
            },
        });
        let response = self.client.json(http::Method::POST, MCP_PATH, &body).await?;
        let rpc: RpcResponse = serde_json::from_slice(&response.body).map_err(|error| {
            Error::Json { what: "JSON-RPC envelope", message: error.to_string() }
        })?;
        if let Some(error) = rpc.error {
            return Err(Error::Rpc {
                code: error.code,
                message: sentinel::finding::one_line(&error.message, 256),
            });
        }
        let result = rpc.result.ok_or_else(|| Error::Json {
            what: "JSON-RPC envelope",
            message: "missing result".to_owned(),
        })?;
        let text = result
            .content
            .iter()
            .find(|block| block.kind == "text")
            .map_or_default(|block| block.text.as_str());
        if result.is_error {
            return Err(Error::Tool {
                tool: tool.name(),
                message: sentinel::finding::one_line(text, 256),
            });
        }
        serde_json::from_str(text)
            .map_err(|error| Error::Json { what: tool.name(), message: error.to_string() })
    }
}

fn run_priority(state: &str) -> u8 {
    match state {
        "failed" => 0,
        "running" => 1,
        "pending" => 2,
        "cancelled" => 3,
        _ => 4,
    }
}
