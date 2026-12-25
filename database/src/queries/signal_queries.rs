use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pair_not_equal!(crate::schema::signal_queries::table, crate::schema::data_source_feeds::table);

diesel::joinable!(crate::schema::signal_queries -> crate::schema::data_source_feeds (feed_id));

pub const KEPT: time::Duration = time::Duration::days(90);
pub const LOGS_REREAD_MAX: u16 = 512;
const PRUNED_PER_RECORD_MAX: u16 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Metrics { step: crate::types::PositiveInteger },
    Logs,
    Traces,
}

impl Signal {
    const fn kind(self) -> crate::types::observability::ProjectProbeKind {
        match self {
            Self::Metrics { .. } => crate::types::observability::ProjectProbeKind::Metrics,
            Self::Logs => crate::types::observability::ProjectProbeKind::Logs,
            Self::Traces => crate::types::observability::ProjectProbeKind::Traces,
        }
    }

    const fn feed_type(self) -> crate::types::data_sources::DataSourceFeedType {
        match self {
            Self::Metrics { .. } => crate::types::data_sources::DataSourceFeedType::Prometheus,
            Self::Logs => crate::types::data_sources::DataSourceFeedType::Loki,
            Self::Traces => crate::types::data_sources::DataSourceFeedType::Tempo,
        }
    }

    const fn step(self) -> Option<crate::types::PositiveInteger> {
        match self {
            Self::Metrics { step } => Some(step),
            Self::Logs | Self::Traces => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSignalQuery {
    pub token_id: crate::types::McpTokenId,
    pub project_id: crate::types::ProjectId,
    pub feed_id: crate::types::DataSourceFeedId,
    pub signal: Signal,
    pub query: crate::types::mcp::SignalQueryText,
    pub window_start: time::OffsetDateTime,
    pub window_end: time::OffsetDateTime,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
pub struct Recorded {
    #[diesel(select_expression = crate::schema::signal_queries::public_id)]
    pub public_id: crate::types::Uuidv7,
    #[diesel(select_expression = crate::schema::data_source_feeds::public_id)]
    pub feed: crate::types::Uuidv7,
    #[diesel(select_expression = crate::schema::signal_queries::kind)]
    pub kind: crate::types::observability::ProjectProbeKind,
    #[diesel(select_expression = crate::schema::signal_queries::query)]
    pub query: crate::types::mcp::SignalQueryText,
    #[diesel(select_expression = crate::schema::signal_queries::window_start)]
    pub window_start: time::OffsetDateTime,
    #[diesel(select_expression = crate::schema::signal_queries::window_end)]
    pub window_end: time::OffsetDateTime,
    #[diesel(select_expression = crate::schema::signal_queries::step_seconds)]
    pub step_seconds: Option<crate::types::PositiveInteger>,
}

pub async fn list_of_token(
    connection: &mut crate::ReadConnection<'_>,
    token_id: crate::types::McpTokenId,
    wanted: &[crate::types::Uuidv7],
) -> Result<Vec<Recorded>, crate::Error> {
    let Some(limit) = u16::try_from(wanted.len()).ok().and_then(std::num::NonZeroU16::new) else {
        assert!(wanted.is_empty(), "{} results", wanted.len());
        return Ok(Vec::new());
    };
    crate::schema::signal_queries::table
        .inner_join(crate::schema::data_source_feeds::table)
        .filter(crate::schema::signal_queries::token_id.eq(token_id))
        .filter(crate::schema::signal_queries::public_id.eq_any(wanted))
        .select(Recorded::as_select())
        .load_up_to(connection, limit)
        .await
}

pub async fn logs_of_token(
    connection: &mut crate::ReadConnection<'_>,
    token_id: crate::types::McpTokenId,
) -> Result<Vec<Recorded>, crate::Error> {
    crate::schema::signal_queries::table
        .inner_join(crate::schema::data_source_feeds::table)
        .filter(crate::schema::signal_queries::token_id.eq(token_id))
        .filter(
            crate::schema::signal_queries::kind
                .eq(crate::types::observability::ProjectProbeKind::Logs),
        )
        .order(crate::schema::signal_queries::id.asc())
        .select(Recorded::as_select())
        .load_up_to(connection, const { std::num::NonZeroU16::new(LOGS_REREAD_MAX).unwrap() })
        .await
}

pub async fn by_public_ids(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    wanted: &[crate::types::Uuidv7],
) -> Result<Vec<Recorded>, crate::Error> {
    let Some(limit) = u16::try_from(wanted.len()).ok().and_then(std::num::NonZeroU16::new) else {
        assert!(wanted.is_empty(), "{} results", wanted.len());
        return Ok(Vec::new());
    };
    crate::schema::signal_queries::table
        .inner_join(crate::schema::data_source_feeds::table)
        .filter(crate::schema::signal_queries::project_id.eq(project_id))
        .filter(crate::schema::signal_queries::public_id.eq_any(wanted))
        .select(Recorded::as_select())
        .load_up_to(connection, limit)
        .await
}

pub async fn record(
    connection: &mut crate::WriteConnection<'_>,
    new: &NewSignalQuery,
) -> Result<crate::types::Uuidv7, crate::Error> {
    assert!(new.window_start < new.window_end);
    let now = connection.now();
    let public_id = crate::types::Uuidv7::new(now);
    diesel::insert_into(crate::schema::signal_queries::table)
        .values((
            crate::schema::signal_queries::public_id.eq(public_id),
            crate::schema::signal_queries::token_id.eq(new.token_id),
            crate::schema::signal_queries::project_id.eq(new.project_id),
            crate::schema::signal_queries::feed_id.eq(new.feed_id),
            crate::schema::signal_queries::feed_type.eq(new.signal.feed_type()),
            crate::schema::signal_queries::kind.eq(new.signal.kind()),
            crate::schema::signal_queries::query.eq(&new.query),
            crate::schema::signal_queries::window_start.eq(new.window_start),
            crate::schema::signal_queries::window_end.eq(new.window_end),
            crate::schema::signal_queries::step_seconds.eq(new.signal.step()),
            crate::schema::signal_queries::asked_at.eq(now.get().max(new.window_end)),
        ))
        .execute_one(connection)
        .await?;
    let old: Vec<i64> = crate::schema::signal_queries::table
        .filter(crate::schema::signal_queries::asked_at.lt(now.get() - KEPT))
        .order(crate::schema::signal_queries::asked_at.asc())
        .select(crate::schema::signal_queries::id)
        .for_update()
        .skip_locked()
        .load_up_to(connection, const { std::num::NonZeroU16::new(PRUNED_PER_RECORD_MAX).unwrap() })
        .await?;
    diesel::delete(
        crate::schema::signal_queries::table.filter(crate::schema::signal_queries::id.eq_any(&old)),
    )
    .execute_at_most(connection, old.len())
    .await?;
    Ok(public_id)
}
