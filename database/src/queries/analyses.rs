use crate::Run as _;
use diesel::PgExpressionMethods as _;
use diesel::expression::IntoSql as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::query_dsl::QueryDsl as _;

pub const LISTED_MAX: u16 = 50;
pub const PROPOSALS_PER_ANALYSIS_MAX: u16 = 8;
pub const INSIGHTS_PER_ANALYSIS_MAX: u16 = 8;
pub const EVIDENCE_PER_INSIGHT_MAX: u16 = 8;
pub const SUGGESTIONS_PER_ANALYSIS_MAX: u16 = 5;
pub const REJECTIONS_PER_ANALYSIS_MAX: u16 = PROPOSALS_PER_ANALYSIS_MAX + INSIGHTS_PER_ANALYSIS_MAX;
pub const CONTEXT_FILES_PER_ANALYSIS_MAX: u16 =
    crate::queries::loops::CONTEXT_ITEMS_PER_PROJECT_MAX;

const _: () = assert!(SUGGESTIONS_PER_ANALYSIS_MAX <= REJECTIONS_PER_ANALYSIS_MAX);
const _: () = assert!(LISTED_MAX.checked_mul(CONTEXT_FILES_PER_ANALYSIS_MAX).is_some());

pub const TITLES_COMPARED_MAX: u16 = 500;
pub const OPTED_IN_MAX: u16 = 200;
pub const DUE_FINDINGS_PER_PROJECT_MAX: u16 = 50;
pub const ENQUEUE_BATCH_MAX: u16 = OPTED_IN_MAX;

const _: () = assert!(LISTED_MAX.checked_mul(REJECTIONS_PER_ANALYSIS_MAX).is_some());
const _: () = assert!(OPTED_IN_MAX.checked_mul(DUE_FINDINGS_PER_PROJECT_MAX).is_some());

const fn nonzero(value: u16) -> std::num::NonZeroU16 {
    match std::num::NonZeroU16::new(value) {
        Some(value) => value,
        None => unreachable!(),
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::analyses)]
pub struct Analysis {
    pub id: crate::types::AnalysisId,
    pub public_id: crate::types::Uuidv7,
    pub project_id: crate::types::ProjectId,
    pub kind: crate::types::analyses::AnalysisKind,
    pub trigger: crate::types::analyses::AnalysisTrigger,
    pub finding_fingerprint: Option<crate::types::sentinel::SentinelFingerprint>,
    pub state: crate::types::analyses::AnalysisState,
    pub attempts: crate::types::NonNegativeSmallint,
    pub analyst_id: Option<crate::types::AnalystId>,
    pub lease_expires_at: Option<time::OffsetDateTime>,
    pub deadline_at: Option<time::OffsetDateTime>,
    pub harness: Option<crate::types::analyses::AnalysisHarness>,
    pub model: Option<crate::types::analyses::AnalysisModel>,
    pub input_tokens: crate::types::NonNegativeBigint,
    pub output_tokens: crate::types::NonNegativeBigint,
    pub last_failure: Option<crate::types::analyses::AnalysisFailure>,
    pub summary: Option<crate::types::analyses::AnalystProse>,
    pub requested_at: time::OffsetDateTime,
    pub finished_at: Option<time::OffsetDateTime>,
    pub loop_id: Option<crate::types::LoopId>,
    pub cost_microusd: Option<crate::types::NonNegativeBigint>,
    pub page_url: Option<crate::types::loops::ContextUrl>,
    pub revises_version_id: Option<crate::types::DesignVersionId>,
    #[diesel(column_name = tour_json)]
    pub tour: crate::types::loops::Tour,
    pub fix_title: Option<crate::types::insights::InsightTitle>,
    pub fix_brief: Option<crate::types::analyses::AnalystProse>,
    pub solutions_json: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fix {
    pub title: crate::types::insights::InsightTitle,
    pub brief: crate::types::analyses::AnalystProse,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAnalysis {
    pub project_id: crate::types::ProjectId,
    pub ask: Ask,
    pub trigger: crate::types::analyses::AnalysisTrigger,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    Observe,
    Review,
    Explain(crate::types::sentinel::SentinelFingerprint),
    Suggest { loop_id: crate::types::LoopId, tour: crate::types::loops::Tour },
    Design { loop_id: crate::types::LoopId, page: crate::types::loops::ContextUrl },
    Revise { loop_id: crate::types::LoopId, version_id: crate::types::DesignVersionId },
}

impl Ask {
    #[must_use]
    pub const fn kind(&self) -> crate::types::analyses::AnalysisKind {
        match self {
            Self::Observe => crate::types::analyses::AnalysisKind::Observe,
            Self::Review | Self::Explain(_) => crate::types::analyses::AnalysisKind::Investigate,
            Self::Suggest { .. } | Self::Design { .. } => {
                crate::types::analyses::AnalysisKind::Suggest
            },
            Self::Revise { .. } => crate::types::analyses::AnalysisKind::Revise,
        }
    }

    #[must_use]
    pub const fn finding(&self) -> Option<&crate::types::sentinel::SentinelFingerprint> {
        match self {
            Self::Explain(fingerprint) => Some(fingerprint),
            Self::Observe
            | Self::Review
            | Self::Suggest { .. }
            | Self::Design { .. }
            | Self::Revise { .. } => None,
        }
    }

    #[must_use]
    pub const fn loop_id(&self) -> Option<crate::types::LoopId> {
        match self {
            Self::Observe | Self::Review | Self::Explain(_) => None,
            Self::Suggest { loop_id, .. }
            | Self::Design { loop_id, .. }
            | Self::Revise { loop_id, .. } => Some(*loop_id),
        }
    }

    #[must_use]
    pub const fn page(&self) -> Option<&crate::types::loops::ContextUrl> {
        match self {
            Self::Design { page, .. } => Some(page),
            Self::Observe
            | Self::Review
            | Self::Explain(_)
            | Self::Suggest { .. }
            | Self::Revise { .. } => None,
        }
    }

    #[must_use]
    pub fn tour(&self) -> crate::types::loops::Tour {
        match self {
            Self::Suggest { tour, .. } => tour.clone(),
            Self::Observe
            | Self::Review
            | Self::Explain(_)
            | Self::Design { .. }
            | Self::Revise { .. } => crate::types::loops::Tour::default(),
        }
    }

    #[must_use]
    pub const fn revises(&self) -> Option<crate::types::DesignVersionId> {
        match self {
            Self::Revise { version_id, .. } => Some(*version_id),
            Self::Observe
            | Self::Review
            | Self::Explain(_)
            | Self::Suggest { .. }
            | Self::Design { .. } => None,
        }
    }
}

impl Analysis {
    #[must_use]
    pub fn ask(&self) -> Ask {
        if let Some(loop_id) = self.loop_id {
            return match (self.kind, &self.page_url, self.revises_version_id) {
                (crate::types::analyses::AnalysisKind::Suggest, None, None) => {
                    Ask::Suggest { loop_id, tour: self.tour.clone() }
                },
                (crate::types::analyses::AnalysisKind::Suggest, Some(page), None) => {
                    Ask::Design { loop_id, page: page.clone() }
                },
                (crate::types::analyses::AnalysisKind::Revise, None, Some(version_id)) => {
                    Ask::Revise { loop_id, version_id }
                },
                _ => unreachable!("analyses_revision_by_kind and analyses_page_by_kind"),
            };
        }
        match (self.kind, &self.finding_fingerprint) {
            (crate::types::analyses::AnalysisKind::Observe, None) => Ask::Observe,
            (crate::types::analyses::AnalysisKind::Investigate, None) => Ask::Review,
            (crate::types::analyses::AnalysisKind::Investigate, Some(fingerprint)) => {
                Ask::Explain(fingerprint.clone())
            },
            (crate::types::analyses::AnalysisKind::Observe, Some(_)) => {
                unreachable!("analyses_kind_by_trigger keeps a finding to an investigation")
            },
            (
                crate::types::analyses::AnalysisKind::Suggest
                | crate::types::analyses::AnalysisKind::Revise,
                _,
            ) => unreachable!("analyses_loop_by_kind gives a suggesting analysis its loop"),
        }
    }
}

pub async fn opted_in_at(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Option<time::OffsetDateTime>, crate::Error> {
    crate::schema::project_analysis_opt_ins::table
        .filter(crate::schema::project_analysis_opt_ins::project_id.eq(project_id))
        .select(crate::schema::project_analysis_opt_ins::enabled_at)
        .load_at_most_one(connection)
        .await
}

pub async fn opt_in(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<(), crate::Error> {
    if opted_in_at(connection, project_id).await?.is_some() {
        return Ok(());
    }
    let now = connection.now();
    diesel::insert_into(crate::schema::project_analysis_opt_ins::table)
        .values((
            crate::schema::project_analysis_opt_ins::project_id.eq(project_id),
            crate::schema::project_analysis_opt_ins::enabled_at.eq(now),
        ))
        .execute_one(connection)
        .await
        .map_err(|error| crate::queries::retried_on(error, &["project_analysis_opt_ins_pkey"]))
}

pub async fn opt_out(
    connection: &mut crate::WriteConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<usize, crate::Error> {
    diesel::delete(
        crate::schema::project_analysis_opt_ins::table
            .filter(crate::schema::project_analysis_opt_ins::project_id.eq(project_id)),
    )
    .execute_at_most_one(connection)
    .await?;
    let open: Vec<Analysis> = crate::schema::analyses::table
        .filter(crate::schema::analyses::project_id.eq(project_id))
        .filter(crate::schema::analyses::loop_id.is_null())
        .filter(crate::schema::analyses::state.eq_any(crate::types::analyses::AnalysisState::OPEN))
        .order(crate::schema::analyses::id.asc())
        .select(Analysis::as_select())
        .for_update()
        .load_up_to(connection, const { nonzero(u16::MAX) })
        .await?;
    cancel(connection, &open).await?;
    Ok(open.len())
}

pub async fn cancel_for_loop(
    connection: &mut crate::WriteConnection<'_>,
    loop_id: crate::types::LoopId,
) -> Result<usize, crate::Error> {
    let open: Vec<Analysis> = crate::schema::analyses::table
        .filter(crate::schema::analyses::loop_id.eq(Some(loop_id)))
        .filter(crate::schema::analyses::state.eq_any(crate::types::analyses::AnalysisState::OPEN))
        .order(crate::schema::analyses::id.asc())
        .select(Analysis::as_select())
        .for_update()
        .load_up_to(connection, const { nonzero(u16::MAX) })
        .await?;
    cancel(connection, &open).await?;
    Ok(open.len())
}

pub async fn cancel_revisions(
    connection: &mut crate::WriteConnection<'_>,
    suggestion_id: crate::types::SuggestionId,
) -> Result<(), crate::Error> {
    let versions = crate::schema::design_versions::table
        .filter(crate::schema::design_versions::suggestion_id.eq(suggestion_id))
        .select(crate::schema::design_versions::id.nullable());
    let open: Vec<Analysis> = crate::schema::analyses::table
        .filter(crate::schema::analyses::revises_version_id.eq_any(versions))
        .filter(crate::schema::analyses::state.eq_any(crate::types::analyses::AnalysisState::OPEN))
        .order(crate::schema::analyses::id.asc())
        .select(Analysis::as_select())
        .for_update()
        .load_up_to(connection, const { nonzero(u16::MAX) })
        .await?;
    cancel(connection, &open).await
}

pub async fn latest_revision_of(
    connection: &mut crate::ReadConnection<'_>,
    version_ids: &[crate::types::DesignVersionId],
) -> Result<Option<Analysis>, crate::Error> {
    let asked: Vec<Option<crate::types::DesignVersionId>> =
        version_ids.iter().copied().map(Some).collect();
    let found: Vec<Analysis> = crate::schema::analyses::table
        .filter(crate::schema::analyses::revises_version_id.eq_any(asked))
        .order(crate::schema::analyses::id.desc())
        .select(Analysis::as_select())
        .load_up_to(connection, const { nonzero(1) })
        .await?;
    Ok(found.into_iter().next())
}

async fn cancel(
    connection: &mut crate::WriteConnection<'_>,
    open: &[Analysis],
) -> Result<(), crate::Error> {
    let now = connection.now().get();
    for analysis in open {
        crate::queries::mcp_tokens::revoke_for_analysis(connection, analysis.id).await?;
        diesel::update(
            crate::schema::analyses::table.filter(crate::schema::analyses::id.eq(analysis.id)),
        )
        .set((
            crate::schema::analyses::state.eq(crate::types::analyses::AnalysisState::Cancelled),
            crate::schema::analyses::lease_expires_at.eq(None::<time::OffsetDateTime>),
            crate::schema::analyses::deadline_at.eq(None::<time::OffsetDateTime>),
            crate::schema::analyses::finished_at.eq(Some(now)),
        ))
        .execute_one(connection)
        .await?;
    }
    Ok(())
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
pub struct OptedIn {
    #[diesel(select_expression = crate::schema::projects::id)]
    pub project_id: crate::types::ProjectId,
    #[diesel(select_expression = crate::schema::projects::slug)]
    pub slug: crate::types::ProjectSlug,
    #[diesel(select_expression = crate::schema::project_analysis_opt_ins::enabled_at)]
    pub enabled_at: time::OffsetDateTime,
}

pub async fn list_opted_in(
    connection: &mut crate::ReadConnection<'_>,
) -> Result<Vec<OptedIn>, crate::Error> {
    crate::schema::project_analysis_opt_ins::table
        .inner_join(crate::schema::projects::table)
        .inner_join(crate::schema::project_observability::table)
        .filter(crate::schema::project_observability::enabled.eq(true))
        .filter(crate::schema::projects::enabled.eq(true))
        .order(crate::schema::projects::id.asc())
        .select(OptedIn::as_select())
        .load_up_to(connection, const { nonzero(OPTED_IN_MAX) })
        .await
}

fn counted(count: i64) -> u32 {
    u32::try_from(count).unwrap_or_else(|_| unreachable!("a count of {count} analyses"))
}

pub async fn count_requested_since(
    connection: &mut crate::ReadConnection<'_>,
    since: time::OffsetDateTime,
) -> Result<u32, crate::Error> {
    let count: i64 = crate::schema::analyses::table
        .filter(crate::schema::analyses::requested_at.ge(since))
        .count()
        .load_one(connection)
        .await?;
    Ok(counted(count))
}

pub async fn count_requested_for_project_since(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    since: time::OffsetDateTime,
) -> Result<u32, crate::Error> {
    let count: i64 = crate::schema::analyses::table
        .filter(crate::schema::analyses::project_id.eq(project_id))
        .filter(crate::schema::analyses::kind.ne(crate::types::analyses::AnalysisKind::Revise))
        .filter(crate::schema::analyses::requested_at.ge(since))
        .count()
        .load_one(connection)
        .await?;
    Ok(counted(count))
}

pub async fn count_requested_for_finding_since(
    connection: &mut crate::ReadConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
    since: time::OffsetDateTime,
) -> Result<u32, crate::Error> {
    let count: i64 = crate::schema::analyses::table
        .filter(crate::schema::analyses::finding_fingerprint.eq(Some(fingerprint)))
        .filter(crate::schema::analyses::requested_at.ge(since))
        .count()
        .load_one(connection)
        .await?;
    Ok(counted(count))
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::analyses)]
struct ProjectCountRow {
    project_id: crate::types::ProjectId,
    #[diesel(select_expression = diesel::dsl::count_star())]
    #[diesel(select_expression_type = diesel::dsl::count_star)]
    count: i64,
}

pub async fn count_requested_for_projects_since(
    connection: &mut crate::ReadConnection<'_>,
    project_ids: &[crate::types::ProjectId],
    since: time::OffsetDateTime,
) -> Result<std::collections::BTreeMap<crate::types::ProjectId, u32>, crate::Error> {
    assert!(project_ids.len() <= usize::from(OPTED_IN_MAX));
    if project_ids.is_empty() {
        return Ok(std::collections::BTreeMap::new());
    }
    let count = u16::try_from(project_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by OPTED_IN_MAX"));
    let rows: Vec<ProjectCountRow> = crate::schema::analyses::table
        .filter(crate::schema::analyses::project_id.eq_any(project_ids))
        .filter(crate::schema::analyses::kind.ne(crate::types::analyses::AnalysisKind::Revise))
        .filter(crate::schema::analyses::requested_at.ge(since))
        .group_by(crate::schema::analyses::project_id)
        .select(ProjectCountRow::as_select())
        .load_at_most(connection, count)
        .await?;
    let mut by_project = std::collections::BTreeMap::new();
    for row in rows {
        assert!(row.count >= 1, "GROUP BY count(*) is positive: {}", row.count);
        assert!(
            by_project.insert(row.project_id, counted(row.count)).is_none(),
            "grouped by project_id"
        );
    }
    assert!(by_project.len() <= project_ids.len());
    Ok(by_project)
}

pub async fn projects_with_daily_since(
    connection: &mut crate::ReadConnection<'_>,
    project_ids: &[crate::types::ProjectId],
    since: time::OffsetDateTime,
) -> Result<std::collections::BTreeSet<crate::types::ProjectId>, crate::Error> {
    assert!(project_ids.len() <= usize::from(OPTED_IN_MAX));
    if project_ids.is_empty() {
        return Ok(std::collections::BTreeSet::new());
    }
    let count = u16::try_from(project_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by OPTED_IN_MAX"));
    let rows: Vec<crate::types::ProjectId> = crate::schema::analyses::table
        .filter(crate::schema::analyses::project_id.eq_any(project_ids))
        .filter(crate::schema::analyses::trigger.eq(crate::types::analyses::AnalysisTrigger::Daily))
        .filter(crate::schema::analyses::requested_at.ge(since))
        .select(crate::schema::analyses::project_id)
        .distinct()
        .load_at_most(connection, count)
        .await?;
    let mut seen = std::collections::BTreeSet::new();
    for project_id in rows {
        assert!(seen.insert(project_id), "distinct project_id");
    }
    assert!(seen.len() <= project_ids.len());
    Ok(seen)
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::sentinel_findings)]
pub struct RecentFinding {
    pub fingerprint: crate::types::sentinel::SentinelFingerprint,
    pub first_seen: time::OffsetDateTime,
    pub severity: crate::types::sentinel::SentinelSeverity,
}

#[must_use]
pub fn is_evidence_of(evidence: &serde_json::Value, slug: &crate::types::ProjectSlug) -> bool {
    evidence.get("project_slug").and_then(serde_json::Value::as_str) == Some(slug.as_str())
}

pub async fn list_findings_never_analyzed_for_projects(
    connection: &mut crate::ReadConnection<'_>,
    projects: &[OptedIn],
    finding_is_new_since: time::OffsetDateTime,
    per_project_limit: std::num::NonZeroU16,
) -> Result<Vec<(crate::types::ProjectId, RecentFinding)>, crate::Error> {
    assert!(projects.len() <= usize::from(OPTED_IN_MAX));
    assert!(per_project_limit.get() <= DUE_FINDINGS_PER_PROJECT_MAX);
    if projects.is_empty() {
        return Ok(Vec::new());
    }
    let mut seen_ids = std::collections::BTreeSet::new();
    let mut seen_slugs = std::collections::BTreeSet::new();
    let mut project_ids = Vec::with_capacity(projects.len());
    let mut project_slugs = Vec::with_capacity(projects.len());
    let mut cutoffs = Vec::with_capacity(projects.len());
    for project in projects {
        assert!(seen_ids.insert(project.project_id), "opted-in project ids are unique");
        assert!(seen_slugs.insert(project.slug.as_str()), "opted-in project slugs are unique");
        project_ids.push(project.project_id);
        project_slugs.push(&project.slug);
        cutoffs.push(project.enabled_at.max(finding_is_new_since));
    }
    let limit = crate::types::PositiveInteger::try_from(i32::from(per_project_limit.get()))
        .unwrap_or_else(|_| unreachable!("NonZeroU16 is positive"));
    let rows_max = u16::try_from(projects.len())
        .ok()
        .and_then(|count| count.checked_mul(per_project_limit.get()))
        .unwrap_or_else(|| unreachable!("bounded by OPTED_IN_MAX * DUE_FINDINGS_PER_PROJECT_MAX"));
    let rows: Vec<database_schema::sql_functions::DueProjectFindingRow> =
        diesel::select(database_schema::sql_functions::list_findings_never_analyzed_for_projects(
            &project_ids,
            &project_slugs,
            &cutoffs,
            limit,
        ))
        .load_at_most(connection, rows_max)
        .await?;
    let mut seen_fingerprints = std::collections::BTreeSet::new();
    let mut per_project_counts: std::collections::BTreeMap<crate::types::ProjectId, u16> =
        std::collections::BTreeMap::new();
    let mut due = Vec::with_capacity(rows.len());
    for row in rows {
        assert!(seen_ids.contains(&row.project_id), "returned project_id was requested");
        assert!(
            seen_fingerprints.insert(row.fingerprint.clone()),
            "sentinel_findings.fingerprint is unique"
        );
        let count = per_project_counts.entry(row.project_id).or_insert(0);
        *count += 1;
        assert!(*count <= per_project_limit.get(), "LATERAL LIMIT caps per-project findings");
        due.push((
            row.project_id,
            RecentFinding {
                fingerprint: row.fingerprint,
                first_seen: row.first_seen,
                severity: row.severity,
            },
        ));
    }
    assert!(due.len() <= usize::from(rows_max));
    Ok(due)
}

pub async fn open_reviews_for_projects(
    connection: &mut crate::ReadConnection<'_>,
    project_ids: &[crate::types::ProjectId],
) -> Result<std::collections::BTreeSet<crate::types::ProjectId>, crate::Error> {
    assert!(project_ids.len() <= usize::from(OPTED_IN_MAX));
    if project_ids.is_empty() {
        return Ok(std::collections::BTreeSet::new());
    }
    let count = u16::try_from(project_ids.len())
        .unwrap_or_else(|_| unreachable!("bounded by OPTED_IN_MAX"));
    let rows: Vec<crate::types::ProjectId> = crate::schema::analyses::table
        .filter(crate::schema::analyses::project_id.eq_any(project_ids))
        .filter(crate::schema::analyses::kind.eq(crate::types::analyses::AnalysisKind::Investigate))
        .filter(crate::schema::analyses::finding_fingerprint.is_null())
        .filter(crate::schema::analyses::loop_id.is_null())
        .filter(crate::schema::analyses::revises_version_id.is_null())
        .filter(crate::schema::analyses::state.eq_any(crate::types::analyses::AnalysisState::OPEN))
        .select(crate::schema::analyses::project_id)
        .load_at_most(connection, count)
        .await?;
    let mut open = std::collections::BTreeSet::new();
    for project_id in rows {
        assert!(open.insert(project_id), "analyses_one_open allows at most one open review");
    }
    assert!(open.len() <= project_ids.len());
    Ok(open)
}

pub async fn latest_explanation_of(
    connection: &mut crate::ReadConnection<'_>,
    fingerprint: &crate::types::sentinel::SentinelFingerprint,
) -> Result<Option<Analysis>, crate::Error> {
    let latest = crate::schema::analyses::table
        .filter(crate::schema::analyses::finding_fingerprint.eq(fingerprint))
        .filter(crate::schema::analyses::state.eq(crate::types::analyses::AnalysisState::Completed))
        .order((crate::schema::analyses::finished_at.desc(), crate::schema::analyses::id.desc()))
        .select(Analysis::as_select())
        .load_up_to(connection, std::num::NonZeroU16::MIN)
        .await?;
    Ok(latest.into_iter().next())
}

pub async fn latest_explanations_of(
    connection: &mut crate::ReadConnection<'_>,
    fingerprints: &[crate::types::sentinel::SentinelFingerprint],
) -> Result<Vec<Analysis>, crate::Error> {
    let max_batch = crate::queries::sentinel::BATCH_ITEMS_MAX;
    assert!(
        fingerprints.len() <= max_batch,
        "latest_explanations_of batch size {} exceeds {max_batch}",
        fingerprints.len()
    );
    if fingerprints.is_empty() {
        return Ok(Vec::new());
    }
    let unique: Vec<_> = fingerprints
        .iter()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let chunk_size = usize::from(crate::queries::sentinel::LIST_LIMIT_MAX);
    let mut rows = Vec::with_capacity(unique.len());
    for chunk in unique.chunks(chunk_size) {
        assert_ne!(chunk.len(), 0);
        assert!(chunk.len() <= chunk_size);
        let asked: Vec<Option<crate::types::sentinel::SentinelFingerprint>> =
            chunk.iter().cloned().map(Some).collect();
        let rows_max = u16::try_from(chunk.len())
            .unwrap_or_else(|_| unreachable!("chunk length is at most LIST_LIMIT_MAX"));
        let latest = crate::schema::analyses::table
            .filter(crate::schema::analyses::finding_fingerprint.eq_any(asked))
            .filter(
                crate::schema::analyses::state.eq(crate::types::analyses::AnalysisState::Completed),
            )
            .distinct_on(crate::schema::analyses::finding_fingerprint)
            .order((
                crate::schema::analyses::finding_fingerprint.asc(),
                crate::schema::analyses::finished_at.desc(),
                crate::schema::analyses::id.desc(),
            ))
            .select(Analysis::as_select())
            .load_at_most(connection, rows_max)
            .await?;
        for row in &latest {
            assert_eq!(row.state, crate::types::analyses::AnalysisState::Completed);
            assert!(row.finding_fingerprint.is_some());
        }
        rows.extend(latest);
    }
    assert!(rows.len() <= unique.len());
    Ok(rows)
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnqueueOutcome {
    Enqueued(Box<Analysis>),
    AlreadyOpen(Box<Analysis>),
}

async fn insert_queued(
    connection: &mut crate::WriteConnection<'_>,
    new: &NewAnalysis,
) -> Result<Analysis, crate::Error> {
    let now = connection.now();
    let unused = crate::types::NonNegativeBigint::try_from(0)
        .unwrap_or_else(|_| unreachable!("zero isn't negative"));
    let attempts = crate::types::NonNegativeSmallint::try_from(0)
        .unwrap_or_else(|_| unreachable!("zero isn't negative"));
    diesel::insert_into(crate::schema::analyses::table)
        .values((
            crate::schema::analyses::public_id.eq(crate::types::Uuidv7::new(now)),
            crate::schema::analyses::project_id.eq(new.project_id),
            crate::schema::analyses::kind.eq(new.ask.kind()),
            crate::schema::analyses::trigger.eq(new.trigger),
            crate::schema::analyses::finding_fingerprint.eq(new.ask.finding()),
            crate::schema::analyses::loop_id.eq(new.ask.loop_id()),
            crate::schema::analyses::page_url.eq(new.ask.page()),
            crate::schema::analyses::tour_json.eq(new.ask.tour()),
            crate::schema::analyses::revises_version_id.eq(new.ask.revises()),
            crate::schema::analyses::state.eq(crate::types::analyses::AnalysisState::Queued),
            crate::schema::analyses::attempts.eq(attempts),
            crate::schema::analyses::input_tokens.eq(unused),
            crate::schema::analyses::output_tokens.eq(unused),
            crate::schema::analyses::requested_at.eq(now),
        ))
        .returning(Analysis::as_returning())
        .get_one(connection)
        .await
        .map_err(|error| crate::queries::retried_on(error, &["analyses_one_open"]))
}

pub async fn insert_queued_batch(
    connection: &mut crate::WriteConnection<'_>,
    batch: &[NewAnalysis],
) -> Result<(), crate::Error> {
    assert!(batch.len() <= usize::from(ENQUEUE_BATCH_MAX));
    if batch.is_empty() {
        return Ok(());
    }
    let now = connection.now();
    let unused = crate::types::NonNegativeBigint::try_from(0)
        .unwrap_or_else(|_| unreachable!("zero isn't negative"));
    let attempts = crate::types::NonNegativeSmallint::try_from(0)
        .unwrap_or_else(|_| unreachable!("zero isn't negative"));
    let mut keys = std::collections::BTreeSet::new();
    let mut rows = Vec::with_capacity(batch.len());
    for new in batch {
        let key = (
            new.project_id,
            new.ask.kind(),
            new.ask.finding(),
            new.ask.loop_id(),
            new.ask.revises(),
        );
        assert!(keys.insert(key), "batch contains duplicate open-analysis key");
        rows.push((
            crate::schema::analyses::public_id.eq(crate::types::Uuidv7::new(now)),
            crate::schema::analyses::project_id.eq(new.project_id),
            crate::schema::analyses::kind.eq(new.ask.kind()),
            crate::schema::analyses::trigger.eq(new.trigger),
            crate::schema::analyses::finding_fingerprint.eq(new.ask.finding()),
            crate::schema::analyses::loop_id.eq(new.ask.loop_id()),
            crate::schema::analyses::page_url.eq(new.ask.page()),
            crate::schema::analyses::tour_json.eq(new.ask.tour()),
            crate::schema::analyses::revises_version_id.eq(new.ask.revises()),
            crate::schema::analyses::state.eq(crate::types::analyses::AnalysisState::Queued),
            crate::schema::analyses::attempts.eq(attempts),
            crate::schema::analyses::input_tokens.eq(unused),
            crate::schema::analyses::output_tokens.eq(unused),
            crate::schema::analyses::requested_at.eq(now),
        ));
    }
    assert_eq!(rows.len(), batch.len());
    diesel::insert_into(crate::schema::analyses::table)
        .values(rows)
        .execute_exact(connection, batch.len())
        .await
        .map_err(|error| crate::queries::retried_on(error, &["analyses_one_open"]))
}

pub async fn enqueue(
    connection: &mut crate::WriteConnection<'_>,
    new: &NewAnalysis,
) -> Result<EnqueueOutcome, crate::Error> {
    let open: Option<Analysis> = crate::schema::analyses::table
        .filter(crate::schema::analyses::project_id.eq(new.project_id))
        .filter(crate::schema::analyses::kind.eq(new.ask.kind()))
        .filter(
            crate::schema::analyses::finding_fingerprint.is_not_distinct_from(new.ask.finding()),
        )
        .filter(crate::schema::analyses::loop_id.is_not_distinct_from(new.ask.loop_id()))
        .filter(crate::schema::analyses::revises_version_id.is_not_distinct_from(new.ask.revises()))
        .filter(crate::schema::analyses::state.eq_any(crate::types::analyses::AnalysisState::OPEN))
        .select(Analysis::as_select())
        .load_at_most_one(connection)
        .await?;
    if let Some(open) = open {
        return Ok(EnqueueOutcome::AlreadyOpen(Box::new(open)));
    }
    let row = insert_queued(connection, new).await?;
    Ok(EnqueueOutcome::Enqueued(Box::new(row)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renders {
    Nothing,
    Pages,
    Tours,
}

pub async fn next_queued(
    connection: &mut crate::WriteConnection<'_>,
    renders: Renders,
) -> Result<Option<Analysis>, crate::Error> {
    let allowed = crate::schema::project_analysis_opt_ins::table
        .inner_join(crate::schema::projects::table)
        .inner_join(crate::schema::project_observability::table)
        .filter(crate::schema::project_observability::enabled.eq(true))
        .filter(crate::schema::projects::enabled.eq(true))
        .select(crate::schema::project_analysis_opt_ins::project_id);
    let looping = crate::schema::loops::table
        .inner_join(crate::schema::projects::table)
        .filter(crate::schema::loops::paused_at.is_null())
        .filter(crate::schema::projects::enabled.eq(true))
        .select(crate::schema::loops::id.nullable());
    let renders_pages = (renders != Renders::Nothing).into_sql::<diesel::sql_types::Bool>();
    let tours_pages = (renders == Renders::Tours).into_sql::<diesel::sql_types::Bool>();
    let found: Vec<Analysis> = crate::schema::analyses::table
        .filter(crate::schema::analyses::state.eq(crate::types::analyses::AnalysisState::Queued))
        .filter(
            crate::schema::analyses::page_url
                .is_null()
                .and(crate::schema::analyses::revises_version_id.is_null())
                .or(renders_pages),
        )
        .filter(
            crate::schema::analyses::tour_json
                .eq(crate::types::loops::Tour::default())
                .or(tours_pages),
        )
        .filter(
            crate::schema::analyses::loop_id
                .is_null()
                .and(crate::schema::analyses::project_id.eq_any(allowed))
                .or(crate::schema::analyses::loop_id
                    .is_not_null()
                    .and(crate::schema::analyses::loop_id.eq_any(looping))),
        )
        .order(crate::schema::analyses::id.asc())
        .select(Analysis::as_select())
        .for_update()
        .skip_locked()
        .load_up_to(connection, const { nonzero(1) })
        .await?;
    Ok(found.into_iter().next())
}

pub async fn lease(
    connection: &mut crate::WriteConnection<'_>,
    queued: &Analysis,
    analyst_id: crate::types::AnalystId,
    lease_expires_at: time::OffsetDateTime,
    deadline_at: time::OffsetDateTime,
) -> Result<Analysis, crate::Error> {
    assert_eq!(queued.state, crate::types::analyses::AnalysisState::Queued);
    assert!(lease_expires_at <= deadline_at);
    let attempts = crate::types::NonNegativeSmallint::try_from(*queued.attempts + 1)
        .unwrap_or_else(|_| unreachable!("analyses_attempts_bounded"));
    diesel::update(crate::schema::analyses::table.filter(crate::schema::analyses::id.eq(queued.id)))
        .set((
            crate::schema::analyses::state.eq(crate::types::analyses::AnalysisState::Leased),
            crate::schema::analyses::attempts.eq(attempts),
            crate::schema::analyses::analyst_id.eq(Some(analyst_id)),
            crate::schema::analyses::lease_expires_at.eq(Some(lease_expires_at)),
            crate::schema::analyses::deadline_at.eq(Some(deadline_at)),
        ))
        .returning(Analysis::as_returning())
        .get_one(connection)
        .await
        .map_err(|error| crate::queries::retried_on(error, &["analyses_one_held_by_analyst"]))
}

pub async fn held_by(
    connection: &mut crate::WriteConnection<'_>,
    analyst_id: crate::types::AnalystId,
) -> Result<Option<Analysis>, crate::Error> {
    crate::schema::analyses::table
        .filter(crate::schema::analyses::analyst_id.eq(Some(analyst_id)))
        .filter(crate::schema::analyses::state.eq(crate::types::analyses::AnalysisState::Leased))
        .select(Analysis::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await
}

pub async fn leased(
    connection: &mut crate::WriteConnection<'_>,
    analyst_id: crate::types::AnalystId,
    public_id: crate::types::Uuidv7,
    attempt: crate::types::NonNegativeSmallint,
) -> Result<Option<Analysis>, crate::Error> {
    let now = connection.now();
    crate::schema::analyses::table
        .filter(crate::schema::analyses::public_id.eq(public_id))
        .filter(crate::schema::analyses::analyst_id.eq(Some(analyst_id)))
        .filter(crate::schema::analyses::attempts.eq(attempt))
        .filter(crate::schema::analyses::state.eq(crate::types::analyses::AnalysisState::Leased))
        .filter(crate::schema::analyses::lease_expires_at.gt(now))
        .select(Analysis::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await
}

pub async fn renew(
    connection: &mut crate::WriteConnection<'_>,
    held: &Analysis,
    lease_expires_at: time::OffsetDateTime,
) -> Result<(), crate::Error> {
    assert_eq!(held.state, crate::types::analyses::AnalysisState::Leased);
    diesel::update(crate::schema::analyses::table.filter(crate::schema::analyses::id.eq(held.id)))
        .set(crate::schema::analyses::lease_expires_at.eq(Some(lease_expires_at)))
        .execute_one(connection)
        .await
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    pub harness: crate::types::analyses::AnalysisHarness,
    pub model: Option<crate::types::analyses::AnalysisModel>,
    pub input_tokens: crate::types::NonNegativeBigint,
    pub output_tokens: crate::types::NonNegativeBigint,
    pub cost_microusd: Option<crate::types::NonNegativeBigint>,
}

fn added(
    total: crate::types::NonNegativeBigint,
    more: crate::types::NonNegativeBigint,
) -> crate::types::NonNegativeBigint {
    crate::types::NonNegativeBigint::try_from(total.saturating_add(*more))
        .unwrap_or_else(|_| unreachable!("the sum of two counts"))
}

pub async fn record_usage(
    connection: &mut crate::WriteConnection<'_>,
    held: &Analysis,
    usage: &Usage,
) -> Result<(), crate::Error> {
    assert_eq!(held.state, crate::types::analyses::AnalysisState::Leased);
    diesel::update(crate::schema::analyses::table.filter(crate::schema::analyses::id.eq(held.id)))
        .set((
            crate::schema::analyses::harness.eq(Some(&usage.harness)),
            crate::schema::analyses::model.eq(usage.model.as_ref()),
            crate::schema::analyses::input_tokens.eq(added(held.input_tokens, usage.input_tokens)),
            crate::schema::analyses::output_tokens
                .eq(added(held.output_tokens, usage.output_tokens)),
            crate::schema::analyses::cost_microusd.eq(
                match (held.cost_microusd, usage.cost_microusd) {
                    (Some(total), Some(more)) => Some(added(total, more)),
                    (known, None) | (None, known) => known,
                },
            ),
        ))
        .execute_one(connection)
        .await
}

pub async fn begin_verifying(
    connection: &mut crate::WriteConnection<'_>,
    held: &Analysis,
    verify_until: time::OffsetDateTime,
) -> Result<(), crate::Error> {
    assert_eq!(held.state, crate::types::analyses::AnalysisState::Leased);
    diesel::update(crate::schema::analyses::table.filter(crate::schema::analyses::id.eq(held.id)))
        .set((
            crate::schema::analyses::state.eq(crate::types::analyses::AnalysisState::Verifying),
            crate::schema::analyses::lease_expires_at.eq(Some(verify_until)),
            crate::schema::analyses::deadline_at.eq(Some(verify_until)),
        ))
        .execute_one(connection)
        .await
}

pub async fn verifying(
    connection: &mut crate::WriteConnection<'_>,
    id: crate::types::AnalysisId,
    attempt: crate::types::NonNegativeSmallint,
) -> Result<Option<Analysis>, crate::Error> {
    crate::schema::analyses::table
        .filter(crate::schema::analyses::id.eq(id))
        .filter(crate::schema::analyses::attempts.eq(attempt))
        .filter(crate::schema::analyses::state.eq(crate::types::analyses::AnalysisState::Verifying))
        .select(Analysis::as_select())
        .for_update()
        .load_at_most_one(connection)
        .await
}

pub async fn complete(
    connection: &mut crate::WriteConnection<'_>,
    verified: &Analysis,
    summary: &crate::types::analyses::AnalystProse,
    fix: Option<&Fix>,
    solutions: Option<&serde_json::Value>,
) -> Result<(), crate::Error> {
    assert_eq!(verified.state, crate::types::analyses::AnalysisState::Verifying);
    assert!(
        (fix.is_none() && solutions.is_none()) || verified.finding_fingerprint.is_some(),
        "only an explanation of a finding says how to fix it"
    );
    assert!(fix.is_none() || solutions.is_none(), "solutions replace the older kind of fix");
    let now = connection.now().get();
    diesel::update(
        crate::schema::analyses::table.filter(crate::schema::analyses::id.eq(verified.id)),
    )
    .set((
        crate::schema::analyses::state.eq(crate::types::analyses::AnalysisState::Completed),
        crate::schema::analyses::lease_expires_at.eq(None::<time::OffsetDateTime>),
        crate::schema::analyses::deadline_at.eq(None::<time::OffsetDateTime>),
        crate::schema::analyses::last_failure.eq(None::<crate::types::analyses::AnalysisFailure>),
        crate::schema::analyses::summary.eq(Some(summary)),
        crate::schema::analyses::fix_title.eq(fix.map(|fix| &fix.title)),
        crate::schema::analyses::fix_brief.eq(fix.map(|fix| &fix.brief)),
        crate::schema::analyses::solutions_json.eq(solutions),
        crate::schema::analyses::finished_at.eq(Some(now)),
    ))
    .execute_one(connection)
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Return {
    Unused,
    Failed(crate::types::analyses::AnalysisFailure),
}

pub async fn give_back(
    connection: &mut crate::WriteConnection<'_>,
    held: &Analysis,
    why: Return,
) -> Result<crate::types::analyses::AnalysisState, crate::Error> {
    assert!(matches!(
        held.state,
        crate::types::analyses::AnalysisState::Leased
            | crate::types::analyses::AnalysisState::Verifying
    ));
    crate::queries::mcp_tokens::revoke_for_analysis(connection, held.id).await?;
    let now = connection.now().get();
    let (attempts, failure) = match why {
        Return::Unused => (*held.attempts - 1, held.last_failure),
        Return::Failed(failure) => (*held.attempts, Some(failure)),
    };
    let attempts = crate::types::NonNegativeSmallint::try_from(attempts)
        .unwrap_or_else(|_| unreachable!("a held analysis was attempted"));
    let spent = *attempts >= crate::types::analyses::ATTEMPTS_MAX;
    let (state, analyst_id, finished_at) = if spent {
        (crate::types::analyses::AnalysisState::Failed, held.analyst_id, Some(now))
    } else {
        (crate::types::analyses::AnalysisState::Queued, None, None)
    };
    diesel::update(crate::schema::analyses::table.filter(crate::schema::analyses::id.eq(held.id)))
        .set((
            crate::schema::analyses::state.eq(state),
            crate::schema::analyses::attempts.eq(attempts),
            crate::schema::analyses::analyst_id.eq(analyst_id),
            crate::schema::analyses::lease_expires_at.eq(None::<time::OffsetDateTime>),
            crate::schema::analyses::deadline_at.eq(None::<time::OffsetDateTime>),
            crate::schema::analyses::last_failure.eq(failure),
            crate::schema::analyses::finished_at.eq(finished_at),
        ))
        .execute_one(connection)
        .await?;
    Ok(state)
}

pub async fn expire(
    connection: &mut crate::WriteConnection<'_>,
    limit: std::num::NonZeroU16,
) -> Result<usize, crate::Error> {
    let now = connection.now();
    let expired: Vec<Analysis> = crate::schema::analyses::table
        .filter(crate::schema::analyses::state.eq_any([
            crate::types::analyses::AnalysisState::Leased,
            crate::types::analyses::AnalysisState::Verifying,
        ]))
        .filter(crate::schema::analyses::lease_expires_at.le(now))
        .order(crate::schema::analyses::lease_expires_at.asc())
        .select(Analysis::as_select())
        .for_update()
        .skip_locked()
        .load_up_to(connection, limit)
        .await?;
    for analysis in &expired {
        let failure = if analysis.state == crate::types::analyses::AnalysisState::Verifying {
            crate::types::analyses::AnalysisFailure::VerificationUnavailable
        } else {
            crate::types::analyses::AnalysisFailure::LeaseExpired
        };
        give_back(connection, analysis, Return::Failed(failure)).await?;
    }
    Ok(expired.len())
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewProposal {
    pub name: crate::types::sentinel::SentinelProbeName,
    pub feed_id: crate::types::DataSourceFeedId,
    pub spec: crate::types::observability::ValidatedProbeSpec,
    pub rationale: crate::types::analyses::AnalystProse,
    pub points_evaluated: crate::types::PositiveInteger,
    pub points_fired: crate::types::NonNegativeInteger,
    pub points_json: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewEvidence {
    pub result_id: crate::types::Uuidv7,
    pub kind: crate::types::observability::ProjectProbeKind,
    pub query: crate::types::mcp::SignalQueryText,
    pub window_start: time::OffsetDateTime,
    pub window_end: time::OffsetDateTime,
    pub step_seconds: Option<crate::types::PositiveInteger>,
    pub measure: crate::types::analyses::EvidenceMeasure,
    pub series: Option<crate::types::analyses::AnalystSeries>,
    pub cited_value: f64,
    pub observed_value: f64,
    pub feed_id: crate::types::DataSourceFeedId,
    pub scoped_query: Option<crate::types::observability::ObservabilityProbeQuery>,
    pub labels_json: serde_json::Value,
    pub points_json: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewDatabaseEvidence {
    pub result_id: crate::types::Uuidv7,
    pub saved_query: Option<crate::types::sentinel::SentinelProbeName>,
    pub query: crate::types::integrations::IntegrationRequest,
    pub asked_at: time::OffsetDateTime,
    pub column: Option<crate::types::integrations::DatabaseColumnName>,
    pub cited_value: f64,
    pub observed_value: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewInsight {
    pub severity: crate::types::observability::ProjectProbeSeverity,
    pub title: crate::types::insights::InsightTitle,
    pub summary: crate::types::analyses::AnalystProse,
    pub importance: crate::types::analyses::AnalystProse,
    pub confidence: crate::types::loops::SuggestionLevel,
    pub options: Vec<crate::queries::suggestions::SuggestedOption>,
    pub recommended: usize,
    pub tracked: Option<Tracked>,
    pub fingerprint: crate::types::Sha256Digest,
    pub evidence: Vec<NewEvidence>,
    pub database_evidence: Vec<NewDatabaseEvidence>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tracked {
    pub evidence: usize,
    pub better: crate::types::analyses::BetterDirection,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected {
    pub item: crate::types::analyses::AnalysisItem,
    pub title: crate::types::insights::InsightTitle,
    pub reason: crate::types::analyses::AnalysisRejection,
}

fn position(index: usize) -> crate::types::NonNegativeSmallint {
    i16::try_from(index)
        .ok()
        .and_then(|index| crate::types::NonNegativeSmallint::try_from(index).ok())
        .unwrap_or_else(|| unreachable!("at most {REJECTIONS_PER_ANALYSIS_MAX} rows"))
}

pub async fn insert_proposal(
    connection: &mut crate::WriteConnection<'_>,
    analysis: &Analysis,
    new: &NewProposal,
) -> Result<(), crate::Error> {
    let now = connection.now();
    let threshold = new.spec.threshold();
    diesel::insert_into(crate::schema::probe_proposals::table)
        .values((
            crate::schema::probe_proposals::public_id.eq(crate::types::Uuidv7::new(now)),
            crate::schema::probe_proposals::analysis_id.eq(analysis.id),
            crate::schema::probe_proposals::project_id.eq(analysis.project_id),
            crate::schema::probe_proposals::name.eq(&new.name),
            crate::schema::probe_proposals::kind.eq(new.spec.kind()),
            crate::schema::probe_proposals::feed_id.eq(new.feed_id),
            crate::schema::probe_proposals::feed_type.eq(new.spec.feed_type()),
            crate::schema::probe_proposals::query.eq(new.spec.query()),
            crate::schema::probe_proposals::threshold_value
                .eq(threshold.map(crate::types::observability::ProbeThreshold::value)),
            crate::schema::probe_proposals::threshold_comparator
                .eq(threshold.map(crate::types::observability::ProbeThreshold::comparator)),
            crate::schema::probe_proposals::window_seconds.eq(new.spec.window_seconds()),
            crate::schema::probe_proposals::severity.eq(new.spec.severity()),
            crate::schema::probe_proposals::rationale.eq(&new.rationale),
            crate::schema::probe_proposals::points_evaluated.eq(new.points_evaluated),
            crate::schema::probe_proposals::points_fired.eq(new.points_fired),
            crate::schema::probe_proposals::points_json.eq(Some(&new.points_json)),
            crate::schema::probe_proposals::created_at.eq(now),
        ))
        .execute_one(connection)
        .await
        .map_err(|error| {
            crate::queries::retried_on(error, &["probe_proposals_project_name_unique"])
        })
}

pub async fn insert_insight(
    connection: &mut crate::WriteConnection<'_>,
    analysis: &Analysis,
    new: &NewInsight,
) -> Result<(), crate::Error> {
    let cited = new.evidence.len() + new.database_evidence.len();
    assert!((1..=usize::from(EVIDENCE_PER_INSIGHT_MAX)).contains(&cited));
    let choices = crate::queries::suggestions::OPTIONS_MIN
        ..=usize::from(crate::queries::suggestions::OPTIONS_MAX);
    assert!(choices.contains(&new.options.len()));
    assert!(new.tracked.is_none_or(|tracked| tracked.evidence < new.evidence.len()));
    let Some(recommended) = new.options.get(new.recommended) else {
        unreachable!("option {} of {} is recommended", new.recommended, new.options.len());
    };
    let now = connection.now();
    let insight_id: crate::types::AnalystInsightId =
        diesel::insert_into(crate::schema::analyst_insights::table)
            .values((
                crate::schema::analyst_insights::public_id.eq(crate::types::Uuidv7::new(now)),
                crate::schema::analyst_insights::analysis_id.eq(analysis.id),
                crate::schema::analyst_insights::project_id.eq(analysis.project_id),
                crate::schema::analyst_insights::severity.eq(new.severity),
                crate::schema::analyst_insights::title.eq(&new.title),
                crate::schema::analyst_insights::summary.eq(&new.summary),
                crate::schema::analyst_insights::action.eq(&recommended.summary),
                crate::schema::analyst_insights::importance.eq(Some(&new.importance)),
                crate::schema::analyst_insights::confidence.eq(Some(new.confidence)),
                crate::schema::analyst_insights::recommended_position
                    .eq(Some(position(new.recommended))),
                crate::schema::analyst_insights::tracked_position
                    .eq(new.tracked.map(|tracked| position(tracked.evidence))),
                crate::schema::analyst_insights::tracked_better
                    .eq(new.tracked.map(|tracked| tracked.better)),
                crate::schema::analyst_insights::fingerprint_sha256.eq(&new.fingerprint),
                crate::schema::analyst_insights::created_at.eq(now),
            ))
            .returning(crate::schema::analyst_insights::id)
            .get_one(connection)
            .await
            .map_err(|error| {
                crate::queries::retried_on(error, &["analyst_insights_fingerprint_unique"])
            })?;
    let rows: Vec<_> = new
        .evidence
        .iter()
        .enumerate()
        .map(|(index, evidence)| {
            (
                crate::schema::analyst_insight_evidence::insight_id.eq(insight_id),
                crate::schema::analyst_insight_evidence::position.eq(position(index)),
                crate::schema::analyst_insight_evidence::result_id.eq(evidence.result_id),
                crate::schema::analyst_insight_evidence::kind.eq(evidence.kind),
                crate::schema::analyst_insight_evidence::query.eq(&evidence.query),
                crate::schema::analyst_insight_evidence::window_start.eq(evidence.window_start),
                crate::schema::analyst_insight_evidence::window_end.eq(evidence.window_end),
                crate::schema::analyst_insight_evidence::step_seconds.eq(evidence.step_seconds),
                crate::schema::analyst_insight_evidence::measure.eq(evidence.measure),
                crate::schema::analyst_insight_evidence::series.eq(evidence.series.as_ref()),
                crate::schema::analyst_insight_evidence::cited_value.eq(evidence.cited_value),
                crate::schema::analyst_insight_evidence::observed_value.eq(evidence.observed_value),
                crate::schema::analyst_insight_evidence::feed_id.eq(Some(evidence.feed_id)),
                crate::schema::analyst_insight_evidence::scoped_query
                    .eq(evidence.scoped_query.as_ref()),
                crate::schema::analyst_insight_evidence::labels_json
                    .eq(Some(&evidence.labels_json)),
                crate::schema::analyst_insight_evidence::points_json
                    .eq(Some(&evidence.points_json)),
            )
        })
        .collect();
    if !rows.is_empty() {
        let count = rows.len();
        diesel::insert_into(crate::schema::analyst_insight_evidence::table)
            .values(rows)
            .execute_exact(connection, count)
            .await?;
    }
    insert_database_evidence(connection, insight_id, &new.database_evidence).await?;
    insert_options(connection, insight_id, &new.options).await
}

async fn insert_options(
    connection: &mut crate::WriteConnection<'_>,
    insight_id: crate::types::AnalystInsightId,
    options: &[crate::queries::suggestions::SuggestedOption],
) -> Result<(), crate::Error> {
    let rows: Vec<_> = options
        .iter()
        .enumerate()
        .map(|(index, option)| {
            (
                crate::schema::analyst_insight_options::insight_id.eq(insight_id),
                crate::schema::analyst_insight_options::position.eq(position(index)),
                crate::schema::analyst_insight_options::title.eq(&option.title),
                crate::schema::analyst_insight_options::summary.eq(&option.summary),
                crate::schema::analyst_insight_options::impact.eq(&option.impact),
                crate::schema::analyst_insight_options::scope.eq(&option.scope),
                crate::schema::analyst_insight_options::risk.eq(&option.risk),
                crate::schema::analyst_insight_options::risk_level.eq(option.risk_level),
                crate::schema::analyst_insight_options::brief.eq(&option.brief),
            )
        })
        .collect();
    let count = rows.len();
    diesel::insert_into(crate::schema::analyst_insight_options::table)
        .values(rows)
        .execute_exact(connection, count)
        .await
}

async fn insert_database_evidence(
    connection: &mut crate::WriteConnection<'_>,
    insight_id: crate::types::AnalystInsightId,
    evidence: &[NewDatabaseEvidence],
) -> Result<(), crate::Error> {
    if evidence.is_empty() {
        return Ok(());
    }
    let rows: Vec<_> = evidence
        .iter()
        .enumerate()
        .map(|(index, evidence)| {
            (
                crate::schema::analyst_insight_database_evidence::insight_id.eq(insight_id),
                crate::schema::analyst_insight_database_evidence::position.eq(position(index)),
                crate::schema::analyst_insight_database_evidence::result_id.eq(evidence.result_id),
                crate::schema::analyst_insight_database_evidence::saved_query
                    .eq(evidence.saved_query.as_ref()),
                crate::schema::analyst_insight_database_evidence::query.eq(&evidence.query),
                crate::schema::analyst_insight_database_evidence::asked_at.eq(evidence.asked_at),
                crate::schema::analyst_insight_database_evidence::column_name
                    .eq(evidence.column.as_ref()),
                crate::schema::analyst_insight_database_evidence::cited_value
                    .eq(evidence.cited_value),
                crate::schema::analyst_insight_database_evidence::observed_value
                    .eq(evidence.observed_value),
            )
        })
        .collect();
    let count = rows.len();
    diesel::insert_into(crate::schema::analyst_insight_database_evidence::table)
        .values(rows)
        .execute_exact(connection, count)
        .await
}

pub async fn insert_rejections(
    connection: &mut crate::WriteConnection<'_>,
    analysis: &Analysis,
    rejected: &[Rejected],
) -> Result<(), crate::Error> {
    assert!(rejected.len() <= usize::from(REJECTIONS_PER_ANALYSIS_MAX));
    if rejected.is_empty() {
        return Ok(());
    }
    let rows: Vec<_> = rejected
        .iter()
        .enumerate()
        .map(|(index, rejected)| {
            (
                crate::schema::analysis_rejections::analysis_id.eq(analysis.id),
                crate::schema::analysis_rejections::position.eq(position(index)),
                crate::schema::analysis_rejections::item.eq(rejected.item),
                crate::schema::analysis_rejections::title.eq(&rejected.title),
                crate::schema::analysis_rejections::reason.eq(rejected.reason),
            )
        })
        .collect();
    let count = rows.len();
    diesel::insert_into(crate::schema::analysis_rejections::table)
        .values(rows)
        .execute_exact(connection, count)
        .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextFileOutcome {
    Loaded {
        commit_sha: crate::types::Commit,
        byte_len: crate::types::NonNegativeInteger,
    },
    Missing {
        commit_sha: crate::types::Commit,
    },
    Oversized {
        commit_sha: crate::types::Commit,
        byte_len: Option<crate::types::NonNegativeInteger>,
    },
    Unreadable {
        commit_sha: Option<crate::types::Commit>,
    },
}

impl ContextFileOutcome {
    #[must_use]
    pub fn loaded(
        commit_sha: crate::types::Commit,
        byte_len: crate::types::NonNegativeInteger,
    ) -> Self {
        assert!(
            usize::try_from(*byte_len)
                .is_ok_and(|len| len <= crate::types::loops::CONTEXT_FILE_BYTES_MAX)
        );
        Self::Loaded { commit_sha, byte_len }
    }

    #[must_use]
    pub fn oversized(
        commit_sha: crate::types::Commit,
        byte_len: Option<crate::types::NonNegativeInteger>,
    ) -> Self {
        assert!(byte_len.is_none_or(|len| {
            usize::try_from(*len)
                .is_ok_and(|value| value > crate::types::loops::CONTEXT_FILE_BYTES_MAX)
        }));
        Self::Oversized { commit_sha, byte_len }
    }

    #[must_use]
    pub const fn status(self) -> crate::types::loops::ContextFileStatus {
        match self {
            Self::Loaded { .. } => crate::types::loops::ContextFileStatus::Loaded,
            Self::Missing { .. } => crate::types::loops::ContextFileStatus::Missing,
            Self::Oversized { .. } => crate::types::loops::ContextFileStatus::Oversized,
            Self::Unreadable { .. } => crate::types::loops::ContextFileStatus::Unreadable,
        }
    }

    #[must_use]
    pub const fn commit_sha(self) -> Option<crate::types::Commit> {
        match self {
            Self::Loaded { commit_sha, .. }
            | Self::Missing { commit_sha }
            | Self::Oversized { commit_sha, .. } => Some(commit_sha),
            Self::Unreadable { commit_sha } => commit_sha,
        }
    }

    #[must_use]
    pub const fn byte_len(self) -> Option<crate::types::NonNegativeInteger> {
        match self {
            Self::Loaded { byte_len, .. } => Some(byte_len),
            Self::Oversized { byte_len, .. } => byte_len,
            Self::Missing { .. } | Self::Unreadable { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewContextFile {
    pub title: crate::types::loops::LoopName,
    pub file_path: crate::types::loops::ContextFilePath,
    pub outcome: ContextFileOutcome,
}

pub async fn replace_context_files(
    connection: &mut crate::WriteConnection<'_>,
    analysis_id: crate::types::AnalysisId,
    files: &[NewContextFile],
) -> Result<(), crate::Error> {
    assert!(files.len() <= usize::from(CONTEXT_FILES_PER_ANALYSIS_MAX));
    let deleted = diesel::delete(
        crate::schema::analysis_context_files::table
            .filter(crate::schema::analysis_context_files::analysis_id.eq(analysis_id)),
    )
    .execute_any(connection)
    .await?;
    assert!(deleted <= usize::from(CONTEXT_FILES_PER_ANALYSIS_MAX));
    if files.is_empty() {
        return Ok(());
    }
    let rows: Vec<_> = files
        .iter()
        .enumerate()
        .map(|(index, file)| {
            match file.outcome {
                ContextFileOutcome::Loaded { byte_len, .. } => {
                    assert!(
                        usize::try_from(*byte_len)
                            .is_ok_and(|len| len <= crate::types::loops::CONTEXT_FILE_BYTES_MAX)
                    );
                },
                ContextFileOutcome::Oversized { byte_len: Some(byte_len), .. } => {
                    assert!(
                        usize::try_from(*byte_len)
                            .is_ok_and(|len| len > crate::types::loops::CONTEXT_FILE_BYTES_MAX)
                    );
                },
                ContextFileOutcome::Missing { .. }
                | ContextFileOutcome::Oversized { byte_len: None, .. }
                | ContextFileOutcome::Unreadable { .. } => {},
            }
            (
                crate::schema::analysis_context_files::analysis_id.eq(analysis_id),
                crate::schema::analysis_context_files::position.eq(position(index)),
                crate::schema::analysis_context_files::title.eq(&file.title),
                crate::schema::analysis_context_files::file_path.eq(&file.file_path),
                crate::schema::analysis_context_files::commit_sha.eq(file.outcome.commit_sha()),
                crate::schema::analysis_context_files::byte_len.eq(file.outcome.byte_len()),
                crate::schema::analysis_context_files::status.eq(file.outcome.status()),
            )
        })
        .collect();
    let count = rows.len();
    diesel::insert_into(crate::schema::analysis_context_files::table)
        .values(rows)
        .execute_exact(connection, count)
        .await
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known {
    pub proposals: usize,
    pub insights: usize,
    pub probe_names: Vec<crate::types::sentinel::SentinelProbeName>,
    pub probe_queries: Vec<crate::types::observability::ObservabilityProbeQuery>,
    pub insight_titles: Vec<crate::types::insights::InsightTitle>,
    pub insight_fingerprints: Vec<crate::types::Sha256Digest>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::project_probes)]
struct KnownProbe {
    name: crate::types::sentinel::SentinelProbeName,
    query: crate::types::observability::ObservabilityProbeQuery,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::probe_proposals)]
struct KnownProposal {
    name: crate::types::sentinel::SentinelProbeName,
    query: crate::types::observability::ObservabilityProbeQuery,
    decided_at: Option<time::OffsetDateTime>,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::analyst_insights)]
struct KnownInsight {
    title: crate::types::insights::InsightTitle,
    fingerprint_sha256: crate::types::Sha256Digest,
    dismissed_at: Option<time::OffsetDateTime>,
    issue_closed_at: Option<time::OffsetDateTime>,
}

impl KnownInsight {
    const fn is_open(&self) -> bool {
        self.dismissed_at.is_none() && self.issue_closed_at.is_none()
    }
}

pub async fn known(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
) -> Result<Known, crate::Error> {
    let probes: Vec<KnownProbe> = crate::schema::project_probes::table
        .filter(crate::schema::project_probes::project_id.eq(project_id))
        .order(crate::schema::project_probes::id.desc())
        .select(KnownProbe::as_select())
        .load_up_to(connection, const { nonzero(TITLES_COMPARED_MAX) })
        .await?;
    let proposals: Vec<KnownProposal> = crate::schema::probe_proposals::table
        .filter(crate::schema::probe_proposals::project_id.eq(project_id))
        .order(crate::schema::probe_proposals::id.desc())
        .select(KnownProposal::as_select())
        .load_up_to(connection, const { nonzero(TITLES_COMPARED_MAX) })
        .await?;
    let insights: Vec<KnownInsight> = crate::schema::analyst_insights::table
        .filter(crate::schema::analyst_insights::project_id.eq(project_id))
        .filter(crate::schema::analyst_insights::outcome.is_null())
        .order(crate::schema::analyst_insights::id.desc())
        .select(KnownInsight::as_select())
        .load_up_to(connection, const { nonzero(TITLES_COMPARED_MAX) })
        .await?;
    let ci_titles: Vec<crate::types::insights::InsightTitle> = crate::schema::insights::table
        .filter(crate::schema::insights::project_id.eq(project_id))
        .filter(crate::schema::insights::state.eq_any([
            crate::types::insights::InsightState::Open,
            crate::types::insights::InsightState::Tracking,
        ]))
        .order(crate::schema::insights::id.desc())
        .select(crate::schema::insights::title)
        .load_up_to(connection, const { nonzero(TITLES_COMPARED_MAX) })
        .await?;
    let mut known = Known {
        proposals: proposals.iter().filter(|proposal| proposal.decided_at.is_none()).count(),
        insights: insights.iter().filter(|insight| insight.is_open()).count(),
        insight_titles: ci_titles,
        ..Known::default()
    };
    for KnownProbe { name, query } in probes {
        known.probe_names.push(name);
        known.probe_queries.push(query);
    }
    for KnownProposal { name, query, decided_at } in proposals {
        if decided_at.is_none() {
            known.probe_names.push(name);
        }
        known.probe_queries.push(query);
    }
    for KnownInsight { title, fingerprint_sha256, .. } in insights {
        known.insight_titles.push(title);
        known.insight_fingerprints.push(fingerprint_sha256);
    }
    Ok(known)
}

pub async fn list_for_project(
    connection: &mut crate::ReadConnection<'_>,
    project_id: crate::types::ProjectId,
    limit: std::num::NonZeroU16,
) -> Result<Vec<Analysis>, crate::Error> {
    assert!(limit.get() <= LISTED_MAX);
    crate::schema::analyses::table
        .filter(crate::schema::analyses::project_id.eq(project_id))
        .filter(crate::schema::analyses::loop_id.is_null())
        .order(crate::schema::analyses::id.desc())
        .select(Analysis::as_select())
        .load_up_to(connection, limit)
        .await
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::probe_proposals)]
pub struct Proposal {
    pub id: crate::types::ProbeProposalId,
    pub public_id: crate::types::Uuidv7,
    pub analysis_id: crate::types::AnalysisId,
    pub project_id: crate::types::ProjectId,
    pub feed_id: crate::types::DataSourceFeedId,
    pub name: crate::types::sentinel::SentinelProbeName,
    pub kind: crate::types::observability::ProjectProbeKind,
    pub query: crate::types::observability::ObservabilityProbeQuery,
    pub threshold_value: Option<f64>,
    pub threshold_comparator: Option<crate::types::observability::ProbeThresholdComparator>,
    pub window_seconds: crate::types::observability::ObservabilityWindowSeconds,
    pub severity: crate::types::observability::ProjectProbeSeverity,
    pub rationale: crate::types::analyses::AnalystProse,
    pub points_evaluated: crate::types::PositiveInteger,
    pub points_fired: crate::types::NonNegativeInteger,
    pub created_at: time::OffsetDateTime,
    pub decided_at: Option<time::OffsetDateTime>,
    pub reject_reason: Option<crate::types::analyses::AnalystProse>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProposalState {
    Open,
    Accepted,
    Rejected,
}

impl Proposal {
    #[must_use]
    pub const fn state(&self) -> ProposalState {
        match (&self.decided_at, &self.reject_reason) {
            (None, _) => ProposalState::Open,
            (Some(_), None) => ProposalState::Accepted,
            (Some(_), Some(_)) => ProposalState::Rejected,
        }
    }
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::analyst_insights)]
pub struct Insight {
    pub id: crate::types::AnalystInsightId,
    pub public_id: crate::types::Uuidv7,
    pub analysis_id: crate::types::AnalysisId,
    pub project_id: crate::types::ProjectId,
    pub severity: crate::types::observability::ProjectProbeSeverity,
    pub title: crate::types::insights::InsightTitle,
    pub summary: crate::types::analyses::AnalystProse,
    pub action: crate::types::analyses::AnalystProse,
    pub created_at: time::OffsetDateTime,
    pub importance: Option<crate::types::analyses::AnalystProse>,
    pub confidence: Option<crate::types::loops::SuggestionLevel>,
    pub recommended_position: Option<crate::types::NonNegativeSmallint>,
    pub tracked_position: Option<crate::types::NonNegativeSmallint>,
    pub tracked_better: Option<crate::types::analyses::BetterDirection>,
    pub dismissed_at: Option<time::OffsetDateTime>,
    pub dismissal: Option<crate::types::analyses::InsightDismissal>,
    pub dismiss_note: Option<crate::types::analyses::AnalystProse>,
    pub handoff_until: Option<time::OffsetDateTime>,
    pub chosen_position: Option<crate::types::NonNegativeSmallint>,
    pub issue_number: Option<crate::types::PositiveInteger>,
    pub issue_url: Option<crate::types::loops::GithubIssueUrl>,
    pub filed_at: Option<time::OffsetDateTime>,
    pub issue_closed_at: Option<time::OffsetDateTime>,
    pub measure_after: Option<time::OffsetDateTime>,
    pub measured_at: Option<time::OffsetDateTime>,
    pub outcome: Option<crate::types::analyses::AnalystInsightOutcome>,
    pub outcome_value: Option<f64>,
    pub outcome_window_start: Option<time::OffsetDateTime>,
    pub outcome_window_end: Option<time::OffsetDateTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsightState {
    Open,
    Dismissed,
    Filed,
    Measuring,
    Closed,
    Measured(crate::types::analyses::AnalystInsightOutcome),
}

impl Insight {
    #[must_use]
    pub const fn state(&self) -> InsightState {
        if self.dismissed_at.is_some() {
            InsightState::Dismissed
        } else if let Some(outcome) = self.outcome {
            InsightState::Measured(outcome)
        } else if self.issue_number.is_none() {
            InsightState::Open
        } else if self.issue_closed_at.is_none() {
            InsightState::Filed
        } else if self.measure_after.is_some() {
            InsightState::Measuring
        } else {
            InsightState::Closed
        }
    }
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::analyst_insight_evidence)]
pub struct Evidence {
    pub insight_id: crate::types::AnalystInsightId,
    pub position: crate::types::NonNegativeSmallint,
    pub result_id: crate::types::Uuidv7,
    pub kind: crate::types::observability::ProjectProbeKind,
    pub query: crate::types::mcp::SignalQueryText,
    pub window_start: time::OffsetDateTime,
    pub window_end: time::OffsetDateTime,
    pub measure: crate::types::analyses::EvidenceMeasure,
    pub series: Option<crate::types::analyses::AnalystSeries>,
    pub cited_value: f64,
    pub observed_value: f64,
    pub step_seconds: Option<crate::types::PositiveInteger>,
    pub feed_id: Option<crate::types::DataSourceFeedId>,
    pub scoped_query: Option<crate::types::observability::ObservabilityProbeQuery>,
}

#[derive(
    Debug, Clone, PartialEq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(
    table_name = crate::schema::analyst_insight_database_evidence,
)]
pub struct DatabaseEvidence {
    pub insight_id: crate::types::AnalystInsightId,
    pub result_id: crate::types::Uuidv7,
    pub saved_query: Option<crate::types::sentinel::SentinelProbeName>,
    pub query: crate::types::integrations::IntegrationRequest,
    pub asked_at: time::OffsetDateTime,
    pub column_name: Option<crate::types::integrations::DatabaseColumnName>,
    pub cited_value: f64,
    pub observed_value: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CitedInsight {
    pub insight: Insight,
    pub evidence: Vec<Evidence>,
    pub database_evidence: Vec<DatabaseEvidence>,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::analysis_rejections)]
pub struct Rejection {
    pub analysis_id: crate::types::AnalysisId,
    pub item: crate::types::analyses::AnalysisItem,
    pub title: crate::types::insights::InsightTitle,
    pub reason: crate::types::analyses::AnalysisRejection,
}

#[derive(
    Debug, Clone, PartialEq, Eq, diesel::deserialize::Queryable, diesel::expression::Selectable,
)]
#[diesel(table_name = crate::schema::analysis_context_files)]
struct ContextFileRow {
    analysis_id: crate::types::AnalysisId,
    title: crate::types::loops::LoopName,
    file_path: crate::types::loops::ContextFilePath,
    commit_sha: Option<crate::types::Commit>,
    byte_len: Option<crate::types::NonNegativeInteger>,
    status: crate::types::loops::ContextFileStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextFile {
    pub analysis_id: crate::types::AnalysisId,
    pub title: crate::types::loops::LoopName,
    pub file_path: crate::types::loops::ContextFilePath,
    pub outcome: ContextFileOutcome,
}

impl TryFrom<ContextFileRow> for ContextFile {
    type Error = crate::Error;

    fn try_from(row: ContextFileRow) -> Result<Self, Self::Error> {
        let outcome = match (row.status, row.commit_sha, row.byte_len) {
            (crate::types::loops::ContextFileStatus::Loaded, Some(commit_sha), Some(byte_len))
                if usize::try_from(*byte_len)
                    .is_ok_and(|len| len <= crate::types::loops::CONTEXT_FILE_BYTES_MAX) =>
            {
                ContextFileOutcome::Loaded { commit_sha, byte_len }
            },
            (crate::types::loops::ContextFileStatus::Missing, Some(commit_sha), None) => {
                ContextFileOutcome::Missing { commit_sha }
            },
            (crate::types::loops::ContextFileStatus::Oversized, Some(commit_sha), byte_len)
                if byte_len.is_none_or(|len| {
                    usize::try_from(*len)
                        .is_ok_and(|value| value > crate::types::loops::CONTEXT_FILE_BYTES_MAX)
                }) =>
            {
                ContextFileOutcome::Oversized { commit_sha, byte_len }
            },
            (crate::types::loops::ContextFileStatus::Unreadable, commit_sha, None) => {
                ContextFileOutcome::Unreadable { commit_sha }
            },
            _ => {
                return Err(crate::Error::Query(diesel::result::Error::DeserializationError(
                    format!(
                        "analysis_context_files row for analysis {} violates fields_by_status",
                        *row.analysis_id
                    )
                    .into(),
                )));
            },
        };
        Ok(Self {
            analysis_id: row.analysis_id,
            title: row.title,
            file_path: row.file_path,
            outcome,
        })
    }
}

pub async fn context_files_of(
    connection: &mut crate::ReadConnection<'_>,
    analyses: &[crate::types::AnalysisId],
) -> Result<Vec<ContextFile>, crate::Error> {
    assert!(analyses.len() <= usize::from(LISTED_MAX));
    if analyses.is_empty() {
        return Ok(Vec::new());
    }
    let rows = crate::schema::analysis_context_files::table
        .filter(crate::schema::analysis_context_files::analysis_id.eq_any(analyses))
        .order((
            crate::schema::analysis_context_files::analysis_id.asc(),
            crate::schema::analysis_context_files::position.asc(),
        ))
        .select(ContextFileRow::as_select())
        .load_up_to(connection, const { nonzero(LISTED_MAX * CONTEXT_FILES_PER_ANALYSIS_MAX) })
        .await?;
    rows.into_iter().map(ContextFile::try_from).collect()
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Results {
    pub proposals: Vec<Proposal>,
    pub insights: Vec<CitedInsight>,
    pub rejections: Vec<Rejection>,
}

pub(crate) async fn with_citations(
    connection: &mut crate::ReadConnection<'_>,
    insights: Vec<Insight>,
) -> Result<Vec<CitedInsight>, crate::Error> {
    assert!(insights.len() <= usize::from(LISTED_MAX * INSIGHTS_PER_ANALYSIS_MAX));
    let insight_ids: Vec<crate::types::AnalystInsightId> =
        insights.iter().map(|insight| insight.id).collect();
    let evidence: Vec<Evidence> = crate::schema::analyst_insight_evidence::table
        .filter(crate::schema::analyst_insight_evidence::insight_id.eq_any(&insight_ids))
        .order((
            crate::schema::analyst_insight_evidence::insight_id.asc(),
            crate::schema::analyst_insight_evidence::position.asc(),
        ))
        .select(Evidence::as_select())
        .load_up_to(
            connection,
            const { nonzero(LISTED_MAX * INSIGHTS_PER_ANALYSIS_MAX * EVIDENCE_PER_INSIGHT_MAX) },
        )
        .await?;
    let database_evidence: Vec<DatabaseEvidence> =
        crate::schema::analyst_insight_database_evidence::table
            .filter(
                crate::schema::analyst_insight_database_evidence::insight_id.eq_any(&insight_ids),
            )
            .order((
                crate::schema::analyst_insight_database_evidence::insight_id.asc(),
                crate::schema::analyst_insight_database_evidence::position.asc(),
            ))
            .select(DatabaseEvidence::as_select())
            .load_up_to(
                connection,
                const {
                    nonzero(LISTED_MAX * INSIGHTS_PER_ANALYSIS_MAX * EVIDENCE_PER_INSIGHT_MAX)
                },
            )
            .await?;
    Ok(insights
        .into_iter()
        .map(|insight| {
            let id = insight.id;
            let evidence: Vec<Evidence> =
                evidence.iter().filter(|cited| cited.insight_id == id).cloned().collect();
            let database_evidence: Vec<DatabaseEvidence> =
                database_evidence.iter().filter(|cited| cited.insight_id == id).cloned().collect();
            assert!(
                evidence.len() + database_evidence.len() > 0,
                "an insight is stored with what it cites"
            );
            CitedInsight { insight, evidence, database_evidence }
        })
        .collect())
}

pub async fn results_of(
    connection: &mut crate::ReadConnection<'_>,
    analyses: &[crate::types::AnalysisId],
) -> Result<Results, crate::Error> {
    assert!(analyses.len() <= usize::from(LISTED_MAX));
    let proposals = crate::schema::probe_proposals::table
        .filter(crate::schema::probe_proposals::analysis_id.eq_any(analyses))
        .order(crate::schema::probe_proposals::id.asc())
        .select(Proposal::as_select())
        .load_up_to(connection, const { nonzero(LISTED_MAX * PROPOSALS_PER_ANALYSIS_MAX) })
        .await?;
    let insights: Vec<Insight> = crate::schema::analyst_insights::table
        .filter(crate::schema::analyst_insights::analysis_id.eq_any(analyses))
        .order(crate::schema::analyst_insights::id.asc())
        .select(Insight::as_select())
        .load_up_to(connection, const { nonzero(LISTED_MAX * INSIGHTS_PER_ANALYSIS_MAX) })
        .await?;
    let rejections = crate::schema::analysis_rejections::table
        .filter(crate::schema::analysis_rejections::analysis_id.eq_any(analyses))
        .order((
            crate::schema::analysis_rejections::analysis_id.asc(),
            crate::schema::analysis_rejections::position.asc(),
        ))
        .select(Rejection::as_select())
        .load_up_to(connection, const { nonzero(LISTED_MAX * REJECTIONS_PER_ANALYSIS_MAX) })
        .await?;
    let insights = with_citations(connection, insights).await?;
    Ok(Results { proposals, insights, rejections })
}
