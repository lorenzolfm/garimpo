use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const LIST_LIMIT_MAX: u16 = 100;
pub const TARGETS_PER_PROJECT_MAX: u16 = 128;
pub const CONFIG_SYNC_SCAN_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(256).unwrap();
pub const CONFIG_SYNC_ERROR_BYTES_MAX: usize = 1024;

fn stored_config_sync_error(error: &str) -> String {
    crate::queries::cut(error.trim(), CONFIG_SYNC_ERROR_BYTES_MAX)
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::projects)]
pub struct ProjectRow {
    pub id: crate::types::ProjectId,
    pub public_id: crate::types::Uuidv7,
    pub slug: crate::types::ProjectSlug,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub github_repo_id: Option<crate::types::PositiveBigint>,
    pub installation_id: Option<crate::types::PositiveBigint>,
    pub default_branch: crate::types::NonEmptyText,
    pub visibility: crate::types::ProjectVisibility,
    pub trusted_authors_only: bool,
    pub trusted_authors: Vec<Option<String>>,
    pub allow_forks: bool,
    pub default_labels: Vec<Option<String>>,
    pub synced_config_toml: Option<crate::types::ConfigToml>,
    pub config_override_toml: Option<crate::types::ConfigToml>,
    pub config_sync_error: Option<String>,
    pub config_sync_error_at: Option<time::OffsetDateTime>,
    pub enabled: bool,
    pub managed_in_git: Option<crate::types::Tautology>,
    pub mode: Option<crate::types::ProjectMode>,
    pub hold_bot_pull_requests: Option<crate::types::Tautology>,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

impl ProjectRow {
    #[must_use]
    pub const fn effective_mode(&self) -> crate::types::ProjectMode {
        crate::types::ProjectMode::from_stored(self.mode)
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::targets)]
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

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    diesel::deserialize::Queryable,
    diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::projects)]
pub struct ProjectPublicIdRow {
    pub id: crate::types::ProjectId,
    pub public_id: crate::types::Uuidv7,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::projects)]
pub struct ProjectSummaryRow {
    pub id: crate::types::ProjectId,
    pub public_id: crate::types::Uuidv7,
    pub slug: crate::types::ProjectSlug,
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
    pub trust_policy: crate::types::ci::TrustPolicy,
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

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum UpsertProjectOutcome {
    Upserted(Box<ProjectRow>),
    ManagedInGit,
}

pub async fn upsert_project(
    connection: &mut crate::WriteConnection<'_>,
    input: &UpsertProject,
) -> Result<UpsertProjectOutcome, crate::Error> {
    let existing_managed: Option<Option<crate::types::Tautology>> = crate::schema::projects::table
        .filter(crate::schema::projects::slug.eq(&input.slug))
        .select(crate::schema::projects::managed_in_git)
        .load_at_most_one(connection)
        .await?;
    if existing_managed.flatten().is_some() {
        return Ok(UpsertProjectOutcome::ManagedInGit);
    }
    let now = connection.now();
    let public_id = crate::types::Uuidv7::new(now);
    let trusted_authors_only = input.trust_policy.trusted_authors_only();
    let trusted_authors = input.trust_policy.stored_authors();
    let allow_forks = input.trust_policy.allow_forks();
    let default_labels: Vec<Option<&str>> =
        input.default_labels.iter().map(String::as_str).map(Some).collect();
    let upsert = diesel::insert_into(crate::schema::projects::table)
        .values((
            crate::schema::projects::public_id.eq(public_id),
            crate::schema::projects::slug.eq(&input.slug),
            crate::schema::projects::github_owner.eq(&input.github_owner),
            crate::schema::projects::github_repo.eq(&input.github_repo),
            crate::schema::projects::github_repo_id.eq(Some(input.github_repo_id)),
            crate::schema::projects::installation_id.eq(Some(input.installation_id)),
            crate::schema::projects::default_branch.eq(&input.default_branch),
            crate::schema::projects::visibility.eq(input.visibility),
            crate::schema::projects::trusted_authors_only.eq(trusted_authors_only),
            crate::schema::projects::trusted_authors.eq(&trusted_authors),
            crate::schema::projects::allow_forks.eq(allow_forks),
            crate::schema::projects::default_labels.eq(&default_labels),
            crate::schema::projects::synced_config_toml
                .eq(Option::<crate::types::ConfigToml>::None),
            crate::schema::projects::config_override_toml.eq(&input.config_override_toml),
            crate::schema::projects::enabled.eq(input.enabled),
            crate::schema::projects::managed_in_git.eq(None::<crate::types::Tautology>),
            crate::schema::projects::mode.eq(Some(crate::types::ProjectMode::Gate)),
            crate::schema::projects::created_at.eq(now),
            crate::schema::projects::updated_at.eq(now),
        ))
        .on_conflict(crate::schema::projects::slug)
        .do_update()
        .set((
            crate::schema::projects::github_owner.eq(&input.github_owner),
            crate::schema::projects::github_repo.eq(&input.github_repo),
            crate::schema::projects::github_repo_id.eq(Some(input.github_repo_id)),
            crate::schema::projects::installation_id.eq(Some(input.installation_id)),
            crate::schema::projects::default_branch.eq(&input.default_branch),
            crate::schema::projects::visibility.eq(input.visibility),
            crate::schema::projects::trusted_authors_only.eq(trusted_authors_only),
            crate::schema::projects::trusted_authors.eq(&trusted_authors),
            crate::schema::projects::allow_forks.eq(allow_forks),
            crate::schema::projects::default_labels.eq(&default_labels),
            crate::schema::projects::config_override_toml.eq(&input.config_override_toml),
            crate::schema::projects::enabled.eq(input.enabled),
            crate::schema::projects::updated_at.eq(now),
        ));
    let row: Option<ProjectRow> = diesel::query_dsl::methods::FilterDsl::filter(
        upsert,
        crate::schema::projects::managed_in_git.is_null(),
    )
    .returning(ProjectRow::as_returning())
    .get_at_most_one(connection)
    .await?;
    Ok(match row {
        Some(project) => UpsertProjectOutcome::Upserted(Box::new(project)),
        None => UpsertProjectOutcome::ManagedInGit,
    })
}

pub async fn get_public_id_by_id(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<crate::types::Uuidv7, crate::Error> {
    crate::schema::projects::table
        .find(project_id)
        .select(crate::schema::projects::public_id)
        .load_one(connection)
        .await
}

pub async fn get_public_ids_by_ids(
    connection: &mut crate::ReadConnection<'_>,
    project_ids: &[crate::types::ProjectId],
) -> Result<Vec<ProjectPublicIdRow>, crate::Error> {
    if project_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(project_ids.len() <= usize::from(LIST_LIMIT_MAX));
    let count = u16::try_from(project_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by LIST_LIMIT_MAX"));
    crate::schema::projects::table
        .filter(crate::schema::projects::id.eq_any(project_ids))
        .select(ProjectPublicIdRow::as_select())
        .load_at_most(connection, count)
        .await
}

pub async fn repository_is_private(
    connection: &mut crate::ReadConnection<'_>,
    repository: &str,
) -> Result<bool, crate::Error> {
    let name = database_schema::sql_functions::concat_github_repo_full_name(
        "/",
        crate::schema::projects::github_owner,
        crate::schema::projects::github_repo,
    );
    let folded = database_schema::sql_functions::translate_text(
        name,
        "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
        "abcdefghijklmnopqrstuvwxyz",
    );
    let private =
        || crate::schema::projects::visibility.eq(crate::types::ProjectVisibility::Private);
    let matches: Vec<bool> = crate::schema::projects::table
        .filter(folded.eq(repository.to_ascii_lowercase()))
        .order(private().asc())
        .select(private())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?;
    Ok(matches == [true])
}

pub async fn get_by_id(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Option<ProjectRow>, crate::Error> {
    crate::schema::projects::table
        .find(project_id)
        .select(ProjectRow::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn get_summaries_by_ids(
    connection: &mut crate::ReadConnection<'_>,
    project_ids: &[crate::types::ProjectId],
) -> Result<Vec<ProjectSummaryRow>, crate::Error> {
    if project_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(project_ids.len() <= usize::from(crate::queries::schedules::SLOTS_LIST_LIMIT_MAX));
    let count = u16::try_from(project_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by SLOTS_LIST_LIMIT_MAX"));
    crate::schema::projects::table
        .filter(crate::schema::projects::id.eq_any(project_ids))
        .select(ProjectSummaryRow::as_select())
        .load_at_most(connection, count)
        .await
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

fn unsynced_or_refused() -> diesel::dsl::Or<
    diesel::dsl::IsNull<crate::schema::projects::synced_config_toml>,
    diesel::dsl::IsNotNull<crate::schema::projects::config_sync_error>,
> {
    crate::schema::projects::synced_config_toml
        .is_null()
        .or(crate::schema::projects::config_sync_error.is_not_null())
}

pub async fn needs_config_sync(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<bool, crate::Error> {
    let found: Option<crate::types::ProjectId> = crate::schema::projects::table
        .filter(crate::schema::projects::id.eq(project_id))
        .filter(unsynced_or_refused())
        .select(crate::schema::projects::id)
        .load_at_most_one(connection)
        .await?;
    Ok(found.is_some())
}

pub async fn list_projects_needing_config_sync(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<crate::Page<crate::types::ProjectId>, crate::Error> {
    crate::schema::projects::table
        .filter(crate::schema::projects::enabled.eq(true))
        .filter(crate::schema::projects::installation_id.is_not_null())
        .filter(unsynced_or_refused())
        .select(crate::schema::projects::id)
        .order(crate::schema::projects::id.asc())
        .load_page(connection, CONFIG_SYNC_SCAN_MAX)
        .await
}

pub async fn list_projects(
    connection: &mut crate::ReadConnection<'_>,
    include_disabled: bool,
    after: Option<i64>,
    limit: std::num::NonZeroU16,
) -> Result<crate::Page<ProjectRow>, crate::Error> {
    let capped = std::num::NonZeroU16::new(limit.get().min(LIST_LIMIT_MAX))
        .unwrap_or_else(|| unreachable!("min of two positive u16 values is positive"));
    let mut query = crate::schema::projects::table
        .select(ProjectRow::as_select())
        .order(crate::schema::projects::id.asc())
        .into_boxed();
    if !include_disabled {
        query = query.filter(crate::schema::projects::enabled.eq(true));
    }
    if let Some(after_id) = after {
        query = query.filter(crate::schema::projects::id.gt(after_id));
    }
    query.load_page(connection, capped).await
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum SetProjectEnabledOutcome {
    Updated(Box<ProjectRow>),
    NotFound,
    ManagedInGit,
}

pub async fn set_project_enabled(
    connection: &mut crate::WriteConnection<'_>,
    public_id: crate::types::Uuidv7,
    enabled: bool,
) -> Result<SetProjectEnabledOutcome, crate::Error> {
    let now = connection.now();
    let row: Option<ProjectRow> = diesel::update(
        crate::schema::projects::table
            .filter(crate::schema::projects::public_id.eq(public_id))
            .filter(crate::schema::projects::managed_in_git.is_null()),
    )
    .set((
        crate::schema::projects::enabled.eq(enabled),
        crate::schema::projects::updated_at.eq(now),
    ))
    .returning(ProjectRow::as_returning())
    .get_at_most_one(connection)
    .await?;
    if let Some(project) = row {
        return Ok(SetProjectEnabledOutcome::Updated(Box::new(project)));
    }
    let existing_managed: Option<Option<crate::types::Tautology>> = crate::schema::projects::table
        .filter(crate::schema::projects::public_id.eq(public_id))
        .select(crate::schema::projects::managed_in_git)
        .load_at_most_one(connection)
        .await?;
    Ok(match existing_managed {
        None => SetProjectEnabledOutcome::NotFound,
        Some(Some(crate::types::Tautology)) => SetProjectEnabledOutcome::ManagedInGit,
        Some(None) => unreachable!("unmanaged row would have been updated above"),
    })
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
            crate::schema::projects::config_sync_error.eq(Option::<&str>::None),
            crate::schema::projects::config_sync_error_at.eq(Option::<time::OffsetDateTime>::None),
            crate::schema::projects::updated_at.eq(now),
        ))
        .returning(ProjectRow::as_returning())
        .get_one(connection)
        .await
}

pub async fn record_config_sync_error(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    error: &str,
) -> Result<ProjectRow, crate::Error> {
    let now = connection.now();
    let stored = stored_config_sync_error(error);
    diesel::update(crate::schema::projects::table.find(project_id))
        .set((
            crate::schema::projects::config_sync_error.eq(Some(stored)),
            crate::schema::projects::config_sync_error_at.eq(Some(now)),
            crate::schema::projects::updated_at.eq(now),
        ))
        .returning(ProjectRow::as_returning())
        .get_one(connection)
        .await
}

pub async fn clear_config_sync_error(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Option<ProjectRow>, crate::Error> {
    let now = connection.now();
    diesel::update(
        crate::schema::projects::table
            .filter(crate::schema::projects::id.eq(project_id))
            .filter(crate::schema::projects::config_sync_error.is_not_null()),
    )
    .set((
        crate::schema::projects::config_sync_error.eq(Option::<&str>::None),
        crate::schema::projects::config_sync_error_at.eq(Option::<time::OffsetDateTime>::None),
        crate::schema::projects::updated_at.eq(now),
    ))
    .returning(ProjectRow::as_returning())
    .get_at_most_one(connection)
    .await
}

pub async fn upsert_target(
    connection: &mut crate::WriteConnection<'_>,
    input: &UpsertTarget,
) -> Result<TargetRow, crate::Error> {
    assert!(input.kind.is_batch());
    let now = connection.now();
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
            crate::schema::targets::default_duration_seconds.eq(input.default_duration_seconds),
            crate::schema::targets::enabled.eq(input.enabled),
            crate::schema::targets::created_at.eq(now),
            crate::schema::targets::updated_at.eq(now),
        ))
        .on_conflict((crate::schema::targets::project_id, crate::schema::targets::name))
        .do_update()
        .set((
            crate::schema::targets::kind.eq(input.kind),
            crate::schema::targets::image.eq(&input.image),
            crate::schema::targets::cpu_millicores.eq(input.cpu_millicores),
            crate::schema::targets::memory_mib.eq(input.memory_mib),
            crate::schema::targets::default_duration_seconds.eq(input.default_duration_seconds),
            crate::schema::targets::enabled.eq(input.enabled),
            crate::schema::targets::updated_at.eq(now),
        ))
        .returning(TargetRow::as_returning())
        .get_one(connection)
        .await
}

pub async fn disable_removed_targets(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    kept_names: &[crate::types::TargetName],
) -> Result<usize, crate::Error> {
    let now = connection.now();
    diesel::update(
        crate::schema::targets::table.filter(
            crate::schema::targets::project_id
                .eq(project_id)
                .and(crate::schema::targets::enabled.eq(true))
                .and(diesel::dsl::not(crate::schema::targets::name.eq_any(kept_names))),
        ),
    )
    .set((crate::schema::targets::enabled.eq(false), crate::schema::targets::updated_at.eq(now)))
    .execute_at_most(connection, usize::from(TARGETS_PER_PROJECT_MAX))
    .await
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

pub async fn list_targets_for_projects(
    connection: &mut crate::ReadConnection<'_>,
    project_ids: &[crate::types::ProjectId],
) -> Result<Vec<TargetRow>, crate::Error> {
    if project_ids.is_empty() {
        return Ok(Vec::new());
    }
    assert!(
        project_ids.len() <= usize::from(LIST_LIMIT_MAX),
        "list_targets_for_projects exceeded LIST_LIMIT_MAX: {}",
        project_ids.len(),
    );
    let limit = u16::try_from(project_ids.len())
        .unwrap_or_else(|_| unreachable!("checked <= LIST_LIMIT_MAX"))
        .checked_mul(TARGETS_PER_PROJECT_MAX)
        .unwrap_or_else(|| unreachable!("LIST_LIMIT_MAX * TARGETS_PER_PROJECT_MAX <= u16::MAX"));
    crate::schema::targets::table
        .filter(crate::schema::targets::project_id.eq_any(project_ids))
        .order((
            crate::schema::targets::project_id.asc(),
            crate::schema::targets::kind.asc(),
            crate::schema::targets::name.asc(),
        ))
        .select(TargetRow::as_select())
        .load_at_most(connection, limit)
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

#[cfg(test)]
mod tests {
    #[test]
    fn stored_config_sync_error_is_trimmed_bounded_and_free_of_nul() {
        assert_eq!(super::stored_config_sync_error("  "), "an error with no message");
        assert_eq!(super::stored_config_sync_error("  bad toml  "), "bad toml");
        assert_eq!(super::stored_config_sync_error("a\0b"), "a\u{FFFD}b");

        let exact = "a".repeat(super::CONFIG_SYNC_ERROR_BYTES_MAX);
        assert_eq!(super::stored_config_sync_error(&exact), exact);

        let kept = "a".repeat(super::CONFIG_SYNC_ERROR_BYTES_MAX - 1);
        assert_eq!(super::stored_config_sync_error(&format!("{kept}é")), kept);
    }
}
