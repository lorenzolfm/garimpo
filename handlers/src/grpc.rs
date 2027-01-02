pub mod admin;
mod audited;
mod ci;
mod domain;
mod inbox;

mod machine_cache;
mod nar_upload;
mod schedules;
mod whole;

struct Ci;

#[tonic::async_trait]
impl crate::grpc::whole::public::GarimpoService for Ci {
    const PING_TRANSACTIONS: database::Budget = database::Budget::of(0);

    async fn ping(
        &self,
        _: tonic::Request<crate::grpc::whole::public::PingRequest>,
    ) -> Result<tonic::Response<crate::proto::PingResponse>, tonic::Status> {
        Ok(tonic::Response::new(crate::proto::PingResponse {
            message: features::ping::ping().to_owned(),
        }))
    }
}

impl From<crate::parse::FieldError> for tonic::Status {
    fn from(error: crate::parse::FieldError) -> Self {
        Self::invalid_argument(error.to_string())
    }
}

fn validate_batch_dictionary(
    kind: database::types::JobKind,
    spec: &serde_json::Value,
) -> Result<(), tonic::Status> {
    let dictionary = &spec["dictionary"];
    if dictionary.is_null() {
        return Ok(());
    }
    match kind {
        database::types::JobKind::Mutation => Err(tonic::Status::invalid_argument(
            "spec_json.dictionary is not supported for mutation jobs",
        )),
        database::types::JobKind::Fuzz
            if !dictionary.as_str().is_some_and(project_config::is_valid_container_path) =>
        {
            Err(tonic::Status::invalid_argument(
                "spec_json.dictionary must be an absolute container file path",
            ))
        },
        _ => Ok(()),
    }
}

fn database_status(error: &database::Error) -> tonic::Status {
    tracing::error!(%error, "database error");
    failure_status(crate::failure::DatabaseFailure::classify(error))
}

fn retried_database_status(error: &database::Error) -> tonic::Status {
    let failure = crate::failure::DatabaseFailure::classify(error);
    match failure {
        crate::failure::DatabaseFailure::Conflicted => {
            tracing::warn!(%error, "database conflict; the client retries");
        },
        crate::failure::DatabaseFailure::Unavailable
        | crate::failure::DatabaseFailure::CommitUnknown
        | crate::failure::DatabaseFailure::Internal => {
            tracing::error!(%error, "database error");
        },
    }
    failure_status(failure)
}

fn failure_status(failure: crate::failure::DatabaseFailure) -> tonic::Status {
    let message = failure.message();
    match failure {
        crate::failure::DatabaseFailure::Unavailable => tonic::Status::unavailable(message),
        crate::failure::DatabaseFailure::Conflicted => tonic::Status::aborted(message),
        crate::failure::DatabaseFailure::CommitUnknown => tonic::Status::unknown(message),
        crate::failure::DatabaseFailure::Internal => tonic::Status::internal(message),
    }
}

const NANOS_PER_SECOND: i32 = 1_000_000_000;
const NANOS_PER_MICROSECOND: i32 = 1_000;
const PROTO_TIMESTAMP_SECONDS_MIN: i64 = -62_135_596_800;
const PROTO_TIMESTAMP_SECONDS_MAX: i64 = 253_402_300_799;

const _: () = assert!(NANOS_PER_SECOND % NANOS_PER_MICROSECOND == 0);
const _: () = assert!(PROTO_TIMESTAMP_SECONDS_MIN < PROTO_TIMESTAMP_SECONDS_MAX);

fn parse_timestamp(
    field: &'static str,
    timestamp: prost_types::Timestamp,
) -> Result<time::OffsetDateTime, tonic::Status> {
    if timestamp.seconds < PROTO_TIMESTAMP_SECONDS_MIN
        || timestamp.seconds > PROTO_TIMESTAMP_SECONDS_MAX
    {
        return Err(tonic::Status::invalid_argument(format!("{field}: timestamp out of range")));
    }
    if timestamp.nanos < 0 || timestamp.nanos >= NANOS_PER_SECOND {
        return Err(tonic::Status::invalid_argument(format!("{field}: nanoseconds out of range")));
    }
    let truncated_nanos = timestamp.nanos - (timestamp.nanos % NANOS_PER_MICROSECOND);
    let total_nanos = i128::from(timestamp.seconds)
        .checked_mul(i128::from(NANOS_PER_SECOND))
        .and_then(|seconds| seconds.checked_add(i128::from(truncated_nanos)))
        .ok_or_else(|| tonic::Status::invalid_argument(format!("{field}: timestamp overflow")))?;
    time::OffsetDateTime::from_unix_timestamp_nanos(total_nanos)
        .map_err(|_| tonic::Status::invalid_argument(format!("{field}: timestamp out of range")))
}

fn timestamp(at: time::OffsetDateTime) -> prost_types::Timestamp {
    let nanos = i32::try_from(at.nanosecond())
        .unwrap_or_else(|_| unreachable!("nanosecond is strictly below 1_000_000_000"));
    prost_types::Timestamp { seconds: at.unix_timestamp(), nanos }
}

fn proto_run_activity(
    activity: database::queries::ci_runs::RunActivity,
) -> crate::proto::RunActivity {
    let duration = |value: std::time::Duration| {
        Some(prost_types::Duration::try_from(value).unwrap_or_else(|error| {
            unreachable!("a run lasts less than a protobuf duration can hold: {error}")
        }))
    };
    crate::proto::RunActivity {
        held: duration(activity.held),
        waiting: duration(activity.waiting),
        running: duration(activity.running),
        state_since: Some(timestamp(activity.since)),
        released_at: activity.released_at.map(timestamp),
    }
}

pub struct ControlRoutes {
    services: tonic::service::Routes,
    database: database::Pool,
}

#[derive(Clone)]
struct Admission {
    database: database::Pool,
    client_wait_max: std::time::Duration,
}

impl ControlRoutes {
    pub fn finish(
        self,
        extra: tonic::service::Routes,
        client_wait_max: std::time::Duration,
    ) -> tonic::service::Routes {
        assert!(!client_wait_max.is_zero());
        let admission = Admission { database: self.database, client_wait_max };
        self.services
            .into_axum_router()
            .merge(extra.into_axum_router().reset_fallback())
            .layer(axum::middleware::from_fn_with_state(admission, admit))
            .into()
    }
}

pub const STREAM_LOGS_SHUTDOWN_FLUSH_MAX: std::time::Duration =
    crate::grpc::ci::STREAM_LOGS_SHUTDOWN_FLUSH_MAX;

pub const NAR_UPLOAD_CLEANUP_WAIT: std::time::Duration = crate::grpc::nar_upload::CLEANUP_WAIT;

#[must_use]
pub fn routes(state: crate::state::AppState, stop: stop::Stop) -> ControlRoutes {
    let timings = features::nextest::Reports::new(state.database.clone());
    let worker = crate::grpc::ci::WorkerGrpc::new(state.clone(), timings.clone(), stop.clone());
    let control = crate::grpc::ci::ControlGrpc::new(state.clone(), timings);
    let projects = crate::grpc::domain::Projects { state: state.clone() };
    let runs = crate::grpc::domain::Runs { state: state.clone() };
    let schedules = crate::grpc::schedules::Schedules { state: state.clone() };
    let inbox = crate::grpc::inbox::service::Inbox { state: state.clone() };
    let database = state.database.clone();
    let machine_cache = crate::grpc::machine_cache::MachineCache::new(state, stop);
    let services = crate::grpc::whole::public::routes(
        Ci,
        control,
        worker,
        projects,
        runs,
        schedules,
        inbox,
        machine_cache,
    );
    ControlRoutes { services, database }
}

async fn admit(
    axum::extract::State(admission): axum::extract::State<Admission>,
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    match request.uri().path().rsplit_once('/') {
        Some(
            ("/grpc.reflection.v1.ServerReflection", "ServerReflectionInfo")
            | ("/garimpo.v1.WorkerService", "StreamLogs" | "UploadNar" | "UploadJobArtifact")
            | ("/garimpo.v1.MachineCacheService", "UploadMachineNar"),
        ) => {},
        Some(
            ("/garimpo.v1.GarimpoService", "Ping")
            | ("/grpc.health.v1.Health", "Check" | "Watch")
            | ("/garimpo.v1.WorkerService" | "/garimpo.v1.MachineCacheService", _),
        ) => {
            request = request.map(|body| RequestBody::bounded(body, admission.client_wait_max));
        },
        Some((
            "/garimpo.v1.ControlService"
            | "/garimpo.v1.ProjectsService"
            | "/garimpo.v1.RunsService"
            | "/garimpo.v1.SchedulesService"
            | "/garimpo.v1.LoopsService",
            _,
        )) => {
            let Some(token) = take_token(request.headers_mut()) else {
                return tonic::Status::unauthenticated(crate::grpc::admin::NO_SESSION).into_http();
            };
            let check = crate::grpc::admin::full_session(&admission.database, &token);
            match database::within(database::Budget::of(2), check).await {
                Ok(session) => {
                    let previous = request.extensions_mut().insert(session);
                    assert!(previous.is_none(), "only admission sets the control session");
                    request =
                        request.map(|body| RequestBody::bounded(body, admission.client_wait_max));
                },
                Err(status) => return status.into_http(),
            }
        },
        _ => return tonic::Status::unimplemented("unknown gRPC method").into_http(),
    }
    next.run(request).await
}

struct RequestBody {
    data: axum::body::BodyDataStream,
    deadline: Option<std::pin::Pin<Box<tokio::time::Sleep>>>,
}

impl RequestBody {
    fn bounded(body: axum::body::Body, client_wait_max: std::time::Duration) -> axum::body::Body {
        axum::body::Body::from_stream(Self {
            data: body.into_data_stream(),
            deadline: Some(Box::pin(tokio::time::sleep(client_wait_max))),
        })
    }
}

impl tonic::codegen::tokio_stream::Stream for RequestBody {
    type Item = Result<axum::body::Bytes, axum::Error>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        let Some(deadline) = self.deadline.as_mut() else {
            return std::task::Poll::Ready(None);
        };
        if deadline.as_mut().poll(context).is_ready() {
            self.deadline = None;
            let status = tonic::Status::deadline_exceeded("request body took too long");
            return std::task::Poll::Ready(Some(Err(axum::Error::new(status))));
        }
        let next = std::pin::Pin::new(&mut self.data).poll_next(context);
        if matches!(next, std::task::Poll::Ready(None | Some(Err(_)))) {
            self.deadline = None;
        }
        next
    }
}

fn take_token(headers: &mut axum::http::HeaderMap) -> Option<features::admin_sessions::Token> {
    if headers.get_all(axum::http::header::AUTHORIZATION).iter().nth(1).is_some() {
        return None;
    }
    let value = headers.remove(axum::http::header::AUTHORIZATION)?;
    let token = value.to_str().ok()?.strip_prefix(crate::grpc::admin::BEARER)?;
    features::admin_sessions::Token::from_text(token).ok()
}

#[cfg(test)]
mod tests {
    #[tokio::test(start_paused = true)]
    async fn control_body_deadline_does_not_restart_after_a_chunk() {
        use tonic::codegen::tokio_stream::StreamExt as _;

        let wait = std::time::Duration::from_secs(10);
        let data = axum::body::Body::from("first").into_data_stream();
        let stalled = data.chain(tonic::codegen::tokio_stream::pending());
        let body = axum::body::Body::from_stream(stalled);
        let mut stream = super::RequestBody::bounded(body, wait).into_data_stream();
        let start = tokio::time::Instant::now();
        tokio::time::advance(std::time::Duration::from_secs(6)).await;
        assert_eq!(stream.next().await.unwrap().unwrap(), "first");
        let error = stream.next().await.unwrap().unwrap_err();
        assert_eq!(start.elapsed(), wait);
        let status = tonic::Status::from_error(error.into_inner());
        assert_eq!(status.code(), tonic::Code::DeadlineExceeded);
        assert!(stream.next().await.is_none());
    }

    #[test]
    fn control_admission_consumes_exactly_one_bearer_header() {
        let token = "A".repeat(features::admin_sessions::TOKEN_TEXT_BYTES);
        let header = axum::http::HeaderValue::try_from(format!("Bearer {token}")).unwrap();
        let mut headers = axum::http::HeaderMap::new();
        assert!(super::take_token(&mut headers).is_none());
        headers.insert(axum::http::header::AUTHORIZATION, header.clone());
        let parsed = super::take_token(&mut headers).unwrap();
        assert_eq!(parsed.to_text().as_str(), token);
        assert!(!headers.contains_key(axum::http::header::AUTHORIZATION));
        headers.append(axum::http::header::AUTHORIZATION, header.clone());
        headers.append(axum::http::header::AUTHORIZATION, header);
        assert!(super::take_token(&mut headers).is_none());
    }

    #[test]
    fn batch_dictionary_overrides_are_validated_before_the_job_is_queued() {
        let fuzz = database::types::JobKind::Fuzz;
        for spec in [
            serde_json::json!({}),
            serde_json::json!({"dictionary": null}),
            serde_json::json!({"dictionary": "/dict/target.dict"}),
        ] {
            assert!(super::validate_batch_dictionary(fuzz, &spec).is_ok());
        }
        for bad in [serde_json::json!(true), serde_json::json!("/dict/../other")] {
            let spec = serde_json::json!({"dictionary": bad});
            let error = super::validate_batch_dictionary(fuzz, &spec).unwrap_err();
            assert_eq!(error.code(), tonic::Code::InvalidArgument);
        }
        let mutation = database::types::JobKind::Mutation;
        let spec = serde_json::json!({"dictionary": "/dict/target.dict"});
        assert!(super::validate_batch_dictionary(mutation, &spec).is_err());
    }

    fn refused(kind: diesel::result::DatabaseErrorKind) -> diesel::result::Error {
        diesel::result::Error::DatabaseError(kind, Box::new("refused on table crons".to_owned()))
    }

    fn lock_timeout() -> database::Error {
        database::Error::Query(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::Unknown,
            Box::new("canceling statement due to lock timeout".to_owned()),
        ))
    }

    #[test]
    fn a_database_error_is_a_code_for_what_the_client_can_do_and_says_no_more() {
        let cases = [
            (lock_timeout(), tonic::Code::Aborted),
            (
                database::Error::Pool(database::PoolError::Timeout(
                    deadpool::managed::TimeoutType::Wait,
                )),
                tonic::Code::Unavailable,
            ),
            (
                database::Error::Query(refused(
                    diesel::result::DatabaseErrorKind::SerializationFailure,
                )),
                tonic::Code::Aborted,
            ),
            (
                database::Error::Aborted(diesel::result::DatabaseErrorKind::SerializationFailure),
                tonic::Code::Aborted,
            ),
            (
                database::Error::CommitUnknown(refused(
                    diesel::result::DatabaseErrorKind::UniqueViolation,
                )),
                tonic::Code::Unknown,
            ),
            (
                database::Error::Query(refused(diesel::result::DatabaseErrorKind::UniqueViolation)),
                tonic::Code::Internal,
            ),
            (
                database::Error::Aborted(diesel::result::DatabaseErrorKind::UniqueViolation),
                tonic::Code::Internal,
            ),
            (
                database::Error::RowCount { expected: 1..=1, found: database::Found::Exactly(0) },
                tonic::Code::Internal,
            ),
            (
                database::Error::RowCount { expected: 0..=1, found: database::Found::PastMax },
                tonic::Code::Internal,
            ),
        ];

        for (error, code) in cases {
            for status in
                [crate::grpc::database_status(&error), crate::grpc::retried_database_status(&error)]
            {
                assert_eq!(status.code(), code, "{error}");
                assert!(!status.message().contains("crons"), "{error}: {}", status.message());
                assert!(status.details().is_empty(), "{error}");
            }
        }
    }

    #[derive(Clone, Default)]
    struct Levels(std::sync::Arc<std::sync::Mutex<Vec<tracing::Level>>>);

    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Levels {
        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            _: tracing_subscriber::layer::Context<'_, S>,
        ) {
            self.0.lock().unwrap().push(*event.metadata().level());
        }
    }

    #[test]
    fn only_a_conflict_or_lock_timeout_that_the_client_retries_is_logged_below_error() {
        use tracing_subscriber::layer::SubscriberExt as _;

        let conflict =
            database::Error::Aborted(diesel::result::DatabaseErrorKind::SerializationFailure);
        let unknown =
            database::Error::CommitUnknown(refused(diesel::result::DatabaseErrorKind::Unknown));
        let levels = Levels::default();
        let subscriber = tracing_subscriber::registry().with(levels.clone());
        tracing::subscriber::with_default(subscriber, || {
            drop(crate::grpc::retried_database_status(&conflict));
            drop(crate::grpc::retried_database_status(&lock_timeout()));
            drop(crate::grpc::retried_database_status(&unknown));
            drop(crate::grpc::database_status(&conflict));
        });
        assert_eq!(
            *levels.0.lock().unwrap(),
            [
                tracing::Level::WARN,
                tracing::Level::WARN,
                tracing::Level::ERROR,
                tracing::Level::ERROR
            ]
        );
    }

    struct PendingChunks;

    impl crate::grpc::nar_upload::NarChunks for PendingChunks {
        async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, tonic::Status> {
            std::future::pending().await
        }
    }

    struct AbortingNarWriter {
        aborted: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }

    impl features::nix_cache::NarWriter for AbortingNarWriter {
        fn receive_and_store_nar<'a>(
            &'a self,
            _nar_sha256: database::types::Sha256Digest,
            _expected_nar_size: database::types::PositiveBigint,
            _expected_file_sha256: database::types::Sha256Digest,
            _expected_file_size: database::types::PositiveBigint,
            mut chunks: tokio::sync::mpsc::Receiver<features::nix_cache::NarUploadChunk>,
        ) -> std::pin::Pin<
            Box<
                dyn Future<
                        Output = Result<
                            features::nix_cache::StagedNar,
                            features::nix_cache::NarWriteError,
                        >,
                    > + Send
                    + 'a,
            >,
        > {
            let aborted = std::sync::Arc::clone(&self.aborted);
            Box::pin(async move {
                while chunks.recv().await.is_some() {}
                aborted.store(true, std::sync::atomic::Ordering::SeqCst);
                Err(features::nix_cache::NarWriteError::Io("aborted".to_owned()))
            })
        }
    }

    #[tokio::test]
    async fn nar_upload_receive_returns_unavailable_and_aborts_writer_on_stop() {
        let aborted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let writer: std::sync::Arc<dyn features::nix_cache::NarWriter> =
            std::sync::Arc::new(AbortingNarWriter { aborted: std::sync::Arc::clone(&aborted) });
        let declared = crate::grpc::nar_upload::declared_nar(
            "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-demo".to_owned(),
            vec![1_u8; 32],
            128,
            vec![2_u8; 32],
            64,
            &crate::grpc::whole::public::NarCompressionInput {
                compression: crate::grpc::whole::public::nar_compression_input::Compression::Zstd(
                    (),
                ),
            },
            Vec::new(),
        )
        .unwrap();
        let (stop, guard) = stop::new();
        let mut stream = PendingChunks;
        let receive = tokio::spawn(async move {
            crate::grpc::nar_upload::receive(&mut stream, writer, &declared, &stop).await
        });
        tokio::task::yield_now().await;
        drop(guard);
        let status = receive.await.unwrap().err().unwrap();
        assert_eq!(status.code(), tonic::Code::Unavailable);
        assert!(aborted.load(std::sync::atomic::Ordering::SeqCst));
    }

    struct SingleChunk(Option<Vec<u8>>);

    impl crate::grpc::nar_upload::NarChunks for SingleChunk {
        fn next_chunk(&mut self) -> impl Future<Output = Result<Option<Vec<u8>>, tonic::Status>> {
            std::future::ready(Ok(self.0.take()))
        }
    }

    struct HangingFinalizeNarWriter {
        finished: std::sync::Arc<tokio::sync::Notify>,
    }

    impl features::nix_cache::NarWriter for HangingFinalizeNarWriter {
        fn receive_and_store_nar<'a>(
            &'a self,
            _nar_sha256: database::types::Sha256Digest,
            _expected_nar_size: database::types::PositiveBigint,
            _expected_file_sha256: database::types::Sha256Digest,
            _expected_file_size: database::types::PositiveBigint,
            mut chunks: tokio::sync::mpsc::Receiver<features::nix_cache::NarUploadChunk>,
        ) -> std::pin::Pin<
            Box<
                dyn Future<
                        Output = Result<
                            features::nix_cache::StagedNar,
                            features::nix_cache::NarWriteError,
                        >,
                    > + Send
                    + 'a,
            >,
        > {
            let finished = std::sync::Arc::clone(&self.finished);
            Box::pin(async move {
                while let Some(chunk) = chunks.recv().await {
                    if matches!(chunk, features::nix_cache::NarUploadChunk::Finish) {
                        finished.notify_one();
                        std::future::pending::<()>().await;
                    }
                }
                Err(features::nix_cache::NarWriteError::Io("aborted".to_owned()))
            })
        }
    }

    #[tokio::test(start_paused = true)]
    async fn nar_upload_receive_returns_unavailable_on_stop_during_finalization() {
        let finished = std::sync::Arc::new(tokio::sync::Notify::new());
        let writer: std::sync::Arc<dyn features::nix_cache::NarWriter> =
            std::sync::Arc::new(HangingFinalizeNarWriter {
                finished: std::sync::Arc::clone(&finished),
            });
        let declared = crate::grpc::nar_upload::declared_nar(
            "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-demo".to_owned(),
            vec![1_u8; 32],
            128,
            vec![2_u8; 32],
            64,
            &crate::grpc::whole::public::NarCompressionInput {
                compression: crate::grpc::whole::public::nar_compression_input::Compression::Zstd(
                    (),
                ),
            },
            Vec::new(),
        )
        .unwrap();
        let (stop, guard) = stop::new();
        let mut stream = SingleChunk(Some(vec![7_u8; 64]));
        let receive = tokio::spawn(async move {
            crate::grpc::nar_upload::receive(&mut stream, writer, &declared, &stop).await
        });
        finished.notified().await;
        let stopped_at = tokio::time::Instant::now();
        drop(guard);
        let status = receive.await.unwrap().err().unwrap();
        assert_eq!(status.code(), tonic::Code::Unavailable);
        assert_eq!(stopped_at.elapsed(), crate::grpc::NAR_UPLOAD_CLEANUP_WAIT);
    }

    #[tokio::test(start_paused = true)]
    async fn admit_bounds_non_streaming_worker_and_machine_cache_bodies_only() {
        use tonic::codegen::tokio_stream::StreamExt as _;
        use tower::ServiceExt as _;

        let wait = std::time::Duration::from_secs(10);
        let pool = database::testing::pool(
            "postgres://postgres@localhost/unused",
            std::num::NonZeroU16::MIN,
            database::WaitTimeout::new(wait).unwrap(),
        )
        .unwrap();
        let admission = super::Admission { database: pool, client_wait_max: wait };
        let app = axum::Router::new()
            .fallback(move |request: axum::extract::Request| async move {
                let mut stream = request.into_body().into_data_stream();
                match tokio::time::timeout(wait + std::time::Duration::from_secs(1), stream.next())
                    .await
                {
                    Ok(Some(Err(error))) => {
                        let status = tonic::Status::from_error(error.into_inner());
                        assert_eq!(status.code(), tonic::Code::DeadlineExceeded);
                        axum::http::StatusCode::REQUEST_TIMEOUT
                    },
                    Err(_) => axum::http::StatusCode::OK,
                    other => panic!("unexpected body stream result: {other:?}"),
                }
            })
            .layer(axum::middleware::from_fn_with_state(admission, super::admit));

        for path in [
            "/garimpo.v1.GarimpoService/Ping",
            "/grpc.health.v1.Health/Check",
            "/grpc.health.v1.Health/Watch",
            "/garimpo.v1.WorkerService/Heartbeat",
            "/garimpo.v1.WorkerService/GetUpstreamArtifact",
            "/garimpo.v1.MachineCacheService/QueryMachinePaths",
        ] {
            let body = axum::body::Body::from_stream(tonic::codegen::tokio_stream::pending::<
                Result<axum::body::Bytes, axum::Error>,
            >());
            let request = axum::http::Request::post(path).body(body).unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), axum::http::StatusCode::REQUEST_TIMEOUT, "{path}");
        }

        for path in [
            "/grpc.reflection.v1.ServerReflection/ServerReflectionInfo",
            "/garimpo.v1.WorkerService/StreamLogs",
            "/garimpo.v1.WorkerService/UploadNar",
            "/garimpo.v1.WorkerService/UploadJobArtifact",
            "/garimpo.v1.MachineCacheService/UploadMachineNar",
        ] {
            let body = axum::body::Body::from_stream(tonic::codegen::tokio_stream::pending::<
                Result<axum::body::Bytes, axum::Error>,
            >());
            let request = axum::http::Request::post(path).body(body).unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), axum::http::StatusCode::OK, "{path}");
        }
    }
}
