const SAMPLE_LOG: &[u8] = b"line 1\ncompiling \xc3\xa9l\xc3\xa9ment\nfinished target\n";
const ARGS_VALUES_MAX: usize = 64;
const RAW_LOG_BYTES_MAX: usize = 4096;

const _: () = assert!(ARGS_VALUES_MAX > 0);
const _: () = assert!(RAW_LOG_BYTES_MAX > 0);
const _: () = assert!(RAW_LOG_BYTES_MAX <= features::mcp::JOB_LOG_BYTES_MAX);

fn observe<T>(value: T) {
    std::mem::drop(std::hint::black_box(value));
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

fn parse_tool_arguments(tool_name: &str, raw_arguments: &serde_json::Value, raw_log: &[u8]) {
    if let Some(write_tool) = features::mcp::protocol::parse_write_tool_name(tool_name) {
        observe(features::mcp::protocol::parse_write_request(write_tool, raw_arguments));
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

    let normalized = if raw_arguments.is_null() {
        serde_json::Value::Object(serde_json::Map::new())
    } else {
        raw_arguments.clone()
    };

    match tool_name {
        "list_projects" => {
            let Ok(args) =
                serde_json::from_value::<features::mcp::protocol::ListProjectsArgs>(normalized)
            else {
                return;
            };
            observe(args.include_disabled);
            observe(features::mcp::protocol::parse_optional_positive_id::<
                database::types::ProjectId,
            >(args.after, "after"));
            if let Ok(limit) = features::mcp::protocol::parse_page_limit(args.limit) {
                assert!(limit.get().get() >= 1);
                assert!(limit.get().get() <= features::mcp::PAGE_LIMIT_MAX);
            }
        },
        "list_runs" => {
            let Ok(args) =
                serde_json::from_value::<features::mcp::protocol::ListRunsArgs>(normalized)
            else {
                return;
            };
            if let Some(project) = args.project.as_deref() {
                observe(features::mcp::protocol::parse_project_filter(project));
            }
            if let Some(branch) = args.branch.as_deref() {
                observe(features::mcp::protocol::parse_branch_ref(branch));
            }
            if let Some(raw_state) = args.state.as_deref()
                && let Ok(parsed_state) = raw_state.parse::<database::types::RunState>()
            {
                assert_eq!(
                    parsed_state.as_str().parse::<database::types::RunState>(),
                    Ok(parsed_state)
                );
            }
            observe(features::mcp::protocol::parse_optional_positive_id::<database::types::RunId>(
                args.before_id,
                "before_id",
            ));
            observe(features::mcp::protocol::parse_page_limit(args.limit));
        },
        "list_inbox" => {
            let filters = ["project", "kind", "grade", "tray", "state", "offset", "limit"];
            if !arguments.keys().all(|key| filters.contains(&key.as_str())) {
                return;
            }
            if let Some(project) = arguments.get("project").and_then(serde_json::Value::as_str) {
                observe(features::mcp::protocol::parse_project_filter(project));
            }
            let raw_limit = arguments
                .get("limit")
                .and_then(serde_json::Value::as_u64)
                .and_then(|value| u32::try_from(value).ok());
            observe(features::mcp::protocol::parse_page_limit(raw_limit));
        },
        "get_inbox_item" => {
            if !arguments.keys().all(|key| matches!(key.as_str(), "kind" | "id")) {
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
            let Ok(args) =
                serde_json::from_value::<features::mcp::protocol::GetRunArgs>(normalized)
            else {
                return;
            };
            observe(features::mcp::protocol::parse_run_lookup(&args.run_id));
        },
        "job_log" => {
            let Ok(args) =
                serde_json::from_value::<features::mcp::protocol::JobLogArgs>(normalized)
            else {
                return;
            };
            observe(features::mcp::protocol::parse_job_lookup(&args.job_id));
            if let Ok(request) = features::mcp::protocol::parse_job_log_request(&args) {
                exercise_job_log_window(SAMPLE_LOG, request);
                exercise_job_log_window(raw_log, request);
            }
        },
        "list_workers" => {
            let Ok(args) =
                serde_json::from_value::<features::mcp::protocol::ListWorkersArgs>(normalized)
            else {
                return;
            };
            observe(features::mcp::protocol::parse_worker_visibility(
                args.online_only,
                args.include_revoked,
            ));
            observe(
                features::mcp::protocol::parse_optional_positive_id::<database::types::WorkerId>(
                    args.after_id,
                    "after_id",
                ),
            );
            observe(features::mcp::protocol::parse_page_limit(args.limit));
        },
        "list_crashes" => {
            let Ok(args) =
                serde_json::from_value::<features::mcp::protocol::ListCrashesArgs>(normalized)
            else {
                return;
            };
            if let Some(project) = args.project.as_deref() {
                observe(features::mcp::protocol::parse_project_filter(project));
            }
            observe(features::mcp::protocol::parse_optional_positive_id::<
                database::types::JobArtifactId,
            >(args.before_id, "before_id"));
            observe(features::mcp::protocol::parse_page_limit(args.limit));
        },
        _ => {},
    }
}

pub fn run(data: &[u8]) {
    let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(data) else {
        return;
    };
    let Ok(features::mcp::protocol::JsonRpcEnvelope::Request { method, params, .. }) =
        features::mcp::protocol::parse_jsonrpc_envelope(&parsed)
    else {
        return;
    };

    match method {
        "initialize" => {
            let negotiated = features::mcp::protocol::negotiate_protocol_version(params);
            assert!(features::mcp::protocol::SUPPORTED_PROTOCOL_VERSIONS.contains(&negotiated));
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
