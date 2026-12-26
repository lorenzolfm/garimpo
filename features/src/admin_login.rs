#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Login {
    Required,
    None { admin: database::types::Uuidv7 },
}

#[must_use]
pub enum OpenOutcome {
    Opened(crate::admin_sessions::Token),
    LoginRequired,
    NoActiveAdmin,
}

pub async fn open_session(
    database: &database::Pool,
    login: Login,
) -> Result<OpenOutcome, crate::admin_sessions::Error> {
    let public_id = match login {
        Login::Required => return Ok(OpenOutcome::LoginRequired),
        Login::None { admin } => admin,
    };
    let token = crate::admin_sessions::Token::generate()
        .map_err(crate::admin_sessions::Error::NoRandomness)?;
    let digest = token.digest();
    let opened = database.write(async move |connection| {
        let found = database::queries::admin_users::find_by_public_id(connection, public_id);
        let Some(admin) = found.await?.and_then(database::queries::admin_users::Admin::active)
        else {
            return Ok(false);
        };
        let replaced = database::queries::admin_sessions::End::Replaced;
        database::queries::admin_sessions::end_of(connection, admin.id(), replaced).await?;
        database::queries::admin_sessions::create_without_login(connection, admin.id(), &digest)
            .await?;
        Ok(true)
    });
    Ok(if opened.await? { OpenOutcome::Opened(token) } else { OpenOutcome::NoActiveAdmin })
}

pub async fn end_sessions(database: &database::Pool) -> Result<u32, database::Error> {
    let ended = database.write(async move |connection| {
        let end = database::queries::admin_sessions::End::SignedOut;
        let mut ended = 0;
        while database::queries::admin_sessions::end_one_without_login(connection, end).await? {
            ended += 1;
        }
        Ok(ended)
    });
    ended.await
}

#[cfg(test)]
mod tests {
    async fn opened(setup: &crate::admin_sessions::tests::Setup) -> crate::admin_sessions::Token {
        opened_as(setup, named(setup).await).await
    }

    async fn opened_as(
        setup: &crate::admin_sessions::tests::Setup,
        admin: database::types::Uuidv7,
    ) -> crate::admin_sessions::Token {
        let login = crate::admin_login::Login::None { admin };
        match crate::admin_login::open_session(&setup.database, login).await.unwrap() {
            crate::admin_login::OpenOutcome::Opened(token) => token,
            crate::admin_login::OpenOutcome::LoginRequired
            | crate::admin_login::OpenOutcome::NoActiveAdmin => panic!("no session"),
        }
    }

    async fn named(setup: &crate::admin_sessions::tests::Setup) -> database::types::Uuidv7 {
        let row = setup.client.query_one("SELECT public_id::text FROM admin_users", &[]);
        row.await.unwrap().get::<_, String>(0).parse().unwrap()
    }

    async fn ends(setup: &crate::admin_sessions::tests::Setup) -> Vec<Option<String>> {
        let ends = "SELECT ended_by::text FROM admin_sessions ORDER BY id";
        let rows = setup.client.query(ends, &[]).await.unwrap();
        rows.iter().map(|row| row.get(0)).collect()
    }

    #[tokio::test]
    async fn an_issued_password_holds_back_a_sign_in_and_not_a_session_without_a_login() {
        let setup = crate::admin_sessions::tests::setup().await;
        let signed_in = setup.signed_in(setup.password.expose()).await;
        assert!(matches!(
            setup.authenticated(&signed_in.token).await,
            crate::admin_sessions::AuthenticateOutcome::MustChangePassword
        ));

        let token = opened(&setup).await;

        let crate::admin_sessions::AuthenticateOutcome::Full(session) =
            setup.authenticated(&token).await
        else {
            panic!("the session acts as its admin");
        };
        assert_eq!(session.public_id(), named(&setup).await);
        assert!(!setup.has_session(&signed_in.token).await, "an admin has one session");
        let listed = crate::admin_passkeys::list(&setup.database, &token).await.unwrap();
        assert_eq!(listed, crate::admin_passkeys::ListOutcome::Listed(Vec::new()));
    }

    #[tokio::test]
    async fn ending_the_sessions_without_a_login_leaves_a_sign_in_open() {
        let setup = crate::admin_sessions::tests::setup().await;
        let token = opened(&setup).await;

        let ended = crate::admin_login::end_sessions(&setup.database).await.unwrap();

        assert_eq!(ended, 1);
        assert!(!setup.has_session(&token).await);
        let signed_in = setup.signed_in(setup.password.expose()).await;
        assert_eq!(crate::admin_login::end_sessions(&setup.database).await.unwrap(), 0);
        assert!(setup.has_session(&signed_in.token).await);
        assert_eq!(ends(&setup).await, [Some("signed_out".to_owned()), None]);
    }

    #[tokio::test]
    async fn two_open_sessions_without_a_login_are_both_ended() {
        let setup = crate::admin_sessions::tests::setup().await;
        let first = opened(&setup).await;
        let other = crate::admin_permissions::tests::issued(&setup, "other@example.com").await;
        let second = opened_as(&setup, other.public_id).await;
        assert!(setup.has_session(&first).await);
        assert!(setup.has_session(&second).await);

        let ended = crate::admin_login::end_sessions(&setup.database).await.unwrap();

        assert_eq!(ended, 2);
        assert!(!setup.has_session(&first).await);
        assert!(!setup.has_session(&second).await);
        assert_eq!(setup.sessions().await, ["signed_out", "replaced", "signed_out"]);
    }

    #[tokio::test]
    async fn a_session_without_a_login_that_timed_out_ends_as_one_that_did() {
        let setup = crate::admin_sessions::tests::setup().await;
        opened(&setup).await;
        setup.pass(database::queries::admin_sessions::IDLE_MAX);

        let ended = crate::admin_login::end_sessions(&setup.database).await.unwrap();

        assert_eq!(ended, 1);
        assert_eq!(ends(&setup).await, [Some("idle".to_owned())]);
    }
}
