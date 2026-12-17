const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] =
    &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const SAMPLE_LOG: &[u8] = b"line 1\ncompiling \xc3\xa9l\xc3\xa9ment\nfinished target\n";

fn observe<T>(value: T) {
    std::mem::drop(std::hint::black_box(value));
}

fn negotiate_protocol_version(params: Option<&serde_json::Value>) -> &'static str {
    let requested = params
        .and_then(serde_json::Value::as_object)
        .and_then(|object| object.get("protocolVersion"))
        .and_then(serde_json::Value::as_str);
    if let Some(requested) = requested
        && let Some(&matched) =
            SUPPORTED_PROTOCOL_VERSIONS.iter().find(|&&supported| supported == requested)
    {
        return matched;
    }
    DEFAULT_PROTOCOL_VERSION
}

fn check_allowed_keys(
    object: &serde_json::Map<String, serde_json::Value>,
    allowed: &[&str],
) -> bool {
    object.keys().all(|key| allowed.contains(&key.as_str()))
}

fn parse_optional_page_limit(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Option<features::mcp::PageLimit> {
    let Some(value) = object.get("limit") else {
        return Some(features::mcp::PageLimit::DEFAULT);
    };
    if value.is_null() {
        return Some(features::mcp::PageLimit::DEFAULT);
    }
    let raw = u16::try_from(value.as_u64()?).ok()?;
    let limit = features::mcp::PageLimit::try_new(raw)?;
    assert!(limit.get().get() >= 1);
    assert!(limit.get().get() <= features::mcp::PAGE_LIMIT_MAX);
    Some(limit)
}

fn parse_project_filter(raw: &str) -> Option<features::mcp::ProjectFilter> {
    if let Ok(public_id) = raw.parse::<database::types::Uuidv7>() {
        return Some(features::mcp::ProjectFilter::PublicId(public_id));
    }
    raw.parse::<database::types::ProjectSlug>().ok().map(features::mcp::ProjectFilter::Slug)
}

fn parse_branch_ref(raw: &str) -> Option<database::types::GitRefName> {
    let candidate =
        if raw.starts_with("refs/") { raw.to_owned() } else { format!("refs/heads/{raw}") };
    candidate.parse::<database::types::GitRefName>().ok()
}

fn parse_run_lookup(raw: &str) -> Option<features::mcp::RunLookup> {
    if let Ok(public_id) = raw.parse::<database::types::Uuidv7>() {
        return Some(features::mcp::RunLookup::PublicId(public_id));
    }
    let id = raw.parse::<i64>().ok()?;
    database::types::RunId::try_from(id).ok().map(features::mcp::RunLookup::Id)
}

fn parse_job_lookup(raw: &str) -> Option<features::mcp::JobLookup> {
    if let Ok(public_id) = raw.parse::<database::types::Uuidv7>() {
        return Some(features::mcp::JobLookup::PublicId(public_id));
    }
    let id = raw.parse::<i64>().ok()?;
    database::types::JobId::try_from(id).ok().map(features::mcp::JobLookup::Id)
}

fn parse_positive_bytes(value: u64) -> Option<std::num::NonZeroUsize> {
    if value == 0 {
        return None;
    }
    let narrowed = usize::try_from(value).unwrap_or(usize::MAX);
    std::num::NonZeroUsize::new(narrowed)
}

fn exercise_job_log_window(request: features::mcp::JobLogRequest) {
    let total_bytes = u64::try_from(SAMPLE_LOG.len())
        .unwrap_or_else(|error| unreachable!("sample log length fits in u64: {error}"));
    let window = features::mcp::plan_job_log_window(total_bytes, request);
    assert!(window.start_byte <= window.end_byte);
    assert!(window.end_byte <= total_bytes);
    let start = usize::try_from(window.start_byte)
        .unwrap_or_else(|error| unreachable!("window start fits in usize: {error}"));
    let end = usize::try_from(window.end_byte)
        .unwrap_or_else(|error| unreachable!("window end fits in usize: {error}"));
    let page = features::mcp::build_job_log_page(total_bytes, window, &SAMPLE_LOG[start..end]);
    assert!(page.returned_bytes <= features::mcp::JOB_LOG_BYTES_MAX);
    assert_eq!(page.content.len(), page.returned_bytes);
    assert!(page.start_byte <= page.end_byte);
    assert!(page.end_byte <= total_bytes);
    assert_eq!(page.has_more_before, page.start_byte > 0);
    assert_eq!(page.has_more_after, page.end_byte < total_bytes);
    assert_eq!(page.next_offset.is_some(), page.has_more_after);
    assert_eq!(page.prev_range.is_some(), page.has_more_before);
}

fn parse_tool_arguments(tool_name: &str, raw_arguments: &serde_json::Value) {
    let empty = serde_json::Map::new();
    let arguments = match raw_arguments {
        serde_json::Value::Null => &empty,
        serde_json::Value::Object(map) => map,
        _ => return,
    };

    for value in arguments.values() {
        if let Some(text) = value.as_str() {
            observe(text.parse::<database::types::mcp::McpTokenName>());
            observe(text.parse::<database::types::mcp::McpTokenScope>());
            observe(text.parse::<database::types::mcp::McpTokenTtl>());
        }
    }

    match tool_name {
        "list_projects" => {
            if !check_allowed_keys(arguments, &["include_disabled", "after", "limit"]) {
                return;
            }
            if let Some(after) = arguments.get("after").and_then(serde_json::Value::as_i64) {
                observe(database::types::ProjectId::try_from(after));
            }
            observe(parse_optional_page_limit(arguments));
        },
        "list_runs" => {
            if !check_allowed_keys(arguments, &["project", "branch", "state", "before_id", "limit"])
            {
                return;
            }
            if let Some(project) = arguments.get("project").and_then(serde_json::Value::as_str) {
                observe(parse_project_filter(project));
            }
            if let Some(branch) = arguments.get("branch").and_then(serde_json::Value::as_str) {
                observe(parse_branch_ref(branch));
            }
            if let Some(state) = arguments.get("state").and_then(serde_json::Value::as_str) {
                observe(state.parse::<database::types::RunState>());
            }
            if let Some(before) = arguments.get("before_id").and_then(serde_json::Value::as_i64) {
                observe(database::types::RunId::try_from(before));
            }
            observe(parse_optional_page_limit(arguments));
        },
        "get_run" | "cancel_run" => {
            if !check_allowed_keys(arguments, &["run_id"]) {
                return;
            }
            if let Some(run_id) = arguments.get("run_id").and_then(serde_json::Value::as_str) {
                observe(parse_run_lookup(run_id));
            }
        },
        "job_log" => {
            if !check_allowed_keys(arguments, &["job_id", "start_byte", "max_bytes", "tail_bytes"])
            {
                return;
            }
            let Some(job_id) = arguments.get("job_id").and_then(serde_json::Value::as_str) else {
                return;
            };
            observe(parse_job_lookup(job_id));
            let start_byte = arguments.get("start_byte").and_then(serde_json::Value::as_u64);
            let max_bytes = arguments.get("max_bytes").and_then(serde_json::Value::as_u64);
            let tail_bytes = arguments.get("tail_bytes").and_then(serde_json::Value::as_u64);
            if start_byte.is_some() && tail_bytes.is_some() {
                return;
            }
            if tail_bytes.is_some() && max_bytes.is_some() {
                return;
            }
            let request = if let Some(start_byte) = start_byte {
                let Some(max_bytes) = (match max_bytes {
                    None => Some(features::mcp::JOB_LOG_BYTES_DEFAULT),
                    Some(raw) => parse_positive_bytes(raw),
                }) else {
                    return;
                };
                features::mcp::JobLogRequest::Range { start_byte, max_bytes }
            } else if let Some(raw) = tail_bytes.or(max_bytes) {
                let Some(max_bytes) = parse_positive_bytes(raw) else {
                    return;
                };
                features::mcp::JobLogRequest::Tail { max_bytes }
            } else {
                features::mcp::JobLogRequest::Tail {
                    max_bytes: features::mcp::JOB_LOG_BYTES_DEFAULT,
                }
            };
            exercise_job_log_window(request);
        },
        "list_workers" => {
            if !check_allowed_keys(
                arguments,
                &["online_only", "include_revoked", "after_id", "limit"],
            ) {
                return;
            }
            if let Some(after) = arguments.get("after_id").and_then(serde_json::Value::as_i64) {
                observe(database::types::WorkerId::try_from(after));
            }
            observe(parse_optional_page_limit(arguments));
        },
        "list_crashes" => {
            if !check_allowed_keys(arguments, &["project", "before_id", "limit"]) {
                return;
            }
            if let Some(project) = arguments.get("project").and_then(serde_json::Value::as_str) {
                observe(parse_project_filter(project));
            }
            if let Some(before) = arguments.get("before_id").and_then(serde_json::Value::as_i64) {
                observe(database::types::JobArtifactId::try_from(before));
            }
            observe(parse_optional_page_limit(arguments));
        },
        "trigger_run" => {
            if !check_allowed_keys(arguments, &["project", "ref"]) {
                return;
            }
            if let Some(project) = arguments.get("project").and_then(serde_json::Value::as_str) {
                observe(parse_project_filter(project));
            }
            if let Some(git_ref) = arguments.get("ref").and_then(serde_json::Value::as_str) {
                if let Ok(sha) = git_ref.parse::<database::types::Commit>() {
                    observe(features::mcp::RequestedRef::Sha(sha));
                } else if let Some(branch) = parse_branch_ref(git_ref) {
                    observe(features::mcp::RequestedRef::Branch(branch));
                }
            }
        },
        "rerun_job" => {
            if !check_allowed_keys(arguments, &["job_id"]) {
                return;
            }
            if let Some(job_id) = arguments.get("job_id").and_then(serde_json::Value::as_str) {
                observe(parse_job_lookup(job_id));
            }
        },
        "acknowledge_crash" => {
            if !check_allowed_keys(arguments, &["artifact_id"]) {
                return;
            }
            if let Some(artifact_id) =
                arguments.get("artifact_id").and_then(serde_json::Value::as_str)
            {
                observe(artifact_id.parse::<database::types::Uuidv7>());
            }
        },
        _ => {},
    }
}

pub fn run(data: &[u8]) {
    let digest = database::types::mcp::McpTokenDigest::from_token_bytes(data);
    assert_eq!(format!("{digest:?}"), "McpTokenDigest(..)");

    let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(data) else {
        return;
    };
    let Some(object) = parsed.as_object() else {
        return;
    };
    if object.get("jsonrpc").and_then(serde_json::Value::as_str) != Some("2.0") {
        return;
    }
    let Some(method) = object.get("method").and_then(serde_json::Value::as_str) else {
        return;
    };
    match object.get("id") {
        Some(value) if value.is_string() || value.is_number() || value.is_null() => {},
        None | Some(_) => return,
    }
    let params = object.get("params");
    if let Some(value) = params
        && !value.is_object()
        && !value.is_null()
    {
        return;
    }

    match method {
        "initialize" => {
            let negotiated = negotiate_protocol_version(params);
            assert!(SUPPORTED_PROTOCOL_VERSIONS.contains(&negotiated));
        },
        "tools/call" => {
            let Some(params_obj) = params.and_then(serde_json::Value::as_object) else {
                return;
            };
            let Some(tool_name) = params_obj.get("name").and_then(serde_json::Value::as_str) else {
                return;
            };
            let arguments = params_obj.get("arguments").unwrap_or(&serde_json::Value::Null);
            parse_tool_arguments(tool_name, arguments);
        },
        _ => {},
    }
}
