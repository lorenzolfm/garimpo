use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const PER_TOKEN_MAX: u16 = 64;
pub const KEPT: time::Duration = time::Duration::days(1);
const PRUNED_PER_RECORD_MAX: u16 = 100;

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::job_log_reads, check_for_backend(diesel::pg::Pg))]
pub struct JobLogRead {
    pub job_id: crate::types::JobId,
    pub start_byte: crate::types::NonNegativeBigint,
    pub end_byte: crate::types::NonNegativeBigint,
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordOutcome {
    Recorded,
    NotOfAnAnalysis,
    TooMany,
}

pub async fn record(
    connection: &mut crate::WriteConnection<'_>,
    token_id: crate::types::McpTokenId,
    read: &JobLogRead,
) -> Result<RecordOutcome, crate::Error> {
    assert!(*read.start_byte < *read.end_byte);
    let analyses: i64 = crate::schema::mcp_tokens::table
        .filter(crate::schema::mcp_tokens::id.eq(token_id))
        .filter(crate::schema::mcp_tokens::analysis_id.is_not_null())
        .count()
        .load_one(connection)
        .await?;
    if analyses == 0 {
        return Ok(RecordOutcome::NotOfAnAnalysis);
    }
    let count: i64 = crate::schema::job_log_reads::table
        .filter(crate::schema::job_log_reads::token_id.eq(token_id))
        .count()
        .load_one(connection)
        .await?;
    if count >= i64::from(PER_TOKEN_MAX) {
        return Ok(RecordOutcome::TooMany);
    }
    let now = connection.now();
    diesel::insert_into(crate::schema::job_log_reads::table)
        .values((
            crate::schema::job_log_reads::token_id.eq(token_id),
            crate::schema::job_log_reads::job_id.eq(read.job_id),
            crate::schema::job_log_reads::start_byte.eq(read.start_byte),
            crate::schema::job_log_reads::end_byte.eq(read.end_byte),
            crate::schema::job_log_reads::read_at.eq(now),
        ))
        .execute_one(connection)
        .await?;
    let old: Vec<i64> = crate::schema::job_log_reads::table
        .filter(crate::schema::job_log_reads::read_at.lt(now.get() - KEPT))
        .order(crate::schema::job_log_reads::read_at.asc())
        .select(crate::schema::job_log_reads::id)
        .for_update()
        .skip_locked()
        .load_up_to(connection, const { std::num::NonZeroU16::new(PRUNED_PER_RECORD_MAX).unwrap() })
        .await?;
    diesel::delete(
        crate::schema::job_log_reads::table.filter(crate::schema::job_log_reads::id.eq_any(&old)),
    )
    .execute_at_most(connection, old.len())
    .await?;
    Ok(RecordOutcome::Recorded)
}

pub async fn of_token(
    connection: &mut crate::ReadConnection<'_>,
    token_id: crate::types::McpTokenId,
) -> Result<Vec<JobLogRead>, crate::Error> {
    crate::schema::job_log_reads::table
        .filter(crate::schema::job_log_reads::token_id.eq(token_id))
        .order(crate::schema::job_log_reads::id.asc())
        .select(JobLogRead::as_select())
        .load_up_to(connection, const { std::num::NonZeroU16::new(PER_TOKEN_MAX).unwrap() })
        .await
}
