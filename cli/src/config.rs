const TOKEN_BYTES_MAX: usize = 4096;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct EnvVars {
    pub server: Option<String>,
    pub token: Option<String>,
    pub profile: Option<String>,
    pub config: Option<std::path::PathBuf>,
    pub xdg_config_home: Option<std::path::PathBuf>,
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

#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigFile {
    pub default_profile: Option<String>,
    pub server: Option<String>,
    pub token: Option<String>,
    pub token_file: Option<std::path::PathBuf>,
    #[serde(default)]
    pub profiles: std::collections::BTreeMap<String, ProfileConfig>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileConfig {
    pub server: Option<String>,
    pub token: Option<String>,
    pub token_file: Option<std::path::PathBuf>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ResolvedConnection {
    pub server: String,
    pub bearer_token: Option<String>,
}

impl std::fmt::Debug for ResolvedConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolvedConnection")
            .field("server", &self.server)
            .field("has_bearer_token", &self.bearer_token.is_some())
            .finish()
    }
}

#[derive(Debug)]
pub enum ConfigError {
    ReadConfig(std::path::PathBuf, std::io::Error),
    ParseConfig(std::path::PathBuf, toml::de::Error),
    UnknownProfile { profile: String, path: std::path::PathBuf },
    ProfileWithoutConfig(String),
    MissingServer,
    InvalidServerUrl(String),
    ReadTokenFile(std::path::PathBuf, std::io::Error),
    InvalidToken(String),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ReadConfig(path, error) => {
                write!(f, "failed to read config file {}: {error}", path.display())
            },
            Self::ParseConfig(path, error) => {
                write!(f, "failed to parse config file {}: {error}", path.display())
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
            Self::InvalidServerUrl(url) => {
                write!(f, "invalid server URL {url:?}; expected http:// or https:// URL")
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
    if let Some(xdg) = env.xdg_config_home.as_ref() {
        return Some(xdg.join("garimpo").join("cli.toml"));
    }
    env.home.as_ref().map(|home| home.join(".config").join("garimpo").join("cli.toml"))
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
            Some(path) if path.exists() => Some((path.clone(), load_config_file(&path)?)),
            _ => None,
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
    let bearer_token = resolve_token(global, env, selected_profile, config_ref)?;

    Ok(ResolvedConnection { server, bearer_token })
}

fn load_config_file(path: &std::path::Path) -> Result<ConfigFile, ConfigError> {
    let content = std::fs::read_to_string(path)
        .map_err(|error| ConfigError::ReadConfig(path.to_path_buf(), error))?;
    toml::from_str(&content).map_err(|error| ConfigError::ParseConfig(path.to_path_buf(), error))
}

fn validate_server_url(raw: &str) -> Result<String, ConfigError> {
    let trimmed = raw.trim();
    let has_scheme = trimmed.starts_with("http://") || trimmed.starts_with("https://");
    if !has_scheme || trimmed.len() <= "http://".len() {
        return Err(ConfigError::InvalidServerUrl(raw.to_owned()));
    }
    Ok(trimmed.to_owned())
}

fn resolve_token(
    global: &crate::args::GlobalOptions,
    env: &EnvVars,
    profile: Option<&ProfileConfig>,
    config: Option<&ConfigFile>,
) -> Result<Option<String>, ConfigError> {
    if let Some(path) = global.token_file.as_ref() {
        return read_token_file(path).map(Some);
    }
    if let Some(raw) = env.token.as_ref() {
        return validate_token(raw, "GARIMPO_TOKEN").map(Some);
    }
    if let Some(profile) = profile {
        if let Some(path) = profile.token_file.as_ref() {
            return read_token_file(path).map(Some);
        }
        if let Some(raw) = profile.token.as_ref() {
            return validate_token(raw, "profile token").map(Some);
        }
    }
    if let Some(config) = config {
        if let Some(path) = config.token_file.as_ref() {
            return read_token_file(path).map(Some);
        }
        if let Some(raw) = config.token.as_ref() {
            return validate_token(raw, "config token").map(Some);
        }
    }
    Ok(None)
}

fn read_token_file(path: &std::path::Path) -> Result<String, ConfigError> {
    let content = std::fs::read_to_string(path)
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
        assert_eq!(resolved.bearer_token.as_deref(), Some("prod-token"));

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
        assert_eq!(resolved_env.bearer_token.as_deref(), Some("env-token"));

        let cli_override = crate::args::GlobalOptions {
            server: Some("http://cli:50051".to_owned()),
            token_file: Some(token_path.clone()),
            ..crate::args::GlobalOptions::default()
        };
        let resolved_cli = crate::config::resolve_connection(&cli_override, &env_override).unwrap();
        assert_eq!(resolved_cli.server, "http://cli:50051");
        assert_eq!(resolved_cli.bearer_token.as_deref(), Some("cli-token"));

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
}
