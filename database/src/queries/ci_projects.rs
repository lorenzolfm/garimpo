use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const SECRETS_PER_PROJECT_MAX: u16 = 128;
pub const DECLARED_PROJECTS_MAX: u16 = 256;
const DISABLE_BATCH_MAX: u16 = 500;

const _: () = assert!(DISABLE_BATCH_MAX >= DECLARED_PROJECTS_MAX);

#[must_use]
pub fn sealed_secret_open_error(message: String) -> crate::Error {
    crate::Error::Query(diesel::result::Error::DeserializationError(message.into()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: crate::types::ProjectId,
    pub slug: crate::types::ci::CiSlug,
    pub github_owner: crate::types::ci::GithubLogin,
    pub github_repo: crate::types::ci::GithubRepoName,
    pub github_repo_id: crate::types::PositiveBigint,
    pub installation_id: Option<crate::types::PositiveBigint>,
    pub visibility: crate::types::ci::ProjectVisibility,
    pub trust_policy: crate::types::ci::TrustPolicy,
    pub default_labels: crate::types::ci::Labels,
    pub config_override_toml: Option<crate::types::ci::ConfigToml>,
    pub enabled: bool,
    pub managed_in_git: bool,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
struct ProjectRow {
    id: crate::types::ProjectId,
    slug: crate::types::ci::CiSlug,
    github_owner: crate::types::ci::GithubLogin,
    github_repo: crate::types::ci::GithubRepoName,
    github_repo_id: crate::types::PositiveBigint,
    installation_id: Option<crate::types::PositiveBigint>,
    visibility: crate::types::ci::ProjectVisibility,
    trusted_authors_only: bool,
    trusted_authors: Vec<Option<String>>,
    allow_forks: bool,
    default_labels: crate::types::ci::Labels,
    config_override_toml: Option<crate::types::ci::ConfigToml>,
    enabled: bool,
    managed_in_git: Option<crate::types::Tautology>,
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
            visibility,
            trusted_authors_only,
            trusted_authors,
            allow_forks,
            default_labels,
            config_override_toml,
            enabled,
            managed_in_git,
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
            visibility,
            trust_policy,
            default_labels,
            config_override_toml,
            enabled,
            managed_in_git: managed_in_git.is_some(),
            created_at,
            updated_at,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpsertProjectInput {
    pub slug: crate::types::ci::CiSlug,
    pub github_owner: crate::types::ci::GithubLogin,
    pub github_repo: crate::types::ci::GithubRepoName,
    pub github_repo_id: crate::types::PositiveBigint,
    pub installation_id: crate::types::PositiveBigint,
    pub visibility: crate::types::ci::ProjectVisibility,
    pub trust_policy: crate::types::ci::TrustPolicy,
    pub default_labels: crate::types::ci::Labels,
    pub config_override_toml: Option<crate::types::ci::ConfigToml>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum UpsertProjectOutcome {
    Upserted(Box<Project>),
    RepoConflict,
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
            crate::schema::projects::github_repo_id.eq(input.github_repo_id).or(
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
    let default_branch =
        crate::types::NonEmptyText::try_from("main".to_owned()).unwrap_or_else(|_| unreachable!());
    let trusted_authors_only = input.trust_policy.trusted_authors_only();
    let trusted_authors = input.trust_policy.stored_authors();
    let allow_forks = input.trust_policy.allow_forks();
    let upsert = diesel::insert_into(crate::schema::projects::table)
        .values((
            crate::schema::projects::public_id.eq(public_id),
            crate::schema::projects::slug.eq(&input.slug),
            crate::schema::projects::github_owner.eq(&input.github_owner),
            crate::schema::projects::github_repo.eq(&input.github_repo),
            crate::schema::projects::github_repo_id.eq(input.github_repo_id),
            crate::schema::projects::installation_id.eq(Some(input.installation_id)),
            crate::schema::projects::default_branch.eq(&default_branch),
            crate::schema::projects::visibility.eq(input.visibility),
            crate::schema::projects::trusted_authors_only.eq(trusted_authors_only),
            crate::schema::projects::trusted_authors.eq(&trusted_authors),
            crate::schema::projects::allow_forks.eq(allow_forks),
            crate::schema::projects::default_labels.eq(&input.default_labels),
            crate::schema::projects::synced_config_toml.eq(None::<crate::types::ci::ConfigToml>),
            crate::schema::projects::config_override_toml.eq(input.config_override_toml.as_ref()),
            crate::schema::projects::enabled.eq(input.enabled),
            crate::schema::projects::managed_in_git.eq(None::<crate::types::Tautology>),
            crate::schema::projects::created_at.eq(now),
            crate::schema::projects::updated_at.eq(now),
        ))
        .on_conflict(crate::schema::projects::slug)
        .do_update()
        .set((
            crate::schema::projects::github_owner.eq(&input.github_owner),
            crate::schema::projects::github_repo.eq(&input.github_repo),
            crate::schema::projects::github_repo_id.eq(input.github_repo_id),
            crate::schema::projects::installation_id.eq(Some(input.installation_id)),
            crate::schema::projects::visibility.eq(input.visibility),
            crate::schema::projects::trusted_authors_only.eq(trusted_authors_only),
            crate::schema::projects::trusted_authors.eq(&trusted_authors),
            crate::schema::projects::allow_forks.eq(allow_forks),
            crate::schema::projects::default_labels.eq(&input.default_labels),
            crate::schema::projects::config_override_toml.eq(input.config_override_toml.as_ref()),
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredProject {
    pub slug: crate::types::ci::CiSlug,
    pub github_owner: crate::types::ci::GithubLogin,
    pub github_repo: crate::types::ci::GithubRepoName,
    pub github_repo_id: crate::types::PositiveBigint,
    pub installation: DeclaredInstallation,
    pub default_branch: crate::types::NonEmptyText,
    pub visibility: crate::types::ci::ProjectVisibility,
    pub trust_policy: crate::types::ci::TrustPolicy,
    pub default_labels: crate::types::ci::Labels,
    pub config_override_toml: Option<crate::types::ci::ConfigToml>,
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
            if !seen_repo_ids.insert(*entry.github_repo_id) {
                return Err(DeclaredProjectsError::Duplicate {
                    field: DuplicateProjectField::GithubRepoId,
                    value: (*entry.github_repo_id).to_string(),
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisabledProject {
    pub id: crate::types::ProjectId,
    pub slug: crate::types::ci::CiSlug,
    pub github_owner: crate::types::ci::GithubLogin,
    pub github_repo: crate::types::ci::GithubRepoName,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
struct DisabledProjectRow {
    id: crate::types::ProjectId,
    slug: crate::types::ci::CiSlug,
    github_owner: crate::types::ci::GithubLogin,
    github_repo: crate::types::ci::GithubRepoName,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
struct ExistingProjectMatchRow {
    id: crate::types::ProjectId,
    github_repo_id: crate::types::PositiveBigint,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum ReconcileGitProjectsOutcome {
    Reconciled { upserted: Vec<Project>, disabled: Vec<DisabledProject> },
    Conflict { slug: crate::types::ci::CiSlug },
}

pub async fn reconcile_git_projects(
    connection: &mut crate::WriteConnection<'_>,
    declared: &DeclaredProjects,
) -> Result<ReconcileGitProjectsOutcome, crate::Error> {
    let entries = declared.as_slice();
    assert!(entries.len() <= usize::from(DECLARED_PROJECTS_MAX));
    let match_cap = std::num::NonZeroU16::new(3).unwrap_or_else(|| unreachable!());
    let mut matched = Vec::with_capacity(entries.len());
    let mut seen_existing = std::collections::BTreeSet::new();
    for entry in entries {
        let existing: Vec<ExistingProjectMatchRow> = crate::schema::projects::table
            .filter(
                crate::schema::projects::github_repo_id
                    .eq(entry.github_repo_id)
                    .or(crate::schema::projects::slug.eq(&entry.slug))
                    .or(crate::schema::projects::github_owner
                        .eq(&entry.github_owner)
                        .and(crate::schema::projects::github_repo.eq(&entry.github_repo))),
            )
            .select(ExistingProjectMatchRow::as_select())
            .load_up_to(connection, match_cap)
            .await?;
        let existing_id = match existing.as_slice() {
            [] => None,
            [single] => {
                if single.github_repo_id != entry.github_repo_id || !seen_existing.insert(single.id)
                {
                    return Ok(ReconcileGitProjectsOutcome::Conflict { slug: entry.slug.clone() });
                }
                Some(single.id)
            },
            [_, _, ..] => {
                return Ok(ReconcileGitProjectsOutcome::Conflict { slug: entry.slug.clone() });
            },
        };
        matched.push((existing_id, entry));
    }

    let now = connection.now();
    let mut upserted = Vec::with_capacity(entries.len());
    let mut kept_ids = Vec::with_capacity(entries.len());
    for (existing_id, entry) in matched {
        let trusted_authors_only = entry.trust_policy.trusted_authors_only();
        let trusted_authors = entry.trust_policy.stored_authors();
        let allow_forks = entry.trust_policy.allow_forks();
        let row: ProjectRow = if let Some(project_id) = existing_id {
            let target = crate::schema::projects::table
                .filter(crate::schema::projects::id.eq(project_id))
                .filter(crate::schema::projects::github_repo_id.eq(entry.github_repo_id));
            let base = (
                crate::schema::projects::slug.eq(&entry.slug),
                crate::schema::projects::github_owner.eq(&entry.github_owner),
                crate::schema::projects::github_repo.eq(&entry.github_repo),
                crate::schema::projects::default_branch.eq(&entry.default_branch),
                crate::schema::projects::visibility.eq(entry.visibility),
                crate::schema::projects::trusted_authors_only.eq(trusted_authors_only),
                crate::schema::projects::trusted_authors.eq(&trusted_authors),
                crate::schema::projects::allow_forks.eq(allow_forks),
                crate::schema::projects::default_labels.eq(&entry.default_labels),
                crate::schema::projects::config_override_toml
                    .eq(entry.config_override_toml.as_ref()),
                crate::schema::projects::enabled.eq(entry.enabled),
                crate::schema::projects::managed_in_git.eq(Some(crate::types::Tautology)),
                crate::schema::projects::updated_at.eq(now),
            );
            match entry.installation {
                DeclaredInstallation::Explicit(id) | DeclaredInstallation::Resolved(id) => {
                    diesel::update(target)
                        .set((base, crate::schema::projects::installation_id.eq(Some(id))))
                        .returning(ProjectRow::as_select())
                        .get_one(connection)
                        .await
                        .map_err(map_reconcile_project_conflict)?
                },
                DeclaredInstallation::NotInstalled => diesel::update(target)
                    .set((
                        base,
                        crate::schema::projects::installation_id
                            .eq(None::<crate::types::PositiveBigint>),
                    ))
                    .returning(ProjectRow::as_select())
                    .get_one(connection)
                    .await
                    .map_err(map_reconcile_project_conflict)?,
                DeclaredInstallation::Unresolved => diesel::update(target)
                    .set(base)
                    .returning(ProjectRow::as_select())
                    .get_one(connection)
                    .await
                    .map_err(map_reconcile_project_conflict)?,
            }
        } else {
            let public_id = crate::types::Uuidv7::new(now);
            diesel::insert_into(crate::schema::projects::table)
                .values((
                    crate::schema::projects::public_id.eq(public_id),
                    crate::schema::projects::slug.eq(&entry.slug),
                    crate::schema::projects::github_owner.eq(&entry.github_owner),
                    crate::schema::projects::github_repo.eq(&entry.github_repo),
                    crate::schema::projects::github_repo_id.eq(entry.github_repo_id),
                    crate::schema::projects::installation_id
                        .eq(entry.installation.installation_id()),
                    crate::schema::projects::default_branch.eq(&entry.default_branch),
                    crate::schema::projects::visibility.eq(entry.visibility),
                    crate::schema::projects::trusted_authors_only.eq(trusted_authors_only),
                    crate::schema::projects::trusted_authors.eq(&trusted_authors),
                    crate::schema::projects::allow_forks.eq(allow_forks),
                    crate::schema::projects::default_labels.eq(&entry.default_labels),
                    crate::schema::projects::synced_config_toml
                        .eq(None::<crate::types::ci::ConfigToml>),
                    crate::schema::projects::config_override_toml
                        .eq(entry.config_override_toml.as_ref()),
                    crate::schema::projects::enabled.eq(entry.enabled),
                    crate::schema::projects::managed_in_git.eq(Some(crate::types::Tautology)),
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

pub async fn list_projects(
    connection: &mut crate::ReadConnection<'_>,
    limit: std::num::NonZeroU16,
) -> Result<Vec<Project>, crate::Error> {
    let rows: Vec<ProjectRow> = crate::schema::projects::table
        .select(ProjectRow::as_select())
        .order(crate::schema::projects::id.asc())
        .load_up_to(connection, limit)
        .await?;
    rows.into_iter().map(Project::from_row).collect()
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
    slug: &crate::types::ci::CiSlug,
) -> Result<Option<Project>, crate::Error> {
    let row: Option<ProjectRow> = crate::schema::projects::table
        .filter(crate::schema::projects::slug.eq(slug))
        .select(ProjectRow::as_select())
        .load_at_most_one(connection)
        .await?;
    row.map(Project::from_row).transpose()
}

pub async fn find_project_by_github_repo_id(
    connection: &mut crate::ReadConnection<'_>,
    github_repo_id: crate::types::PositiveBigint,
) -> Result<Option<Project>, crate::Error> {
    let row: Option<ProjectRow> = crate::schema::projects::table
        .filter(crate::schema::projects::github_repo_id.eq(github_repo_id))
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingInstallationProject {
    pub id: crate::types::ProjectId,
    pub slug: crate::types::ci::CiSlug,
    pub github_owner: crate::types::ci::GithubLogin,
    pub github_repo: crate::types::ci::GithubRepoName,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
struct MissingInstallationProjectRow {
    id: crate::types::ProjectId,
    slug: crate::types::ci::CiSlug,
    github_owner: crate::types::ci::GithubLogin,
    github_repo: crate::types::ci::GithubRepoName,
}

pub async fn list_git_projects_without_installation(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<MissingInstallationProject>, crate::Error> {
    let rows: Vec<MissingInstallationProjectRow> = crate::schema::projects::table
        .filter(crate::schema::projects::managed_in_git.is_not_null())
        .filter(crate::schema::projects::enabled.eq(true))
        .filter(crate::schema::projects::installation_id.is_null())
        .select(MissingInstallationProjectRow::as_select())
        .order(crate::schema::projects::id.asc())
        .load_at_most(connection, DECLARED_PROJECTS_MAX)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| MissingInstallationProject {
            id: row.id,
            slug: row.slug,
            github_owner: row.github_owner,
            github_repo: row.github_repo,
        })
        .collect())
}

#[derive(Debug, Clone, PartialEq, Eq)]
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
#[diesel(table_name = crate::schema::project_secrets, check_for_backend(diesel::pg::Pg))]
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

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum UpsertProjectSecretOutcome {
    Upserted(ProjectSecretMeta),
    ProjectNotFound,
    LimitReached,
}

pub async fn upsert_project_secret(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    name: &crate::types::ci::SecretName,
    branch_pattern: &crate::types::ci::BranchPattern,
    ciphertext: &crate::types::SealedBytea<seal::Sensitive>,
) -> Result<UpsertProjectSecretOutcome, crate::Error> {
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
    let now = connection.now();
    let row: ProjectSecretRow = diesel::insert_into(crate::schema::project_secrets::table)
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
        ))
        .do_update()
        .set((
            crate::schema::project_secrets::ciphertext.eq(ciphertext),
            crate::schema::project_secrets::updated_at.eq(now),
        ))
        .returning(ProjectSecretRow::as_select())
        .get_one(connection)
        .await?;
    Ok(UpsertProjectSecretOutcome::Upserted(StoredProjectSecret::from(row).meta))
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
