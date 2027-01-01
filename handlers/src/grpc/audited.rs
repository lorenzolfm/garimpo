#[derive(Clone, Copy)]
pub(super) enum Service {
    Schedules,
    Inbox,
}

impl Service {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Schedules => database::queries::admin_logs::SCHEDULES_SERVICE,
            Self::Inbox => database::queries::admin_logs::INBOX_SERVICE,
        }
    }
}

macro_rules! method {
    (@const $service:expr, $rpc_name:literal) => {
        const {
            let service: $crate::grpc::audited::Service = $service;
            match database::queries::admin_logs::Method::new(service.as_str(), $rpc_name) {
                Ok(method) => method,
                Err(_) => panic!("static audited RPC name must be a valid admin_logs::Method"),
            }
        }
    };
    (Schedules, $rpc_name:literal) => {
        $crate::grpc::audited::method!(@const $crate::grpc::audited::Service::Schedules, $rpc_name)
    };
    (Inbox, $rpc_name:literal) => {
        $crate::grpc::audited::method!(@const $crate::grpc::audited::Service::Inbox, $rpc_name)
    };
}
pub(crate) use method;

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
    extensions: &tonic::codegen::http::Extensions,
    method: database::queries::admin_logs::Method,
    audit_body: &serde_json::Value,
    action: F,
) -> Result<tonic::Response<R>, tonic::Status>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<R, tonic::Status>>,
{
    write_as(state, extensions, method, audit_body, |_| action()).await
}

pub(super) async fn write_as<R, F, Fut>(
    state: &crate::state::AppState,
    extensions: &tonic::codegen::http::Extensions,
    method: database::queries::admin_logs::Method,
    audit_body: &serde_json::Value,
    action: F,
) -> Result<tonic::Response<R>, tonic::Status>
where
    F: FnOnce(database::types::Uuidv7) -> Fut,
    Fut: std::future::Future<Output = Result<R, tonic::Status>>,
{
    let session = extensions
        .get::<features::admin_sessions::FullSession>()
        .ok_or_else(|| tonic::Status::unauthenticated(crate::grpc::admin::NO_SESSION))?;
    let body = serialize_body(audit_body);
    let trace_id = telemetry::trace_id().and_then(database::queries::admin_logs::TraceId::new);
    let rpc = format!("{}/{}", method.service(), method.name());
    let call = features::admin_logs::Call {
        token: None,
        method,
        body: &body,
        trace_id,
        commit: state.commit,
    };
    let opened =
        features::admin_logs::open_authenticated(&state.database, &*state.cipher, session, call)
            .await
            .map_err(crate::grpc::admin::log_error)?;
    let result = action(session.public_id()).await.map(tonic::Response::new);

    let code = crate::grpc::admin::logged_code(
        result.as_ref().map_or_else(tonic::Status::code, |_| tonic::Code::Ok),
    );
    if let Err(error) = features::admin_logs::answer(&state.database, opened, code).await {
        tracing::error!(%error, %rpc, "an admin's write ran and its audit log has no code");
    }
    result
}

#[cfg(test)]
mod tests {
    #[test]
    fn method_macro_formats_each_audited_service() {
        assert_eq!(
            crate::grpc::audited::method!(Schedules, "CreateSchedule").to_string(),
            "/garimpo.v1.SchedulesService/CreateSchedule"
        );
        assert_eq!(
            crate::grpc::audited::method!(Inbox, "SetInboxGrade").to_string(),
            "/garimpo.v1.LoopsService/SetInboxGrade"
        );
    }
}
