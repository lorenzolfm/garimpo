import type { ProjectWithTargets, Target } from "$lib/proto/garimpo/v1/projects";
import type { DomainJob, DomainRun } from "$lib/proto/garimpo/v1/runs";
import {
  BatchKind,
  SlotStatus,
  type BatchKindChoice,
  type DaysOfWeek,
  type Schedule,
  type Slot,
} from "$lib/proto/garimpo/v1/schedules";
import {
  JobKind,
  JobState,
  RunCancelReason,
  RunState,
  WorkerArch,
  WorkerStatus,
  type Worker,
} from "$lib/proto/garimpo/v1/types";
import { Timestamp } from "$lib/proto/google/protobuf/timestamp";
import {
  MATERIALIZE_HORIZON_DAYS,
  addDaysToDateKey,
  parseJobBudgetSeconds,
  stripJobKindPrefix,
  type BatchKindName,
  type DaysOfWeekValue,
  type ProjectScheduleOption,
  type ScheduleView,
  type SlotDetailView,
  type SlotJobView,
  type SlotRunView,
  type SlotStatusName,
  type SlotView,
  type TargetView,
  type WorkerOption,
} from "$lib/schedule";
import {
  InvalidResponseError,
  authMetadata,
  control,
  describeGrpcError,
  grpcStatusToHttp,
  projects,
  schedules,
  unary,
} from "$lib/server/grpc";

const PROJECTS_LIMIT = 200;
const WORKERS_LIMIT = 200;
const SCHEDULES_LIMIT = 256;
const SLOTS_LIMIT = 500;
const MAX_SINGLE_RANGE_MS = 88 * 24 * 60 * 60 * 1000;
const MS_PER_DAY = 24 * 60 * 60 * 1000;

function iso(timestamp: Timestamp | undefined): string | null {
  return timestamp === undefined ? null : Timestamp.toDate(timestamp).toISOString();
}

function requireIso(timestamp: Timestamp | undefined, field: string): string {
  const value = iso(timestamp);
  if (value === null) {
    throw new InvalidResponseError(`Schedule response missing required timestamp '${field}'`);
  }
  return value;
}

function enumName(names: object, value: number): string {
  const name: unknown = (names as Record<number, unknown>)[value];
  return typeof name === "string" ? name.toLowerCase() : `unknown(${value})`;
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
  return {
    publicId: item.project.publicId,
    slug: item.project.slug,
    enabled: item.project.enabled,
    targets: item.targets.map(targetView),
  };
}

function workerOption(worker: Worker): WorkerOption {
  return {
    name: worker.name,
    status: enumName(WorkerStatus, worker.status),
    arch: enumName(WorkerArch, worker.arch),
    fuzzCapable: worker.capabilities?.fuzz ?? false,
    paused: worker.paused,
  };
}

export function scheduleView(schedule: Schedule): ScheduleView {
  return {
    publicId: schedule.publicId,
    projectPublicId: schedule.projectPublicId,
    projectSlug: schedule.projectSlug,
    kind: batchKindName(schedule.kind),
    capacityUnit: schedule.capacityUnit,
    daysOfWeek: daysOfWeekView(schedule.daysOfWeek),
    startMinuteOfDay: schedule.startMinuteOfDay,
    timeZone: schedule.timeZone,
    durationSeconds: schedule.durationSeconds,
    enabled: schedule.enabled,
    createdAt: iso(schedule.createdAt),
    updatedAt: iso(schedule.updatedAt),
  };
}

export function slotView(slot: Slot): SlotView {
  return {
    publicId: slot.publicId,
    projectPublicId: slot.projectPublicId,
    projectSlug: slot.projectSlug,
    schedulePublicId: slot.schedulePublicId ?? null,
    scheduleDate: slot.scheduleDate ?? null,
    scheduleTimeZone: slot.scheduleTimeZone ?? null,
    kind: batchKindName(slot.kind),
    capacityUnit: slot.capacityUnit,
    startsAt: requireIso(slot.startsAt, "starts_at"),
    endsAt: requireIso(slot.endsAt, "ends_at"),
    status: slotStatusName(slot.status),
    runId: slot.runId !== undefined && slot.runId > 0n ? slot.runId.toString() : null,
    runPublicId: slot.runPublicId ?? null,
    runState: slot.runState === undefined ? null : enumName(RunState, slot.runState),
    hasCrashedJob: slot.hasCrashedJob,
    createdAt: iso(slot.createdAt),
    updatedAt: iso(slot.updatedAt),
  };
}

function slotRunView(run: DomainRun): SlotRunView {
  return {
    id: run.id > 0n ? run.id.toString() : "",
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
    id: job.id > 0n ? job.id.toString() : "",
    publicId: job.publicId,
    name: job.name,
    targetName: stripJobKindPrefix(job.name),
    kind: enumName(JobKind, job.kind),
    state: enumName(JobState, job.state),
    attempt: job.attempt,
    maxAttempts: job.maxAttempts,
    exitCode: job.exitCode ?? null,
    budgetSeconds: parseJobBudgetSeconds(job.specJson),
    startedAt: iso(job.startedAt),
    stoppingAt: iso(job.stoppingAt),
    finishedAt: iso(job.finishedAt),
  };
}

export async function listProjectOptions(): Promise<ProjectScheduleOption[]> {
  const client = projects();
  const response = await unary(client, client.listDomainProjects, {
    includeDisabled: false,
    limit: PROJECTS_LIMIT,
  });
  return response.projects
    .map(projectScheduleOption)
    .filter((item): item is ProjectScheduleOption => item !== null)
    .sort((a, b) => a.slug.localeCompare(b.slug));
}

export async function listWorkerOptions(): Promise<WorkerOption[]> {
  const client = control();
  const response = await unary(client, client.listWorkers, { limit: WORKERS_LIMIT });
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
  return response.schedules.map(scheduleView);
}

async function listSlotsRange(startDate: Date, endDate: Date): Promise<SlotView[]> {
  const client = schedules();
  const response = await unary(client, client.listSlots, {
    rangeStart: Timestamp.fromDate(startDate),
    rangeEnd: Timestamp.fromDate(endDate),
    excludeCancelled: false,
    limit: SLOTS_LIMIT,
  });
  return response.slots.map(slotView);
}

export async function listSlotsForWeekAndHorizon(
  weekStartDateKey: string,
  now: Date,
): Promise<SlotView[]> {
  const weekRangeStart = new Date(`${addDaysToDateKey(weekStartDateKey, -1)}T00:00:00.000Z`);
  const weekRangeEnd = new Date(`${addDaysToDateKey(weekStartDateKey, 8)}T00:00:00.000Z`);
  const horizonStart = new Date(now.getTime() - MS_PER_DAY);
  const horizonEnd = new Date(now.getTime() + (MATERIALIZE_HORIZON_DAYS + 2) * MS_PER_DAY);

  const combinedStart = new Date(Math.min(weekRangeStart.getTime(), horizonStart.getTime()));
  const combinedEnd = new Date(Math.max(weekRangeEnd.getTime(), horizonEnd.getTime()));

  if (combinedEnd.getTime() - combinedStart.getTime() <= MAX_SINGLE_RANGE_MS) {
    return listSlotsRange(combinedStart, combinedEnd);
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
}

export async function createSchedule(
  token: string,
  input: CreateScheduleInput,
): Promise<{ schedule: ScheduleView; materializedSlots: SlotView[] }> {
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
}

export async function updateSchedule(
  token: string,
  input: UpdateScheduleInput,
): Promise<{ schedule: ScheduleView; materializedSlots: SlotView[] }> {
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

export function scheduleProblem(caught: unknown): { status: number; message: string } {
  const info = describeGrpcError(caught);
  return {
    status: grpcStatusToHttp(info.code),
    message: info.isUnavailable
      ? "Schedule service is temporarily unavailable. Please try again."
      : info.message,
  };
}
