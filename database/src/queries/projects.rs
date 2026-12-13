use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const LIST_LIMIT_MAX: u16 = 100;
pub const TARGETS_PER_PROJECT_MAX: u16 = 128;

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
pub struct ProjectRow {
    pub id: crate::types::ProjectId,
    pub public_id: crate::types::Uuidv7,
    pub slug: crate::types::ProjectSlug,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub github_repo_id: crate::types::PositiveBigint,
    pub installation_id: crate::types::PositiveBigint,
    pub default_branch: crate::types::NonEmptyText,
    pub visibility: crate::types::ProjectVisibility,
    pub trusted_authors_only: bool,
    pub trusted_authors: Vec<Option<String>>,
    pub allow_forks: bool,
    pub default_labels: Vec<Option<String>>,
    pub synced_config_toml: Option<crate::types::ConfigToml>,
    pub config_override_toml: Option<crate::types::ConfigToml>,
    pub enabled: bool,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::targets, check_for_backend(diesel::pg::Pg))]
pub struct TargetRow {
    pub id: crate::types::TargetId,
    pub public_id: crate::types::Uuidv7,
    pub project_id: crate::types::ProjectId,
    pub name: crate::types::TargetName,
    pub kind: crate::types::JobKind,
    pub image: Option<crate::types::NonEmptyText>,
    pub cpu_millicores: crate::types::PositiveInteger,
    pub memory_mib: crate::types::PositiveInteger,
    pub default_duration_seconds: crate::types::PositiveInteger,
    pub enabled: bool,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(Debug, Clone)]
pub struct UpsertProject {
    pub slug: crate::types::ProjectSlug,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub github_repo_id: crate::types::PositiveBigint,
    pub installation_id: crate::types::PositiveBigint,
    pub default_branch: crate::types::NonEmptyText,
    pub visibility: crate::types::ProjectVisibility,
    pub trusted_authors_only: bool,
    pub trusted_authors: Vec<String>,
    pub allow_forks: bool,
    pub default_labels: Vec<String>,
    pub config_override_toml: Option<crate::types::ConfigToml>,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct UpsertTarget {
    pub project_id: crate::types::ProjectId,
    pub name: crate::types::TargetName,
    pub kind: crate::types::JobKind,
    pub image: Option<crate::types::NonEmptyText>,
    pub cpu_millicores: crate::types::PositiveInteger,
    pub memory_mib: crate::types::PositiveInteger,
    pub default_duration_seconds: crate::types::PositiveInteger,
    pub enabled: bool,
}

pub async fn upsert_project(
    connection: &mut crate::WriteConnection<'_>,
    input: &UpsertProject,
) -> Result<ProjectRow, crate::Error> {
    let now = connection.now();
    let trusted_authors: Vec<Option<&str>> =
        input.trusted_authors.iter().map(String::as_str).map(Some).collect();
    let default_labels: Vec<Option<&str>> =
        input.default_labels.iter().map(String::as_str).map(Some).collect();
    let existing: Option<crate::types::ProjectId> = crate::schema::projects::table
        .filter(crate::schema::projects::slug.eq(&input.slug))
        .select(crate::schema::projects::id)
        .load_at_most_one(connection)
        .await?;

    match existing {
        None => {
            let public_id = crate::types::Uuidv7::new(now);
            diesel::insert_into(crate::schema::projects::table)
                .values((
                    crate::schema::projects::public_id.eq(public_id),
                    crate::schema::projects::slug.eq(&input.slug),
                    crate::schema::projects::github_owner.eq(&input.github_owner),
                    crate::schema::projects::github_repo.eq(&input.github_repo),
                    crate::schema::projects::github_repo_id.eq(input.github_repo_id),
                    crate::schema::projects::installation_id.eq(input.installation_id),
                    crate::schema::projects::default_branch.eq(&input.default_branch),
                    crate::schema::projects::visibility.eq(input.visibility),
                    crate::schema::projects::trusted_authors_only.eq(input.trusted_authors_only),
                    crate::schema::projects::trusted_authors.eq(&trusted_authors),
                    crate::schema::projects::allow_forks.eq(input.allow_forks),
                    crate::schema::projects::default_labels.eq(&default_labels),
                    crate::schema::projects::synced_config_toml
                        .eq(Option::<crate::types::ConfigToml>::None),
                    crate::schema::projects::config_override_toml.eq(&input.config_override_toml),
                    crate::schema::projects::enabled.eq(input.enabled),
                    crate::schema::projects::created_at.eq(now),
                    crate::schema::projects::updated_at.eq(now),
                ))
                .returning(ProjectRow::as_returning())
                .get_one(connection)
                .await
        },
        Some(project_id) => {
            diesel::update(crate::schema::projects::table.find(project_id))
                .set((
                    crate::schema::projects::github_owner.eq(&input.github_owner),
                    crate::schema::projects::github_repo.eq(&input.github_repo),
                    crate::schema::projects::github_repo_id.eq(input.github_repo_id),
                    crate::schema::projects::installation_id.eq(input.installation_id),
                    crate::schema::projects::default_branch.eq(&input.default_branch),
                    crate::schema::projects::visibility.eq(input.visibility),
                    crate::schema::projects::trusted_authors_only.eq(input.trusted_authors_only),
                    crate::schema::projects::trusted_authors.eq(&trusted_authors),
                    crate::schema::projects::allow_forks.eq(input.allow_forks),
                    crate::schema::projects::default_labels.eq(&default_labels),
                    crate::schema::projects::config_override_toml.eq(&input.config_override_toml),
                    crate::schema::projects::enabled.eq(input.enabled),
                    crate::schema::projects::updated_at.eq(now),
                ))
                .returning(ProjectRow::as_returning())
                .get_one(connection)
                .await
        },
    }
}

pub async fn get_by_public_id(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<ProjectRow>, crate::Error> {
    crate::schema::projects::table
        .filter(crate::schema::projects::public_id.eq(public_id))
        .select(ProjectRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn get_by_slug(
    connection: &mut crate::ReadConnection<'_>,
    slug: &crate::types::ProjectSlug,
) -> Result<Option<ProjectRow>, crate::Error> {
    crate::schema::projects::table
        .filter(crate::schema::projects::slug.eq(slug))
        .select(ProjectRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn get_by_slug_for_write(
    connection: &mut crate::WriteConnection<'_>,
    slug: &crate::types::ProjectSlug,
) -> Result<Option<ProjectRow>, crate::Error> {
    crate::schema::projects::table
        .filter(crate::schema::projects::slug.eq(slug))
        .select(ProjectRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn list_projects(
    connection: &mut crate::ReadConnection<'_>,
    include_disabled: bool,
    after: Option<i64>,
    limit: u16,
) -> Result<Vec<ProjectRow>, crate::Error> {
    let capped = limit.min(LIST_LIMIT_MAX);
    let mut query = crate::schema::projects::table
        .select(ProjectRow::as_select())
        .order(crate::schema::projects::id.asc())
        .limit(i64::from(capped))
        .into_boxed();
    if !include_disabled {
        query = query.filter(crate::schema::projects::enabled.eq(true));
    }
    if let Some(after_id) = after {
        query = query.filter(crate::schema::projects::id.gt(after_id));
    }
    query.load_at_most(connection, capped).await
}

pub async fn set_project_enabled(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
    enabled: bool,
) -> Result<Option<ProjectRow>, crate::Error> {
    let now = connection.now();
    diesel::update(
        crate::schema::projects::table.filter(crate::schema::projects::public_id.eq(public_id)),
    )
    .set((
        crate::schema::projects::enabled.eq(enabled),
        crate::schema::projects::updated_at.eq(now),
    ))
    .returning(ProjectRow::as_returning())
    .get_at_most_one(connection)
    .await
}

pub async fn save_synced_config(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    config_toml: &crate::types::ConfigToml,
) -> Result<ProjectRow, crate::Error> {
    let now = connection.now();
    diesel::update(crate::schema::projects::table.find(project_id))
        .set((
            crate::schema::projects::synced_config_toml.eq(Some(config_toml)),
            crate::schema::projects::updated_at.eq(now),
        ))
        .returning(ProjectRow::as_returning())
        .get_one(connection)
        .await
}

pub async fn upsert_target(
    connection: &mut crate::WriteConnection<'_>,
    input: &UpsertTarget,
) -> Result<TargetRow, crate::Error> {
    assert!(input.kind.is_batch());
    let now = connection.now();
    let existing: Option<crate::types::TargetId> = crate::schema::targets::table
        .filter(
            crate::schema::targets::project_id
                .eq(input.project_id)
                .and(crate::schema::targets::name.eq(&input.name)),
        )
        .select(crate::schema::targets::id)
        .load_at_most_one(connection)
        .await?;

    match existing {
        None => {
            let public_id = crate::types::Uuidv7::new(now);
            diesel::insert_into(crate::schema::targets::table)
                .values((
                    crate::schema::targets::public_id.eq(public_id),
                    crate::schema::targets::project_id.eq(input.project_id),
                    crate::schema::targets::name.eq(&input.name),
                    crate::schema::targets::kind.eq(input.kind),
                    crate::schema::targets::image.eq(&input.image),
                    crate::schema::targets::cpu_millicores.eq(input.cpu_millicores),
                    crate::schema::targets::memory_mib.eq(input.memory_mib),
                    crate::schema::targets::default_duration_seconds
                        .eq(input.default_duration_seconds),
                    crate::schema::targets::enabled.eq(input.enabled),
                    crate::schema::targets::created_at.eq(now),
                    crate::schema::targets::updated_at.eq(now),
                ))
                .returning(TargetRow::as_returning())
                .get_one(connection)
                .await
        },
        Some(target_id) => {
            diesel::update(crate::schema::targets::table.find(target_id))
                .set((
                    crate::schema::targets::kind.eq(input.kind),
                    crate::schema::targets::image.eq(&input.image),
                    crate::schema::targets::cpu_millicores.eq(input.cpu_millicores),
                    crate::schema::targets::memory_mib.eq(input.memory_mib),
                    crate::schema::targets::default_duration_seconds
                        .eq(input.default_duration_seconds),
                    crate::schema::targets::enabled.eq(input.enabled),
                    crate::schema::targets::updated_at.eq(now),
                ))
                .returning(TargetRow::as_returning())
                .get_one(connection)
                .await
        },
    }
}

pub async fn list_targets_for_project(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<TargetRow>, crate::Error> {
    crate::schema::targets::table
        .filter(crate::schema::targets::project_id.eq(project_id))
        .order((crate::schema::targets::kind.asc(), crate::schema::targets::name.asc()))
        .select(TargetRow::as_select())
        .load_at_most(connection, TARGETS_PER_PROJECT_MAX)
        .await
}

pub async fn list_targets_for_project_write(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Vec<TargetRow>, crate::Error> {
    crate::schema::targets::table
        .filter(crate::schema::targets::project_id.eq(project_id))
        .order((crate::schema::targets::kind.asc(), crate::schema::targets::name.asc()))
        .select(TargetRow::as_select())
        .load_at_most(connection, TARGETS_PER_PROJECT_MAX)
        .await
}

pub async fn set_target_enabled(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
    enabled: bool,
) -> Result<Option<TargetRow>, crate::Error> {
    let now = connection.now();
    diesel::update(
        crate::schema::targets::table.filter(crate::schema::targets::public_id.eq(public_id)),
    )
    .set((crate::schema::targets::enabled.eq(enabled), crate::schema::targets::updated_at.eq(now)))
    .returning(TargetRow::as_returning())
    .get_at_most_one(connection)
    .await
}
