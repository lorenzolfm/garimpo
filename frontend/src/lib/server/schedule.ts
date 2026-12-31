import type {
  ListDomainProjectsResponse,
  ProjectWithTargets,
  Target,
} from "$lib/proto/garimpo/v1/projects";
import type { DomainJob, DomainRun } from "$lib/proto/garimpo/v1/runs";
import {
  BatchKind,
  CiScheduleReadiness,
  CiScheduleSkipReason,
  SlotStatus,
  type BatchKindChoice,
  type CiSchedule,
  type CiScheduleOccurrence,
  type CiScheduleRuns,
  type DaysOfWeek,
  type Schedule,
  type ScheduleLastRun,
  type ShardCycleCoverage,
  type Slot,
} from "$lib/proto/garimpo/v1/schedules";
import {
  JobKind,
  JobState,
  RunCancelReason,
  RunState,
  RunTriggerEvent,
  WorkerArch,
  WorkerStatus,
  type Worker,
} from "$lib/proto/garimpo/v1/types";
import { Timestamp } from "$lib/proto/google/protobuf/timestamp";
import {
  MATERIALIZE_HORIZON_DAYS,
  SCHEDULE_DURATION_SECONDS_MAX,
  addDaysToDateKey,
  hasAnyDaySelected,
  isValidCapacityUnit,
  isValidIanaTimeZone,
  isValidMutationShardCount,
  isValidUuid,
  parseJobBudgetSeconds,
  parseJobShard,
  stripJobKindPrefix,
  type BatchKindName,
  type CiScheduleOutcomeView,
  type CiScheduleReadiness as CiScheduleReadinessName,
  type CiScheduleRunsView,
  type CiScheduleSkipReason as CiScheduleSkipReasonName,
  type CiScheduleView,
  type DaysOfWeekValue,
  type IdleRunView,
  type ProjectConfigState,
  type ProjectScheduleOption,
  type RunStateName,
  type ScheduleLastRunView,
  type ScheduleView,
  type ShardCycleCoverageView,
  type SlotDetailView,
  type SlotJobView,
  type SlotRunView,
  type SlotStatusName,
  type SlotView,
  type TargetView,
  type WorkerOption,
} from "$lib/schedule";
import { listProjects } from "$lib/server/ci";
import {
  InvalidResponseError,
  authMetadata,
  control,
  describeGrpcError,
  grpcStatusToHttp,
  invariant,
  projects,
  schedules,
  unary,
} from "$lib/server/grpc";
import {
  enumName,
  iso,
  requireIso,
  workerBatchLaneView,
  workerStatusName,
} from "$lib/server/proto";

const PROJECTS_PAGE_LIMIT = 100;
const PROJECTS_MAX_PAGES = 20;
const WORKERS_LIMIT = 200;
const SCHEDULES_LIMIT = 256;
const SLOTS_LIMIT = 500;
const IDLE_RUNS_LIMIT = 20;
const MAX_SINGLE_RANGE_MS = 88 * 24 * 60 * 60 * 1000;
const MS_PER_DAY = 24 * 60 * 60 * 1000;
const MINUTES_PER_DAY = 1440;

invariant(PROJECTS_PAGE_LIMIT >= 1 && PROJECTS_PAGE_LIMIT <= 100, "PROJECTS_PAGE_LIMIT <= 100");
invariant(PROJECTS_MAX_PAGES >= 1, "PROJECTS_MAX_PAGES must be positive");
invariant(WORKERS_LIMIT >= 1 && WORKERS_LIMIT <= 500, "WORKERS_LIMIT <= 500");
invariant(SCHEDULES_LIMIT >= 1 && SCHEDULES_LIMIT <= 256, "SCHEDULES_LIMIT <= 256");
invariant(SLOTS_LIMIT >= 1 && SLOTS_LIMIT <= 500, "SLOTS_LIMIT <= 500");
invariant(IDLE_RUNS_LIMIT >= 1 && IDLE_RUNS_LIMIT <= 100, "IDLE_RUNS_LIMIT <= 100");

function missingScheduleTimestamp(field: string): InvalidResponseError {
  return new InvalidResponseError(`Schedule response missing required timestamp '${field}'`);
}

function batchKindName(kind: BatchKind): BatchKindName {
  switch (kind) {
    case BatchKind.FUZZ:
      return "fuzz";
    case BatchKind.MUTATION:
      return "mutation";
    default:
      throw new InvalidResponseError(`Unexpected BatchKind enum value: ${String(kind)}`);
  }
}

function slotStatusName(status: SlotStatus): SlotStatusName {
  switch (status) {
    case SlotStatus.SCHEDULED:
      return "scheduled";
    case SlotStatus.ACTIVE:
      return "active";
    case SlotStatus.COMPLETED:
      return "completed";
    case SlotStatus.CANCELLED:
      return "cancelled";
    case SlotStatus.MISSED:
      return "missed";
    default:
      throw new InvalidResponseError(`Unexpected SlotStatus enum value: ${String(status)}`);
  }
}

function ciScheduleReadinessName(readiness: CiScheduleReadiness): CiScheduleReadinessName {
  switch (readiness) {
    case CiScheduleReadiness.READY:
      return "ready";
    case CiScheduleReadiness.PROJECT_DISABLED:
      return "project_disabled";
    case CiScheduleReadiness.APP_NOT_INSTALLED:
      return "app_not_installed";
    case CiScheduleReadiness.MISSING_BRANCH_HEAD:
      return "missing_branch_head";
    default:
      throw new InvalidResponseError(
        `Unexpected CiScheduleReadiness enum value: ${String(readiness)}`,
      );
  }
}

function ciScheduleSkipReasonName(reason: CiScheduleSkipReason): CiScheduleSkipReasonName {
  switch (reason) {
    case CiScheduleSkipReason.PROJECT_DISABLED:
      return "project_disabled";
    case CiScheduleSkipReason.APP_NOT_INSTALLED:
      return "app_not_installed";
    case CiScheduleSkipReason.MISSING_BRANCH_HEAD:
      return "missing_branch_head";
    default:
      throw new InvalidResponseError(
        `Unexpected CiScheduleSkipReason enum value: ${String(reason)}`,
      );
  }
}

function ciScheduleView(schedule: CiSchedule): CiScheduleView {
  if (!isValidUuid(schedule.publicId)) {
    throw new InvalidResponseError("CiSchedule response has invalid public_id");
  }
  if (!isValidUuid(schedule.projectPublicId)) {
    throw new InvalidResponseError("CiSchedule response has invalid project_public_id");
  }
  if (schedule.projectSlug.trim().length === 0) {
    throw new InvalidResponseError("CiSchedule response has empty project_slug");
  }
  if (schedule.cronExpression.trim().length === 0) {
    throw new InvalidResponseError("CiSchedule response has empty cron_expression");
  }
  if (schedule.timeZone.trim().length === 0) {
    throw new InvalidResponseError("CiSchedule response has empty time_zone");
  }
  const refName = schedule.refName;
  const branch = refName.replace(/^refs\/heads\//, "");
  return {
    publicId: schedule.publicId,
    projectPublicId: schedule.projectPublicId,
    projectSlug: schedule.projectSlug,
    name: schedule.name !== undefined && schedule.name.length > 0 ? schedule.name : null,
    cronExpression: schedule.cronExpression,
    refName,
    branch,
    timeZone: schedule.timeZone,
    nextRunAt: iso(schedule.nextRunAt),
    lastFiredAt: iso(schedule.lastFiredAt),
    lastRun: schedule.lastRun
      ? {
          runId: requirePositiveId(schedule.lastRun.runId, "Run"),
          scheduledAt: requireIso(
            schedule.lastRun.scheduledAt,
            "scheduled_at",
            missingScheduleTimestamp,
          ),
        }
      : null,
    readiness: ciScheduleReadinessName(schedule.readiness),
    createdAt: iso(schedule.createdAt),
    updatedAt: iso(schedule.updatedAt),
  };
}

function ciScheduleOutcomeView(
  outcome: CiScheduleOccurrence["outcome"],
  scheduledAt: string,
): CiScheduleOutcomeView {
  switch (outcome.oneofKind) {
    case "upcoming":
      return { kind: "upcoming" };
    case "started":
      return {
        kind: "started",
        runId: requirePositiveId(outcome.started.runId, "Run"),
        state: runStateName(outcome.started.state, `the CI schedule run at ${scheduledAt}`),
      };
    case "skipped":
      return { kind: "skipped", reason: ciScheduleSkipReasonName(outcome.skipped) };
    case "missed":
      return { kind: "missed" };
    default:
      throw new InvalidResponseError(`CI schedule run at ${scheduledAt} has no outcome`);
  }
}

function ciScheduleRunsView(schedule: CiScheduleRuns): CiScheduleRunsView {
  const { ciSchedulePublicId, projectPublicId, projectSlug, occurrences } = schedule;
  if (ciSchedulePublicId !== undefined && !isValidUuid(ciSchedulePublicId)) {
    throw new InvalidResponseError("CiScheduleRuns response has invalid ci_schedule_public_id");
  }
  if (!isValidUuid(projectPublicId) || projectSlug.trim().length === 0) {
    throw new InvalidResponseError("CiScheduleRuns response has invalid project");
  }
  let runs: CiScheduleRunsView["runs"];
  switch (occurrences.oneofKind) {
    case "each":
      runs = {
        kind: "each",
        occurrences: occurrences.each.occurrences.map(({ scheduledAt, outcome }) => {
          const at = requireIso(scheduledAt, "scheduled_at", missingScheduleTimestamp);
          return { scheduledAt: at, outcome: ciScheduleOutcomeView(outcome, at) };
        }),
      };
      break;
    case "hourly":
      runs = {
        kind: "hourly",
        hours: occurrences.hourly.hours.map((hour) => ({
          startsAt: requireIso(hour.startsAt, "starts_at", missingScheduleTimestamp),
          upcoming: hour.upcoming,
          started: hour.started,
          skipped: hour.skipped,
          missed: hour.missed,
        })),
      };
      break;
    default:
      throw new InvalidResponseError("CiScheduleRuns response has no occurrences");
  }
  return {
    schedulePublicId: ciSchedulePublicId ?? null,
    projectPublicId,
    projectSlug,
    name: schedule.name ?? null,
    cronExpression: schedule.cronExpression,
    branch: schedule.refName.replace(/^refs\/heads\//, ""),
    timeZone: schedule.timeZone,
    runs,
  };
}

function toBatchKindChoice(kind: BatchKindName): BatchKindChoice {
  return kind === "fuzz"
    ? { kind: { oneofKind: "fuzz", fuzz: {} } }
    : { kind: { oneofKind: "mutation", mutation: {} } };
}

function daysOfWeekView(days: DaysOfWeek | undefined): DaysOfWeekValue {
  return {
    monday: days?.monday ?? false,
    tuesday: days?.tuesday ?? false,
    wednesday: days?.wednesday ?? false,
    thursday: days?.thursday ?? false,
    friday: days?.friday ?? false,
    saturday: days?.saturday ?? false,
    sunday: days?.sunday ?? false,
  };
}

function targetView(target: Target): TargetView {
  return {
    publicId: target.publicId,
    name: target.name,
    kind: enumName(JobKind, target.kind),
    cpuMillicores: target.cpuMillicores,
    memoryMib: target.memoryMib,
    defaultDurationSeconds: target.defaultDurationSeconds,
    enabled: target.enabled,
  };
}

function projectScheduleOption(item: ProjectWithTargets): ProjectScheduleOption | null {
  if (!item.project) {
    return null;
  }
  const targets = item.targets.map(targetView);
  const hasSyncedConfig =
    item.project.syncedConfigToml !== undefined && item.project.syncedConfigToml.trim().length > 0;
  const config: ProjectConfigState =
    hasSyncedConfig || targets.length > 0
      ? { status: "synced", targets }
      : { status: "not_synced" };
  return {
    publicId: item.project.publicId,
    slug: item.project.slug,
    enabled: item.project.enabled,
    config,
    configSyncError: item.project.configSyncError ?? null,
  };
}

function workerOption(worker: Worker): WorkerOption {
  return {
    name: worker.name,
    status: workerStatusName(worker.status),
    arch: enumName(WorkerArch, worker.arch),
    fuzzCapable: worker.capabilities?.fuzz ?? false,
    paused: worker.paused,
    batchLane: workerBatchLaneView(worker),
  };
}

function requirePositiveId(id: bigint, entity: string): string {
  if (id <= 0n) {
    throw new InvalidResponseError(`${entity} response has non-positive id: ${id.toString()}`);
  }
  return id.toString();
}

function shardCoverageView(
  coverage: ShardCycleCoverage | undefined,
  schedulePublicId: string,
): ShardCycleCoverageView | null {
  if (coverage === undefined) {
    return null;
  }
  if (!isValidMutationShardCount(coverage.shardCount)) {
    throw new InvalidResponseError(
      `Schedule ${schedulePublicId} has out-of-range shard_coverage.shard_count`,
    );
  }
  if (
    !Number.isInteger(coverage.nextShard) ||
    coverage.nextShard < 0 ||
    coverage.nextShard >= coverage.shardCount
  ) {
    throw new InvalidResponseError(
      `Schedule ${schedulePublicId} has out-of-range shard_coverage.next_shard`,
    );
  }
  if (
    !Number.isInteger(coverage.recentSlotsCount) ||
    coverage.recentSlotsCount < 0 ||
    coverage.recentSlotsCount > coverage.shardCount
  ) {
    throw new InvalidResponseError(
      `Schedule ${schedulePublicId} has out-of-range shard_coverage.recent_slots_count`,
    );
  }
  if (coverage.coveredShards.length > coverage.recentSlotsCount) {
    throw new InvalidResponseError(
      `Schedule ${schedulePublicId} shard_coverage.covered_shards exceeds recent_slots_count`,
    );
  }
  const seen = new Set<number>();
  const covered: number[] = [];
  for (const shard of coverage.coveredShards) {
    if (!Number.isInteger(shard) || shard < 0 || shard >= coverage.shardCount) {
      throw new InvalidResponseError(
        `Schedule ${schedulePublicId} has out-of-range shard_coverage.covered_shards`,
      );
    }
    if (seen.has(shard)) {
      throw new InvalidResponseError(
        `Schedule ${schedulePublicId} has duplicate shard_coverage.covered_shards`,
      );
    }
    seen.add(shard);
    covered.push(shard);
  }
  return {
    shardCount: coverage.shardCount,
    nextShard: coverage.nextShard,
    recentSlotsCount: coverage.recentSlotsCount,
    coveredShards: covered,
  };
}

function runStateName(state: RunState, context: string): RunStateName {
  switch (state) {
    case RunState.HELD:
      return "held";
    case RunState.PENDING:
      return "pending";
    case RunState.WAITING:
      return "waiting";
    case RunState.RUNNING:
      return "running";
    case RunState.SUCCEEDED:
      return "succeeded";
    case RunState.FAILED:
      return "failed";
    case RunState.CANCELLED:
      return "cancelled";
    default:
      throw new InvalidResponseError(
        `Unexpected RunState enum value in ${context}: ${String(state)}`,
      );
  }
}

function runFailureReason(
  raw: string | undefined,
  state: RunStateName | null,
  context: string,
): string | null {
  const failureReason = raw?.trim() || null;
  if (failureReason !== null && state !== "failed" && state !== "cancelled") {
    throw new InvalidResponseError(`${context} has failure_reason on state '${state}'`);
  }
  return failureReason;
}

function scheduleLastRunView(
  lastRun: ScheduleLastRun | undefined,
  schedulePublicId: string,
): ScheduleLastRunView | null {
  if (lastRun === undefined) {
    return null;
  }
  const context = `Schedule ${schedulePublicId} last_run`;
  const runId = requirePositiveId(lastRun.runId, context);
  if (!isValidUuid(lastRun.runPublicId)) {
    throw new InvalidResponseError(`${context} has invalid run_public_id`);
  }
  const state = runStateName(lastRun.state, context);
  return {
    runId,
    runPublicId: lastRun.runPublicId,
    state,
    startedAt: iso(lastRun.startedAt),
    finishedAt: iso(lastRun.finishedAt),
    failureReason: runFailureReason(lastRun.failureReason, state, context),
  };
}

export function scheduleView(schedule: Schedule): ScheduleView {
  const daysOfWeek = daysOfWeekView(schedule.daysOfWeek);
  if (!hasAnyDaySelected(daysOfWeek)) {
    throw new InvalidResponseError(`Schedule ${schedule.publicId} has no days of week selected`);
  }
  if (
    !Number.isInteger(schedule.startMinuteOfDay) ||
    schedule.startMinuteOfDay < 0 ||
    schedule.startMinuteOfDay >= MINUTES_PER_DAY
  ) {
    throw new InvalidResponseError(
      `Schedule ${schedule.publicId} has out-of-range start_minute_of_day`,
    );
  }
  if (
    !Number.isInteger(schedule.durationSeconds) ||
    schedule.durationSeconds < 1 ||
    schedule.durationSeconds > SCHEDULE_DURATION_SECONDS_MAX
  ) {
    throw new InvalidResponseError(
      `Schedule ${schedule.publicId} has out-of-range duration_seconds`,
    );
  }
  const kind = batchKindName(schedule.kind);
  const shardCount = schedule.shardCount ?? null;
  const nextShard = schedule.nextShard ?? null;
  const shardCoverage = shardCoverageView(schedule.shardCoverage, schedule.publicId);
  if ((shardCount === null) !== (nextShard === null)) {
    throw new InvalidResponseError(
      `Schedule ${schedule.publicId} shard_count and next_shard disagree`,
    );
  }
  if (kind === "fuzz") {
    if (shardCount !== null || shardCoverage !== null) {
      throw new InvalidResponseError(
        `Fuzz schedule ${schedule.publicId} must not include sharding fields`,
      );
    }
  } else {
    if (shardCount === null || nextShard === null || shardCoverage === null) {
      throw new InvalidResponseError(
        `Mutation schedule ${schedule.publicId} is missing sharding fields`,
      );
    }
    if (!isValidMutationShardCount(shardCount)) {
      throw new InvalidResponseError(`Schedule ${schedule.publicId} has out-of-range shard_count`);
    }
    if (!Number.isInteger(nextShard) || nextShard < 0 || nextShard >= shardCount) {
      throw new InvalidResponseError(`Schedule ${schedule.publicId} has out-of-range next_shard`);
    }
    if (shardCoverage.shardCount !== shardCount || shardCoverage.nextShard !== nextShard) {
      throw new InvalidResponseError(
        `Schedule ${schedule.publicId} shard_coverage disagrees with shard_count or next_shard`,
      );
    }
  }
  return {
    publicId: schedule.publicId,
    projectPublicId: schedule.projectPublicId,
    projectSlug: schedule.projectSlug,
    kind,
    capacityUnit: schedule.capacityUnit,
    daysOfWeek,
    startMinuteOfDay: schedule.startMinuteOfDay,
    timeZone: schedule.timeZone,
    durationSeconds: schedule.durationSeconds,
    enabled: schedule.enabled,
    createdAt: iso(schedule.createdAt),
    updatedAt: iso(schedule.updatedAt),
    shardCount,
    nextShard,
    shardCoverage,
    lastRun: scheduleLastRunView(schedule.lastRun, schedule.publicId),
  };
}

export function slotView(slot: Slot): SlotView {
  const startsAt = requireIso(slot.startsAt, "starts_at", missingScheduleTimestamp);
  const endsAt = requireIso(slot.endsAt, "ends_at", missingScheduleTimestamp);
  if (Date.parse(endsAt) <= Date.parse(startsAt)) {
    throw new InvalidResponseError(`Slot ${slot.publicId} ends_at is not after starts_at`);
  }
  const status = slotStatusName(slot.status);
  const schedulePublicId = slot.schedulePublicId ?? null;
  const scheduleDate = slot.scheduleDate ?? null;
  if ((schedulePublicId === null) !== (scheduleDate === null)) {
    throw new InvalidResponseError(
      `Slot ${slot.publicId} schedule_public_id and schedule_date disagree`,
    );
  }
  const runId = slot.runId === undefined ? null : requirePositiveId(slot.runId, "Slot.run_id");
  if ((status === "active" || status === "completed") && runId === null) {
    throw new InvalidResponseError(`Slot ${slot.publicId} in status ${status} is missing run_id`);
  }
  if ((status === "scheduled" || status === "missed") && runId !== null) {
    throw new InvalidResponseError(`Slot ${slot.publicId} in status ${status} cannot have run_id`);
  }
  const context = `Slot ${slot.publicId}`;
  const runState = slot.runState === undefined ? null : runStateName(slot.runState, context);
  if ((runId === null) !== (runState === null)) {
    throw new InvalidResponseError(`${context} run_id and run_state disagree`);
  }
  const kind = batchKindName(slot.kind);
  const shardIndex = slot.shardIndex ?? null;
  const shardCount = slot.shardCount ?? null;
  if ((shardIndex === null) !== (shardCount === null)) {
    throw new InvalidResponseError(`Slot ${slot.publicId} shard_index and shard_count disagree`);
  }
  if (shardCount !== null) {
    if (kind !== "mutation") {
      throw new InvalidResponseError(`Non-mutation slot ${slot.publicId} cannot have a shard`);
    }
    if (runId === null) {
      throw new InvalidResponseError(`Unstarted slot ${slot.publicId} cannot have a shard`);
    }
    if (!isValidMutationShardCount(shardCount)) {
      throw new InvalidResponseError(`Slot ${slot.publicId} has out-of-range shard_count`);
    }
    if (
      shardIndex === null ||
      !Number.isInteger(shardIndex) ||
      shardIndex < 0 ||
      shardIndex >= shardCount
    ) {
      throw new InvalidResponseError(`Slot ${slot.publicId} has out-of-range shard_index`);
    }
  }
  return {
    publicId: slot.publicId,
    projectPublicId: slot.projectPublicId,
    projectSlug: slot.projectSlug,
    schedulePublicId,
    scheduleDate,
    scheduleTimeZone: slot.scheduleTimeZone ?? null,
    kind,
    capacityUnit: slot.capacityUnit,
    startsAt,
    endsAt,
    status,
    runId,
    runPublicId: slot.runPublicId ?? null,
    runState,
    hasCrashedJob: slot.hasCrashedJob,
    failureReason: runFailureReason(slot.failureReason, runState, context),
    createdAt: iso(slot.createdAt),
    updatedAt: iso(slot.updatedAt),
    shardIndex,
    shardCount,
  };
}

function slotRunView(run: DomainRun): SlotRunView {
  return {
    id: requirePositiveId(run.id, "DomainRun"),
    publicId: run.publicId,
    state: enumName(RunState, run.state),
    cancelReason:
      run.cancelReason === undefined ? null : enumName(RunCancelReason, run.cancelReason),
    refName: run.refName,
    headSha: run.headSha,
    actor: run.actor,
    createdAt: iso(run.createdAt),
    startedAt: iso(run.startedAt),
    finishedAt: iso(run.finishedAt),
  };
}

function slotJobView(job: DomainJob): SlotJobView {
  return {
    id: requirePositiveId(job.id, "DomainJob"),
    publicId: job.publicId,
    name: job.name,
    targetName: stripJobKindPrefix(job.name),
    kind: enumName(JobKind, job.kind),
    state: enumName(JobState, job.state),
    attempt: job.attempt,
    maxAttempts: job.maxAttempts,
    exitCode: job.exitCode ?? null,
    budgetSeconds: parseJobBudgetSeconds(job.specJson),
    shard: parseJobShard(job.specJson),
    startedAt: iso(job.startedAt),
    stoppingAt: iso(job.stoppingAt),
    finishedAt: iso(job.finishedAt),
  };
}

export async function listProjectOptions(): Promise<ProjectScheduleOption[]> {
  const client = projects();
  const collected: ProjectScheduleOption[] = [];
  let after: bigint | undefined = undefined;

  for (let page = 0; page < PROJECTS_MAX_PAGES; page += 1) {
    const response: ListDomainProjectsResponse = await unary(client, client.listDomainProjects, {
      includeDisabled: false,
      after,
      limit: PROJECTS_PAGE_LIMIT,
    });
    if (response.projects.length > PROJECTS_PAGE_LIMIT) {
      throw new InvalidResponseError(
        `ListDomainProjects returned ${response.projects.length} projects for limit ` +
          `${PROJECTS_PAGE_LIMIT}`,
      );
    }
    let lastId: bigint | undefined = after;
    for (const item of response.projects) {
      const option = projectScheduleOption(item);
      if (option === null || !item.project) {
        throw new InvalidResponseError("ListDomainProjects returned an item without a project");
      }
      if (item.project.id <= 0n) {
        throw new InvalidResponseError("ListDomainProjects returned a non-positive project id");
      }
      if (lastId !== undefined && item.project.id <= lastId) {
        throw new InvalidResponseError("ListDomainProjects ids must be strictly ascending");
      }
      lastId = item.project.id;
      collected.push(option);
    }
    if (response.nextAfter === undefined) {
      break;
    }
    if (after !== undefined && response.nextAfter <= after) {
      throw new InvalidResponseError("ListDomainProjects next_after did not advance");
    }
    if (lastId !== undefined && response.nextAfter !== lastId) {
      throw new InvalidResponseError(
        "ListDomainProjects next_after must match the last project id",
      );
    }
    after = response.nextAfter;
  }

  return collected.sort((a, b) => a.slug.localeCompare(b.slug));
}

export async function listWorkerOptions(): Promise<WorkerOption[]> {
  const client = control();
  const response = await unary(client, client.listWorkers, { limit: WORKERS_LIMIT });
  if (response.workers.length > WORKERS_LIMIT) {
    throw new InvalidResponseError(
      `ListWorkers returned ${response.workers.length} workers for limit ${WORKERS_LIMIT}`,
    );
  }
  return response.workers
    .filter((worker) => worker.status !== WorkerStatus.REVOKED)
    .map(workerOption)
    .sort((a, b) => {
      const aScore = (a.status === "online" ? 2 : 0) + (a.fuzzCapable ? 1 : 0);
      const bScore = (b.status === "online" ? 2 : 0) + (b.fuzzCapable ? 1 : 0);
      return bScore - aScore || a.name.localeCompare(b.name);
    });
}

export async function listSchedules(): Promise<ScheduleView[]> {
  const client = schedules();
  const response = await unary(client, client.listSchedules, {
    includeDisabled: true,
    limit: SCHEDULES_LIMIT,
  });
  if (response.schedules.length > SCHEDULES_LIMIT) {
    throw new InvalidResponseError(
      `ListSchedules returned ${response.schedules.length} schedules for limit ${SCHEDULES_LIMIT}`,
    );
  }
  return response.schedules.map(scheduleView);
}

export async function listCiSchedules(projectPublicId?: string): Promise<CiScheduleView[]> {
  if (projectPublicId !== undefined) {
    invariant(
      isValidUuid(projectPublicId),
      "listCiSchedules requires a valid project UUID when provided",
    );
  }
  const client = schedules();
  const response = await unary(
    client,
    client.listCiSchedules,
    projectPublicId !== undefined ? { projectPublicId } : {},
  );
  return response.schedules.map(ciScheduleView);
}

export async function listCiScheduleRunsForWeek(
  weekStartDateKey: string,
): Promise<CiScheduleRunsView[]> {
  const { weekRangeStart, weekRangeEnd } = weekRangeInAnyTimeZone(weekStartDateKey);
  const client = schedules();
  const response = await unary(client, client.listCiScheduleRuns, {
    rangeStart: Timestamp.fromDate(weekRangeStart),
    rangeEnd: Timestamp.fromDate(weekRangeEnd),
  });
  return response.schedules.map(ciScheduleRunsView);
}

export async function listProjectSchedulesByKind(
  projectPublicId: string,
  kind: BatchKindName,
): Promise<ScheduleView[]> {
  invariant(
    isValidUuid(projectPublicId),
    "listProjectSchedulesByKind requires a valid project UUID",
  );
  const client = schedules();
  const response = await unary(client, client.listSchedules, {
    projectPublicId,
    includeDisabled: true,
    limit: SCHEDULES_LIMIT,
  });
  if (response.schedules.length > SCHEDULES_LIMIT) {
    throw new InvalidResponseError(
      `ListSchedules returned ${response.schedules.length} schedules for limit ${SCHEDULES_LIMIT}`,
    );
  }
  return response.schedules.map(scheduleView).filter((schedule) => schedule.kind === kind);
}

function weekRangeInAnyTimeZone(weekStartDateKey: string) {
  return {
    weekRangeStart: new Date(`${addDaysToDateKey(weekStartDateKey, -1)}T00:00:00.000Z`),
    weekRangeEnd: new Date(`${addDaysToDateKey(weekStartDateKey, 8)}T00:00:00.000Z`),
  };
}

async function listSlotsRange(
  startDate: Date,
  endDate: Date,
  options: { excludeCancelled?: boolean } = {},
): Promise<SlotView[]> {
  const startMs = startDate.getTime();
  const endMs = endDate.getTime();
  invariant(
    Number.isFinite(startMs) && Number.isFinite(endMs) && endMs > startMs,
    "listSlotsRange requires valid ordered dates",
  );
  invariant(
    endMs - startMs <= MAX_SINGLE_RANGE_MS,
    "listSlotsRange span must not exceed MAX_SINGLE_RANGE_MS",
  );
  const client = schedules();
  const response = await unary(client, client.listSlots, {
    rangeStart: Timestamp.fromDate(startDate),
    rangeEnd: Timestamp.fromDate(endDate),
    excludeCancelled: options.excludeCancelled ?? false,
    limit: SLOTS_LIMIT,
  });
  if (response.slots.length > SLOTS_LIMIT) {
    throw new InvalidResponseError(
      `ListSlots returned ${response.slots.length} slots for limit ${SLOTS_LIMIT}`,
    );
  }
  return response.slots.map(slotView);
}

export async function listUpcomingSlots(now: Date): Promise<SlotView[]> {
  const nowMs = now.getTime();
  invariant(Number.isFinite(nowMs), "listUpcomingSlots requires a valid Date");
  const horizonStart = new Date(nowMs - MS_PER_DAY);
  const horizonEnd = new Date(nowMs + (MATERIALIZE_HORIZON_DAYS + 2) * MS_PER_DAY);
  return listSlotsRange(horizonStart, horizonEnd, { excludeCancelled: true });
}

export async function listSlotsForWeekAndHorizon(
  weekStartDateKey: string,
  now: Date,
): Promise<SlotView[]> {
  const { weekRangeStart, weekRangeEnd } = weekRangeInAnyTimeZone(weekStartDateKey);
  const horizonStart = new Date(now.getTime() - MS_PER_DAY);
  const horizonEnd = new Date(now.getTime() + (MATERIALIZE_HORIZON_DAYS + 2) * MS_PER_DAY);

  const weekInsideHorizon =
    weekRangeStart.getTime() >= horizonStart.getTime() &&
    weekRangeEnd.getTime() <= horizonEnd.getTime();
  if (weekInsideHorizon) {
    return listSlotsRange(horizonStart, horizonEnd);
  }

  const [weekSlots, horizonSlots] = await Promise.all([
    listSlotsRange(weekRangeStart, weekRangeEnd),
    listSlotsRange(horizonStart, horizonEnd),
  ]);
  const byId = new Map<string, SlotView>();
  for (const slot of [...weekSlots, ...horizonSlots]) {
    byId.set(slot.publicId, slot);
  }
  return [...byId.values()].sort((a, b) => Date.parse(a.startsAt) - Date.parse(b.startsAt));
}

export async function getSlotDetail(publicId: string): Promise<SlotDetailView | null> {
  const client = schedules();
  try {
    const response = await unary(client, client.getSlot, { publicId });
    if (!response.slot) {
      throw new InvalidResponseError("GetSlot returned no slot");
    }
    return {
      slot: slotView(response.slot),
      schedule: response.schedule ? scheduleView(response.schedule) : null,
      run: response.run ? slotRunView(response.run) : null,
      jobs: response.jobs.map(slotJobView),
    };
  } catch (caught) {
    const info = describeGrpcError(caught);
    if (info.isNotFound) {
      return null;
    }
    throw caught;
  }
}

export interface CreateScheduleInput {
  projectPublicId: string;
  kind: BatchKindName;
  capacityUnit: string;
  daysOfWeek: DaysOfWeekValue;
  startMinuteOfDay: number;
  timeZone: string;
  durationSeconds: number;
  enabled: boolean;
  shardCount?: number | null;
}

export async function createSchedule(
  token: string,
  input: CreateScheduleInput,
): Promise<{ schedule: ScheduleView; materializedSlots: SlotView[] }> {
  invariant(isValidUuid(input.projectPublicId), "createSchedule requires a valid project UUID");
  invariant(isValidCapacityUnit(input.capacityUnit), "createSchedule requires a valid unit");
  invariant(hasAnyDaySelected(input.daysOfWeek), "createSchedule requires at least one day");
  invariant(
    Number.isInteger(input.startMinuteOfDay) &&
      input.startMinuteOfDay >= 0 &&
      input.startMinuteOfDay < MINUTES_PER_DAY,
    "createSchedule requires startMinuteOfDay in 0..1439",
  );
  invariant(isValidIanaTimeZone(input.timeZone), "createSchedule requires a valid IANA time zone");
  invariant(
    Number.isInteger(input.durationSeconds) &&
      input.durationSeconds >= 1 &&
      input.durationSeconds <= SCHEDULE_DURATION_SECONDS_MAX,
    "createSchedule requires durationSeconds in 1..86400",
  );
  if (input.shardCount !== undefined && input.shardCount !== null) {
    invariant(
      input.kind === "mutation" && isValidMutationShardCount(input.shardCount),
      "createSchedule requires shardCount in 1..31 for mutation schedules",
    );
  }
  const client = schedules();
  const response = await unary(
    client,
    client.createSchedule,
    {
      projectPublicId: input.projectPublicId,
      kind: toBatchKindChoice(input.kind),
      capacityUnit: input.capacityUnit,
      daysOfWeek: input.daysOfWeek,
      startMinuteOfDay: input.startMinuteOfDay,
      timeZone: input.timeZone,
      durationSeconds: input.durationSeconds,
      enabled: input.enabled,
      shardCount:
        input.kind === "mutation" && input.shardCount !== undefined && input.shardCount !== null
          ? input.shardCount
          : undefined,
    },
    { metadata: authMetadata(token) },
  );
  if (!response.schedule) {
    throw new InvalidResponseError("CreateSchedule returned no schedule");
  }
  return {
    schedule: scheduleView(response.schedule),
    materializedSlots: response.materializedSlots.map(slotView),
  };
}

export interface UpdateScheduleInput {
  publicId: string;
  kind: BatchKindName;
  capacityUnit: string;
  daysOfWeek: DaysOfWeekValue;
  startMinuteOfDay: number;
  timeZone: string;
  durationSeconds: number;
  enabled: boolean;
  shardCount?: number | null;
}

export async function updateSchedule(
  token: string,
  input: UpdateScheduleInput,
): Promise<{ schedule: ScheduleView; materializedSlots: SlotView[] }> {
  invariant(isValidUuid(input.publicId), "updateSchedule requires a valid schedule UUID");
  invariant(isValidCapacityUnit(input.capacityUnit), "updateSchedule requires a valid unit");
  invariant(hasAnyDaySelected(input.daysOfWeek), "updateSchedule requires at least one day");
  invariant(
    Number.isInteger(input.startMinuteOfDay) &&
      input.startMinuteOfDay >= 0 &&
      input.startMinuteOfDay < MINUTES_PER_DAY,
    "updateSchedule requires startMinuteOfDay in 0..1439",
  );
  invariant(isValidIanaTimeZone(input.timeZone), "updateSchedule requires a valid IANA time zone");
  invariant(
    Number.isInteger(input.durationSeconds) &&
      input.durationSeconds >= 1 &&
      input.durationSeconds <= SCHEDULE_DURATION_SECONDS_MAX,
    "updateSchedule requires durationSeconds in 1..86400",
  );
  if (input.shardCount !== undefined && input.shardCount !== null) {
    invariant(
      input.kind === "mutation" && isValidMutationShardCount(input.shardCount),
      "updateSchedule requires shardCount in 1..31 for mutation schedules",
    );
  }
  const client = schedules();
  const response = await unary(
    client,
    client.updateSchedule,
    {
      publicId: input.publicId,
      kind: toBatchKindChoice(input.kind),
      capacityUnit: input.capacityUnit,
      daysOfWeek: input.daysOfWeek,
      startMinuteOfDay: input.startMinuteOfDay,
      timeZone: input.timeZone,
      durationSeconds: input.durationSeconds,
      enabled: input.enabled,
      shardCount:
        input.kind === "mutation" && input.shardCount !== undefined && input.shardCount !== null
          ? input.shardCount
          : undefined,
    },
    { metadata: authMetadata(token) },
  );
  if (!response.schedule) {
    throw new InvalidResponseError("UpdateSchedule returned no schedule");
  }
  return {
    schedule: scheduleView(response.schedule),
    materializedSlots: response.materializedSlots.map(slotView),
  };
}

export async function setScheduleEnabled(
  token: string,
  publicId: string,
  enabled: boolean,
): Promise<ScheduleView> {
  invariant(isValidUuid(publicId), "setScheduleEnabled requires a valid schedule UUID");
  const client = schedules();
  const response = await unary(
    client,
    client.setScheduleEnabled,
    {
      publicId,
      switch: enabled ? { oneofKind: "on", on: {} } : { oneofKind: "off", off: {} },
    },
    { metadata: authMetadata(token) },
  );
  if (!response.schedule) {
    throw new InvalidResponseError("SetScheduleEnabled returned no schedule");
  }
  return scheduleView(response.schedule);
}

export interface BookSlotInput {
  projectPublicId: string;
  kind: BatchKindName;
  capacityUnit: string;
  startsAt: Date;
  endsAt: Date;
}

export async function bookSlot(token: string, input: BookSlotInput): Promise<SlotView> {
  invariant(isValidUuid(input.projectPublicId), "bookSlot requires a valid project UUID");
  invariant(isValidCapacityUnit(input.capacityUnit), "bookSlot requires a valid capacity unit");
  invariant(
    input.endsAt.getTime() > input.startsAt.getTime(),
    "bookSlot requires endsAt strictly after startsAt",
  );
  const client = schedules();
  const response = await unary(
    client,
    client.bookSlot,
    {
      projectPublicId: input.projectPublicId,
      kind: toBatchKindChoice(input.kind),
      capacityUnit: input.capacityUnit,
      startsAt: Timestamp.fromDate(input.startsAt),
      endsAt: Timestamp.fromDate(input.endsAt),
    },
    { metadata: authMetadata(token) },
  );
  if (!response.slot) {
    throw new InvalidResponseError("BookSlot returned no slot");
  }
  return slotView(response.slot);
}

export interface UpdateSlotInput {
  publicId: string;
  kind: BatchKindName;
  capacityUnit: string;
  startsAt: Date;
  endsAt: Date;
}

export async function updateSlot(token: string, input: UpdateSlotInput): Promise<SlotView> {
  invariant(isValidUuid(input.publicId), "updateSlot requires a valid slot UUID");
  invariant(isValidCapacityUnit(input.capacityUnit), "updateSlot requires a valid capacity unit");
  invariant(
    input.endsAt.getTime() > input.startsAt.getTime(),
    "updateSlot requires endsAt strictly after startsAt",
  );
  const client = schedules();
  const response = await unary(
    client,
    client.updateSlot,
    {
      publicId: input.publicId,
      kind: toBatchKindChoice(input.kind),
      capacityUnit: input.capacityUnit,
      startsAt: Timestamp.fromDate(input.startsAt),
      endsAt: Timestamp.fromDate(input.endsAt),
    },
    { metadata: authMetadata(token) },
  );
  if (!response.slot) {
    throw new InvalidResponseError("UpdateSlot returned no slot");
  }
  return slotView(response.slot);
}

export async function cancelSlot(token: string, publicId: string): Promise<SlotView> {
  invariant(isValidUuid(publicId), "cancelSlot requires a valid slot UUID");
  const client = schedules();
  const response = await unary(
    client,
    client.cancelSlot,
    { publicId },
    { metadata: authMetadata(token) },
  );
  if (!response.slot) {
    throw new InvalidResponseError("CancelSlot returned no slot");
  }
  return slotView(response.slot);
}

export async function startSlotNow(
  token: string,
  publicId: string,
): Promise<{ slot: SlotView; run: SlotRunView; jobs: SlotJobView[] }> {
  invariant(isValidUuid(publicId), "startSlotNow requires a valid slot UUID");
  const client = schedules();
  const response = await unary(
    client,
    client.startSlotNow,
    { publicId },
    { metadata: authMetadata(token) },
  );
  if (!response.slot || !response.run) {
    throw new InvalidResponseError("StartSlotNow returned an incomplete response");
  }
  return {
    slot: slotView(response.slot),
    run: slotRunView(response.run),
    jobs: response.jobs.map(slotJobView),
  };
}

export async function listRecentIdleRuns(limit = IDLE_RUNS_LIMIT): Promise<IdleRunView[]> {
  invariant(
    Number.isInteger(limit) && limit >= 1 && limit <= 100,
    "listRecentIdleRuns limit must be in 1..=100",
  );
  const client = control();
  const [response, listedProjects] = await Promise.all([
    unary(client, client.listRuns, {
      limit,
      triggerEvent: RunTriggerEvent.IDLE,
    }),
    listProjects(),
  ]);
  const slugById = new Map<string, string>(
    listedProjects.map((project) => [project.id.toString(), project.slug]),
  );
  return response.runs.map((raw) => {
    const id = requirePositiveId(raw.id, "Idle run");
    const projectId = requirePositiveId(raw.projectId, `Idle run ${id} project`);
    if (raw.triggerEvent !== RunTriggerEvent.IDLE) {
      throw new InvalidResponseError(
        `ListRuns(idle) returned run ${id} with non-idle trigger ${String(raw.triggerEvent)}`,
      );
    }
    const state = runStateName(raw.state, `idle run ${id}`);
    return {
      id,
      publicId: raw.publicId ?? null,
      projectId,
      projectSlug: slugById.get(projectId) ?? null,
      trigger: "idle",
      state,
      createdAt: iso(raw.createdAt),
      startedAt: iso(raw.startedAt),
      finishedAt: iso(raw.finishedAt),
    };
  });
}

export function scheduleProblem(caught: unknown): { status: number; message: string } {
  const info = describeGrpcError(caught);
  return {
    status: grpcStatusToHttp(info.code),
    message: info.isUnavailable
      ? "Schedule service is temporarily unavailable. Please try again."
      : info.message,
  };
}
