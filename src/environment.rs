use std::io::Read as _;
use zeroize::Zeroize as _;
const SIGNAL_HEADERS: [&str; 3] = [
    "OTEL_EXPORTER_OTLP_TRACES_HEADERS",
    "OTEL_EXPORTER_OTLP_LOGS_HEADERS",
    "OTEL_EXPORTER_OTLP_METRICS_HEADERS",
];

const TRACKED: &str = include_str!("../.env");

const FILE_BYTES_MAX: u16 = u16::MAX;

pub(crate) struct WebhookSettings {
    pub(crate) socket: std::net::SocketAddr,
    pub(crate) secret: Secret<features::github::WebhookSecret>,
    pub(crate) trusted_senders: features::github::TrustedSenders,
}

pub(crate) struct GithubAppSettings {
    pub(crate) app_id: database::types::PositiveBigint,
    pub(crate) private_key: Secret<garimpo::github::AppPrivateKey>,
    pub(crate) api_base_url: garimpo::github::ApiBaseUrl,
    pub(crate) ca_cert_file: Option<std::path::PathBuf>,
}

pub(crate) struct CacheSettings {
    pub(crate) url: Option<String>,
    pub(crate) retention: garimpo::cache::retention::Policy,
    pub(crate) signing_key_file: Option<std::path::PathBuf>,
    pub(crate) socket: Option<std::net::SocketAddr>,
    pub(crate) dir: std::path::PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConsoleProbe {
    Skip,
    Verify,
}

pub(crate) struct Settings {
    pub(crate) grpc_socket: std::net::SocketAddr,
    pub(crate) rest_socket: std::net::SocketAddr,
    pub(crate) mcp_runs_per_hour: std::num::NonZeroU16,
    pub(crate) mcp_socket: std::net::SocketAddr,
    pub(crate) admin_grpc_socket: std::net::SocketAddr,
    pub(crate) cache: Option<CacheSettings>,
    pub(crate) webhook: Option<WebhookSettings>,
    pub(crate) grafana_webhook_secret: Option<Secret<features::github::WebhookSecret>>,
    pub(crate) github_app: Option<GithubAppSettings>,
    pub(crate) projects_file: Option<std::path::PathBuf>,
    pub(crate) integrations_dir: Option<std::path::PathBuf>,
    pub(crate) sentinel: Option<Box<SentinelSettings>>,
    pub(crate) admin_hasher_slots: std::num::NonZeroU8,
    pub(crate) admin_error_floor: handlers::grpc::admin::floor::ErrorFloor,
    pub(crate) trusted_proxies: features::forwarded::TrustedProxies,
    pub(crate) relying_party: webauthn::RelyingParty,
    pub(crate) console_url: sentinel::config::ConsoleUrl,
    pub(crate) console_probe: ConsoleProbe,
    pub(crate) login: features::admin_login::Login,
    pub(crate) database_url: Secret<database_runtime::Url>,
    pub(crate) cipher: seal::Cipher,
    pub(crate) indexes: blind_index::Indexes,
    #[cfg(feature = "testing")]
    pub(crate) fast_enrolments: bool,
    pub(crate) drain_window: crate::shutdown::DrainWindow,
    pub(crate) migrate_wait: crate::migrate::MigrateWait,
    pub(crate) commit: features::admin_logs::RunningCommit,
    pub(crate) telemetry: telemetry::Settings,
    pub(crate) ca_cert_file: Option<std::path::PathBuf>,
}

impl Settings {
    pub(crate) fn read() -> Result<Self, String> {
        let base = read_entries(SettingsFile::Base)?;
        let over = read_entries(SettingsFile::Override)?;
        let files = layer(base, over)?;

        #[expect(clippy::disallowed_methods, reason = "this is the one reader of the environment")]
        let process = |key: &str| std::env::var(key);
        Self::from_sources(Sources { files, process })
    }

    fn from_sources<P: Process>(mut sources: Sources<P>) -> Result<Self, String> {
        let grpc_socket = sources.parse("GRPC_SOCKET")?;
        let rest_socket = sources.parse("REST_SOCKET")?;
        let mcp_socket = sources.parse("MCP_SOCKET")?;
        let admin_grpc_socket = sources.parse("ADMIN_GRPC_SOCKET")?;
        let admin_hasher_slots = sources.parse("ADMIN_HASHER_SLOTS")?;
        let admin_error_floor = sources.parse("ADMIN_ERROR_FLOOR_MILLIS")?;
        let trusted_proxies = sources.parse("TRUSTED_PROXIES")?;
        let relying_party = sources.relying_party()?;
        let (console_url, console_url_is_explicit) =
            match sources.maybe_parse::<sentinel::config::ConsoleUrl>("GARIMPO_CONSOLE_URL")? {
                Some(url) => (url, true),
                None => (
                    relying_party.origin().parse().map_err(|error| {
                        format!("WEBAUTHN_ORIGIN={}: {error}", relying_party.origin())
                    })?,
                    false,
                ),
            };
        drop(console_url.as_str().parse::<garimpo::github::DetailsBaseUrl>().map_err(|error| {
            let name =
                if console_url_is_explicit { "GARIMPO_CONSOLE_URL" } else { "WEBAUTHN_ORIGIN" };
            format!("{name}={console_url}: {error}")
        })?);
        let console_probe = match sources.maybe_take("GARIMPO_SKIP_CONSOLE_PROBE")? {
            None if console_url_is_explicit => ConsoleProbe::Verify,
            None => ConsoleProbe::Skip,
            Some(raw) => match raw.as_str() {
                "1" | "true" => ConsoleProbe::Skip,
                "0" | "false" => ConsoleProbe::Verify,
                other => {
                    return Err(format!(
                        "GARIMPO_SKIP_CONSOLE_PROBE={other}: expected 1, 0, true, or false"
                    ));
                },
            },
        };
        let login = sources.login()?;
        let webhook = sources.webhook()?;
        let cache = sources.cache()?;
        let ca_cert_file = sources.ca_cert_file()?;
        let github_app = sources.github_app(ca_cert_file.clone())?;
        let projects_file = sources.maybe_path("PROJECTS_FILE")?;
        let integrations_dir = sources.maybe_path("INTEGRATIONS_DIR")?;
        let sentinel = sources.sentinel(ca_cert_file.clone())?;
        let grafana_webhook_secret = sources.maybe_secret("GRAFANA_WEBHOOK_SECRET")?;
        if grafana_webhook_secret.is_some() && sentinel.is_none() {
            return Err("GRAFANA_WEBHOOK_SECRET requires SENTINEL_CONFIG".to_owned());
        }
        let settings = Self {
            #[cfg(feature = "testing")]
            fast_enrolments: sources.maybe_parse("GARIMPO_TEST_FAST_ENROLMENTS")?.unwrap_or(false),
            grafana_webhook_secret,
            grpc_socket,
            rest_socket,
            mcp_socket,
            mcp_runs_per_hour: sources
                .maybe_parse("MCP_RUNS_PER_HOUR")?
                .unwrap_or(features::mcp::RUNS_PER_HOUR_DEFAULT),
            admin_grpc_socket,
            cache,
            webhook,
            github_app,
            projects_file,
            integrations_dir,
            sentinel,
            admin_hasher_slots,
            admin_error_floor,
            trusted_proxies,
            relying_party,
            console_url,
            console_probe,
            login,
            database_url: sources.secret("DATABASE_URL")?,
            cipher: seal::Cipher::new(seal::Keys {
                sensitive: sources.key(key_setting(seal::KeyId::Sensitive))?.into_exposed(),
                regular: sources.key(key_setting(seal::KeyId::Regular))?.into_exposed(),
                totp: sources.key(key_setting(seal::KeyId::Totp))?.into_exposed(),
                admin_log: sources.key(key_setting(seal::KeyId::AdminLog))?.into_exposed(),
            })
            .map_err(|error @ seal::SameKeys(first, second)| {
                format!("{}, {}: {error}", key_setting(first), key_setting(second))
            })?,
            indexes: blind_index::Indexes::new(sources.key("BLIND_INDEX_KEY")?.expose()),
            drain_window: sources.parse("DRAIN_SECONDS")?,
            migrate_wait: sources.parse("MIGRATE_WAIT_SECONDS")?,
            commit: sources.parse("GARIMPO_COMMIT")?,
            telemetry: telemetry::Settings {
                service_name: env!("CARGO_PKG_NAME").to_owned(),
                service_version: sources.take("SERVICE_VERSION")?.as_str().to_owned(),
                stdout: sources.parse("RUST_LOG")?,
                log_format: sources.maybe_parse("LOG_FORMAT")?.unwrap_or_default(),
                protocol: sources.optional("OTEL_EXPORTER_OTLP_PROTOCOL")?.unwrap_or_default(),
                endpoints: telemetry::Endpoints::new(
                    sources.optional_endpoint("OTEL_EXPORTER_OTLP_ENDPOINT")?.as_ref(),
                    sources.optional_endpoint("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT")?,
                    sources.logs()?,
                    sources.optional_endpoint("OTEL_EXPORTER_OTLP_METRICS_ENDPOINT")?,
                ),
                headers: sources
                    .optional_secret("OTEL_EXPORTER_OTLP_HEADERS")?
                    .map_or_else(telemetry::Headers::default, Secret::into_exposed),
                resource: sources.optional("OTEL_RESOURCE_ATTRIBUTES")?.unwrap_or_default(),
            },
            ca_cert_file,
        };
        for key in SIGNAL_HEADERS {
            if sources.optional_text(key)?.is_some() {
                return Err(format!(
                    "{key}: every signal's headers are OTEL_EXPORTER_OTLP_HEADERS"
                ));
            }
        }
        sources.finish()?;
        Ok(settings)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SentinelMcpSettings {
    pub(crate) url: garimpo::github::ApiBaseUrl,
    pub(crate) token_file: std::path::PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SentinelModelSettings {
    pub(crate) provider: garimpo::sentinel::model::Provider,
    pub(crate) api_url: garimpo::github::ApiBaseUrl,
    pub(crate) api_key_file: std::path::PathBuf,
    pub(crate) model: garimpo::sentinel::model::ModelName,
    pub(crate) state_file: Option<std::path::PathBuf>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SentinelSettings {
    pub(crate) config: std::path::PathBuf,
    pub(crate) grafana_url: garimpo::github::ApiBaseUrl,
    pub(crate) grafana_token_file: std::path::PathBuf,
    pub(crate) github_token_file: std::path::PathBuf,
    pub(crate) github_login: Option<String>,
    pub(crate) github_api: garimpo::github::ApiBaseUrl,
    pub(crate) mcp: Option<SentinelMcpSettings>,
    pub(crate) model: Option<SentinelModelSettings>,
    pub(crate) ca_cert_file: Option<std::path::PathBuf>,
}

impl SentinelSettings {
    pub(crate) fn database_url() -> Result<Secret<database_runtime::Url>, String> {
        #[expect(clippy::disallowed_methods, reason = "this is the one reader of the environment")]
        let process = |key: &str| std::env::var(key);
        Sources { files: std::collections::BTreeMap::new(), process }.secret("DATABASE_URL")
    }

    pub(crate) fn read() -> Result<Self, String> {
        #[expect(clippy::disallowed_methods, reason = "this is the one reader of the environment")]
        let process = |key: &str| std::env::var(key);
        Self::from_process(process)
    }

    fn from_process<P: Process>(process: P) -> Result<Self, String> {
        let read = |key: &str| -> Result<Option<String>, String> {
            match process(key) {
                Ok(value) if value.trim().is_empty() => Ok(None),
                Ok(value) => Ok(Some(value.trim().to_owned())),
                Err(std::env::VarError::NotPresent) => Ok(None),
                Err(std::env::VarError::NotUnicode(_)) => Err(format!("{key}: not UTF-8")),
            }
        };
        let required = |key: &str| read(key)?.ok_or_else(|| format!("{key}: not set"));
        let config = std::path::PathBuf::from(required("SENTINEL_CONFIG")?);
        let grafana_url_raw = required("GRAFANA_URL")?;
        let grafana_url = garimpo::sentinel::http::parse_endpoint(&grafana_url_raw)
            .map_err(|error| format!("GRAFANA_URL: {error}"))?;
        let grafana_token_file = std::path::PathBuf::from(required("GRAFANA_TOKEN_FILE")?);
        let github_token_file = std::path::PathBuf::from(required("GITHUB_TOKEN_FILE")?);
        let github_login = match read("SENTINEL_GITHUB_LOGIN")? {
            Some(login) => {
                if login.len() > 64
                    || login
                        .chars()
                        .any(|character| character.is_whitespace() || character.is_control())
                {
                    return Err(
                        "SENTINEL_GITHUB_LOGIN: must be 1..=64 visible characters".to_owned()
                    );
                }
                Some(login)
            },
            None => None,
        };
        let github_api = match read("SENTINEL_GITHUB_API")? {
            Some(raw) => garimpo::sentinel::http::parse_endpoint(&raw)
                .map_err(|error| format!("SENTINEL_GITHUB_API: {error}"))?,
            None => garimpo::github::ApiBaseUrl::default_github(),
        };
        let mcp_url = read("GARIMPO_MCP_URL")?;
        let mcp_token_file = read("GARIMPO_MCP_TOKEN_FILE")?;
        let mcp = match (mcp_url, mcp_token_file) {
            (None, None) => None,
            (Some(_), None) => {
                return Err(
                    "GARIMPO_MCP_TOKEN_FILE: required when GARIMPO_MCP_URL is set".to_owned()
                );
            },
            (None, Some(_)) => {
                return Err(
                    "GARIMPO_MCP_URL: required when GARIMPO_MCP_TOKEN_FILE is set".to_owned()
                );
            },
            (Some(raw_url), Some(token_file)) => {
                let normalized = raw_url.trim_end_matches('/');
                let base = normalized.strip_suffix("/mcp").unwrap_or(normalized);
                let url = garimpo::sentinel::http::parse_endpoint(base)
                    .map_err(|error| format!("GARIMPO_MCP_URL: {error}"))?;
                Some(SentinelMcpSettings { url, token_file: std::path::PathBuf::from(token_file) })
            },
        };
        let model_api_key_file = read("MODEL_API_KEY_FILE")?;
        let model_name_raw = read("MODEL_NAME")?;
        let model_provider_raw = read("MODEL_PROVIDER")?;
        let model_api_url_raw = read("MODEL_API_URL")?;
        let model_state_file = read("SENTINEL_MODEL_STATE_FILE")?.map(std::path::PathBuf::from);
        let model = match model_api_key_file {
            None => {
                if model_name_raw.is_some() {
                    return Err("MODEL_NAME: set, and MODEL_API_KEY_FILE is not set".to_owned());
                }
                if model_provider_raw.is_some() {
                    return Err("MODEL_PROVIDER: set, and MODEL_API_KEY_FILE is not set".to_owned());
                }
                if model_api_url_raw.is_some() {
                    return Err("MODEL_API_URL: set, and MODEL_API_KEY_FILE is not set".to_owned());
                }
                None
            },
            Some(api_key_file) => {
                let raw_name = model_name_raw.ok_or_else(|| {
                    "MODEL_NAME: required when MODEL_API_KEY_FILE is set".to_owned()
                })?;
                let model = garimpo::sentinel::model::ModelName::parse(&raw_name)
                    .map_err(|error| format!("MODEL_NAME: {error}"))?;
                let provider = match model_provider_raw {
                    Some(raw) => garimpo::sentinel::model::Provider::parse(&raw)
                        .map_err(|error| format!("MODEL_PROVIDER: {error}"))?,
                    None => garimpo::sentinel::model::Provider::Anthropic,
                };
                let api_url = match model_api_url_raw {
                    Some(raw) => garimpo::sentinel::http::parse_endpoint(&raw)
                        .map_err(|error| format!("MODEL_API_URL: {error}"))?,
                    None => provider.default_api_url(),
                };
                Some(SentinelModelSettings {
                    provider,
                    api_url,
                    api_key_file: std::path::PathBuf::from(api_key_file),
                    model,
                    state_file: model_state_file,
                })
            },
        };
        Ok(Self {
            config,
            grafana_url,
            grafana_token_file,
            github_token_file,
            github_login,
            github_api,
            mcp,
            model,
            ca_cert_file: read("SSL_CERT_FILE")?.map(std::path::PathBuf::from),
        })
    }
}

pub(crate) const fn key_setting(id: seal::KeyId) -> &'static str {
    match id {
        seal::KeyId::Sensitive => "CIPHER_KEY_SENSITIVE",
        seal::KeyId::Regular => "CIPHER_KEY_REGULAR",
        seal::KeyId::Totp => "CIPHER_KEY_TOTP",
        seal::KeyId::AdminLog => "CIPHER_KEY_ADMIN_LOG",
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum SettingsFile {
    Base,
    Override,
}

impl SettingsFile {
    const fn path(self) -> &'static str {
        match self {
            Self::Base => ".env",
            Self::Override => ".env.override",
        }
    }
}

impl std::fmt::Display for SettingsFile {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.path())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    File(SettingsFile),
    Process,
}

#[cfg_attr(test, derive(Debug, PartialEq))]
struct Entry {
    value: zeroize::Zeroizing<String>,
    file: SettingsFile,
}

trait Public: std::str::FromStr<Err: std::fmt::Display> {}

#[cfg(feature = "testing")]
impl Public for bool {}
impl Public for u64 {}
impl Public for std::net::SocketAddr {}
impl Public for std::num::NonZeroU8 {}
impl Public for std::num::NonZeroU64 {}
impl Public for std::num::NonZeroU16 {}
impl Public for features::forwarded::TrustedProxies {}
impl Public for features::admin_logs::RunningCommit {}
impl Public for telemetry::Filter {}
impl Public for telemetry::LogFormat {}
impl Public for telemetry::Protocol {}
impl Public for telemetry::ResourceAttributes {}
impl Public for telemetry::LogsExporter {}
impl Public for crate::shutdown::DrainWindow {}
impl Public for crate::migrate::MigrateWait {}
impl Public for handlers::grpc::admin::floor::ErrorFloor {}
impl Public for features::github::TrustedSenders {}
impl Public for database::types::Uuidv7 {}
impl Public for LoginMode {}
impl Public for garimpo::github::ApiBaseUrl {}
impl Public for sentinel::config::ConsoleUrl {}

#[derive(Clone, Copy)]
enum LoginMode {
    Required,
    None,
}

impl std::str::FromStr for LoginMode {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "required" => Ok(Self::Required),
            "none" => Ok(Self::None),
            _ => Err("expected required or none"),
        }
    }
}

pub(crate) struct Secret<T>(T);

impl<T: zeroize::ZeroizeOnDrop> zeroize::ZeroizeOnDrop for Secret<T> {}

const _: fn(&Settings, &Entry, &WebhookSettings, &GithubAppSettings) =
    |settings, entry, webhook, github_app| {
        let Settings {
            grpc_socket: _,
            rest_socket: _,
            mcp_socket: _,
            mcp_runs_per_hour: _,
            admin_grpc_socket: _,
            cache: _,
            webhook: _,
            grafana_webhook_secret,
            github_app: _,
            projects_file: _,
            integrations_dir: _,
            sentinel: _,
            admin_hasher_slots: _,
            admin_error_floor: _,
            trusted_proxies: _,
            relying_party: _,
            console_url: _,
            console_probe: _,
            login: _,
            database_url,
            cipher,
            indexes,
            #[cfg(feature = "testing")]
                fast_enrolments: _,
            drain_window: _,
            migrate_wait: _,
            commit: _,
            telemetry:
                telemetry::Settings {
                    service_name: _,
                    service_version: _,
                    stdout: _,
                    log_format: _,
                    protocol: _,
                    endpoints: _,
                    headers: _,
                    resource: _,
                },
            ca_cert_file: _,
        } = settings;
        let WebhookSettings { socket: _, secret: webhook_secret, trusted_senders: _ } = webhook;
        let GithubAppSettings { app_id: _, private_key: _, api_base_url: _, ca_cert_file: _ } =
            github_app;
        let Entry { value, file: _ } = entry;
        wipes(database_url);
        wipes(cipher);
        wipes(indexes);
        wipes(value);
        if let Some(secret) = grafana_webhook_secret {
            wipes(secret);
        }
        wipes(webhook_secret);
    };

const fn wipes<T: zeroize::ZeroizeOnDrop>(_: &T) {}

impl<T> Secret<T> {
    pub(crate) const fn expose(&self) -> &T {
        &self.0
    }

    pub(crate) fn into_exposed(self) -> T {
        self.0
    }
}

impl<T> std::fmt::Debug for Secret<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Secret(..)")
    }
}

trait Process: Fn(&str) -> Result<String, std::env::VarError> {}

impl<P: Fn(&str) -> Result<String, std::env::VarError>> Process for P {}

struct Sources<P> {
    files: std::collections::BTreeMap<String, Entry>,
    process: P,
}

impl<P: Process> Sources<P> {
    fn parse<T: Public>(&mut self, key: &str) -> Result<T, String> {
        let value = self.take(key)?;
        value.parse().map_err(|error| format!("{key}={}: {error}", value.as_str()))
    }

    fn key<T: std::str::FromStr<Err: std::fmt::Display>>(
        &mut self,
        key: &str,
    ) -> Result<Secret<T>, String> {
        let (value, source) = self.take_from(key)?;
        if source == Source::Process && parse(SettingsFile::Base, TRACKED)?.get(key) == Some(&value)
        {
            return Err(format!(
                "{key}: the public key that {} tracks, where a deployment sets its own",
                SettingsFile::Base
            ));
        }
        value.parse().map(Secret).map_err(|error| format!("{key}: {error}"))
    }

    fn secret<T: std::str::FromStr<Err: std::fmt::Display>>(
        &mut self,
        key: &str,
    ) -> Result<Secret<T>, String> {
        let value = self.take(key)?;
        value.parse().map(Secret).map_err(|error| format!("{key}: {error}"))
    }

    fn optional<T: Public>(&mut self, key: &str) -> Result<Option<T>, String> {
        let Some(value) = self.optional_text(key)? else {
            return Ok(None);
        };
        value.parse().map(Some).map_err(|error| format!("{key}={}: {error}", value.as_str()))
    }

    fn optional_secret<T: std::str::FromStr<Err: std::fmt::Display>>(
        &mut self,
        key: &str,
    ) -> Result<Option<Secret<T>>, String> {
        let Some(value) = self.optional_text(key)? else {
            return Ok(None);
        };
        value.parse().map(|value| Some(Secret(value))).map_err(|error| format!("{key}: {error}"))
    }

    fn optional_endpoint(&mut self, key: &str) -> Result<Option<telemetry::Endpoint>, String> {
        let endpoint = self.optional_secret::<telemetry::Endpoint>(key)?;
        Ok(endpoint.map(Secret::into_exposed))
    }

    fn logs(&mut self) -> Result<telemetry::Logs, String> {
        let exporter = self.optional("OTEL_LOGS_EXPORTER")?.unwrap_or_default();
        let endpoint = self.optional_endpoint("OTEL_EXPORTER_OTLP_LOGS_ENDPOINT")?;
        match (exporter, endpoint) {
            (telemetry::LogsExporter::Otlp, endpoint) => Ok(telemetry::Logs::Otlp(endpoint)),
            (telemetry::LogsExporter::None, None) => Ok(telemetry::Logs::Off),
            (telemetry::LogsExporter::None, Some(_)) => Err(
                "OTEL_EXPORTER_OTLP_LOGS_ENDPOINT: set, and OTEL_LOGS_EXPORTER=none sends no logs"
                    .to_owned(),
            ),
        }
    }

    fn maybe_parse<T: Public>(&mut self, key: &str) -> Result<Option<T>, String> {
        let Some(value) = self.maybe_take(key)? else {
            return Ok(None);
        };
        value.parse().map(Some).map_err(|error| format!("{key}={}: {error}", value.as_str()))
    }

    fn maybe_secret<T: std::str::FromStr<Err: std::fmt::Display>>(
        &mut self,
        key: &str,
    ) -> Result<Option<Secret<T>>, String> {
        let Some(value) = self.maybe_take(key)? else {
            return Ok(None);
        };
        value.parse().map(|value| Some(Secret(value))).map_err(|error| format!("{key}: {error}"))
    }

    fn maybe_take(&mut self, key: &str) -> Result<Option<zeroize::Zeroizing<String>>, String> {
        match self.lookup(key)? {
            None => Ok(None),
            Some((value, _)) if value.is_empty() => Err(format!("{key}: empty")),
            Some((value, _)) => Ok(Some(value)),
        }
    }

    fn webhook(&mut self) -> Result<Option<WebhookSettings>, String> {
        let socket = self.maybe_parse::<std::net::SocketAddr>("WEBHOOK_SOCKET")?;
        let secret =
            self.maybe_secret::<features::github::WebhookSecret>("GITHUB_WEBHOOK_SECRET")?;
        let trusted_senders =
            self.maybe_parse::<features::github::TrustedSenders>("GITHUB_TRUSTED_SENDERS")?;
        match (socket, secret) {
            (None, None) => {
                if trusted_senders.is_some() {
                    return Err(
                        "GITHUB_TRUSTED_SENDERS: set, and WEBHOOK_SOCKET is not set".to_owned()
                    );
                }
                Ok(None)
            },
            (Some(_), None) => {
                Err("GITHUB_WEBHOOK_SECRET: required when WEBHOOK_SOCKET is set".to_owned())
            },
            (None, Some(_)) => {
                Err("WEBHOOK_SOCKET: required when GITHUB_WEBHOOK_SECRET is set".to_owned())
            },
            (Some(socket), Some(secret)) => Ok(Some(WebhookSettings {
                socket,
                secret,
                trusted_senders: trusted_senders
                    .unwrap_or_else(features::github::TrustedSenders::default_owner),
            })),
        }
    }

    fn ca_cert_file(&mut self) -> Result<Option<std::path::PathBuf>, String> {
        Ok(self
            .lookup("SSL_CERT_FILE")?
            .map(|(value, _)| value)
            .filter(|value| !value.trim().is_empty())
            .map(|value| std::path::PathBuf::from(value.trim())))
    }

    fn github_app(
        &mut self,
        ca_cert_file: Option<std::path::PathBuf>,
    ) -> Result<Option<GithubAppSettings>, String> {
        let raw_app_id = self.maybe_take("GITHUB_APP_ID")?;
        let private_key =
            self.maybe_secret::<garimpo::github::AppPrivateKey>("GITHUB_APP_PRIVATE_KEY")?;
        let api_base_url =
            self.maybe_parse::<garimpo::github::ApiBaseUrl>("GITHUB_API_BASE_URL")?;
        match (raw_app_id, private_key) {
            (None, None) => {
                if api_base_url.is_some() {
                    return Err("GITHUB_API_BASE_URL: set, and GITHUB_APP_ID is not set".to_owned());
                }
                Ok(None)
            },
            (Some(_), None) => {
                Err("GITHUB_APP_PRIVATE_KEY: required when GITHUB_APP_ID is set".to_owned())
            },
            (None, Some(_)) => {
                Err("GITHUB_APP_ID: required when GITHUB_APP_PRIVATE_KEY is set".to_owned())
            },
            (Some(raw_app_id), Some(private_key)) => {
                let parsed_id: i64 = raw_app_id.as_str().parse().map_err(|_| {
                    format!("GITHUB_APP_ID={}: must be a positive integer", raw_app_id.as_str())
                })?;
                let app_id =
                    database::types::PositiveBigint::try_from(parsed_id).map_err(|_| {
                        format!("GITHUB_APP_ID={}: must be positive", raw_app_id.as_str())
                    })?;
                Ok(Some(GithubAppSettings {
                    app_id,
                    private_key,
                    api_base_url: api_base_url
                        .unwrap_or_else(garimpo::github::ApiBaseUrl::default_github),
                    ca_cert_file,
                }))
            },
        }
    }

    fn cache(&mut self) -> Result<Option<CacheSettings>, String> {
        let socket = self.maybe_parse::<std::net::SocketAddr>("CACHE_SOCKET")?;
        let url = self
            .maybe_take("CACHE_URL")?
            .map(|raw| {
                let origin = raw.trim_end_matches('/');
                let uri =
                    origin.parse::<http::Uri>().map_err(|_| "CACHE_URL: invalid HTTP origin")?;
                if !matches!(uri.scheme_str(), Some("http" | "https"))
                    || uri.authority().is_none_or(|value| {
                        value.as_str().contains('@')
                            || value.host().is_empty()
                            || (value.as_str() != value.host()
                                && !matches!(value.port_u16(), Some(1..)))
                    })
                    || uri.path() != "/"
                    || uri.query().is_some()
                    || origin.contains('#')
                {
                    return Err(
                        "CACHE_URL: expected an HTTP(S) origin without credentials or path",
                    );
                }
                Ok(origin.to_owned())
            })
            .transpose()?;
        if url.is_some() && socket.is_none() {
            return Err("CACHE_URL: requires CACHE_SOCKET".to_owned());
        }
        let max_bytes = self
            .maybe_parse::<std::num::NonZeroU64>("CACHE_MAX_BYTES")?
            .map_or(100 * 1024 * 1024 * 1024, std::num::NonZeroU64::get);
        let target_bytes = self
            .maybe_parse::<u64>("CACHE_TARGET_BYTES")?
            .unwrap_or(max_bytes - max_bytes.div_ceil(5));
        let max_bytes =
            i64::try_from(max_bytes).map_err(|_| "CACHE_MAX_BYTES: exceeds signed 64-bit range")?;
        let target_bytes = i64::try_from(target_bytes)
            .map_err(|_| "CACHE_TARGET_BYTES: exceeds signed 64-bit range")?;
        let signing_key_file = self
            .maybe_take("CACHE_SIGNING_KEY_FILE")?
            .map(|raw| std::path::PathBuf::from(raw.as_str()));
        let days = self
            .maybe_parse::<std::num::NonZeroU16>("CACHE_MAX_AGE_DAYS")?
            .map_or(14, std::num::NonZeroU16::get);
        let max_age = time::Duration::days(i64::from(days));
        let retention = garimpo::cache::retention::Policy::new(max_age, max_bytes, target_bytes)
            .ok_or("CACHE_TARGET_BYTES: must be below CACHE_MAX_BYTES")?;
        let machine_age = self
            .maybe_parse::<std::num::NonZeroU16>("CACHE_MACHINE_MAX_AGE_DAYS")?
            .map_or(retention.machines().max_age(), |days| {
                time::Duration::days(i64::from(days.get()))
            });
        let machine_bytes = self
            .maybe_parse::<std::num::NonZeroU64>("CACHE_MACHINE_MAX_BYTES")?
            .map_or(Ok(retention.machines().max_bytes()), |bytes| i64::try_from(bytes.get()))
            .map_err(|_| "CACHE_MACHINE_MAX_BYTES: exceeds signed 64-bit range")?;
        let machines = garimpo::cache::retention::MachinePolicy::new(machine_age, machine_bytes)
            .ok_or("CACHE_MACHINE_MAX_BYTES: must be positive")?;
        let retention = retention
            .with_machines(machines)
            .ok_or("CACHE_MACHINE_MAX_AGE_DAYS: must not be above CACHE_MAX_AGE_DAYS")?;
        let dir = match self.maybe_take("CACHE_DIR")? {
            Some(raw) => {
                if raw.contains('\0') {
                    return Err("CACHE_DIR: must not contain NUL".to_owned());
                }
                Some(std::path::PathBuf::from(raw.as_str()))
            },
            None => None,
        };
        if signing_key_file.is_some() && dir.is_none() {
            return Err("CACHE_SIGNING_KEY_FILE: requires CACHE_DIR".into());
        }
        match (socket, dir) {
            (None, None) => Ok(None),
            (Some(_), None) => Err("CACHE_DIR: required when CACHE_SOCKET is set".to_owned()),
            (socket, Some(dir)) => {
                Ok(Some(CacheSettings { url, retention, signing_key_file, socket, dir }))
            },
        }
    }

    fn maybe_path(&mut self, key: &'static str) -> Result<Option<std::path::PathBuf>, String> {
        let Some(raw) = self.maybe_take(key)? else {
            return Ok(None);
        };
        if raw.contains('\0') {
            return Err(format!("{key}: must not contain NUL"));
        }
        Ok(Some(std::path::PathBuf::from(raw.as_str())))
    }

    fn sentinel(
        &mut self,
        ca_cert_file: Option<std::path::PathBuf>,
    ) -> Result<Option<Box<SentinelSettings>>, String> {
        let keys = [
            "SENTINEL_CONFIG",
            "GRAFANA_URL",
            "GRAFANA_TOKEN_FILE",
            "GITHUB_TOKEN_FILE",
            "SENTINEL_GITHUB_LOGIN",
            "SENTINEL_GITHUB_API",
            "GARIMPO_MCP_URL",
            "GARIMPO_MCP_TOKEN_FILE",
            "MODEL_API_KEY_FILE",
            "MODEL_NAME",
            "MODEL_PROVIDER",
            "MODEL_API_URL",
            "SENTINEL_MODEL_STATE_FILE",
        ];
        let mut values: std::collections::BTreeMap<&'static str, String> =
            std::collections::BTreeMap::new();
        for key in keys {
            if let Some(value) = self.maybe_take(key)? {
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    values.insert(key, trimmed.to_owned());
                }
            }
        }
        if values.is_empty() {
            return Ok(None);
        }
        let lookup = |key: &str| match values.get(key) {
            Some(value) => Ok(value.clone()),
            None => Err(std::env::VarError::NotPresent),
        };
        let settings = SentinelSettings::from_process(lookup)?;
        Ok(Some(Box::new(SentinelSettings { ca_cert_file, ..settings })))
    }

    fn relying_party(&mut self) -> Result<webauthn::RelyingParty, String> {
        let id = self.take("WEBAUTHN_RELYING_PARTY_ID")?;
        let origin = self.take("WEBAUTHN_ORIGIN")?;
        webauthn::RelyingParty::new(&id, &origin).map_err(|error| {
            format!(
                "WEBAUTHN_RELYING_PARTY_ID={}, WEBAUTHN_ORIGIN={}: {error}",
                id.as_str(),
                origin.as_str()
            )
        })
    }

    fn login(&mut self) -> Result<features::admin_login::Login, String> {
        let mode = self.maybe_parse("GARIMPO_LOGIN")?.unwrap_or(LoginMode::Required);
        let admin = self.maybe_parse::<database::types::Uuidv7>("GARIMPO_LOGIN_ADMIN")?;
        match (mode, admin) {
            (LoginMode::Required, None) => Ok(features::admin_login::Login::Required),
            (LoginMode::None, Some(admin)) => Ok(features::admin_login::Login::None { admin }),
            (LoginMode::Required, Some(_)) => {
                Err("GARIMPO_LOGIN_ADMIN: set, and GARIMPO_LOGIN is not none".to_owned())
            },
            (LoginMode::None, None) => {
                Err("GARIMPO_LOGIN_ADMIN: required when GARIMPO_LOGIN is none".to_owned())
            },
        }
    }

    fn take(&mut self, key: &str) -> Result<zeroize::Zeroizing<String>, String> {
        self.take_from(key).map(|(value, _)| value)
    }

    fn take_from(&mut self, key: &str) -> Result<(zeroize::Zeroizing<String>, Source), String> {
        match self.lookup(key)? {
            None => Err(format!("{key}: not set")),
            Some((value, _)) if value.is_empty() => Err(format!("{key}: empty")),
            Some(found) => Ok(found),
        }
    }

    fn optional_text(&mut self, key: &str) -> Result<Option<zeroize::Zeroizing<String>>, String> {
        assert!(key.starts_with("OTEL_"), "{key}: empty is unset for the spec's variables alone");
        Ok(self.lookup(key)?.map(|(value, _)| value).filter(|value| !value.is_empty()))
    }

    fn lookup(
        &mut self,
        key: &str,
    ) -> Result<Option<(zeroize::Zeroizing<String>, Source)>, String> {
        let process = match (self.process)(key) {
            Ok(value) => Some(zeroize::Zeroizing::new(value)),
            Err(std::env::VarError::NotPresent) => None,
            Err(std::env::VarError::NotUnicode(value)) => {
                value.into_encoded_bytes().zeroize();
                return Err(format!("{key}: not UTF-8"));
            },
        };
        match (self.files.remove(key), process) {
            (Some(Entry { value, file }), None) => Ok(Some((value, Source::File(file)))),
            (None, Some(value)) => Ok(Some((value, Source::Process))),
            (Some(Entry { file, .. }), Some(_)) => {
                Err(format!("{key}: set in {file} and in the process environment"))
            },
            (None, None) => Ok(None),
        }
    }

    fn finish(self) -> Result<(), String> {
        match self.files.first_key_value() {
            None => Ok(()),
            Some((key, Entry { file, .. })) => Err(format!("{file}: {key}: read by nothing")),
        }
    }
}

fn read_entries(
    file: SettingsFile,
) -> Result<std::collections::BTreeMap<String, zeroize::Zeroizing<String>>, String> {
    let handle = match std::fs::File::open(std::path::Path::new(file.path())) {
        Ok(handle) => handle,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(std::collections::BTreeMap::new());
        },
        Err(error) => return Err(format!("{file}: {error}")),
    };

    let read_bytes_max = u64::from(FILE_BYTES_MAX) + 1;
    let mut bytes = zeroize::Zeroizing::new(Vec::with_capacity(usize::from(FILE_BYTES_MAX) + 1));
    let capacity = bytes.capacity();
    assert!(
        u64::try_from(capacity).is_ok_and(|capacity| capacity >= read_bytes_max),
        "{file}: {capacity} bytes of room, under the {read_bytes_max} read",
    );
    handle
        .take(read_bytes_max)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("{file}: {error}"))?;
    assert_eq!(bytes.capacity(), capacity, "{file}: the buffer grew as it was read");
    if bytes.len() > usize::from(FILE_BYTES_MAX) {
        return Err(format!("{file}: over {FILE_BYTES_MAX} bytes"));
    }
    let text = str::from_utf8(&bytes).map_err(|_| format!("{file}: not UTF-8"))?;
    parse(file, text)
}

fn parse(
    file: SettingsFile,
    text: &str,
) -> Result<std::collections::BTreeMap<String, zeroize::Zeroizing<String>>, String> {
    assert!(text.len() <= usize::from(FILE_BYTES_MAX), "{file}: {} bytes", text.len());

    let mut entries = std::collections::BTreeMap::new();
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            return Err(format!("{file}:{number}: not KEY=value"));
        };
        let mut bytes = key.bytes();
        let first_valid =
            bytes.next().is_some_and(|byte| byte.is_ascii_uppercase() || byte == b'_');
        let rest_valid =
            bytes.all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_');
        let key_valid = first_valid && rest_valid;
        if !key_valid {
            return Err(format!(
                "{file}:{number}: a key is A-Z, 0-9 and _, and doesn't start with a digit"
            ));
        }
        let unquoted = if let Some(quoted) = value.strip_prefix('\'') {
            quoted.strip_suffix('\'').filter(|inner| !inner.contains('\''))
        } else {
            let special = |character: char| {
                character.is_whitespace() || matches!(character, '\'' | '"' | '#' | '$' | '\\')
            };
            (!value.contains(special)).then_some(value)
        };
        let Some(value) = unquoted else {
            return Err(format!("{file}:{number}: {key}: {VALUE_RULE}"));
        };

        if entries.insert(key.to_owned(), zeroize::Zeroizing::new(value.to_owned())).is_some() {
            return Err(format!("{file}:{number}: {key}: set twice"));
        }
    }
    Ok(entries)
}

const VALUE_RULE: &str =
    "a value with whitespace, \", #, $ or \\ goes in '...', and no value can hold a '";

fn layer(
    base: std::collections::BTreeMap<String, zeroize::Zeroizing<String>>,
    over: std::collections::BTreeMap<String, zeroize::Zeroizing<String>>,
) -> Result<std::collections::BTreeMap<String, Entry>, String> {
    let count = base.len();
    let mut layered: std::collections::BTreeMap<_, _> = base
        .into_iter()
        .map(|(key, value)| (key, Entry { value, file: SettingsFile::Base }))
        .collect();
    for (key, value) in over {
        let Some(slot) = layered.get_mut(&key) else {
            return Err(format!(
                "{}: {key}: not in {}",
                SettingsFile::Override,
                SettingsFile::Base
            ));
        };
        *slot = Entry { value, file: SettingsFile::Override };
    }
    assert_eq!(layered.len(), count);
    Ok(layered)
}

#[cfg(test)]
mod tests {
    fn process(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Result<String, std::env::VarError> {
        let pairs: std::collections::BTreeMap<String, String> =
            pairs.iter().map(|&(key, value)| (key.to_owned(), value.to_owned())).collect();
        move |key| pairs.get(key).cloned().ok_or(std::env::VarError::NotPresent)
    }

    fn entry(value: &str, file: crate::environment::SettingsFile) -> crate::environment::Entry {
        crate::environment::Entry { value: zeroize::Zeroizing::new(value.to_owned()), file }
    }

    fn files(text: &str) -> std::collections::BTreeMap<String, crate::environment::Entry> {
        crate::environment::layer(
            crate::environment::parse(crate::environment::SettingsFile::Base, text).unwrap(),
            std::collections::BTreeMap::new(),
        )
        .unwrap()
    }

    fn secret<P: crate::environment::Process>(
        sources: &mut crate::environment::Sources<P>,
        key: &str,
    ) -> Result<String, String> {
        sources.secret::<String>(key).map(|secret| secret.0)
    }

    #[test]
    fn the_tracked_file_and_a_database_url_are_every_setting() {
        let files = files(include_str!("../.env"));
        let process = process(&[("DATABASE_URL", "postgres://localhost/garimpo")]);

        let settings = crate::environment::Settings::from_sources(crate::environment::Sources {
            files,
            process,
        })
        .unwrap();
        assert_eq!(format!("{:?}", settings.database_url), "Secret(..)");
        assert_eq!(settings.telemetry.service_name, "garimpo");
        assert_eq!(settings.mcp_runs_per_hour.get(), 10);
        assert_eq!(settings.telemetry.log_format, telemetry::LogFormat::Text);
        assert_eq!(settings.telemetry.endpoints, telemetry::Endpoints::default());
        assert_eq!(settings.trusted_proxies, features::forwarded::TrustedProxies::none());
        assert_eq!(settings.relying_party.id(), "localhost");
        assert_eq!(settings.relying_party.origin(), "http://localhost");
        assert_eq!(settings.commit, features::admin_logs::RunningCommit::NONE);
        #[cfg(feature = "testing")]
        assert!(!settings.fast_enrolments);
    }

    #[test]
    fn a_build_names_its_commit_or_says_that_it_has_none() {
        const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
        let tracked = include_str!("../.env");
        let without = tracked.replace("GARIMPO_COMMIT=none\n", "");
        assert_ne!(without, tracked);
        let read = |commit: Option<&str>| {
            let mut pairs = vec![("DATABASE_URL", "postgres://localhost/garimpo")];
            pairs.extend(commit.map(|commit| ("GARIMPO_COMMIT", commit)));
            let sources =
                crate::environment::Sources { files: files(&without), process: process(&pairs) };
            crate::environment::Settings::from_sources(sources)
                .map(|settings| settings.commit.commit().map(|commit| commit.as_str().to_owned()))
        };

        assert_eq!(read(Some(COMMIT)), Ok(Some(COMMIT.to_owned())));
        assert_eq!(read(Some("none")), Ok(None));
        assert_eq!(read(None), Err("GARIMPO_COMMIT: not set".to_owned()));
        assert_eq!(read(Some("")), Err("GARIMPO_COMMIT: empty".to_owned()));
        let upper = COMMIT.to_uppercase();
        for malformed in ["dirty", "None", &COMMIT[1..], &format!("{COMMIT}0"), &upper] {
            let refused = format!(
                "GARIMPO_COMMIT={malformed}: a commit is 40 lowercase hex digits, or none for a \
                 build of no commit"
            );
            assert_eq!(read(Some(malformed)), Err(refused));
        }
    }

    #[test]
    fn an_invalid_database_url_is_refused_in_settings_without_printing_it() {
        let bad_url = "postgres://postgres:hunter2@127.0.0.1:not-a-port/garimpo";
        let error = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: files(include_str!("../.env")),
            process: process(&[("DATABASE_URL", bad_url)]),
        })
        .err()
        .unwrap();
        assert!(error.starts_with("DATABASE_URL: "), "{error}");
        assert!(!error.contains("hunter2"), "{error}");
    }

    #[test]
    fn the_relying_party_is_its_id_and_an_origin_on_it_and_a_bad_pair_is_named() {
        let relying_party = |text: &str| {
            let mut sources =
                crate::environment::Sources { files: files(text), process: process(&[]) };
            sources.relying_party()
        };

        let read = relying_party(
            "WEBAUTHN_RELYING_PARTY_ID=example.com\nWEBAUTHN_ORIGIN=https://admin.example.com",
        )
        .unwrap();
        assert_eq!((read.id(), read.origin()), ("example.com", "https://admin.example.com"));
        let error = relying_party(
            "WEBAUTHN_RELYING_PARTY_ID=example.com\nWEBAUTHN_ORIGIN=https://example.org",
        )
        .unwrap_err();
        assert_eq!(
            error,
            format!(
                "WEBAUTHN_RELYING_PARTY_ID=example.com, WEBAUTHN_ORIGIN=https://example.org: {}",
                webauthn::NotARelyingParty
            )
        );
        let missing = relying_party("WEBAUTHN_RELYING_PARTY_ID=example.com").unwrap_err();
        assert_eq!(missing, "WEBAUTHN_ORIGIN: not set");
    }

    #[test]
    fn an_opentelemetry_setting_is_unset_where_it_is_missing_or_empty() {
        let files = || files("OTEL_IN_FILE=otlp\nOTEL_EMPTY_IN_FILE=");
        let mut sources = crate::environment::Sources {
            files: files(),
            process: process(&[("OTEL_IN_PROCESS", "none"), ("OTEL_EMPTY_IN_PROCESS", "")]),
        };
        assert_eq!(sources.optional("OTEL_IN_FILE"), Ok(Some(telemetry::LogsExporter::Otlp)));
        assert_eq!(sources.optional("OTEL_IN_PROCESS"), Ok(Some(telemetry::LogsExporter::None)));
        for unset in ["OTEL_EMPTY_IN_FILE", "OTEL_EMPTY_IN_PROCESS", "OTEL_IN_NEITHER"] {
            assert_eq!(sources.optional::<telemetry::LogsExporter>(unset), Ok(None), "{unset}");
        }
        sources.finish().unwrap();

        let mut sources = crate::environment::Sources {
            files: files(),
            process: process(&[("OTEL_EMPTY_IN_FILE", "")]),
        };
        let error = sources.optional::<telemetry::LogsExporter>("OTEL_EMPTY_IN_FILE").unwrap_err();
        assert_eq!(
            error,
            format!(
                "OTEL_EMPTY_IN_FILE: set in {} and in the process environment",
                crate::environment::SettingsFile::Base
            )
        );

        let mut sources = crate::environment::Sources {
            files: files(),
            process: process(&[("OTEL_BAD", "console")]),
        };
        let error = sources.optional::<telemetry::LogsExporter>("OTEL_BAD").unwrap_err();
        assert_eq!(error, "OTEL_BAD=console: otlp or none");
    }

    #[test]
    fn the_exporters_headers_are_a_secret() {
        let mut sources = crate::environment::Sources {
            files: files(
                "OTEL_BAD=authorization=hunter2%\nOTEL_GOOD=authorization=Basic%20hunter2",
            ),
            process: process(&[]),
        };
        let error = sources.optional_secret::<telemetry::Headers>("OTEL_BAD").unwrap_err();
        assert_eq!(error, "OTEL_BAD: a % in a value is two hex digits of UTF-8");
        let headers = sources.optional_secret::<telemetry::Headers>("OTEL_GOOD").unwrap().unwrap();
        assert_eq!(format!("{headers:?}"), "Secret(..)");
        assert!(matches!(sources.optional_secret::<telemetry::Headers>("OTEL_UNSET"), Ok(None)));

        let text = include_str!("../.env").replace(
            "OTEL_EXPORTER_OTLP_HEADERS=\n",
            "OTEL_EXPORTER_OTLP_HEADERS=authorization=Basic%20hunter2\n",
        );
        let process = process(&[("DATABASE_URL", "postgres://garimpo:hunter2@localhost/garimpo")]);
        let settings = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: files(&text),
            process,
        })
        .unwrap();
        let shown = format!("{:?} {:?}", settings.database_url, settings.telemetry);
        assert!(shown.contains(r#"headers: Headers(["authorization"])"#), "{shown}");
        assert!(!shown.contains("hunter2"), "{shown}");
    }

    #[test]
    fn a_signals_own_headers_are_refused() {
        let database = ("DATABASE_URL", "postgres://localhost/garimpo");
        for key in crate::environment::SIGNAL_HEADERS {
            let pairs = [database, (key, "authorization=Basic%20hunter2")];
            let environment = process(&pairs);
            let sources = crate::environment::Sources {
                files: files(include_str!("../.env")),
                process: environment,
            };
            let Err(error) = crate::environment::Settings::from_sources(sources) else {
                panic!("{key}")
            };
            assert_eq!(
                error,
                format!("{key}: every signal's headers are OTEL_EXPORTER_OTLP_HEADERS")
            );

            let pairs = [database, (key, "")];
            let environment = process(&pairs);
            let sources = crate::environment::Sources {
                files: files(include_str!("../.env")),
                process: environment,
            };
            assert!(crate::environment::Settings::from_sources(sources).is_ok(), "{key}");
        }
    }

    #[test]
    fn logs_that_are_off_have_no_endpoint_of_their_own() {
        let logs = |exporter: &str, own: &str| {
            let text = include_str!("../.env")
                .replace("OTEL_LOGS_EXPORTER=otlp\n", &format!("OTEL_LOGS_EXPORTER={exporter}\n"))
                .replace(
                    "OTEL_EXPORTER_OTLP_LOGS_ENDPOINT=\n",
                    &format!("OTEL_EXPORTER_OTLP_LOGS_ENDPOINT={own}\n"),
                );
            let mut sources =
                crate::environment::Sources { files: files(&text), process: process(&[]) };
            sources.logs()
        };
        let loki: telemetry::Endpoint = "http://loki/otlp".parse().unwrap();
        assert_eq!(logs("otlp", ""), Ok(telemetry::Logs::Otlp(None)));
        assert_eq!(logs("otlp", "http://loki/otlp"), Ok(telemetry::Logs::Otlp(Some(loki))));
        assert_eq!(logs("none", ""), Ok(telemetry::Logs::Off));
        assert_eq!(
            logs("none", "http://loki/otlp").unwrap_err(),
            "OTEL_EXPORTER_OTLP_LOGS_ENDPOINT: set, and OTEL_LOGS_EXPORTER=none sends no logs",
        );
    }

    #[test]
    #[should_panic = "GRPC_SOCKET: empty is unset for the spec's variables alone"]
    fn only_a_spec_variable_may_be_unset() {
        let mut sources =
            crate::environment::Sources { files: files("GRPC_SOCKET="), process: process(&[]) };
        let _unread = sources.optional::<std::net::SocketAddr>("GRPC_SOCKET");
    }

    #[test]
    fn a_line_is_empty_a_comment_or_a_key_and_its_value() {
        let text = "\
# a comment
A=plain

B='with spaces, # and $HOME and \\ and \"'
C=
D=postgres://host/db?options=-c%20x=y
#E=commented out
";
        let entries =
            crate::environment::parse(crate::environment::SettingsFile::Base, text).unwrap();
        let values: Vec<_> =
            entries.iter().map(|(key, value)| (key.as_str(), value.as_str())).collect();
        assert_eq!(
            values,
            [
                ("A", "plain"),
                ("B", "with spaces, # and $HOME and \\ and \""),
                ("C", ""),
                ("D", "postgres://host/db?options=-c%20x=y"),
            ],
        );
    }

    #[test]
    fn a_line_that_could_mean_two_things_is_refused() {
        let refused = [
            ("A", "1: not KEY=value"),
            (" A=1", "1: a key is A-Z, 0-9 and _, and doesn't start with a digit"),
            ("=1", "1: a key is A-Z, 0-9 and _, and doesn't start with a digit"),
            ("a=1", "1: a key is A-Z, 0-9 and _, and doesn't start with a digit"),
            ("1A=1", "1: a key is A-Z, 0-9 and _, and doesn't start with a digit"),
            ("export A=1", "1: a key is A-Z, 0-9 and _, and doesn't start with a digit"),
            ("A =1", "1: a key is A-Z, 0-9 and _, and doesn't start with a digit"),
        ];
        for (line, error) in refused {
            assert_eq!(
                crate::environment::parse(crate::environment::SettingsFile::Override, line)
                    .unwrap_err(),
                format!("{}:{error}", crate::environment::SettingsFile::Override),
                "{line}"
            );
        }

        let value_error =
            "a value with whitespace, \", #, $ or \\ goes in '...', and no value can hold a '";
        for value in [
            "secret ",
            " secret",
            "se\tcret",
            "secret#x",
            "$secret",
            "se\\cret",
            "\"secret\"",
            "se'cret",
            "'secret",
            "secret'",
            "'sec'ret'",
            "'",
        ] {
            let error = crate::environment::parse(
                crate::environment::SettingsFile::Override,
                &format!("# first\nA_1={value}"),
            )
            .unwrap_err();
            assert_eq!(
                error,
                format!("{}:2: A_1: {value_error}", crate::environment::SettingsFile::Override),
                "{value}"
            );
        }
    }

    #[test]
    fn a_key_set_twice_in_a_file_is_refused() {
        let error =
            crate::environment::parse(crate::environment::SettingsFile::Base, "A=1\nB=2\nA=1")
                .unwrap_err();
        assert_eq!(error, format!("{}:3: A: set twice", crate::environment::SettingsFile::Base));
    }

    #[test]
    fn an_override_changes_a_key_that_the_tracked_file_has() {
        let base =
            crate::environment::parse(crate::environment::SettingsFile::Base, "A=1\nB=2").unwrap();
        let over =
            crate::environment::parse(crate::environment::SettingsFile::Override, "B=3").unwrap();

        let layered = crate::environment::layer(base, over).unwrap();
        assert_eq!(
            layered.into_iter().collect::<Vec<_>>(),
            [
                ("A".to_owned(), entry("1", crate::environment::SettingsFile::Base)),
                ("B".to_owned(), entry("3", crate::environment::SettingsFile::Override))
            ],
        );

        let base =
            crate::environment::parse(crate::environment::SettingsFile::Base, "A=1").unwrap();
        let over =
            crate::environment::parse(crate::environment::SettingsFile::Override, "A=2\nB=3")
                .unwrap();
        assert_eq!(
            crate::environment::layer(base, over).unwrap_err(),
            format!(
                "{}: B: not in {}",
                crate::environment::SettingsFile::Override,
                crate::environment::SettingsFile::Base
            )
        );
    }

    #[test]
    fn a_setting_comes_from_one_source() {
        let files = || files("IN_FILE=1");

        let mut sources = crate::environment::Sources {
            files: files(),
            process: process(&[("IN_PROCESS", "2")]),
        };
        assert_eq!(secret(&mut sources, "IN_FILE").unwrap(), "1");
        assert_eq!(secret(&mut sources, "IN_PROCESS").unwrap(), "2");
        assert_eq!(secret(&mut sources, "IN_NEITHER").unwrap_err(), "IN_NEITHER: not set");

        let mut sources =
            crate::environment::Sources { files: files(), process: process(&[("IN_FILE", "2")]) };
        let error = secret(&mut sources, "IN_FILE").unwrap_err();
        assert_eq!(
            error,
            format!(
                "IN_FILE: set in {} and in the process environment",
                crate::environment::SettingsFile::Base
            )
        );

        let not_unicode = |_: &str| Err(std::env::VarError::NotUnicode("\u{FFFD}".into()));
        let mut sources = crate::environment::Sources { files: files(), process: not_unicode };
        assert_eq!(secret(&mut sources, "IN_FILE").unwrap_err(), "IN_FILE: not UTF-8");
    }

    #[test]
    fn an_empty_value_is_refused_from_either_source() {
        let mut sources = crate::environment::Sources {
            files: files("IN_FILE="),
            process: process(&[("IN_PROCESS", "")]),
        };
        assert_eq!(secret(&mut sources, "IN_FILE").unwrap_err(), "IN_FILE: empty");
        assert_eq!(secret(&mut sources, "IN_PROCESS").unwrap_err(), "IN_PROCESS: empty");
    }

    #[test]
    fn a_setting_is_read_into_its_type_and_a_bad_value_is_named() {
        let mut sources = crate::environment::Sources {
            files: files("ADDRESS=127.0.0.1:80\nBAD=eighty"),
            process: process(&[]),
        };

        assert_eq!(
            sources.parse::<std::net::SocketAddr>("ADDRESS").unwrap(),
            std::net::SocketAddr::from(([127, 0, 0, 1], 80))
        );
        let error = sources.parse::<std::net::SocketAddr>("BAD").unwrap_err();
        assert_eq!(error, "BAD=eighty: invalid socket address syntax");
    }

    #[test]
    fn the_login_is_required_unless_it_is_none_for_a_named_admin() {
        const ADMIN: &str = "01a1bb07-9a00-7e5f-8a6b-000000000002";
        let login = |pairs: &[(&str, &str)]| {
            let files = std::collections::BTreeMap::new();
            crate::environment::Sources { files, process: process(pairs) }.login()
        };
        let required = features::admin_login::Login::Required;
        let none = features::admin_login::Login::None { admin: ADMIN.parse().unwrap() };

        assert_eq!(login(&[]), Ok(required));
        assert_eq!(login(&[("GARIMPO_LOGIN", "required")]), Ok(required));
        assert_eq!(login(&[("GARIMPO_LOGIN", "none"), ("GARIMPO_LOGIN_ADMIN", ADMIN)]), Ok(none));

        let refused: [(&[(&str, &str)], &str); 6] = [
            (&[("GARIMPO_LOGIN", "off")], "GARIMPO_LOGIN=off: expected required or none"),
            (&[("GARIMPO_LOGIN", "None")], "GARIMPO_LOGIN=None: expected required or none"),
            (&[("GARIMPO_LOGIN", "")], "GARIMPO_LOGIN: empty"),
            (
                &[("GARIMPO_LOGIN", "none")],
                "GARIMPO_LOGIN_ADMIN: required when GARIMPO_LOGIN is none",
            ),
            (
                &[("GARIMPO_LOGIN_ADMIN", ADMIN)],
                "GARIMPO_LOGIN_ADMIN: set, and GARIMPO_LOGIN is not none",
            ),
            (
                &[("GARIMPO_LOGIN", "none"), ("GARIMPO_LOGIN_ADMIN", "you@example.com")],
                "GARIMPO_LOGIN_ADMIN=you@example.com: is not a uuid",
            ),
        ];
        for (pairs, error) in refused {
            assert_eq!(login(pairs), Err(error.to_owned()));
        }
    }

    #[test]
    fn a_secret_is_never_printed() {
        let mut sources = crate::environment::Sources {
            files: files("PORT=hunter2\nURL=hunter2"),
            process: process(&[]),
        };

        let error = sources.key::<u16>("PORT").unwrap_err();
        assert_eq!(error, "PORT: invalid digit found in string");
        let read = sources.secret::<String>("URL").unwrap();
        assert_eq!(format!("{read:?}"), "Secret(..)");
    }

    #[test]
    fn a_key_from_the_process_environment_is_never_the_tracked_one() {
        let tracked = crate::environment::parse(
            crate::environment::SettingsFile::Base,
            include_str!("../.env"),
        )
        .unwrap();
        for key in [
            "CIPHER_KEY_SENSITIVE",
            "CIPHER_KEY_REGULAR",
            "CIPHER_KEY_TOTP",
            "CIPHER_KEY_ADMIN_LOG",
            "BLIND_INDEX_KEY",
        ] {
            let value = tracked[key].as_str();

            let pairs = [(key, value)];
            let mut sources = crate::environment::Sources {
                files: std::collections::BTreeMap::new(),
                process: process(&pairs),
            };
            let error = sources.key::<String>(key).unwrap_err();
            let expected = format!(
                "{key}: the public key that {} tracks, where a deployment sets its own",
                crate::environment::SettingsFile::Base
            );
            assert_eq!(error, expected);

            let text = format!("{key}={value}");
            let mut sources =
                crate::environment::Sources { files: files(&text), process: process(&[]) };
            assert_eq!(sources.key::<String>(key).unwrap().0, value, "{key}");

            let own = format!("{value}x");
            let pairs = [(key, own.as_str())];
            let mut sources = crate::environment::Sources {
                files: std::collections::BTreeMap::new(),
                process: process(&pairs),
            };
            assert_eq!(sources.key::<String>(key).unwrap().0, own, "{key}");
        }
    }

    #[test]
    fn a_key_in_a_file_that_nothing_reads_is_refused() {
        let base = crate::environment::parse(
            crate::environment::SettingsFile::Base,
            "READ=1\nUNREAD_BASE=2\nUNREAD_OVERRIDE=3",
        )
        .unwrap();
        let over = crate::environment::parse(
            crate::environment::SettingsFile::Override,
            "UNREAD_OVERRIDE=4",
        )
        .unwrap();
        let mut sources = crate::environment::Sources {
            files: crate::environment::layer(base, over).unwrap(),
            process: process(&[]),
        };

        secret(&mut sources, "READ").unwrap();
        assert_eq!(secret(&mut sources, "READ").unwrap_err(), "READ: not set");
        let error = sources.finish().unwrap_err();
        assert_eq!(
            error,
            format!("{}: UNREAD_BASE: read by nothing", crate::environment::SettingsFile::Base)
        );

        let mut sources =
            crate::environment::Sources { files: files("READ=1"), process: process(&[]) };
        secret(&mut sources, "READ").unwrap();
        sources.finish().unwrap();
    }

    #[test]
    fn webhook_and_github_app_settings_fail_closed_when_half_configured() {
        let base = include_str!("../.env");
        let db = ("DATABASE_URL", "postgres://localhost/garimpo");

        let only_socket = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: files(base),
            process: process(&[db, ("WEBHOOK_SOCKET", "127.0.0.1:8081")]),
        })
        .err()
        .unwrap();
        assert!(only_socket.contains("GITHUB_WEBHOOK_SECRET"), "{only_socket}");

        let only_secret = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: files(base),
            process: process(&[db, ("GITHUB_WEBHOOK_SECRET", "super-secret")]),
        })
        .err()
        .unwrap();
        assert!(only_secret.contains("WEBHOOK_SOCKET"), "{only_secret}");

        let empty_secret =
            crate::environment::Settings::from_sources(crate::environment::Sources {
                files: files(base),
                process: process(&[
                    db,
                    ("WEBHOOK_SOCKET", "127.0.0.1:8081"),
                    ("GITHUB_WEBHOOK_SECRET", ""),
                ]),
            })
            .err()
            .unwrap();
        assert_eq!(empty_secret, "GITHUB_WEBHOOK_SECRET: empty");

        let configured = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: files(base),
            process: process(&[
                db,
                ("WEBHOOK_SOCKET", "127.0.0.1:8081"),
                ("GITHUB_WEBHOOK_SECRET", "top-secret-webhook"),
            ]),
        })
        .unwrap();
        let webhook = configured.webhook.unwrap();
        assert_eq!(webhook.socket, "127.0.0.1:8081".parse().unwrap());
        assert_eq!(format!("{:?}", webhook.secret), "Secret(..)");
        assert_eq!(webhook.trusted_senders, features::github::TrustedSenders::default_owner());

        let only_app_id = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: files(base),
            process: process(&[db, ("GITHUB_APP_ID", "12345")]),
        })
        .err()
        .unwrap();
        assert!(only_app_id.contains("GITHUB_APP_PRIVATE_KEY"), "{only_app_id}");

        let bad_key = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: files(base),
            process: process(&[
                db,
                ("GITHUB_APP_ID", "12345"),
                ("GITHUB_APP_PRIVATE_KEY", "not-a-valid-pem-secret-material"),
            ]),
        })
        .err()
        .unwrap();
        assert!(bad_key.starts_with("GITHUB_APP_PRIVATE_KEY: "), "{bad_key}");
        assert!(!bad_key.contains("not-a-valid-pem-secret-material"), "{bad_key}");

        let empty_ssl_cert =
            crate::environment::Settings::from_sources(crate::environment::Sources {
                files: files(base),
                process: process(&[db, ("SSL_CERT_FILE", "")]),
            })
            .unwrap();
        assert!(empty_ssl_cert.github_app.is_none());
        assert!(empty_ssl_cert.projects_file.is_none());
        assert!(empty_ssl_cert.integrations_dir.is_none());

        let with_projects =
            crate::environment::Settings::from_sources(crate::environment::Sources {
                files: files(base),
                process: process(&[
                    db,
                    ("PROJECTS_FILE", "/etc/garimpo/projects.toml"),
                    ("INTEGRATIONS_DIR", "/etc/garimpo/integrations"),
                ]),
            })
            .unwrap();
        assert_eq!(
            with_projects.integrations_dir,
            Some(std::path::PathBuf::from("/etc/garimpo/integrations"))
        );
        assert_eq!(
            with_projects.projects_file,
            Some(std::path::PathBuf::from("/etc/garimpo/projects.toml"))
        );

        let empty_projects =
            crate::environment::Settings::from_sources(crate::environment::Sources {
                files: files(base),
                process: process(&[db, ("PROJECTS_FILE", "")]),
            })
            .err()
            .unwrap();
        assert_eq!(empty_projects, "PROJECTS_FILE: empty");
    }

    #[test]
    fn log_format_defaults_to_text_and_accepts_json_or_refuses_unknown() {
        let base = include_str!("../.env");
        let db = ("DATABASE_URL", "postgres://localhost/garimpo");

        let without_log_format = base.replace("LOG_FORMAT=text\n", "");
        let defaulted = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: files(&without_log_format),
            process: process(&[db]),
        })
        .unwrap();
        assert_eq!(defaulted.telemetry.log_format, telemetry::LogFormat::Text);

        let json_from_process =
            crate::environment::Settings::from_sources(crate::environment::Sources {
                files: files(&without_log_format),
                process: process(&[db, ("LOG_FORMAT", "json")]),
            })
            .unwrap();
        assert_eq!(json_from_process.telemetry.log_format, telemetry::LogFormat::Json);

        let json_from_override = crate::environment::layer(
            crate::environment::parse(crate::environment::SettingsFile::Base, base).unwrap(),
            crate::environment::parse(
                crate::environment::SettingsFile::Override,
                "LOG_FORMAT=json\n",
            )
            .unwrap(),
        )
        .unwrap();
        let overridden = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: json_from_override,
            process: process(&[db]),
        })
        .unwrap();
        assert_eq!(overridden.telemetry.log_format, telemetry::LogFormat::Json);

        let invalid = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: files(&without_log_format),
            process: process(&[db, ("LOG_FORMAT", "pretty")]),
        })
        .err()
        .unwrap();
        assert_eq!(invalid, "LOG_FORMAT=pretty: text or json");

        let empty = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: files(&without_log_format),
            process: process(&[db, ("LOG_FORMAT", "")]),
        })
        .err()
        .unwrap();
        assert_eq!(empty, "LOG_FORMAT: empty");
    }

    #[test]
    fn sentinel_settings_need_their_four_keys_and_default_the_rest() {
        const SENTINEL_KEYS: [&str; 6] = [
            "SENTINEL_CONFIG",
            "GRAFANA_URL",
            "GRAFANA_TOKEN_FILE",
            "GITHUB_TOKEN_FILE",
            "SENTINEL_GITHUB_LOGIN",
            "SENTINEL_GITHUB_API",
        ];
        let all = [
            ("SENTINEL_CONFIG", "/etc/sentinel/sentinel.toml"),
            ("GRAFANA_URL", "http://grafana.monitoring:3000"),
            ("GRAFANA_TOKEN_FILE", "/run/secrets/grafana"),
            ("GITHUB_TOKEN_FILE", "/run/secrets/github"),
        ];
        let settings = crate::environment::SentinelSettings::from_process(process(&all)).unwrap();
        assert_eq!(settings.github_api.to_string(), "https://api.github.com");
        assert_eq!(settings.grafana_url.to_string(), "http://grafana.monitoring:3000");
        assert_eq!(settings.github_login, None);
        assert_eq!(settings.ca_cert_file, None);
        for missing in 0..all.len() {
            let fewer: Vec<(&str, &str)> = all
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != missing)
                .map(|(_, pair)| *pair)
                .collect();
            let error =
                crate::environment::SentinelSettings::from_process(process(&fewer)).unwrap_err();
            assert_eq!(error, format!("{}: not set", all[missing].0));
        }
        let mut with_extras = all.to_vec();
        with_extras.push(("SENTINEL_GITHUB_LOGIN", " garimpo-sentinel[bot] "));
        with_extras.push(("SSL_CERT_FILE", "/etc/ssl/certs/ca-bundle.crt"));
        let settings =
            crate::environment::SentinelSettings::from_process(process(&with_extras)).unwrap();
        assert_eq!(settings.github_login.as_deref(), Some("garimpo-sentinel[bot]"));
        assert_eq!(
            settings.ca_cert_file,
            Some(std::path::PathBuf::from("/etc/ssl/certs/ca-bundle.crt"))
        );
        let mut blank = all.to_vec();
        blank.push(("SENTINEL_GITHUB_LOGIN", "   "));
        blank.push(("SSL_CERT_FILE", "   "));
        let settings = crate::environment::SentinelSettings::from_process(process(&blank)).unwrap();
        assert_eq!(settings.github_login, None);
        assert_eq!(settings.ca_cert_file, None);
        let mut bad_url = all.to_vec();
        bad_url[1] = ("GRAFANA_URL", "ftp://grafana.local");
        assert!(
            crate::environment::SentinelSettings::from_process(process(&bad_url))
                .unwrap_err()
                .starts_with("GRAFANA_URL:")
        );
        let mut bad_api = all.to_vec();
        bad_api.push(("SENTINEL_GITHUB_API", "https://user:pass@api.github.com"));
        assert!(
            crate::environment::SentinelSettings::from_process(process(&bad_api))
                .unwrap_err()
                .starts_with("SENTINEL_GITHUB_API:")
        );
        let mut bad_login = all.to_vec();
        bad_login.push(("SENTINEL_GITHUB_LOGIN", "a b"));
        assert!(
            crate::environment::SentinelSettings::from_process(process(&bad_login))
                .unwrap_err()
                .starts_with("SENTINEL_GITHUB_LOGIN:")
        );
        let not_unicode = |_: &str| Err(std::env::VarError::NotUnicode("\u{FFFD}".into()));
        assert_eq!(
            crate::environment::SentinelSettings::from_process(not_unicode).unwrap_err(),
            "SENTINEL_CONFIG: not UTF-8"
        );
        assert!(SENTINEL_KEYS.iter().all(|key| {
            !include_str!("../.env").lines().any(|line| line.starts_with(&format!("{key}=")))
        }));
    }

    #[test]
    fn sentinel_settings_validate_optional_mcp_and_model_groups() {
        let base = [
            ("SENTINEL_CONFIG", "/etc/sentinel/sentinel.toml"),
            ("GRAFANA_URL", "http://grafana.monitoring:3000"),
            ("GRAFANA_TOKEN_FILE", "/run/secrets/grafana"),
            ("GITHUB_TOKEN_FILE", "/run/secrets/github"),
        ];
        let defaults = crate::environment::SentinelSettings::from_process(process(&base)).unwrap();
        assert_eq!(defaults.mcp, None);
        assert_eq!(defaults.model, None);

        let mut with_mcp_and_model = base.to_vec();
        with_mcp_and_model.extend([
            ("GARIMPO_MCP_URL", "http://garimpo:8082/mcp/"),
            ("GARIMPO_MCP_TOKEN_FILE", "/run/secrets/mcp"),
            ("MODEL_API_KEY_FILE", "/run/secrets/model"),
            ("MODEL_NAME", "claude-sonnet-4-20250514"),
            ("SENTINEL_MODEL_STATE_FILE", "/var/lib/sentinel/model-calls.json"),
        ]);
        let parsed =
            crate::environment::SentinelSettings::from_process(process(&with_mcp_and_model))
                .unwrap();
        let mcp = parsed.mcp.unwrap();
        assert_eq!(mcp.url.to_string(), "http://garimpo:8082");
        assert_eq!(mcp.token_file, std::path::PathBuf::from("/run/secrets/mcp"));
        let model = parsed.model.unwrap();
        assert_eq!(model.provider, garimpo::sentinel::model::Provider::Anthropic);
        assert_eq!(model.api_url.to_string(), "https://api.anthropic.com");
        assert_eq!(model.model.as_str(), "claude-sonnet-4-20250514");
        assert_eq!(
            model.state_file,
            Some(std::path::PathBuf::from("/var/lib/sentinel/model-calls.json"))
        );

        let mut openai = base.to_vec();
        openai.extend([
            ("MODEL_API_KEY_FILE", "/run/secrets/model"),
            ("MODEL_NAME", "gpt-4o-mini"),
            ("MODEL_PROVIDER", "openai"),
        ]);
        let parsed_openai =
            crate::environment::SentinelSettings::from_process(process(&openai)).unwrap();
        let model = parsed_openai.model.unwrap();
        assert_eq!(model.provider, garimpo::sentinel::model::Provider::OpenAi);
        assert_eq!(model.api_url.to_string(), "https://api.openai.com");

        for (bad_extra, expected_prefix) in [
            (&[("GARIMPO_MCP_URL", "http://garimpo:8082")][..], "GARIMPO_MCP_TOKEN_FILE:"),
            (&[("GARIMPO_MCP_TOKEN_FILE", "/run/secrets/mcp")][..], "GARIMPO_MCP_URL:"),
            (&[("MODEL_API_KEY_FILE", "/run/secrets/model")][..], "MODEL_NAME:"),
            (&[("MODEL_NAME", "claude-sonnet-4-20250514")][..], "MODEL_NAME:"),
            (&[("MODEL_PROVIDER", "openai")][..], "MODEL_PROVIDER:"),
            (&[("MODEL_API_URL", "https://api.openai.com")][..], "MODEL_API_URL:"),
        ] {
            let mut env = base.to_vec();
            env.extend_from_slice(bad_extra);
            let error =
                crate::environment::SentinelSettings::from_process(process(&env)).unwrap_err();
            assert!(error.starts_with(expected_prefix), "{error}");
        }
    }

    #[test]
    fn cache_settings_require_dir_when_socket_is_set_and_accept_dir_alone() {
        let base_files = || files(include_str!("../.env"));

        let missing_dir = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: base_files(),
            process: process(&[
                ("DATABASE_URL", "postgres://localhost/garimpo"),
                ("CACHE_SOCKET", "127.0.0.1:8082"),
            ]),
        });
        assert_eq!(
            missing_dir.err().as_deref(),
            Some("CACHE_DIR: required when CACHE_SOCKET is set")
        );

        let dir_only = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: base_files(),
            process: process(&[
                ("DATABASE_URL", "postgres://localhost/garimpo"),
                ("CACHE_DIR", "/var/lib/garimpo/cache"),
            ]),
        })
        .unwrap();
        let cache = dir_only.cache.unwrap();
        assert_eq!(cache.socket, None);
        let gib = 1024 * 1024 * 1024;
        assert_eq!(
            cache.retention,
            garimpo::cache::retention::Policy::new(time::Duration::days(14), 100 * gib, 80 * gib)
                .unwrap()
        );
        let machines =
            garimpo::cache::retention::MachinePolicy::new(time::Duration::days(3), 10 * gib);
        assert_eq!(Some(cache.retention.machines()), machines);
        assert_eq!(cache.dir, std::path::PathBuf::from("/var/lib/garimpo/cache"));

        let both = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: base_files(),
            process: process(&[
                ("DATABASE_URL", "postgres://localhost/garimpo"),
                ("CACHE_SOCKET", "127.0.0.1:8082"),
                ("CACHE_DIR", "/var/lib/garimpo/cache"),
                ("CACHE_URL", "https://cache.example/"),
                ("CACHE_MAX_BYTES", "1234"),
                ("CACHE_TARGET_BYTES", "900"),
                ("CACHE_MAX_AGE_DAYS", "7"),
                ("CACHE_MACHINE_MAX_AGE_DAYS", "2"),
                ("CACHE_MACHINE_MAX_BYTES", "500"),
            ]),
        })
        .unwrap();
        let cache = both.cache.unwrap();
        assert_eq!(cache.url.as_deref(), Some("https://cache.example"));
        assert_eq!(
            cache.retention,
            garimpo::cache::retention::Policy::new(time::Duration::days(7), 1234, 900)
                .unwrap()
                .with_machines(
                    garimpo::cache::retention::MachinePolicy::new(time::Duration::days(2), 500)
                        .unwrap()
                )
                .unwrap()
        );
        assert_eq!(cache.socket, Some("127.0.0.1:8082".parse().unwrap()));
        assert_eq!(cache.dir, std::path::PathBuf::from("/var/lib/garimpo/cache"));
    }

    #[test]
    fn cache_settings_reject_invalid_origins_and_limits() {
        for (name, value) in [
            ("CACHE_URL", "file:///tmp/cache"),
            ("CACHE_URL", "https://:8082"),
            ("CACHE_URL", "https://cache.example:65536"),
            ("CACHE_URL", "https://cache.example:bad"),
            ("CACHE_URL", "https://user:password@cache.example"),
            ("CACHE_URL", "https://cache.example/path"),
            ("CACHE_URL", "https://cache.example?trusted=1"),
            ("CACHE_MAX_BYTES", "0"),
            ("CACHE_TARGET_BYTES", "-1"),
            ("CACHE_TARGET_BYTES", "107374182400"),
            ("CACHE_MAX_BYTES", "9223372036854775808"),
            ("CACHE_MAX_AGE_DAYS", "0"),
            ("CACHE_MACHINE_MAX_AGE_DAYS", "0"),
            ("CACHE_MACHINE_MAX_AGE_DAYS", "15"),
            ("CACHE_MACHINE_MAX_BYTES", "0"),
            ("CACHE_MACHINE_MAX_BYTES", "-1"),
            ("CACHE_MACHINE_MAX_BYTES", "9223372036854775808"),
        ] {
            let result = crate::environment::Settings::from_sources(crate::environment::Sources {
                files: files(include_str!("../.env")),
                process: process(&[
                    ("DATABASE_URL", "postgres://localhost/garimpo"),
                    ("CACHE_SOCKET", "127.0.0.1:8082"),
                    ("CACHE_DIR", "/var/lib/garimpo/cache"),
                    (name, value),
                ]),
            });
            assert!(result.err().unwrap().contains(name));
        }
    }

    #[test]
    fn server_sentinel_settings_stay_absent_by_default_and_fail_closed_when_partial() {
        let base_files = || files(include_str!("../.env"));

        let default_settings =
            crate::environment::Settings::from_sources(crate::environment::Sources {
                files: base_files(),
                process: process(&[
                    ("DATABASE_URL", "postgres://localhost/garimpo"),
                    ("SSL_CERT_FILE", "/etc/ssl/certs/ca-certificates.crt"),
                ]),
            })
            .unwrap();
        assert!(default_settings.sentinel.is_none());
        assert!(default_settings.grafana_webhook_secret.is_none());

        let secret_only = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: base_files(),
            process: process(&[
                ("DATABASE_URL", "postgres://localhost/garimpo"),
                ("GRAFANA_WEBHOOK_SECRET", "test-key"),
            ]),
        });
        assert_eq!(
            secret_only.err().as_deref(),
            Some("GRAFANA_WEBHOOK_SECRET requires SENTINEL_CONFIG")
        );

        let partial = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: base_files(),
            process: process(&[
                ("DATABASE_URL", "postgres://localhost/garimpo"),
                ("GRAFANA_URL", "https://grafana.example"),
            ]),
        });
        assert_eq!(partial.err().as_deref(), Some("SENTINEL_CONFIG: not set"));

        let complete = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: base_files(),
            process: process(&[
                ("DATABASE_URL", "postgres://localhost/garimpo"),
                ("SENTINEL_CONFIG", "/etc/garimpo/sentinel.toml"),
                ("GRAFANA_WEBHOOK_SECRET", "test-key"),
                ("GRAFANA_URL", "https://grafana.example"),
                ("GRAFANA_TOKEN_FILE", "/run/secrets/grafana"),
                ("GITHUB_TOKEN_FILE", "/run/secrets/github"),
            ]),
        })
        .unwrap();
        assert!(complete.sentinel.is_some());
        assert_eq!(complete.grafana_webhook_secret.unwrap().expose().expose(), b"test-key");
    }

    #[test]
    fn console_url_defaults_to_origin_without_probe_and_probes_when_explicit() {
        let base_files = || files(include_str!("../.env"));
        let db = ("DATABASE_URL", "postgres://localhost/garimpo");

        let defaulted = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: base_files(),
            process: process(&[db]),
        })
        .unwrap();
        assert_eq!(defaulted.console_url.as_str(), "http://localhost");
        assert_eq!(defaulted.console_probe, crate::environment::ConsoleProbe::Skip);

        let explicit = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: base_files(),
            process: process(&[db, ("GARIMPO_CONSOLE_URL", "https://garimpo.tail174781.ts.net/")]),
        })
        .unwrap();
        assert_eq!(explicit.console_url.as_str(), "https://garimpo.tail174781.ts.net");
        assert_eq!(explicit.console_probe, crate::environment::ConsoleProbe::Verify);

        let skipped = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: base_files(),
            process: process(&[
                db,
                ("GARIMPO_CONSOLE_URL", "https://garimpo.tail174781.ts.net"),
                ("GARIMPO_SKIP_CONSOLE_PROBE", "1"),
            ]),
        })
        .unwrap();
        assert_eq!(skipped.console_probe, crate::environment::ConsoleProbe::Skip);

        let forced = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: base_files(),
            process: process(&[db, ("GARIMPO_SKIP_CONSOLE_PROBE", "false")]),
        })
        .unwrap();
        assert_eq!(forced.console_probe, crate::environment::ConsoleProbe::Verify);

        let bad_port = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: base_files(),
            process: process(&[db, ("GARIMPO_CONSOLE_URL", "https://garimpo.example:99999")]),
        })
        .err()
        .unwrap();
        assert!(bad_port.starts_with("GARIMPO_CONSOLE_URL="), "{bad_port}");

        let bad_flag = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: base_files(),
            process: process(&[db, ("GARIMPO_SKIP_CONSOLE_PROBE", "maybe")]),
        })
        .err()
        .unwrap();
        assert_eq!(bad_flag, "GARIMPO_SKIP_CONSOLE_PROBE=maybe: expected 1, 0, true, or false");

        let empty_flag = crate::environment::Settings::from_sources(crate::environment::Sources {
            files: base_files(),
            process: process(&[db, ("GARIMPO_SKIP_CONSOLE_PROBE", "")]),
        })
        .err()
        .unwrap();
        assert_eq!(empty_flag, "GARIMPO_SKIP_CONSOLE_PROBE: empty");
    }
}
