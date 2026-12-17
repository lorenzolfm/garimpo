use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pair_not_equal!(crate::schema::mcp_run_actions::table, crate::schema::mcp_tokens::table);

pair_not_equal!(crate::schema::jobs::table, crate::schema::targets::table);
pair_not_equal!(crate::schema::runs::table, crate::schema::targets::table);
pair_not_equal!(crate::schema::projects::table, crate::schema::targets::table);

pub async fn rerun_enabled(
    connection: &mut crate::ReadConnection<'_>,
    job: crate::types::JobId,
) -> Result<bool, crate::Error> {
    let eligible = crate::schema::jobs::table
        .inner_join(crate::schema::runs::table.inner_join(crate::schema::projects::table))
        .left_join(crate::schema::targets::table)
        .filter(crate::schema::jobs::id.eq(job))
        .filter(crate::schema::projects::enabled.eq(true))
        .filter(
            crate::schema::jobs::target_id.is_null().or(crate::schema::targets::enabled.eq(true)),
        );
    diesel::select(diesel::dsl::exists(eligible)).load_one(connection).await
}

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
    let run_count: i64 = crate::schema::mcp_run_actions::table
        .filter(crate::schema::mcp_run_actions::token_id.eq(token))
        .filter(crate::schema::mcp_run_actions::at.gt(cutoff))
        .filter(crate::schema::mcp_run_actions::tool.eq_any(["trigger_run", "rerun_job"]))
        .count()
        .load_one(connection)
        .await?;
    assert!(run_count >= 0);
    let limit_i64 = i64::from(limit.get());
    if run_count >= limit_i64 {
        return Ok(false);
    }
    let schedule_count: i64 = crate::schema::mcp_schedule_actions::table
        .filter(crate::schema::mcp_schedule_actions::token_id.eq(token))
        .filter(crate::schema::mcp_schedule_actions::at.gt(cutoff))
        .count()
        .load_one(connection)
        .await?;
    assert!(schedule_count >= 0);
    let combined = run_count.saturating_add(schedule_count);
    if combined >= limit_i64 {
        return Ok(false);
    }
    let observability_count: i64 = crate::schema::mcp_observability_actions::table
        .filter(crate::schema::mcp_observability_actions::token_id.eq(token))
        .filter(crate::schema::mcp_observability_actions::at.gt(cutoff))
        .count()
        .load_one(connection)
        .await?;
    assert!(observability_count >= 0);
    Ok(combined.saturating_add(observability_count) < limit_i64)
}

pub async fn record_observability(
    connection: &mut crate::WriteConnection<'_>,
    log: crate::types::AdminLogId,
    token: crate::types::McpTokenId,
    tool: crate::types::mcp::McpObservabilityTool,
) -> Result<(), crate::Error> {
    diesel::insert_into(crate::schema::mcp_observability_actions::table)
        .values((
            crate::schema::mcp_observability_actions::admin_log_id.eq(log),
            crate::schema::mcp_observability_actions::token_id.eq(token),
            crate::schema::mcp_observability_actions::tool.eq(tool),
            crate::schema::mcp_observability_actions::at.eq(connection.now()),
        ))
        .execute_one(connection)
        .await
}

pub async fn record_schedule(
    connection: &mut crate::WriteConnection<'_>,
    log: crate::types::AdminLogId,
    token: crate::types::McpTokenId,
    tool: crate::types::mcp::McpScheduleTool,
) -> Result<(), crate::Error> {
    diesel::insert_into(crate::schema::mcp_schedule_actions::table)
        .values((
            crate::schema::mcp_schedule_actions::admin_log_id.eq(log),
            crate::schema::mcp_schedule_actions::token_id.eq(token),
            crate::schema::mcp_schedule_actions::tool.eq(tool),
            crate::schema::mcp_schedule_actions::at.eq(connection.now()),
        ))
        .execute_one(connection)
        .await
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

fn canonical_sender(login: &crate::types::GithubActor) -> crate::types::GithubActor {
    login
        .as_str()
        .to_ascii_lowercase()
        .parse()
        .unwrap_or_else(|_| unreachable!("lowercasing a GitHub login preserves its syntax"))
}

pub async fn remember_push(
    connection: &mut crate::WriteConnection<'_>,
    repo: crate::types::PositiveBigint,
    input: &crate::queries::ci_runs::CreateRunInput,
) -> Result<(), crate::Error> {
    assert!(matches!(input.trigger, crate::queries::ci_runs::RunTrigger::Push { .. }));
    assert!(input.ref_name.as_str().starts_with("refs/heads/"));
    diesel::insert_into(crate::schema::github_trusted_pushes::table)
        .values((
            crate::schema::github_trusted_pushes::github_repo_id.eq(repo),
            crate::schema::github_trusted_pushes::head_sha.eq(input.head_sha),
            crate::schema::github_trusted_pushes::ref_name.eq(&input.ref_name),
            crate::schema::github_trusted_pushes::sender.eq(canonical_sender(&input.actor)),
        ))
        .on_conflict_do_nothing()
        .execute_at_most_one(connection)
        .await?;
    Ok(())
}

pub async fn has_trusted_push(
    connection: &mut crate::ReadConnection<'_>,
    repo: crate::types::PositiveBigint,
    sha: crate::types::Commit,
    branch: Option<&crate::types::GitRefName>,
    trusted: &[&crate::types::GithubActor],
) -> Result<bool, crate::Error> {
    assert!(trusted.len() <= crate::types::ci::TRUSTED_AUTHORS_COUNT_MAX);
    let senders: Vec<_> = trusted.iter().map(|login| canonical_sender(login)).collect();
    let query = crate::schema::github_trusted_pushes::table
        .filter(crate::schema::github_trusted_pushes::github_repo_id.eq(repo))
        .filter(crate::schema::github_trusted_pushes::head_sha.eq(sha))
        .filter(crate::schema::github_trusted_pushes::sender.eq_any(senders));
    if let Some(branch) = branch {
        let exact = query.filter(crate::schema::github_trusted_pushes::ref_name.eq(branch));
        return diesel::select(diesel::dsl::exists(exact)).load_one(connection).await;
    }
    diesel::select(diesel::dsl::exists(query)).load_one(connection).await
}
