use crate::connection::sealed::Session as _;
use diesel_async::SimpleAsyncConnection as _;
use diesel_async::TransactionManager as _;
use tracing::Instrument as _;

pub(crate) const BEGIN_READ_WITH_SNAPSHOT: &str =
    "BEGIN TRANSACTION ISOLATION LEVEL SERIALIZABLE READ ONLY NOT DEFERRABLE; SELECT 1";
pub(crate) const BEGIN_WRITE_WITH_SNAPSHOT: &str =
    "BEGIN TRANSACTION ISOLATION LEVEL SERIALIZABLE READ WRITE NOT DEFERRABLE; SELECT 1";

pub const ATTEMPTS_MAX: u8 = 10;

const _: () = assert!(ATTEMPTS_MAX >= 1);

const PAUSE_FIRST_MICROSECONDS: u64 = 10_000;

const PAUSE_LONGEST_MICROSECONDS: u64 = 500_000;

const _: () = assert!(PAUSE_FIRST_MICROSECONDS > 0);
const _: () = assert!(PAUSE_FIRST_MICROSECONDS <= PAUSE_LONGEST_MICROSECONDS);

const fn pause_least_microseconds(attempt: u8) -> u64 {
    assert!(attempt >= 1);
    let mut pause = PAUSE_FIRST_MICROSECONDS;
    let mut doubled = 1;
    while doubled < attempt && pause < PAUSE_LONGEST_MICROSECONDS {
        pause *= 2;
        doubled += 1;
    }
    if pause < PAUSE_LONGEST_MICROSECONDS { pause } else { PAUSE_LONGEST_MICROSECONDS }
}

const fn pause_max(attempt: u8) -> std::time::Duration {
    std::time::Duration::from_micros(pause_least_microseconds(attempt) * 2)
}

const PAUSES_MAX: std::time::Duration = {
    let mut pauses = std::time::Duration::ZERO;
    let mut attempt = 1;
    while attempt < ATTEMPTS_MAX {
        pauses = match pauses.checked_add(pause_max(attempt)) {
            Some(pauses) => pauses,
            None => panic!("the pauses overflow a duration"),
        };
        attempt += 1;
    }
    pauses
};

#[expect(clippy::as_conversions, reason = "a u8 to a u32, which widens, as `From` isn't const")]
pub const ATTEMPTS_END_WITHIN: std::time::Duration =
    match crate::TRANSACTION_TIMEOUT.checked_mul(ATTEMPTS_MAX as u32) {
        Some(attempts) => match attempts.checked_add(PAUSES_MAX) {
            Some(within) => within,
            None => panic!("the attempts and their pauses overflow a duration"),
        },
        None => panic!("the attempts overflow a duration"),
    };

fn pause_after(attempt: u8) -> std::time::Duration {
    assert!((1..ATTEMPTS_MAX).contains(&attempt), "no pause after attempt {attempt}");
    let least = pause_least_microseconds(attempt);
    let random = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), attempt);
    let pause = std::time::Duration::from_micros(least + random % least);
    assert!(pause < pause_max(attempt), "{pause:?}");
    pause
}

pub type Clock = dyn Fn() -> time::OffsetDateTime + Send + Sync;

pub(crate) trait Mode {
    const BEGIN: &'static str;

    const NAME: &'static str;

    const SPAN: &'static str;

    const COMMITS_AN_ERROR: bool;

    type Session<'connection>: crate::connection::sealed::Session;

    fn open<'connection>(
        connection: &'connection mut crate::Connection,
        now: crate::TransactionAt,
        metrics: &'connection crate::metrics::Metrics,
    ) -> Self::Session<'connection>;
}

pub(crate) enum Read {}

impl Mode for Read {
    const BEGIN: &'static str = BEGIN_READ_WITH_SNAPSHOT;
    const NAME: &'static str = "read";
    const SPAN: &'static str = "read transaction";
    const COMMITS_AN_ERROR: bool = true;

    type Session<'connection> = crate::ReadConnection<'connection>;

    fn open<'connection>(
        connection: &'connection mut crate::Connection,
        now: crate::TransactionAt,
        metrics: &'connection crate::metrics::Metrics,
    ) -> Self::Session<'connection> {
        crate::ReadConnection::new(connection, now, metrics)
    }
}

pub(crate) enum Write {}

impl Mode for Write {
    const BEGIN: &'static str = BEGIN_WRITE_WITH_SNAPSHOT;
    const NAME: &'static str = "write";
    const SPAN: &'static str = "write transaction";
    const COMMITS_AN_ERROR: bool = false;

    type Session<'connection> = crate::WriteConnection<'connection>;

    fn open<'connection>(
        connection: &'connection mut crate::Connection,
        now: crate::TransactionAt,
        metrics: &'connection crate::metrics::Metrics,
    ) -> Self::Session<'connection> {
        crate::WriteConnection::new(connection, now, metrics)
    }
}

enum Attempt<T> {
    Done(Result<T, crate::Error>),

    Retry(crate::error::SerializationFailure),
}

impl<T> Attempt<T> {
    fn ended(result: Result<T, crate::Error>) -> Self {
        match result {
            Ok(value) => Self::Done(Ok(value)),
            Err(error) => match error.serialization_failure() {
                Ok(failure) => Self::Retry(failure),
                Err(error) => Self::Done(Err(error)),
            },
        }
    }
}

#[must_use = "a begun transaction holds a connection until it runs"]
pub(crate) struct Begun<M: Mode> {
    connection: diesel_async::pooled_connection::deadpool::Object<crate::Connection>,
    mode: std::marker::PhantomData<M>,
}

pub(crate) enum BeginError {
    Broken { error: diesel::result::Error, recycled: bool },
    TimedOut { recycled: bool },
    Refused(diesel::result::Error),
}

pub(crate) async fn begin<M: Mode>(
    mut connection: diesel_async::pooled_connection::deadpool::Object<crate::Connection>,
    timeout: std::time::Duration,
) -> Result<Begun<M>, BeginError> {
    assert!(!timeout.is_zero(), "a begin timeout is non-zero");
    let depth = transaction_depth(&mut connection);
    assert!(matches!(depth, Ok(None)), "an attempt starts outside a transaction: {depth:?}");
    let recycled =
        diesel_async::pooled_connection::deadpool::Object::metrics(&connection).recycle_count > 0;
    let began = tokio::time::timeout(
        timeout,
        diesel_async::AnsiTransactionManager::begin_transaction_sql(&mut *connection, M::BEGIN),
    )
    .await;
    match began {
        Ok(Ok(())) => {
            let depth = transaction_depth(&mut connection);
            let one_deep = matches!(depth, Ok(Some(level)) if level.get() == 1);
            assert!(one_deep, "begin opens one transaction, not nested: {depth:?}");
            Ok(Begun { connection, mode: std::marker::PhantomData })
        },
        Ok(Err(error)) => {
            let transport_error = matches!(
                error,
                diesel::result::Error::DatabaseError(
                    diesel::result::DatabaseErrorKind::ClosedConnection
                        | diesel::result::DatabaseErrorKind::UnableToSendCommand
                        | diesel::result::DatabaseErrorKind::Unknown,
                    _,
                )
            );
            if diesel_async::pooled_connection::PoolableConnection::is_broken(&mut *connection)
                || transport_error
            {
                drop(diesel_async::pooled_connection::deadpool::Object::take(connection));
                return Err(BeginError::Broken { error, recycled });
            }
            let depth = transaction_depth(&mut connection);
            assert!(
                matches!(depth, Ok(None)),
                "a refused begin leaves no open transaction: {depth:?}"
            );
            Err(BeginError::Refused(error))
        },
        Err(_) => {
            drop(diesel_async::pooled_connection::deadpool::Object::take(connection));
            Err(BeginError::TimedOut { recycled })
        },
    }
}

pub(crate) async fn run<M: Mode, T>(
    _spent: crate::budget::Spent,
    pool: &crate::Pool,
    body: impl AsyncFn(&mut M::Session<'_>) -> Result<T, crate::Error>,
) -> Result<T, crate::Error> {
    let clock = pool.clock();
    let metrics = pool.metrics();
    let mut checkout_remaining = pool.checkout_max();
    assert!(!checkout_remaining.is_zero());
    let mut attempt: u8 = 1;
    loop {
        assert!((1..=ATTEMPTS_MAX).contains(&attempt), "attempt {attempt}");
        let mut begun = pool.begin::<M>(&mut checkout_remaining).await?;

        let span = tracing::info_span!(
            "transaction",
            otel.name = M::SPAN,
            otel.status_code = tracing::field::Empty,
            db.system.name = "postgresql",
            db.transaction.mode = M::NAME,
            db.transaction.attempt = i64::from(attempt),
            error.type = tracing::field::Empty,
            db.response.status_code = tracing::field::Empty,
        );
        let now = crate::TransactionAt::new(clock());
        let outcome = {
            let connection: &mut crate::Connection = &mut begun.connection;
            let attempted = async {
                let depth = transaction_depth(connection);
                let one_deep = matches!(depth, Ok(Some(level)) if level.get() == 1);
                assert!(one_deep, "the closure runs in one transaction, not nested: {depth:?}");

                let (result, standing, on_commit) = {
                    let mut session = M::open(connection, now, metrics);
                    let result = body(&mut session).await;
                    if session.standing() == crate::connection::sealed::Standing::InDoubt {
                        let checked = session.raw().batch_execute("SELECT 1").await;
                        drop(crate::connection::settled(&mut session, checked));
                    }
                    (result, session.standing(), session.take_on_commit())
                };
                let error = match (result, standing) {
                    (Ok(value), crate::connection::sealed::Standing::Alive) => {
                        let committed = commit(connection, Ok(value)).await;
                        if matches!(committed, Attempt::Done(Ok(_))) {
                            for pending in on_commit {
                                pending.record();
                            }
                        }
                        return committed;
                    },
                    (Err(error), crate::connection::sealed::Standing::Alive)
                        if M::COMMITS_AN_ERROR =>
                    {
                        return commit(connection, Err(error)).await;
                    },
                    (
                        Ok(_),
                        crate::connection::sealed::Standing::Miscounted { least, most, found },
                    ) => crate::Error::RowCount { expected: least..=most, found },
                    (Ok(_), crate::connection::sealed::Standing::InDoubt) => {
                        crate::Error::Aborted(diesel::result::DatabaseErrorKind::Unknown)
                    },
                    (Ok(_), crate::connection::sealed::Standing::Aborted(kind)) => {
                        crate::Error::Aborted(kind)
                    },
                    (Err(error), _) => error,
                };
                if diesel_async::AnsiTransactionManager::rollback_transaction(connection)
                    .await
                    .is_err()
                {
                    return Attempt::Done(Err(error));
                }

                let depth = transaction_depth(connection);
                assert!(matches!(depth, Ok(None)), "a rollback ends the transaction: {depth:?}");
                let swallowed = standing
                    == crate::connection::sealed::Standing::Aborted(
                        diesel::result::DatabaseErrorKind::SerializationFailure,
                    );
                if swallowed && !error.is_serialization_failure() {
                    return Attempt::ended(Err(crate::Error::Aborted(
                        diesel::result::DatabaseErrorKind::SerializationFailure,
                    )));
                }
                Attempt::ended(Err(error))
            };
            attempted.instrument(span.clone()).await
        };
        drop(begun);
        match outcome {
            Attempt::Done(result) => return result,
            Attempt::Retry(failure) => {
                let (error_type, status_code) = if failure.is_deadlock() {
                    (crate::call::ErrorType::Deadlock, "40P01")
                } else {
                    (crate::call::ErrorType::SerializationFailure, "40001")
                };
                span.record("error.type", error_type.name());
                span.record("db.response.status_code", status_code);
                span.record("otel.status_code", "error");
                metrics.serialization_failure::<M>();
                if attempt == ATTEMPTS_MAX {
                    metrics.exhausted::<M>();
                    return Err(failure.into_error());
                }
                tokio::time::sleep(pause_after(attempt)).await;
            },
        }
        attempt += 1;
    }
}

async fn commit<T>(
    connection: &mut crate::Connection,
    result: Result<T, crate::Error>,
) -> Attempt<T> {
    if let Err(error) = diesel_async::AnsiTransactionManager::commit_transaction(connection).await {
        let error = crate::error::deadlock_as_serialization_failure(error);
        let error = match error {
            diesel::result::Error::DatabaseError(
                diesel::result::DatabaseErrorKind::SerializationFailure
                | diesel::result::DatabaseErrorKind::UniqueViolation
                | diesel::result::DatabaseErrorKind::ForeignKeyViolation
                | diesel::result::DatabaseErrorKind::ExclusionViolation
                | diesel::result::DatabaseErrorKind::CheckViolation
                | diesel::result::DatabaseErrorKind::NotNullViolation
                | diesel::result::DatabaseErrorKind::RestrictViolation,
                _,
            ) => crate::Error::Query(error),
            unknown => crate::Error::CommitUnknown(unknown),
        };
        return Attempt::ended(Err(error));
    }

    let depth = transaction_depth(connection);
    assert!(matches!(depth, Ok(None)), "a commit ends the transaction: {depth:?}");
    Attempt::ended(result)
}

fn transaction_depth(
    connection: &mut crate::Connection,
) -> diesel::QueryResult<Option<std::num::NonZeroU32>> {
    diesel_async::AnsiTransactionManager::transaction_manager_status_mut(connection)
        .transaction_depth()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_pause_doubles_from_ten_to_500_milliseconds_and_jitters_by_up_to_as_much_again() {
        let steps = [10, 20, 40, 80, 160, 320, 500, 500, 500].map(std::time::Duration::from_millis);
        assert_eq!(steps.len(), usize::from(crate::ATTEMPTS_MAX) - 1);
        for (attempt, step) in (1..).zip(steps) {
            let pauses: std::collections::BTreeSet<_> =
                (0..100).map(|_| crate::transaction::pause_after(attempt)).collect();
            assert!(pauses.len() > 1, "attempt {attempt}: no jitter in {pauses:?}");
            for pause in pauses {
                assert!(pause >= step, "attempt {attempt}: {pause:?}");
                assert!(pause < step * 2, "attempt {attempt}: {pause:?}");
            }
        }
    }

    #[test]
    #[should_panic = "no pause after attempt 10"]
    fn there_is_no_pause_after_the_last_attempt() {
        let _ = crate::transaction::pause_after(crate::ATTEMPTS_MAX);
    }

    #[test]
    #[should_panic = "no pause after attempt 0"]
    fn there_is_no_pause_before_the_first_attempt() {
        let _ = crate::transaction::pause_after(0);
    }

    #[test]
    fn ten_attempts_take_a_hundred_seconds_at_most_and_their_pauses_4260_milliseconds() {
        assert_eq!(crate::ATTEMPTS_MAX, 10);
        assert_eq!(crate::transaction::PAUSES_MAX, std::time::Duration::from_millis(4_260));
        assert_eq!(
            crate::transaction::ATTEMPTS_END_WITHIN,
            std::time::Duration::from_millis(104_260)
        );
    }
}
