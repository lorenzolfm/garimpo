pub const ACCEPT: &str = "application/json";
pub const ANTHROPIC_API: &str = "https://api.anthropic.com";
pub const ANTHROPIC_VERSION: &str = "2023-06-01";
pub const OPENAI_API: &str = "https://api.openai.com";
pub const MAX_TOKENS: u32 = 6_144;
pub const TIMEOUT: std::time::Duration = std::time::Duration::from_mins(1);
pub const MODEL_NAME_MAX_LEN: usize = 128;

const ANTHROPIC_PATH: &str = "/v1/messages";
const OPENAI_PATH: &str = "/v1/chat/completions";

const _: () = assert!(MAX_TOKENS > 0);
const _: () = assert!(!TIMEOUT.is_zero());
const _: () = assert!(MODEL_NAME_MAX_LEN > 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Anthropic,
    OpenAi,
}

impl Provider {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "anthropic" => Ok(Self::Anthropic),
            "openai" => Ok(Self::OpenAi),
            _ => Err("must be 'anthropic' or 'openai'"),
        }
    }

    #[must_use]
    pub fn default_api_url(self) -> crate::github::client::ApiBaseUrl {
        let raw = match self {
            Self::Anthropic => ANTHROPIC_API,
            Self::OpenAi => OPENAI_API,
        };
        raw.parse().unwrap_or_else(|error| unreachable!("default model API URL is valid: {error}"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelName(String);

impl ModelName {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > MODEL_NAME_MAX_LEN {
            return Err("must be 1..=128 characters");
        }
        if !trimmed.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err("must hold only printable ASCII characters without spaces");
        }
        Ok(Self(trimmed.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug)]
pub enum Error {
    Http(crate::sentinel::http::Error),
    Json { message: String },
    EmptyResponse,
    Explain(sentinel::explain::ExplainError),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Http(error) => write!(formatter, "model: {error}"),
            Self::Json { message } => write!(formatter, "model: response JSON: {message}"),
            Self::EmptyResponse => formatter.write_str("model: response held no text"),
            Self::Explain(error) => write!(formatter, "model: {error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<crate::sentinel::http::Error> for Error {
    fn from(error: crate::sentinel::http::Error) -> Self {
        Self::Http(error)
    }
}

impl From<sentinel::explain::ExplainError> for Error {
    fn from(error: sentinel::explain::ExplainError) -> Self {
        Self::Explain(error)
    }
}

#[derive(serde::Deserialize)]
struct AnthropicResponse {
    #[serde(default)]
    content: Vec<AnthropicBlock>,
}

#[derive(serde::Deserialize)]
struct AnthropicBlock {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: String,
}

#[derive(serde::Deserialize)]
struct OpenAiResponse {
    #[serde(default)]
    choices: Vec<OpenAiChoice>,
}

#[derive(serde::Deserialize)]
struct OpenAiChoice {
    #[serde(default)]
    message: Option<OpenAiMessage>,
}

#[derive(serde::Deserialize)]
struct OpenAiMessage {
    #[serde(default)]
    content: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Model {
    client: crate::sentinel::http::Client,
    provider: Provider,
    name: ModelName,
}

impl Model {
    pub fn build(
        endpoint: crate::github::client::ApiBaseUrl,
        ca_cert_file: Option<&std::path::Path>,
        token: crate::sentinel::http::Token,
        provider: Provider,
        name: ModelName,
    ) -> Result<Self, crate::sentinel::http::Error> {
        let mut tls = crate::github::client::SharedTls::new(ca_cert_file);
        Self::build_with_tls(endpoint, &mut tls, token, provider, name)
    }

    pub fn build_with_tls(
        endpoint: crate::github::client::ApiBaseUrl,
        tls: &mut crate::github::client::SharedTls,
        token: crate::sentinel::http::Token,
        provider: Provider,
        name: ModelName,
    ) -> Result<Self, crate::sentinel::http::Error> {
        let mut client = crate::sentinel::http::Client::bounded(
            endpoint,
            tls,
            token,
            ACCEPT,
            crate::sentinel::http::Limits { timeout: TIMEOUT, ..Default::default() },
        )?;
        if provider == Provider::Anthropic {
            client = client
                .with_auth_header("x-api-key")
                .with_header("anthropic-version", ANTHROPIC_VERSION);
        }
        Ok(Self { client, provider, name })
    }

    pub async fn explain(
        &self,
        packet: &sentinel::explain::EvidencePacket,
        allowed_hosts: &sentinel::explain::AllowedHosts,
    ) -> Result<sentinel::explain::Explanation, Error> {
        let user_prompt = packet.user_prompt();
        assert_ne!(user_prompt, "");
        let (path, request_body) = match self.provider {
            Provider::Anthropic => (
                ANTHROPIC_PATH,
                serde_json::json!({
                    "model": self.name.as_str(),
                    "max_tokens": MAX_TOKENS,
                    "temperature": 0,
                    "system": sentinel::explain::SYSTEM_PROMPT,
                    "messages": [{
                        "role": "user",
                        "content": user_prompt,
                    }],
                }),
            ),
            Provider::OpenAi => (
                OPENAI_PATH,
                serde_json::json!({
                    "model": self.name.as_str(),
                    "max_tokens": MAX_TOKENS,
                    "temperature": 0,
                    "response_format": { "type": "json_object" },
                    "messages": [
                        {
                            "role": "system",
                            "content": sentinel::explain::SYSTEM_PROMPT,
                        },
                        {
                            "role": "user",
                            "content": user_prompt,
                        },
                    ],
                }),
            ),
        };
        let response = self.client.json(http::Method::POST, path, &request_body).await?;
        let text = match self.provider {
            Provider::Anthropic => extract_anthropic_text(&response.body)?,
            Provider::OpenAi => extract_openai_text(&response.body)?,
        };
        if text.trim().is_empty() {
            return Err(Error::EmptyResponse);
        }
        Ok(sentinel::explain::parse_and_sanitize(&text, allowed_hosts, packet.evidence_to_cite())?)
    }
}

fn extract_anthropic_text(body: &[u8]) -> Result<String, Error> {
    let parsed: AnthropicResponse =
        serde_json::from_slice(body).map_err(|error| Error::Json { message: error.to_string() })?;
    let mut text = String::new();
    for block in parsed.content {
        if block.kind == "text" {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&block.text);
        }
    }
    Ok(text)
}

fn extract_openai_text(body: &[u8]) -> Result<String, Error> {
    let parsed: OpenAiResponse =
        serde_json::from_slice(body).map_err(|error| Error::Json { message: error.to_string() })?;
    let text = parsed
        .choices
        .into_iter()
        .find_map(|choice| choice.message.and_then(|message| message.content))
        .unwrap_or_default();
    Ok(text)
}
