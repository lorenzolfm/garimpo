use crate::Run as _;
use diesel::expression::SelectableHelper as _;
use diesel::expression_methods::BoolExpressionMethods as _;
use diesel::expression_methods::ExpressionMethods as _;
use diesel::expression_methods::NullableExpressionMethods as _;
use diesel::expression_methods::PgAnyJsonExpressionMethods as _;
use diesel::query_dsl::JoinOnDsl as _;
use diesel::query_dsl::QueryDsl as _;

pub const OFFER_MAX: std::time::Duration = std::time::Duration::from_secs(15);
pub const WARM_STORE_MAX_AGE: std::time::Duration = std::time::Duration::from_hours(24);
pub const PLACEMENT_NOTE_BYTES_MAX: usize = 512;

const FLEET_ACTIVE_JOBS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(8_192).unwrap();
const WARM_ROWS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(4_096).unwrap();
const FACT_JOBS_MAX: usize = 512;
const HELD_ROWS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(4_096).unwrap();

const _: () = assert!(!OFFER_MAX.is_zero());
const _: () = assert!(OFFER_MAX.as_secs() < crate::queries::ci_runs::LEASE_AGING_AFTER_SECONDS);

type ProjectJobKey = (crate::types::ProjectId, crate::types::JobName, crate::types::WorkerArch);
type SpecText = diesel::dsl::Nullable<
    diesel::dsl::RetrieveAsText<crate::schema::jobs::spec_json, &'static str>,
>;

#[derive(Debug, Clone, diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
pub(super) struct PlacementJob {
    pub(super) id: crate::types::JobId,
    pub(super) run_id: crate::types::RunId,
    #[diesel(select_expression = crate::schema::runs::project_id)]
    pub(super) project_id: crate::types::ProjectId,
    #[diesel(select_expression = crate::schema::runs::priority)]
    pub(super) priority: crate::types::ci::RunPriority,
    #[diesel(select_expression = crate::schema::runs::trigger_event)]
    pub(super) trigger_event: crate::types::RunTriggerEvent,
    pub(super) name: crate::types::JobName,
    pub(super) kind: crate::types::JobKind,
    pub(super) required_arch: crate::types::WorkerArch,
    pub(super) required_labels: crate::types::ci::Labels,
    pub(super) attempt: crate::types::NonNegativeSmallint,
    pub(super) lost_on_workers: Option<crate::types::ci::LostWorkers>,
    pub(super) avoid_worker_id: Option<crate::types::WorkerId>,
    pub(super) avoid_worker_until: Option<time::OffsetDateTime>,
    pub(super) offered_at: Option<time::OffsetDateTime>,
    pub(super) offered_to_worker_id: Option<crate::types::WorkerId>,
    #[diesel(
        select_expression = database_schema::sql_functions::slot_worker_name(
            crate::schema::jobs::run_id,
        ),
    )]
    pub(super) slot_worker: Option<String>,
    #[diesel(
        select_expression = diesel::dsl::exists(
            crate::schema::job_daemon_leases::table
                .filter(crate::schema::job_daemon_leases::project_id
                    .eq(crate::schema::runs::project_id))
                .filter(crate::schema::job_daemon_leases::job_name
                    .eq(crate::schema::jobs::name))
                .filter(crate::schema::job_daemon_leases::required_arch
                    .eq(crate::schema::jobs::required_arch))
                .filter(crate::schema::job_daemon_leases::killed_at.is_not_null())
        )
    )]
    has_daemon_kill: bool,
    #[diesel(
        select_expression = crate::schema::jobs::spec_json
            .retrieve_as_text(crate::queries::schedules::IDLE_SPEC_CAPACITY_UNIT_KEY)
            .nullable(),
        select_expression_type = SpecText,
    )]
    pub(super) idle_worker: Option<String>,
    pub(super) reuse_key: Option<crate::types::Sha256Digest>,
}

impl PlacementJob {
    fn key(&self) -> ProjectJobKey {
        (self.project_id, self.name.clone(), self.required_arch)
    }

    fn build_key(&self) -> Option<crate::types::Sha256Digest> {
        self.reuse_key.filter(|_| self.kind == crate::types::JobKind::NixBuild)
    }

    fn is_booked_elsewhere(&self, worker: &crate::queries::ci_workers::Worker) -> bool {
        is_booked_elsewhere(
            self.kind,
            self.slot_worker.as_deref(),
            self.idle_worker.as_deref(),
            worker,
        )
    }

    fn matches(&self, worker: &crate::queries::ci_workers::Worker) -> bool {
        !self.is_booked_elsewhere(worker) && self.matches_as(worker, false)
    }

    fn matches_as(&self, worker: &crate::queries::ci_workers::Worker, is_deploy: bool) -> bool {
        crate::queries::ci_runs::worker_matches_job(
            worker,
            self.kind,
            self.required_arch,
            &self.required_labels,
            is_deploy,
        )
    }

    fn avoided_worker(&self, now: time::OffsetDateTime) -> Option<crate::types::WorkerId> {
        self.avoid_worker_id.filter(|_| self.avoid_worker_until.is_some_and(|until| now < until))
    }

    fn prefers_fallback(&self, now: time::OffsetDateTime) -> bool {
        self.lost_on_workers.is_some() || self.avoided_worker(now).is_some()
    }

    fn offer_is_open(&self, now: time::OffsetDateTime) -> bool {
        self.offered_at.is_some_and(|offered_at| now - offered_at < OFFER_MAX)
    }
}

fn is_booked_elsewhere(
    kind: crate::types::JobKind,
    slot_worker: Option<&str>,
    idle_worker: Option<&str>,
    worker: &crate::queries::ci_workers::Worker,
) -> bool {
    let is_another = |booked: &str| booked != worker.name.as_str();
    kind.is_batch() && (slot_worker.is_some_and(is_another) || idle_worker.is_some_and(is_another))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CommitOrigin {
    project: crate::types::ProjectSlug,
    pusher: crate::types::CommitPusher,
    vouched_by_person: Option<crate::types::Tautology>,
}

impl CommitOrigin {
    fn is_accepted_by(&self, worker: &crate::queries::ci_workers::Worker) -> bool {
        worker.code_rule.accepts(&self.project, self.pusher, self.vouched_by_person)
    }
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_daemon_leases)]
struct DaemonKill {
    #[diesel(select_expression = crate::schema::jobs::id)]
    job_id: crate::types::JobId,
    worker_name: crate::types::WorkerName,
    limit_mib: crate::types::PositiveInteger,
}

impl DaemonKill {
    fn reason(&self) -> String {
        format!(
            "killed for memory on {} before (Nix daemon limit {} MiB)",
            self.worker_name.as_str(),
            *self.limit_mib
        )
    }
}

#[derive(Default)]
pub(super) struct JobSizes {
    kills: std::collections::BTreeMap<crate::types::JobId, DaemonKill>,
    expected: crate::queries::job_resources::MultiProjectExpectedSizes,
    prior_peaks: crate::queries::job_resources::JobPriorAttemptPeaks,
}

impl JobSizes {
    async fn load(
        connection: &mut crate::ReadConnection<'_>,
        jobs: &[&PlacementJob],
    ) -> Result<Self, crate::Error> {
        let mut sizes = Self::default();
        let keys: Vec<ProjectJobKey> = jobs
            .iter()
            .map(|job| job.key())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        for chunk in keys.chunks(crate::queries::job_resources::EXPECTED_SIZE_KEYS_BATCH_MAX) {
            sizes.expected.extend(
                crate::queries::job_resources::load_expected_sizes_multi_project(connection, chunk)
                    .await?,
            );
        }
        assert_eq!(sizes.expected.len(), keys.len());
        let retried: Vec<crate::types::JobId> =
            jobs.iter().filter(|job| *job.attempt > 0).map(|job| job.id).collect();
        for chunk in retried.chunks(crate::queries::job_resources::ATTEMPT_LOAD_CHUNK_MAX) {
            let loaded =
                crate::queries::job_resources::load_prior_attempt_peaks(connection, chunk).await?;
            for &id in chunk {
                sizes.prior_peaks.insert(id, loaded.get(&id).copied().unwrap_or((None, None)));
            }
        }
        let possible_kills: Vec<_> =
            jobs.iter().filter(|job| job.has_daemon_kill).map(|job| job.id).collect();
        for chunk in possible_kills.chunks(FACT_JOBS_MAX) {
            sizes.load_daemon_kills(connection, chunk).await?;
        }
        Ok(sizes)
    }

    async fn load_daemon_kills(
        &mut self,
        connection: &mut crate::ReadConnection<'_>,
        ids: &[crate::types::JobId],
    ) -> Result<(), crate::Error> {
        let limit = u16::try_from(ids.len())
            .unwrap_or_else(|_| unreachable!("a chunk holds at most FACT_JOBS_MAX jobs"));
        let cutoff = connection.now().get()
            - time::Duration::days(crate::queries::job_resources::EXPECTED_SIZE_LOOKBACK_DAYS);
        let kills: Vec<DaemonKill> = crate::schema::jobs::table
            .inner_join(crate::schema::runs::table)
            .inner_join(
                crate::schema::job_daemon_leases::table.on(
                    crate::schema::job_daemon_leases::project_id
                        .eq(crate::schema::runs::project_id)
                        .and(
                            crate::schema::job_daemon_leases::job_name
                                .eq(crate::schema::jobs::name),
                        )
                        .and(
                            crate::schema::job_daemon_leases::required_arch
                                .eq(crate::schema::jobs::required_arch),
                        ),
                ),
            )
            .filter(crate::schema::jobs::id.eq_any(ids))
            .filter(crate::schema::job_daemon_leases::killed_at.ge(cutoff))
            .filter(
                crate::schema::job_daemon_leases::shared
                    .eq(false)
                    .or(crate::schema::job_daemon_leases::job_id.eq(crate::schema::jobs::id)),
            )
            .distinct_on(crate::schema::jobs::id)
            .order((
                crate::schema::jobs::id,
                crate::schema::job_daemon_leases::limit_mib.desc(),
                crate::schema::job_daemon_leases::killed_at.desc(),
                crate::schema::job_daemon_leases::job_id.desc(),
            ))
            .select(DaemonKill::as_select())
            .load_at_most(connection, limit)
            .await?;
        for kill in kills {
            self.kills.insert(kill.job_id, kill);
        }
        Ok(())
    }

    fn expected(&self, job: &PlacementJob) -> crate::queries::job_resources::JobExpectedSize {
        let expected = self.expected.get(&job.key()).copied().unwrap_or_else(|| {
            unreachable!("job {} is sized, so its expected size is loaded", *job.id)
        });
        let limit = self.kills.get(&job.id).map(|kill| {
            u32::try_from(*kill.limit_mib).unwrap_or_else(|_| unreachable!("positive daemon limit"))
        });
        expected.apply_outgrowth(limit, None)
    }

    fn prior_peak(&self, job: &PlacementJob) -> (Option<u32>, Option<u32>) {
        if *job.attempt == 0 {
            return (None, None);
        }
        self.prior_peaks.get(&job.id).copied().unwrap_or_else(|| {
            unreachable!("job {} is sized, so its earlier attempts are loaded", *job.id)
        })
    }

    pub(super) fn on_budget(
        &self,
        job: &PlacementJob,
        budget: crate::queries::ci_workers::WorkerBudget,
        max_concurrency: crate::types::ci::MaxConcurrency,
    ) -> scheduler::PlacementHeadroom {
        let (memory_mib, cores_millicores) = self.expected(job).resolve_for_worker(
            budget,
            max_concurrency,
            Some(self.prior_peak(job)),
        );
        scheduler::PlacementHeadroom { memory_mib, cores_millicores }
    }

    fn on_fixed_slots(
        &self,
        job: &PlacementJob,
        unmeasured: scheduler::PlacementHeadroom,
    ) -> scheduler::PlacementHeadroom {
        let expected = self.expected(job);
        let (memory, cores) = self.prior_peak(job);
        scheduler::PlacementHeadroom {
            memory_mib: expected.memory.value_or(unmeasured.memory_mib).max(memory.unwrap_or(0)),
            cores_millicores: expected
                .cores
                .value_or(unmeasured.cores_millicores)
                .max(cores.unwrap_or(0)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum QueuePosition {
    Head,
    BehindHead,
}

impl QueuePosition {
    pub(super) const fn at(index: usize) -> Self {
        if index == 0 { Self::Head } else { Self::BehindHead }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SlotCores {
    free_millicores: u32,
    is_building: bool,
}

impl SlotCores {
    const fn have_room_for(self, cores_millicores: u32) -> bool {
        cores_millicores <= self.free_millicores || !self.is_building
    }

    const fn after(self, cores_millicores: u32) -> Self {
        Self {
            free_millicores: self.free_millicores.saturating_sub(cores_millicores),
            is_building: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BuildSeats {
    Fixed {
        free: usize,
        cores: SlotCores,
        unmeasured_cores: u32,
        live: Option<scheduler::PlacementHeadroom>,
        daemon_memory_free_mib: Option<u32>,
    },
    Budget {
        budget: crate::queries::ci_workers::WorkerBudget,
        free: scheduler::PlacementHeadroom,
        jobs_free: usize,
        idle: bool,
        above_floor: bool,
        hard_reserved: Option<crate::types::JobId>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BuildBlock {
    ReservedFor(crate::types::JobId),
    NoFreeSlot,
    BelowMemoryFloor,
    TooBig,
    NoCores,
    NoDaemonMemory,
    NeverFitsDaemon(crate::queries::ci_workers::NixDaemonMemory),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BatchBlock {
    NoBatchSlot,
    BelowMemoryFloor,
    UnknownRoom,
    UnknownSize,
    OverBudget(scheduler::PlacementHeadroom),
    NoFreeJob,
    NoRoom(scheduler::PlacementHeadroom),
}

struct Seat {
    worker: crate::queries::ci_workers::Worker,
    builds: BuildSeats,
    evals_free: usize,
    cached_builds_free: usize,
    batch_free: usize,
    rooted_nix_runs: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SeatMode {
    AsConfigured,
    FixedSlots,
}

fn without_unobserved(
    live: scheduler::PlacementHeadroom,
    reported_at: time::OffsetDateTime,
    active: &[crate::queries::ci_runs::ActiveJobRow],
) -> scheduler::PlacementHeadroom {
    active
        .iter()
        .filter(|job| {
            matches!(
                job.effective_lane(),
                crate::types::JobLeaseLane::Build | crate::types::JobLeaseLane::NixEval
            )
        })
        .map(|job| {
            job.footprint(
                crate::queries::job_resources::DEFAULT_EXPECTED_MEMORY_MIB,
                crate::queries::job_resources::DEFAULT_EXPECTED_CORES_MILLICORES,
                reported_at,
            )
        })
        .filter(|footprint| !footprint.observed_by_headroom)
        .fold(live, |left, footprint| {
            left.after(scheduler::PlacementHeadroom {
                memory_mib: footprint.expected_memory_mib,
                cores_millicores: footprint.expected_cores_millicores,
            })
        })
}

impl Seat {
    fn new(
        worker: crate::queries::ci_workers::Worker,
        active: &[crate::queries::ci_runs::ActiveJobRow],
        rooted_nix_runs: i32,
        mode: SeatMode,
        now: time::OffsetDateTime,
    ) -> Self {
        let in_lane = |lane| active.iter().filter(|job| job.effective_lane() == lane).count();
        let build_jobs = in_lane(crate::types::JobLeaseLane::Build);
        let has_owner_budget = worker.owner_budget.is_some();
        let budgeted_jobs =
            active.iter().filter(|job| job.counts_against_budget(has_owner_budget)).count();
        let slots = u16::try_from(worker.max_concurrency.get())
            .unwrap_or_else(|_| unreachable!("MaxConcurrency is positive"));
        let blocked = if in_lane(crate::types::JobLeaseLane::Batch) > 0 {
            worker.blocked_ci_slots.as_ref().map_or(0, |hold| usize::from(hold.slots().get()))
        } else {
            0
        };
        let fixed_limit = usize::from(slots).saturating_sub(blocked).max(1);
        let live = match worker.live_headroom(now) {
            crate::queries::ci_workers::LiveWorkerHeadroom::Fresh {
                headroom, reported_at, ..
            } => headroom.memory_available_mib().zip(headroom.cores_free_millicores()).map(
                |(memory, cores)| {
                    let live = scheduler::PlacementHeadroom {
                        memory_mib: u32::try_from(*memory)
                            .unwrap_or_else(|_| unreachable!("NonNegativeInteger fits u32")),
                        cores_millicores: u32::try_from(*cores)
                            .unwrap_or_else(|_| unreachable!("NonNegativeInteger fits u32")),
                    };
                    (live, reported_at)
                },
            ),
            crate::queries::ci_workers::LiveWorkerHeadroom::Unknown
            | crate::queries::ci_workers::LiveWorkerHeadroom::Stale { .. } => None,
        };
        let builds = match (*worker.scheduling, live) {
            (
                crate::queries::ci_workers::WorkerScheduling::Budget { budget, reservation },
                Some((live, reported_at)),
            ) if mode == SeatMode::AsConfigured
                && worker.supports_budget_leasing
                && !worker.labels.reserve_for_deploys() =>
            {
                let budget = budget.within_nix_daemon(worker.nix_daemon_memory);
                let footprints: Vec<_> = active
                    .iter()
                    .filter(|job| job.counts_against_budget(has_owner_budget))
                    .map(|job| {
                        job.footprint(
                            budget.default_slot_memory_mib(worker.max_concurrency),
                            budget.default_slot_cores_millicores(worker.max_concurrency),
                            reported_at,
                        )
                    })
                    .collect();
                let max_jobs = usize::from(budget.max_jobs_u16());
                let cap = if blocked > 0 { max_jobs.min(fixed_limit) } else { max_jobs };
                BuildSeats::Budget {
                    budget,
                    free: crate::queries::ci_runs::budget_free(budget, live, &footprints),
                    jobs_free: cap.saturating_sub(budgeted_jobs),
                    idle: footprints.is_empty(),
                    above_floor: live.memory_mib >= budget.memory_floor_mib_u32(),
                    hard_reserved: reservation
                        .filter(|_| crate::queries::ci_runs::is_hard_reservation(reservation))
                        .map(|reservation| reservation.job_id),
                }
            },
            (scheduling, live) => {
                let all_cores = match scheduling {
                    crate::queries::ci_workers::WorkerScheduling::Budget { budget, .. } => {
                        budget.cores_millicores_u32()
                    },
                    crate::queries::ci_workers::WorkerScheduling::FixedSlots { .. } => {
                        worker.hardware.cores_millicores()
                    },
                };
                let slot_share =
                    crate::queries::ci_workers::worker_default_slot_share(all_cores, slots);
                let unmeasured_cores = slot_share
                    .min(crate::queries::job_resources::DEFAULT_EXPECTED_CORES_MILLICORES);
                let reserved = active
                    .iter()
                    .map(|job| job.reserved_cores_millicores(unmeasured_cores))
                    .fold(0, u32::saturating_add);
                BuildSeats::Fixed {
                    free: fixed_limit.saturating_sub(build_jobs),
                    cores: SlotCores {
                        free_millicores: all_cores.saturating_sub(reserved),
                        is_building: build_jobs > 0,
                    },
                    unmeasured_cores,
                    daemon_memory_free_mib: worker.nix_daemon_memory.map(|daemon| {
                        let default_mib = daemon.default_slot_memory_mib(worker.max_concurrency);
                        active
                            .iter()
                            .filter(|job| job.effective_lane() == crate::types::JobLeaseLane::Build)
                            .map(|job| job.leased_memory_mib(default_mib))
                            .fold(daemon.room_mib(), u32::saturating_sub)
                    }),
                    live: live
                        .map(|(live, reported_at)| without_unobserved(live, reported_at, active)),
                }
            },
        };
        Self {
            builds,
            evals_free: crate::queries::ci_runs::NIX_EVAL_CONCURRENCY_MAX
                .saturating_sub(in_lane(crate::types::JobLeaseLane::NixEval)),
            cached_builds_free: crate::queries::ci_runs::NIX_CACHED_BUILD_CONCURRENCY_MAX
                .saturating_sub(in_lane(crate::types::JobLeaseLane::CachedBuild)),
            batch_free: crate::queries::ci_runs::BATCH_CONCURRENCY_MAX
                .saturating_sub(in_lane(crate::types::JobLeaseLane::Batch)),
            rooted_nix_runs,
            worker,
        }
    }

    fn takes_ci_jobs(&self) -> bool {
        self.worker.lifecycle.is_schedulable() && !self.worker.labels.reserve_for_deploys()
    }

    fn left(&self) -> Option<scheduler::PlacementHeadroom> {
        match self.builds {
            BuildSeats::Fixed { live, daemon_memory_free_mib, .. } => {
                live.map(|live| scheduler::PlacementHeadroom {
                    memory_mib: live.memory_mib.min(daemon_memory_free_mib.unwrap_or(u32::MAX)),
                    ..live
                })
            },
            BuildSeats::Budget { free, .. } => Some(free),
        }
    }

    fn size(
        &self,
        job: &PlacementJob,
        lane: crate::types::JobLeaseLane,
        sizes: &JobSizes,
    ) -> scheduler::PlacementHeadroom {
        if lane == crate::types::JobLeaseLane::CachedBuild {
            return scheduler::PlacementHeadroom { memory_mib: 0, cores_millicores: 0 };
        }
        match self.builds {
            BuildSeats::Fixed { unmeasured_cores, .. } => {
                let unmeasured_memory_mib =
                    self.worker.nix_daemon_memory.map_or(
                        crate::queries::job_resources::DEFAULT_EXPECTED_MEMORY_MIB,
                        |daemon| daemon.default_slot_memory_mib(self.worker.max_concurrency),
                    );
                sizes.on_fixed_slots(
                    job,
                    scheduler::PlacementHeadroom {
                        memory_mib: unmeasured_memory_mib,
                        cores_millicores: unmeasured_cores,
                    },
                )
            },
            BuildSeats::Budget { budget, .. } => {
                sizes.on_budget(job, budget, self.worker.max_concurrency)
            },
        }
    }

    fn has_open_room(
        &self,
        job: &PlacementJob,
        lane: crate::types::JobLeaseLane,
        size: scheduler::PlacementHeadroom,
    ) -> bool {
        let is_kept_for_another = lane == crate::types::JobLeaseLane::Build
            && matches!(
                self.builds,
                BuildSeats::Budget { hard_reserved: Some(reserved), .. } if reserved != job.id
            );
        !is_kept_for_another && self.has_room(job, lane, size, QueuePosition::Head)
    }

    fn has_room(
        &self,
        job: &PlacementJob,
        lane: crate::types::JobLeaseLane,
        size: scheduler::PlacementHeadroom,
        position: QueuePosition,
    ) -> bool {
        match lane {
            crate::types::JobLeaseLane::NixEval => {
                self.evals_free > 0
                    && self.rooted_nix_runs
                        < crate::queries::ci_runs::nix_rooted_runs_limit_sql(
                            job.trigger_event,
                            job.priority,
                        )
            },
            crate::types::JobLeaseLane::CachedBuild => self.cached_builds_free > 0,
            crate::types::JobLeaseLane::Batch => false,
            crate::types::JobLeaseLane::Build => match self.builds {
                BuildSeats::Fixed { free, cores, .. } => {
                    free > 0
                        && self.has_daemon_memory(lane, size)
                        && cores.have_room_for(size.cores_millicores)
                },
                BuildSeats::Budget { budget, free, jobs_free, idle, above_floor, .. } => {
                    let oversized = size.memory_mib > budget.memory_mib_u32()
                        || size.cores_millicores > budget.cores_millicores_u32();
                    let can_run_alone = oversized
                        && self.outgrown_daemon(lane, size).is_none()
                        && idle
                        && position == QueuePosition::Head
                        && self.worker.runs_oversized_jobs_alone();
                    jobs_free > 0 && above_floor && (free.fits(size) || can_run_alone)
                },
            },
        }
    }

    fn has_daemon_memory(
        &self,
        lane: crate::types::JobLeaseLane,
        size: scheduler::PlacementHeadroom,
    ) -> bool {
        match self.builds {
            BuildSeats::Fixed { daemon_memory_free_mib: Some(free), .. } => {
                lane != crate::types::JobLeaseLane::Build || size.memory_mib <= free
            },
            BuildSeats::Fixed { daemon_memory_free_mib: None, .. } | BuildSeats::Budget { .. } => {
                true
            },
        }
    }

    fn outgrown_daemon(
        &self,
        lane: crate::types::JobLeaseLane,
        size: scheduler::PlacementHeadroom,
    ) -> Option<crate::queries::ci_workers::NixDaemonMemory> {
        self.worker.nix_daemon_memory.filter(|daemon| {
            lane == crate::types::JobLeaseLane::Build && size.memory_mib > daemon.room_mib()
        })
    }

    fn build_block(&self, job: &PlacementJob, size: scheduler::PlacementHeadroom) -> BuildBlock {
        assert!(!self.has_open_room(job, crate::types::JobLeaseLane::Build, size));
        if let Some(daemon) = self.outgrown_daemon(crate::types::JobLeaseLane::Build, size) {
            return BuildBlock::NeverFitsDaemon(daemon);
        }
        match self.builds {
            BuildSeats::Budget { hard_reserved: Some(job_id), .. } if job_id != job.id => {
                BuildBlock::ReservedFor(job_id)
            },
            BuildSeats::Fixed { free: 0, .. } | BuildSeats::Budget { jobs_free: 0, .. } => {
                BuildBlock::NoFreeSlot
            },
            BuildSeats::Fixed { .. }
                if self.has_daemon_memory(crate::types::JobLeaseLane::Build, size) =>
            {
                BuildBlock::NoCores
            },
            BuildSeats::Fixed { .. } => BuildBlock::NoDaemonMemory,
            BuildSeats::Budget { above_floor: false, .. } => BuildBlock::BelowMemoryFloor,
            BuildSeats::Budget { .. } => BuildBlock::TooBig,
        }
    }

    const fn has_free_build_slot(&self) -> bool {
        match self.builds {
            BuildSeats::Fixed { free, .. } => free > 0,
            BuildSeats::Budget { jobs_free, .. } => jobs_free > 0,
        }
    }

    fn batch_block(&self, size: Option<scheduler::PlacementHeadroom>) -> Option<BatchBlock> {
        if self.batch_free == 0 {
            return Some(BatchBlock::NoBatchSlot);
        }
        let has_owner_budget = self.worker.owner_budget.is_some();
        let BuildSeats::Budget { budget, free, jobs_free, above_floor, .. } = self.builds else {
            return has_owner_budget.then_some(BatchBlock::UnknownRoom);
        };
        if !has_owner_budget {
            return (!above_floor).then_some(BatchBlock::BelowMemoryFloor);
        }
        let Some(size) = size else {
            return Some(BatchBlock::UnknownSize);
        };
        if size.memory_mib > budget.memory_mib_u32()
            || size.cores_millicores > budget.cores_millicores_u32()
        {
            return Some(BatchBlock::OverBudget(size));
        }
        if !above_floor {
            return Some(BatchBlock::BelowMemoryFloor);
        }
        if jobs_free == 0 {
            return Some(BatchBlock::NoFreeJob);
        }
        (!free.fits(size)).then_some(BatchBlock::NoRoom(size))
    }

    fn never_fits(
        &self,
        lane: crate::types::JobLeaseLane,
        size: scheduler::PlacementHeadroom,
    ) -> bool {
        if self.outgrown_daemon(lane, size).is_some() {
            return true;
        }
        let BuildSeats::Budget { budget, .. } = self.builds else {
            return false;
        };
        lane == crate::types::JobLeaseLane::Build
            && !self.worker.runs_oversized_jobs_alone()
            && (size.memory_mib > budget.memory_mib_u32()
                || size.cores_millicores > budget.cores_millicores_u32())
    }

    fn place(&mut self, lane: crate::types::JobLeaseLane, size: scheduler::PlacementHeadroom) {
        match lane {
            crate::types::JobLeaseLane::NixEval => {
                assert!(self.evals_free > 0);
                self.evals_free -= 1;
            },
            crate::types::JobLeaseLane::CachedBuild => {
                assert!(self.cached_builds_free > 0);
                self.cached_builds_free -= 1;
            },
            crate::types::JobLeaseLane::Batch => unreachable!("batch jobs are never offered"),
            crate::types::JobLeaseLane::Build => match &mut self.builds {
                BuildSeats::Fixed { free, cores, daemon_memory_free_mib, .. } => {
                    assert!(*free > 0);
                    *free -= 1;
                    *cores = cores.after(size.cores_millicores);
                    if let Some(left) = daemon_memory_free_mib {
                        assert!(size.memory_mib <= *left);
                        *left -= size.memory_mib;
                    }
                },
                BuildSeats::Budget { jobs_free, idle, .. } => {
                    assert!(*jobs_free > 0);
                    *jobs_free -= 1;
                    *idle = false;
                },
            },
        }
        match &mut self.builds {
            BuildSeats::Fixed { live, .. } => *live = live.map(|left| left.after(size)),
            BuildSeats::Budget { free, .. } => *free = free.after(size),
        }
    }

    fn owner_present(&self) -> bool {
        self.worker
            .headroom
            .as_ref()
            .is_some_and(|stored| stored.headroom.owner_active() == Some(true))
    }

    fn rank(
        &self,
        size: scheduler::PlacementHeadroom,
        store_state: StoreState,
    ) -> scheduler::PlacementRank {
        let warm_store = store_state != StoreState::Cold;
        scheduler::PlacementRank {
            built: store_state == StoreState::Built,
            score: self.left().map(|left| {
                scheduler::PlacementScore::new(left.after(size), self.owner_present(), warm_store)
            }),
            fallback: self.worker.fallback,
        }
    }
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::runs)]
struct RunOriginRow {
    id: crate::types::RunId,
    #[diesel(select_expression = crate::schema::projects::slug)]
    project: crate::types::ProjectSlug,
    #[diesel(select_expression = crate::schema::commit_pushes::pusher.nullable())]
    pusher: Option<crate::types::CommitPusher>,
    vouched_by_person: Option<crate::types::Tautology>,
}

type CommitOrigins = std::collections::BTreeMap<crate::types::RunId, CommitOrigin>;

async fn load_origins(
    connection: &mut crate::ReadConnection<'_>,
    runs: &std::collections::BTreeSet<crate::types::RunId>,
) -> Result<CommitOrigins, crate::Error> {
    let runs: Vec<crate::types::RunId> = runs.iter().copied().collect();
    let mut origins = CommitOrigins::new();
    for chunk in runs.chunks(FACT_JOBS_MAX) {
        let runs_max = u16::try_from(chunk.len())
            .unwrap_or_else(|_| unreachable!("a chunk holds at most FACT_JOBS_MAX runs"));
        let rows: Vec<RunOriginRow> = crate::schema::runs::table
            .inner_join(
                crate::schema::projects::table
                    .on(crate::schema::projects::id.eq(crate::schema::runs::project_id)),
            )
            .left_join(
                crate::schema::commit_pushes::table.on(crate::schema::commit_pushes::project_id
                    .eq(crate::schema::runs::project_id)
                    .and(crate::schema::commit_pushes::head_sha.eq(crate::schema::runs::head_sha))),
            )
            .filter(crate::schema::runs::id.eq_any(chunk))
            .select(RunOriginRow::as_select())
            .load_at_most(connection, runs_max)
            .await?;
        origins.extend(rows.into_iter().map(|row| {
            let origin = CommitOrigin {
                project: row.project,
                pusher: row.pusher.unwrap_or(crate::types::CommitPusher::Unknown),
                vouched_by_person: row.vouched_by_person,
            };
            (row.id, origin)
        }));
    }
    Ok(origins)
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct RunEvaluatorRow {
    run_id: crate::types::RunId,
    #[diesel(select_expression = crate::schema::jobs::worker_id.assume_not_null())]
    worker_id: crate::types::WorkerId,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_attempt_resources)]
struct RecentSuccessRow {
    project_id: crate::types::ProjectId,
    job_name: crate::types::JobName,
    required_arch: crate::types::WorkerArch,
    worker_id: crate::types::WorkerId,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::job_worker_gate_releases)]
struct HeldRow {
    job_id: crate::types::JobId,
    worker_id: crate::types::WorkerId,
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct BuiltRow {
    #[diesel(select_expression = crate::schema::jobs::reuse_key.assume_not_null())]
    reuse_key: crate::types::Sha256Digest,
    #[diesel(select_expression = crate::schema::job_attempt_resources::worker_id)]
    worker_id: crate::types::WorkerId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StoreState {
    Cold,
    Warm,
    Built,
}

impl StoreState {
    const fn note(self) -> &'static str {
        match self {
            Self::Cold => "",
            Self::Warm => ", warm store",
            Self::Built => ", already built it",
        }
    }
}

#[derive(Default)]
struct JobFacts {
    origins: CommitOrigins,
    held: std::collections::BTreeSet<(crate::types::JobId, crate::types::WorkerId)>,
    evaluated: std::collections::BTreeSet<(crate::types::RunId, crate::types::WorkerId)>,
    finished: std::collections::BTreeSet<(ProjectJobKey, crate::types::WorkerId)>,
    built: std::collections::BTreeSet<(crate::types::Sha256Digest, crate::types::WorkerId)>,
}

impl JobFacts {
    async fn load(
        connection: &mut crate::ReadConnection<'_>,
        jobs: &[&PlacementJob],
    ) -> Result<Self, crate::Error> {
        let runs = jobs.iter().map(|job| job.run_id).collect();
        let mut facts = Self { origins: load_origins(connection, &runs).await?, ..Self::default() };
        for chunk in jobs.chunks(FACT_JOBS_MAX) {
            let job_ids: Vec<crate::types::JobId> = chunk.iter().map(|job| job.id).collect();
            let held: Vec<HeldRow> = crate::schema::job_worker_gate_releases::table
                .filter(crate::schema::job_worker_gate_releases::job_id.eq_any(&job_ids))
                .filter(crate::queries::ci_runs::hold_applies(connection.now().get()))
                .select(HeldRow::as_select())
                .load_up_to(connection, HELD_ROWS_MAX)
                .await?;
            facts.held.extend(held.into_iter().map(|row| (row.job_id, row.worker_id)));
        }
        Ok(facts)
    }

    async fn load_warm_stores(
        &mut self,
        connection: &mut crate::ReadConnection<'_>,
        jobs: &[&PlacementJob],
    ) -> Result<(), crate::Error> {
        assert!(jobs.len() <= FACT_JOBS_MAX);
        let run_ids: Vec<crate::types::RunId> = jobs.iter().map(|job| job.run_id).collect();
        let evaluated: Vec<RunEvaluatorRow> = crate::schema::jobs::table
            .filter(crate::schema::jobs::run_id.eq_any(&run_ids))
            .filter(crate::schema::jobs::kind.eq(crate::types::JobKind::NixEval))
            .filter(crate::schema::jobs::state.eq(crate::types::JobState::Succeeded))
            .filter(crate::schema::jobs::worker_id.is_not_null())
            .select(RunEvaluatorRow::as_select())
            .load_up_to(connection, WARM_ROWS_MAX)
            .await?;
        self.evaluated.extend(evaluated.into_iter().map(|row| (row.run_id, row.worker_id)));
        let project_ids: Vec<crate::types::ProjectId> =
            jobs.iter().map(|job| job.project_id).collect();
        let names: Vec<&crate::types::JobName> = jobs.iter().map(|job| &job.name).collect();
        let since = connection.now().get() - WARM_STORE_MAX_AGE;
        let finished: Vec<RecentSuccessRow> = crate::schema::job_attempt_resources::table
            .filter(crate::schema::job_attempt_resources::project_id.eq_any(&project_ids))
            .filter(crate::schema::job_attempt_resources::job_name.eq_any(&names))
            .filter(
                crate::schema::job_attempt_resources::outcome.eq(crate::types::JobState::Succeeded),
            )
            .filter(crate::schema::job_attempt_resources::recorded_at.ge(since))
            .select(RecentSuccessRow::as_select())
            .distinct()
            .load_up_to(connection, WARM_ROWS_MAX)
            .await?;
        self.finished.extend(
            finished
                .into_iter()
                .map(|row| ((row.project_id, row.job_name, row.required_arch), row.worker_id)),
        );
        let build_keys: Vec<crate::types::Sha256Digest> =
            jobs.iter().filter_map(|job| job.build_key()).collect();
        let built: Vec<BuiltRow> = crate::schema::jobs::table
            .inner_join(crate::schema::job_attempt_resources::table)
            .filter(crate::schema::jobs::reuse_key.eq_any(&build_keys))
            .filter(crate::schema::jobs::kind.eq(crate::types::JobKind::NixBuild))
            .filter(
                crate::schema::job_attempt_resources::outcome.eq(crate::types::JobState::Succeeded),
            )
            .filter(crate::schema::job_attempt_resources::recorded_at.ge(since))
            .select(BuiltRow::as_select())
            .distinct()
            .load_up_to(connection, WARM_ROWS_MAX)
            .await?;
        self.built.extend(built.into_iter().map(|row| (row.reuse_key, row.worker_id)));
        Ok(())
    }

    fn origin(&self, job: &PlacementJob) -> &CommitOrigin {
        self.origins
            .get(&job.run_id)
            .unwrap_or_else(|| unreachable!("origins are loaded for the run of every judged job"))
    }

    fn accepts(&self, worker: &crate::queries::ci_workers::Worker, job: &PlacementJob) -> bool {
        self.origin(job).is_accepted_by(worker)
    }

    fn is_held(&self, worker: &crate::queries::ci_workers::Worker, job: &PlacementJob) -> bool {
        self.held.contains(&(job.id, worker.id))
    }

    fn store_state(
        &self,
        worker: &crate::queries::ci_workers::Worker,
        job: &PlacementJob,
    ) -> StoreState {
        if job.build_key().is_some_and(|key| self.built.contains(&(key, worker.id))) {
            StoreState::Built
        } else if self.evaluated.contains(&(job.run_id, worker.id))
            || self.finished.contains(&(job.key(), worker.id))
        {
            StoreState::Warm
        } else {
            StoreState::Cold
        }
    }
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::workers)]
struct RootedRunsRow {
    id: crate::types::WorkerId,
    #[diesel(
        select_expression =
            database_schema::sql_functions::worker_rooted_nix_runs(crate::schema::workers::id),
        select_expression_type =
            database_schema::sql_functions::worker_rooted_nix_runs<crate::schema::workers::id>,
    )]
    rooted_nix_runs: i32,
}

async fn load_seats(
    connection: &mut crate::ReadConnection<'_>,
    workers: Vec<crate::queries::ci_workers::Worker>,
    has_evals: bool,
) -> Result<Vec<Seat>, crate::Error> {
    let now = connection.now().get();
    let ids: Vec<crate::types::WorkerId> = workers.iter().map(|worker| worker.id).collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut active: std::collections::BTreeMap<
        crate::types::WorkerId,
        Vec<crate::queries::ci_runs::ActiveJobRow>,
    > = std::collections::BTreeMap::new();
    for row in
        crate::queries::ci_runs::load_active_jobs(connection, &ids, FLEET_ACTIVE_JOBS_MAX).await?
    {
        if let Some(worker_id) = row.worker_id {
            active.entry(worker_id).or_default().push(row);
        }
    }
    let rooted: std::collections::BTreeMap<crate::types::WorkerId, i32> = if has_evals {
        let max = u16::try_from(ids.len())
            .unwrap_or_else(|_| unreachable!("the fleet is at most ACTIVE_BATCH_WORKERS_MAX"));
        crate::schema::workers::table
            .filter(crate::schema::workers::id.eq_any(&ids))
            .select(RootedRunsRow::as_select())
            .load_at_most(connection, max)
            .await?
            .into_iter()
            .map(|row: RootedRunsRow| (row.id, row.rooted_nix_runs))
            .collect()
    } else {
        std::collections::BTreeMap::new()
    };
    Ok(workers
        .into_iter()
        .map(|worker| {
            let jobs = active.get(&worker.id).map_or(&[][..], Vec::as_slice);
            let rooted_nix_runs = rooted.get(&worker.id).copied().unwrap_or(0);
            Seat::new(worker, jobs, rooted_nix_runs, SeatMode::AsConfigured, now)
        })
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AskedBy {
    Budget,
    FixedSlots,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RequestLane {
    ByKind,
    Only(crate::types::JobLeaseLane),
}

impl RequestLane {
    const fn reserves_cores(self) -> bool {
        matches!(
            self,
            Self::Only(crate::types::JobLeaseLane::Build | crate::types::JobLeaseLane::NixEval)
        )
    }

    const fn waits_for_cores(self) -> bool {
        matches!(self, Self::Only(crate::types::JobLeaseLane::Build))
    }

    const fn of(self, kind: crate::types::JobKind) -> crate::types::JobLeaseLane {
        match self {
            Self::Only(lane) => lane,
            Self::ByKind => match kind {
                crate::types::JobKind::NixEval => crate::types::JobLeaseLane::NixEval,
                crate::types::JobKind::NixBuild
                | crate::types::JobKind::Step
                | crate::types::JobKind::Fuzz
                | crate::types::JobKind::Mutation => crate::types::JobLeaseLane::Build,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Verdict {
    Take(crate::types::NonEmptyText),
    NoRoom,
    NeverFits,
    Offer,
}

pub(super) fn note(text: String) -> crate::types::NonEmptyText {
    assert!(text.len() <= PLACEMENT_NOTE_BYTES_MAX, "a placement note names at most two workers");
    crate::types::NonEmptyText::try_from(text)
        .unwrap_or_else(|_| unreachable!("a placement note is never empty"))
}

pub(super) struct Round {
    asker: Seat,
    peers: Vec<Seat>,
    lane: RequestLane,
    facts: JobFacts,
    pub(super) sizes: JobSizes,
    offers: Vec<(crate::types::JobId, crate::types::WorkerId)>,
    recorded_offers: usize,
    now: time::OffsetDateTime,
}

impl Round {
    pub(super) async fn load(
        connection: &mut crate::ReadConnection<'_>,
        asker: crate::types::WorkerId,
        asker_active: &[crate::queries::ci_runs::ActiveJobRow],
        lane: RequestLane,
        asked_by: AskedBy,
        jobs: &[&PlacementJob],
    ) -> Result<Self, crate::Error> {
        assert_ne!(jobs.len(), 0);
        let now = connection.now().get();
        let mut workers = crate::queries::ci_workers::list_non_revoked_workers(connection).await?;
        let position = workers
            .iter()
            .position(|worker| worker.id == asker)
            .unwrap_or_else(|| unreachable!("the asking worker is locked and not revoked"));
        let by_budget = asked_by == AskedBy::Budget;
        let mode = if by_budget { SeatMode::AsConfigured } else { SeatMode::FixedSlots };
        let asker = Seat::new(workers.swap_remove(position), asker_active, 0, mode, now);
        assert_eq!(by_budget, matches!(asker.builds, BuildSeats::Budget { .. }));
        workers.retain(|worker| {
            worker.lifecycle.is_schedulable() && jobs.iter().any(|job| job.matches(worker))
        });
        let (peers, facts) = if workers.is_empty() {
            (Vec::new(), JobFacts::default())
        } else {
            let has_evals =
                jobs.iter().any(|job| lane.of(job.kind) == crate::types::JobLeaseLane::NixEval);
            let peers = load_seats(connection, workers, has_evals).await?;
            let mut facts = JobFacts::load(connection, jobs).await?;
            facts.load_warm_stores(connection, jobs).await?;
            (peers, facts)
        };
        let mut round = Self {
            asker,
            peers,
            lane,
            facts,
            sizes: JobSizes::default(),
            offers: Vec::new(),
            recorded_offers: 0,
            now,
        };
        let needs_build_sizes = jobs.iter().any(|job| {
            lane.of(job.kind) == crate::types::JobLeaseLane::Build
                && (round.asker.worker.nix_daemon_memory.is_some() || job.has_daemon_kill)
        });
        if lane.reserves_cores()
            || needs_build_sizes
            || jobs.iter().any(|job| round.peers.iter().any(|seat| round.is_able_peer(seat, job)))
        {
            round.sizes = JobSizes::load(connection, jobs).await?;
        }
        Ok(round)
    }

    fn is_limited_by_daemon(&self, lane: crate::types::JobLeaseLane) -> bool {
        lane == crate::types::JobLeaseLane::Build
            && matches!(
                self.asker.builds,
                BuildSeats::Fixed { daemon_memory_free_mib: Some(_), .. }
            )
    }

    pub(super) fn daemon_share(&self, job: &PlacementJob) -> Option<scheduler::PlacementHeadroom> {
        let lane = self.lane.of(job.kind);
        self.is_limited_by_daemon(lane).then(|| self.asker.size(job, lane, &self.sizes))
    }

    pub(super) fn asker_lacks_cores(&self, job: &PlacementJob) -> bool {
        match self.asker.builds {
            BuildSeats::Fixed { cores, .. } => {
                self.lane.waits_for_cores()
                    && !cores.have_room_for(self.asker_size(job).cores_millicores)
            },
            BuildSeats::Budget { .. } => unreachable!("only fixed slots reserve cores by slot"),
        }
    }

    pub(super) fn asker_size(&self, job: &PlacementJob) -> scheduler::PlacementHeadroom {
        assert!(self.lane.reserves_cores());
        self.asker.size(job, self.lane.of(job.kind), &self.sizes)
    }

    pub(super) fn was_offered(&self, job: crate::types::JobId) -> bool {
        self.offers.iter().any(|&(offered, _)| offered == job)
    }

    fn is_able_peer(&self, seat: &Seat, job: &PlacementJob) -> bool {
        assert_ne!(seat.worker.id, self.asker.worker.id);
        let keeps_fallback =
            !(self.asker.worker.fallback && job.prefers_fallback(self.now)) || seat.worker.fallback;
        keeps_fallback
            && job.avoided_worker(self.now) != Some(seat.worker.id)
            && seat.takes_ci_jobs()
            && job.matches(&seat.worker)
            && self.facts.accepts(&seat.worker, job)
            && !self.facts.is_held(&seat.worker, job)
    }

    pub(super) fn judge(
        &mut self,
        job: &PlacementJob,
        queued_at: time::OffsetDateTime,
        position: QueuePosition,
    ) -> Verdict {
        assert!(
            self.peers.is_empty() || self.facts.accepts(&self.asker.worker, job),
            "worker {} was asked about job {}, whose commit it refuses",
            *self.asker.worker.id,
            *job.id,
        );
        let has_open_slot =
            !self.lane.waits_for_cores() && !self.is_limited_by_daemon(self.lane.of(job.kind));
        let has_able_peer = self.peers.iter().any(|seat| self.is_able_peer(seat, job));
        let verdict = if !has_able_peer && has_open_slot {
            Verdict::Take(note("only able worker online".to_owned()))
        } else {
            self.decide(job, queued_at, position, has_able_peer)
        };
        if let Verdict::Take(reason) = &verdict
            && self.lane.of(job.kind) == crate::types::JobLeaseLane::Build
            && let Some(kill) = self.sizes.kills.get(&job.id)
        {
            return Verdict::Take(note(format!("{}, {}", &**reason, kill.reason())));
        }
        verdict
    }

    fn decide(
        &mut self,
        job: &PlacementJob,
        queued_at: time::OffsetDateTime,
        position: QueuePosition,
        has_able_peer: bool,
    ) -> Verdict {
        let lane = self.lane.of(job.kind);
        let size = self.asker.size(job, lane, &self.sizes);
        let asker_has_room = if self.lane.waits_for_cores() {
            self.asker.has_room(job, lane, size, position)
        } else {
            self.asker.has_daemon_memory(lane, size)
        };
        let never_fits = self.asker.never_fits(lane, size);
        assert!(!(asker_has_room && never_fits));
        let take = |text: String| {
            if asker_has_room {
                Verdict::Take(note(text))
            } else if never_fits {
                Verdict::NeverFits
            } else {
                Verdict::NoRoom
            }
        };
        if !has_able_peer {
            return take("only able worker online".to_owned());
        }
        if queued_at < self.now - crate::queries::ci_runs::LEASE_AGING_AFTER {
            return take(format!(
                "waited over {} min, so the first able worker took it",
                crate::queries::ci_runs::LEASE_AGING_AFTER.whole_minutes(),
            ));
        }
        if job.offered_at.is_some() && !job.offer_is_open(self.now) {
            if job.offered_to_worker_id == Some(self.asker.worker.id) {
                return take("best score when it was offered to this worker".to_owned());
            }
            let peer = self
                .peers
                .iter()
                .find(|seat| Some(seat.worker.id) == job.offered_to_worker_id)
                .map_or("a better worker", |seat| seat.worker.name.as_str());
            return take(format!(
                "offered to {peer}, which did not take it within {} s",
                OFFER_MAX.as_secs(),
            ));
        }
        let store_state = self.facts.store_state(&self.asker.worker, job);
        let rank = self.asker.rank(size, store_state);
        let best = self
            .peers
            .iter()
            .enumerate()
            .filter(|(_, seat)| self.is_able_peer(seat, job))
            .filter_map(|(index, seat)| {
                let size = seat.size(job, lane, &self.sizes);
                let store_state = self.facts.store_state(&seat.worker, job);
                seat.has_open_room(job, lane, size).then(|| {
                    (
                        seat.rank(size, store_state),
                        std::cmp::Reverse(seat.worker.id),
                        index,
                        size,
                        store_state,
                    )
                })
            })
            .max_by_key(|&(rank, id, ..)| (rank.score.is_some(), rank, id));
        let Some((peer_rank, _, index, peer_size, peer_state)) = best else {
            return take("only able worker with room".to_owned());
        };
        if peer_rank.score.is_some() && (!asker_has_room || rank.yields_to(peer_rank)) {
            let peer = &mut self.peers[index];
            peer.place(lane, peer_size);
            self.offers.push((job.id, peer.worker.id));
            return Verdict::Offer;
        }
        let peer = &self.peers[index];
        let peer_name = peer.worker.name.as_str();
        let described = |seat: &Seat, score: scheduler::PlacementScore, store_state: StoreState| {
            let owner = if seat.owner_present() { ", halved for its owner" } else { "" };
            format!("{score} job slots{owner}{}", store_state.note())
        };
        take(match (rank.score, peer_rank.score) {
            (None, _) => "took it first: headroom unknown".to_owned(),
            (Some(score), None) => {
                format!(
                    "{}; headroom of {peer_name} unknown",
                    described(&self.asker, score, store_state)
                )
            },
            (Some(score), Some(peer_score)) if rank.built != peer_rank.built => format!(
                "already built it, with {}; next is {peer_name} with {}",
                described(&self.asker, score, StoreState::Cold),
                described(peer, peer_score, peer_state),
            ),
            (Some(score), Some(peer_score)) if score == peer_score => {
                let keeper = if rank.fallback && !peer_rank.fallback {
                    "kept by the fallback worker"
                } else {
                    "kept by the worker that asked"
                };
                format!("tie with {peer_name} at {score} job slots, {keeper}")
            },
            (Some(score), Some(peer_score)) => format!(
                "best score: {}; next is {peer_name} with {}",
                described(&self.asker, score, store_state),
                described(peer, peer_score, peer_state),
            ),
        })
    }

    pub(super) async fn record_offers(
        &mut self,
        connection: &mut crate::WriteConnection<'_>,
    ) -> Result<(), crate::Error> {
        let pending = &self.offers[self.recorded_offers..];
        if pending.is_empty() {
            return Ok(());
        }
        let job_ids: Vec<crate::types::JobId> = pending.iter().map(|&(job_id, _)| job_id).collect();
        let worker_ids: Vec<crate::types::WorkerId> =
            pending.iter().map(|&(_, worker_id)| worker_id).collect();
        let updated: i32 = diesel::select(database_schema::sql_functions::record_job_offers(
            &job_ids,
            &worker_ids,
            self.now,
        ))
        .load_one(connection)
        .await?;
        assert!(
            usize::try_from(updated).is_ok_and(|count| count <= pending.len()),
            "record_job_offers updated {updated} rows for {} offers",
            pending.len(),
        );
        self.recorded_offers = self.offers.len();
        Ok(())
    }
}

fn tenths_rounded_up(value: u32, unit: u32) -> String {
    let tenths = (u64::from(value) * 10).div_ceil(u64::from(unit));
    format!("{}.{}", tenths / 10, tenths % 10)
}

fn tenths_rounded_down(value: u32, unit: u32) -> String {
    let tenths = u64::from(value) * 10 / u64::from(unit);
    format!("{}.{}", tenths / 10, tenths % 10)
}

fn names(seats: &[&Seat]) -> String {
    seats.iter().map(|seat| seat.worker.name.as_str()).collect::<Vec<_>>().join(", ")
}

fn with_labels(labels: &crate::types::ci::Labels) -> String {
    let labels = labels.to_strings();
    if labels.is_empty() { String::new() } else { format!(" with labels {}", labels.join(", ")) }
}

fn refusal(worker: &crate::queries::ci_workers::Worker, origin: &CommitOrigin) -> String {
    let why = match &*worker.code_rule {
        crate::types::ci::CodeRule::AnyRun => unreachable!("any run is never refused"),
        crate::types::ci::CodeRule::PersonPushed => match origin.pusher {
            crate::types::CommitPusher::Bot => "a bot pushed it".to_owned(),
            crate::types::CommitPusher::Unknown => "garimpo did not see who pushed it".to_owned(),
            crate::types::CommitPusher::Person => {
                unreachable!("a commit that a person pushed is accepted")
            },
        },
        crate::types::ci::CodeRule::NamedProjects(projects) if projects.as_slice().is_empty() => {
            "it accepts nothing yet".to_owned()
        },
        crate::types::ci::CodeRule::NamedProjects(_) => "it accepts only other projects".to_owned(),
    };
    format!("{} does not accept this commit: {why}", worker.name.as_str())
}

fn unavailable(worker: &crate::queries::ci_workers::Worker) -> String {
    let name = worker.name.as_str();
    match &worker.lifecycle {
        crate::queries::ci_workers::WorkerLifecycle::Offline { .. } => {
            let last = worker.last_heartbeat_at.to_offset(time::UtcOffset::UTC);
            format!(
                "{name} is offline since {} {:02}:{:02} UTC",
                last.date(),
                last.hour(),
                last.minute(),
            )
        },
        crate::queries::ci_workers::WorkerLifecycle::Gated { gate, .. } => {
            format!("{name}: {}", gate.reason.as_str())
        },
        lifecycle if lifecycle.paused() => format!("{name} is paused by an operator"),
        crate::queries::ci_workers::WorkerLifecycle::Draining { .. } => {
            format!("{name} is draining")
        },
        crate::queries::ci_workers::WorkerLifecycle::Online { .. }
        | crate::queries::ci_workers::WorkerLifecycle::Revoked { .. } => {
            format!("{name} takes no new jobs")
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReadyLane {
    NixEval,
    CachedBuild,
    Build,
    Batch {
        size: Option<scheduler::PlacementHeadroom>,
        lane_request: crate::queries::ci_runs::BatchLaneRequest,
    },
}

impl ReadyLane {
    const fn lease_lane(self) -> crate::types::JobLeaseLane {
        match self {
            Self::NixEval => crate::types::JobLeaseLane::NixEval,
            Self::CachedBuild => crate::types::JobLeaseLane::CachedBuild,
            Self::Build => crate::types::JobLeaseLane::Build,
            Self::Batch { .. } => crate::types::JobLeaseLane::Batch,
        }
    }
}

pub(super) struct ReadyJob {
    pub(super) placement: PlacementJob,
    pub(super) lane: ReadyLane,
}

struct WaitingJob<'a> {
    job: &'a PlacementJob,
    lane: ReadyLane,
}

impl WaitingJob<'_> {
    fn batch_lane_overflow(
        &self,
        worker: &crate::queries::ci_workers::Worker,
    ) -> Option<crate::queries::ci_runs::BatchLaneOverflow> {
        let ReadyLane::Batch { lane_request, .. } = self.lane else {
            return None;
        };
        let lane = worker.capabilities.batch_lane()?;
        lane_request.overflow(lane)
    }

    fn fits_batch_lane(&self, worker: &crate::queries::ci_workers::Worker) -> bool {
        self.batch_lane_overflow(worker).is_none()
    }

    fn batch_lane_too_small(
        undersized: &[(&Seat, crate::queries::ci_runs::BatchLaneOverflow)],
    ) -> String {
        assert_ne!(undersized.len(), 0);
        let reason = undersized
            .iter()
            .map(|(seat, overflow)| {
                let name = seat.worker.name.as_str();
                match *overflow {
                    crate::queries::ci_runs::BatchLaneOverflow::Both {
                        requested_cpu,
                        max_cpu,
                        requested_mem,
                        max_mem,
                    } => format!(
                        "{name}: its batch lane ({}m CPU, {} MiB) is below \
                         {requested_cpu}m CPU and {requested_mem} MiB",
                        *max_cpu, *max_mem,
                    ),
                    crate::queries::ci_runs::BatchLaneOverflow::Cpu { requested, max } => {
                        format!("{name}: its batch lane ({}m CPU) is below {requested}m CPU", *max)
                    },
                    crate::queries::ci_runs::BatchLaneOverflow::Memory { requested, max } => {
                        format!("{name}: its batch lane ({} MiB) is below {requested} MiB", *max)
                    },
                }
            })
            .collect::<Vec<_>>()
            .join("; ");
        assert_ne!(reason, "");
        reason
    }

    fn no_batch_room(blocked: &[(&Seat, BatchBlock)]) -> String {
        assert_ne!(blocked.len(), 0);
        let needs = |size: scheduler::PlacementHeadroom| {
            format!(
                "{} GiB and {} cores",
                tenths_rounded_up(size.memory_mib, 1_024),
                tenths_rounded_up(size.cores_millicores, 1_000),
            )
        };
        let reasons: Vec<String> = blocked
            .iter()
            .map(|&(seat, block)| {
                let name = seat.worker.name.as_str();
                let owner =
                    if seat.worker.runs_oversized_jobs_alone() { "away" } else { "present" };
                match block {
                    BatchBlock::NoBatchSlot => format!("no free batch slot on {name}"),
                    BatchBlock::BelowMemoryFloor => format!("paused below memory floor on {name}"),
                    BatchBlock::UnknownRoom => {
                        format!("{name}: how much of its owner's budget is free is unknown")
                    },
                    BatchBlock::UnknownSize => {
                        format!("{name}: its owner's budget needs a job that states its size")
                    },
                    BatchBlock::OverBudget(size) => format!(
                        "{name}: its budget with its owner {owner} is below {}",
                        needs(size),
                    ),
                    BatchBlock::NoFreeJob => {
                        format!("{name}: its budget with its owner {owner} allows no more jobs")
                    },
                    BatchBlock::NoRoom(size) => {
                        format!("{name} does not have {} free", needs(size))
                    },
                }
            })
            .collect();
        reasons.join("; ")
    }

    fn wait_for_open_seat(&self, open: &[&Seat], queue: &ReadyQueue) -> String {
        assert_ne!(open.len(), 0);
        if matches!(self.lane, ReadyLane::Batch { .. }) {
            let ci_jobs = queue.ci_jobs_before_batch(open);
            if ci_jobs > 0 {
                let jobs = if ci_jobs == 1 { "job" } else { "jobs" };
                return format!("waiting behind {ci_jobs} ready CI {jobs} for {}", names(open));
            }
        }
        let rivals = queue.rivals(self.job, self.lane.lease_lane(), open);
        if rivals > 0 {
            let jobs = if rivals == 1 { "job" } else { "jobs" };
            return format!(
                "waiting with {rivals} other ready {jobs} of the same or higher priority for {}",
                names(open),
            );
        }
        wait_for_poll(self.job, open)
    }

    fn no_match(&self) -> String {
        if let Some(booked) = self.job.slot_worker.as_deref()
            && self.job.kind.is_batch()
        {
            return format!(
                "{booked}, which its slot names, can't run a {} job of this project: it has no \
                 batch lane, or not the labels",
                self.job.kind.as_str(),
            );
        }
        format!(
            "no {} worker{} can run a {} job",
            self.job.required_arch.as_str(),
            with_labels(&self.job.required_labels),
            self.job.kind.as_str(),
        )
    }

    fn no_build_room(&self, seats: &[&Seat], sizes: &JobSizes) -> Option<String> {
        let mut reserved: std::collections::BTreeMap<crate::types::JobId, Vec<&Seat>> =
            std::collections::BTreeMap::new();
        let mut below_floor: Vec<&Seat> = Vec::new();
        let mut too_big: Option<scheduler::PlacementHeadroom> = None;
        let mut without_cores: Option<u32> = None;
        let mut never_fits: Vec<String> = Vec::new();
        let mut full: Vec<&Seat> = Vec::new();
        let mut out_of_memory: std::collections::BTreeMap<u32, Vec<&Seat>> =
            std::collections::BTreeMap::new();
        for &seat in seats {
            let size = seat.size(self.job, self.lane.lease_lane(), sizes);
            match seat.build_block(self.job, size) {
                BuildBlock::ReservedFor(job_id) => reserved.entry(job_id).or_default().push(seat),
                BuildBlock::BelowMemoryFloor => below_floor.push(seat),
                BuildBlock::TooBig => too_big = too_big.or(Some(size)),
                BuildBlock::NoCores => {
                    without_cores = without_cores.or(Some(size.cores_millicores));
                },
                BuildBlock::NoDaemonMemory => {
                    out_of_memory.entry(size.memory_mib).or_default().push(seat);
                },
                BuildBlock::NeverFitsDaemon(daemon) => never_fits.push(format!(
                    "{} can't run it: it needs {} GiB, and the Nix daemon there has {} GiB for \
                     builds",
                    seat.worker.name.as_str(),
                    tenths_rounded_up(size.memory_mib, 1_024),
                    tenths_rounded_down(daemon.room_mib(), 1_024),
                )),
                BuildBlock::NoFreeSlot => full.push(seat),
            }
        }
        let mut reasons: Vec<String> = reserved
            .iter()
            .map(|(job_id, seats)| format!("draining for job #{} on {}", **job_id, names(seats)))
            .collect();
        if !below_floor.is_empty() {
            reasons.push(format!("paused below memory floor on {}", names(&below_floor)));
        }
        if let Some(size) = too_big {
            let able = if reasons.is_empty() { "able" } else { "other able" };
            reasons.push(format!(
                "no {able} worker has {} GiB and {} cores free",
                tenths_rounded_up(size.memory_mib, 1_024),
                tenths_rounded_up(size.cores_millicores, 1_000),
            ));
        }
        reasons.extend(out_of_memory.iter().map(|(&needed_mib, seats)| {
            format!(
                "waiting for {} GiB of the Nix daemon's memory on {}",
                tenths_rounded_up(needed_mib, 1_024),
                names(seats),
            )
        }));
        if let Some(cores) = without_cores {
            let able = if reasons.is_empty() { "able" } else { "other able" };
            reasons.push(format!(
                "no {able} worker has {} cores that no other job has reserved",
                tenths_rounded_up(cores, 1_000),
            ));
        }
        if !never_fits.is_empty() && reasons.is_empty() && !full.is_empty() {
            reasons.push(format!("no free build slot on {}", names(&full)));
        }
        reasons.extend(never_fits);
        (!reasons.is_empty()).then(|| reasons.join("; "))
    }

    fn no_room(&self, seats: &[&Seat], sizes: &JobSizes) -> String {
        assert_ne!(seats.len(), 0);
        let slot = match self.lane {
            ReadyLane::NixEval => "evaluation",
            ReadyLane::CachedBuild => "cached build",
            ReadyLane::Build => {
                if let Some(reason) = self.no_build_room(seats, sizes) {
                    return reason;
                }
                "build"
            },
            ReadyLane::Batch { .. } => {
                unreachable!("no_batch_room explains why a batch job waits")
            },
        };
        format!("no free {slot} slot on {}", names(seats))
    }

    fn reason(
        &self,
        seats: &[Seat],
        facts: &JobFacts,
        sizes: &JobSizes,
        queue: &ReadyQueue,
        now: time::OffsetDateTime,
    ) -> String {
        let matching: Vec<&Seat> =
            seats.iter().filter(|seat| self.job.matches(&seat.worker)).collect();
        if matching.is_empty() {
            return self.no_match();
        }
        let matching = if matches!(self.lane, ReadyLane::Batch { .. }) {
            let mut fitting = Vec::with_capacity(matching.len());
            let mut undersized = Vec::new();
            for seat in matching {
                match self.batch_lane_overflow(&seat.worker) {
                    Some(overflow) => undersized.push((seat, overflow)),
                    None => fitting.push(seat),
                }
            }
            if fitting.is_empty() {
                return Self::batch_lane_too_small(&undersized);
            }
            fitting
        } else {
            matching
        };
        let (accepting, refusing): (Vec<&Seat>, Vec<&Seat>) =
            matching.into_iter().partition(|seat| facts.accepts(&seat.worker, self.job));
        let refusals: Vec<String> =
            refusing.iter().map(|seat| refusal(&seat.worker, facts.origin(self.job))).collect();
        if accepting.is_empty() {
            return refusals.join("; ");
        }
        let with_refusals = |reason: String| {
            std::iter::once(reason).chain(refusals.iter().cloned()).collect::<Vec<_>>().join("; ")
        };
        let mut running: Vec<&Seat> = accepting
            .iter()
            .copied()
            .filter(|seat| seat.takes_ci_jobs() && !facts.is_held(&seat.worker, self.job))
            .collect();
        if running.is_empty() {
            let why: Vec<String> = accepting.iter().map(|seat| unavailable(&seat.worker)).collect();
            return with_refusals(why.join("; "));
        }
        let lease_lane = self.lane.lease_lane();
        let holds_it = |seat: &Seat| {
            let size = seat.size(self.job, lease_lane, sizes);
            seat.outgrown_daemon(lease_lane, size).is_none()
        };
        let avoided = self.job.avoided_worker(now);
        if running.iter().any(|seat| Some(seat.worker.id) != avoided && holds_it(seat)) {
            running.retain(|seat| Some(seat.worker.id) != avoided);
        }
        if self.job.prefers_fallback(now)
            && running.iter().any(|seat| seat.worker.fallback && holds_it(seat))
        {
            running.retain(|seat| seat.worker.fallback);
        }
        if let ReadyLane::Batch { size, .. } = self.lane {
            let mut open = Vec::with_capacity(running.len());
            let mut blocked = Vec::new();
            for seat in running {
                match seat.batch_block(size) {
                    Some(block) => blocked.push((seat, block)),
                    None => open.push(seat),
                }
            }
            if open.is_empty() {
                return with_refusals(Self::no_batch_room(&blocked));
            }
            return self.wait_for_open_seat(&open, queue);
        }
        let open: Vec<&Seat> = running
            .iter()
            .copied()
            .filter(|seat| {
                let size = seat.size(self.job, lease_lane, sizes);
                seat.has_open_room(self.job, lease_lane, size)
            })
            .collect();
        if open.is_empty() {
            let mut reason = self.no_room(&running, sizes);
            if lease_lane == crate::types::JobLeaseLane::Build
                && let Some(kill) = sizes.kills.get(&self.job.id)
            {
                reason.push_str(", ");
                reason.push_str(&kill.reason());
            }
            return with_refusals(reason);
        }
        if self.job.offer_is_open(now)
            && let Some(offered_to) =
                running.iter().find(|seat| Some(seat.worker.id) == self.job.offered_to_worker_id)
        {
            return format!(
                "offered to {} for up to {} s",
                offered_to.worker.name.as_str(),
                OFFER_MAX.as_secs(),
            );
        }
        self.wait_for_open_seat(&open, queue)
    }
}

fn wait_for_poll(job: &PlacementJob, open: &[&Seat]) -> String {
    assert_ne!(open.len(), 0);
    job.lost_on_workers.as_ref().map_or_else(
        || format!("waiting for next worker poll on {}", names(open)),
        crate::queries::ci_runs::describe_lost_lease_wait,
    )
}

fn deploy_wait(job: &PlacementJob, seats: &[Seat], facts: &JobFacts) -> String {
    let matching: Vec<&Seat> =
        seats.iter().filter(|seat| job.matches_as(&seat.worker, true)).collect();
    if matching.is_empty() {
        return format!(
            "no {} deploy worker{} is configured",
            job.required_arch.as_str(),
            with_labels(&job.required_labels),
        );
    }
    let (accepting, refusing): (Vec<&Seat>, Vec<&Seat>) =
        matching.into_iter().partition(|seat| facts.accepts(&seat.worker, job));
    if accepting.is_empty() {
        let refusals: Vec<String> =
            refusing.iter().map(|seat| refusal(&seat.worker, facts.origin(job))).collect();
        return refusals.join("; ");
    }
    let running: Vec<&Seat> = accepting
        .iter()
        .copied()
        .filter(|seat| seat.worker.lifecycle.is_schedulable() && !facts.is_held(&seat.worker, job))
        .collect();
    if running.is_empty() {
        let why: Vec<String> = accepting.iter().map(|seat| unavailable(&seat.worker)).collect();
        return why.join("; ");
    }
    let open: Vec<&Seat> =
        running.iter().copied().filter(|seat| seat.has_free_build_slot()).collect();
    if open.is_empty() {
        return format!("no free deploy slot on {}", names(&running));
    }
    wait_for_poll(job, &open)
}

#[derive(diesel::deserialize::Queryable, diesel::expression::Selectable)]
#[diesel(table_name = crate::schema::jobs)]
struct ReadyQueueRow {
    id: crate::types::JobId,
    run_id: crate::types::RunId,
    required_arch: crate::types::WorkerArch,
    required_labels: crate::types::ci::Labels,
    #[diesel(select_expression = crate::schema::runs::priority)]
    priority: crate::types::ci::RunPriority,
    #[diesel(
        select_expression = database_schema::sql_functions::slot_worker_name(
            crate::schema::jobs::run_id,
        ),
    )]
    slot_worker: Option<String>,
    #[diesel(
        select_expression = crate::schema::jobs::spec_json
            .retrieve_as_text(crate::queries::schedules::IDLE_SPEC_CAPACITY_UNIT_KEY)
            .nullable(),
        select_expression_type = SpecText,
    )]
    idle_worker: Option<String>,
    #[diesel(embed)]
    lane: crate::queries::ci_runs::JobLaneRow,
}

struct QueuedRival {
    job: ReadyQueueRow,
    origin: CommitOrigin,
}

impl QueuedRival {
    fn runs_on(&self, worker: &crate::queries::ci_workers::Worker) -> bool {
        let kind = self.job.lane.kind;
        let slot_worker = self.job.slot_worker.as_deref();
        !is_booked_elsewhere(kind, slot_worker, self.job.idle_worker.as_deref(), worker)
            && crate::queries::ci_runs::worker_matches_job(
                worker,
                kind,
                self.job.required_arch,
                &self.job.required_labels,
                false,
            )
            && self.origin.is_accepted_by(worker)
    }

    fn is_build(&self) -> bool {
        self.job.lane.lane() == crate::types::JobLeaseLane::Build
    }
}

#[derive(Default)]
struct ReadyQueue(Vec<QueuedRival>);

impl ReadyQueue {
    async fn load(connection: &mut crate::ReadConnection<'_>) -> Result<Self, crate::Error> {
        let rows: Vec<ReadyQueueRow> = crate::schema::runs::table
            .inner_join(
                crate::schema::jobs::table
                    .on(crate::schema::jobs::run_id.eq(crate::schema::runs::id)),
            )
            .filter(crate::schema::jobs::state.eq(crate::types::JobState::Queued))
            .filter(crate::schema::runs::state.eq_any(crate::types::RunState::ACTIVE))
            .filter(crate::queries::ci_runs::job_ready(connection.now().get()))
            .filter(crate::queries::ci_runs::declares_no_secrets())
            .order((crate::schema::runs::priority.asc(), crate::schema::jobs::id.asc()))
            .select(ReadyQueueRow::as_select())
            .load_up_to(connection, FLEET_ACTIVE_JOBS_MAX)
            .await?;
        let runs = rows.iter().map(|row| row.run_id).collect();
        let origins = load_origins(connection, &runs).await?;
        let rivals = rows.into_iter().map(|job| {
            let origin = origins
                .get(&job.run_id)
                .unwrap_or_else(|| unreachable!("every run of a loaded job has an origin"))
                .clone();
            QueuedRival { job, origin }
        });
        Ok(Self(rivals.collect()))
    }

    fn rivals(
        &self,
        job: &PlacementJob,
        lane: crate::types::JobLeaseLane,
        seats: &[&Seat],
    ) -> usize {
        self.0
            .iter()
            .filter(|rival| {
                rival.job.lane.lane() == lane
                    && rival.job.id != job.id
                    && rival.job.priority <= job.priority
                    && seats.iter().any(|seat| rival.runs_on(&seat.worker))
            })
            .count()
    }

    fn ci_jobs_before_batch(&self, open: &[&Seat]) -> usize {
        let goes_first = |rival: &QueuedRival, seat: &Seat| {
            seat.has_free_build_slot() && rival.is_build() && rival.runs_on(&seat.worker)
        };
        let is_next = |seat: &Seat| !self.0.iter().any(|rival| goes_first(rival, seat));
        if open.iter().any(|seat| is_next(seat)) {
            return 0;
        }
        self.0.iter().filter(|rival| open.iter().any(|seat| goes_first(rival, seat))).count()
    }
}

#[derive(Default)]
pub(super) struct PlacementWaits {
    pub(super) reasons: crate::queries::ci_runs::JobWaitReasons,
    pub(super) refusals: std::collections::BTreeSet<(crate::types::JobId, crate::types::WorkerId)>,
}

pub(super) async fn load_placement_waits(
    connection: &mut crate::ReadConnection<'_>,
    jobs: &[ReadyJob],
    deploys: &[PlacementJob],
    workers: &[crate::queries::ci_workers::Worker],
) -> Result<PlacementWaits, crate::Error> {
    if jobs.is_empty() && deploys.is_empty() {
        return Ok(PlacementWaits::default());
    }
    let now = connection.now().get();
    let has_evals = jobs.iter().any(|job| matches!(job.lane, ReadyLane::NixEval));
    let seats = load_seats(connection, workers.to_vec(), has_evals).await?;
    let mut job_refs: Vec<&PlacementJob> = jobs.iter().map(|job| &job.placement).collect();
    let sizes = JobSizes::load(connection, &job_refs).await?;
    job_refs.extend(deploys);
    let facts = JobFacts::load(connection, &job_refs).await?;
    let queue =
        if jobs.is_empty() { ReadyQueue::default() } else { ReadyQueue::load(connection).await? };
    let mut waits = PlacementWaits::default();
    for ReadyJob { placement: job, lane } in jobs {
        let waiting = WaitingJob { job, lane: *lane };
        waits.reasons.insert(job.id, waiting.reason(&seats, &facts, &sizes, &queue, now));
        waits.refusals.extend(
            workers
                .iter()
                .filter(|worker| {
                    job.is_booked_elsewhere(worker)
                        || (job.matches(worker)
                            && (!waiting.fits_batch_lane(worker) || !facts.accepts(worker, job)))
                })
                .map(|worker| (job.id, worker.id)),
        );
    }
    for job in deploys {
        waits.reasons.insert(job.id, deploy_wait(job, &seats, &facts));
        waits.refusals.extend(
            workers
                .iter()
                .filter(|worker| job.matches_as(worker, true) && !facts.accepts(worker, job))
                .map(|worker| (job.id, worker.id)),
        );
    }
    assert_eq!(waits.reasons.len(), jobs.len() + deploys.len());
    Ok(waits)
}

#[cfg(test)]
mod tests {
    fn sample_worker(id: i64, name: &str) -> crate::queries::ci_workers::Worker {
        let now = time::OffsetDateTime::UNIX_EPOCH;
        let budget = crate::queries::ci_workers::WorkerBudget::try_from_raw(
            12_000,
            24_576,
            Some(8),
            Some(4_096),
        )
        .unwrap();
        crate::queries::ci_workers::Worker {
            id: crate::types::WorkerId::try_from(id).unwrap(),
            name: crate::types::WorkerName::try_from(name.to_owned()).unwrap(),
            lifecycle: crate::queries::ci_workers::WorkerLifecycle::Online {
                paused: false,
                accepting_work: true,
            },
            target: crate::types::ci::WorkerTarget::from_parts(
                crate::types::WorkerOs::Linux,
                crate::types::WorkerArch::X86_64,
            )
            .unwrap(),
            hardware: Box::new(crate::queries::ci_workers::WorkerHardware {
                cpu_cores: crate::types::PositiveInteger::try_from(16).unwrap(),
                memory_mib: crate::types::PositiveInteger::try_from(32_768).unwrap(),
                disk_free_mib: crate::types::NonNegativeBigint::try_from(100_000).unwrap(),
            }),
            headroom: None,
            capabilities: crate::types::ci::WorkerCapabilities::new(
                crate::types::ci::NixCapability::Available { eval_jobs: false },
                false,
                false,
            ),
            labels: crate::types::ci::Labels::parse(Vec::new()).unwrap(),
            max_concurrency: crate::types::ci::MaxConcurrency::try_new(4).unwrap(),
            blocked_ci_slots: None,
            scheduling: Box::new(crate::queries::ci_workers::WorkerScheduling::Budget {
                budget,
                reservation: None,
            }),
            supports_budget_leasing: true,
            owner_budget: None,
            budget_limit: None,
            nix_daemon_memory: None,
            fallback: false,
            code_rule: Box::new(crate::types::ci::CodeRule::AnyRun),
            created_at: now,
            last_heartbeat_at: now,
        }
    }

    fn sample_job(id: i64) -> super::PlacementJob {
        super::PlacementJob {
            id: crate::types::JobId::try_from(id).unwrap(),
            run_id: crate::types::RunId::try_from(10).unwrap(),
            project_id: crate::types::ProjectId::try_from(1).unwrap(),
            priority: crate::types::ci::RunPriority::Normal,
            trigger_event: crate::types::RunTriggerEvent::Push,
            name: crate::types::JobName::try_from("build-app".to_owned()).unwrap(),
            kind: crate::types::JobKind::NixBuild,
            required_arch: crate::types::WorkerArch::X86_64,
            required_labels: crate::types::ci::Labels::parse(Vec::new()).unwrap(),
            attempt: crate::types::NonNegativeSmallint::try_from(0).unwrap(),
            lost_on_workers: None,
            avoid_worker_id: None,
            avoid_worker_until: None,
            offered_at: None,
            offered_to_worker_id: None,
            slot_worker: None,
            has_daemon_kill: false,
            idle_worker: None,
            reuse_key: None,
        }
    }

    fn budget_seat(
        worker: crate::queries::ci_workers::Worker,
        free: scheduler::PlacementHeadroom,
        jobs_free: usize,
        above_floor: bool,
        hard_reserved: Option<i64>,
    ) -> super::Seat {
        let budget = worker.scheduling.budget().unwrap();
        super::Seat {
            worker,
            builds: super::BuildSeats::Budget {
                budget,
                free,
                jobs_free,
                idle: false,
                above_floor,
                hard_reserved: hard_reserved.map(|id| crate::types::JobId::try_from(id).unwrap()),
            },
            evals_free: 1,
            cached_builds_free: 1,
            batch_free: 1,
            rooted_nix_runs: 0,
        }
    }

    fn fixed_seat(
        worker: crate::queries::ci_workers::Worker,
        free: usize,
        batch_free: usize,
    ) -> super::Seat {
        super::Seat {
            worker,
            builds: super::BuildSeats::Fixed {
                free,
                cores: super::SlotCores { free_millicores: 8_000, is_building: false },
                unmeasured_cores: 2_000,
                live: None,
                daemon_memory_free_mib: None,
            },
            evals_free: 1,
            cached_builds_free: 1,
            batch_free,
            rooted_nix_runs: 0,
        }
    }

    fn sample_facts(job: &super::PlacementJob) -> super::JobFacts {
        let mut facts = super::JobFacts::default();
        facts.origins.insert(
            job.run_id,
            super::CommitOrigin {
                project: crate::types::ProjectSlug::try_from("demo-project".to_owned()).unwrap(),
                pusher: crate::types::CommitPusher::Person,
                vouched_by_person: None,
            },
        );
        facts
    }

    fn sample_sizes(job: &super::PlacementJob) -> super::JobSizes {
        let mut sizes = super::JobSizes::default();
        sizes
            .expected
            .insert(job.key(), crate::queries::job_resources::JobExpectedSize::default_slot());
        sizes
    }

    #[test]
    fn no_room_reports_memory_floor_pause_distinctly() {
        let job = sample_job(500);
        let seat = budget_seat(
            sample_worker(1, "mac-mini-ci"),
            scheduler::PlacementHeadroom { memory_mib: 16_384, cores_millicores: 8_000 },
            2,
            false,
            None,
        );
        let waiting = super::WaitingJob { job: &job, lane: super::ReadyLane::Build };
        let reason = waiting.no_room(&[&seat], &sample_sizes(&job));
        assert_eq!(reason, "paused below memory floor on mac-mini-ci");
    }

    #[test]
    fn no_room_reports_hard_drain_reservation_distinctly() {
        let job = sample_job(501);
        let seat = budget_seat(
            sample_worker(1, "nix-builder-01"),
            scheduler::PlacementHeadroom { memory_mib: 16_384, cores_millicores: 8_000 },
            2,
            true,
            Some(412),
        );
        let waiting = super::WaitingJob { job: &job, lane: super::ReadyLane::Build };
        let reason = waiting.no_room(&[&seat], &sample_sizes(&job));
        assert_eq!(reason, "draining for job #412 on nix-builder-01");
    }

    #[test]
    fn no_room_reports_headroom_shortage_for_reserved_job_itself() {
        let job = sample_job(412);
        let seat = budget_seat(
            sample_worker(1, "nix-builder-01"),
            scheduler::PlacementHeadroom { memory_mib: 512, cores_millicores: 500 },
            2,
            true,
            Some(412),
        );
        let waiting = super::WaitingJob { job: &job, lane: super::ReadyLane::Build };
        let reason = waiting.no_room(&[&seat], &sample_sizes(&job));
        assert!(reason.starts_with("no able worker has "), "unexpected reason: {reason}");
    }

    #[test]
    fn no_room_names_every_cause_when_workers_differ() {
        let job = sample_job(503);
        let roomy = scheduler::PlacementHeadroom { memory_mib: 16_384, cores_millicores: 8_000 };
        let cramped = scheduler::PlacementHeadroom { memory_mib: 0, cores_millicores: 0 };
        let first_reserved =
            budget_seat(sample_worker(1, "nix-builder-01"), roomy, 2, true, Some(412));
        let second_reserved =
            budget_seat(sample_worker(2, "nix-builder-02"), roomy, 2, true, Some(413));
        let below_floor = budget_seat(sample_worker(3, "mac-mini-ci"), cramped, 2, false, None);
        let too_small = budget_seat(sample_worker(4, "homelab-2"), cramped, 2, true, None);
        let full = budget_seat(sample_worker(5, "desktop"), roomy, 0, true, None);
        let waiting = super::WaitingJob { job: &job, lane: super::ReadyLane::Build };
        let sizes = sample_sizes(&job);

        let reason = waiting.no_room(&[&too_small, &first_reserved, &full], &sizes);
        let (draining, headroom) = reason.split_once("; ").unwrap();
        assert_eq!(draining, "draining for job #412 on nix-builder-01");
        assert!(headroom.starts_with("no other able worker has "), "unexpected: {headroom}");

        assert_eq!(
            waiting.no_room(&[&second_reserved, &below_floor, &first_reserved, &full], &sizes),
            "draining for job #412 on nix-builder-01; draining for job #413 on nix-builder-02; \
             paused below memory floor on mac-mini-ci",
        );
    }

    #[test]
    fn no_room_falls_back_to_no_free_slot_when_at_max_jobs() {
        let job = sample_job(502);
        let seat = budget_seat(
            sample_worker(1, "nix-builder-01"),
            scheduler::PlacementHeadroom { memory_mib: 16_384, cores_millicores: 8_000 },
            0,
            true,
            None,
        );
        let waiting = super::WaitingJob { job: &job, lane: super::ReadyLane::Build };
        let reason = waiting.no_room(&[&seat], &sample_sizes(&job));
        assert_eq!(reason, "no free build slot on nix-builder-01");
    }

    #[test]
    fn ci_lane_reports_offline_paused_and_draining_workers() {
        let now = time::OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let job = sample_job(600);
        let facts = sample_facts(&job);
        let sizes = sample_sizes(&job);
        let roomy = scheduler::PlacementHeadroom { memory_mib: 16_384, cores_millicores: 8_000 };

        let mut offline_worker = sample_worker(1, "nix-offline");
        offline_worker.lifecycle =
            crate::queries::ci_workers::WorkerLifecycle::Offline { paused: false };
        offline_worker.last_heartbeat_at = now;

        let mut paused_worker = sample_worker(2, "nix-paused");
        paused_worker.lifecycle = crate::queries::ci_workers::WorkerLifecycle::Online {
            paused: true,
            accepting_work: true,
        };

        let mut draining_worker = sample_worker(3, "nix-draining");
        draining_worker.lifecycle =
            crate::queries::ci_workers::WorkerLifecycle::Draining { paused: false };

        let seats = [
            budget_seat(offline_worker, roomy, 2, true, None),
            budget_seat(paused_worker, roomy, 2, true, None),
            budget_seat(draining_worker, roomy, 2, true, None),
        ];
        let waiting = super::WaitingJob { job: &job, lane: super::ReadyLane::Build };
        let reason = waiting.reason(&seats, &facts, &sizes, &super::ReadyQueue::default(), now);
        assert!(reason.contains("nix-offline is offline since "), "unexpected: {reason}");
        assert!(reason.contains("nix-paused is paused by an operator"), "unexpected: {reason}");
        assert!(reason.contains("nix-draining is draining"), "unexpected: {reason}");
    }

    const ROOMY: scheduler::PlacementHeadroom =
        scheduler::PlacementHeadroom { memory_mib: 16_384, cores_millicores: 8_000 };
    const CRAMPED: scheduler::PlacementHeadroom =
        scheduler::PlacementHeadroom { memory_mib: 1_024, cores_millicores: 1_000 };
    const BATCH_SIZE: scheduler::PlacementHeadroom =
        scheduler::PlacementHeadroom { memory_mib: 8_192, cores_millicores: 4_000 };

    fn batch_worker(id: i64, name: &str) -> crate::queries::ci_workers::Worker {
        let mut worker = sample_worker(id, name);
        worker.capabilities = crate::types::ci::WorkerCapabilities::new(
            crate::types::ci::NixCapability::Available { eval_jobs: false },
            false,
            false,
        )
        .with_fuzz(true);
        worker
    }

    fn shared_worker(id: i64, name: &str) -> crate::queries::ci_workers::Worker {
        let mut worker = batch_worker(id, name);
        worker.owner_budget = Some(crate::types::WorkerOwnerBudget::Present);
        worker
    }

    fn deploy_worker(id: i64, name: &str) -> crate::queries::ci_workers::Worker {
        let mut worker = sample_worker(id, name);
        worker.labels =
            crate::types::ci::Labels::parse(vec![crate::types::ci::DEPLOY_LABEL.to_owned()])
                .unwrap();
        worker
    }

    fn rival(id: i64) -> super::QueuedRival {
        super::QueuedRival {
            job: super::ReadyQueueRow {
                id: crate::types::JobId::try_from(id).unwrap(),
                run_id: crate::types::RunId::try_from(20).unwrap(),
                required_arch: crate::types::WorkerArch::X86_64,
                required_labels: crate::types::ci::Labels::empty(),
                priority: crate::types::ci::RunPriority::Normal,
                slot_worker: None,
                idle_worker: None,
                lane: crate::queries::ci_runs::JobLaneRow {
                    kind: crate::types::JobKind::NixBuild,
                    require_build_slot: None,
                    cache_status: None,
                    rebuild: None,
                },
            },
            origin: super::CommitOrigin {
                project: crate::types::ProjectSlug::try_from("other-project".to_owned()).unwrap(),
                pusher: crate::types::CommitPusher::Bot,
                vouched_by_person: None,
            },
        }
    }

    #[test]
    fn a_batch_block_follows_the_rules_of_a_lease() {
        let size = Some(BATCH_SIZE);
        let free = |worker| fixed_seat(worker, 0, 1);
        assert_eq!(free(batch_worker(1, "fixed")).batch_block(size), None);
        assert_eq!(free(batch_worker(1, "fixed")).batch_block(None), None);
        assert_eq!(
            fixed_seat(batch_worker(1, "fixed"), 2, 0).batch_block(size),
            Some(super::BatchBlock::NoBatchSlot),
        );
        assert_eq!(
            free(shared_worker(2, "desktop")).batch_block(size),
            Some(super::BatchBlock::UnknownRoom),
        );

        let by_budget = |jobs_free, above_floor| {
            budget_seat(batch_worker(3, "budget"), CRAMPED, jobs_free, above_floor, None)
        };
        assert_eq!(by_budget(0, true).batch_block(size), None);
        assert_eq!(
            by_budget(2, false).batch_block(size),
            Some(super::BatchBlock::BelowMemoryFloor),
        );

        let shared = |free, jobs_free, above_floor| {
            budget_seat(shared_worker(4, "desktop"), free, jobs_free, above_floor, None)
        };
        assert_eq!(shared(ROOMY, 2, true).batch_block(size), None);
        assert_eq!(shared(ROOMY, 2, true).batch_block(None), Some(super::BatchBlock::UnknownSize),);
        let huge = scheduler::PlacementHeadroom { memory_mib: 65_536, cores_millicores: 4_000 };
        assert_eq!(
            shared(ROOMY, 0, false).batch_block(Some(huge)),
            Some(super::BatchBlock::OverBudget(huge)),
        );
        assert_eq!(
            shared(ROOMY, 2, false).batch_block(size),
            Some(super::BatchBlock::BelowMemoryFloor),
        );
        assert_eq!(shared(ROOMY, 0, true).batch_block(size), Some(super::BatchBlock::NoFreeJob),);
        assert_eq!(
            shared(CRAMPED, 2, true).batch_block(size),
            Some(super::BatchBlock::NoRoom(BATCH_SIZE)),
        );
    }

    #[test]
    fn a_batch_job_names_what_blocks_each_worker_until_one_is_open() {
        let now = time::OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let mut job = sample_job(700);
        job.kind = crate::types::JobKind::Fuzz;
        let facts = sample_facts(&job);
        let sizes = sample_sizes(&job);
        let lane = super::ReadyLane::Batch {
            size: Some(BATCH_SIZE),
            lane_request: crate::queries::ci_runs::BatchLaneRequest::default(),
        };
        let waiting = super::WaitingJob { job: &job, lane };
        let occupied = || fixed_seat(batch_worker(1, "homelab-2"), 2, 0);
        let cramped = || budget_seat(shared_worker(2, "desktop"), CRAMPED, 2, true, None);
        let open = || fixed_seat(batch_worker(3, "server"), 0, 1);
        let nothing = super::ReadyQueue::default();

        assert_eq!(
            waiting.reason(&[occupied(), cramped()], &facts, &sizes, &nothing, now),
            "no free batch slot on homelab-2; desktop does not have 8.0 GiB and 4.0 cores free",
        );
        assert_eq!(
            waiting.reason(&[occupied(), open()], &facts, &sizes, &nothing, now),
            "waiting for next worker poll on server",
        );

        let builds = super::ReadyQueue(vec![rival(1), rival(2)]);
        assert_eq!(
            waiting.reason(&[open()], &facts, &sizes, &builds, now),
            "waiting for next worker poll on server",
        );
        let with_build_slot = fixed_seat(batch_worker(3, "server"), 1, 1);
        assert_eq!(
            waiting.reason(&[with_build_slot], &facts, &sizes, &builds, now),
            "waiting behind 2 ready CI jobs for server",
        );
    }

    #[test]
    fn a_job_counts_only_the_jobs_that_compete_for_its_open_workers() {
        let now = time::OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let mut job = sample_job(601);
        let facts = sample_facts(&job);
        let sizes = sample_sizes(&job);
        let seats = [
            budget_seat(sample_worker(1, "nix-builder-01"), ROOMY, 2, true, None),
            budget_seat(sample_worker(2, "nix-builder-02"), ROOMY, 0, true, None),
        ];
        let reason = |job: &super::PlacementJob, rivals: Vec<super::QueuedRival>| {
            let waiting = super::WaitingJob { job, lane: super::ReadyLane::Build };
            waiting.reason(&seats, &facts, &sizes, &super::ReadyQueue(rivals), now)
        };
        let mut cached = rival(1);
        cached.job.lane.cache_status = Some("cached".to_owned());
        let mut labelled = rival(2);
        labelled.job.required_labels =
            crate::types::ci::Labels::parse(vec!["gpu".to_owned()]).unwrap();
        let mut less_urgent = rival(3);
        less_urgent.job.priority = crate::types::ci::RunPriority::Low;
        let mut other_arch = rival(4);
        other_arch.job.required_arch = crate::types::WorkerArch::Aarch64;
        let bystanders = vec![cached, labelled, less_urgent, other_arch, rival(601)];
        assert_eq!(reason(&job, bystanders), "waiting for next worker poll on nix-builder-01");

        assert_eq!(
            reason(&job, vec![rival(900)]),
            "waiting with 1 other ready job of the same or higher priority for nix-builder-01",
        );
        let mut urgent = rival(901);
        urgent.job.priority = crate::types::ci::RunPriority::High;
        assert_eq!(
            reason(&job, vec![rival(1), urgent]),
            "waiting with 2 other ready jobs of the same or higher priority for nix-builder-01",
        );

        job.lost_on_workers =
            Some(crate::types::ci::LostWorkers::parse(vec!["nix-builder-02".to_owned()]).unwrap());
        assert_eq!(
            reason(&job, Vec::new()),
            "lost lease on nix-builder-02 — requeued 1/2, preferring fallback worker",
        );
    }

    #[test]
    fn a_rival_needs_a_worker_that_accepts_its_commit_and_its_booking() {
        let open = sample_worker(1, "nix-builder-01");
        let mut people_only = sample_worker(1, "nix-builder-01");
        *people_only.code_rule = crate::types::ci::CodeRule::NamedProjects(
            crate::types::ci::CodeProjects::parse(vec!["demo-project".to_owned()]).unwrap(),
        );
        assert!(rival(1).runs_on(&open));
        assert!(!rival(1).runs_on(&people_only));

        let mut booked = rival(2);
        booked.job.lane.kind = crate::types::JobKind::Fuzz;
        booked.job.slot_worker = Some("desktop".to_owned());
        assert!(booked.runs_on(&batch_worker(2, "desktop")));
        assert!(!booked.runs_on(&batch_worker(3, "homelab-2")));

        let mut pinned = rival(3);
        pinned.job.lane.kind = crate::types::JobKind::Fuzz;
        pinned.job.idle_worker = Some("desktop".to_owned());
        assert!(pinned.runs_on(&batch_worker(2, "desktop")));
        assert!(!pinned.runs_on(&batch_worker(3, "homelab-2")));
    }

    #[test]
    fn a_deploy_says_which_worker_keeps_it_waiting() {
        let mut job = sample_job(800);
        job.kind = crate::types::JobKind::Step;
        let facts = sample_facts(&job);
        let wait = |job: &super::PlacementJob, seat| super::deploy_wait(job, &[seat], &facts);
        assert_eq!(
            wait(&job, fixed_seat(sample_worker(1, "nix-builder-01"), 1, 1)),
            "no x86_64 deploy worker is configured",
        );

        let mut refusing = deploy_worker(2, "deploy-01");
        *refusing.code_rule = crate::types::ci::CodeRule::NamedProjects(
            crate::types::ci::CodeProjects::parse(Vec::new()).unwrap(),
        );
        assert_eq!(
            wait(&job, fixed_seat(refusing, 1, 1)),
            "deploy-01 does not accept this commit: it accepts nothing yet",
        );

        let mut paused = deploy_worker(3, "deploy-01");
        paused.lifecycle = crate::queries::ci_workers::WorkerLifecycle::Online {
            paused: true,
            accepting_work: true,
        };
        assert_eq!(wait(&job, fixed_seat(paused, 1, 1)), "deploy-01 is paused by an operator");
        assert_eq!(
            wait(&job, fixed_seat(deploy_worker(4, "deploy-01"), 0, 1)),
            "no free deploy slot on deploy-01",
        );
        assert_eq!(
            wait(&job, fixed_seat(deploy_worker(4, "deploy-01"), 1, 1)),
            "waiting for next worker poll on deploy-01",
        );
        job.lost_on_workers =
            Some(crate::types::ci::LostWorkers::parse(vec!["deploy-01".to_owned()]).unwrap());
        assert_eq!(
            wait(&job, fixed_seat(deploy_worker(4, "deploy-01"), 1, 1)),
            "lost lease on deploy-01 — requeued 1/2, preferring fallback worker",
        );
    }

    #[test]
    fn a_refusal_does_not_name_the_projects_that_a_worker_accepts() {
        let mut worker = sample_worker(1, "desktop");
        *worker.code_rule = crate::types::ci::CodeRule::NamedProjects(
            crate::types::ci::CodeProjects::parse(vec!["secret-project".to_owned()]).unwrap(),
        );
        assert_eq!(
            super::refusal(&worker, &rival(1).origin),
            "desktop does not accept this commit: it accepts only other projects",
        );
    }
}
