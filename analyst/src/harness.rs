pub const MODEL_BYTES_MAX: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelName(String);

impl ModelName {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        if raw.is_empty()
            || raw.len() > MODEL_BYTES_MAX
            || !raw.starts_with(|first: char| first.is_ascii_alphanumeric())
            || !raw.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"[]._:-".contains(&byte))
        {
            return Err("must be a model name of 1..=64 bytes");
        }
        assert_ne!(raw, "");
        assert!(raw.len() <= MODEL_BYTES_MAX);
        Ok(Self(raw.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }
}

impl std::fmt::Display for ModelName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

pub type Running<'a> = std::pin::Pin<Box<dyn Future<Output = Outcome> + Send + 'a>>;

pub trait Harness: Send + Sync {
    fn name(&self) -> &'static str;

    fn run<'a>(
        &'a self,
        ask: &'a Ask<'a>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> Running<'a>;
}

pub struct Ask<'a> {
    pub prompt: &'a str,
    pub images: &'a [Image],
    pub result_schema_json: &'a str,
    pub mcp_url: &'a str,
    pub mcp_token: &'a str,
    pub turns_max: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub label: String,
    pub webp: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Answered { result_json: String, usage: Usage, pause: Option<std::time::Duration> },
    InvalidAnswer { usage: Usage },
    Failed { usage: Option<Usage> },
    Paused { why: Pause, lasts: std::time::Duration },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Usage {
    pub model: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_microusd: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    UsageLimit,
    SignedOut,
    NotASubscription,
    NotInstalled,
    ProviderDown,
}

impl std::fmt::Display for Pause {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::UsageLimit => "its subscription reached a usage limit",
            Self::SignedOut => "it isn't signed in",
            Self::NotASubscription => "it would bill an API key or another provider",
            Self::NotInstalled => "it didn't start",
            Self::ProviderDown => "its provider is down",
        })
    }
}

const INHERITED: [&str; 10] = [
    "HOME",
    "PATH",
    "USER",
    "LOGNAME",
    "LANG",
    "LC_ALL",
    "TMPDIR",
    "CLAUDE_CONFIG_DIR",
    "SSL_CERT_FILE",
    "NIX_SSL_CERT_FILE",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Environment(std::collections::BTreeMap<&'static str, std::ffi::OsString>);

impl Environment {
    #[must_use]
    pub fn of_this_process() -> Option<Self> {
        #[expect(
            clippy::disallowed_methods,
            reason = "garimpo-analyst reads what a harness inherits once at startup"
        )]
        Self::from_lookup(std::env::var_os)
    }

    #[must_use]
    pub fn from_lookup(
        lookup: impl Fn(&'static str) -> Option<std::ffi::OsString>,
    ) -> Option<Self> {
        let inherited: std::collections::BTreeMap<_, _> = INHERITED
            .into_iter()
            .filter_map(|name| lookup(name).map(|value| (name, value)))
            .filter(|(_, value)| !value.is_empty())
            .collect();
        inherited.contains_key("HOME").then_some(Self(inherited))
    }

    pub(crate) fn apply(&self, command: &mut tokio::process::Command) {
        command.env_clear();
        command.envs(&self.0);
    }

    pub(crate) fn apply_away_from_home(
        &self,
        command: &mut tokio::process::Command,
        home: &std::path::Path,
    ) {
        self.apply(command);
        command.env_remove("CLAUDE_CONFIG_DIR").env("HOME", home);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_harness_inherits_no_key_and_needs_a_home() {
        let all = |name: &'static str| Some(std::ffi::OsString::from(name));
        let environment = crate::harness::Environment::from_lookup(all).unwrap();
        let names: Vec<&str> = environment.0.keys().copied().collect();
        assert_eq!(names.len(), crate::harness::INHERITED.len());
        for secret in ["KEY", "TOKEN", "SECRET", "BASE_URL"] {
            assert!(!names.iter().any(|name| name.contains(secret)), "{names:?}");
        }
        assert_eq!(crate::harness::Environment::from_lookup(|_| None), None);
    }

    #[test]
    fn model_name_matches_database_domain_rules() {
        for good in ["sonnet", "claude-sonnet-4-20250514", "claude-sonnet-5-5[1m]", "gpt-4.1"] {
            let parsed = crate::harness::ModelName::parse(good).unwrap();
            assert_eq!(parsed.as_str(), good);
        }
        for bad in ["", "-sonnet", "[1m]", "a b", "gpt-4\n", &"a".repeat(65)] {
            assert!(crate::harness::ModelName::parse(bad).is_err(), "{bad:?}");
        }
    }
}
