const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] =
    &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const SAMPLE_LOG: &[u8] = b"line 1\ncompiling \xc3\xa9l\xc3\xa9ment\nfinished target\n";
const ARGS_VALUES_MAX: usize = 64;
const RAW_LOG_BYTES_MAX: usize = 4096;

const _: () = assert!(ARGS_VALUES_MAX > 0);
const _: () = assert!(RAW_LOG_BYTES_MAX > 0);
const _: () = assert!(RAW_LOG_BYTES_MAX <= features::mcp::JOB_LOG_BYTES_MAX);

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

fn parse_optional_bool(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<bool> {
    match object.get(key) {
        None | Some(serde_json::Value::Null) => Some(false),
        Some(value) => value.as_bool(),
    }
}

fn parse_optional_str<'map>(
    object: &'map serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<Option<&'map str>, ()> {
    match object.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(value) => value.as_str().map(Some).ok_or(()),
    }
}

fn parse_optional_i64(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<Option<i64>, ()> {
    match object.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(value) => value.as_i64().map(Some).ok_or(()),
    }
}

fn parse_optional_u64(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<Option<u64>, ()> {
    match object.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(value) => value.as_u64().map(Some).ok_or(()),
    }
}

fn exercise_job_log_window(log_bytes: &[u8], request: features::mcp::JobLogRequest) {
    let total_bytes = u64::try_from(log_bytes.len())
        .unwrap_or_else(|error| unreachable!("log length fits in u64: {error}"));
    let window = features::mcp::plan_job_log_window(total_bytes, request);
    assert!(window.start_byte <= window.end_byte);
    assert!(window.end_byte <= total_bytes);
    let start = usize::try_from(window.start_byte)
        .unwrap_or_else(|error| unreachable!("window start fits in usize: {error}"));
    let end = usize::try_from(window.end_byte)
        .unwrap_or_else(|error| unreachable!("window end fits in usize: {error}"));
    let page = features::mcp::build_job_log_page(total_bytes, window, &log_bytes[start..end]);
    assert!(page.returned_bytes <= features::mcp::JOB_LOG_BYTES_MAX);
    assert_eq!(page.content.len(), page.returned_bytes);
    assert!(page.start_byte <= page.end_byte);
    assert!(page.end_byte <= total_bytes);
    assert_eq!(page.has_more_before, page.start_byte > 0);
    assert_eq!(page.has_more_after, page.end_byte < total_bytes);
    assert_eq!(page.next_offset.is_some(), page.has_more_after);
    assert_eq!(page.prev_range.is_some(), page.has_more_before);
}

fn parse_write_tool(
    tool_name: &str,
    raw_arguments: &serde_json::Value,
) -> Option<features::mcp::WriteRequest> {
    let object = raw_arguments.as_object()?;
    let field = |key: &str| object.get(key)?.as_str();
    match tool_name {
        "trigger_run"
            if object.len() == 2 || (object.len() == 3 && object.contains_key("inputs")) =>
        {
            let project = parse_project_filter(field("project")?)?;
            let raw_ref = field("ref")?;
            let requested = if let Ok(sha) = raw_ref.parse::<database::types::Commit>() {
                features::mcp::RequestedRef::Sha(sha)
            } else {
                let branch = parse_branch_ref(raw_ref)?;
                if !branch.as_str().starts_with("refs/heads/") {
                    return None;
                }
                assert!(branch.as_str().starts_with("refs/heads/"));
                features::mcp::RequestedRef::Branch(branch)
            };
            let mut inputs = std::collections::BTreeMap::new();
            if let Some(raw_inputs) = object.get("inputs") {
                let map = raw_inputs.as_object()?;
                if map.len() > project_config::DISPATCH_INPUTS_MAX {
                    return None;
                }
                let mut raw_bytes: usize = 0;
                for (key, value) in map {
                    let text = value.as_str()?;
                    raw_bytes = raw_bytes.saturating_add(key.len()).saturating_add(text.len());
                    if raw_bytes > project_config::DISPATCH_INPUTS_PAYLOAD_BYTES_MAX {
                        return None;
                    }
                    inputs.insert(key.clone(), text.to_owned());
                }
                project_config::validate_raw_dispatch_input_values(&inputs).ok()?;
            }
            Some(features::mcp::WriteRequest::Trigger(project, requested, inputs))
        },
        "rerun_job" if object.len() == 1 => {
            Some(features::mcp::WriteRequest::Rerun(parse_job_lookup(field("job_id")?)?))
        },
        "cancel_run" if object.len() == 1 => {
            Some(features::mcp::WriteRequest::Cancel(parse_run_lookup(field("run_id")?)?))
        },
        "acknowledge_crash" if object.len() == 1 => {
            let artifact_id = field("artifact_id")?.parse::<database::types::Uuidv7>().ok()?;
            Some(features::mcp::WriteRequest::Acknowledge(artifact_id))
        },
        _ => None,
    }
}

fn parse_tool_arguments(tool_name: &str, raw_arguments: &serde_json::Value, raw_log: &[u8]) {
    if matches!(tool_name, "trigger_run" | "rerun_job" | "cancel_run" | "acknowledge_crash") {
        observe(parse_write_tool(tool_name, raw_arguments));
        return;
    }

    let empty = serde_json::Map::new();
    let arguments = match raw_arguments {
        serde_json::Value::Null => &empty,
        serde_json::Value::Object(map) => map,
        _ => return,
    };

    for value in arguments.values().take(ARGS_VALUES_MAX) {
        if let Some(text) = value.as_str() {
            if let Ok(name) = text.parse::<database::types::mcp::McpTokenName>() {
                assert_ne!(name.as_str(), "");
                assert!(name.as_str().len() <= database::types::mcp::MCP_TOKEN_NAME_SIZE_MAX);
                assert_eq!(name.as_str(), text);
            }
            if let Ok(scope) = text.parse::<database::types::mcp::McpTokenScope>() {
                assert_eq!(
                    scope.as_str().parse::<database::types::mcp::McpTokenScope>(),
                    Ok(scope)
                );
            }
            if let Ok(ttl) = text.parse::<database::types::mcp::McpTokenTtl>() {
                assert!(ttl.get() >= database::types::mcp::MCP_TOKEN_TTL_MIN);
                assert!(ttl.get() <= database::types::mcp::MCP_TOKEN_TTL_MAX);
            }
        }
    }

    match tool_name {
        "list_projects" => {
            if !check_allowed_keys(arguments, &["include_disabled", "after", "limit"]) {
                return;
            }
            let Some(include_disabled) = parse_optional_bool(arguments, "include_disabled") else {
                return;
            };
            let Ok(after) = parse_optional_i64(arguments, "after") else {
                return;
            };
            if let Some(raw_after) = after {
                observe(database::types::ProjectId::try_from(raw_after));
            }
            observe(include_disabled);
            observe(parse_optional_page_limit(arguments));
        },
        "list_runs" => {
            if !check_allowed_keys(arguments, &["project", "branch", "state", "before_id", "limit"])
            {
                return;
            }
            let Ok(project) = parse_optional_str(arguments, "project") else {
                return;
            };
            let Ok(branch) = parse_optional_str(arguments, "branch") else {
                return;
            };
            let Ok(state) = parse_optional_str(arguments, "state") else {
                return;
            };
            let Ok(before) = parse_optional_i64(arguments, "before_id") else {
                return;
            };
            if let Some(project) = project {
                observe(parse_project_filter(project));
            }
            if let Some(branch) = branch {
                observe(parse_branch_ref(branch));
            }
            if let Some(raw_state) = state
                && let Ok(parsed_state) = raw_state.parse::<database::types::RunState>()
            {
                assert_eq!(
                    parsed_state.as_str().parse::<database::types::RunState>(),
                    Ok(parsed_state)
                );
            }
            if let Some(raw_before) = before {
                observe(database::types::RunId::try_from(raw_before));
            }
            observe(parse_optional_page_limit(arguments));
        },
        "list_inbox" => {
            let filters = ["project", "kind", "grade", "tray", "state", "offset", "limit"];
            if !check_allowed_keys(arguments, &filters) {
                return;
            }
            let Ok(project) = parse_optional_str(arguments, "project") else {
                return;
            };
            if let Some(project) = project {
                observe(parse_project_filter(project));
            }
            let Ok(offset) = parse_optional_u64(arguments, "offset") else {
                return;
            };
            observe(offset.map(usize::try_from));
            observe(parse_optional_page_limit(arguments));
        },
        "get_inbox_item" => {
            if !check_allowed_keys(arguments, &["kind", "id"]) {
                return;
            }
            let Some(id) = arguments.get("id").and_then(serde_json::Value::as_str) else {
                return;
            };
            for kind in features::inbox::item::Kind::ALL {
                let Some(parsed) = features::inbox::item::ItemId::parse(kind, id) else {
                    continue;
                };
                assert_eq!(parsed.kind(), kind);
                assert!(parsed.path().ends_with(&parsed.text()));
                assert_eq!(
                    features::inbox::item::ItemId::parse(kind, &parsed.text()),
                    Some(parsed)
                );
            }
        },
        "get_run" => {
            if !check_allowed_keys(arguments, &["run_id"]) {
                return;
            }
            let Some(run_id) = arguments.get("run_id").and_then(serde_json::Value::as_str) else {
                return;
            };
            observe(parse_run_lookup(run_id));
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
            let Ok(start_byte) = parse_optional_u64(arguments, "start_byte") else {
                return;
            };
            let Ok(max_bytes) = parse_optional_u64(arguments, "max_bytes") else {
                return;
            };
            let Ok(tail_bytes) = parse_optional_u64(arguments, "tail_bytes") else {
                return;
            };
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
            exercise_job_log_window(SAMPLE_LOG, request);
            exercise_job_log_window(raw_log, request);
        },
        "list_workers" => {
            if !check_allowed_keys(
                arguments,
                &["online_only", "include_revoked", "after_id", "limit"],
            ) {
                return;
            }
            let Some(online_only) = parse_optional_bool(arguments, "online_only") else {
                return;
            };
            let Some(include_revoked) = parse_optional_bool(arguments, "include_revoked") else {
                return;
            };
            let visibility = match (online_only, include_revoked) {
                (true, true) => return,
                (true, false) => features::mcp::WorkerVisibility::OnlineOnly,
                (false, false) => features::mcp::WorkerVisibility::NonRevoked,
                (false, true) => features::mcp::WorkerVisibility::All,
            };
            let Ok(after) = parse_optional_i64(arguments, "after_id") else {
                return;
            };
            if let Some(raw_after) = after {
                observe(database::types::WorkerId::try_from(raw_after));
            }
            observe(visibility);
            observe(parse_optional_page_limit(arguments));
        },
        "list_crashes" => {
            if !check_allowed_keys(arguments, &["project", "before_id", "limit"]) {
                return;
            }
            let Ok(project) = parse_optional_str(arguments, "project") else {
                return;
            };
            let Ok(before) = parse_optional_i64(arguments, "before_id") else {
                return;
            };
            if let Some(project) = project {
                observe(parse_project_filter(project));
            }
            if let Some(raw_before) = before {
                observe(database::types::JobArtifactId::try_from(raw_before));
            }
            observe(parse_optional_page_limit(arguments));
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
            let bounded_log = &data[..data.len().min(RAW_LOG_BYTES_MAX)];
            parse_tool_arguments(tool_name, arguments, bounded_log);
        },
        _ => {},
    }
}
