use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects)]
pub struct EnabledProject {
    pub id: crate::types::ProjectId,
    pub mode: Option<crate::types::ProjectMode>,
    pub github_repo_id: Option<crate::types::PositiveBigint>,
}

pub async fn enabled_projects(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<EnabledProject>, crate::Error> {
    crate::schema::projects::table
        .filter(crate::schema::projects::enabled.eq(true))
        .filter(crate::schema::projects::before_merge_check.is_not_null())
        .select(EnabledProject::as_select())
        .load_at_most(connection, crate::queries::ci_projects::DECLARED_PROJECTS_MAX)
        .await
}

pub async fn lock_enabled(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<bool, crate::Error> {
    let found: Option<crate::types::ProjectId> = crate::schema::projects::table
        .filter(crate::schema::projects::id.eq(project_id))
        .filter(crate::schema::projects::enabled.eq(true))
        .filter(crate::schema::projects::before_merge_check.is_not_null())
        .select(crate::schema::projects::id)
        .for_update()
        .load_at_most_one(connection)
        .await?;
    Ok(found.is_some())
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable, PartialEq, Eq)]
#[diesel(table_name = crate::schema::before_merge_pull_requests)]
pub struct Snapshot {
    pub number: crate::types::PositiveBigint,
    pub github_updated_at: time::OffsetDateTime,
    head_sha: Option<crate::types::Commit>,
    unchecked: Option<String>,
}

impl Snapshot {
    #[must_use]
    pub fn open(
        number: crate::types::PositiveBigint,
        github_updated_at: time::OffsetDateTime,
        head: crate::types::Commit,
        unchecked: Option<String>,
    ) -> Self {
        Self { number, github_updated_at, head_sha: Some(head), unchecked }
    }

    #[must_use]
    pub fn closed(
        number: crate::types::PositiveBigint,
        github_updated_at: time::OffsetDateTime,
    ) -> Self {
        Self { number, github_updated_at, head_sha: None, unchecked: None }
    }

    #[must_use]
    pub fn unchecked(&self) -> Option<&str> {
        self.unchecked.as_deref()
    }
}

pub const HEADS_PER_PAGE: std::num::NonZeroU16 = std::num::NonZeroU16::new(20).unwrap();

pub async fn open_heads(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    after: Option<crate::types::Commit>,
) -> Result<Vec<crate::types::Commit>, crate::Error> {
    use diesel::expression_methods::NullableExpressionMethods as _;

    let mut query = crate::schema::before_merge_pull_requests::table
        .filter(crate::schema::before_merge_pull_requests::project_id.eq(project_id))
        .filter(crate::schema::before_merge_pull_requests::head_sha.is_not_null())
        .select(crate::schema::before_merge_pull_requests::head_sha.assume_not_null())
        .distinct()
        .order(crate::schema::before_merge_pull_requests::head_sha.asc())
        .into_boxed();
    if let Some(head) = after {
        query = query.filter(crate::schema::before_merge_pull_requests::head_sha.gt(head));
    }
    query.load_up_to(connection, HEADS_PER_PAGE).await
}

pub async fn observe(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    snapshot: &Snapshot,
) -> Result<std::collections::BTreeSet<crate::types::Commit>, crate::Error> {
    let previous: Option<Snapshot> = crate::schema::before_merge_pull_requests::table
        .find((project_id, snapshot.number))
        .select(Snapshot::as_select())
        .load_at_most_one(connection)
        .await?;
    if previous
        .as_ref()
        .is_some_and(|old| old.github_updated_at > snapshot.github_updated_at || old == snapshot)
    {
        return Ok(std::collections::BTreeSet::new());
    }
    diesel::insert_into(crate::schema::before_merge_pull_requests::table)
        .values((
            crate::schema::before_merge_pull_requests::project_id.eq(project_id),
            crate::schema::before_merge_pull_requests::number.eq(snapshot.number),
            crate::schema::before_merge_pull_requests::github_updated_at
                .eq(snapshot.github_updated_at),
            crate::schema::before_merge_pull_requests::head_sha.eq(snapshot.head_sha),
            crate::schema::before_merge_pull_requests::unchecked.eq(&snapshot.unchecked),
        ))
        .on_conflict((
            crate::schema::before_merge_pull_requests::project_id,
            crate::schema::before_merge_pull_requests::number,
        ))
        .do_update()
        .set((
            crate::schema::before_merge_pull_requests::github_updated_at
                .eq(snapshot.github_updated_at),
            crate::schema::before_merge_pull_requests::head_sha.eq(snapshot.head_sha),
            crate::schema::before_merge_pull_requests::unchecked.eq(&snapshot.unchecked),
        ))
        .execute_one(connection)
        .await?;
    Ok([previous.and_then(|old| old.head_sha), snapshot.head_sha].into_iter().flatten().collect())
}

pub const OPEN_PER_COMMIT: std::num::NonZeroU16 = std::num::NonZeroU16::new(21).unwrap();

pub async fn open_on_commit(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    head: crate::types::Commit,
) -> Result<Vec<Snapshot>, crate::Error> {
    crate::schema::before_merge_pull_requests::table
        .filter(crate::schema::before_merge_pull_requests::project_id.eq(project_id))
        .filter(crate::schema::before_merge_pull_requests::head_sha.eq(head))
        .order((
            crate::schema::before_merge_pull_requests::unchecked.is_null().asc(),
            crate::schema::before_merge_pull_requests::number.asc(),
        ))
        .select(Snapshot::as_select())
        .load_up_to(connection, OPEN_PER_COMMIT)
        .await
}

pub async fn check_id(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    head: crate::types::Commit,
) -> Result<Option<crate::types::PositiveBigint>, crate::Error> {
    crate::schema::before_merge_checks::table
        .find((project_id, head))
        .select(crate::schema::before_merge_checks::github_check_run_id)
        .load_at_most_one(connection)
        .await
}

pub async fn remember(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    head: crate::types::Commit,
    id: crate::types::PositiveBigint,
) -> Result<(), crate::Error> {
    diesel::insert_into(crate::schema::before_merge_checks::table)
        .values((
            crate::schema::before_merge_checks::project_id.eq(project_id),
            crate::schema::before_merge_checks::head_sha.eq(head),
            crate::schema::before_merge_checks::github_check_run_id.eq(id),
        ))
        .execute_one(connection)
        .await?;
    Ok(())
}
