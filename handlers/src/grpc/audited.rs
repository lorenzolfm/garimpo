fn bearer_token(
    metadata: &tonic::metadata::MetadataMap,
) -> Option<features::admin_sessions::Token> {
    metadata
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.strip_prefix(crate::grpc::admin::BEARER))
        .and_then(|token| features::admin_sessions::Token::from_text(token).ok())
}

#[derive(Clone, Copy)]
pub(super) enum Service {
    Schedules,
    Observability,
    DataSources,
    ProjectAnalysis,
    Loops,
}

impl Service {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Schedules => database::queries::admin_logs::SCHEDULES_SERVICE,
            Self::Observability => database::queries::admin_logs::OBSERVABILITY_SERVICE,
            Self::DataSources => database::queries::admin_logs::DATA_SOURCES_SERVICE,
            Self::ProjectAnalysis => database::queries::admin_logs::PROJECT_ANALYSIS_SERVICE,
            Self::Loops => database::queries::admin_logs::LOOPS_SERVICE,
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
    (Observability, $rpc_name:literal) => {
        $crate::grpc::audited::method!(
            @const $crate::grpc::audited::Service::Observability,
            $rpc_name
        )
    };
    (DataSources, $rpc_name:literal) => {
        $crate::grpc::audited::method!(
            @const $crate::grpc::audited::Service::DataSources,
            $rpc_name
        )
    };
    (ProjectAnalysis, $rpc_name:literal) => {
        $crate::grpc::audited::method!(
            @const $crate::grpc::audited::Service::ProjectAnalysis,
            $rpc_name
        )
    };
    (Loops, $rpc_name:literal) => {
        $crate::grpc::audited::method!(@const $crate::grpc::audited::Service::Loops, $rpc_name)
    };
}
pub(crate) use method;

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
    method: database::queries::admin_logs::Method,
    audit_body: &serde_json::Value,
    action: F,
) -> Result<tonic::Response<R>, tonic::Status>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<R, tonic::Status>>,
{
    write_as(state, metadata, method, audit_body, |_| action()).await
}

pub(super) async fn write_as<R, F, Fut>(
    state: &crate::state::AppState,
    metadata: &tonic::metadata::MetadataMap,
    method: database::queries::admin_logs::Method,
    audit_body: &serde_json::Value,
    action: F,
) -> Result<tonic::Response<R>, tonic::Status>
where
    F: FnOnce(database::types::Uuidv7) -> Fut,
    Fut: std::future::Future<Output = Result<R, tonic::Status>>,
{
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

#[cfg(test)]
mod tests {
    #[test]
    fn method_macro_formats_each_audited_service() {
        assert_eq!(
            crate::grpc::audited::method!(Schedules, "CreateSchedule").to_string(),
            "/garimpo.v1.SchedulesService/CreateSchedule"
        );
        assert_eq!(
            crate::grpc::audited::method!(Observability, "SetObservability").to_string(),
            "/garimpo.v1.ObservabilityService/SetObservability"
        );
        assert_eq!(
            crate::grpc::audited::method!(DataSources, "Connect").to_string(),
            "/garimpo.v1.DataSourcesService/Connect"
        );
        assert_eq!(
            crate::grpc::audited::method!(ProjectAnalysis, "RequestAnalysis").to_string(),
            "/garimpo.v1.ProjectAnalysisService/RequestAnalysis"
        );
        assert_eq!(
            crate::grpc::audited::method!(Loops, "SetInboxGrade").to_string(),
            "/garimpo.v1.LoopsService/SetInboxGrade"
        );
    }
}
