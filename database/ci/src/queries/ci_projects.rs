use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const SECRETS_PER_PROJECT_MAX: u16 = 128;
pub const DECLARED_PROJECTS_MAX: u16 = 256;
const DISABLE_BATCH_MAX: u16 = 500;
const PROJECT_MATCH_KEYS_PER_ENTRY: u16 = 3;
const REPO_FULL_NAME_SEPARATOR: &str = "/";

const _: () = assert!(DISABLE_BATCH_MAX >= DECLARED_PROJECTS_MAX);
const _: () = assert!(DECLARED_PROJECTS_MAX.checked_mul(PROJECT_MATCH_KEYS_PER_ENTRY).is_some());

#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is an independent project setting")]
pub struct Project {
    pub id: crate::types::ProjectId,
    pub slug: crate::types::ProjectSlug,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub github_repo_id: Option<crate::types::PositiveBigint>,
    pub installation_id: Option<crate::types::PositiveBigint>,
    pub default_branch: crate::types::NonEmptyText,
    pub visibility: crate::types::ProjectVisibility,
    pub mode: crate::types::ProjectMode,
    pub trust_policy: crate::types::ci::TrustPolicy,
    pub default_labels: crate::types::ci::Labels,
    pub config_override_toml: Option<crate::types::ConfigToml>,
    pub cache_name: Option<crate::types::nix_cache::NixCacheName>,
    pub cache_push_branches: crate::types::ci::CachePushBranches,
    pub enabled: bool,
    pub managed_in_git: bool,
    pub hold_bot_pull_requests: bool,
    pub before_merge_check: bool,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedProject {
    pub project: Project,
    pub config_sync_error: Option<ConfigSyncError>,
    pub last_run_has_x86_64_linux_checks: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigSyncError {
    pub message: String,
    pub at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects)]
struct ListedProjectRow {
    #[diesel(embed)]
    project: ProjectRow,
    config_sync_error: Option<String>,
    config_sync_error_at: Option<time::OffsetDateTime>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::projects)]
pub struct ProjectRepoIdentity {
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub github_repo_id: Option<crate::types::PositiveBigint>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects)]
struct ProjectRow {
    id: crate::types::ProjectId,
    slug: crate::types::ProjectSlug,
    github_owner: crate::types::GithubLogin,
    github_repo: crate::types::GithubRepoName,
    github_repo_id: Option<crate::types::PositiveBigint>,
    installation_id: Option<crate::types::PositiveBigint>,
    default_branch: crate::types::NonEmptyText,
    visibility: crate::types::ProjectVisibility,
    mode: Option<crate::types::ProjectMode>,
    trusted_authors_only: bool,
    trusted_authors: Vec<Option<String>>,
    allow_forks: bool,
    default_labels: crate::types::ci::Labels,
    config_override_toml: Option<crate::types::ConfigToml>,
    cache_name: Option<crate::types::nix_cache::NixCacheName>,
    cache_push_branches: Option<crate::types::ci::CachePushBranches>,
    enabled: bool,
    managed_in_git: Option<crate::types::Tautology>,
    hold_bot_pull_requests: Option<crate::types::Tautology>,
    before_merge_check: Option<crate::types::Tautology>,
    created_at: time::OffsetDateTime,
    updated_at: time::OffsetDateTime,
}

impl Project {
    fn from_row(row: ProjectRow) -> Result<Self, crate::Error> {
        let ProjectRow {
            id,
            slug,
            github_owner,
            github_repo,
            github_repo_id,
            installation_id,
            default_branch,
            visibility,
            mode,
            trusted_authors_only,
            trusted_authors,
            allow_forks,
            default_labels,
            config_override_toml,
            cache_name,
            cache_push_branches,
            enabled,
            managed_in_git,
            hold_bot_pull_requests,
            before_merge_check,
            created_at,
            updated_at,
        } = row;
        let trust_policy = crate::types::ci::TrustPolicy::from_stored(
            trusted_authors_only,
            trusted_authors,
            allow_forks,
        )
        .map_err(|error| {
            crate::Error::Query(diesel::result::Error::DeserializationError(
                format!("project {}: {error}", *id).into(),
            ))
        })?;
        Ok(Self {
            id,
            slug,
            github_owner,
            github_repo,
            github_repo_id,
            installation_id,
            default_branch,
            visibility,
            mode: crate::types::ProjectMode::from_stored(mode),
            trust_policy,
            default_labels,
            config_override_toml,
            cache_name,
            cache_push_branches: cache_push_branches.unwrap_or_default(),
            enabled,
            managed_in_git: managed_in_git.is_some(),
            hold_bot_pull_requests: hold_bot_pull_requests.is_some(),
            before_merge_check: before_merge_check.is_some(),
            created_at,
            updated_at,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpsertProjectInput {
    pub slug: crate::types::ProjectSlug,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub github_repo_id: crate::types::PositiveBigint,
    pub installation_id: crate::types::PositiveBigint,
    pub default_branch: Option<crate::types::NonEmptyText>,
    pub create_only: bool,
    pub visibility: crate::types::ProjectVisibility,
    pub mode: Option<crate::types::ProjectMode>,
    pub trust_policy: crate::types::ci::TrustPolicy,
    pub default_labels: crate::types::ci::Labels,
    pub config_override_toml: Option<crate::types::ConfigToml>,
    pub cache_name: Option<crate::types::nix_cache::NixCacheName>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum UpsertProjectOutcome {
    Upserted(Box<Project>),
    RepoConflict,
    SlugConflict,
    ManagedInGit,
}

fn map_project_repo_conflict(error: crate::Error) -> crate::Error {
    match error {
        crate::Error::Query(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::UniqueViolation,
            info,
        )) if matches!(
            info.constraint_name(),
            Some("projects_github_repo_id_unique" | "projects_github_full_name_unique")
        ) =>
        {
            crate::Error::Query(diesel::result::Error::DatabaseError(
                diesel::result::DatabaseErrorKind::SerializationFailure,
                info,
            ))
        },
        other => other,
    }
}

fn map_reconcile_project_conflict(error: crate::Error) -> crate::Error {
    match error {
        crate::Error::Query(diesel::result::Error::DatabaseError(
            diesel::result::DatabaseErrorKind::UniqueViolation,
            info,
        )) if matches!(
            info.constraint_name(),
            Some(
                "projects_slug_unique"
                    | "projects_github_repo_id_unique"
                    | "projects_github_full_name_unique"
            )
        ) =>
        {
            crate::Error::Query(diesel::result::Error::DatabaseError(
                diesel::result::DatabaseErrorKind::SerializationFailure,
                info,
            ))
        },
        other => other,
    }
}

pub async fn upsert_project(
    connection: &mut crate::WriteConnection<'_>,
    input: &UpsertProjectInput,
) -> Result<UpsertProjectOutcome, crate::Error> {
    let existing_managed: Option<Option<crate::types::Tautology>> = crate::schema::projects::table
        .filter(crate::schema::projects::slug.eq(&input.slug))
        .select(crate::schema::projects::managed_in_git)
        .load_at_most_one(connection)
        .await?;
    if existing_managed.flatten().is_some() {
        return Ok(UpsertProjectOutcome::ManagedInGit);
    }
    let conflicting: Vec<crate::types::ProjectId> = crate::schema::projects::table
        .filter(crate::schema::projects::slug.ne(&input.slug))
        .filter(
            crate::schema::projects::github_repo_id.eq(Some(input.github_repo_id)).or(
                crate::schema::projects::github_owner
                    .eq(&input.github_owner)
                    .and(crate::schema::projects::github_repo.eq(&input.github_repo)),
            ),
        )
        .select(crate::schema::projects::id)
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?;
    if !conflicting.is_empty() {
        return Ok(UpsertProjectOutcome::RepoConflict);
    }
    let now = connection.now();
    let public_id = crate::types::Uuidv7::new(now);
    let trusted_authors_only = input.trust_policy.trusted_authors_only();
    let trusted_authors = input.trust_policy.stored_authors();
    let allow_forks = input.trust_policy.allow_forks();
    let default_branch = input.default_branch.clone().unwrap_or_else(|| {
        crate::types::NonEmptyText::try_from("main".to_owned()).unwrap_or_else(|_| unreachable!())
    });
    let mode = input.mode.unwrap_or(crate::types::ProjectMode::Gate);
    let insert = diesel::insert_into(crate::schema::projects::table)
        .values((
            crate::schema::projects::public_id.eq(public_id),
            crate::schema::projects::slug.eq(&input.slug),
            crate::schema::projects::github_owner.eq(&input.github_owner),
            crate::schema::projects::github_repo.eq(&input.github_repo),
            crate::schema::projects::github_repo_id.eq(Some(input.github_repo_id)),
            crate::schema::projects::installation_id.eq(Some(input.installation_id)),
            crate::schema::projects::default_branch.eq(&default_branch),
            crate::schema::projects::visibility.eq(input.visibility),
            crate::schema::projects::trusted_authors_only.eq(trusted_authors_only),
            crate::schema::projects::trusted_authors.eq(&trusted_authors),
            crate::schema::projects::allow_forks.eq(allow_forks),
            crate::schema::projects::default_labels.eq(&input.default_labels),
            crate::schema::projects::synced_config_toml.eq(None::<crate::types::ConfigToml>),
            crate::schema::projects::config_override_toml.eq(input.config_override_toml.as_ref()),
            crate::schema::projects::cache_name.eq(input.cache_name.as_ref()),
            crate::schema::projects::enabled.eq(input.enabled),
            crate::schema::projects::managed_in_git.eq(None::<crate::types::Tautology>),
            crate::schema::projects::mode.eq(Some(mode)),
            crate::schema::projects::created_at.eq(now),
            crate::schema::projects::updated_at.eq(now),
        ))
        .on_conflict(crate::schema::projects::slug);
    if input.create_only {
        let row: Option<ProjectRow> = insert
            .do_nothing()
            .returning(ProjectRow::as_select())
            .get_at_most_one(connection)
            .await
            .map_err(map_project_repo_conflict)?;
        return match row {
            Some(row) => Ok(UpsertProjectOutcome::Upserted(Box::new(Project::from_row(row)?))),
            None => Ok(UpsertProjectOutcome::SlugConflict),
        };
    }
    let upsert = insert.do_update().set((
        crate::schema::projects::github_owner.eq(&input.github_owner),
        crate::schema::projects::github_repo.eq(&input.github_repo),
        crate::schema::projects::github_repo_id.eq(Some(input.github_repo_id)),
        crate::schema::projects::installation_id.eq(Some(input.installation_id)),
        input
            .default_branch
            .as_ref()
            .map(|branch| crate::schema::projects::default_branch.eq(branch)),
        crate::schema::projects::visibility.eq(input.visibility),
        input.mode.map(|mode| crate::schema::projects::mode.eq(Some(mode))),
        crate::schema::projects::trusted_authors_only.eq(trusted_authors_only),
        crate::schema::projects::trusted_authors.eq(&trusted_authors),
        crate::schema::projects::allow_forks.eq(allow_forks),
        crate::schema::projects::default_labels.eq(&input.default_labels),
        crate::schema::projects::config_override_toml.eq(input.config_override_toml.as_ref()),
        crate::schema::projects::cache_name.eq(input.cache_name.as_ref()),
        crate::schema::projects::enabled.eq(input.enabled),
        crate::schema::projects::updated_at.eq(now),
    ));
    let row: Option<ProjectRow> = diesel::query_dsl::methods::FilterDsl::filter(
        upsert,
        crate::schema::projects::managed_in_git.is_null(),
    )
    .returning(ProjectRow::as_select())
    .get_at_most_one(connection)
    .await
    .map_err(map_project_repo_conflict)?;
    match row {
        Some(project) => Ok(UpsertProjectOutcome::Upserted(Box::new(Project::from_row(project)?))),
        None => Ok(UpsertProjectOutcome::ManagedInGit),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclaredInstallation {
    Explicit(crate::types::PositiveBigint),
    Resolved(crate::types::PositiveBigint),
    NotInstalled,
    Unresolved,
}

impl DeclaredInstallation {
    #[must_use]
    pub const fn explicit_id(self) -> Option<crate::types::PositiveBigint> {
        match self {
            Self::Explicit(id) => Some(id),
            Self::Resolved(_) | Self::NotInstalled | Self::Unresolved => None,
        }
    }

    #[must_use]
    pub const fn installation_id(self) -> Option<crate::types::PositiveBigint> {
        match self {
            Self::Explicit(id) | Self::Resolved(id) => Some(id),
            Self::NotInstalled | Self::Unresolved => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclaredGithubRepoId {
    Explicit(crate::types::PositiveBigint),
    Resolved(crate::types::PositiveBigint),
    NotVisible,
    Unresolved,
}

impl DeclaredGithubRepoId {
    #[must_use]
    pub const fn explicit_id(self) -> Option<crate::types::PositiveBigint> {
        match self {
            Self::Explicit(id) => Some(id),
            Self::Resolved(_) | Self::NotVisible | Self::Unresolved => None,
        }
    }

    #[must_use]
    pub const fn repo_id(self) -> Option<crate::types::PositiveBigint> {
        match self {
            Self::Explicit(id) | Self::Resolved(id) => Some(id),
            Self::NotVisible | Self::Unresolved => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is one setting of projects.toml")]
pub struct DeclaredProject {
    pub slug: crate::types::ProjectSlug,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub github_repo_id: DeclaredGithubRepoId,
    pub installation: DeclaredInstallation,
    pub default_branch: crate::types::NonEmptyText,
    pub visibility: crate::types::ProjectVisibility,
    pub mode: crate::types::ProjectMode,
    pub trust_policy: crate::types::ci::TrustPolicy,
    pub default_labels: crate::types::ci::Labels,
    pub config_override_toml: Option<crate::types::ConfigToml>,
    pub cache_name: Option<crate::types::nix_cache::NixCacheName>,
    pub cache_push_branches: crate::types::ci::CachePushBranches,
    pub hold_bot_pull_requests: bool,
    pub before_merge_check: bool,
    pub raise_pull_requests: bool,
    pub reuse_pull_request_results: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DuplicateProjectField {
    Slug,
    GithubRepoId,
    Repo,
}

impl DuplicateProjectField {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Slug => "slug",
            Self::GithubRepoId => "github_repo_id",
            Self::Repo => "repo",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeclaredProjectsError {
    TooMany { count: usize, max: u16 },
    Duplicate { field: DuplicateProjectField, value: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredProjects(Vec<DeclaredProject>);

impl DeclaredProjects {
    pub fn try_new(entries: Vec<DeclaredProject>) -> Result<Self, DeclaredProjectsError> {
        if entries.len() > usize::from(DECLARED_PROJECTS_MAX) {
            return Err(DeclaredProjectsError::TooMany {
                count: entries.len(),
                max: DECLARED_PROJECTS_MAX,
            });
        }
        let mut seen_slugs = std::collections::BTreeSet::new();
        let mut seen_repo_ids = std::collections::BTreeSet::new();
        let mut seen_repos = std::collections::BTreeSet::new();
        for entry in &entries {
            if !seen_slugs.insert(entry.slug.as_str()) {
                return Err(DeclaredProjectsError::Duplicate {
                    field: DuplicateProjectField::Slug,
                    value: entry.slug.as_str().to_owned(),
                });
            }
            if let Some(repo_id) = entry.github_repo_id.repo_id()
                && !seen_repo_ids.insert(*repo_id)
            {
                return Err(DeclaredProjectsError::Duplicate {
                    field: DuplicateProjectField::GithubRepoId,
                    value: (*repo_id).to_string(),
                });
            }
            let repo_key = (
                entry.github_owner.as_str().to_ascii_lowercase(),
                entry.github_repo.as_str().to_ascii_lowercase(),
            );
            if !seen_repos.insert(repo_key) {
                return Err(DeclaredProjectsError::Duplicate {
                    field: DuplicateProjectField::Repo,
                    value: format!(
                        "{}/{}",
                        entry.github_owner.as_str(),
                        entry.github_repo.as_str()
                    ),
                });
            }
        }
        assert!(entries.len() <= usize::from(DECLARED_PROJECTS_MAX));
        Ok(Self(entries))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[DeclaredProject] {
        &self.0
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn set_installation(&mut self, index: usize, installation: DeclaredInstallation) {
        assert!(index < self.0.len(), "declared project index {index} out of bounds");
        self.0[index].installation = installation;
    }

    pub fn set_github_repo_id(&mut self, index: usize, github_repo_id: DeclaredGithubRepoId) {
        assert!(index < self.0.len(), "declared project index {index} out of bounds");
        self.0[index].github_repo_id = github_repo_id;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisabledProject {
    pub id: crate::types::ProjectId,
    pub slug: crate::types::ProjectSlug,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects)]
struct DisabledProjectRow {
    id: crate::types::ProjectId,
    slug: crate::types::ProjectSlug,
    github_owner: crate::types::GithubLogin,
    github_repo: crate::types::GithubRepoName,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects)]
struct ExistingProjectMatchRow {
    id: crate::types::ProjectId,
    slug: crate::types::ProjectSlug,
    github_owner: crate::types::GithubLogin,
    github_repo: crate::types::GithubRepoName,
    github_repo_id: Option<crate::types::PositiveBigint>,
    installation_id: Option<crate::types::PositiveBigint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum ReconcileGitProjectsOutcome {
    Reconciled { upserted: Vec<Project>, disabled: Vec<DisabledProject> },
    Conflict { slug: crate::types::ProjectSlug },
}

pub async fn reconcile_git_projects(
    connection: &mut crate::WriteConnection<'_>,
    declared: &DeclaredProjects,
) -> Result<ReconcileGitProjectsOutcome, crate::Error> {
    let entries = declared.as_slice();
    assert!(entries.len() <= usize::from(DECLARED_PROJECTS_MAX));
    let mut seen_resolved_repo_ids = std::collections::BTreeSet::new();
    for entry in entries {
        if let Some(repo_id) = entry.github_repo_id.repo_id()
            && !seen_resolved_repo_ids.insert(*repo_id)
        {
            return Ok(ReconcileGitProjectsOutcome::Conflict { slug: entry.slug.clone() });
        }
    }
    let candidates: Vec<ExistingProjectMatchRow> = if entries.is_empty() {
        Vec::new()
    } else {
        let slugs: Vec<&crate::types::ProjectSlug> =
            entries.iter().map(|entry| &entry.slug).collect();
        let repo_ids: Vec<Option<crate::types::PositiveBigint>> =
            entries.iter().filter_map(|entry| entry.github_repo_id.repo_id()).map(Some).collect();
        let owners: Vec<&crate::types::GithubLogin> =
            entries.iter().map(|entry| &entry.github_owner).collect();
        let repos: Vec<&crate::types::GithubRepoName> =
            entries.iter().map(|entry| &entry.github_repo).collect();
        let full_names: Vec<String> = entries
            .iter()
            .map(|entry| {
                format!(
                    "{}{REPO_FULL_NAME_SEPARATOR}{}",
                    entry.github_owner.as_str(),
                    entry.github_repo.as_str()
                )
            })
            .collect();
        let entries_count = u16::try_from(entries.len())
            .unwrap_or_else(|_| unreachable!("bounded by DECLARED_PROJECTS_MAX"));
        let match_cap = entries_count
            .checked_mul(PROJECT_MATCH_KEYS_PER_ENTRY)
            .unwrap_or_else(|| unreachable!("DECLARED_PROJECTS_MAX * 3 fits in u16"));
        let rows = crate::schema::projects::table
            .filter(
                crate::schema::projects::slug
                    .eq_any(&slugs)
                    .or(crate::schema::projects::github_repo_id.eq_any(&repo_ids))
                    .or(crate::schema::projects::github_owner
                        .eq_any(&owners)
                        .and(crate::schema::projects::github_repo.eq_any(&repos))
                        .and(
                            database_schema::sql_functions::concat_github_repo_full_name(
                                REPO_FULL_NAME_SEPARATOR,
                                crate::schema::projects::github_owner,
                                crate::schema::projects::github_repo,
                            )
                            .eq_any(&full_names),
                        )),
            )
            .select(ExistingProjectMatchRow::as_select())
            .order(crate::schema::projects::id.asc())
            .for_update()
            .load_at_most(connection, match_cap)
            .await?;
        assert!(rows.len() <= usize::from(match_cap));
        rows
    };

    let mut matched = Vec::with_capacity(entries.len());
    let mut seen_existing = std::collections::BTreeSet::new();
    for entry in entries {
        let existing: Vec<&ExistingProjectMatchRow> = candidates
            .iter()
            .filter(|candidate| {
                let by_repo_id = entry
                    .github_repo_id
                    .repo_id()
                    .is_some_and(|entry_repo_id| candidate.github_repo_id == Some(entry_repo_id));
                let by_slug = candidate.slug == entry.slug;
                let by_repo = candidate.github_owner == entry.github_owner
                    && candidate.github_repo == entry.github_repo;
                by_repo_id || by_slug || by_repo
            })
            .collect();
        assert!(existing.len() <= usize::from(PROJECT_MATCH_KEYS_PER_ENTRY));
        let existing_row = match existing.as_slice() {
            [] => None,
            [single] => {
                if !seen_existing.insert(single.id) {
                    return Ok(ReconcileGitProjectsOutcome::Conflict { slug: entry.slug.clone() });
                }
                match (single.github_repo_id, entry.github_repo_id.repo_id()) {
                    (Some(existing_repo_id), Some(entry_repo_id))
                        if existing_repo_id != entry_repo_id =>
                    {
                        return Ok(ReconcileGitProjectsOutcome::Conflict {
                            slug: entry.slug.clone(),
                        });
                    },
                    (Some(_), None)
                        if !single
                            .github_owner
                            .as_str()
                            .eq_ignore_ascii_case(entry.github_owner.as_str())
                            || !single
                                .github_repo
                                .as_str()
                                .eq_ignore_ascii_case(entry.github_repo.as_str()) =>
                    {
                        return Ok(ReconcileGitProjectsOutcome::Conflict {
                            slug: entry.slug.clone(),
                        });
                    },
                    _ => Some((single.id, single.github_repo_id, single.installation_id)),
                }
            },
            [_, _, ..] => {
                return Ok(ReconcileGitProjectsOutcome::Conflict { slug: entry.slug.clone() });
            },
        };
        matched.push((existing_row, entry));
    }

    let now = connection.now();
    let mut upserted = Vec::with_capacity(entries.len());
    let mut kept_ids = Vec::with_capacity(entries.len());
    for (existing_row, entry) in matched {
        let trusted_authors_only = entry.trust_policy.trusted_authors_only();
        let trusted_authors = entry.trust_policy.stored_authors();
        let allow_forks = entry.trust_policy.allow_forks();
        let row: ProjectRow =
            if let Some((project_id, existing_repo_id, existing_installation_id)) = existing_row {
                let next_github_repo_id = match entry.github_repo_id {
                    DeclaredGithubRepoId::Explicit(id) | DeclaredGithubRepoId::Resolved(id) => {
                        Some(id)
                    },
                    DeclaredGithubRepoId::NotVisible => None,
                    DeclaredGithubRepoId::Unresolved => existing_repo_id,
                };
                let next_installation_id = match entry.installation {
                    DeclaredInstallation::Explicit(id) | DeclaredInstallation::Resolved(id) => {
                        Some(id)
                    },
                    DeclaredInstallation::NotInstalled => None,
                    DeclaredInstallation::Unresolved => existing_installation_id,
                };
                diesel::update(
                    crate::schema::projects::table
                        .filter(crate::schema::projects::id.eq(project_id)),
                )
                .set((
                    crate::schema::projects::slug.eq(&entry.slug),
                    crate::schema::projects::github_owner.eq(&entry.github_owner),
                    crate::schema::projects::github_repo.eq(&entry.github_repo),
                    crate::schema::projects::github_repo_id.eq(next_github_repo_id),
                    crate::schema::projects::installation_id.eq(next_installation_id),
                    crate::schema::projects::default_branch.eq(&entry.default_branch),
                    crate::schema::projects::visibility.eq(entry.visibility),
                    crate::schema::projects::mode.eq(Some(entry.mode)),
                    crate::schema::projects::trusted_authors_only.eq(trusted_authors_only),
                    crate::schema::projects::trusted_authors.eq(&trusted_authors),
                    crate::schema::projects::allow_forks.eq(allow_forks),
                    crate::schema::projects::default_labels.eq(&entry.default_labels),
                    crate::schema::projects::config_override_toml
                        .eq(entry.config_override_toml.as_ref()),
                    crate::schema::projects::cache_name.eq(entry.cache_name.as_ref()),
                    crate::schema::projects::cache_push_branches
                        .eq(Some(&entry.cache_push_branches)),
                    crate::schema::projects::enabled.eq(entry.enabled),
                    crate::schema::projects::managed_in_git.eq(Some(crate::types::Tautology)),
                    crate::schema::projects::hold_bot_pull_requests
                        .eq(entry.hold_bot_pull_requests.then_some(crate::types::Tautology)),
                    crate::schema::projects::before_merge_check
                        .eq(entry.before_merge_check.then_some(crate::types::Tautology)),
                    crate::schema::projects::raise_pull_requests
                        .eq(entry.raise_pull_requests.then_some(crate::types::Tautology)),
                    crate::schema::projects::ignore_pull_request_results
                        .eq((!entry.reuse_pull_request_results).then_some(crate::types::Tautology)),
                    crate::schema::projects::updated_at.eq(now),
                ))
                .returning(ProjectRow::as_select())
                .get_one(connection)
                .await
                .map_err(map_reconcile_project_conflict)?
            } else {
                let public_id = crate::types::Uuidv7::new(now);
                diesel::insert_into(crate::schema::projects::table)
                    .values((
                        crate::schema::projects::public_id.eq(public_id),
                        crate::schema::projects::slug.eq(&entry.slug),
                        crate::schema::projects::github_owner.eq(&entry.github_owner),
                        crate::schema::projects::github_repo.eq(&entry.github_repo),
                        crate::schema::projects::github_repo_id.eq(entry.github_repo_id.repo_id()),
                        crate::schema::projects::installation_id
                            .eq(entry.installation.installation_id()),
                        crate::schema::projects::default_branch.eq(&entry.default_branch),
                        crate::schema::projects::visibility.eq(entry.visibility),
                        crate::schema::projects::mode.eq(Some(entry.mode)),
                        crate::schema::projects::trusted_authors_only.eq(trusted_authors_only),
                        crate::schema::projects::trusted_authors.eq(&trusted_authors),
                        crate::schema::projects::allow_forks.eq(allow_forks),
                        crate::schema::projects::default_labels.eq(&entry.default_labels),
                        crate::schema::projects::synced_config_toml
                            .eq(None::<crate::types::ConfigToml>),
                        crate::schema::projects::config_override_toml
                            .eq(entry.config_override_toml.as_ref()),
                        crate::schema::projects::cache_name.eq(entry.cache_name.as_ref()),
                        crate::schema::projects::cache_push_branches
                            .eq(Some(&entry.cache_push_branches)),
                        crate::schema::projects::enabled.eq(entry.enabled),
                        crate::schema::projects::managed_in_git.eq(Some(crate::types::Tautology)),
                        crate::schema::projects::hold_bot_pull_requests
                            .eq(entry.hold_bot_pull_requests.then_some(crate::types::Tautology)),
                        crate::schema::projects::before_merge_check
                            .eq(entry.before_merge_check.then_some(crate::types::Tautology)),
                        crate::schema::projects::raise_pull_requests
                            .eq(entry.raise_pull_requests.then_some(crate::types::Tautology)),
                        crate::schema::projects::ignore_pull_request_results
                            .eq((!entry.reuse_pull_request_results)
                                .then_some(crate::types::Tautology)),
                        crate::schema::projects::created_at.eq(now),
                        crate::schema::projects::updated_at.eq(now),
                    ))
                    .returning(ProjectRow::as_select())
                    .get_one(connection)
                    .await
                    .map_err(map_reconcile_project_conflict)?
            };
        kept_ids.push(row.id);
        upserted.push(Project::from_row(row)?);
    }
    assert_eq!(upserted.len(), entries.len());
    assert_eq!(kept_ids.len(), entries.len());

    let disabled_rows: Vec<DisabledProjectRow> = diesel::update(
        crate::schema::projects::table
            .filter(crate::schema::projects::managed_in_git.is_not_null())
            .filter(crate::schema::projects::enabled.eq(true))
            .filter(diesel::dsl::not(crate::schema::projects::id.eq_any(&kept_ids))),
    )
    .set((crate::schema::projects::enabled.eq(false), crate::schema::projects::updated_at.eq(now)))
    .returning(DisabledProjectRow::as_select())
    .get_at_most(connection, DISABLE_BATCH_MAX)
    .await?;
    let disabled = disabled_rows
        .into_iter()
        .map(|row| DisabledProject {
            id: row.id,
            slug: row.slug,
            github_owner: row.github_owner,
            github_repo: row.github_repo,
        })
        .collect();
    Ok(ReconcileGitProjectsOutcome::Reconciled { upserted, disabled })
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs)]
struct LatestFlakeChecksRow {
    project_id: crate::types::ProjectId,
    root_flake_has_x86_64_linux_checks: Option<bool>,
}

const _: () = assert!(crate::types::insights::INSIGHT_PROJECTS_MAX >= DECLARED_PROJECTS_MAX);

pub async fn list_insight_projects(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<Project>, crate::Error> {
    let rows: Vec<ProjectRow> = crate::schema::projects::table
        .filter(crate::schema::projects::enabled.eq(true))
        .order(crate::schema::projects::id.asc())
        .select(ProjectRow::as_select())
        .load_at_most(connection, crate::types::insights::INSIGHT_PROJECTS_MAX)
        .await?;
    rows.into_iter().map(Project::from_row).collect()
}

pub async fn list_projects(
    connection: &mut crate::ReadConnection<'_>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<ListedProject>, crate::Error> {
    let rows: Vec<ListedProjectRow> = crate::schema::projects::table
        .select(ListedProjectRow::as_select())
        .order(crate::schema::projects::id.asc())
        .load_up_to(connection, limit)
        .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let project_ids: Vec<crate::types::ProjectId> = rows.iter().map(|row| row.project.id).collect();
    let checks_limit = u16::try_from(project_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by list_projects limit"));
    let latest_checks: Vec<LatestFlakeChecksRow> = crate::schema::runs::table
        .filter(crate::schema::runs::project_id.eq_any(&project_ids))
        .filter(crate::schema::runs::root_flake_has_x86_64_linux_checks.is_not_null())
        .distinct_on(crate::schema::runs::project_id)
        .order((crate::schema::runs::project_id.asc(), crate::schema::runs::id.desc()))
        .select(LatestFlakeChecksRow::as_select())
        .load_at_most(connection, checks_limit)
        .await?;
    assert!(latest_checks.len() <= project_ids.len());
    let mut checks_by_project = std::collections::BTreeMap::new();
    for row in latest_checks {
        let Some(value) = row.root_flake_has_x86_64_linux_checks else {
            return Err(crate::Error::Query(diesel::result::Error::DeserializationError(
                format!(
                    "project {}: IS NOT NULL filter returned NULL \
                     root_flake_has_x86_64_linux_checks",
                    *row.project_id
                )
                .into(),
            )));
        };
        let previous = checks_by_project.insert(row.project_id, value);
        assert!(previous.is_none(), "DISTINCT ON (project_id) returned duplicate project_id");
    }
    rows.into_iter()
        .map(|row| {
            let last_run_has_x86_64_linux_checks = checks_by_project.get(&row.project.id).copied();
            let config_sync_error = match (row.config_sync_error, row.config_sync_error_at) {
                (Some(message), Some(at)) => Some(ConfigSyncError { message, at }),
                (None, None) => None,
                _ => {
                    return Err(crate::Error::Query(diesel::result::Error::DeserializationError(
                        "unpaired project config sync error".into(),
                    )));
                },
            };
            Ok(ListedProject {
                project: Project::from_row(row.project)?,
                last_run_has_x86_64_linux_checks,
                config_sync_error,
            })
        })
        .collect()
}

pub async fn list_project_repo_identities(
    connection: &mut crate::ReadConnection<'_>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<ProjectRepoIdentity>, crate::Error> {
    crate::schema::projects::table
        .select(ProjectRepoIdentity::as_select())
        .order(crate::schema::projects::id.asc())
        .load_up_to(connection, limit)
        .await
}

pub async fn get_project(
    connection: &mut crate::ReadConnection<'_>,
    id: crate::types::ProjectId,
) -> Result<Project, crate::Error> {
    let row: ProjectRow = crate::schema::projects::table
        .filter(crate::schema::projects::id.eq(id))
        .select(ProjectRow::as_select())
        .load_one(connection)
        .await?;
    Project::from_row(row)
}

pub async fn find_project_by_id(
    connection: &mut crate::ReadConnection<'_>,
    id: crate::types::ProjectId,
) -> Result<Option<Project>, crate::Error> {
    let row: Option<ProjectRow> = crate::schema::projects::table
        .filter(crate::schema::projects::id.eq(id))
        .select(ProjectRow::as_select())
        .load_at_most_one(connection)
        .await?;
    row.map(Project::from_row).transpose()
}

pub async fn find_project_by_slug(
    connection: &mut crate::ReadConnection<'_>,
    slug: &crate::types::ProjectSlug,
) -> Result<Option<Project>, crate::Error> {
    let row: Option<ProjectRow> = crate::schema::projects::table
        .filter(crate::schema::projects::slug.eq(slug))
        .select(ProjectRow::as_select())
        .load_at_most_one(connection)
        .await?;
    row.map(Project::from_row).transpose()
}

pub async fn get_synced_config(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Option<crate::types::ConfigToml>, crate::Error> {
    crate::schema::projects::table
        .find(project_id)
        .select(crate::schema::projects::synced_config_toml)
        .load_one(connection)
        .await
}

pub async fn find_project_by_github_repo_id(
    connection: &mut crate::ReadConnection<'_>,
    github_repo_id: crate::types::PositiveBigint,
) -> Result<Option<Project>, crate::Error> {
    let row: Option<ProjectRow> = crate::schema::projects::table
        .filter(crate::schema::projects::github_repo_id.eq(Some(github_repo_id)))
        .select(ProjectRow::as_select())
        .load_at_most_one(connection)
        .await?;
    row.map(Project::from_row).transpose()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum UpdateInstallationIdOutcome {
    Updated,
    Unchanged,
}

pub async fn update_project_installation_id(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    expected_installation_id: Option<crate::types::PositiveBigint>,
    next_installation_id: Option<crate::types::PositiveBigint>,
) -> Result<UpdateInstallationIdOutcome, crate::Error> {
    assert_ne!(
        expected_installation_id, next_installation_id,
        "update_project_installation_id requires a distinct target installation_id"
    );
    let now = connection.now();
    let updated = match expected_installation_id {
        Some(expected_id) => {
            diesel::update(
                crate::schema::projects::table
                    .filter(crate::schema::projects::id.eq(project_id))
                    .filter(crate::schema::projects::installation_id.eq(Some(expected_id))),
            )
            .set((
                crate::schema::projects::installation_id.eq(next_installation_id),
                crate::schema::projects::updated_at.eq(now),
            ))
            .execute_at_most_one(connection)
            .await?
        },
        None => {
            diesel::update(
                crate::schema::projects::table
                    .filter(crate::schema::projects::id.eq(project_id))
                    .filter(crate::schema::projects::installation_id.is_null()),
            )
            .set((
                crate::schema::projects::installation_id.eq(next_installation_id),
                crate::schema::projects::updated_at.eq(now),
            ))
            .execute_at_most_one(connection)
            .await?
        },
    };
    Ok(if updated {
        UpdateInstallationIdOutcome::Updated
    } else {
        UpdateInstallationIdOutcome::Unchanged
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum UpdateGithubRepoIdOutcome {
    Updated,
    Unchanged,
    Conflict,
}

pub async fn update_project_github_repo_id(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    expected_github_repo_id: Option<crate::types::PositiveBigint>,
    next_github_repo_id: Option<crate::types::PositiveBigint>,
) -> Result<UpdateGithubRepoIdOutcome, crate::Error> {
    assert_ne!(
        expected_github_repo_id, next_github_repo_id,
        "update_project_github_repo_id requires a distinct target github_repo_id"
    );
    if let Some(target_repo_id) = next_github_repo_id {
        let conflicting: Vec<crate::types::ProjectId> = crate::schema::projects::table
            .filter(crate::schema::projects::id.ne(project_id))
            .filter(crate::schema::projects::github_repo_id.eq(Some(target_repo_id)))
            .select(crate::schema::projects::id)
            .load_up_to(connection, std::num::NonZeroU16::MIN)
            .await?;
        if !conflicting.is_empty() {
            return Ok(UpdateGithubRepoIdOutcome::Conflict);
        }
    }
    let now = connection.now();
    let result = match expected_github_repo_id {
        Some(expected_id) => {
            diesel::update(
                crate::schema::projects::table
                    .filter(crate::schema::projects::id.eq(project_id))
                    .filter(crate::schema::projects::github_repo_id.eq(Some(expected_id))),
            )
            .set((
                crate::schema::projects::github_repo_id.eq(next_github_repo_id),
                crate::schema::projects::updated_at.eq(now),
            ))
            .execute_at_most_one(connection)
            .await
        },
        None => {
            diesel::update(
                crate::schema::projects::table
                    .filter(crate::schema::projects::id.eq(project_id))
                    .filter(crate::schema::projects::github_repo_id.is_null()),
            )
            .set((
                crate::schema::projects::github_repo_id.eq(next_github_repo_id),
                crate::schema::projects::updated_at.eq(now),
            ))
            .execute_at_most_one(connection)
            .await
        },
    };
    let updated = result.map_err(map_project_repo_conflict)?;
    Ok(if updated {
        UpdateGithubRepoIdOutcome::Updated
    } else {
        UpdateGithubRepoIdOutcome::Unchanged
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnresolvedGithubProject {
    pub id: crate::types::ProjectId,
    pub slug: crate::types::ProjectSlug,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub github_repo_id: Option<crate::types::PositiveBigint>,
    pub installation_id: Option<crate::types::PositiveBigint>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects)]
struct UnresolvedGithubProjectRow {
    id: crate::types::ProjectId,
    slug: crate::types::ProjectSlug,
    github_owner: crate::types::GithubLogin,
    github_repo: crate::types::GithubRepoName,
    github_repo_id: Option<crate::types::PositiveBigint>,
    installation_id: Option<crate::types::PositiveBigint>,
}

pub async fn list_git_projects_needing_github_resolution(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<UnresolvedGithubProject>, crate::Error> {
    let rows: Vec<UnresolvedGithubProjectRow> = crate::schema::projects::table
        .filter(crate::schema::projects::managed_in_git.is_not_null())
        .filter(crate::schema::projects::enabled.eq(true))
        .filter(
            crate::schema::projects::installation_id
                .is_null()
                .or(crate::schema::projects::github_repo_id.is_null()),
        )
        .select(UnresolvedGithubProjectRow::as_select())
        .order(crate::schema::projects::id.asc())
        .load_at_most(connection, DECLARED_PROJECTS_MAX)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| UnresolvedGithubProject {
            id: row.id,
            slug: row.slug,
            github_owner: row.github_owner,
            github_repo: row.github_repo,
            github_repo_id: row.github_repo_id,
            installation_id: row.installation_id,
        })
        .collect())
}

pub async fn list_enabled_git_projects_for_config_sync(
    connection: &mut crate::ReadConnection<'_>,
    filter_ids: Option<&[crate::types::ProjectId]>,
) -> Result<Vec<Project>, crate::Error> {
    if let Some(ids) = filter_ids {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        assert!(
            ids.len() <= usize::from(DECLARED_PROJECTS_MAX),
            "list_enabled_git_projects_for_config_sync exceeded DECLARED_PROJECTS_MAX"
        );
    }
    let mut query = crate::schema::projects::table
        .filter(crate::schema::projects::managed_in_git.is_not_null())
        .filter(crate::schema::projects::enabled.eq(true))
        .filter(crate::schema::projects::installation_id.is_not_null())
        .select(ProjectRow::as_select())
        .order(crate::schema::projects::id.asc())
        .into_boxed();
    if let Some(ids) = filter_ids {
        query = query.filter(crate::schema::projects::id.eq_any(ids));
    }
    let rows: Vec<ProjectRow> = query.load_at_most(connection, DECLARED_PROJECTS_MAX).await?;
    assert!(rows.len() <= usize::from(DECLARED_PROJECTS_MAX));
    rows.into_iter().map(Project::from_row).collect()
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::project_secrets)]
pub struct ProjectSecretMeta {
    pub id: crate::types::ProjectSecretId,
    pub project_id: crate::types::ProjectId,
    pub name: crate::types::ci::SecretName,
    pub branch_pattern: crate::types::ci::BranchPattern,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredProjectSecret {
    pub meta: ProjectSecretMeta,
    pub ciphertext: crate::types::SealedBytea<seal::Sensitive>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::project_secrets)]
struct ProjectSecretRow {
    id: crate::types::ProjectSecretId,
    project_id: crate::types::ProjectId,
    name: crate::types::ci::SecretName,
    branch_pattern: crate::types::ci::BranchPattern,
    ciphertext: crate::types::SealedBytea<seal::Sensitive>,
    created_at: time::OffsetDateTime,
    updated_at: time::OffsetDateTime,
}

impl From<ProjectSecretRow> for StoredProjectSecret {
    fn from(row: ProjectSecretRow) -> Self {
        Self {
            meta: ProjectSecretMeta {
                id: row.id,
                project_id: row.project_id,
                name: row.name,
                branch_pattern: row.branch_pattern,
                created_at: row.created_at,
                updated_at: row.updated_at,
            },
            ciphertext: row.ciphertext,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectSecretWrite {
    Upsert,
    Create,
    Rotate(crate::types::ProjectSecretId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum UpsertProjectSecretOutcome {
    Upserted(ProjectSecretMeta),
    AlreadyExists,
    SecretNotFound,
    ProjectNotFound,
    LimitReached,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum ListProjectSecretsOutcome {
    Listed(Vec<ProjectSecretMeta>),
    ProjectNotFound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum DeleteProjectSecretOutcome {
    Deleted,
    NotFound,
}

pub async fn list_project_secrets(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<ListProjectSecretsOutcome, crate::Error> {
    assert!(*project_id > 0);
    let exists: Option<crate::types::ProjectId> = crate::schema::projects::table
        .filter(crate::schema::projects::id.eq(project_id))
        .select(crate::schema::projects::id)
        .load_at_most_one(connection)
        .await?;
    let Some(found_project_id) = exists else {
        return Ok(ListProjectSecretsOutcome::ProjectNotFound);
    };
    assert_eq!(found_project_id, project_id);
    let rows: Vec<ProjectSecretMeta> = crate::schema::project_secrets::table
        .filter(crate::schema::project_secrets::project_id.eq(project_id))
        .select(ProjectSecretMeta::as_select())
        .order((
            crate::schema::project_secrets::name.asc(),
            crate::schema::project_secrets::branch_pattern.asc(),
            crate::schema::project_secrets::id.asc(),
        ))
        .load_at_most(connection, SECRETS_PER_PROJECT_MAX)
        .await?;
    assert!(rows.len() <= usize::from(SECRETS_PER_PROJECT_MAX));
    for row in &rows {
        assert!(*row.id > 0);
        assert_eq!(row.project_id, project_id);
        assert!(row.updated_at >= row.created_at);
    }
    Ok(ListProjectSecretsOutcome::Listed(rows))
}

pub async fn delete_project_secret(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    secret_id: crate::types::ProjectSecretId,
) -> Result<DeleteProjectSecretOutcome, crate::Error> {
    assert!(*project_id > 0);
    assert!(*secret_id > 0);
    let deleted = diesel::delete(
        crate::schema::project_secrets::table
            .filter(crate::schema::project_secrets::id.eq(secret_id))
            .filter(crate::schema::project_secrets::project_id.eq(project_id)),
    )
    .execute_at_most_one(connection)
    .await?;
    if deleted {
        Ok(DeleteProjectSecretOutcome::Deleted)
    } else {
        Ok(DeleteProjectSecretOutcome::NotFound)
    }
}

pub async fn upsert_project_secret(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    name: &crate::types::ci::SecretName,
    branch_pattern: &crate::types::ci::BranchPattern,
    write: ProjectSecretWrite,
    ciphertext: &crate::types::SealedBytea<seal::Sensitive>,
) -> Result<UpsertProjectSecretOutcome, crate::Error> {
    let now = connection.now();
    if let ProjectSecretWrite::Rotate(secret_id) = write {
        let rotated: Option<ProjectSecretMeta> = diesel::update(
            crate::schema::project_secrets::table
                .filter(crate::schema::project_secrets::project_id.eq(project_id))
                .filter(crate::schema::project_secrets::id.eq(secret_id))
                .filter(crate::schema::project_secrets::name.eq(name))
                .filter(crate::schema::project_secrets::branch_pattern.eq(branch_pattern)),
        )
        .set((
            crate::schema::project_secrets::ciphertext.eq(ciphertext),
            crate::schema::project_secrets::updated_at.eq(now),
        ))
        .returning(ProjectSecretMeta::as_select())
        .get_at_most_one(connection)
        .await?;
        let Some(row) = rotated else {
            return Ok(UpsertProjectSecretOutcome::SecretNotFound);
        };
        assert_eq!(row.id, secret_id);
        assert_eq!(row.project_id, project_id);
        return Ok(UpsertProjectSecretOutcome::Upserted(row));
    }
    let exists: Option<crate::types::ProjectId> = crate::schema::projects::table
        .filter(crate::schema::projects::id.eq(project_id))
        .select(crate::schema::projects::id)
        .load_at_most_one(connection)
        .await?;
    if exists.is_none() {
        return Ok(UpsertProjectSecretOutcome::ProjectNotFound);
    }
    let existing_secret: Option<crate::types::ProjectSecretId> =
        crate::schema::project_secrets::table
            .filter(crate::schema::project_secrets::project_id.eq(project_id))
            .filter(crate::schema::project_secrets::name.eq(name))
            .filter(crate::schema::project_secrets::branch_pattern.eq(branch_pattern))
            .select(crate::schema::project_secrets::id)
            .load_at_most_one(connection)
            .await?;
    if existing_secret.is_none() {
        let count: i64 = crate::schema::project_secrets::table
            .filter(crate::schema::project_secrets::project_id.eq(project_id))
            .count()
            .load_one(connection)
            .await?;
        if count >= i64::from(SECRETS_PER_PROJECT_MAX) {
            return Ok(UpsertProjectSecretOutcome::LimitReached);
        }
    }
    let insert = diesel::insert_into(crate::schema::project_secrets::table)
        .values((
            crate::schema::project_secrets::project_id.eq(project_id),
            crate::schema::project_secrets::name.eq(name),
            crate::schema::project_secrets::branch_pattern.eq(branch_pattern),
            crate::schema::project_secrets::ciphertext.eq(ciphertext),
            crate::schema::project_secrets::created_at.eq(now),
            crate::schema::project_secrets::updated_at.eq(now),
        ))
        .on_conflict((
            crate::schema::project_secrets::project_id,
            crate::schema::project_secrets::name,
            crate::schema::project_secrets::branch_pattern,
        ));
    let row: ProjectSecretMeta = if write == ProjectSecretWrite::Create {
        let created = insert
            .do_nothing()
            .returning(ProjectSecretMeta::as_select())
            .get_at_most_one(connection)
            .await?;
        let Some(row) = created else {
            return Ok(UpsertProjectSecretOutcome::AlreadyExists);
        };
        row
    } else {
        insert
            .do_update()
            .set((
                crate::schema::project_secrets::ciphertext.eq(ciphertext),
                crate::schema::project_secrets::updated_at.eq(now),
            ))
            .returning(ProjectSecretMeta::as_select())
            .get_one(connection)
            .await?
    };
    assert!(*row.id > 0);
    assert_eq!(row.project_id, project_id);
    assert_eq!(&row.name, name);
    assert_eq!(&row.branch_pattern, branch_pattern);
    assert!(row.updated_at >= row.created_at);
    Ok(UpsertProjectSecretOutcome::Upserted(row))
}

pub async fn list_project_secrets_for_deploy_ref(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    deploy_ref: &crate::types::ci::DeployRef,
    limit: std::num::NonZeroU16,
) -> Result<Vec<StoredProjectSecret>, crate::Error> {
    let rows: Vec<ProjectSecretRow> = crate::schema::project_secrets::table
        .filter(crate::schema::project_secrets::project_id.eq(project_id))
        .select(ProjectSecretRow::as_select())
        .order(crate::schema::project_secrets::id.asc())
        .load_up_to(connection, limit)
        .await?;
    let mut best_by_name: std::collections::BTreeMap<
        crate::types::ci::SecretName,
        StoredProjectSecret,
    > = std::collections::BTreeMap::new();
    for secret in rows.into_iter().map(StoredProjectSecret::from) {
        if !secret.meta.branch_pattern.matches_deploy_ref(deploy_ref) {
            continue;
        }
        let candidate_rank = (secret.meta.branch_pattern.specificity(), secret.meta.id);
        let replace = best_by_name.get(&secret.meta.name).is_none_or(|existing| {
            let existing_rank = (existing.meta.branch_pattern.specificity(), existing.meta.id);
            candidate_rank > existing_rank
        });
        if replace {
            best_by_name.insert(secret.meta.name.clone(), secret);
        }
    }
    Ok(best_by_name.into_values().collect())
}
