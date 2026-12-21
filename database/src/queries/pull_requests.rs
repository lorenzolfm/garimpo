use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

pair_not_equal!(crate::schema::projects::table, crate::schema::project_pull_request_syncs::table);

pub const UPSERT_BATCH_MAX: usize = 250;
pub const UPSERT_RECORDS_MAX: usize = 10_000;
pub const PULL_REQUEST_TOP_AUTHORS_MAX: std::num::NonZeroU16 =
    std::num::NonZeroU16::new(8).unwrap();
pub const PULL_REQUEST_OTHER_AUTHOR: &str = "other";

const PULL_REQUEST_STATE_COUNT_MAX: u16 = 3;
const TOP_AUTHOR_STATE_ROWS_MAX: u16 =
    PULL_REQUEST_TOP_AUTHORS_MAX.get() * PULL_REQUEST_STATE_COUNT_MAX;
#[expect(
    clippy::as_conversions,
    reason = "widening u16 in const arithmetic where From is not const"
)]
pub const COUNTED_PULL_REQUEST_ROWS_MAX: usize = (crate::queries::ci_projects::DECLARED_PROJECTS_MAX
    as usize)
    * (PULL_REQUEST_TOP_AUTHORS_MAX.get() as usize + 1)
    * crate::types::PullRequestState::ALL.len();

const _: () = assert!(UPSERT_BATCH_MAX > 0);
const _: () = assert!(UPSERT_RECORDS_MAX >= UPSERT_BATCH_MAX);
#[expect(
    clippy::as_conversions,
    reason = "widening u16 in const assert against usize where From is not const"
)]
const _: () = assert!(UPSERT_BATCH_MAX * 6 < u16::MAX as usize);
#[expect(
    clippy::as_conversions,
    reason = "widening u16 in const assert against slice len where From is not const"
)]
const _: () =
    assert!((PULL_REQUEST_STATE_COUNT_MAX as usize) == crate::types::PullRequestState::ALL.len());

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PullRequestAuthorLabel(PullRequestAuthorLabelInner);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum PullRequestAuthorLabelInner {
    Author(crate::types::PullRequestAuthor),
    Other,
}

impl PullRequestAuthorLabel {
    #[must_use]
    pub fn from_author(author: crate::types::PullRequestAuthor) -> Self {
        if author.as_str() == PULL_REQUEST_OTHER_AUTHOR {
            Self(PullRequestAuthorLabelInner::Other)
        } else {
            Self(PullRequestAuthorLabelInner::Author(author))
        }
    }

    #[must_use]
    pub const fn other() -> Self {
        Self(PullRequestAuthorLabelInner::Other)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        match &self.0 {
            PullRequestAuthorLabelInner::Author(author) => author.as_str(),
            PullRequestAuthorLabelInner::Other => PULL_REQUEST_OTHER_AUTHOR,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectPullRequestSyncState {
    pub backfilled_at: time::OffsetDateTime,
    pub watermark_at: time::OffsetDateTime,
    pub last_synced_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectPullRequestSyncTarget {
    pub project_id: crate::types::ProjectId,
    pub slug: crate::types::ProjectSlug,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub installation_id: Option<crate::types::PositiveBigint>,
    pub sync: Option<ProjectPullRequestSyncState>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestRecord {
    pub number: crate::types::PositiveBigint,
    pub author: crate::types::PullRequestAuthor,
    pub state: crate::types::PullRequestState,
    pub github_updated_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestAuthorCount {
    pub project_slug: crate::types::ProjectSlug,
    pub author: PullRequestAuthorLabel,
    pub state: crate::types::PullRequestState,
    pub pull_requests: u64,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
struct EnabledProjectRow {
    id: crate::types::ProjectId,
    slug: crate::types::ProjectSlug,
    github_owner: crate::types::GithubLogin,
    github_repo: crate::types::GithubRepoName,
    installation_id: Option<crate::types::PositiveBigint>,
}

#[expect(
    clippy::struct_field_names,
    reason = "Diesel Selectable field names match the project_pull_request_syncs columns"
)]
#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(
    table_name = crate::schema::project_pull_request_syncs,
    check_for_backend(diesel::pg::Pg)
)]
struct SyncStateRow {
    backfilled_at: time::OffsetDateTime,
    watermark_at: time::OffsetDateTime,
    last_synced_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
struct EnabledProjectWithSyncRow {
    #[diesel(embed)]
    project: EnabledProjectRow,
    #[diesel(embed)]
    sync: Option<SyncStateRow>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects, check_for_backend(diesel::pg::Pg))]
struct SyncedProjectRow {
    id: crate::types::ProjectId,
    slug: crate::types::ProjectSlug,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::project_pull_requests, check_for_backend(diesel::pg::Pg))]
struct TopAuthorRow {
    author: crate::types::PullRequestAuthor,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::project_pull_requests, check_for_backend(diesel::pg::Pg))]
struct AuthorStateCountRow {
    author: crate::types::PullRequestAuthor,
    state: crate::types::PullRequestState,
    #[diesel(select_expression = diesel::dsl::count_star())]
    #[diesel(select_expression_type = diesel::dsl::count_star)]
    pull_requests: i64,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::project_pull_requests, check_for_backend(diesel::pg::Pg))]
struct StateCountRow {
    state: crate::types::PullRequestState,
    #[diesel(select_expression = diesel::dsl::count_star())]
    #[diesel(select_expression_type = diesel::dsl::count_star)]
    pull_requests: i64,
}

pub async fn list_enabled_projects_with_sync(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<ProjectPullRequestSyncTarget>, crate::Error> {
    let rows: Vec<EnabledProjectWithSyncRow> = crate::schema::projects::table
        .left_join(crate::schema::project_pull_request_syncs::table.on(
            crate::schema::projects::id.eq(crate::schema::project_pull_request_syncs::project_id),
        ))
        .filter(crate::schema::projects::enabled.eq(true))
        .select(EnabledProjectWithSyncRow::as_select())
        .order(crate::schema::projects::id.asc())
        .load_at_most(connection, crate::queries::ci_projects::DECLARED_PROJECTS_MAX)
        .await?;
    assert!(rows.len() <= usize::from(crate::queries::ci_projects::DECLARED_PROJECTS_MAX));
    Ok(rows
        .into_iter()
        .map(|row| {
            if let Some(ref state) = row.sync {
                assert!(state.last_synced_at >= state.backfilled_at);
            }
            ProjectPullRequestSyncTarget {
                project_id: row.project.id,
                slug: row.project.slug,
                github_owner: row.project.github_owner,
                github_repo: row.project.github_repo,
                installation_id: row.project.installation_id,
                sync: row.sync.map(|state| ProjectPullRequestSyncState {
                    backfilled_at: state.backfilled_at,
                    watermark_at: state.watermark_at,
                    last_synced_at: state.last_synced_at,
                }),
            }
        })
        .collect())
}

pub async fn upsert_pull_request(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    record: &PullRequestRecord,
) -> Result<(), crate::Error> {
    upsert_pull_requests(connection, project_id, std::slice::from_ref(record)).await
}

pub async fn upsert_pull_requests(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    records: &[PullRequestRecord],
) -> Result<(), crate::Error> {
    assert!(
        records.len() <= UPSERT_RECORDS_MAX,
        "pull request upsert batch size {} exceeds {UPSERT_RECORDS_MAX}",
        records.len()
    );
    if records.is_empty() {
        return Ok(());
    }
    let now = connection.now();
    let mut seen = std::collections::BTreeSet::new();
    for chunk in records.chunks(UPSERT_BATCH_MAX) {
        assert_ne!(chunk.len(), 0);
        assert!(chunk.len() <= UPSERT_BATCH_MAX);
        let values: Vec<_> = chunk
            .iter()
            .map(|record| {
                assert!(
                    seen.insert(record.number),
                    "duplicate pull request number {} in upsert batch",
                    *record.number
                );
                (
                    crate::schema::project_pull_requests::project_id.eq(project_id),
                    crate::schema::project_pull_requests::number.eq(record.number),
                    crate::schema::project_pull_requests::author.eq(&record.author),
                    crate::schema::project_pull_requests::state.eq(record.state),
                    crate::schema::project_pull_requests::github_updated_at
                        .eq(record.github_updated_at),
                    crate::schema::project_pull_requests::synced_at.eq(now),
                )
            })
            .collect();
        let upsert = diesel::insert_into(crate::schema::project_pull_requests::table)
            .values(values)
            .on_conflict((
                crate::schema::project_pull_requests::project_id,
                crate::schema::project_pull_requests::number,
            ))
            .do_update()
            .set((
                crate::schema::project_pull_requests::author
                    .eq(diesel::upsert::excluded(crate::schema::project_pull_requests::author)),
                crate::schema::project_pull_requests::state
                    .eq(diesel::upsert::excluded(crate::schema::project_pull_requests::state)),
                crate::schema::project_pull_requests::github_updated_at.eq(
                    diesel::upsert::excluded(
                        crate::schema::project_pull_requests::github_updated_at,
                    ),
                ),
                crate::schema::project_pull_requests::synced_at.eq(
                    crate::queries::sql_functions::greatest_timestamptz(
                        crate::schema::project_pull_requests::synced_at,
                        diesel::upsert::excluded(crate::schema::project_pull_requests::synced_at),
                    ),
                ),
            ));
        let filter =
            diesel::upsert::excluded(crate::schema::project_pull_requests::github_updated_at)
                .ge(crate::schema::project_pull_requests::github_updated_at)
                .and(
                    crate::schema::project_pull_requests::state
                        .ne(crate::types::PullRequestState::Merged)
                        .or(diesel::upsert::excluded(crate::schema::project_pull_requests::state)
                            .eq(crate::types::PullRequestState::Merged)),
                );
        diesel::query_dsl::methods::FilterDsl::filter(upsert, filter)
            .execute_at_most(connection, chunk.len())
            .await?;
    }
    assert_eq!(seen.len(), records.len());
    Ok(())
}

pub async fn record_project_pull_request_sync(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    watermark_at: time::OffsetDateTime,
) -> Result<(), crate::Error> {
    let now = connection.now();
    diesel::insert_into(crate::schema::project_pull_request_syncs::table)
        .values((
            crate::schema::project_pull_request_syncs::project_id.eq(project_id),
            crate::schema::project_pull_request_syncs::backfilled_at.eq(now),
            crate::schema::project_pull_request_syncs::watermark_at.eq(watermark_at),
            crate::schema::project_pull_request_syncs::last_synced_at.eq(now),
        ))
        .on_conflict(crate::schema::project_pull_request_syncs::project_id)
        .do_update()
        .set((
            crate::schema::project_pull_request_syncs::watermark_at.eq(
                crate::queries::sql_functions::greatest_timestamptz(
                    crate::schema::project_pull_request_syncs::watermark_at,
                    diesel::upsert::excluded(
                        crate::schema::project_pull_request_syncs::watermark_at,
                    ),
                ),
            ),
            crate::schema::project_pull_request_syncs::last_synced_at.eq(
                crate::queries::sql_functions::greatest_timestamptz(
                    crate::schema::project_pull_request_syncs::last_synced_at,
                    diesel::upsert::excluded(
                        crate::schema::project_pull_request_syncs::last_synced_at,
                    ),
                ),
            ),
        ))
        .execute_one(connection)
        .await?;
    Ok(())
}

pub async fn count_pull_requests_by_author(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<PullRequestAuthorCount>, crate::Error> {
    let projects: Vec<SyncedProjectRow> = crate::schema::projects::table
        .inner_join(crate::schema::project_pull_request_syncs::table.on(
            crate::schema::projects::id.eq(crate::schema::project_pull_request_syncs::project_id),
        ))
        .filter(crate::schema::projects::enabled.eq(true))
        .select(SyncedProjectRow::as_select())
        .order(crate::schema::projects::slug.asc())
        .load_at_most(connection, crate::queries::ci_projects::DECLARED_PROJECTS_MAX)
        .await?;
    assert!(projects.len() <= usize::from(crate::queries::ci_projects::DECLARED_PROJECTS_MAX));
    let mut counts = Vec::new();
    for project in projects {
        let top_page: crate::Page<TopAuthorRow> = crate::schema::project_pull_requests::table
            .filter(crate::schema::project_pull_requests::project_id.eq(project.id))
            .group_by(crate::schema::project_pull_requests::author)
            .select(TopAuthorRow::as_select())
            .order((
                diesel::dsl::count_star().desc(),
                crate::schema::project_pull_requests::author.asc(),
            ))
            .load_page(connection, PULL_REQUEST_TOP_AUTHORS_MAX)
            .await?;
        let has_other = top_page.more_after().is_some();
        let top_authors: Vec<crate::types::PullRequestAuthor> =
            top_page.into_rows().into_iter().map(|row| row.author).collect();
        if top_authors.is_empty() {
            assert!(!has_other);
            continue;
        }
        assert!(top_authors.len() <= usize::from(PULL_REQUEST_TOP_AUTHORS_MAX.get()));
        let top_rows: Vec<AuthorStateCountRow> = crate::schema::project_pull_requests::table
            .filter(crate::schema::project_pull_requests::project_id.eq(project.id))
            .filter(crate::schema::project_pull_requests::author.eq_any(&top_authors))
            .group_by((
                crate::schema::project_pull_requests::author,
                crate::schema::project_pull_requests::state,
            ))
            .select(AuthorStateCountRow::as_select())
            .order((
                crate::schema::project_pull_requests::author.asc(),
                crate::schema::project_pull_requests::state.asc(),
            ))
            .load_at_most(connection, TOP_AUTHOR_STATE_ROWS_MAX)
            .await?;
        assert_ne!(top_rows.len(), 0);

        let mut per_project: std::collections::BTreeMap<
            (PullRequestAuthorLabel, crate::types::PullRequestState),
            u64,
        > = std::collections::BTreeMap::new();
        for author in &top_authors {
            let label = PullRequestAuthorLabel::from_author(author.clone());
            for &state in crate::types::PullRequestState::ALL {
                per_project.entry((label.clone(), state)).or_insert(0);
            }
        }
        for row in top_rows {
            let pull_requests = u64::try_from(row.pull_requests)
                .unwrap_or_else(|_| unreachable!("{}", row.pull_requests));
            assert!(pull_requests > 0, "GROUP BY count_star is always positive");
            let label = PullRequestAuthorLabel::from_author(row.author);
            *per_project.entry((label, row.state)).or_insert(0) += pull_requests;
        }
        if has_other {
            let other_rows: Vec<StateCountRow> = crate::schema::project_pull_requests::table
                .filter(crate::schema::project_pull_requests::project_id.eq(project.id))
                .filter(diesel::dsl::not(
                    crate::schema::project_pull_requests::author.eq_any(&top_authors),
                ))
                .group_by(crate::schema::project_pull_requests::state)
                .select(StateCountRow::as_select())
                .order(crate::schema::project_pull_requests::state.asc())
                .load_at_most(connection, PULL_REQUEST_STATE_COUNT_MAX)
                .await?;
            assert_ne!(other_rows.len(), 0);
            for &state in crate::types::PullRequestState::ALL {
                per_project.entry((PullRequestAuthorLabel::other(), state)).or_insert(0);
            }
            for row in other_rows {
                let pull_requests = u64::try_from(row.pull_requests)
                    .unwrap_or_else(|_| unreachable!("{}", row.pull_requests));
                assert!(pull_requests > 0, "GROUP BY count_star is always positive");
                *per_project.entry((PullRequestAuthorLabel::other(), row.state)).or_insert(0) +=
                    pull_requests;
            }
        }
        for ((author, state), pull_requests) in per_project {
            counts.push(PullRequestAuthorCount {
                project_slug: project.slug.clone(),
                author,
                state,
                pull_requests,
            });
        }
    }
    assert!(counts.len() <= COUNTED_PULL_REQUEST_ROWS_MAX);
    Ok(counts)
}
