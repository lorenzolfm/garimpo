use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

pub const UPSERT_BATCH_MAX: usize = 250;
pub const UPSERT_RECORDS_MAX: usize = 10_000;
pub const PULL_REQUEST_TOP_AUTHORS_MAX: std::num::NonZeroU16 =
    std::num::NonZeroU16::new(8).unwrap();
pub const PULL_REQUEST_OTHER_AUTHOR: &str = "other";

const PULL_REQUEST_STATE_COUNT_MAX: u16 = 3;
const COUNTED_PULL_REQUEST_ROWS_MAX_U16: u16 =
    match crate::queries::ci_projects::DECLARED_PROJECTS_MAX
        .checked_mul(PULL_REQUEST_TOP_AUTHORS_MAX.get() + 1)
    {
        Some(author_rows_max) => match author_rows_max.checked_mul(PULL_REQUEST_STATE_COUNT_MAX) {
            Some(rows_max) => rows_max,
            None => panic!("COUNTED_PULL_REQUEST_ROWS_MAX overflows u16"),
        },
        None => panic!("COUNTED_PULL_REQUEST_ROWS_MAX overflows u16"),
    };
#[expect(
    clippy::as_conversions,
    reason = "widening u16 in const arithmetic where From is not const"
)]
pub const COUNTED_PULL_REQUEST_ROWS_MAX: usize = COUNTED_PULL_REQUEST_ROWS_MAX_U16 as usize;

const _: () = assert!(crate::queries::ci_projects::DECLARED_PROJECTS_MAX > 0);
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
#[diesel(table_name = crate::schema::projects)]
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
)]
struct SyncStateRow {
    backfilled_at: time::OffsetDateTime,
    watermark_at: time::OffsetDateTime,
    last_synced_at: time::OffsetDateTime,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::projects)]
struct EnabledProjectWithSyncRow {
    #[diesel(embed)]
    project: EnabledProjectRow,
    #[diesel(embed)]
    sync: Option<SyncStateRow>,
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
                    database_schema::sql_functions::greatest_timestamptz(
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
                database_schema::sql_functions::greatest_timestamptz(
                    crate::schema::project_pull_request_syncs::watermark_at,
                    diesel::upsert::excluded(
                        crate::schema::project_pull_request_syncs::watermark_at,
                    ),
                ),
            ),
            crate::schema::project_pull_request_syncs::last_synced_at.eq(
                database_schema::sql_functions::greatest_timestamptz(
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
    let projects_max = crate::types::PositiveInteger::try_from(i32::from(
        crate::queries::ci_projects::DECLARED_PROJECTS_MAX,
    ))
    .unwrap_or_else(|_| unreachable!("DECLARED_PROJECTS_MAX is positive"));
    let top_authors_max =
        crate::types::PositiveInteger::try_from(i32::from(PULL_REQUEST_TOP_AUTHORS_MAX.get()))
            .unwrap_or_else(|_| unreachable!("PULL_REQUEST_TOP_AUTHORS_MAX is positive"));
    let other_author = crate::types::PullRequestAuthor::try_from(PULL_REQUEST_OTHER_AUTHOR)
        .unwrap_or_else(|_| unreachable!("PULL_REQUEST_OTHER_AUTHOR is valid"));
    let rows: Vec<database_schema::sql_functions::PullRequestAuthorCountRow> =
        diesel::select(database_schema::sql_functions::count_pull_requests_by_author_batch(
            projects_max,
            top_authors_max,
            other_author,
        ))
        .load_at_most(connection, COUNTED_PULL_REQUEST_ROWS_MAX_U16)
        .await?;
    assert!(rows.len() <= COUNTED_PULL_REQUEST_ROWS_MAX);

    let mut grouped: std::collections::BTreeMap<
        (crate::types::ProjectSlug, PullRequestAuthorLabel, crate::types::PullRequestState),
        u64,
    > = std::collections::BTreeMap::new();
    for row in rows {
        let author = match row.author {
            Some(author) => {
                assert_ne!(
                    author.as_str(),
                    PULL_REQUEST_OTHER_AUTHOR,
                    "SQL batch must fold the other sentinel into NULL"
                );
                PullRequestAuthorLabel::from_author(author)
            },
            None => PullRequestAuthorLabel::other(),
        };
        let pull_requests = u64::try_from(*row.pull_requests)
            .unwrap_or_else(|_| unreachable!("{}", *row.pull_requests));
        assert!(pull_requests > 0, "positive_bigint is always positive");

        for &all_state in crate::types::PullRequestState::ALL {
            grouped.entry((row.project_slug.clone(), author.clone(), all_state)).or_insert(0);
        }
        let slot = grouped
            .get_mut(&(row.project_slug, author, row.state))
            .unwrap_or_else(|| unreachable!("all states were inserted above"));
        assert_eq!(*slot, 0, "duplicate (project_slug, author, state) batch row");
        *slot = pull_requests;
    }

    let counts: Vec<PullRequestAuthorCount> = grouped
        .into_iter()
        .map(|((project_slug, author, state), pull_requests)| PullRequestAuthorCount {
            project_slug,
            author,
            state,
            pull_requests,
        })
        .collect();
    assert!(counts.len() <= COUNTED_PULL_REQUEST_ROWS_MAX);
    assert_eq!(counts.len() % crate::types::PullRequestState::ALL.len(), 0);
    Ok(counts)
}

pub const FOLLOWED_ISSUES_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(40).unwrap();
pub const CLOSING_PULL_REQUESTS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(20).unwrap();
const FOLLOWED_FOR: time::Duration = time::Duration::days(7);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    diesel::deserialize::Queryable,
    diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::issue_pull_requests)]
pub struct IssuePullRequest {
    pub number: crate::types::PositiveInteger,
    pub state: crate::types::PullRequestState,
    pub first_seen_at: time::OffsetDateTime,
    pub changed_at: time::OffsetDateTime,
}

pub async fn list_of_issue(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    issue_number: crate::types::PositiveInteger,
) -> Result<Vec<IssuePullRequest>, crate::Error> {
    crate::schema::issue_pull_requests::table
        .filter(crate::schema::issue_pull_requests::project_id.eq(project_id))
        .filter(crate::schema::issue_pull_requests::issue_number.eq(issue_number))
        .order(crate::schema::issue_pull_requests::number.desc())
        .select(IssuePullRequest::as_select())
        .load_up_to(connection, CLOSING_PULL_REQUESTS_MAX)
        .await
}

pub async fn record_of_issue(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
    issue_number: crate::types::PositiveInteger,
    number: crate::types::PositiveInteger,
    state: crate::types::PullRequestState,
) -> Result<bool, crate::Error> {
    let now = connection.now().get();
    let upsert = diesel::insert_into(crate::schema::issue_pull_requests::table)
        .values((
            crate::schema::issue_pull_requests::project_id.eq(project_id),
            crate::schema::issue_pull_requests::issue_number.eq(issue_number),
            crate::schema::issue_pull_requests::number.eq(number),
            crate::schema::issue_pull_requests::state.eq(state),
            crate::schema::issue_pull_requests::first_seen_at.eq(now),
            crate::schema::issue_pull_requests::changed_at.eq(now),
        ))
        .on_conflict((
            crate::schema::issue_pull_requests::project_id,
            crate::schema::issue_pull_requests::issue_number,
            crate::schema::issue_pull_requests::number,
        ))
        .do_update()
        .set((
            crate::schema::issue_pull_requests::state.eq(state),
            crate::schema::issue_pull_requests::changed_at.eq(now),
        ));
    diesel::query_dsl::methods::FilterDsl::filter(
        upsert,
        crate::schema::issue_pull_requests::state.ne(state),
    )
    .execute_at_most_one(connection)
    .await
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::projects)]
struct FollowedProject {
    id: crate::types::ProjectId,
    github_owner: crate::types::GithubLogin,
    github_repo: crate::types::GithubRepoName,
    installation_id: Option<crate::types::PositiveBigint>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::insights)]
struct InsightIssue {
    project_id: crate::types::ProjectId,
    github_issue_number: Option<crate::types::PositiveInteger>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::sentinel_findings)]
struct FindingIssue {
    issue_repo: Option<crate::types::sentinel::SentinelRepo>,
    issue_number: Option<crate::types::PositiveBigint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowedIssue {
    pub project_id: crate::types::ProjectId,
    pub github_owner: crate::types::GithubLogin,
    pub github_repo: crate::types::GithubRepoName,
    pub installation_id: Option<crate::types::PositiveBigint>,
    pub number: crate::types::PositiveInteger,
}

pub async fn issues_to_follow(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<FollowedIssue>, crate::Error> {
    let recent = connection.now().get() - FOLLOWED_FOR;
    let of_insights: Vec<InsightIssue> = crate::schema::insights::table
        .filter(crate::schema::insights::github_issue_number.is_not_null())
        .filter(crate::schema::insights::state.eq_any([
            crate::types::insights::InsightState::Open,
            crate::types::insights::InsightState::Tracking,
        ]))
        .order(crate::schema::insights::updated_at.desc())
        .select(InsightIssue::as_select())
        .load_up_to(connection, FOLLOWED_ISSUES_MAX)
        .await?;
    let of_findings: Vec<FindingIssue> = crate::schema::sentinel_findings::table
        .filter(crate::schema::sentinel_findings::issue_number.is_not_null())
        .filter(crate::schema::sentinel_findings::issue_updated_at.ge(recent))
        .order(crate::schema::sentinel_findings::issue_updated_at.desc())
        .select(FindingIssue::as_select())
        .load_up_to(connection, FOLLOWED_ISSUES_MAX)
        .await?;
    if of_insights.is_empty() && of_findings.is_empty() {
        return Ok(Vec::new());
    }
    let projects: Vec<FollowedProject> = crate::schema::projects::table
        .order(crate::schema::projects::id.asc())
        .select(FollowedProject::as_select())
        .load_up_to(connection, crate::queries::inbox::PROJECTS_MAX)
        .await?;
    let mut wanted = std::collections::BTreeSet::new();
    for InsightIssue { project_id, github_issue_number } in of_insights {
        wanted.extend(github_issue_number.map(|number| (project_id, number)));
    }
    for FindingIssue { issue_repo, issue_number } in of_findings {
        let number = issue_number
            .and_then(|number| i32::try_from(*number).ok())
            .and_then(|number| crate::types::PositiveInteger::try_from(number).ok());
        let project = issue_repo.as_ref().and_then(|repo| repo.as_str().split_once('/')).and_then(
            |(owner, name)| {
                projects.iter().find(|project| {
                    project.github_owner.as_str().eq_ignore_ascii_case(owner)
                        && project.github_repo.as_str().eq_ignore_ascii_case(name)
                })
            },
        );
        wanted.extend(project.zip(number).map(|(project, number)| (project.id, number)));
    }
    Ok(wanted
        .into_iter()
        .filter_map(|(project_id, number)| {
            let project = projects.iter().find(|project| project.id == project_id)?;
            Some(FollowedIssue {
                project_id,
                github_owner: project.github_owner.clone(),
                github_repo: project.github_repo.clone(),
                installation_id: project.installation_id,
                number,
            })
        })
        .collect())
}
