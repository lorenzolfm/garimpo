pub(crate) type Channel =
    tonic::service::interceptor::InterceptedService<tonic::transport::Channel, Session>;

#[derive(Clone)]
pub(crate) struct Session(tonic::metadata::AsciiMetadataValue);

impl tonic::service::Interceptor for Session {
    fn call(
        &mut self,
        mut request: tonic::Request<()>,
    ) -> Result<tonic::Request<()>, tonic::Status> {
        if !request.metadata().contains_key("authorization") {
            request.metadata_mut().insert("authorization", self.0.clone());
        }
        Ok(request)
    }
}

pub(crate) async fn signed_in(
    test_database: &database::testing::TestDatabase,
    channel: tonic::transport::Channel,
) -> Channel {
    let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
    let options = database_runtime::PoolOptions::new("test-admin", std::num::NonZeroU16::MIN, wait);
    let (database, _close) = database_runtime::Database::build_with_budgeting(
        test_database.database_url(),
        options,
        database::Budgeting::WhenScoped,
    );
    let pool = database.pool();
    let hasher = password::Hasher::new(std::num::NonZeroU8::MIN);
    let email = features::admins::Email::try_from("control@example.org".to_owned()).unwrap();
    let features::admins::PrepareOutcome::Prepared(prepared) = features::admins::prepare(
        &pool,
        &hasher,
        &seal::testing::cipher(),
        &blind_index::testing::indexes(),
        &email,
    )
    .await
    .unwrap() else {
        panic!("expected a new control admin");
    };
    let host = database::queries::admin_users::Host::try_from("control-test".to_owned()).unwrap();
    let features::admins::CreateOutcome::Created(created) =
        features::admins::create(&pool, prepared, &host).await.unwrap()
    else {
        panic!("expected a control admin");
    };
    let login = features::admin_login::Login::None { admin: created.public_id };
    let features::admin_login::OpenOutcome::Opened(token) =
        features::admin_login::open_session(&pool, login).await.unwrap()
    else {
        panic!("expected a control session");
    };
    let mut header: tonic::metadata::AsciiMetadataValue =
        format!("Bearer {}", token.to_text().as_str()).parse().unwrap();
    header.set_sensitive(true);
    Channel::new(channel, Session(header))
}
