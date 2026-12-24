pub struct Credentials {
    pub password: password::Password,
    pub offered: crate::admin_totp::Offered,
    pub client_address: database::queries::admin_user_auth_attempts::ClientAddress,
}

pub struct PasskeyProof {
    pub asserted: crate::admin_passkeys::Asserted,
    pub client_address: database::queries::admin_user_auth_attempts::ClientAddress,
}

pub enum Proof {
    Password(Credentials),
    Passkey(PasskeyProof),
}

pub struct Keys<'keys, Cipher> {
    pub hasher: &'keys password::Hasher,
    pub cipher: &'keys Cipher,
    pub indexes: &'keys blind_index::Indexes,
    pub relying_party: &'keys webauthn::RelyingParty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    NoSession,
    MustChangePassword,
    LockedOut,
    WrongCredentials,
    WrongPasskey,
    NoChallenge,
    ChallengeExpired,
    ChangedMeanwhile,
}

#[derive(Clone, Copy)]
pub(crate) enum TotpStopped {
    Refused(Refused),
    TotpOff,
}

struct Found<Totp> {
    admin_id: database::types::AdminUserId,
    hash: database::queries::admin_user_passwords::StoredHash,
    totp: Totp,
}

pub(crate) struct FreshProof<S> {
    client_address: database::queries::admin_user_auth_attempts::ClientAddress,
    by: By<S>,
}

pub(crate) type Fresh = FreshProof<crate::admin_totp::Second>;
pub(crate) type FreshWithTotp = FreshProof<crate::admin_totp::OnSecond>;

enum By<S> {
    Password {
        admin_id: database::types::AdminUserId,
        hash: database::queries::admin_user_passwords::StoredHash,
        second: S,
    },
    Passkey {
        asserted: crate::admin_passkeys::Asserted,
        relying_party: webauthn::RelyingParty,
    },
}

struct OptionalTotp;
struct RequiredTotp;

trait TotpPolicy {
    type Totp: Send + 'static;
    type Second;
    type Stopped: Send + 'static;
    type RecheckOutput<'fresh>;

    fn map_refused(refused: Refused) -> Self::Stopped;

    fn select_totp(
        totp: Option<database::queries::admin_user_totps::Totp>,
    ) -> Result<Self::Totp, Self::Stopped>;

    fn open_second(
        cipher: &impl seal::Open,
        totp: &Self::Totp,
        factor: crate::admin_totp::Factor,
        password: database::queries::admin_user_auth_attempts::PasswordCheck,
    ) -> Result<Self::Second, seal::OpenError>;

    fn pair_password(
        admin: database::queries::admin_users::ActiveAdmin,
        client_address: database::queries::admin_user_auth_attempts::ClientAddress,
        second: &Self::Second,
        totp: Option<database::queries::admin_user_totps::Totp>,
    ) -> Result<Self::RecheckOutput<'_>, crate::admin_totp::ChangedMeanwhile>;

    async fn finalize_passkey<'fresh>(
        connection: &mut database::ReadConnection<'_>,
        rechecked: Rechecked<'fresh>,
    ) -> Result<std::ops::ControlFlow<Self::Stopped, Self::RecheckOutput<'fresh>>, database::Error>;
}

impl TotpPolicy for OptionalTotp {
    type Totp = Option<database::queries::admin_user_totps::Totp>;
    type Second = crate::admin_totp::Second;
    type Stopped = Refused;
    type RecheckOutput<'fresh> = Rechecked<'fresh>;

    fn map_refused(refused: Refused) -> Self::Stopped {
        refused
    }

    fn select_totp(
        totp: Option<database::queries::admin_user_totps::Totp>,
    ) -> Result<Self::Totp, Self::Stopped> {
        Ok(totp)
    }

    fn open_second(
        cipher: &impl seal::Open,
        totp: &Self::Totp,
        factor: crate::admin_totp::Factor,
        password: database::queries::admin_user_auth_attempts::PasswordCheck,
    ) -> Result<Self::Second, seal::OpenError> {
        crate::admin_totp::open_for(cipher, totp.as_ref(), factor, password)
    }

    fn pair_password(
        admin: database::queries::admin_users::ActiveAdmin,
        client_address: database::queries::admin_user_auth_attempts::ClientAddress,
        second: &Self::Second,
        totp: Option<database::queries::admin_user_totps::Totp>,
    ) -> Result<Self::RecheckOutput<'_>, crate::admin_totp::ChangedMeanwhile> {
        let second = crate::admin_totp::pair_unchanged(second, totp)?;
        Ok(Rechecked { admin, by: RecheckedBy::Password { second }, client_address })
    }

    fn finalize_passkey<'fresh>(
        _connection: &mut database::ReadConnection<'_>,
        rechecked: Rechecked<'fresh>,
    ) -> impl std::future::Future<
        Output = Result<
            std::ops::ControlFlow<Self::Stopped, Self::RecheckOutput<'fresh>>,
            database::Error,
        >,
    > {
        std::future::ready(Ok(std::ops::ControlFlow::Continue(rechecked)))
    }
}

impl TotpPolicy for RequiredTotp {
    type Totp = database::queries::admin_user_totps::Totp;
    type Second = crate::admin_totp::OnSecond;
    type Stopped = TotpStopped;
    type RecheckOutput<'fresh> = (Rechecked<'fresh>, database::types::AdminTotpId);

    fn map_refused(refused: Refused) -> Self::Stopped {
        TotpStopped::Refused(refused)
    }

    fn select_totp(
        totp: Option<database::queries::admin_user_totps::Totp>,
    ) -> Result<Self::Totp, Self::Stopped> {
        totp.ok_or(TotpStopped::TotpOff)
    }

    fn open_second(
        cipher: &impl seal::Open,
        totp: &Self::Totp,
        factor: crate::admin_totp::Factor,
        password: database::queries::admin_user_auth_attempts::PasswordCheck,
    ) -> Result<Self::Second, seal::OpenError> {
        crate::admin_totp::open_on(cipher, totp, factor, password)
    }

    fn pair_password(
        admin: database::queries::admin_users::ActiveAdmin,
        client_address: database::queries::admin_user_auth_attempts::ClientAddress,
        second: &Self::Second,
        totp: Option<database::queries::admin_user_totps::Totp>,
    ) -> Result<Self::RecheckOutput<'_>, crate::admin_totp::ChangedMeanwhile> {
        let paired = crate::admin_totp::pair_unchanged_on(second, totp)?;
        Ok((
            Rechecked { admin, by: RecheckedBy::Password { second: paired }, client_address },
            second.totp_id(),
        ))
    }

    async fn finalize_passkey<'fresh>(
        connection: &mut database::ReadConnection<'_>,
        rechecked: Rechecked<'fresh>,
    ) -> Result<std::ops::ControlFlow<Self::Stopped, Self::RecheckOutput<'fresh>>, database::Error>
    {
        let totp =
            database::queries::admin_user_totps::find_on(connection, Some(rechecked.admin.id()))
                .await?;
        let Some(totp) = totp else {
            return Ok(std::ops::ControlFlow::Break(TotpStopped::TotpOff));
        };
        Ok(std::ops::ControlFlow::Continue((rechecked, totp.id)))
    }
}

const fn refused_by(refused: crate::admin_sessions::FreshRefused) -> Refused {
    match refused {
        crate::admin_sessions::FreshRefused::NoSession => Refused::NoSession,
        crate::admin_sessions::FreshRefused::MustChangePassword => Refused::MustChangePassword,
    }
}

type SessionError = crate::admin_sessions::Error;

async fn find_for_password<P: TotpPolicy>(
    database: &database::Pool,
    digest: database::queries::admin_sessions::TokenDigest,
) -> Result<std::ops::ControlFlow<P::Stopped, Found<P::Totp>>, database::Error> {
    database
        .write(async move |connection| {
            let admin = match crate::admin_sessions::fresh_session(connection, &digest).await? {
                std::ops::ControlFlow::Continue(admin) => admin,
                std::ops::ControlFlow::Break(stop) => {
                    return Ok(std::ops::ControlFlow::Break(P::map_refused(refused_by(stop))));
                },
            };
            let totp =
                database::queries::admin_user_totps::find_on(connection, Some(admin.id())).await?;
            let totp = match P::select_totp(totp) {
                Ok(totp) => totp,
                Err(stop) => return Ok(std::ops::ControlFlow::Break(stop)),
            };
            let gate = crate::admin_sessions::gate(connection, &admin).await?;
            if gate == database::queries::admin_user_auth_attempts::ActiveGate::LockedOut {
                return Ok(std::ops::ControlFlow::Break(P::map_refused(Refused::LockedOut)));
            }
            Ok(std::ops::ControlFlow::Continue(Found {
                admin_id: admin.id(),
                hash: admin.into_password().hash,
                totp,
            }))
        })
        .await
}

async fn prove_inner<P: TotpPolicy>(
    database: &database::Pool,
    keys: &Keys<'_, impl seal::Open>,
    token: &crate::admin_sessions::Token,
    proof: Proof,
) -> Result<std::ops::ControlFlow<P::Stopped, FreshProof<P::Second>>, SessionError> {
    match proof {
        Proof::Password(Credentials { password, offered, client_address }) => {
            let factor = crate::admin_totp::Factor::blind_indexed(offered, keys.indexes);
            let found = find_for_password::<P>(database, token.digest()).await?;
            let found = match found {
                std::ops::ControlFlow::Continue(found) => found,
                std::ops::ControlFlow::Break(stopped) => {
                    return Ok(std::ops::ControlFlow::Break(stopped));
                },
            };
            let slot = keys.hasher.slot().map_err(crate::admin_sessions::Error::Busy)?;
            let (found, verified) =
                crate::admin_sessions::verify(slot, password, found, |found| &found.hash).await?;
            let password =
                database::queries::admin_user_auth_attempts::PasswordCheck::from(&verified);
            let Found { admin_id, hash, totp } = found;
            let second = P::open_second(keys.cipher, &totp, factor, password)
                .map_err(crate::admin_sessions::Error::Open)?;
            let by = By::Password { admin_id, hash, second };
            Ok(std::ops::ControlFlow::Continue(FreshProof { client_address, by }))
        },
        Proof::Passkey(PasskeyProof { asserted, client_address }) => {
            let relying_party = keys.relying_party.clone();
            let by = By::Passkey { asserted, relying_party };
            Ok(std::ops::ControlFlow::Continue(FreshProof { client_address, by }))
        },
    }
}

pub(crate) async fn prove(
    database: &database::Pool,
    keys: &Keys<'_, impl seal::Open>,
    token: &crate::admin_sessions::Token,
    proof: Proof,
) -> Result<std::ops::ControlFlow<Refused, Fresh>, SessionError> {
    prove_inner::<OptionalTotp>(database, keys, token, proof).await
}

pub async fn verify(
    database: &database::Pool,
    keys: &Keys<'_, impl seal::Open>,
    token: &crate::admin_sessions::Token,
    proof: Proof,
) -> Result<std::ops::ControlFlow<Refused>, crate::admin_sessions::Error> {
    let fresh = match prove(database, keys, token, proof).await? {
        std::ops::ControlFlow::Break(refused) => return Ok(std::ops::ControlFlow::Break(refused)),
        std::ops::ControlFlow::Continue(fresh) => fresh,
    };
    let digest = token.digest();
    let verified = database.write(async move |connection| {
        let admin = match fresh_admin(connection, &digest, &fresh).await? {
            std::ops::ControlFlow::Break(refused) => {
                return Ok(std::ops::ControlFlow::Break(refused));
            },
            std::ops::ControlFlow::Continue(admin) => admin,
        };
        let kind = database::queries::admin_user_auth_attempts::StepUp::VerifyStepUp;
        match judge(connection, &admin, kind).await? {
            std::ops::ControlFlow::Break(refused) => Ok(std::ops::ControlFlow::Break(refused)),
            std::ops::ControlFlow::Continue(passed) => {
                record_passed(connection, passed).await?;
                Ok(std::ops::ControlFlow::Continue(()))
            },
        }
    });
    Ok(verified.await?)
}

pub(crate) async fn prove_with_totp(
    database: &database::Pool,
    keys: &Keys<'_, impl seal::Open>,
    token: &crate::admin_sessions::Token,
    proof: Proof,
) -> Result<std::ops::ControlFlow<TotpStopped, FreshWithTotp>, SessionError> {
    prove_inner::<RequiredTotp>(database, keys, token, proof).await
}

pub(crate) struct Rechecked<'fresh> {
    admin: database::queries::admin_users::ActiveAdmin,
    by: RecheckedBy<'fresh>,
    client_address: database::queries::admin_user_auth_attempts::ClientAddress,
}

enum RecheckedBy<'fresh> {
    Password {
        second: crate::admin_totp::Paired<'fresh>,
    },
    Passkey {
        asserted: &'fresh crate::admin_passkeys::Asserted,
        relying_party: &'fresh webauthn::RelyingParty,
    },
}

impl Rechecked<'_> {
    pub(crate) const fn admin(&self) -> &database::queries::admin_users::ActiveAdmin {
        &self.admin
    }
}

async fn fresh_admin_inner<'fresh, P: TotpPolicy>(
    connection: &mut database::WriteConnection<'_>,
    digest: &database::queries::admin_sessions::TokenDigest,
    fresh: &'fresh FreshProof<P::Second>,
) -> Result<std::ops::ControlFlow<P::Stopped, P::RecheckOutput<'fresh>>, database::Error> {
    let admin = match crate::admin_sessions::fresh_session(connection, digest).await? {
        std::ops::ControlFlow::Continue(admin) => admin,
        std::ops::ControlFlow::Break(refused) => {
            return Ok(std::ops::ControlFlow::Break(P::map_refused(refused_by(refused))));
        },
    };
    match &fresh.by {
        By::Password { admin_id, hash, second } => {
            assert_eq!(admin.id(), *admin_id, "a session's token stays its admin's");
            let meanwhile = std::ops::ControlFlow::Break(P::map_refused(Refused::ChangedMeanwhile));
            if admin.password().hash != *hash {
                return Ok(meanwhile);
            }
            let totp =
                database::queries::admin_user_totps::find_on(connection, Some(admin.id())).await?;
            let Ok(output) = P::pair_password(admin, fresh.client_address, second, totp) else {
                return Ok(meanwhile);
            };
            Ok(std::ops::ControlFlow::Continue(output))
        },
        By::Passkey { asserted, relying_party } => {
            let rechecked = Rechecked {
                admin,
                by: RecheckedBy::Passkey { asserted, relying_party },
                client_address: fresh.client_address,
            };
            P::finalize_passkey(connection, rechecked).await
        },
    }
}

pub(crate) async fn fresh_admin<'fresh>(
    connection: &mut database::WriteConnection<'_>,
    digest: &database::queries::admin_sessions::TokenDigest,
    fresh: &'fresh Fresh,
) -> Result<std::ops::ControlFlow<Refused, Rechecked<'fresh>>, database::Error> {
    fresh_admin_inner::<OptionalTotp>(connection, digest, fresh).await
}

pub(crate) async fn fresh_admin_with_totp<'fresh>(
    connection: &mut database::WriteConnection<'_>,
    digest: &database::queries::admin_sessions::TokenDigest,
    fresh: &'fresh FreshWithTotp,
) -> Result<
    std::ops::ControlFlow<TotpStopped, (Rechecked<'fresh>, database::types::AdminTotpId)>,
    database::Error,
> {
    fresh_admin_inner::<RequiredTotp>(connection, digest, fresh).await
}

pub(crate) struct Passed {
    admin_id: database::types::AdminUserId,
    client_address: database::queries::admin_user_auth_attempts::ClientAddress,
    by: PassedBy,
}

enum PassedBy {
    Password(
        database::queries::admin_user_auth_attempts::Attempt<
            database::queries::admin_user_auth_attempts::Passed,
        >,
    ),
    Passkey {
        step_up: database::queries::admin_user_auth_attempts::StepUp,
        used: crate::admin_passkeys::Used,
        challenge: webauthn::Challenge,
    },
}

pub(crate) async fn judge(
    connection: &mut database::WriteConnection<'_>,
    rechecked: &Rechecked<'_>,
    step_up: database::queries::admin_user_auth_attempts::StepUp,
) -> Result<std::ops::ControlFlow<Refused, Passed>, database::Error> {
    let Rechecked { admin, by, client_address } = rechecked;
    let client_address = *client_address;
    match by {
        RecheckedBy::Password { second } => {
            let password = second.password();
            let second = crate::admin_totp::check_second_factor(connection, second).await?;
            let passkeys =
                crate::admin_passkeys::passkeys_of_found(connection, Some(admin.id())).await?;
            let gate = crate::admin_sessions::gate(connection, admin).await?;
            let attempt = database::queries::admin_user_auth_attempts::Attempt::step_up(
                step_up,
                gate,
                password,
                second.asked_with(passkeys),
            );
            let failed = match attempt.judged() {
                Ok(attempt) => {
                    return Ok(std::ops::ControlFlow::Continue(Passed {
                        admin_id: admin.id(),
                        client_address,
                        by: PassedBy::Password(attempt),
                    }));
                },
                Err(failed) => failed,
            };
            database::queries::admin_user_auth_attempts::record(
                connection,
                admin.id(),
                failed,
                client_address,
            )
            .await?;
            Ok(std::ops::ControlFlow::Break(match failed.outcome() {
                database::queries::admin_user_auth_attempts::FreshFailed::LockedOut => {
                    Refused::LockedOut
                },
                database::queries::admin_user_auth_attempts::FreshFailed::WrongPassword
                | database::queries::admin_user_auth_attempts::FreshFailed::WrongSecondFactor
                | database::queries::admin_user_auth_attempts::FreshFailed::MissingSecondFactor => {
                    Refused::WrongCredentials
                },
            }))
        },
        RecheckedBy::Passkey { asserted, relying_party } => {
            let stepping_up = database::queries::admin_passkey_challenges::Ceremony::StepUp;
            let taken = database::queries::admin_passkey_challenges::take(
                connection,
                admin.id(),
                stepping_up,
                &asserted.challenge,
            );
            match taken.await? {
                database::queries::admin_passkey_challenges::Taken::Live => {},
                database::queries::admin_passkey_challenges::Taken::Expired => {
                    return Ok(std::ops::ControlFlow::Break(Refused::ChallengeExpired));
                },
                database::queries::admin_passkey_challenges::Taken::Missing => {
                    return Ok(std::ops::ControlFlow::Break(Refused::NoChallenge));
                },
            }
            let owner = crate::admin_passkeys::Owner::from_admin(admin);
            let checked =
                crate::admin_passkeys::check(connection, relying_party, owner, asserted).await?;
            let admin_id = admin.id();
            let used = match checked {
                crate::admin_passkeys::Checked::Matches(used) => used,
                crate::admin_passkeys::Checked::Wrong(wrong) => {
                    let recording = crate::admin_passkeys::Recording {
                        admin_user_id: admin_id,
                        used_for: database::queries::admin_user_auth_attempts::PasskeyUse::StepUp(
                            step_up,
                        ),
                        challenge: &asserted.challenge,
                        client_address,
                    };
                    crate::admin_passkeys::record_wrong(connection, &recording, wrong).await?;
                    return Ok(std::ops::ControlFlow::Break(Refused::WrongPasskey));
                },
            };
            let challenge = asserted.challenge.clone();
            let by = PassedBy::Passkey { step_up, used, challenge };
            Ok(std::ops::ControlFlow::Continue(Passed { admin_id, client_address, by }))
        },
    }
}

pub(crate) async fn record_passed(
    connection: &mut database::WriteConnection<'_>,
    passed: Passed,
) -> Result<database::types::AdminAuthAttemptId, database::Error> {
    let Passed { admin_id, client_address, by } = passed;
    match by {
        PassedBy::Password(attempt) => {
            let attempt_id = database::queries::admin_user_auth_attempts::record(
                connection,
                admin_id,
                attempt,
                client_address,
            )
            .await?;
            crate::admin_totp::spend(connection, attempt.outcome(), attempt_id).await?;
            Ok(attempt_id)
        },
        PassedBy::Passkey { step_up, used, challenge } => {
            let recording = crate::admin_passkeys::Recording {
                admin_user_id: admin_id,
                used_for: database::queries::admin_user_auth_attempts::PasskeyUse::StepUp(step_up),
                challenge: &challenge,
                client_address,
            };
            crate::admin_passkeys::record_matched(connection, &recording, used).await
        },
    }
}

#[cfg(test)]
pub(crate) mod tests {
    pub(crate) async fn fresh_with(
        database: &database::Pool,
        token: &crate::admin_sessions::Token,
        offered: crate::admin_totp::Offered,
    ) -> crate::admin_step_up::Fresh {
        let digest = token.digest();
        let read = database.write(async move |connection| {
            let open = crate::admin_sessions::authenticated(connection, &digest).await?.unwrap();
            let admin = open.into_admin();
            let totp =
                database::queries::admin_user_totps::find_on(connection, Some(admin.id())).await?;
            Ok((admin, totp))
        });
        let (admin, totp) = read.await.unwrap();
        let factor =
            crate::admin_totp::Factor::blind_indexed(offered, &blind_index::testing::indexes());
        let password = database::queries::admin_user_auth_attempts::PasswordCheck::Matches;
        let second =
            crate::admin_totp::open_for(&seal::testing::cipher(), totp.as_ref(), factor, password)
                .unwrap();
        crate::admin_step_up::Fresh {
            client_address: crate::admin_sessions::tests::client_address(),
            by: crate::admin_step_up::By::Password {
                admin_id: admin.id(),
                hash: admin.into_password().hash,
                second,
            },
        }
    }

    pub(crate) fn relying_party() -> webauthn::RelyingParty {
        webauthn::RelyingParty::new("example.com", "https://admin.example.com").unwrap()
    }
}
