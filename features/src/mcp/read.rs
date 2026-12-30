pub const SCHEDULE_HORIZON_DAYS_DEFAULT: u16 = 7;
pub const SCHEDULE_HORIZON_DAYS_MAX: u16 = 90;
pub const SURVIVORS_PER_RUN_DEFAULT: u16 = 10;
pub const SURVIVORS_PER_RUN_MAX: u16 = 25;
const MUTATION_REPORT_PAYLOAD_BYTES_PER_CALL_MAX: u64 = 16 * 1024 * 1024;

const _: () = assert!(
    SCHEDULE_HORIZON_DAYS_DEFAULT >= 1
        && SCHEDULE_HORIZON_DAYS_DEFAULT <= SCHEDULE_HORIZON_DAYS_MAX
);
const _: () =
    assert!(SURVIVORS_PER_RUN_DEFAULT >= 1 && SURVIVORS_PER_RUN_DEFAULT <= SURVIVORS_PER_RUN_MAX);
const _: () = assert!(MUTATION_REPORT_PAYLOAD_BYTES_PER_CALL_MAX > 0);

const fn nonzero_u16(value: u16) -> std::num::NonZeroU16 {
    match std::num::NonZeroU16::new(value) {
        Some(non_zero) => non_zero,
        None => unreachable!(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduleHorizonDays(std::num::NonZeroU16);

impl ScheduleHorizonDays {
    pub const DEFAULT: Self = Self(nonzero_u16(SCHEDULE_HORIZON_DAYS_DEFAULT));

    #[must_use]
    pub const fn try_new(days: u16) -> Option<Self> {
        if days == 0 || days > SCHEDULE_HORIZON_DAYS_MAX {
            return None;
        }
        Some(Self(nonzero_u16(days)))
    }

    #[must_use]
    pub const fn days(self) -> u16 {
        self.0.get()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurvivorsPerRun(std::num::NonZeroU16);

impl SurvivorsPerRun {
    pub const DEFAULT: Self = Self(nonzero_u16(SURVIVORS_PER_RUN_DEFAULT));

    #[must_use]
    pub const fn try_new(count: u16) -> Option<Self> {
        if count == 0 || count > SURVIVORS_PER_RUN_MAX {
            return None;
        }
        Some(Self(nonzero_u16(count)))
    }

    #[must_use]
    pub fn get(self) -> usize {
        usize::from(self.0.get())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleSummary {
    pub schedule: database::queries::schedules::ScheduleRow,
    pub project_public_id: database::types::Uuidv7,
    pub project_slug: database::types::ProjectSlug,
    pub last_run: Option<database::queries::schedules::ScheduleLastRun>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgendaSlotSummary {
    pub slot: database::queries::schedules::SlotRow,
    pub project_public_id: database::types::Uuidv7,
    pub project_slug: database::types::ProjectSlug,
    pub schedule_public_id: Option<database::types::Uuidv7>,
    pub run_public_id: Option<database::types::Uuidv7>,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListSchedulesOutcome {
    Listed {
        schedules: Vec<ScheduleSummary>,
        upcoming_slots: Vec<AgendaSlotSummary>,
        ci_schedules: Vec<crate::ci_schedules::CiScheduleView>,
        window_start: time::OffsetDateTime,
        window_end: time::OffsetDateTime,
        schedules_truncated: bool,
        slots_truncated: bool,
        ci_schedules_truncated: bool,
    },
    ProjectNotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzRunSummary {
    pub job: database::queries::runs::JobRow,
    pub run_public_id: database::types::Uuidv7,
    pub head_sha: database::types::Commit,
    pub project_public_id: database::types::Uuidv7,
    pub project_slug: database::types::ProjectSlug,
    pub target_name: String,
    pub metrics: crate::fuzz::FuzzMetrics,
    pub unacknowledged_crashes: u32,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListFuzzTargetsAndRunsOutcome {
    Listed {
        targets: Vec<database::queries::mcp_read::TargetWithProjectRow>,
        admissibility: std::collections::BTreeMap<
            database::types::TargetId,
            crate::batch::BatchTargetAdmissibility,
        >,
        recent_runs: Vec<FuzzRunSummary>,
        crashes: Vec<database::queries::mcp_read::UnacknowledgedCrashRow>,
        next_before_job_id: Option<database::types::JobId>,
    },
    ProjectNotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutationRunSummary {
    pub job: database::queries::runs::JobRow,
    pub run_public_id: database::types::Uuidv7,
    pub head_sha: database::types::Commit,
    pub project_public_id: database::types::Uuidv7,
    pub project_slug: database::types::ProjectSlug,
    pub target_name: String,
    pub tool: project_config::MutationTool,
    pub killed: Option<u64>,
    pub surviving: Option<u64>,
    pub timeout: Option<u64>,
    pub unviable: Option<u64>,
    pub tested: Option<u64>,
    pub total: Option<u64>,
    pub baseline_failed: Option<bool>,
    pub top_surviving_mutants: Vec<artifacts::mutants::SurvivingMutant>,
    pub surviving_mutants_truncated: bool,
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListMutationRunsOutcome {
    Listed { runs: Vec<MutationRunSummary>, next_before_job_id: Option<database::types::JobId> },
    ProjectNotFound,
}

#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub enum ListInsightsOutcome {
    Listed {
        insights: Vec<database::queries::mcp_read::McpInsightRow>,
        next_before_id: Option<database::types::InsightId>,
    },
    ProjectNotFound,
}

fn json_u64(value: &serde_json::Value, key: &str) -> Option<u64> {
    value.get(key).and_then(serde_json::Value::as_u64)
}

fn json_str<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(serde_json::Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn resolve_target_name(
    job: &database::queries::runs::JobRow,
    targets_by_id: &std::collections::BTreeMap<database::types::TargetId, String>,
    prefix: &str,
) -> String {
    if let Some(target_id) = job.target_id
        && let Some(name) = targets_by_id.get(&target_id)
    {
        return name.clone();
    }
    if let Some(name) = json_str(&job.summary_json, "target") {
        return name.to_owned();
    }
    if let Some(name) = json_str(&job.spec_json, "target") {
        return name.to_owned();
    }
    let raw: &str = &job.name;
    raw.strip_prefix(prefix).unwrap_or(raw).to_owned()
}

fn extract_fuzz_metrics_with_unacked(
    job: &database::queries::runs::JobRow,
    job_artifacts: &[&database::queries::runs::JobArtifactRow],
) -> (crate::fuzz::FuzzMetrics, u32) {
    let metrics = crate::fuzz::extract_fuzz_metrics(job, job_artifacts);
    let unacked_count = job_artifacts
        .iter()
        .filter(|artifact| {
            artifact.kind == database::types::ArtifactKind::Crash
                && artifact.acknowledged_at.is_none()
        })
        .count();
    let unacknowledged_crashes = u32::try_from(unacked_count).unwrap_or(u32::MAX);
    assert!(unacknowledged_crashes <= metrics.crashes_found);
    (metrics, unacknowledged_crashes)
}

pub async fn list_schedules(
    pool: &database::Pool,
    project: Option<crate::mcp::ProjectFilter>,
    capacity_unit: Option<database::types::CapacityUnitId>,
    include_disabled: bool,
    horizon: ScheduleHorizonDays,
    include_cancelled: bool,
    limit: database::queries::mcp_read::PageLimit,
) -> Result<ListSchedulesOutcome, database::Error> {
    pool.read(async move |connection| {
        let resolved_project = match &project {
            None => None,
            Some(filter) => {
                let Some(found) = crate::mcp::resolve_project_filter(connection, filter).await?
                else {
                    return Ok(ListSchedulesOutcome::ProjectNotFound);
                };
                Some(found)
            },
        };
        let window_start = connection.now().get();
        let window_end = window_start + time::Duration::days(i64::from(horizon.days()));
        let project_id = resolved_project.as_ref().map(|row| row.id);
        let schedule_page = database::queries::mcp_read::list_schedules_filtered(
            connection,
            project_id,
            capacity_unit.as_ref(),
            include_disabled,
            limit,
        )
        .await?;
        let schedules_truncated = schedule_page.more_after().is_some();
        let schedule_rows = schedule_page.into_rows();

        let slot_page = database::queries::mcp_read::list_upcoming_slots_filtered(
            connection,
            window_start,
            window_end,
            project_id,
            capacity_unit.as_ref(),
            include_cancelled,
            limit,
        )
        .await?;
        let slots_truncated = slot_page.more_after().is_some();
        let slot_rows = slot_page.into_rows();

        let project_refs: std::collections::BTreeMap<
            database::types::ProjectId,
            (database::types::Uuidv7, database::types::ProjectSlug),
        > = if let Some(found) = resolved_project {
            std::collections::BTreeMap::from([(found.id, (found.public_id, found.slug))])
        } else {
            let unique_ids: Vec<database::types::ProjectId> = schedule_rows
                .iter()
                .map(|row| row.project_id)
                .chain(slot_rows.iter().map(|row| row.project_id))
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            database::queries::mcp_read::get_project_refs_by_ids(connection, &unique_ids)
                .await?
                .into_iter()
                .map(|row| (row.id, (row.public_id, row.slug)))
                .collect()
        };

        let mut schedule_public_ids: std::collections::BTreeMap<
            database::types::ScheduleId,
            database::types::Uuidv7,
        > = schedule_rows.iter().map(|row| (row.id, row.public_id)).collect();
        let missing_schedule_ids: Vec<database::types::ScheduleId> = slot_rows
            .iter()
            .filter_map(|slot| slot.schedule_id)
            .filter(|id| !schedule_public_ids.contains_key(id))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        for row in
            database::queries::schedules::list_schedules_by_ids(connection, &missing_schedule_ids)
                .await?
        {
            schedule_public_ids.insert(row.id, row.public_id);
        }

        let run_ids: Vec<database::types::RunId> = slot_rows
            .iter()
            .filter_map(|slot| slot.run_id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let run_public_ids: std::collections::BTreeMap<
            database::types::RunId,
            database::types::Uuidv7,
        > = database::queries::mcp_read::get_run_public_ids_by_ids(connection, &run_ids)
            .await?
            .into_iter()
            .map(|row| (row.id, row.public_id))
            .collect();

        let schedule_ids: Vec<database::types::ScheduleId> =
            schedule_rows.iter().map(|row| row.id).collect();
        let mut last_runs =
            database::queries::schedules::list_last_runs_for_schedules(connection, &schedule_ids)
                .await?;

        let schedules = schedule_rows
            .into_iter()
            .map(|schedule| {
                let Some((project_public_id, project_slug)) =
                    project_refs.get(&schedule.project_id)
                else {
                    unreachable!("schedules.project_id references an existing project");
                };
                let last_run = last_runs.remove(&schedule.id);
                ScheduleSummary {
                    schedule,
                    project_public_id: *project_public_id,
                    project_slug: project_slug.clone(),
                    last_run,
                }
            })
            .collect();

        let upcoming_slots = slot_rows
            .into_iter()
            .map(|slot| {
                let Some((project_public_id, project_slug)) = project_refs.get(&slot.project_id)
                else {
                    unreachable!("slots.project_id references an existing project");
                };
                let schedule_public_id = slot.schedule_id.map(|schedule_id| {
                    let Some(&public_id) = schedule_public_ids.get(&schedule_id) else {
                        unreachable!("slots.schedule_id references an existing schedule");
                    };
                    public_id
                });
                let run_public_id = slot.run_id.map(|run_id| {
                    let Some(&public_id) = run_public_ids.get(&run_id) else {
                        unreachable!("slots.run_id references an existing run");
                    };
                    public_id
                });
                AgendaSlotSummary {
                    slot,
                    project_public_id: *project_public_id,
                    project_slug: project_slug.clone(),
                    schedule_public_id,
                    run_public_id,
                }
            })
            .collect();

        let mut ci_schedules = if capacity_unit.is_some() {
            Vec::new()
        } else {
            crate::ci_schedules::list_views_at_in_tx(connection, project_id, window_start).await?
        };
        let ci_schedules_max = usize::from(limit.get().get());
        let ci_schedules_truncated = ci_schedules.len() > ci_schedules_max;
        ci_schedules.truncate(ci_schedules_max);

        Ok(ListSchedulesOutcome::Listed {
            schedules,
            upcoming_slots,
            ci_schedules,
            window_start,
            window_end,
            schedules_truncated,
            slots_truncated,
            ci_schedules_truncated,
        })
    })
    .await
}

pub async fn list_fuzz_targets_and_runs(
    pool: &database::Pool,
    project: Option<crate::mcp::ProjectFilter>,
    include_disabled_targets: bool,
    before_job_id: Option<database::types::JobId>,
    limit: database::queries::mcp_read::PageLimit,
) -> Result<ListFuzzTargetsAndRunsOutcome, database::Error> {
    pool.read(async move |connection| {
        let project_id = match &project {
            None => None,
            Some(filter) => {
                let Some(found) = crate::mcp::resolve_project_filter(connection, filter).await?
                else {
                    return Ok(ListFuzzTargetsAndRunsOutcome::ProjectNotFound);
                };
                Some(found.id)
            },
        };
        let targets = database::queries::mcp_read::list_fuzz_targets_filtered(
            connection,
            project_id,
            include_disabled_targets,
            limit,
        )
        .await?;
        let (job_rows, next_before_job_id) =
            database::queries::mcp_read::list_jobs_by_kind_filtered(
                connection,
                database::types::JobKind::Fuzz,
                project_id,
                before_job_id,
                limit,
            )
            .await?;
        let mut targets_by_id: std::collections::BTreeMap<database::types::TargetId, String> =
            targets
                .iter()
                .map(|row| (row.target.id, row.target.name.clone().into_string()))
                .collect();
        let missing_target_ids: Vec<database::types::TargetId> = job_rows
            .iter()
            .filter_map(|row| row.job.target_id)
            .filter(|id| !targets_by_id.contains_key(id))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        for row in
            database::queries::mcp_read::list_target_names_by_ids(connection, &missing_target_ids)
                .await?
        {
            targets_by_id.insert(row.id, row.name.into_string());
        }

        let job_ids: Vec<database::types::JobId> = job_rows.iter().map(|row| row.job.id).collect();
        let artifacts =
            database::queries::fuzz::list_artifacts_for_jobs(connection, &job_ids).await?;
        let mut artifacts_by_job: std::collections::BTreeMap<
            database::types::JobId,
            Vec<&database::queries::runs::JobArtifactRow>,
        > = std::collections::BTreeMap::new();
        for artifact in &artifacts {
            artifacts_by_job.entry(artifact.job_id).or_default().push(artifact);
        }

        let recent_runs = job_rows
            .into_iter()
            .map(|row| {
                let job_arts = artifacts_by_job.get(&row.job.id).map_or(&[][..], Vec::as_slice);
                let (metrics, unacknowledged_crashes) =
                    extract_fuzz_metrics_with_unacked(&row.job, job_arts);
                let target_name = resolve_target_name(&row.job, &targets_by_id, "fuzz:");
                FuzzRunSummary {
                    job: row.job,
                    run_public_id: row.run_public_id,
                    head_sha: row.head_sha,
                    project_public_id: row.project_public_id,
                    project_slug: row.project_slug,
                    target_name,
                    metrics,
                    unacknowledged_crashes,
                }
            })
            .collect();

        let (crashes, _) = database::queries::mcp_read::list_unacknowledged_crashes(
            connection, project_id, None, limit,
        )
        .await?;

        let target_rows: Vec<database::queries::projects::TargetRow> =
            targets.iter().map(|row| row.target.clone()).collect();
        let admissibility =
            crate::batch::evaluate_targets_admissibility_for_projects(connection, &target_rows)
                .await?;

        Ok(ListFuzzTargetsAndRunsOutcome::Listed {
            targets,
            admissibility,
            recent_runs,
            crashes,
            next_before_job_id,
        })
    })
    .await
}

pub async fn list_mutation_runs(
    pool: &database::Pool,
    project: Option<crate::mcp::ProjectFilter>,
    before_job_id: Option<database::types::JobId>,
    limit: database::queries::mcp_read::PageLimit,
    survivors_per_run: SurvivorsPerRun,
) -> Result<ListMutationRunsOutcome, database::Error> {
    pool.read(async move |connection| {
        let project_id = match &project {
            None => None,
            Some(filter) => {
                let Some(found) = crate::mcp::resolve_project_filter(connection, filter).await?
                else {
                    return Ok(ListMutationRunsOutcome::ProjectNotFound);
                };
                Some(found.id)
            },
        };
        let (job_rows, next_before_job_id) =
            database::queries::mcp_read::list_jobs_by_kind_filtered(
                connection,
                database::types::JobKind::Mutation,
                project_id,
                before_job_id,
                limit,
            )
            .await?;
        let target_ids: Vec<database::types::TargetId> = job_rows
            .iter()
            .filter_map(|row| row.job.target_id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let targets_by_id: std::collections::BTreeMap<database::types::TargetId, String> =
            database::queries::mcp_read::list_target_names_by_ids(connection, &target_ids)
                .await?
                .into_iter()
                .map(|row| (row.id, row.name.into_string()))
                .collect();

        let cap = survivors_per_run.get();
        let mut remaining_report_bytes = MUTATION_REPORT_PAYLOAD_BYTES_PER_CALL_MAX;
        let mut runs = Vec::with_capacity(job_rows.len());
        for row in job_rows {
            let target_name = resolve_target_name(&row.job, &targets_by_id, "mutation:");
            let report = if row.job.state.is_terminal() && remaining_report_bytes > 0 {
                match crate::mutants::load_report_within(
                    connection,
                    &row.job,
                    remaining_report_bytes,
                )
                .await?
                {
                    Some((report, bytes_read)) => {
                        remaining_report_bytes = remaining_report_bytes.saturating_sub(bytes_read);
                        Some(report)
                    },
                    None => None,
                }
            } else {
                None
            };
            let total = json_u64(&row.job.summary_json, "total");
            let (
                killed,
                surviving,
                timeout,
                unviable,
                tested,
                baseline_failed,
                top_surviving_mutants,
                surviving_mutants_truncated,
            ) = if let Some(report) = report {
                let surviving_count = report.missed();
                let tested_count = report.total();
                let truncated = report.missed_mutants.len() > cap;
                let top = report.missed_mutants.into_iter().take(cap).collect();
                (
                    Some(report.caught),
                    Some(surviving_count),
                    Some(report.timeout),
                    Some(report.unviable),
                    Some(tested_count),
                    Some(report.baseline_failed),
                    top,
                    truncated,
                )
            } else {
                let surviving = json_u64(&row.job.summary_json, "missed");
                (
                    json_u64(&row.job.summary_json, "caught"),
                    surviving,
                    json_u64(&row.job.summary_json, "timeout"),
                    json_u64(&row.job.summary_json, "unviable"),
                    json_u64(&row.job.summary_json, "tested"),
                    row.job
                        .summary_json
                        .get("baseline_failed")
                        .and_then(serde_json::Value::as_bool),
                    Vec::new(),
                    surviving.is_some_and(|count| count > 0),
                )
            };
            assert!(top_surviving_mutants.len() <= cap);
            if !surviving_mutants_truncated && let Some(count) = surviving {
                let returned = u64::try_from(top_surviving_mutants.len())
                    .unwrap_or_else(|_| unreachable!("bounded by SURVIVORS_PER_RUN_MAX"));
                assert!(returned >= count);
            }
            let tool = crate::mutants::job_tool(&row.job);
            runs.push(MutationRunSummary {
                job: row.job,
                run_public_id: row.run_public_id,
                head_sha: row.head_sha,
                project_public_id: row.project_public_id,
                project_slug: row.project_slug,
                target_name,
                tool,
                killed,
                surviving,
                timeout,
                unviable,
                tested,
                total,
                baseline_failed,
                top_surviving_mutants,
                surviving_mutants_truncated,
            });
        }
        Ok(ListMutationRunsOutcome::Listed { runs, next_before_job_id })
    })
    .await
}

pub async fn list_insights(
    pool: &database::Pool,
    project: Option<crate::mcp::ProjectFilter>,
    state: Option<database::types::insights::InsightState>,
    before_id: Option<database::types::InsightId>,
    limit: database::queries::mcp_read::PageLimit,
) -> Result<ListInsightsOutcome, database::Error> {
    pool.read(async move |connection| {
        let found = match &project {
            None => None,
            Some(filter) => {
                let Some(found) = crate::mcp::resolve_project_filter(connection, filter).await?
                else {
                    return Ok(ListInsightsOutcome::ProjectNotFound);
                };
                Some(found.id)
            },
        };
        let of = match found {
            Some(project) => database::queries::mcp_read::InsightsOf::ProjectAndFleet(project),
            None => database::queries::mcp_read::InsightsOf::EveryProject,
        };
        let (insights, next_before_id) = database::queries::mcp_read::list_insights_filtered(
            connection, of, state, before_id, limit,
        )
        .await?;
        Ok(ListInsightsOutcome::Listed { insights, next_before_id })
    })
    .await
}

pub async fn get_project_observability(
    pool: &database::Pool,
    project: crate::mcp::ProjectFilter,
) -> Result<crate::observability::GetProjectObservabilityOutcome, database::Error> {
    let lookup = match project {
        crate::mcp::ProjectFilter::Id(id) => crate::observability::ProjectLookup::Id(id),
        crate::mcp::ProjectFilter::Slug(slug) => crate::observability::ProjectLookup::Slug(slug),
        crate::mcp::ProjectFilter::PublicId(id) => {
            crate::observability::ProjectLookup::PublicId(id)
        },
    };
    crate::observability::get_project_observability(pool, lookup).await
}
