pub mod inbox;

const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";
pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] =
    &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonRpcEnvelopeError<'json> {
    NotObject,
    InvalidVersion,
    MissingMethod,
    InvalidId,
    InvalidParams { id: &'json serde_json::Value },
}

#[derive(Debug, Clone, Copy)]
pub enum JsonRpcEnvelope<'json> {
    Notification {
        method: &'json str,
    },
    Request {
        id: &'json serde_json::Value,
        method: &'json str,
        params: Option<&'json serde_json::Value>,
    },
}

pub fn parse_jsonrpc_envelope(
    parsed: &serde_json::Value,
) -> Result<JsonRpcEnvelope<'_>, JsonRpcEnvelopeError<'_>> {
    let Some(object) = parsed.as_object() else {
        return Err(JsonRpcEnvelopeError::NotObject);
    };
    if object.get("jsonrpc").and_then(serde_json::Value::as_str) != Some("2.0") {
        return Err(JsonRpcEnvelopeError::InvalidVersion);
    }
    let Some(method) = object.get("method").and_then(serde_json::Value::as_str) else {
        return Err(JsonRpcEnvelopeError::MissingMethod);
    };
    let id = match object.get("id") {
        None => return Ok(JsonRpcEnvelope::Notification { method }),
        Some(value) if value.is_string() || value.is_number() || value.is_null() => value,
        Some(_) => return Err(JsonRpcEnvelopeError::InvalidId),
    };
    let params = object.get("params");
    if let Some(value) = params
        && !value.is_object()
        && !value.is_null()
    {
        return Err(JsonRpcEnvelopeError::InvalidParams { id });
    }
    Ok(JsonRpcEnvelope::Request { id, method, params })
}

#[must_use]
pub fn negotiate_protocol_version(params: Option<&serde_json::Value>) -> &'static str {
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

const fn default_true() -> bool {
    true
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListProjectsArgs {
    #[serde(default)]
    pub include_disabled: bool,
    pub after: Option<i64>,
    pub limit: Option<u32>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListRunsArgs {
    pub project: Option<String>,
    pub branch: Option<String>,
    pub state: Option<String>,
    pub before_id: Option<i64>,
    pub limit: Option<u32>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GetRunArgs {
    pub run_id: String,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobLogArgs {
    #[serde(default)]
    pub timestamps: bool,
    pub job_id: String,
    pub start_byte: Option<u64>,
    pub max_bytes: Option<u64>,
    pub tail_bytes: Option<u64>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListWorkersArgs {
    #[serde(default)]
    pub online_only: bool,
    #[serde(default)]
    pub include_revoked: bool,
    pub after_id: Option<i64>,
    pub limit: Option<u32>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListCrashesArgs {
    pub project: Option<String>,
    pub before_id: Option<i64>,
    pub limit: Option<u32>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateScheduleArgs {
    project: String,
    kind: String,
    capacity_unit: String,
    days_of_week: i16,
    start_minute_of_day: i16,
    time_zone: String,
    duration_seconds: i32,
    #[serde(default = "default_true")]
    enabled: bool,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BookSlotArgs {
    project: String,
    kind: String,
    capacity_unit: String,
    starts_at: String,
    ends_at: String,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CancelSlotArgs {
    slot_id: String,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SetScheduleEnabledArgs {
    public_id: String,
    enabled: bool,
}

fn parse_rfc3339_timestamp(field: &'static str, raw: &str) -> Result<time::OffsetDateTime, String> {
    time::OffsetDateTime::parse(raw, &time::format_description::well_known::Rfc3339)
        .map_err(|error| format!("{field} must be a valid RFC 3339 timestamp: {error}"))
}

pub fn parse_page_limit(raw: Option<u32>) -> Result<crate::mcp::PageLimit, String> {
    let max = crate::mcp::PAGE_LIMIT_MAX;
    let Some(n) = raw else {
        return Ok(crate::mcp::PageLimit::DEFAULT);
    };
    u16::try_from(n)
        .ok()
        .and_then(crate::mcp::PageLimit::try_new)
        .ok_or_else(|| format!("limit must be in 1..={max}"))
}

pub fn parse_project_filter(raw: &str) -> Result<crate::mcp::ProjectFilter, String> {
    if let Ok(public_id) = raw.parse::<database::types::Uuidv7>() {
        return Ok(crate::mcp::ProjectFilter::PublicId(public_id));
    }
    raw.parse::<database::types::ProjectSlug>()
        .map(crate::mcp::ProjectFilter::Slug)
        .map_err(|error| format!("project must be a slug or UUIDv7: {error}"))
}

pub fn parse_branch_ref(raw: &str) -> Result<database::types::GitRefName, String> {
    let candidate =
        if raw.starts_with("refs/") { raw.to_owned() } else { format!("refs/heads/{raw}") };
    candidate.parse::<database::types::GitRefName>().map_err(|error| format!("branch: {error}"))
}

pub fn parse_positive_id<Id: TryFrom<i64, Error = database::types::NotPositive>>(
    raw: i64,
    field: &'static str,
) -> Result<Id, String> {
    Id::try_from(raw).map_err(|_| format!("{field} must be positive"))
}

fn parse_uuid_or_id<Id: TryFrom<i64, Error = database::types::NotPositive>, Out>(
    raw: &str,
    field: &'static str,
    from_uuid: fn(database::types::Uuidv7) -> Out,
    from_id: fn(Id) -> Out,
) -> Result<Out, String> {
    if let Ok(public_id) = raw.parse::<database::types::Uuidv7>() {
        return Ok(from_uuid(public_id));
    }
    if let Ok(id_num) = raw.parse::<i64>()
        && let Ok(id) = Id::try_from(id_num)
    {
        return Ok(from_id(id));
    }
    Err(format!("{field} must be a UUIDv7 public_id or a positive integer id"))
}

pub fn parse_run_lookup(raw: &str) -> Result<crate::mcp::RunLookup, String> {
    parse_uuid_or_id(raw, "run_id", crate::mcp::RunLookup::PublicId, crate::mcp::RunLookup::Id)
}

pub fn parse_job_lookup(raw: &str) -> Result<crate::mcp::JobLookup, String> {
    parse_uuid_or_id(raw, "job_id", crate::mcp::JobLookup::PublicId, crate::mcp::JobLookup::Id)
}

fn parse_positive_bytes(value: u64, field: &'static str) -> Result<std::num::NonZeroUsize, String> {
    if value == 0 {
        return Err(format!("{field} must be at least 1"));
    }
    let narrowed = usize::try_from(value).unwrap_or(usize::MAX);
    Ok(std::num::NonZeroUsize::new(narrowed)
        .unwrap_or_else(|| unreachable!("non-zero u64 narrowed to usize is non-zero")))
}

pub fn parse_job_log_request(args: &JobLogArgs) -> Result<crate::mcp::JobLogRequest, String> {
    if args.start_byte.is_some() && args.tail_bytes.is_some() {
        return Err("start_byte and tail_bytes cannot be used together".to_owned());
    }
    if args.tail_bytes.is_some() && args.max_bytes.is_some() {
        return Err("tail_bytes and max_bytes cannot be used together".to_owned());
    }
    if let Some(start_byte) = args.start_byte {
        let max_bytes = match args.max_bytes {
            None => crate::mcp::JOB_LOG_BYTES_DEFAULT,
            Some(n) => parse_positive_bytes(n, "max_bytes")?,
        };
        Ok(crate::mcp::JobLogRequest::Range { start_byte, max_bytes })
    } else if let Some(n) = args.tail_bytes {
        let max_bytes = parse_positive_bytes(n, "tail_bytes")?;
        Ok(crate::mcp::JobLogRequest::Tail { max_bytes })
    } else if let Some(n) = args.max_bytes {
        let max_bytes = parse_positive_bytes(n, "max_bytes")?;
        Ok(crate::mcp::JobLogRequest::Tail { max_bytes })
    } else {
        Ok(crate::mcp::JobLogRequest::Tail { max_bytes: crate::mcp::JOB_LOG_BYTES_DEFAULT })
    }
}

pub fn parse_worker_visibility(
    online_only: bool,
    include_revoked: bool,
) -> Result<crate::mcp::WorkerVisibility, String> {
    match (online_only, include_revoked) {
        (true, true) => Err("online_only and include_revoked cannot both be true".to_owned()),
        (true, false) => Ok(crate::mcp::WorkerVisibility::OnlineOnly),
        (false, false) => Ok(crate::mcp::WorkerVisibility::NonRevoked),
        (false, true) => Ok(crate::mcp::WorkerVisibility::All),
    }
}

#[must_use]
pub fn parse_write_tool_name(name: &str) -> Option<crate::mcp::WriteTool> {
    [
        crate::mcp::WriteTool::TriggerRun,
        crate::mcp::WriteTool::RerunJob,
        crate::mcp::WriteTool::CancelRun,
        crate::mcp::WriteTool::AcknowledgeCrash,
        crate::mcp::WriteTool::CreateSchedule,
        crate::mcp::WriteTool::BookSlot,
        crate::mcp::WriteTool::CancelSlot,
        crate::mcp::WriteTool::SetScheduleEnabled,
    ]
    .into_iter()
    .find(|tool| tool.name() == name)
}

fn parse_write_args<T: serde::de::DeserializeOwned>(
    arguments: &serde_json::Value,
) -> Result<T, Option<String>> {
    serde_json::from_value(arguments.clone()).map_err(|error| Some(error.to_string()))
}

pub fn parse_write_request(
    tool: crate::mcp::WriteTool,
    arguments: &serde_json::Value,
) -> Result<crate::mcp::WriteRequest, Option<String>> {
    match tool {
        crate::mcp::WriteTool::CreateSchedule => {
            let args: CreateScheduleArgs = parse_write_args(arguments)?;
            let project = parse_project_filter(&args.project).map_err(Some)?;
            let kind = args
                .kind
                .parse::<database::types::BatchKind>()
                .map_err(|error| Some(format!("kind: {error}")))?;
            let capacity_unit = args
                .capacity_unit
                .parse::<database::types::CapacityUnitId>()
                .map_err(|error| Some(format!("capacity_unit: {error}")))?;
            let days_of_week = database::types::DaysOfWeekMask::new(args.days_of_week)
                .map_err(|error| Some(format!("days_of_week: {error}")))?;
            let start_minute_of_day =
                database::types::MinuteOfDay::new(args.start_minute_of_day)
                    .map_err(|error| Some(format!("start_minute_of_day: {error}")))?;
            let time_zone = args
                .time_zone
                .parse::<database::types::IanaTimeZone>()
                .map_err(|error| Some(format!("time_zone: {error}")))?;
            let duration_seconds =
                database::types::ScheduleDurationSeconds::new(args.duration_seconds)
                    .map_err(|error| Some(format!("duration_seconds: {error}")))?;
            Ok(crate::mcp::WriteRequest::CreateSchedule(Box::new(
                crate::mcp::CreateScheduleWrite {
                    project,
                    kind,
                    capacity_unit,
                    days_of_week,
                    start_minute_of_day,
                    time_zone,
                    duration_seconds,
                    enabled: args.enabled,
                },
            )))
        },
        crate::mcp::WriteTool::BookSlot => {
            let args: BookSlotArgs = parse_write_args(arguments)?;
            let project = parse_project_filter(&args.project).map_err(Some)?;
            let kind = args
                .kind
                .parse::<database::types::BatchKind>()
                .map_err(|error| Some(format!("kind: {error}")))?;
            let capacity_unit = args
                .capacity_unit
                .parse::<database::types::CapacityUnitId>()
                .map_err(|error| Some(format!("capacity_unit: {error}")))?;
            let starts_at = parse_rfc3339_timestamp("starts_at", &args.starts_at).map_err(Some)?;
            let ends_at = parse_rfc3339_timestamp("ends_at", &args.ends_at).map_err(Some)?;
            let window = crate::schedules::TimeWindow::new(starts_at, ends_at)
                .map_err(|error| Some(error.to_string()))?;
            Ok(crate::mcp::WriteRequest::BookSlot(Box::new(crate::mcp::BookSlotWrite {
                project,
                kind,
                capacity_unit,
                window,
            })))
        },
        crate::mcp::WriteTool::CancelSlot => {
            let args: CancelSlotArgs = parse_write_args(arguments)?;
            let slot_public_id = args
                .slot_id
                .parse::<database::types::Uuidv7>()
                .map_err(|error| Some(format!("slot_id must be a UUIDv7: {error}")))?;
            Ok(crate::mcp::WriteRequest::CancelSlot(crate::mcp::CancelSlotWrite { slot_public_id }))
        },
        crate::mcp::WriteTool::SetScheduleEnabled => {
            let args: SetScheduleEnabledArgs = parse_write_args(arguments)?;
            let public_id = args
                .public_id
                .parse::<database::types::Uuidv7>()
                .map_err(|error| Some(format!("public_id must be a UUIDv7: {error}")))?;
            Ok(crate::mcp::WriteRequest::SetScheduleEnabled(crate::mcp::SetScheduleEnabledWrite {
                public_id,
                enabled: args.enabled,
            }))
        },
        crate::mcp::WriteTool::TriggerRun
        | crate::mcp::WriteTool::RerunJob
        | crate::mcp::WriteTool::CancelRun
        | crate::mcp::WriteTool::AcknowledgeCrash => {
            let object = arguments.as_object().ok_or(None)?;
            let field = |key: &str| object.get(key).and_then(serde_json::Value::as_str).ok_or(None);
            match tool {
                crate::mcp::WriteTool::TriggerRun
                    if object.len() == 2
                        || (object.len() == 3 && object.contains_key("inputs")) =>
                {
                    let project = parse_project_filter(field("project")?).map_err(|_| None)?;
                    let raw = field("ref")?;
                    let requested = if let Ok(sha) = raw.parse::<database::types::Commit>() {
                        crate::mcp::RequestedRef::Sha(sha)
                    } else {
                        let branch = parse_branch_ref(raw).map_err(|_| None)?;
                        if !branch.as_str().starts_with("refs/heads/") {
                            return Err(None);
                        }
                        crate::mcp::RequestedRef::Branch(branch)
                    };
                    let mut inputs = std::collections::BTreeMap::new();
                    if let Some(raw_inputs) = object.get("inputs") {
                        let map = raw_inputs.as_object().ok_or_else(|| {
                            Some("inputs must be an object mapping strings to strings".to_owned())
                        })?;
                        if map.len() > project_config::DISPATCH_INPUTS_MAX {
                            return Err(Some(format!(
                                "{} dispatch inputs exceed maximum {}",
                                map.len(),
                                project_config::DISPATCH_INPUTS_MAX
                            )));
                        }
                        let mut raw_bytes: usize = 0;
                        for (key, value) in map {
                            let Some(text) = value.as_str() else {
                                return Err(Some(format!("input '{key}' value must be a string")));
                            };
                            raw_bytes =
                                raw_bytes.saturating_add(key.len()).saturating_add(text.len());
                            if raw_bytes > project_config::DISPATCH_INPUTS_PAYLOAD_BYTES_MAX {
                                return Err(Some(format!(
                                    "dispatch inputs payload exceeds maximum {} bytes",
                                    project_config::DISPATCH_INPUTS_PAYLOAD_BYTES_MAX
                                )));
                            }
                            inputs.insert(key.clone(), text.to_owned());
                        }
                        if let Err(error) =
                            project_config::validate_raw_dispatch_input_values(&inputs)
                        {
                            return Err(Some(error.to_string()));
                        }
                    }
                    Ok(crate::mcp::WriteRequest::Trigger(project, requested, inputs))
                },
                crate::mcp::WriteTool::RerunJob if object.len() == 1 => {
                    Ok(crate::mcp::WriteRequest::Rerun(
                        parse_job_lookup(field("job_id")?).map_err(|_| None)?,
                    ))
                },
                crate::mcp::WriteTool::CancelRun if object.len() == 1 => {
                    Ok(crate::mcp::WriteRequest::Cancel(
                        parse_run_lookup(field("run_id")?).map_err(|_| None)?,
                    ))
                },
                crate::mcp::WriteTool::AcknowledgeCrash if object.len() == 1 => {
                    Ok(crate::mcp::WriteRequest::Acknowledge(
                        field("artifact_id")?.parse().map_err(|_| None)?,
                    ))
                },
                _ => Err(None),
            }
        },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn invalid_params_keep_the_request_id_and_notifications_have_no_id() {
        for id in [serde_json::json!("a"), serde_json::json!(42), serde_json::Value::Null] {
            let request = serde_json::json!({
                "jsonrpc": "2.0", "method": "tools/call", "id": id, "params": []
            });
            assert_eq!(
                super::parse_jsonrpc_envelope(&request).unwrap_err(),
                super::JsonRpcEnvelopeError::InvalidParams { id: &id }
            );
        }
        let notification = serde_json::json!({"jsonrpc": "2.0", "method": "ping"});
        assert!(matches!(
            super::parse_jsonrpc_envelope(&notification),
            Ok(super::JsonRpcEnvelope::Notification { method: "ping" })
        ));
    }
}
