use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const LIST_LIMIT_MAX: u16 = 200;

#[derive(Debug, Clone, diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::ci_projects, check_for_backend(diesel::pg::Pg))]
pub struct Project {
    pub id: crate::types::CiProjectId,
    pub public_id: crate::types::Uuidv7,
    pub name: String,
    pub repo_url: String,
    pub default_branch: String,
    pub target_nix_system: String,
    pub created_at: time::OffsetDateTime,
}

pub struct NewProject<'a> {
    pub name: &'a str,
    pub repo_url: &'a str,
    pub default_branch: &'a str,
    pub target_nix_system: &'a str,
}

pub async fn create(
    connection: &mut crate::WriteConnection<'_>,
    project: NewProject<'_>,
) -> Result<Project, crate::Error> {
    let now = connection.now();
    let public_id = crate::types::Uuidv7::new(now);
    diesel::insert_into(crate::schema::ci_projects::table)
        .values((
            crate::schema::ci_projects::public_id.eq(public_id),
            crate::schema::ci_projects::name.eq(project.name),
            crate::schema::ci_projects::repo_url.eq(project.repo_url),
            crate::schema::ci_projects::default_branch.eq(project.default_branch),
            crate::schema::ci_projects::target_nix_system.eq(project.target_nix_system),
            crate::schema::ci_projects::created_at.eq(now),
        ))
        .returning(Project::as_select())
        .get_one(connection)
        .await
}

pub async fn find_by_public_id(
    connection: &mut crate::ReadConnection<'_>,
    public_id: crate::types::Uuidv7,
) -> Result<Option<Project>, crate::Error> {
    crate::schema::ci_projects::table
        .filter(crate::schema::ci_projects::public_id.eq(public_id))
        .select(Project::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn find_by_name(
    connection: &mut crate::ReadConnection<'_>,
    name: &str,
) -> Result<Option<Project>, crate::Error> {
    crate::schema::ci_projects::table
        .filter(crate::schema::ci_projects::name.eq(name))
        .select(Project::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn find_by_id(
    connection: &mut crate::ReadConnection<'_>,
    id: crate::types::CiProjectId,
) -> Result<Option<Project>, crate::Error> {
    crate::schema::ci_projects::table
        .find(id)
        .select(Project::as_select())
        .load_at_most_one(connection)
        .await
}

pub async fn list(
    connection: &mut crate::ReadConnection<'_>,
    limit: u16,
) -> Result<Vec<Project>, crate::Error> {
    let limit = std::num::NonZeroU16::new(limit.min(LIST_LIMIT_MAX))
        .unwrap_or(std::num::NonZeroU16::MIN);
    crate::schema::ci_projects::table
        .order_by((crate::schema::ci_projects::name.asc(), crate::schema::ci_projects::id.asc()))
        .select(Project::as_select())
        .load_up_to(connection, limit)
        .await
}
