pub const PULL_REQUESTS_PER_PAGE: u8 = 100;
pub const BACKFILL_PAGES_MAX: u16 = 100;
pub const RECONCILE_PAGES_MAX: u16 = 10;
pub const RECONCILE_INTERVAL: time::Duration = time::Duration::minutes(4);
pub const RECONCILE_OVERLAP: time::Duration = time::Duration::minutes(5);
pub const SWEEP_TRANSACTIONS_MAX: u16 = 1 + database::queries::ci_projects::DECLARED_PROJECTS_MAX;

const _: () = assert!(PULL_REQUESTS_PER_PAGE > 0 && PULL_REQUESTS_PER_PAGE <= 100);
const _: () = assert!(BACKFILL_PAGES_MAX > 0);
const _: () = assert!(RECONCILE_PAGES_MAX > 0);
const _: () = assert!(RECONCILE_PAGES_MAX <= BACKFILL_PAGES_MAX);
#[expect(
    clippy::as_conversions,
    reason = "widening u16 and u8 in const assert where From is not const"
)]
const _: () = assert!(
    (BACKFILL_PAGES_MAX as usize) * (PULL_REQUESTS_PER_PAGE as usize)
        <= database::queries::pull_requests::UPSERT_RECORDS_MAX
);
const _: () = assert!(RECONCILE_INTERVAL.whole_seconds() > 0);
const _: () = assert!(RECONCILE_OVERLAP.whole_seconds() >= RECONCILE_INTERVAL.whole_seconds());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestPage {
    pub pull_requests: Vec<database::queries::pull_requests::PullRequestRecord>,
    pub has_next: bool,
    pub refreshed_installation_id: Option<database::types::PositiveBigint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PullRequestListError {
    AppNotInstalled { owner: String, repo: String },
    Unavailable(String),
}

impl std::fmt::Display for PullRequestListError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AppNotInstalled { owner, repo } => {
                write!(formatter, "GitHub App is not installed on {owner}/{repo}")
            },
            Self::Unavailable(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for PullRequestListError {}

pub type PullRequestPageFuture<'a> = std::pin::Pin<
    Box<dyn Future<Output = Result<PullRequestPage, PullRequestListError>> + Send + 'a>,
>;

pub trait PullRequestLister: Send + Sync + 'static {
    fn list_pull_requests_page<'a>(
        &'a self,
        owner: &'a database::types::GithubLogin,
        repo: &'a database::types::GithubRepoName,
        installation_id: Option<database::types::PositiveBigint>,
        page: std::num::NonZeroU16,
    ) -> PullRequestPageFuture<'a>;
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[must_use]
pub struct SyncSummary {
    pub projects_checked: u32,
    pub projects_synced: u32,
    pub projects_skipped: u32,
    pub projects_failed: u32,
    pub pages_fetched: u32,
    pub pull_requests_upserted: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SyncScope {
    DueOnly,
    AllEnabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProjectSyncMode {
    Backfill,
    Reconcile { previous_watermark: time::OffsetDateTime },
}

impl ProjectSyncMode {
    const fn max_pages(self) -> u16 {
        match self {
            Self::Backfill => BACKFILL_PAGES_MAX,
            Self::Reconcile { .. } => RECONCILE_PAGES_MAX,
        }
    }

    fn cutoff(self) -> Option<time::OffsetDateTime> {
        match self {
            Self::Backfill => None,
            Self::Reconcile { previous_watermark } => Some(previous_watermark - RECONCILE_OVERLAP),
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Backfill => "backfill",
            Self::Reconcile { .. } => "reconcile",
        }
    }
}

pub async fn sync_due_projects(
    pool: &database::Pool,
    github: &dyn PullRequestLister,
) -> Result<SyncSummary, database::Error> {
    sync_projects(pool, github, SyncScope::DueOnly).await
}

pub async fn sync_all_projects(
    pool: &database::Pool,
    github: &dyn PullRequestLister,
) -> Result<SyncSummary, database::Error> {
    sync_projects(pool, github, SyncScope::AllEnabled).await
}

async fn sync_projects(
    pool: &database::Pool,
    github: &dyn PullRequestLister,
    scope: SyncScope,
) -> Result<SyncSummary, database::Error> {
    let targets = pool
        .read(async move |connection| {
            database::queries::pull_requests::list_enabled_projects_with_sync(connection).await
        })
        .await?;
    assert!(targets.len() <= usize::from(database::queries::ci_projects::DECLARED_PROJECTS_MAX));
    let now = pool.now().get();
    let mut summary = SyncSummary::default();
    for target in targets {
        summary.projects_checked += 1;
        if scope == SyncScope::DueOnly
            && let Some(ref sync) = target.sync
            && now - sync.last_synced_at < RECONCILE_INTERVAL
        {
            summary.projects_skipped += 1;
            continue;
        }
        match sync_one_project(pool, github, &target, now).await? {
            ProjectSyncOutcome::Synced { pages_fetched, pull_requests_upserted } => {
                summary.projects_synced += 1;
                summary.pages_fetched += pages_fetched;
                summary.pull_requests_upserted += pull_requests_upserted;
            },
            ProjectSyncOutcome::Failed { pages_fetched } => {
                summary.projects_failed += 1;
                summary.pages_fetched += pages_fetched;
            },
        }
    }
    assert_eq!(
        summary.projects_checked,
        summary.projects_synced + summary.projects_skipped + summary.projects_failed
    );
    Ok(summary)
}

enum ProjectSyncOutcome {
    Synced { pages_fetched: u32, pull_requests_upserted: u32 },
    Failed { pages_fetched: u32 },
}

async fn sync_one_project(
    pool: &database::Pool,
    github: &dyn PullRequestLister,
    target: &database::queries::pull_requests::ProjectPullRequestSyncTarget,
    now: time::OffsetDateTime,
) -> Result<ProjectSyncOutcome, database::Error> {
    let mode = match target.sync {
        None => ProjectSyncMode::Backfill,
        Some(ref sync) => ProjectSyncMode::Reconcile { previous_watermark: sync.watermark_at },
    };
    let max_pages = mode.max_pages();
    let cutoff = mode.cutoff();
    let mut effective_installation_id = target.installation_id;
    let mut refreshed_installation_id = None;
    let mut records: std::collections::BTreeMap<
        database::types::PositiveBigint,
        database::queries::pull_requests::PullRequestRecord,
    > = std::collections::BTreeMap::new();
    let mut page_one_max_updated_at: Option<time::OffsetDateTime> = None;
    let mut pages_fetched: u32 = 0;
    let mut reached_end = false;
    let mut reached_cutoff = false;

    for raw_page in 1..=max_pages {
        let page =
            std::num::NonZeroU16::new(raw_page).unwrap_or_else(|| unreachable!("loop starts at 1"));
        let fetched = match github
            .list_pull_requests_page(
                &target.github_owner,
                &target.github_repo,
                effective_installation_id,
                page,
            )
            .await
        {
            Ok(fetched) => fetched,
            Err(error) => {
                tracing::warn!(
                    project = target.slug.as_str(),
                    owner = target.github_owner.as_str(),
                    repo = target.github_repo.as_str(),
                    mode = mode.as_str(),
                    page = page.get(),
                    %error,
                    "failed to sync GitHub pull requests; keeping last counts"
                );
                return Ok(ProjectSyncOutcome::Failed { pages_fetched });
            },
        };
        assert!(fetched.pull_requests.len() <= usize::from(PULL_REQUESTS_PER_PAGE));
        pages_fetched += 1;
        if let Some(fresh) = fetched.refreshed_installation_id {
            effective_installation_id = Some(fresh);
            refreshed_installation_id = Some(fresh);
        }
        for record in fetched.pull_requests {
            if page.get() == 1 {
                page_one_max_updated_at = Some(match page_one_max_updated_at {
                    Some(current) => current.max(record.github_updated_at),
                    None => record.github_updated_at,
                });
            }
            if cutoff.is_some_and(|limit| record.github_updated_at < limit) {
                reached_cutoff = true;
            }
            match records.entry(record.number) {
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(record);
                },
                std::collections::btree_map::Entry::Occupied(mut entry) => {
                    let preserves_merged = entry.get().state
                        != database::types::PullRequestState::Merged
                        || record.state == database::types::PullRequestState::Merged;
                    if preserves_merged && record.github_updated_at >= entry.get().github_updated_at
                    {
                        entry.insert(record);
                    }
                },
            }
        }
        if !fetched.has_next {
            reached_end = true;
            break;
        }
        if reached_cutoff {
            break;
        }
    }
    assert!(pages_fetched <= u32::from(max_pages));

    if !reached_end && !reached_cutoff {
        tracing::warn!(
            project = target.slug.as_str(),
            owner = target.github_owner.as_str(),
            repo = target.github_repo.as_str(),
            mode = mode.as_str(),
            pages_fetched,
            "GitHub pull request sync hit its per-project page limit"
        );
    }

    let watermark_at = match mode {
        ProjectSyncMode::Backfill => page_one_max_updated_at.unwrap_or(now),
        ProjectSyncMode::Reconcile { previous_watermark } => page_one_max_updated_at
            .map_or(previous_watermark, |fresh| fresh.max(previous_watermark)),
    };

    let deduped: Vec<database::queries::pull_requests::PullRequestRecord> =
        records.into_values().collect();
    assert!(deduped.len() <= database::queries::pull_requests::UPSERT_RECORDS_MAX);
    let upserted = u32::try_from(deduped.len())
        .unwrap_or_else(|_| unreachable!("bounded pull request batch fits in u32"));
    let project_id = target.project_id;
    let expected_installation_id = target.installation_id;
    let shared = std::sync::Arc::new(deduped);
    pool.write(async move |connection| {
        let records = std::sync::Arc::clone(&shared);
        database::queries::pull_requests::upsert_pull_requests(connection, project_id, &records)
            .await?;
        database::queries::pull_requests::record_project_pull_request_sync(
            connection,
            project_id,
            watermark_at,
        )
        .await?;
        if let Some(fresh_installation_id) = refreshed_installation_id
            && expected_installation_id != Some(fresh_installation_id)
        {
            let outcome = database::queries::ci_projects::update_project_installation_id(
                connection,
                project_id,
                expected_installation_id,
                Some(fresh_installation_id),
            )
            .await?;
            tracing::info!(
                project_id = *project_id,
                installation_id = *fresh_installation_id,
                ?outcome,
                "persisted refreshed GitHub App installation ID during pull request sync"
            );
        }
        Ok(())
    })
    .await?;

    Ok(ProjectSyncOutcome::Synced { pages_fetched, pull_requests_upserted: upserted })
}
