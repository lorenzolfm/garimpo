#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct ConsoleUrl(String);

impl ConsoleUrl {
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        let trimmed = value.trim_end_matches('/');
        if trimmed.len() > 512 {
            return Err("a console URL is at most 512 bytes");
        }
        let rest = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))
            .ok_or("a console URL starts with https:// or http://")?;
        let host = rest.split('/').next().unwrap_or_default();
        if host.is_empty() || host.starts_with(':') || host.ends_with(':') {
            return Err("a console URL names a host");
        }
        if trimmed.chars().any(|character| {
            character.is_whitespace()
                || character.is_control()
                || crate::text::is_invisible(character)
                || "?#@\"'<>\\`()".contains(character)
        }) {
            return Err("a console URL holds no query, fragment, credentials or spaces");
        }
        Ok(Self(trimmed.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn join(&self, path: &str) -> String {
        if path.starts_with('/') {
            format!("{}{path}", self.0)
        } else {
            format!("{}/{path}", self.0)
        }
    }

    #[must_use]
    pub fn run(&self, run_id: impl std::fmt::Display) -> String {
        format!("{}/runs/{run_id}", self.0)
    }

    #[must_use]
    pub fn machines(&self) -> String {
        format!("{}/machines", self.0)
    }

    #[must_use]
    pub fn inbox_probe(&self) -> String {
        format!("{}/inbox", self.0)
    }
}

impl std::fmt::Display for ConsoleUrl {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::str::FromStr for ConsoleUrl {
    type Err = &'static str;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Self::parse(raw)
    }
}
