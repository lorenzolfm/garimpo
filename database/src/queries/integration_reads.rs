use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pair_not_equal!(
    crate::schema::integration_reads::table,
    crate::schema::integration_read_outcomes::table
);

pub const KEPT: time::Duration = time::Duration::days(90);
const PRUNED_PER_RECORD_MAX: u16 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asker {
    Token(crate::types::McpTokenId),
    FixWatch(crate::types::FixWatchId),
}

impl Asker {
    const fn columns(self) -> (Option<crate::types::McpTokenId>, Option<crate::types::FixWatchId>) {
        match self {
            Self::Token(id) => (Some(id), None),
            Self::FixWatch(id) => (None, Some(id)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRead {
    pub asker: Asker,
    pub project_id: crate::types::ProjectId,
    pub kind: crate::types::integrations::IntegrationKind,
    pub saved_query: Option<crate::types::sentinel::SentinelProbeName>,
    pub request: crate::types::integrations::IntegrationRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Admitted {
    pub id: crate::types::IntegrationReadId,
    pub public_id: crate::types::Uuidv7,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Finished {
    pub outcome: crate::types::integrations::IntegrationReadOutcome,
    pub items: crate::types::NonNegativeInteger,
    pub bytes: crate::types::NonNegativeInteger,
    pub elapsed_ms: crate::types::NonNegativeInteger,
    pub cost: Option<f64>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::integration_reads)]
pub struct Recorded {
    pub public_id: crate::types::Uuidv7,
    pub kind: crate::types::integrations::IntegrationKind,
    pub saved_query: Option<crate::types::sentinel::SentinelProbeName>,
    pub request: crate::types::integrations::IntegrationRequest,
    pub asked_at: time::OffsetDateTime,
}

pub async fn count_since(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    kind: crate::types::integrations::IntegrationKind,
    since: time::OffsetDateTime,
) -> Result<u32, crate::Error> {
    let count: i64 = crate::schema::integration_reads::table
        .filter(crate::schema::integration_reads::project_id.eq(project_id))
        .filter(crate::schema::integration_reads::kind.eq(kind))
        .filter(crate::schema::integration_reads::asked_at.gt(since))
        .count()
        .load_one(connection)
        .await?;
    Ok(u32::try_from(count).unwrap_or_else(|_| unreachable!("a count of {count} reads")))
}

pub async fn answered_to(
    connection: &mut crate::ReadConnection<'_>,
    token_id: crate::types::McpTokenId,
    wanted: &[crate::types::Uuidv7],
) -> Result<Vec<Recorded>, crate::Error> {
    let Some(limit) = u16::try_from(wanted.len()).ok().and_then(std::num::NonZeroU16::new) else {
        assert!(wanted.is_empty(), "{} results", wanted.len());
        return Ok(Vec::new());
    };
    crate::schema::integration_reads::table
        .inner_join(crate::schema::integration_read_outcomes::table)
        .filter(crate::schema::integration_reads::token_id.eq(token_id))
        .filter(crate::schema::integration_reads::public_id.eq_any(wanted))
        .filter(
            crate::schema::integration_read_outcomes::outcome
                .eq(crate::types::integrations::IntegrationReadOutcome::Answered),
        )
        .select(Recorded::as_select())
        .load_up_to(connection, limit)
        .await
}

pub async fn record(
    connection: &mut crate::WriteConnection<'_>,
    new: &NewRead,
) -> Result<Admitted, crate::Error> {
    let now = connection.now();
    let public_id = crate::types::Uuidv7::new(now);
    let (token_id, fix_watch_id) = new.asker.columns();
    let id = diesel::insert_into(crate::schema::integration_reads::table)
        .values((
            crate::schema::integration_reads::public_id.eq(public_id),
            crate::schema::integration_reads::token_id.eq(token_id),
            crate::schema::integration_reads::fix_watch_id.eq(fix_watch_id),
            crate::schema::integration_reads::project_id.eq(new.project_id),
            crate::schema::integration_reads::kind.eq(new.kind),
            crate::schema::integration_reads::saved_query.eq(new.saved_query.as_ref()),
            crate::schema::integration_reads::request.eq(&new.request),
            crate::schema::integration_reads::asked_at.eq(now),
        ))
        .returning(crate::schema::integration_reads::id)
        .get_one(connection)
        .await?;
    let old: Vec<crate::types::IntegrationReadId> = crate::schema::integration_reads::table
        .filter(crate::schema::integration_reads::asked_at.lt(now.get() - KEPT))
        .order(crate::schema::integration_reads::asked_at.asc())
        .select(crate::schema::integration_reads::id)
        .for_update()
        .skip_locked()
        .load_up_to(connection, const { std::num::NonZeroU16::new(PRUNED_PER_RECORD_MAX).unwrap() })
        .await?;
    diesel::delete(
        crate::schema::integration_reads::table
            .filter(crate::schema::integration_reads::id.eq_any(&old)),
    )
    .execute_at_most(connection, old.len())
    .await?;
    Ok(Admitted { id, public_id })
}

pub async fn finish(
    connection: &mut crate::WriteConnection<'_>,
    read_id: crate::types::IntegrationReadId,
    finished: &Finished,
) -> Result<(), crate::Error> {
    diesel::insert_into(crate::schema::integration_read_outcomes::table)
        .values((
            crate::schema::integration_read_outcomes::read_id.eq(read_id),
            crate::schema::integration_read_outcomes::outcome.eq(finished.outcome),
            crate::schema::integration_read_outcomes::items.eq(finished.items),
            crate::schema::integration_read_outcomes::bytes.eq(finished.bytes),
            crate::schema::integration_read_outcomes::elapsed_ms.eq(finished.elapsed_ms),
            crate::schema::integration_read_outcomes::cost.eq(finished.cost),
            crate::schema::integration_read_outcomes::finished_at.eq(connection.now()),
        ))
        .execute_one(connection)
        .await
}
