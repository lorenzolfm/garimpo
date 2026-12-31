use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

const SOURCES_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(8).unwrap();

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::source_checks)]
struct SourceCheckRow {
    source: crate::types::inbox::CheckSource,
    checked_at: Option<time::OffsetDateTime>,
    failing_since: Option<time::OffsetDateTime>,
    error: Option<crate::types::NonEmptyText>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::source_checks)]
struct FailingRow {
    failing_since: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub since: time::OffsetDateTime,
    pub error: crate::types::NonEmptyText,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceCheck {
    pub source: crate::types::inbox::CheckSource,
    pub checked_at: Option<time::OffsetDateTime>,
    pub failure: Option<Failure>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Success {
    Insights,
}

impl Success {
    #[must_use]
    pub const fn source(&self) -> crate::types::inbox::CheckSource {
        match self {
            Self::Insights => crate::types::inbox::CheckSource::Insights,
        }
    }
}

pub async fn list(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<SourceCheck>, crate::Error> {
    let rows = crate::schema::source_checks::table
        .filter(crate::schema::source_checks::source.eq(crate::types::inbox::CheckSource::Insights))
        .order(crate::schema::source_checks::source.asc())
        .select(SourceCheckRow::as_select())
        .load_up_to(connection, SOURCES_MAX)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| SourceCheck {
            source: row.source,
            checked_at: row.checked_at,
            failure: row
                .failing_since
                .zip(row.error)
                .map(|(since, error)| Failure { since, error }),
        })
        .collect())
}

pub async fn record_success(
    connection: &mut crate::WriteConnection<'_>,
    success: &Success,
) -> Result<(), crate::Error> {
    diesel::insert_into(crate::schema::source_checks::table)
        .values((
            crate::schema::source_checks::source.eq(success.source()),
            crate::schema::source_checks::checked_at.eq(Some(connection.now().get())),
            crate::schema::source_checks::failing_since.eq(None::<time::OffsetDateTime>),
            crate::schema::source_checks::error.eq(None::<&crate::types::NonEmptyText>),
        ))
        .on_conflict(crate::schema::source_checks::source)
        .do_update()
        .set((
            crate::schema::source_checks::checked_at
                .eq(diesel::upsert::excluded(crate::schema::source_checks::checked_at)),
            crate::schema::source_checks::failing_since
                .eq(diesel::upsert::excluded(crate::schema::source_checks::failing_since)),
            crate::schema::source_checks::error
                .eq(diesel::upsert::excluded(crate::schema::source_checks::error)),
        ))
        .execute_one(connection)
        .await
}

pub async fn record_failure(
    connection: &mut crate::WriteConnection<'_>,
    source: crate::types::inbox::CheckSource,
    error: &crate::types::NonEmptyText,
) -> Result<(), crate::Error> {
    let known = crate::schema::source_checks::table
        .find(source)
        .select(FailingRow::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await?;
    let failing_since =
        known.and_then(|row| row.failing_since).unwrap_or_else(|| connection.now().get());
    diesel::insert_into(crate::schema::source_checks::table)
        .values((
            crate::schema::source_checks::source.eq(source),
            crate::schema::source_checks::failing_since.eq(Some(failing_since)),
            crate::schema::source_checks::error.eq(Some(error)),
        ))
        .on_conflict(crate::schema::source_checks::source)
        .do_update()
        .set((
            crate::schema::source_checks::failing_since
                .eq(diesel::upsert::excluded(crate::schema::source_checks::failing_since)),
            crate::schema::source_checks::error
                .eq(diesel::upsert::excluded(crate::schema::source_checks::error)),
        ))
        .execute_one(connection)
        .await
}
