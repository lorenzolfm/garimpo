pub mod admin;
mod audited;
mod ci;
mod data_sources;
mod domain;
mod observability;
mod schedules;
mod sentinel;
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

fn database_status(error: &database::Error) -> tonic::Status {
    tracing::error!(%error, "database error");
    let failure = crate::failure::DatabaseFailure::classify(error);
    let message = failure.message();
    match failure {
        crate::failure::DatabaseFailure::Unavailable => tonic::Status::unavailable(message),
        crate::failure::DatabaseFailure::Conflicted => tonic::Status::aborted(message),
        crate::failure::DatabaseFailure::CommitUnknown => tonic::Status::unknown(message),
        crate::failure::DatabaseFailure::Internal => tonic::Status::internal(message),
    }
}

fn timestamp(at: time::OffsetDateTime) -> prost_types::Timestamp {
    let nanos = i32::try_from(at.nanosecond())
        .unwrap_or_else(|_| unreachable!("nanosecond is strictly below 1_000_000_000"));
    prost_types::Timestamp { seconds: at.unix_timestamp(), nanos }
}

#[must_use]
pub fn routes(state: crate::state::AppState) -> tonic::service::Routes {
    let timings = features::nextest::Reports::new(state.database.clone());
    let worker = crate::grpc::ci::WorkerGrpc::new(state.clone(), timings.clone());
    let control = crate::grpc::ci::ControlGrpc::new(state.clone(), timings);
    let projects = crate::grpc::domain::Projects { state: state.clone() };
    let runs = crate::grpc::domain::Runs { state: state.clone() };
    let schedules = crate::grpc::schedules::Schedules { state: state.clone() };
    let sentinel = crate::grpc::sentinel::Sentinel { state: state.clone() };
    let data_sources = crate::grpc::data_sources::DataSources { state: state.clone() };
    let observability = crate::grpc::observability::Observability { state };
    crate::grpc::whole::public::routes(
        Ci,
        control,
        worker,
        projects,
        runs,
        schedules,
        sentinel,
        data_sources,
        observability,
    )
}

#[cfg(test)]
mod tests {
    fn refused(kind: diesel::result::DatabaseErrorKind) -> diesel::result::Error {
        diesel::result::Error::DatabaseError(kind, Box::new("refused on table crons".to_owned()))
    }

    #[test]
    fn a_database_error_is_a_code_for_what_the_client_can_do_and_says_no_more() {
        let cases = [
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
            let status = crate::grpc::database_status(&error);

            assert_eq!(status.code(), code, "{error}");
            assert!(!status.message().contains("crons"), "{error}: {}", status.message());
            assert!(status.details().is_empty(), "{error}");
        }
    }
}
