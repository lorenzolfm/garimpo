fn bearer_token(
    metadata: &tonic::metadata::MetadataMap,
) -> Option<features::admin_sessions::Token> {
    metadata
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.strip_prefix(crate::grpc::admin::BEARER))
        .and_then(|token| features::admin_sessions::Token::from_text(token).ok())
}

fn method(service: &'static str, rpc_name: &'static str) -> database::queries::admin_logs::Method {
    database::queries::admin_logs::Method::new(service, rpc_name)
        .unwrap_or_else(|error| unreachable!("static {service} method is valid: {error}"))
}

pub(super) async fn authorize(
    state: &crate::state::AppState,
    metadata: &tonic::metadata::MetadataMap,
) -> Result<(), tonic::Status> {
    let token = bearer_token(metadata)
        .ok_or_else(|| tonic::Status::unauthenticated(crate::grpc::admin::NO_SESSION))?;
    crate::grpc::admin::full_session(&state.database, &token).await?;
    Ok(())
}

fn serialize_body(value: &serde_json::Value) -> Vec<u8> {
    let bytes = serde_json::to_vec(value)
        .unwrap_or_else(|error| unreachable!("serde_json::Value serialization failed: {error}"));
    if bytes.len() <= features::admin_logs::BODY_BYTES_MAX {
        return bytes;
    }
    let summary = serde_json::json!({
        "truncated": true,
        "original_bytes": bytes.len(),
    });
    let summary_bytes = serde_json::to_vec(&summary)
        .unwrap_or_else(|error| unreachable!("truncated summary JSON failed: {error}"));
    assert!(summary_bytes.len() <= features::admin_logs::BODY_BYTES_MAX);
    summary_bytes
}

pub(super) async fn write<R, F, Fut>(
    state: &crate::state::AppState,
    metadata: &tonic::metadata::MetadataMap,
    service: &'static str,
    rpc_name: &'static str,
    audit_body: &serde_json::Value,
    action: F,
) -> Result<tonic::Response<R>, tonic::Status>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<R, tonic::Status>>,
{
    write_as(state, metadata, service, rpc_name, audit_body, |_| action()).await
}

pub(super) async fn write_as<R, F, Fut>(
    state: &crate::state::AppState,
    metadata: &tonic::metadata::MetadataMap,
    service: &'static str,
    rpc_name: &'static str,
    audit_body: &serde_json::Value,
    action: F,
) -> Result<tonic::Response<R>, tonic::Status>
where
    F: FnOnce(database::types::Uuidv7) -> Fut,
    Fut: std::future::Future<Output = Result<R, tonic::Status>>,
{
    let method = method(service, rpc_name);
    let token = bearer_token(metadata);
    let body = serialize_body(audit_body);
    let trace_id = telemetry::trace_id().and_then(database::queries::admin_logs::TraceId::new);
    let rpc = format!("{}/{}", method.service(), method.name());
    let call = features::admin_logs::Call {
        token: token.as_ref(),
        method,
        body: &body,
        trace_id,
        commit: state.commit,
    };
    let (opened, auth) =
        features::admin_logs::open_authenticated(&state.database, &*state.cipher, call)
            .await
            .map_err(crate::grpc::admin::log_error)?;

    let result = match auth {
        features::admin_sessions::AuthenticateOutcome::NoSession => {
            Err(tonic::Status::unauthenticated(crate::grpc::admin::NO_SESSION))
        },
        features::admin_sessions::AuthenticateOutcome::MustChangePassword => {
            Err(tonic::Status::permission_denied(crate::grpc::admin::MUST_CHANGE))
        },
        features::admin_sessions::AuthenticateOutcome::Full(session) => {
            action(session.public_id()).await.map(tonic::Response::new)
        },
    };

    let code = crate::grpc::admin::logged_code(
        result.as_ref().map_or_else(tonic::Status::code, |_| tonic::Code::Ok),
    );
    if let Err(error) = features::admin_logs::answer(&state.database, opened, code).await {
        tracing::error!(%error, %rpc, "an admin's write ran and its audit log has no code");
    }
    result
}
