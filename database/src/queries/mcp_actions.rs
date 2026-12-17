use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pair_not_equal!(crate::schema::mcp_run_actions::table, crate::schema::mcp_tokens::table);

pub async fn active_writer(
    connection: &mut crate::ReadConnection<'_>,
    id: crate::types::McpTokenId,
) -> Result<bool, crate::Error> {
    let active = crate::schema::mcp_tokens::table
        .find(id)
        .filter(crate::schema::mcp_tokens::scope.eq(crate::types::mcp::McpTokenScope::Write))
        .filter(crate::schema::mcp_tokens::revoked_at.is_null())
        .filter(crate::schema::mcp_tokens::expires_at.gt(connection.now()));
    diesel::select(diesel::dsl::exists(active)).load_one(connection).await
}

pub async fn budget_available(
    connection: &mut crate::ReadConnection<'_>,
    token: crate::types::McpTokenId,
    limit: std::num::NonZeroU16,
) -> Result<bool, crate::Error> {
    let cutoff = connection.now().get() - time::Duration::HOUR;
    let count: i64 = crate::schema::mcp_run_actions::table
        .filter(crate::schema::mcp_run_actions::token_id.eq(token))
        .filter(crate::schema::mcp_run_actions::at.gt(cutoff))
        .filter(crate::schema::mcp_run_actions::tool.eq_any(["trigger_run", "rerun_job"]))
        .count()
        .load_one(connection)
        .await?;
    Ok(count < i64::from(limit.get()))
}

pub async fn record(
    connection: &mut crate::WriteConnection<'_>,
    log: crate::types::AdminLogId,
    token: crate::types::McpTokenId,
    run: crate::types::RunId,
    tool: &str,
) -> Result<(), crate::Error> {
    diesel::insert_into(crate::schema::mcp_run_actions::table)
        .values((
            crate::schema::mcp_run_actions::admin_log_id.eq(log),
            crate::schema::mcp_run_actions::token_id.eq(token),
            crate::schema::mcp_run_actions::run_id.eq(run),
            crate::schema::mcp_run_actions::tool.eq(tool),
            crate::schema::mcp_run_actions::at.eq(connection.now()),
        ))
        .execute_one(connection)
        .await
}

#[derive(Debug, diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::mcp_run_actions, check_for_backend(diesel::pg::Pg))]
pub struct RunAction {
    pub tool: String,
    #[diesel(select_expression = crate::schema::mcp_tokens::name)]
    #[diesel(select_expression_type = crate::schema::mcp_tokens::name)]
    pub name: crate::types::mcp::McpTokenName,
    pub at: time::OffsetDateTime,
}

const RECENT_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(50).unwrap();

pub async fn recent(
    connection: &mut crate::ReadConnection<'_>,
    run: crate::types::RunId,
) -> Result<Vec<RunAction>, crate::Error> {
    crate::schema::mcp_run_actions::table
        .inner_join(crate::schema::mcp_tokens::table)
        .filter(crate::schema::mcp_run_actions::run_id.eq(run))
        .order(crate::schema::mcp_run_actions::admin_log_id.desc())
        .select(RunAction::as_select())
        .load_up_to(connection, RECENT_MAX)
        .await
}

pub async fn remember_push(
    connection: &mut crate::WriteConnection<'_>,
    repo: crate::types::PositiveBigint,
    input: &crate::queries::ci_runs::CreateRunInput,
) -> Result<(), crate::Error> {
    diesel::insert_into(crate::schema::github_trusted_pushes::table)
        .values((
            crate::schema::github_trusted_pushes::github_repo_id.eq(repo),
            crate::schema::github_trusted_pushes::head_sha.eq(input.head_sha),
            crate::schema::github_trusted_pushes::ref_name.eq(&input.ref_name),
            crate::schema::github_trusted_pushes::sender.eq(&input.actor),
        ))
        .on_conflict((
            crate::schema::github_trusted_pushes::github_repo_id,
            crate::schema::github_trusted_pushes::head_sha,
            crate::schema::github_trusted_pushes::ref_name,
        ))
        .do_update()
        .set(crate::schema::github_trusted_pushes::sender.eq(&input.actor))
        .execute_one(connection)
        .await
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::github_trusted_pushes, check_for_backend(diesel::pg::Pg))]
pub struct TrustedPush {
    pub sender: crate::types::GithubActor,
    pub ref_name: crate::types::GitRefName,
}

pub async fn trusted_push(
    connection: &mut crate::ReadConnection<'_>,
    repo: crate::types::PositiveBigint,
    sha: crate::types::Commit,
    branch: Option<&crate::types::GitRefName>,
) -> Result<Option<TrustedPush>, crate::Error> {
    let query = crate::schema::github_trusted_pushes::table
        .filter(crate::schema::github_trusted_pushes::github_repo_id.eq(repo))
        .filter(crate::schema::github_trusted_pushes::head_sha.eq(sha));
    if let Some(branch) = branch {
        return query
            .filter(crate::schema::github_trusted_pushes::ref_name.eq(branch))
            .select(TrustedPush::as_select())
            .load_at_most_one(connection)
            .await;
    }
    Ok(query
        .order(crate::schema::github_trusted_pushes::ref_name)
        .select(TrustedPush::as_select())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?
        .into_iter()
        .next())
}
