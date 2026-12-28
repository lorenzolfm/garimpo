use seal::Open as _;
use seal::Seal as _;

pub const LIST_LIMIT_DEFAULT: u16 = 100;
pub const LIST_LIMIT_MAX: u16 = 500;
pub const SECRETS_PER_PROJECT_MAX: u16 = database::queries::ci_projects::SECRETS_PER_PROJECT_MAX;
pub const PROJECTS_FILE_BYTES_MAX: usize = 262_144;
pub const DECLARED_PROJECTS_MAX: u16 = database::queries::ci_projects::DECLARED_PROJECTS_MAX;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectsFileError {
    TooLarge { bytes: usize, max: usize },
    Syntax(String),
    TooManyProjects { count: usize, max: u16 },
    InvalidField { location: String, message: String },
    Duplicate { field: database::queries::ci_projects::DuplicateProjectField, value: String },
}

impl std::fmt::Display for ProjectsFileError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge { bytes, max } => {
                write!(formatter, "projects file is {bytes} bytes, exceeding maximum {max}")
            },
            Self::Syntax(message) => write!(formatter, "invalid TOML: {message}"),
            Self::TooManyProjects { count, max } => {
                write!(
                    formatter,
                    "projects file declares {count} projects, exceeding maximum {max}"
                )
            },
            Self::InvalidField { location, message } => write!(formatter, "{location}: {message}"),
            Self::Duplicate { field, value } => {
                write!(formatter, "duplicate {} '{value}' in projects file", field.label())
            },
        }
    }
}

impl std::error::Error for ProjectsFileError {}

#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawVisibility {
    Public,
    Private,
}

impl RawVisibility {
    const fn into_db(self) -> database::types::ProjectVisibility {
        match self {
            Self::Public => database::types::ProjectVisibility::Public,
            Self::Private => database::types::ProjectVisibility::Private,
        }
    }
}

#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawProjectMode {
    Gate,
    Shadow,
}

impl RawProjectMode {
    const fn into_db(self) -> database::types::ProjectMode {
        match self {
            Self::Gate => database::types::ProjectMode::Gate,
            Self::Shadow => database::types::ProjectMode::Shadow,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawPullRequestPriority {
    High,
    Normal,
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProjectDefaults {
    installation_id: Option<i64>,
    default_branch: Option<String>,
    visibility: Option<RawVisibility>,
    mode: Option<RawProjectMode>,
    trusted_authors: Option<Vec<String>>,
    allow_forks: Option<bool>,
    default_labels: Option<Vec<String>>,
    cache: Option<String>,
    hold_bot_pull_requests: Option<bool>,
    before_merge_check: Option<bool>,
    pull_request_priority: Option<RawPullRequestPriority>,
    reuse_pull_request_results: Option<bool>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDeclaredProject {
    slug: Option<String>,
    repo: String,
    github_repo_id: Option<i64>,
    installation_id: Option<i64>,
    default_branch: Option<String>,
    visibility: Option<RawVisibility>,
    mode: Option<RawProjectMode>,
    enabled: Option<bool>,
    default_labels: Option<Vec<String>>,
    trusted_authors: Option<Vec<String>>,
    allow_forks: Option<bool>,
    config_override_toml: Option<String>,
    cache: Option<String>,
    #[serde(default)]
    cache_push_branches: Vec<String>,
    hold_bot_pull_requests: Option<bool>,
    before_merge_check: Option<bool>,
    pull_request_priority: Option<RawPullRequestPriority>,
    reuse_pull_request_results: Option<bool>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProjectsFile {
    #[serde(default)]
    defaults: RawProjectDefaults,
    #[serde(default)]
    projects: Vec<RawDeclaredProject>,
}

fn invalid_field(location: impl Into<String>, message: impl Into<String>) -> ProjectsFileError {
    ProjectsFileError::InvalidField { location: location.into(), message: message.into() }
}

fn parse_repo_pair(
    location: &str,
    raw: &str,
) -> Result<(database::types::GithubLogin, database::types::GithubRepoName), ProjectsFileError> {
    let Some((raw_owner, raw_repo)) = raw.split_once('/') else {
        return Err(invalid_field(location, "must be 'owner/repo'"));
    };
    if raw_repo.contains('/') {
        return Err(invalid_field(location, "must be 'owner/repo' with a single '/'"));
    }
    let owner = database::types::GithubLogin::try_from(raw_owner.to_owned())
        .map_err(|error| invalid_field(location, format!("owner: {error}")))?;
    let repo = database::types::GithubRepoName::try_from(raw_repo.to_owned())
        .map_err(|error| invalid_field(location, format!("repo: {error}")))?;
    Ok((owner, repo))
}

pub fn parse_projects_toml(
    raw: &str,
) -> Result<database::queries::ci_projects::DeclaredProjects, ProjectsFileError> {
    if raw.len() > PROJECTS_FILE_BYTES_MAX {
        return Err(ProjectsFileError::TooLarge { bytes: raw.len(), max: PROJECTS_FILE_BYTES_MAX });
    }
    let parsed: RawProjectsFile =
        toml::from_str(raw).map_err(|error| ProjectsFileError::Syntax(error.to_string()))?;
    if parsed.projects.len() > usize::from(DECLARED_PROJECTS_MAX) {
        return Err(ProjectsFileError::TooManyProjects {
            count: parsed.projects.len(),
            max: DECLARED_PROJECTS_MAX,
        });
    }

    let default_installation_id = parsed
        .defaults
        .installation_id
        .map(|raw_id| {
            database::types::PositiveBigint::try_from(raw_id)
                .map_err(|_| invalid_field("defaults.installation_id", "must be positive"))
        })
        .transpose()?;
    let default_branch = match parsed.defaults.default_branch {
        Some(raw_branch) => database::types::NonEmptyText::try_from(raw_branch)
            .map_err(|error| invalid_field("defaults.default_branch", error.to_string()))?,
        None => database::types::NonEmptyText::try_from("main".to_owned())
            .unwrap_or_else(|_| unreachable!("'main' is non-empty")),
    };
    let default_visibility = parsed
        .defaults
        .visibility
        .map_or(database::types::ProjectVisibility::Private, RawVisibility::into_db);
    let default_mode =
        parsed.defaults.mode.map_or(database::types::ProjectMode::Gate, RawProjectMode::into_db);
    let default_trusted_authors = parsed
        .defaults
        .trusted_authors
        .map(|raw_authors| {
            database::types::ci::TrustedAuthors::parse(raw_authors)
                .map_err(|error| invalid_field("defaults.trusted_authors", error.to_string()))
        })
        .transpose()?;
    let default_allow_forks = parsed.defaults.allow_forks.unwrap_or(false);
    let default_hold = parsed.defaults.hold_bot_pull_requests.unwrap_or(false);
    let default_pull_request_priority =
        parsed.defaults.pull_request_priority.unwrap_or(RawPullRequestPriority::Normal);
    let default_reuse = parsed.defaults.reuse_pull_request_results.unwrap_or(true);
    let default_labels = match parsed.defaults.default_labels {
        Some(raw_labels) => database::types::ci::Labels::parse(raw_labels)
            .map_err(|error| invalid_field("defaults.default_labels", error.to_string()))?,
        None => database::types::ci::Labels::empty(),
    };
    let default_cache_name = parsed
        .defaults
        .cache
        .map(|raw_cache| {
            database::types::nix_cache::NixCacheName::parse(raw_cache)
                .map_err(|error| invalid_field("defaults.cache", error.to_string()))
        })
        .transpose()?;

    let mut declared = Vec::with_capacity(parsed.projects.len());

    for (index, entry) in parsed.projects.into_iter().enumerate() {
        let prefix = format!("projects[{index}]");
        let (github_owner, github_repo) = parse_repo_pair(&format!("{prefix}.repo"), &entry.repo)?;
        let slug_text = entry.slug.unwrap_or_else(|| github_repo.as_str().to_ascii_lowercase());
        let slug = database::types::ProjectSlug::try_from(slug_text)
            .map_err(|error| invalid_field(format!("{prefix}.slug"), error.to_string()))?;
        let github_repo_id = match entry.github_repo_id {
            Some(raw_id) => database::queries::ci_projects::DeclaredGithubRepoId::Explicit(
                database::types::PositiveBigint::try_from(raw_id).map_err(|_| {
                    invalid_field(format!("{prefix}.github_repo_id"), "must be positive")
                })?,
            ),
            None => database::queries::ci_projects::DeclaredGithubRepoId::Unresolved,
        };
        let installation = match entry.installation_id {
            Some(raw_id) => database::queries::ci_projects::DeclaredInstallation::Explicit(
                database::types::PositiveBigint::try_from(raw_id).map_err(|_| {
                    invalid_field(format!("{prefix}.installation_id"), "must be positive")
                })?,
            ),
            None => match default_installation_id {
                Some(id) => database::queries::ci_projects::DeclaredInstallation::Explicit(id),
                None => database::queries::ci_projects::DeclaredInstallation::Unresolved,
            },
        };
        let entry_branch = match entry.default_branch {
            Some(raw_branch) => {
                database::types::NonEmptyText::try_from(raw_branch).map_err(|error| {
                    invalid_field(format!("{prefix}.default_branch"), error.to_string())
                })?
            },
            None => default_branch.clone(),
        };
        let visibility = entry.visibility.map_or(default_visibility, RawVisibility::into_db);
        let mode = entry.mode.map_or(default_mode, RawProjectMode::into_db);
        let authors = match entry.trusted_authors {
            Some(raw_authors) => {
                database::types::ci::TrustedAuthors::parse(raw_authors).map_err(|error| {
                    invalid_field(format!("{prefix}.trusted_authors"), error.to_string())
                })?
            },
            None => default_trusted_authors.clone().ok_or_else(|| {
                invalid_field(
                    format!("{prefix}.trusted_authors"),
                    "required when defaults.trusted_authors is not set",
                )
            })?,
        };
        let allow_forks = entry.allow_forks.unwrap_or(default_allow_forks);
        let trust_policy =
            database::types::ci::TrustPolicy::TrustedAuthorsOnly { authors, allow_forks };
        let labels = match entry.default_labels {
            Some(raw_labels) => {
                database::types::ci::Labels::parse(raw_labels).map_err(|error| {
                    invalid_field(format!("{prefix}.default_labels"), error.to_string())
                })?
            },
            None => default_labels.clone(),
        };
        let config_override_toml = entry
            .config_override_toml
            .map(|raw_override| {
                database::types::ConfigToml::try_from(raw_override).map_err(|error| {
                    invalid_field(format!("{prefix}.config_override_toml"), error.to_string())
                })
            })
            .transpose()?;
        let cache_name = match entry.cache {
            Some(raw_cache) if raw_cache.is_empty() => None,
            Some(raw_cache) => Some(
                database::types::nix_cache::NixCacheName::parse(raw_cache)
                    .map_err(|error| invalid_field(format!("{prefix}.cache"), error.to_string()))?,
            ),
            None => default_cache_name.clone(),
        };
        let cache_push_branches =
            database::types::ci::CachePushBranches::parse(entry.cache_push_branches).map_err(
                |error| invalid_field(format!("{prefix}.cache_push_branches"), error.to_string()),
            )?;
        let enabled = entry.enabled.unwrap_or(true);
        let pull_request_priority =
            entry.pull_request_priority.unwrap_or(default_pull_request_priority);

        declared.push(database::queries::ci_projects::DeclaredProject {
            slug,
            github_owner,
            github_repo,
            github_repo_id,
            installation,
            default_branch: entry_branch,
            visibility,
            mode,
            trust_policy,
            default_labels: labels,
            config_override_toml,
            cache_name,
            cache_push_branches,
            hold_bot_pull_requests: entry.hold_bot_pull_requests.unwrap_or(default_hold),
            before_merge_check: entry
                .before_merge_check
                .or(parsed.defaults.before_merge_check)
                .unwrap_or(false),
            raise_pull_requests: pull_request_priority == RawPullRequestPriority::High,
            reuse_pull_request_results: entry.reuse_pull_request_results.unwrap_or(default_reuse),
            enabled,
        });
    }

    database::queries::ci_projects::DeclaredProjects::try_new(declared).map_err(|error| match error
    {
        database::queries::ci_projects::DeclaredProjectsError::TooMany { count, max } => {
            ProjectsFileError::TooManyProjects { count, max }
        },
        database::queries::ci_projects::DeclaredProjectsError::Duplicate { field, value } => {
            ProjectsFileError::Duplicate { field, value }
        },
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconcileSummary {
    pub upserted: usize,
    pub disabled: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum ReconcileDeclaredOutcome {
    Reconciled(ReconcileSummary),
    Conflict { slug: database::types::ProjectSlug },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum ReconcileProjectsOutcome {
    Reconciled(ReconcileSummary),
    InvalidFile(ProjectsFileError),
    Conflict { slug: database::types::ProjectSlug },
}

pub async fn reconcile_declared_projects(
    pool: &database::Pool,
    declared: database::queries::ci_projects::DeclaredProjects,
) -> Result<ReconcileDeclaredOutcome, database::Error> {
    let declared = std::sync::Arc::new(declared);
    let outcome = pool
        .write(async move |connection| {
            let declared = std::sync::Arc::clone(&declared);
            let checking = database::queries::before_merge::enabled_projects(connection).await?;
            let outcome =
                database::queries::ci_projects::reconcile_git_projects(connection, &declared)
                    .await?;
            if let database::queries::ci_projects::ReconcileGitProjectsOutcome::Reconciled {
                upserted,
                ..
            } = &outcome
            {
                for project in upserted.iter().filter(|p| p.enabled && p.before_merge_check) {
                    match checking.iter().find(|prior| prior.id == project.id) {
                        None => crate::before_merge::backfill(connection, project.id, None).await?,
                        Some(prior)
                            if database::types::ProjectMode::from_stored(prior.mode)
                                != project.mode =>
                        {
                            crate::before_merge::refresh(connection, project.id, None).await?;
                        },
                        Some(_) => {},
                    }
                }
                for project in upserted.iter().filter(|project| project.hold_bot_pull_requests) {
                    crate::github::hold_pending_bot_runs(connection, project).await?;
                }
            }
            Ok(outcome)
        })
        .await?;
    match outcome {
        database::queries::ci_projects::ReconcileGitProjectsOutcome::Reconciled {
            upserted,
            disabled,
        } => {
            for removed in &disabled {
                tracing::info!(
                    project_id = *removed.id,
                    slug = removed.slug.as_str(),
                    github_owner = removed.github_owner.as_str(),
                    github_repo = removed.github_repo.as_str(),
                    "disabled project removed from projects.toml"
                );
            }
            Ok(ReconcileDeclaredOutcome::Reconciled(ReconcileSummary {
                upserted: upserted.len(),
                disabled: disabled.len(),
            }))
        },
        database::queries::ci_projects::ReconcileGitProjectsOutcome::Conflict { slug } => {
            Ok(ReconcileDeclaredOutcome::Conflict { slug })
        },
    }
}

pub async fn reconcile_projects_toml(
    pool: &database::Pool,
    raw: &str,
) -> Result<ReconcileProjectsOutcome, database::Error> {
    let declared = match parse_projects_toml(raw) {
        Ok(declared) => declared,
        Err(error) => return Ok(ReconcileProjectsOutcome::InvalidFile(error)),
    };
    Ok(match reconcile_declared_projects(pool, declared).await? {
        ReconcileDeclaredOutcome::Reconciled(summary) => {
            ReconcileProjectsOutcome::Reconciled(summary)
        },
        ReconcileDeclaredOutcome::Conflict { slug } => ReconcileProjectsOutcome::Conflict { slug },
    })
}

pub async fn update_project_installation_id(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    expected_installation_id: Option<database::types::PositiveBigint>,
    next_installation_id: Option<database::types::PositiveBigint>,
) -> Result<database::queries::ci_projects::UpdateInstallationIdOutcome, database::Error> {
    pool.write(async move |connection| {
        database::queries::ci_projects::update_project_installation_id(
            connection,
            project_id,
            expected_installation_id,
            next_installation_id,
        )
        .await
    })
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedGithubIdsChange {
    Installation {
        expected: Option<database::types::PositiveBigint>,
        next: database::types::PositiveBigint,
    },
    GithubRepoId(database::types::PositiveBigint),
    Both {
        expected_installation: Option<database::types::PositiveBigint>,
        next_installation: database::types::PositiveBigint,
        github_repo_id: database::types::PositiveBigint,
    },
}

impl ResolvedGithubIdsChange {
    #[must_use]
    const fn installation_transition(
        self,
    ) -> Option<(Option<database::types::PositiveBigint>, database::types::PositiveBigint)> {
        match self {
            Self::Installation { expected, next }
            | Self::Both { expected_installation: expected, next_installation: next, .. } => {
                Some((expected, next))
            },
            Self::GithubRepoId(_) => None,
        }
    }

    #[must_use]
    const fn github_repo_id(self) -> Option<database::types::PositiveBigint> {
        match self {
            Self::GithubRepoId(id) | Self::Both { github_repo_id: id, .. } => Some(id),
            Self::Installation { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedGithubIdsUpdate {
    pub project_id: database::types::ProjectId,
    pub change: ResolvedGithubIdsChange,
}

pub async fn list_git_projects_needing_github_resolution(
    pool: &database::Pool,
) -> Result<Vec<database::queries::ci_projects::UnresolvedGithubProject>, database::Error> {
    pool.read(async move |connection| {
        database::queries::ci_projects::list_git_projects_needing_github_resolution(connection)
            .await
    })
    .await
}

pub async fn list_enabled_git_projects_for_config_sync(
    pool: &database::Pool,
    filter_ids: Option<Vec<database::types::ProjectId>>,
) -> Result<Vec<database::queries::ci_projects::Project>, database::Error> {
    let filter_ids = filter_ids.map(std::sync::Arc::new);
    pool.read(async move |connection| {
        let ids = filter_ids.as_deref().map(Vec::as_slice);
        database::queries::ci_projects::list_enabled_git_projects_for_config_sync(connection, ids)
            .await
    })
    .await
}

pub async fn persist_resolved_github_ids(
    pool: &database::Pool,
    updates: Vec<ResolvedGithubIdsUpdate>,
) -> Result<Vec<database::types::ProjectId>, database::Error> {
    assert!(
        updates.len() <= usize::from(DECLARED_PROJECTS_MAX),
        "persist_resolved_github_ids exceeded DECLARED_PROJECTS_MAX"
    );
    if updates.is_empty() {
        return Ok(Vec::new());
    }
    let updates = std::sync::Arc::new(updates);
    pool.write(async move |connection| {
        let mut persisted_ids = Vec::with_capacity(updates.len());
        for &update in updates.as_slice() {
            let mut updated_any = false;
            if let Some((expected_installation_id, next_installation_id)) =
                update.change.installation_transition()
            {
                let outcome = database::queries::ci_projects::update_project_installation_id(
                    connection,
                    update.project_id,
                    expected_installation_id,
                    Some(next_installation_id),
                )
                .await?;
                if outcome == database::queries::ci_projects::UpdateInstallationIdOutcome::Updated {
                    updated_any = true;
                }
            }
            if let Some(github_repo_id) = update.change.github_repo_id() {
                let outcome = database::queries::ci_projects::update_project_github_repo_id(
                    connection,
                    update.project_id,
                    None,
                    Some(github_repo_id),
                )
                .await?;
                match outcome {
                    database::queries::ci_projects::UpdateGithubRepoIdOutcome::Updated => {
                        updated_any = true;
                    },
                    database::queries::ci_projects::UpdateGithubRepoIdOutcome::Unchanged => {},
                    database::queries::ci_projects::UpdateGithubRepoIdOutcome::Conflict => {
                        tracing::warn!(
                            project_id = *update.project_id,
                            github_repo_id = *github_repo_id,
                            "resolved GitHub repository ID conflicts with another project"
                        );
                    },
                }
            }
            if updated_any {
                persisted_ids.push(update.project_id);
            }
        }
        assert!(persisted_ids.len() <= updates.len());
        Ok(persisted_ids)
    })
    .await
}

#[must_use]
pub fn suggested_slug_for_repo(
    repo: &database::types::GithubRepoName,
) -> database::types::ProjectSlug {
    let max_len = database::types::SLUG_SIZE_MAX;
    let mut out = String::with_capacity(repo.as_str().len().min(max_len));
    let mut need_dash = false;
    for byte in repo.as_str().bytes() {
        if out.len() >= max_len {
            break;
        }
        if byte.is_ascii_alphanumeric() {
            if need_dash && !out.is_empty() {
                if out.len() + 1 >= max_len {
                    break;
                }
                out.push('-');
            }
            out.push(char::from(byte.to_ascii_lowercase()));
            need_dash = false;
        } else if !out.is_empty() {
            need_dash = true;
        }
    }
    assert!(out.len() <= max_len);
    assert!(!out.ends_with('-'));
    let fallback = if out.is_empty() { "repo".to_owned() } else { out };
    database::types::ProjectSlug::try_from(fallback)
        .unwrap_or_else(|_| unreachable!("sanitized repo name is always a valid ProjectSlug"))
}

fn encode_toml_basic_string(raw: &str) -> String {
    use std::fmt::Write as _;

    let mut encoded = String::with_capacity(raw.len() + 2);
    encoded.push('"');
    for ch in raw.chars() {
        match ch {
            '"' => encoded.push_str("\\\""),
            '\\' => encoded.push_str("\\\\"),
            '\u{0008}' => encoded.push_str("\\b"),
            '\t' => encoded.push_str("\\t"),
            '\n' => encoded.push_str("\\n"),
            '\u{000C}' => encoded.push_str("\\f"),
            '\r' => encoded.push_str("\\r"),
            '\u{0000}'..='\u{001F}' | '\u{007F}' => {
                let code = u32::from(ch);
                write!(&mut encoded, "\\u{code:04X}")
                    .unwrap_or_else(|_| unreachable!("writing to String never fails"));
            },
            other => encoded.push(other),
        }
    }
    encoded.push('"');
    assert!(encoded.starts_with('"'));
    assert!(encoded.ends_with('"'));
    encoded
}

#[must_use]
pub fn format_projects_toml_entry(
    repo: &crate::github::AccessibleRepo,
) -> (database::types::ProjectSlug, String) {
    let slug = suggested_slug_for_repo(&repo.github_repo);
    let full_name = format!("{}/{}", repo.github_owner.as_str(), repo.github_repo.as_str());
    let mut lines = vec![
        "[[projects]]".to_owned(),
        format!("slug = \"{}\"", slug.as_str()),
        format!("repo = \"{full_name}\""),
    ];
    if repo.visibility == database::types::ProjectVisibility::Public {
        lines.push("visibility = \"public\"".to_owned());
    }
    if &*repo.default_branch != "main" {
        let encoded = encode_toml_basic_string(&repo.default_branch);
        lines.push(format!("default_branch = {encoded}"));
    }
    let snippet = lines.join("\n");
    assert!(snippet.starts_with("[[projects]]\n"));
    (slug, snippet)
}

#[derive(Debug)]
pub enum SecretError {
    Database(database::Error),
    Seal(seal::SealError),
    Open(seal::OpenError),
    OpenCancelled(tokio::task::JoinError),
}

impl std::fmt::Display for SecretError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => std::fmt::Display::fmt(error, formatter),
            Self::Seal(error) => std::fmt::Display::fmt(error, formatter),
            Self::OpenCancelled(error) => write!(formatter, "secret decryption cancelled: {error}"),
            Self::Open(error) => std::fmt::Display::fmt(error, formatter),
        }
    }
}

impl std::error::Error for SecretError {}

impl From<database::Error> for SecretError {
    fn from(error: database::Error) -> Self {
        Self::Database(error)
    }
}

pub async fn list_projects(
    pool: &database::Pool,
    limit: std::num::NonZeroU16,
) -> Result<Vec<database::queries::ci_projects::ListedProject>, database::Error> {
    pool.read(async move |connection| {
        database::queries::ci_projects::list_projects(connection, limit).await
    })
    .await
}

pub async fn list_project_repo_identities(
    pool: &database::Pool,
    limit: std::num::NonZeroU16,
) -> Result<Vec<database::queries::ci_projects::ProjectRepoIdentity>, database::Error> {
    pool.read(async move |connection| {
        database::queries::ci_projects::list_project_repo_identities(connection, limit).await
    })
    .await
}

pub async fn upsert_project(
    pool: &database::Pool,
    input: &database::queries::ci_projects::UpsertProjectInput,
) -> Result<database::queries::ci_projects::UpsertProjectOutcome, database::Error> {
    let input = input.clone();
    pool.write(async move |connection| {
        let outcome = database::queries::ci_projects::upsert_project(connection, &input).await?;
        if let database::queries::ci_projects::UpsertProjectOutcome::Upserted(ref project) = outcome
            && project.enabled
            && project.installation_id.is_some()
            && database::queries::projects::needs_config_sync(connection, project.id).await?
        {
            crate::github::enqueue_project_config_sync_if_unclaimed(connection, project.id).await?;
        }
        Ok(outcome)
    })
    .await
}

pub async fn upsert_project_secret(
    pool: &database::Pool,
    cipher: &seal::Cipher,
    project_id: database::types::ProjectId,
    name: &database::types::ci::SecretName,
    branch_pattern: &database::types::ci::BranchPattern,
    write: database::queries::ci_projects::ProjectSecretWrite,
    plaintext: &[u8],
) -> Result<database::queries::ci_projects::UpsertProjectSecretOutcome, SecretError> {
    if plaintext.is_empty() {
        return Err(SecretError::Seal(seal::SealError::Empty));
    }
    if plaintext.len() > database::types::ci::PROJECT_SECRET_PLAINTEXT_BYTES_MAX {
        return Err(SecretError::Seal(seal::SealError::TooLong));
    }
    let sealed: seal::Ciphertext<seal::Sensitive> =
        cipher.seal(plaintext).map_err(SecretError::Seal)?;
    let stored = database::types::SealedBytea::from(&sealed);
    let name = name.clone();
    let branch_pattern = branch_pattern.clone();
    let outcome = pool
        .write(async move |connection| {
            database::queries::ci_projects::upsert_project_secret(
                connection,
                project_id,
                &name,
                &branch_pattern,
                write,
                &stored,
            )
            .await
        })
        .await?;
    Ok(outcome)
}

pub async fn list_project_secrets(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
) -> Result<database::queries::ci_projects::ListProjectSecretsOutcome, database::Error> {
    assert!(*project_id > 0);
    let outcome = pool
        .read(async move |connection| {
            database::queries::ci_projects::list_project_secrets(connection, project_id).await
        })
        .await?;
    if let database::queries::ci_projects::ListProjectSecretsOutcome::Listed(ref secrets) = outcome
    {
        assert!(secrets.len() <= usize::from(SECRETS_PER_PROJECT_MAX));
    }
    Ok(outcome)
}

pub async fn delete_project_secret(
    pool: &database::Pool,
    project_id: database::types::ProjectId,
    secret_id: database::types::ProjectSecretId,
) -> Result<database::queries::ci_projects::DeleteProjectSecretOutcome, database::Error> {
    assert!(*project_id > 0);
    assert!(*secret_id > 0);
    pool.write(async move |connection| {
        database::queries::ci_projects::delete_project_secret(connection, project_id, secret_id)
            .await
    })
    .await
}

#[derive(Clone, PartialEq, Eq)]
pub struct DecryptedSecret {
    pub name: database::types::ci::SecretName,
    pub value: zeroize::Zeroizing<Vec<u8>>,
}

impl std::fmt::Debug for DecryptedSecret {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("DecryptedSecret").field("name", &self.name).finish_non_exhaustive()
    }
}

pub(crate) fn decrypt_secrets(
    cipher: &seal::Cipher,
    stored: Vec<database::queries::ci_projects::StoredProjectSecret>,
) -> Result<Vec<DecryptedSecret>, seal::OpenError> {
    let mut resolved = Vec::with_capacity(stored.len());
    for secret in stored {
        let plaintext: Vec<u8> = cipher.open(&secret.ciphertext)?;
        resolved.push(DecryptedSecret {
            name: secret.meta.name,
            value: zeroize::Zeroizing::new(plaintext),
        });
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_projects_toml_with_defaults_and_overrides() {
        let raw = "\
[defaults]
installation_id = 700
trusted_authors = [\"lorenzolfm\"]
default_labels = [\"nix\"]

[[projects]]
slug = \"control-plane\"
repo = \"lorenzolfm/garimpo\"
github_repo_id = 101
visibility = \"public\"
default_labels = [\"nix\", \"homelab-2\"]

[[projects]]
repo = \"lorenzolfm/elo\"
github_repo_id = 102
enabled = false
";
        let declared = crate::ci_projects::parse_projects_toml(raw).unwrap();
        let declared = declared.as_slice();
        assert_eq!(declared.len(), 2);
        assert_eq!(declared[0].slug.as_str(), "control-plane");
        assert_eq!(declared[0].github_owner.as_str(), "lorenzolfm");
        assert_eq!(declared[0].github_repo.as_str(), "garimpo");
        assert_eq!(declared[0].github_repo_id.repo_id().map(|id| *id), Some(101));
        assert_eq!(declared[0].installation.installation_id().map(|id| *id), Some(700));
        assert_eq!(declared[0].visibility, database::types::ProjectVisibility::Public);
        assert_eq!(declared[0].mode, database::types::ProjectMode::Gate);
        assert!(declared[0].enabled);
        assert_eq!(declared[0].default_labels.to_strings(), ["nix", "homelab-2"]);

        assert_eq!(declared[1].slug.as_str(), "elo");
        assert_eq!(declared[1].visibility, database::types::ProjectVisibility::Private);
        assert_eq!(declared[1].mode, database::types::ProjectMode::Gate);
        assert!(!declared[1].enabled);
        assert_eq!(declared[1].default_labels.to_strings(), ["nix"]);
    }

    #[test]
    fn bot_pull_requests_are_held_only_where_a_project_asks_for_it() {
        let parse = |default: &str, first: &str| {
            let raw = format!(
                "[defaults]\ntrusted_authors = [\"lorenzolfm\"]\n{default}\n\
                 [[projects]]\nrepo = \"lorenzolfm/elo\"\ngithub_repo_id = 1\n{first}\n\
                 [[projects]]\nrepo = \"lorenzolfm/lune\"\ngithub_repo_id = 2\n"
            );
            let declared = crate::ci_projects::parse_projects_toml(&raw).unwrap();
            [0, 1].map(|index| declared.as_slice()[index].hold_bot_pull_requests)
        };
        assert_eq!(parse("", ""), [false, false]);
        assert_eq!(parse("", "hold_bot_pull_requests = true"), [true, false]);
        assert_eq!(parse("hold_bot_pull_requests = true", ""), [true, true]);
        assert_eq!(
            parse("hold_bot_pull_requests = true", "hold_bot_pull_requests = false"),
            [false, true]
        );
    }

    #[test]
    fn pull_requests_are_raised_only_where_a_project_asks_for_it() {
        let parse = |default: &str, first: &str| {
            let raw = format!(
                "[defaults]\ntrusted_authors = [\"lorenzolfm\"]\n{default}\n\
                 [[projects]]\nrepo = \"lorenzolfm/homelab\"\ngithub_repo_id = 1\n{first}\n\
                 [[projects]]\nrepo = \"lorenzolfm/elo\"\ngithub_repo_id = 2\n"
            );
            crate::ci_projects::parse_projects_toml(&raw)
                .map(|declared| [0, 1].map(|index| declared.as_slice()[index].raise_pull_requests))
        };
        let high = "pull_request_priority = \"high\"";
        let normal = "pull_request_priority = \"normal\"";
        assert_eq!(parse("", ""), Ok([false, false]));
        assert_eq!(parse("", high), Ok([true, false]));
        assert_eq!(parse(high, ""), Ok([true, true]));
        assert_eq!(parse(high, normal), Ok([false, true]));
        for refused in ["\"low\"", "\"High\"", "true"] {
            let error = parse("", &format!("pull_request_priority = {refused}")).unwrap_err();
            assert!(matches!(error, crate::ci_projects::ProjectsFileError::Syntax(_)), "{error}");
        }
    }

    #[test]
    fn main_reuses_pull_request_results_unless_a_project_turns_it_off() {
        let parse = |default: &str, first: &str| {
            let raw = format!(
                "[defaults]\ntrusted_authors = [\"lorenzolfm\"]\n{default}\n\
                 [[projects]]\nrepo = \"lorenzolfm/homelab\"\ngithub_repo_id = 1\n{first}\n\
                 [[projects]]\nrepo = \"lorenzolfm/elo\"\ngithub_repo_id = 2\n"
            );
            crate::ci_projects::parse_projects_toml(&raw).map(|declared| {
                [0, 1].map(|index| declared.as_slice()[index].reuse_pull_request_results)
            })
        };
        let on = "reuse_pull_request_results = true";
        let off = "reuse_pull_request_results = false";
        assert_eq!(parse("", ""), Ok([true, true]));
        assert_eq!(parse("", off), Ok([false, true]));
        assert_eq!(parse(off, ""), Ok([false, false]));
        assert_eq!(parse(off, on), Ok([true, false]));
        let error = parse("", "reuse_pull_request_results = \"no\"").unwrap_err();
        assert!(matches!(error, crate::ci_projects::ProjectsFileError::Syntax(_)), "{error}");
    }

    #[test]
    fn parses_project_mode_defaults_and_per_project_overrides() {
        let raw = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]
mode = \"shadow\"

[[projects]]
repo = \"lorenzolfm/elo\"
github_repo_id = 201

[[projects]]
repo = \"lorenzolfm/garimpo\"
github_repo_id = 202
mode = \"gate\"
";
        let declared = crate::ci_projects::parse_projects_toml(raw).unwrap();
        let declared = declared.as_slice();
        assert_eq!(declared.len(), 2);
        assert_eq!(declared[0].mode, database::types::ProjectMode::Shadow);
        assert_eq!(declared[1].mode, database::types::ProjectMode::Gate);

        let per_project = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]

[[projects]]
repo = \"lorenzolfm/garimpo\"
github_repo_id = 203

[[projects]]
repo = \"lorenzolfm/lune\"
github_repo_id = 204
mode = \"shadow\"
";
        let declared = crate::ci_projects::parse_projects_toml(per_project).unwrap();
        let declared = declared.as_slice();
        assert_eq!(declared[0].mode, database::types::ProjectMode::Gate);
        assert_eq!(declared[1].mode, database::types::ProjectMode::Shadow);
    }

    #[test]
    fn allows_omitted_installation_id_and_preserves_explicit_override() {
        let raw = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]

[[projects]]
repo = \"lorenzolfm/garimpo\"
github_repo_id = 101

[[projects]]
repo = \"lorenzolfm/hohoyou\"
github_repo_id = 102
installation_id = 900
";
        let declared = crate::ci_projects::parse_projects_toml(raw).unwrap();
        let declared = declared.as_slice();
        assert_eq!(declared.len(), 2);
        assert_eq!(
            declared[0].installation,
            database::queries::ci_projects::DeclaredInstallation::Unresolved
        );
        assert_eq!(
            declared[1].installation,
            database::queries::ci_projects::DeclaredInstallation::Explicit(
                database::types::PositiveBigint::try_from(900).unwrap()
            )
        );
    }

    #[test]
    fn allows_omitted_github_repo_id_and_formats_pasteable_toml_entry() {
        let raw = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]

[[projects]]
slug = \"serialmint\"
repo = \"lorenzolfm/serialmint\"

[[projects]]
repo = \"lorenzolfm/elo\"
github_repo_id = 202
";
        let declared = crate::ci_projects::parse_projects_toml(raw).unwrap();
        let declared = declared.as_slice();
        assert_eq!(declared.len(), 2);
        assert_eq!(
            declared[0].github_repo_id,
            database::queries::ci_projects::DeclaredGithubRepoId::Unresolved
        );
        assert_eq!(
            declared[1].github_repo_id,
            database::queries::ci_projects::DeclaredGithubRepoId::Explicit(
                database::types::PositiveBigint::try_from(202).unwrap()
            )
        );

        let repo = crate::github::AccessibleRepo {
            github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
            github_repo: database::types::GithubRepoName::try_from("My_Repo.rs").unwrap(),
            github_repo_id: database::types::PositiveBigint::try_from(999).unwrap(),
            installation_id: database::types::PositiveBigint::try_from(42).unwrap(),
            visibility: database::types::ProjectVisibility::Private,
            default_branch: database::types::NonEmptyText::try_from("main".to_owned()).unwrap(),
            archived: false,
        };
        let (slug, snippet) = crate::ci_projects::format_projects_toml_entry(&repo);
        assert_eq!(slug.as_str(), "my-repo-rs");
        assert_eq!(
            snippet,
            "[[projects]]\nslug = \"my-repo-rs\"\nrepo = \"lorenzolfm/My_Repo.rs\""
        );
        let combined = format!("[defaults]\ntrusted_authors = [\"lorenzolfm\"]\n\n{snippet}\n");
        let reparsed = crate::ci_projects::parse_projects_toml(&combined).unwrap();
        assert_eq!(reparsed.len(), 1);
        assert_eq!(reparsed.as_slice()[0].slug.as_str(), "my-repo-rs");

        let weird_branch = crate::github::AccessibleRepo {
            default_branch: database::types::NonEmptyText::try_from(
                "release/\"v1\"\\\x7f".to_owned(),
            )
            .unwrap(),
            ..repo
        };
        let (_, weird_snippet) = crate::ci_projects::format_projects_toml_entry(&weird_branch);
        let weird_combined =
            format!("[defaults]\ntrusted_authors = [\"lorenzolfm\"]\n\n{weird_snippet}\n");
        let weird_reparsed = crate::ci_projects::parse_projects_toml(&weird_combined).unwrap();
        assert_eq!(&*weird_reparsed.as_slice()[0].default_branch, "release/\"v1\"\\\x7f");
    }

    #[test]
    fn refuses_invalid_or_duplicate_projects_toml_fail_closed() {
        let cases = [
            (
                "missing trusted authors",
                "[defaults]\ninstallation_id = 1\n[[projects]]\n\
                 repo = \"lorenzolfm/garimpo\"\ngithub_repo_id = 1\n",
            ),
            (
                "empty trusted authors",
                "[defaults]\ninstallation_id = 1\ntrusted_authors = []\n\
                 [[projects]]\nrepo = \"lorenzolfm/garimpo\"\ngithub_repo_id = 1\n",
            ),
            (
                "non-positive project installation id",
                "[defaults]\ntrusted_authors = [\"lorenzolfm\"]\n\
                 [[projects]]\nrepo = \"lorenzolfm/garimpo\"\ngithub_repo_id = 1\n\
                 installation_id = 0\n",
            ),
            (
                "non-positive default installation id",
                "[defaults]\ninstallation_id = -5\ntrusted_authors = [\"lorenzolfm\"]\n\
                 [[projects]]\nrepo = \"lorenzolfm/garimpo\"\ngithub_repo_id = 1\n",
            ),
            ("unknown field", "bogus = true\n"),
            (
                "duplicate slug",
                "[defaults]\ninstallation_id = 1\ntrusted_authors = [\"lorenzolfm\"]\n\
                 [[projects]]\nslug = \"dup\"\nrepo = \"lorenzolfm/a\"\ngithub_repo_id = 1\n\
                 [[projects]]\nslug = \"dup\"\nrepo = \"lorenzolfm/b\"\ngithub_repo_id = 2\n",
            ),
            (
                "duplicate github_repo_id",
                "[defaults]\ninstallation_id = 1\ntrusted_authors = [\"lorenzolfm\"]\n\
                 [[projects]]\nrepo = \"lorenzolfm/a\"\ngithub_repo_id = 1\n\
                 [[projects]]\nrepo = \"lorenzolfm/b\"\ngithub_repo_id = 1\n",
            ),
            (
                "duplicate repo case insensitive",
                "[defaults]\ninstallation_id = 1\ntrusted_authors = [\"lorenzolfm\"]\n\
                 [[projects]]\nslug = \"a\"\nrepo = \"lorenzolfm/GARIMPO\"\ngithub_repo_id = 1\n\
                 [[projects]]\nslug = \"b\"\nrepo = \"lorenzolfm/garimpo\"\ngithub_repo_id = 2\n",
            ),
            (
                "malformed repo pair",
                "[defaults]\ninstallation_id = 1\ntrusted_authors = [\"lorenzolfm\"]\n\
                 [[projects]]\nrepo = \"no-slash\"\ngithub_repo_id = 1\n",
            ),
            (
                "invalid project mode",
                "[defaults]\ntrusted_authors = [\"lorenzolfm\"]\n\
                 [[projects]]\nrepo = \"lorenzolfm/elo\"\ngithub_repo_id = 1\n\
                 mode = \"advisory\"\n",
            ),
            (
                "invalid default mode",
                "[defaults]\ntrusted_authors = [\"lorenzolfm\"]\nmode = \"dry_run\"\n\
                 [[projects]]\nrepo = \"lorenzolfm/elo\"\ngithub_repo_id = 1\n",
            ),
            (
                "invalid default cache name",
                "[defaults]\ntrusted_authors = [\"lorenzolfm\"]\ncache = \"BadCache\"\n\
                 [[projects]]\nrepo = \"lorenzolfm/elo\"\ngithub_repo_id = 1\n",
            ),
            (
                "empty default cache name",
                "[defaults]\ntrusted_authors = [\"lorenzolfm\"]\ncache = \"\"\n\
                 [[projects]]\nrepo = \"lorenzolfm/elo\"\ngithub_repo_id = 1\n",
            ),
            (
                "invalid project cache name",
                "[defaults]\ntrusted_authors = [\"lorenzolfm\"]\n\
                 [[projects]]\nrepo = \"lorenzolfm/elo\"\ngithub_repo_id = 1\n\
                 cache = \"Upper\"\n",
            ),
        ];
        for (name, input) in cases {
            assert!(
                crate::ci_projects::parse_projects_toml(input).is_err(),
                "expected error for {name}"
            );
        }
    }

    #[test]
    fn parses_project_cache_defaults_overrides_and_opt_out() {
        let raw = "\
[defaults]
trusted_authors = [\"lorenzolfm\"]
cache = \"main\"

[[projects]]
repo = \"lorenzolfm/garimpo\"
github_repo_id = 301
cache_push_branches = [\"release/v1\"]

[[projects]]
repo = \"lorenzolfm/lune\"
github_repo_id = 302
cache = \"staging\"

[[projects]]
repo = \"lorenzolfm/elo\"
github_repo_id = 303
cache = \"\"
";
        let declared = crate::ci_projects::parse_projects_toml(raw).unwrap();
        let declared = declared.as_slice();
        assert_eq!(declared.len(), 3);
        assert_eq!(
            declared[0].cache_name.as_ref().map(database::types::nix_cache::NixCacheName::as_str),
            Some("main")
        );
        assert_eq!(
            declared[1].cache_name.as_ref().map(database::types::nix_cache::NixCacheName::as_str),
            Some("staging")
        );
        assert_eq!(declared[2].cache_name, None);
        assert_eq!(declared[0].cache_push_branches.as_slice(), ["release/v1"]);
        assert_eq!(
            declared[1].cache_push_branches,
            database::types::ci::CachePushBranches::default()
        );
        for branch in ["*", "topic+v1", "a/.bad", "a/test.lock", &"x".repeat(245)] {
            let invalid = raw.replace("release/v1", branch);
            assert!(crate::ci_projects::parse_projects_toml(&invalid).is_err());
        }
        let longest = raw.replace("release/v1", &"x".repeat(244));
        assert!(crate::ci_projects::parse_projects_toml(&longest).is_ok());
    }
}
