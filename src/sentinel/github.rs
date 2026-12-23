pub const API: &str = crate::github::client::DEFAULT_API_BASE_URL;
pub const ACCEPT: &str = crate::github::client::GITHUB_ACCEPT;
pub const API_VERSION: &str = crate::github::client::GITHUB_API_VERSION;
pub const PER_PAGE: usize = 100;
pub const PAGES_MAX: usize = sentinel::ledger::ENTRIES_MAX / PER_PAGE;

const _: () = assert!(PAGES_MAX > 0);

#[derive(Debug)]
pub enum Error {
    Http(crate::sentinel::http::Error),
    Json { what: &'static str, message: String },
    Time { value: String },
    TooMany { repo: String },
}

impl Error {
    #[must_use]
    pub const fn is_permanent_write_error(&self) -> bool {
        matches!(
            self,
            Self::Http(crate::sentinel::http::Error::Status {
                status: http::StatusCode::BAD_REQUEST
                    | http::StatusCode::NOT_FOUND
                    | http::StatusCode::GONE
                    | http::StatusCode::UNPROCESSABLE_ENTITY,
                ..
            })
        )
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Http(error) => write!(formatter, "github: {error}"),
            Self::Json { what, message } => write!(formatter, "github: {what}: {message}"),
            Self::Time { value } => write!(formatter, "github: {value:?} is not an RFC 3339 time"),
            Self::TooMany { repo } => write!(
                formatter,
                "github: {repo} holds more than {} sentinel issues",
                sentinel::ledger::ENTRIES_MAX
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<crate::sentinel::http::Error> for Error {
    fn from(error: crate::sentinel::http::Error) -> Self {
        Self::Http(error)
    }
}

#[derive(serde::Deserialize)]
struct User {
    login: String,
}

#[derive(serde::Deserialize)]
struct Label {
    name: String,
}

#[derive(serde::Deserialize)]
struct Issue {
    number: u64,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    user: Option<User>,
    #[serde(default)]
    labels: Vec<Label>,
    state: String,
    #[serde(default)]
    state_reason: Option<String>,
    created_at: String,
    updated_at: String,
    #[serde(default)]
    pull_request: Option<serde_json::Value>,
}

#[derive(serde::Deserialize)]
struct Repository {
    private: bool,
}

#[derive(serde::Deserialize)]
struct Created {
    number: u64,
    html_url: String,
}

#[derive(serde::Deserialize)]
struct Commented {
    html_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Posted {
    pub number: u64,
    pub url: String,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Skips {
    pub foreign: usize,
    pub unmarked: usize,
}

fn decode<T: serde::de::DeserializeOwned>(what: &'static str, body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|error| Error::Json { what, message: error.to_string() })
}

fn timestamp(value: &str) -> Result<time::OffsetDateTime, Error> {
    time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339)
        .map_err(|_| Error::Time { value: value.to_owned() })
}

fn issues_path(repo: &sentinel::config::Repo) -> String {
    format!("/repos/{}/{}/issues", repo.owner(), repo.name())
}

#[derive(Debug, Clone)]
pub struct GitHub {
    client: crate::sentinel::http::Client,
}

impl GitHub {
    #[must_use]
    pub const fn new(client: crate::sentinel::http::Client) -> Self {
        Self { client }
    }

    #[must_use]
    pub fn with_timeout(&self, timeout: std::time::Duration) -> Self {
        Self { client: self.client.clone().with_timeout(timeout) }
    }

    pub async fn login(&self) -> Result<String, Error> {
        let response = self.client.get("/user").await?;
        let login = decode::<User>("user", &response.body)?.login;
        if login.is_empty()
            || login.len() > 64
            || login.chars().any(|character| character.is_whitespace() || character.is_control())
        {
            return Err(Error::Json {
                what: "user",
                message: "login must be 1..=64 visible characters".to_owned(),
            });
        }
        Ok(login)
    }

    pub async fn ledger(
        &self,
        repo: &sentinel::config::Repo,
        own_login: &str,
    ) -> Result<(Vec<sentinel::ledger::LedgerEntry>, Skips), Error> {
        let mut entries = Vec::new();
        let mut skips = Skips::default();
        for page in 1..=PAGES_MAX {
            let query = crate::sentinel::http::query(&[
                ("labels", sentinel::ledger::LABEL),
                ("state", "all"),
                ("per_page", &PER_PAGE.to_string()),
                ("page", &page.to_string()),
            ]);
            let response = self.client.get(&format!("{}?{query}", issues_path(repo))).await?;
            let issues: Vec<Issue> = decode("issues", &response.body)?;
            let count = issues.len();
            for issue in &issues {
                let snapshot = sentinel::ledger::IssueSnapshot {
                    repo,
                    number: issue.number,
                    url: &issue.html_url,
                    author: issue.user.as_ref().map_or("", |user| user.login.as_str()),
                    body: issue.body.as_deref().unwrap_or_default(),
                    has_label: issue
                        .labels
                        .iter()
                        .any(|label| label.name == sentinel::ledger::LABEL),
                    is_pull_request: issue.pull_request.is_some(),
                    state: &issue.state,
                    state_reason: issue.state_reason.as_deref(),
                    created_at: timestamp(&issue.created_at)?,
                    updated_at: timestamp(&issue.updated_at)?,
                };
                match sentinel::ledger::entry(&snapshot, own_login) {
                    Ok(entry) => entries.push(entry),
                    Err(sentinel::ledger::Skipped::OtherAuthor) => skips.foreign += 1,
                    Err(_) => skips.unmarked += 1,
                }
            }
            if count < PER_PAGE {
                return Ok((entries, skips));
            }
        }
        Err(Error::TooMany { repo: repo.to_string() })
    }

    pub async fn is_private(&self, repo: &sentinel::config::Repo) -> Result<bool, Error> {
        let path = format!("/repos/{}/{}", repo.owner(), repo.name());
        let response = self.client.get(&path).await?;
        Ok(decode::<Repository>("repository", &response.body)?.private)
    }

    pub async fn open(
        &self,
        repo: &sentinel::config::Repo,
        draft: &sentinel::render::IssueDraft,
    ) -> Result<Posted, Error> {
        let body = serde_json::json!({
            "title": draft.title,
            "body": draft.body,
            "labels": draft.labels,
        });
        let response = self.client.json(http::Method::POST, &issues_path(repo), &body).await?;
        let created: Created = decode("created issue", &response.body)?;
        Ok(Posted { number: created.number, url: created.html_url })
    }

    pub async fn comment(
        &self,
        repo: &sentinel::config::Repo,
        number: u64,
        text: &str,
    ) -> Result<Posted, Error> {
        let path = format!("{}/{number}/comments", issues_path(repo));
        let body = serde_json::json!({ "body": text });
        let response = self.client.json(http::Method::POST, &path, &body).await?;
        let created: Commented = decode("created comment", &response.body)?;
        Ok(Posted { number, url: created.html_url })
    }

    pub async fn reopen(&self, repo: &sentinel::config::Repo, number: u64) -> Result<(), Error> {
        let path = format!("{}/{number}", issues_path(repo));
        let body = serde_json::json!({ "state": "open" });
        let response = self.client.json(http::Method::PATCH, &path, &body).await?;
        drop(response);
        Ok(())
    }

    pub async fn close(&self, repo: &sentinel::config::Repo, number: u64) -> Result<(), Error> {
        let path = format!("{}/{number}", issues_path(repo));
        let body = serde_json::json!({ "state": "closed", "state_reason": "completed" });
        let response = self.client.json(http::Method::PATCH, &path, &body).await?;
        drop(response);
        Ok(())
    }
}
