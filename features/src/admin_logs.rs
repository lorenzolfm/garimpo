pub const COMMIT: Option<database::queries::admin_logs::Commit> =
    match option_env!("GARIMPO_COMMIT") {
        None => None,
        Some(text) => match database::queries::admin_logs::Commit::new(text) {
            Ok(commit) => Some(commit),
            Err(_) => panic!("GARIMPO_COMMIT is a commit's 40 lowercase hex digits"),
        },
    };

pub const BODY_BYTES_MAX: usize = 64 * 1024;

#[derive(Debug)]
pub enum Error {
    Database(database::Error),
    Seal(seal::SealError),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => write!(formatter, "an admin's request wasn't logged: {error}"),
            Self::Seal(error) => {
                write!(formatter, "an admin's request wasn't sealed for its log: {error}")
            },
        }
    }
}

impl std::error::Error for Error {}

pub fn record_unanswered() {
    static UNANSWERED: std::sync::OnceLock<opentelemetry::metrics::Counter<u64>> =
        std::sync::OnceLock::new();
    let unanswered = UNANSWERED.get_or_init(|| {
        opentelemetry::global::meter(crate::SERVICE_NAME)
            .u64_counter("admin.logs.unanswered")
            .with_description("Admin requests whose code their log doesn't hold")
            .with_unit("{request}")
            .build()
    });
    unanswered.add(1, &[]);
}

#[derive(Debug)]
#[must_use = "a log is answered once its handler returns"]
pub struct Opened {
    id: database::types::AdminLogId,
    answered: bool,
}

impl Opened {
    #[must_use]
    pub const fn id(&self) -> database::types::AdminLogId {
        self.id
    }

    const fn from_id(id: database::types::AdminLogId) -> Self {
        Self { id, answered: false }
    }

    pub const fn mark_answered(&mut self) {
        self.answered = true;
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        if !self.answered {
            record_unanswered();
        }
    }
}

pub struct SealedCall {
    method: database::queries::admin_logs::Method,
    body: Option<seal::Ciphertext<database::queries::admin_logs::BodyClass>>,
    trace_id: Option<database::queries::admin_logs::TraceId>,
}

impl SealedCall {
    pub fn seal(
        cipher: &impl seal::Seal,
        method: database::queries::admin_logs::Method,
        body: &[u8],
        trace_id: Option<database::queries::admin_logs::TraceId>,
    ) -> Result<Self, Error> {
        assert!(body.len() <= BODY_BYTES_MAX, "{}: an admin's request is bounded", body.len());
        let body =
            if body.is_empty() { None } else { Some(cipher.seal(body).map_err(Error::Seal)?) };
        Ok(Self { method, body, trace_id })
    }
}

pub async fn create_in_tx(
    connection: &mut database::WriteConnection<'_>,
    call: &SealedCall,
    admin_session_id: Option<database::types::AdminSessionId>,
) -> Result<database::types::AdminLogId, database::Error> {
    let log = database::queries::admin_logs::NewLog {
        admin_session_id,
        method: call.method,
        body: call.body.as_ref(),
        commit: COMMIT,
        trace_id: call.trace_id,
    };
    database::queries::admin_logs::create(connection, log).await
}

pub async fn answer_in_tx(
    connection: &mut database::WriteConnection<'_>,
    id: database::types::AdminLogId,
    code: database::queries::admin_logs::Code,
) -> Result<(), database::Error> {
    database::queries::admin_logs::answer(connection, id, code).await
}

pub async fn write_in_tx(
    connection: &mut database::WriteConnection<'_>,
    call: &SealedCall,
    admin_session_id: Option<database::types::AdminSessionId>,
    code: database::queries::admin_logs::Code,
) -> Result<(), database::Error> {
    let id = create_in_tx(connection, call, admin_session_id).await?;
    answer_in_tx(connection, id, code).await
}

#[doc(hidden)]
pub use database::Error as __DbError;

#[doc(hidden)]
pub use database::queries::admin_logs::Code as __LogCode;

#[doc(hidden)]
pub fn __finish_write<T>(result: Result<T, database::Error>) -> Result<T, database::Error> {
    if result.is_err() {
        record_unanswered();
    }
    result
}

#[doc(hidden)]
pub fn __finish_pre_hash<Rejected, Continue>(
    result: Result<
        std::ops::ControlFlow<Rejected, (database::types::AdminLogId, Continue)>,
        database::Error,
    >,
) -> Result<std::ops::ControlFlow<Rejected, (Opened, Continue)>, database::Error> {
    match result {
        Ok(std::ops::ControlFlow::Break(outcome)) => Ok(std::ops::ControlFlow::Break(outcome)),
        Ok(std::ops::ControlFlow::Continue((id, state))) => {
            Ok(std::ops::ControlFlow::Continue((Opened::from_id(id), state)))
        },
        Err(error) => {
            record_unanswered();
            Err(error)
        },
    }
}

#[macro_export]
macro_rules! logged_tx {
    ($database:expr, $call:expr, |$connection:ident| $body:block) => {{
        let __database = $database;
        let __call: $crate::admin_logs::SealedCall = $call;
        $crate::admin_logs::__finish_write(
            __database
                .write(async move |$connection| {
                    let __res: Result<_, $crate::admin_logs::__DbError> = { $body };
                    let (__admin_session_id, __code, __out) = __res?;
                    $crate::admin_logs::write_in_tx(
                        $connection,
                        &__call,
                        __admin_session_id,
                        __code,
                    )
                    .await?;
                    Ok(__out)
                })
                .await,
        )
    }};
}

#[macro_export]
macro_rules! fresh_session_tx {
    ($database:expr, $call:expr, $token:expr, |$connection:ident, $active:ident| $body:block) => {{
        let __digest = $token.digest();
        $crate::logged_tx!($database, $call, |$connection| {
            match $crate::admin_sessions::seen($connection, &__digest).await? {
                $crate::admin_sessions::Seen::NoSession => Ok((
                    None,
                    $crate::admin_logs::__LogCode::Unauthenticated,
                    $crate::admin_logs::FreshOutcome::NoSession,
                )),
                $crate::admin_sessions::Seen::Ended(__session_id) => Ok((
                    Some(__session_id),
                    $crate::admin_logs::__LogCode::Unauthenticated,
                    $crate::admin_logs::FreshOutcome::NoSession,
                )),
                $crate::admin_sessions::Seen::Open(__open) => {
                    let __session_id = __open.id();
                    let $active = __open.into_admin();
                    if $crate::admin_sessions::password_must_change($active.password()) {
                        Ok((
                            Some(__session_id),
                            $crate::admin_logs::__LogCode::PermissionDenied,
                            $crate::admin_logs::FreshOutcome::MustChangePassword,
                        ))
                    } else {
                        let __res: Result<_, $crate::admin_logs::__DbError> = { $body };
                        let (__code, __out) = __res?;
                        Ok((
                            Some(__session_id),
                            __code,
                            $crate::admin_logs::FreshOutcome::Ran(__out),
                        ))
                    }
                },
            }
        })
    }};
}

#[macro_export]
macro_rules! permissioned_tx {
    (
        $database:expr,
        $call:expr,
        $token:expr,
        $permission:expr,
        |$connection:ident, $active:ident| $body:block
    ) => {{
        let __digest = $token.digest();
        let __permission = $permission;
        $crate::logged_tx!($database, $call, |$connection| {
            match $crate::admin_permissions::gate($connection, &__digest, __permission).await? {
                $crate::admin_permissions::Gated::NoSession => Ok((
                    None,
                    $crate::admin_logs::__LogCode::Unauthenticated,
                    $crate::admin_logs::PermissionedOutcome::NoSession,
                )),
                $crate::admin_permissions::Gated::Ended(__session_id) => Ok((
                    Some(__session_id),
                    $crate::admin_logs::__LogCode::Unauthenticated,
                    $crate::admin_logs::PermissionedOutcome::NoSession,
                )),
                $crate::admin_permissions::Gated::Forbidden(__session_id) => Ok((
                    Some(__session_id),
                    $crate::admin_logs::__LogCode::PermissionDenied,
                    $crate::admin_logs::PermissionedOutcome::Forbidden,
                )),
                $crate::admin_permissions::Gated::MustChangePassword(__session_id) => Ok((
                    Some(__session_id),
                    $crate::admin_logs::__LogCode::PermissionDenied,
                    $crate::admin_logs::PermissionedOutcome::MustChangePassword,
                )),
                $crate::admin_permissions::Gated::Permitted {
                    session_id: __session_id,
                    admin: $active,
                } => {
                    let __res: Result<_, $crate::admin_logs::__DbError> = { $body };
                    let (__code, __out) = __res?;
                    Ok((
                        Some(__session_id),
                        __code,
                        $crate::admin_logs::PermissionedOutcome::Permitted(__out),
                    ))
                },
            }
        })
    }};
}

#[macro_export]
macro_rules! pre_hash_tx {
    ($database:expr, $call:expr, |$connection:ident| $body:block) => {{
        let __database = $database;
        let __call: $crate::admin_logs::SealedCall = $call;
        $crate::admin_logs::__finish_pre_hash(
            __database
                .write(async move |$connection| {
                    let __res: Result<_, $crate::admin_logs::__DbError> = { $body };
                    match __res? {
                        $crate::admin_logs::PreHash::Rejected { session_id, code, outcome } => {
                            $crate::admin_logs::write_in_tx($connection, &__call, session_id, code)
                                .await?;
                            Ok(std::ops::ControlFlow::Break(outcome))
                        },
                        $crate::admin_logs::PreHash::Continue { session_id, state } => {
                            let __id =
                                $crate::admin_logs::create_in_tx($connection, &__call, session_id)
                                    .await?;
                            Ok(std::ops::ControlFlow::Continue((__id, state)))
                        },
                    }
                })
                .await,
        )
    }};
}

#[macro_export]
macro_rules! post_hash_tx {
    ($database:expr, $opened:expr, |$connection:ident| $body:block) => {{
        let __database = $database;
        let mut __opened: $crate::admin_logs::Opened = $opened;
        let __id = __opened.id();
        let __result = __database
            .write(async move |$connection| {
                let __res: Result<_, $crate::admin_logs::__DbError> = { $body };
                let (__code, __out) = __res?;
                let __answered = match $connection
                    .try_savepoint(async |savepoint| {
                        $crate::admin_logs::answer_in_tx(savepoint, __id, __code).await
                    })
                    .await?
                {
                    Ok(()) => true,
                    Err(error) => {
                        tracing::error!(%error, "an admin's request ran and its log has no code");
                        false
                    },
                };
                Ok((__answered, __out))
            })
            .await;
        match __result {
            Ok((__answered, __out)) => {
                if __answered {
                    __opened.mark_answered();
                }
                Ok(__out)
            },
            Err(error) => Err(error),
        }
    }};
}

pub use crate::{fresh_session_tx, logged_tx, permissioned_tx, post_hash_tx, pre_hash_tx};

pub async fn log_answer(
    database: &database::Pool,
    call: SealedCall,
    admin_session_id: Option<database::types::AdminSessionId>,
    code: database::queries::admin_logs::Code,
) -> Result<(), database::Error> {
    logged_tx!(database, call, |_connection| { Ok((admin_session_id, code, ())) })
}

pub async fn log_with_token(
    database: &database::Pool,
    call: SealedCall,
    token: &crate::admin_sessions::Token,
    code: database::queries::admin_logs::Code,
) -> Result<(), database::Error> {
    let digest = token.digest();
    logged_tx!(database, call, |connection| {
        let admin_session_id =
            database::queries::admin_sessions::find_by_token(connection, &digest)
                .await?
                .map(|session| session.id());
        Ok((admin_session_id, code, ()))
    })
}

pub async fn log_permissioned_error(
    database: &database::Pool,
    call: SealedCall,
    token: &crate::admin_sessions::Token,
    permission: crate::admin_permissions::Permission,
    code: database::queries::admin_logs::Code,
) -> Result<PermissionedOutcome<()>, database::Error> {
    permissioned_tx!(database, call, token, permission, |_connection, _active| { Ok((code, ())) })
}

#[must_use]
pub enum FreshOutcome<T> {
    NoSession,
    MustChangePassword,
    Ran(T),
}

#[must_use]
pub enum PermissionedOutcome<T> {
    NoSession,
    MustChangePassword,
    Forbidden,
    Permitted(T),
}

pub enum PreHash<Rejected, Continue> {
    Rejected {
        session_id: Option<database::types::AdminSessionId>,
        code: database::queries::admin_logs::Code,
        outcome: Rejected,
    },
    Continue {
        session_id: Option<database::types::AdminSessionId>,
        state: Continue,
    },
}

pub async fn run_step_up_pre_hash(
    database: &database::Pool,
    call: SealedCall,
    token: &crate::admin_sessions::Token,
) -> Result<
    std::ops::ControlFlow<
        crate::admin_step_up::Refused,
        (Opened, crate::admin_step_up::PasswordFound),
    >,
    database::Error,
> {
    let digest = token.digest();
    pre_hash_tx!(database, call, |connection| {
        match crate::admin_sessions::seen(connection, &digest).await? {
            crate::admin_sessions::Seen::NoSession => Ok::<_, database::Error>(PreHash::Rejected {
                session_id: None,
                code: database::queries::admin_logs::Code::Unauthenticated,
                outcome: crate::admin_step_up::Refused::NoSession,
            }),
            crate::admin_sessions::Seen::Ended(session_id) => Ok(PreHash::Rejected {
                session_id: Some(session_id),
                code: database::queries::admin_logs::Code::Unauthenticated,
                outcome: crate::admin_step_up::Refused::NoSession,
            }),
            crate::admin_sessions::Seen::Open(open) => {
                let session_id = open.id();
                let admin = open.into_admin();
                if crate::admin_sessions::password_must_change(admin.password()) {
                    Ok(PreHash::Rejected {
                        session_id: Some(session_id),
                        code: database::queries::admin_logs::Code::PermissionDenied,
                        outcome: crate::admin_step_up::Refused::MustChangePassword,
                    })
                } else {
                    match crate::admin_step_up::find_for_password_in_tx(connection, admin).await? {
                        std::ops::ControlFlow::Continue(found) => {
                            Ok(PreHash::Continue { session_id: Some(session_id), state: found })
                        },
                        std::ops::ControlFlow::Break(refused) => Ok(PreHash::Rejected {
                            session_id: Some(session_id),
                            code: database::queries::admin_logs::Code::PermissionDenied,
                            outcome: refused,
                        }),
                    }
                }
            },
        }
    })
}

pub async fn run_step_up_with_totp_pre_hash(
    database: &database::Pool,
    call: SealedCall,
    token: &crate::admin_sessions::Token,
) -> Result<
    std::ops::ControlFlow<
        crate::admin_step_up::TotpStopped,
        (Opened, crate::admin_step_up::PasswordWithTotpFound),
    >,
    database::Error,
> {
    let digest = token.digest();
    pre_hash_tx!(database, call, |connection| {
        match crate::admin_sessions::seen(connection, &digest).await? {
            crate::admin_sessions::Seen::NoSession => Ok::<_, database::Error>(PreHash::Rejected {
                session_id: None,
                code: database::queries::admin_logs::Code::Unauthenticated,
                outcome: crate::admin_step_up::TotpStopped::Refused(
                    crate::admin_step_up::Refused::NoSession,
                ),
            }),
            crate::admin_sessions::Seen::Ended(session_id) => Ok(PreHash::Rejected {
                session_id: Some(session_id),
                code: database::queries::admin_logs::Code::Unauthenticated,
                outcome: crate::admin_step_up::TotpStopped::Refused(
                    crate::admin_step_up::Refused::NoSession,
                ),
            }),
            crate::admin_sessions::Seen::Open(open) => {
                let session_id = open.id();
                let admin = open.into_admin();
                if crate::admin_sessions::password_must_change(admin.password()) {
                    Ok(PreHash::Rejected {
                        session_id: Some(session_id),
                        code: database::queries::admin_logs::Code::PermissionDenied,
                        outcome: crate::admin_step_up::TotpStopped::Refused(
                            crate::admin_step_up::Refused::MustChangePassword,
                        ),
                    })
                } else {
                    match crate::admin_step_up::find_for_password_with_totp_in_tx(connection, admin)
                        .await?
                    {
                        std::ops::ControlFlow::Continue(found) => {
                            Ok(PreHash::Continue { session_id: Some(session_id), state: found })
                        },
                        std::ops::ControlFlow::Break(stopped) => {
                            let code = match stopped {
                                crate::admin_step_up::TotpStopped::TotpOff => {
                                    database::queries::admin_logs::Code::FailedPrecondition
                                },
                                crate::admin_step_up::TotpStopped::Refused(_) => {
                                    database::queries::admin_logs::Code::PermissionDenied
                                },
                            };
                            Ok(PreHash::Rejected {
                                session_id: Some(session_id),
                                code,
                                outcome: stopped,
                            })
                        },
                    }
                }
            },
        }
    })
}

pub async fn run_permissioned_step_up_pre_hash(
    database: &database::Pool,
    call: SealedCall,
    token: &crate::admin_sessions::Token,
    permission: crate::admin_permissions::Permission,
) -> Result<
    std::ops::ControlFlow<
        crate::admin_permissions::Refused,
        (Opened, crate::admin_step_up::PasswordFound),
    >,
    database::Error,
> {
    let digest = token.digest();
    pre_hash_tx!(database, call, |connection| {
        match crate::admin_permissions::gate(connection, &digest, permission).await? {
            crate::admin_permissions::Gated::NoSession => {
                Ok::<_, database::Error>(PreHash::Rejected {
                    session_id: None,
                    code: database::queries::admin_logs::Code::Unauthenticated,
                    outcome: crate::admin_permissions::Refused::StepUp(
                        crate::admin_step_up::Refused::NoSession,
                    ),
                })
            },
            crate::admin_permissions::Gated::Ended(session_id) => Ok(PreHash::Rejected {
                session_id: Some(session_id),
                code: database::queries::admin_logs::Code::Unauthenticated,
                outcome: crate::admin_permissions::Refused::StepUp(
                    crate::admin_step_up::Refused::NoSession,
                ),
            }),
            crate::admin_permissions::Gated::Forbidden(session_id) => Ok(PreHash::Rejected {
                session_id: Some(session_id),
                code: database::queries::admin_logs::Code::PermissionDenied,
                outcome: crate::admin_permissions::Refused::Forbidden,
            }),
            crate::admin_permissions::Gated::MustChangePassword(session_id) => {
                Ok(PreHash::Rejected {
                    session_id: Some(session_id),
                    code: database::queries::admin_logs::Code::PermissionDenied,
                    outcome: crate::admin_permissions::Refused::StepUp(
                        crate::admin_step_up::Refused::MustChangePassword,
                    ),
                })
            },
            crate::admin_permissions::Gated::Permitted { session_id, admin } => {
                match crate::admin_step_up::find_for_password_in_tx(connection, admin).await? {
                    std::ops::ControlFlow::Continue(found) => {
                        Ok(PreHash::Continue { session_id: Some(session_id), state: found })
                    },
                    std::ops::ControlFlow::Break(refused) => Ok(PreHash::Rejected {
                        session_id: Some(session_id),
                        code: database::queries::admin_logs::Code::PermissionDenied,
                        outcome: crate::admin_permissions::Refused::StepUp(refused),
                    }),
                }
            },
        }
    })
}

pub struct Call<'a> {
    pub token: Option<&'a crate::admin_sessions::Token>,
    pub method: database::queries::admin_logs::Method,
    pub body: &'a [u8],
    pub trace_id: Option<database::queries::admin_logs::TraceId>,
}

async fn open_with<T, Gate>(
    database: &database::Pool,
    cipher: &impl seal::Seal,
    call: Call<'_>,
    gate: Gate,
) -> Result<(Opened, T), Error>
where
    Gate: AsyncFn(
        &mut database::WriteConnection<'_>,
        Option<&database::queries::admin_sessions::TokenDigest>,
    ) -> Result<(Option<database::types::AdminSessionId>, T), database::Error>,
{
    let Call { token, method, body, trace_id } = call;
    let digest = token.map(crate::admin_sessions::Token::digest);
    let sealed = SealedCall::seal(cipher, method, body, trace_id)?;
    let created = database.write(async |connection| {
        let (admin_session_id, out) = gate(connection, digest.as_ref()).await?;
        let id = create_in_tx(connection, &sealed, admin_session_id).await?;
        Ok((id, out))
    });
    let (id, out) = created.await.map_err(Error::Database)?;
    Ok((Opened::from_id(id), out))
}

pub async fn open(
    database: &database::Pool,
    cipher: &impl seal::Seal,
    call: Call<'_>,
) -> Result<Opened, Error> {
    let (opened, ()) = open_with(database, cipher, call, async |connection, digest| {
        let admin_session_id = match digest {
            None => None,
            Some(digest) => database::queries::admin_sessions::find_by_token(connection, digest)
                .await?
                .map(|session| session.id()),
        };
        Ok((admin_session_id, ()))
    })
    .await?;
    Ok(opened)
}

pub async fn open_permissioned(
    database: &database::Pool,
    cipher: &impl seal::Seal,
    call: Call<'_>,
    permission: crate::admin_permissions::Permission,
) -> Result<(Opened, crate::admin_permissions::Check), Error> {
    open_with(database, cipher, call, async move |connection, digest| {
        let Some(digest) = digest else {
            return Ok((None, crate::admin_permissions::Check::NoSession));
        };
        let gated = crate::admin_permissions::gate(connection, digest, permission);
        Ok(match gated.await? {
            crate::admin_permissions::Gated::NoSession => {
                (None, crate::admin_permissions::Check::NoSession)
            },
            crate::admin_permissions::Gated::Ended(session_id) => {
                (Some(session_id), crate::admin_permissions::Check::NoSession)
            },
            crate::admin_permissions::Gated::Forbidden(session_id) => {
                (Some(session_id), crate::admin_permissions::Check::Forbidden)
            },
            crate::admin_permissions::Gated::MustChangePassword(session_id) => {
                (Some(session_id), crate::admin_permissions::Check::MustChangePassword)
            },
            crate::admin_permissions::Gated::Permitted { session_id, admin: _ } => {
                (Some(session_id), crate::admin_permissions::Check::Permitted)
            },
        })
    })
    .await
}

pub async fn answer(
    database: &database::Pool,
    mut opened: Opened,
    code: database::queries::admin_logs::Code,
) -> Result<(), database::Error> {
    let id = opened.id;
    let answered = database.write(async move |connection| {
        database::queries::admin_logs::answer(connection, id, code).await
    });
    let answered = answered.await;
    opened.answered = answered.is_ok();
    answered
}

#[cfg(test)]
mod tests {
    use seal::Open as _;

    fn method(name: &'static str) -> database::queries::admin_logs::Method {
        database::queries::admin_logs::Method::new(database::queries::admin_logs::SERVICE, name)
            .unwrap()
    }

    async fn open(
        setup: &crate::admin_sessions::tests::Setup,
        token: Option<&crate::admin_sessions::Token>,
        body: &[u8],
    ) -> crate::admin_logs::Opened {
        let call = crate::admin_logs::Call {
            token,
            method: method("WhoAmI"),
            body,
            trace_id: database::queries::admin_logs::TraceId::new([7; 16]),
        };
        crate::admin_logs::open(&setup.database, &seal::testing::cipher(), call).await.unwrap()
    }

    async fn logs(setup: &crate::admin_sessions::tests::Setup) -> Vec<String> {
        let select = "SELECT concat_ws(' ', coalesce(admin_session_id::text, 'none'), method,
                        encode(trace_id, 'hex'), coalesce(commit, 'no-commit'),
                        coalesce((SELECT code::text FROM admin_log_answers
                                  WHERE admin_log_id = id), 'unanswered'))
                      FROM admin_logs ORDER BY id";
        let rows = setup.client.query(select, &[]).await.unwrap();
        rows.iter().map(|row| row.get(0)).collect()
    }

    #[tokio::test]
    async fn a_log_names_the_session_its_token_finds_and_none_for_another() {
        let setup = crate::admin_sessions::tests::setup().await;
        let signed_in = setup.signed_in(setup.password.expose()).await;
        let session: i64 =
            setup.client.query_one("SELECT id FROM admin_sessions", &[]).await.unwrap().get(0);
        let other = crate::admin_sessions::Token::from_text(&"A".repeat(43)).unwrap();

        let opened = [
            open(&setup, Some(&signed_in.token), b"a body").await,
            open(&setup, Some(&other), b"").await,
            open(&setup, None, b"").await,
        ];
        for opened in opened {
            let code = database::queries::admin_logs::Code::Ok;
            crate::admin_logs::answer(&setup.database, opened, code).await.unwrap();
        }

        let commit = crate::admin_logs::COMMIT
            .map_or_else(|| "no-commit".to_owned(), |commit| commit.as_str().to_owned());
        let path = "/garimpo.admin.v1.AdminService/WhoAmI";
        let trace = "07".repeat(16);
        assert_eq!(
            logs(&setup).await,
            [
                format!("{session} {path} {trace} {commit} 0"),
                format!("none {path} {trace} {commit} 0"),
                format!("none {path} {trace} {commit} 0"),
            ]
        );
        let rows = setup.client.query("SELECT body FROM admin_logs ORDER BY id", &[]).await;
        let cipher = seal::testing::cipher();
        let open_body = |row: &tokio_postgres::Row| {
            let sealed: Option<Vec<u8>> = row.get(0);
            sealed
                .map(|sealed| cipher.open::<seal::AdminLog, Vec<u8>, _>(sealed.as_slice()).unwrap())
        };
        let bodies: Vec<Option<Vec<u8>>> = rows.unwrap().iter().map(open_body).collect();
        assert_eq!(bodies, [Some(b"a body".to_vec()), None, None]);
    }

    #[tokio::test]
    async fn a_session_that_timed_out_is_still_named_and_an_ended_one_is_not() {
        let setup = crate::admin_sessions::tests::setup().await;
        let signed_in = setup.signed_in(setup.password.expose()).await;
        setup.pass(database::queries::admin_sessions::IDLE_MAX);

        let timed_out = open(&setup, Some(&signed_in.token), b"").await;
        let found = setup.authenticated(&signed_in.token).await;
        let ended = open(&setup, Some(&signed_in.token), b"").await;

        let no_session = matches!(found, crate::admin_sessions::AuthenticateOutcome::NoSession);
        assert!(no_session, "{found:?}");
        drop((timed_out, ended));
        let logs = logs(&setup).await;
        assert!(!logs[0].starts_with("none "), "{logs:?}");
        assert!(logs[1].starts_with("none "), "{logs:?}");
    }

    #[tokio::test]
    async fn a_log_is_answered_once_with_its_handler_s_code() {
        let setup = crate::admin_sessions::tests::setup().await;
        let opened = open(&setup, None, b"").await;

        let code = database::queries::admin_logs::Code::Unauthenticated;
        crate::admin_logs::answer(&setup.database, opened, code).await.unwrap();

        assert!(logs(&setup).await[0].ends_with(" 16"), "{:?}", logs(&setup).await);
    }

    #[tokio::test]
    async fn a_log_dropped_or_whose_answer_fails_is_counted_and_one_answered_is_not() {
        let metrics = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
        let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(metrics.clone()).build();
        let meters =
            opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
        opentelemetry::global::set_meter_provider(meters.clone());
        let setup = crate::admin_sessions::tests::setup().await;
        let code = database::queries::admin_logs::Code::Ok;

        let answered = open(&setup, None, b"").await;
        crate::admin_logs::answer(&setup.database, answered, code).await.unwrap();
        drop(open(&setup, None, b"").await);
        let refuse = "ALTER TABLE admin_log_answers
                        ADD CONSTRAINT admin_log_answers_refused CHECK (FALSE) NOT VALID";
        setup.client.batch_execute(refuse).await.unwrap();
        let refused = open(&setup, None, b"").await;
        let failed = crate::admin_logs::answer(&setup.database, refused, code).await;

        assert!(failed.is_err(), "{failed:?}");
        meters.force_flush().unwrap();
        let exported = metrics.get_finished_metrics().unwrap();
        let last = exported.last().unwrap();
        let unanswered: Vec<u64> = last
            .scope_metrics()
            .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
            .filter(|metric| metric.name() == "admin.logs.unanswered")
            .flat_map(|metric| {
                let opentelemetry_sdk::metrics::data::AggregatedMetrics::U64(
                    opentelemetry_sdk::metrics::data::MetricData::Sum(sum),
                ) = metric.data()
                else {
                    panic!("admin.logs.unanswered is a sum of whole numbers");
                };
                sum.data_points()
                    .map(opentelemetry_sdk::metrics::data::SumDataPoint::value)
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(unanswered, [2]);
    }

    #[tokio::test]
    async fn two_pods_logging_at_once_never_conflict() {
        const ROUNDS: usize = 100;
        let setup = crate::admin_sessions::tests::setup().await;
        let token = setup.signed_in(setup.password.expose()).await.token;
        let connections = std::num::NonZeroU16::new(4).unwrap();
        let url = setup.test_database.url();
        let pod = || {
            let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
            database::testing::pool(url, connections, wait).unwrap()
        };
        let pods = [pod(), pod()];
        let log_rounds = async |database: &database::Pool, token| {
            let cipher = seal::testing::cipher();
            for round in 0..ROUNDS {
                let body = round.to_be_bytes();
                let call = crate::admin_logs::Call {
                    token,
                    method: method("WhoAmI"),
                    body: &body,
                    trace_id: None,
                };
                let opened = crate::admin_logs::open(database, &cipher, call).await.unwrap();
                let code = database::queries::admin_logs::Code::Ok;
                crate::admin_logs::answer(database, opened, code).await.unwrap();
            }
        };

        tokio::join!(log_rounds(&pods[0], Some(&token)), log_rounds(&pods[1], None));

        let logs = logs(&setup).await;
        assert_eq!(logs.len(), 2 * ROUNDS);
        assert_eq!(logs.iter().filter(|log| log.starts_with("none ")).count(), ROUNDS);
        assert!(logs.iter().all(|log| log.ends_with(" 0")), "{logs:?}");
    }
}
