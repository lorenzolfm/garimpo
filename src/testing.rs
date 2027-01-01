use tower::ServiceExt as _;

const WAIT_MAX: std::time::Duration = std::time::Duration::from_secs(10);

pub(crate) const STREAMS_MAX: std::num::NonZeroUsize = std::num::NonZeroUsize::new(4).unwrap();

pub(crate) const IDLE_MAX: std::time::Duration = std::time::Duration::from_secs(2);

pub(crate) const RELYING_PARTY_ID: &str = "example.com";

pub(crate) const ORIGIN: &str = "https://admin.example.com";

pub(crate) const COMMIT: &str = "89abcdef0123456789abcdef0123456789abcdef";

pub(crate) fn relying_party() -> webauthn::RelyingParty {
    webauthn::RelyingParty::new(RELYING_PARTY_ID, ORIGIN).unwrap()
}

pub(crate) struct Base<'a> {
    pub(crate) sql: &'a str,
    pub(crate) connections_max: std::num::NonZeroU16,
    pub(crate) idle_max: std::time::Duration,
}

const DEFAULTS: Base<'static> =
    Base { sql: "", connections_max: std::num::NonZeroU16::MIN, idle_max: IDLE_MAX };

pub(crate) struct Served {
    signed_in: tokio::sync::OnceCell<crate::test_admin::Channel>,
    pub(crate) test_database: database::testing::TestDatabase,
    pub(crate) grpc_url: String,
    pub(crate) admin_url: String,
    pub(crate) rest_address: std::net::SocketAddr,
    pub(crate) drain: stop::Drain,
    pub(crate) tasks: stop::Tasks,
    router: axum::Router,
    admin: handlers::grpc::admin::AdminState<garimpo::cron::Schedule>,
    draining: stop::Draining,
}

pub(crate) async fn signed_in(
    cached: &tokio::sync::OnceCell<crate::test_admin::Channel>,
    test_database: &database::testing::TestDatabase,
    grpc_url: &str,
) -> crate::test_admin::Channel {
    cached
        .get_or_init(|| async {
            let channel = tonic::transport::Endpoint::from_shared(grpc_url.to_owned())
                .unwrap()
                .connect()
                .await
                .unwrap();
            crate::test_admin::signed_in(test_database, channel).await
        })
        .await
        .clone()
}

impl Served {
    pub(crate) async fn signed_in(&self) -> crate::test_admin::Channel {
        crate::testing::signed_in(&self.signed_in, &self.test_database, &self.grpc_url).await
    }

    pub(crate) async fn start() -> Result<Self, Box<dyn std::error::Error>> {
        Self::start_behind(features::forwarded::TrustedProxies::none()).await
    }

    pub(crate) async fn start_behind(
        trusted_proxies: features::forwarded::TrustedProxies,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        Self::start_with(DEFAULTS, trusted_proxies, "1".parse()?).await
    }

    pub(crate) async fn start_held(
        error_floor: handlers::grpc::admin::floor::ErrorFloor,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let trusted_proxies = features::forwarded::TrustedProxies::none();
        Self::start_with(DEFAULTS, trusted_proxies, error_floor).await
    }

    pub(crate) async fn start_on(base: Base<'_>) -> Result<Self, Box<dyn std::error::Error>> {
        let trusted_proxies = features::forwarded::TrustedProxies::none();
        Self::start_with(base, trusted_proxies, "1".parse()?).await
    }

    async fn start_with(
        base: Base<'_>,
        trusted_proxies: features::forwarded::TrustedProxies,
        error_floor: handlers::grpc::admin::floor::ErrorFloor,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let test_database = database::testing::test_database().await;
        look(&test_database).await?.batch_execute(base.sql).await?;
        let wait = database::WaitTimeout::new(WAIT_MAX).ok_or("a wait of zero")?;
        let (database, _close_pool) = database_runtime::Database::build(
            test_database.database_url(),
            database_runtime::PoolOptions::new("test", base.connections_max, wait),
        );
        let pool = database.pool();
        let (sessions, _close_sessions) =
            database_runtime::Sessions::new(test_database.database_url());
        let cipher = std::sync::Arc::new(seal::testing::cipher());
        let mut watches = garimpo::watch::Builder::bounded(STREAMS_MAX, base.idle_max);
        let run_watch = watches.hub::<features::ci_watch::RunWatch>();
        let job_logs_watch = watches.hub::<features::ci_watch::JobLogsWatch>();
        let watches = watches.build();
        let (job_logs, log_waker) = features::job_logs::new();
        let indexes = std::sync::Arc::new(blind_index::testing::indexes());
        let schedule = std::sync::Arc::new(garimpo::cron::Schedule::new(garimpo::crons::CRONS)?);
        let admin = handlers::grpc::admin::AdminState {
            database: pool.clone(),
            cipher: std::sync::Arc::clone(&cipher),
            indexes: std::sync::Arc::clone(&indexes),
            hasher: std::sync::Arc::new(password::Hasher::new(std::num::NonZeroU8::MIN)),
            error_floor,
            trusted_proxies: std::sync::Arc::new(trusted_proxies),
            relying_party: std::sync::Arc::new(crate::testing::relying_party()),
            login: features::admin_login::Login::Required,
            schedule,
            commit: COMMIT.parse()?,
        };
        let state = handlers::state::AppState {
            database: pool.clone(),
            cipher,
            indexes,
            commit: COMMIT.parse()?,
            run_watch,
            job_logs_watch,
            job_logs,
            clone_token_minter: None,
            accessible_repo_lister: None,
            repo_file_fetcher: None,
            issue_opener: None,
            cache_url: None,
            nar_writer: None,
            nar_reader: None,
            cache_upload_limiter: std::sync::Arc::new(features::nix_cache::RunUploadLimiter::new()),
            cache_machine_max_bytes: features::nix_cache_machines::MACHINE_BYTES_MAX_DEFAULT,
            notification_sender: None,
            webhook_trusted_senders: std::sync::Arc::new(
                features::github::TrustedSenders::default_owner(),
            ),
        };

        let listeners = crate::serve::DrainedListeners {
            grpc: tokio::net::TcpListener::bind("127.0.0.1:0").await?,
            admin_grpc: tokio::net::TcpListener::bind("127.0.0.1:0").await?,
            rest: tokio::net::TcpListener::bind("127.0.0.1:0").await?,
        };
        let grpc_url = format!("http://{}", listeners.grpc.local_addr()?);
        let admin_url = format!("http://{}", listeners.admin_grpc.local_addr()?);
        let rest_address = listeners.rest.local_addr()?;
        let mut tasks = stop::Tasks::new();
        tasks.spawn("watch", |stop| garimpo::watch::run(watches, database, sessions, stop));
        tasks.spawn("log waker", |stop| log_waker.run(pool, stop));
        let (draining, drain) =
            crate::serve::spawn_drained(&mut tasks, listeners, state.clone(), admin.clone());
        let router = handlers::rest::router(state, draining.clone());
        Ok(Self {
            signed_in: tokio::sync::OnceCell::new(),
            test_database,
            grpc_url,
            admin_url,
            rest_address,
            drain,
            tasks,
            router,
            admin,
            draining,
        })
    }

    pub(crate) async fn without_login(
        &self,
        admin: database::types::Uuidv7,
    ) -> Result<String, std::io::Error> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let login = features::admin_login::Login::None { admin };
        let state = handlers::grpc::admin::AdminState { login, ..self.admin.clone() };
        let draining = self.draining.clone();
        tokio::spawn(crate::serve::admin_grpc(listener, state, draining, std::future::pending()));
        Ok(format!("http://{address}"))
    }

    pub(crate) async fn rest(
        &self,
        request: axum::http::Request<axum::body::Body>,
    ) -> axum::response::Response {
        let response = self.router.clone().oneshot(request).await;
        match response {
            Ok(response) => response,
            Err(infallible) => match infallible {},
        }
    }

    pub(crate) async fn look(&self) -> Result<tokio_postgres::Client, tokio_postgres::Error> {
        look(&self.test_database).await
    }
}

async fn look(
    test_database: &database::testing::TestDatabase,
) -> Result<tokio_postgres::Client, tokio_postgres::Error> {
    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    client.batch_execute("SET default_transaction_isolation = 'read committed'").await?;
    Ok(client)
}

pub(crate) fn hmac_sha256_hex(secret: &str, body: &[u8]) -> String {
    use hmac::Mac as _;
    let mut mac =
        <hmac::Hmac<sha2::Sha256> as hmac::KeyInit>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body);
    let digest = mac.finalize().into_bytes();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        write!(&mut hex, "{byte:02x}").unwrap();
    }
    hex
}
