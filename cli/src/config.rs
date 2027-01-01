const TOKEN_BYTES_MAX: usize = 4096;

#[derive(Default, Clone, PartialEq, Eq)]
pub struct EnvVars {
    pub server: Option<String>,
    pub token: Option<String>,
    pub profile: Option<String>,
    pub config: Option<std::path::PathBuf>,
    pub xdg_config_home: Option<std::path::PathBuf>,
    pub ca_file: Option<std::path::PathBuf>,
    pub home: Option<std::path::PathBuf>,
    pub user: Option<String>,
}

impl EnvVars {
    #[must_use]
    pub fn from_process() -> Self {
        Self {
            server: read_env_non_empty("GARIMPO_SERVER"),
            token: read_env_non_empty("GARIMPO_TOKEN"),
            profile: read_env_non_empty("GARIMPO_PROFILE"),
            config: read_env_path("GARIMPO_CONFIG"),
            xdg_config_home: read_env_path("XDG_CONFIG_HOME"),
            ca_file: read_env_path("SSL_CERT_FILE"),
            home: read_env_path("HOME"),
            user: read_env_non_empty("USER"),
        }
    }
}

fn read_env_non_empty(name: &str) -> Option<String> {
    #[expect(
        clippy::disallowed_methods,
        reason = "garimpo-cli reads client configuration env vars once at startup"
    )]
    let value = std::env::var(name).ok()?;
    let trimmed = value.trim();
    if trimmed.is_empty() { None } else { Some(trimmed.to_owned()) }
}

fn read_env_path(name: &str) -> Option<std::path::PathBuf> {
    #[expect(
        clippy::disallowed_methods,
        reason = "garimpo-cli reads config path env vars once at startup"
    )]
    let value = std::env::var_os(name)?;
    if value.is_empty() { None } else { Some(std::path::PathBuf::from(value)) }
}

#[derive(Default, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigFile {
    pub default_profile: Option<String>,
    pub server: Option<String>,
    pub token: Option<String>,
    pub token_file: Option<std::path::PathBuf>,
    #[serde(default)]
    pub profiles: std::collections::BTreeMap<String, ProfileConfig>,
}

#[derive(Default, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileConfig {
    pub server: Option<String>,
    pub token: Option<String>,
    pub token_file: Option<std::path::PathBuf>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ResolvedConnection {
    pub server: tonic::codegen::http::Uri,
    pub ca_file: Option<std::path::PathBuf>,
    pub(crate) bearer_token: String,
}

impl std::fmt::Debug for ResolvedConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolvedConnection")
            .field("server", &self.server)
            .field("ca_file", &self.ca_file)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub enum ConfigError {
    ReadConfig(std::path::PathBuf, std::io::Error),
    ParseConfig(std::path::PathBuf),
    UnknownProfile { profile: String, path: std::path::PathBuf },
    ProfileWithoutConfig(String),
    MissingServer,
    MissingSession,
    InvalidServerUrl,
    ReadTokenFile(std::path::PathBuf, std::io::Error),
    InvalidToken(String),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ReadConfig(path, error) => {
                write!(f, "failed to read config file {}: {error}", path.display())
            },
            Self::ParseConfig(path) => {
                write!(f, "failed to parse config file {}", path.display())
            },
            Self::UnknownProfile { profile, path } => {
                write!(f, "profile {profile:?} not found in {}", path.display())
            },
            Self::ProfileWithoutConfig(profile) => {
                write!(
                    f,
                    "profile {profile:?} requested, but no config file was found; \
                     create ~/.config/garimpo/cli.toml or pass --config"
                )
            },
            Self::MissingServer => f.write_str(
                "missing remote server URL; pass --server <url>, set GARIMPO_SERVER, \
                 or configure a server in ~/.config/garimpo/cli.toml",
            ),
            Self::MissingSession => f.write_str(
                "missing admin session. Supply the garimpo_session cookie value from the web \
                 app with --token-file or GARIMPO_TOKEN. If web login is off, see docs/cli.md",
            ),
            Self::InvalidServerUrl => {
                write!(f, "expected an HTTP or HTTPS origin without credentials, path or query")
            },
            Self::ReadTokenFile(path, error) => {
                write!(f, "failed to read token file {}: {error}", path.display())
            },
            Self::InvalidToken(source) => {
                write!(
                    f,
                    "invalid bearer token from {source}: must be 1..={TOKEN_BYTES_MAX} \
                     printable ASCII bytes"
                )
            },
        }
    }
}

impl std::error::Error for ConfigError {}

#[must_use]
pub fn default_config_path(env: &EnvVars) -> Option<std::path::PathBuf> {
    if let Some(xdg) = env.xdg_config_home.as_ref().filter(|path| path.is_absolute()) {
        return Some(xdg.join("garimpo").join("cli.toml"));
    }
    env.home
        .as_ref()
        .filter(|path| path.is_absolute())
        .map(|home| home.join(".config").join("garimpo").join("cli.toml"))
}

pub fn resolve_connection(
    global: &crate::args::GlobalOptions,
    env: &EnvVars,
) -> Result<ResolvedConnection, ConfigError> {
    let explicit_config = global.config.clone().or_else(|| env.config.clone());
    let loaded_config = match explicit_config {
        Some(path) => {
            let parsed = load_config_file(&path)?;
            Some((path, parsed))
        },
        None => match default_config_path(env) {
            Some(path) => match load_config_file(&path) {
                Ok(config) => Some((path, config)),
                Err(ConfigError::ReadConfig(_, error))
                    if error.kind() == std::io::ErrorKind::NotFound =>
                {
                    None
                },
                Err(error) => return Err(error),
            },
            None => None,
        },
    };

    let requested_profile = global.profile.clone().or_else(|| env.profile.clone());
    let selected_profile = match (&loaded_config, requested_profile) {
        (Some((path, config)), Some(name)) => {
            let Some(profile) = config.profiles.get(&name) else {
                return Err(ConfigError::UnknownProfile { profile: name, path: path.clone() });
            };
            Some(profile)
        },
        (None, Some(name)) => return Err(ConfigError::ProfileWithoutConfig(name)),
        (Some((path, config)), None) => match config.default_profile.as_ref() {
            Some(name) => {
                let Some(profile) = config.profiles.get(name) else {
                    return Err(ConfigError::UnknownProfile {
                        profile: name.clone(),
                        path: path.clone(),
                    });
                };
                Some(profile)
            },
            None => None,
        },
        (None, None) => None,
    };

    let config_ref = loaded_config.as_ref().map(|(_, cfg)| cfg);

    let server = global
        .server
        .clone()
        .or_else(|| env.server.clone())
        .or_else(|| selected_profile.and_then(|p| p.server.clone()))
        .or_else(|| config_ref.and_then(|c| c.server.clone()))
        .ok_or(ConfigError::MissingServer)?;

    let server = validate_server_url(&server)?;
    let bearer_token = resolve_token(global, env, selected_profile, config_ref, &server)?;

    Ok(ResolvedConnection { server, bearer_token, ca_file: env.ca_file.clone() })
}

fn load_config_file(path: &std::path::Path) -> Result<ConfigFile, ConfigError> {
    let content = read_text(path, 1024 * 1024)
        .map_err(|error| ConfigError::ReadConfig(path.to_path_buf(), error))?;
    toml::from_str(&content).map_err(|_| ConfigError::ParseConfig(path.to_path_buf()))
}

fn validate_server_url(raw: &str) -> Result<tonic::codegen::http::Uri, ConfigError> {
    let raw = raw.trim();
    let uri =
        raw.parse::<tonic::codegen::http::Uri>().map_err(|_| ConfigError::InvalidServerUrl)?;
    if !matches!(uri.scheme_str(), Some("http" | "https"))
        || uri.host().is_none_or(str::is_empty)
        || raw.contains(['@', '#'])
        || uri.path() != "/"
        || uri.query().is_some()
    {
        return Err(ConfigError::InvalidServerUrl);
    }
    Ok(uri)
}

pub(crate) fn read_text(path: &std::path::Path, limit: u32) -> std::io::Result<String> {
    use std::io::Read as _;

    let mut text = String::new();
    std::fs::File::open(path)?.take(u64::from(limit) + 1).read_to_string(&mut text)?;
    if text.len() > usize::try_from(limit).unwrap_or(usize::MAX) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("file exceeds {limit} bytes"),
        ));
    }
    Ok(text)
}

fn resolve_token(
    global: &crate::args::GlobalOptions,
    env: &EnvVars,
    profile: Option<&ProfileConfig>,
    config: Option<&ConfigFile>,
    server: &tonic::codegen::http::Uri,
) -> Result<String, ConfigError> {
    if let Some(path) = global.token_file.as_ref() {
        return read_token_file(path);
    }
    let matches_server = |url: &str| validate_server_url(url).as_ref().ok() == Some(server);
    if let Some(raw) = env.token.as_ref()
        && env.server.as_deref().is_none_or(matches_server)
    {
        return validate_token(raw, "GARIMPO_TOKEN");
    }
    let root_server = config.and_then(|root| root.server.as_deref());
    if let Some(profile) = profile
        && profile.server.as_deref().or(root_server).is_some_and(matches_server)
    {
        if let Some(path) = profile.token_file.as_ref() {
            return read_token_file(path);
        }
        if let Some(raw) = profile.token.as_ref() {
            return validate_token(raw, "profile token");
        }
    }
    if let Some(config) = config
        && root_server.is_some_and(matches_server)
    {
        if let Some(path) = config.token_file.as_ref() {
            return read_token_file(path);
        }
        if let Some(raw) = config.token.as_ref() {
            return validate_token(raw, "config token");
        }
    }
    Err(ConfigError::MissingSession)
}

fn read_token_file(path: &std::path::Path) -> Result<String, ConfigError> {
    let content = read_text(path, 4096 + 2)
        .map_err(|error| ConfigError::ReadTokenFile(path.to_path_buf(), error))?;
    validate_token(&content, &path.display().to_string())
}

fn validate_token(raw: &str, source: &str) -> Result<String, ConfigError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > TOKEN_BYTES_MAX
        || !trimmed.bytes().all(|byte| byte.is_ascii_graphic())
    {
        return Err(ConfigError::InvalidToken(source.to_owned()));
    }
    Ok(trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    static TEMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    fn temp_path(name: &str) -> std::path::PathBuf {
        let seq = TEMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::env::temp_dir().join(format!("garimpo-cli-cfg-{}-{seq}-{name}", std::process::id()))
    }

    #[test]
    fn precedence_prefers_cli_over_env_over_profile_over_root() {
        let config_path = temp_path("cli.toml");
        let token_path = temp_path("token");
        std::fs::write(&token_path, "cli-token\n").unwrap();
        std::fs::write(
            &config_path,
            "default_profile = \"prod\"\n\
             server = \"http://root:50051\"\n\
             token = \"root-token\"\n\
             [profiles.prod]\n\
             server = \"http://prod:50051\"\n\
             token = \"prod-token\"\n\
             [profiles.staging]\n\
             server = \"http://staging:50051\"\n",
        )
        .unwrap();

        let env = crate::config::EnvVars {
            config: Some(config_path.clone()),
            ..crate::config::EnvVars::default()
        };
        let resolved =
            crate::config::resolve_connection(&crate::args::GlobalOptions::default(), &env)
                .unwrap();
        assert_eq!(resolved.server, "http://prod:50051");
        assert_eq!(resolved.bearer_token, "prod-token");
        assert!(!format!("{resolved:?}").contains("prod-token"));

        let staging = crate::args::GlobalOptions {
            profile: Some("staging".to_owned()),
            ..crate::args::GlobalOptions::default()
        };
        assert!(matches!(
            crate::config::resolve_connection(&staging, &env),
            Err(crate::config::ConfigError::MissingSession)
        ));

        let other = crate::args::GlobalOptions {
            server: Some("http://other:50051".to_owned()),
            ..crate::args::GlobalOptions::default()
        };
        assert!(matches!(
            crate::config::resolve_connection(&other, &env),
            Err(crate::config::ConfigError::MissingSession)
        ));

        let env_override = crate::config::EnvVars {
            server: Some("http://env:50051".to_owned()),
            token: Some("env-token".to_owned()),
            profile: Some("staging".to_owned()),
            config: Some(config_path.clone()),
            ..crate::config::EnvVars::default()
        };
        let resolved_env = crate::config::resolve_connection(
            &crate::args::GlobalOptions::default(),
            &env_override,
        )
        .unwrap();
        assert_eq!(resolved_env.server, "http://env:50051");
        assert_eq!(resolved_env.bearer_token, "env-token");

        assert!(matches!(
            crate::config::resolve_connection(&other, &env_override),
            Err(crate::config::ConfigError::MissingSession)
        ));

        let cli_override = crate::args::GlobalOptions {
            server: Some("http://cli:50051".to_owned()),
            token_file: Some(token_path.clone()),
            ..crate::args::GlobalOptions::default()
        };
        let resolved_cli = crate::config::resolve_connection(&cli_override, &env_override).unwrap();
        assert_eq!(resolved_cli.server, "http://cli:50051");
        assert_eq!(resolved_cli.bearer_token, "cli-token");

        drop(std::fs::remove_file(&config_path));
        drop(std::fs::remove_file(&token_path));
    }

    #[test]
    fn rejects_unknown_profile() {
        let config_path = temp_path("unknown-profile.toml");
        std::fs::write(&config_path, "server = \"http://localhost:50051\"\n").unwrap();
        let global = crate::args::GlobalOptions {
            profile: Some("missing".to_owned()),
            config: Some(config_path.clone()),
            ..crate::args::GlobalOptions::default()
        };
        let err = crate::config::resolve_connection(&global, &crate::config::EnvVars::default())
            .unwrap_err();
        assert!(matches!(err, crate::config::ConfigError::UnknownProfile { .. }));
        drop(std::fs::remove_file(&config_path));
    }

    #[test]
    fn only_accepts_server_origins_and_keeps_secrets_out_of_errors() {
        for raw in ["https://", "http://user:secret@host", "https://host/path", "http://host?q"] {
            let error = super::validate_server_url(raw).unwrap_err();
            assert!(!error.to_string().contains("secret"));
        }
        assert!(super::validate_server_url("https://host:443/").is_ok());
        let path = temp_path("invalid.toml");
        std::fs::write(&path, "token = 'secret' invalid").unwrap();
        let error = super::load_config_file(&path).err().unwrap();
        assert!(!error.to_string().contains("secret"));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn token_file_has_a_hard_limit_including_line_ending() {
        let path = temp_path("bounded-token");
        let token = "x".repeat(super::TOKEN_BYTES_MAX);
        std::fs::write(&path, format!("{token}\r\n")).unwrap();
        assert_eq!(super::read_token_file(&path).unwrap(), token);
        std::fs::write(&path, format!("{token}   ")).unwrap();
        assert!(super::read_token_file(&path).is_err());
        std::fs::remove_file(path).unwrap();
    }
}
