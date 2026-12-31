import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";
import { formatDuration as formatSecondsDuration } from "$lib/format";
import { assertInvariant, assertNever } from "$lib/invariant";
import { runCancelReasonLabel, runStateLabel, workerArchLabel } from "$lib/labels";
import {
  formatExactCores,
  workerStatusTone,
  type WorkerBatchLaneView,
  type WorkerStatusName,
} from "$lib/machines";
import { stateTone } from "$lib/runs";
import {
  MUTATION_SHARD_COUNT_MAX,
  MUTATION_SHARD_COUNT_MIN,
  formatShardLabel,
  isValidMutationShardCount,
} from "$lib/shard-label";
import { isNullableTrimmedUuid as isValidUuid } from "$lib/uuid";

export {
  MUTATION_SHARD_COUNT_MAX,
  MUTATION_SHARD_COUNT_MIN,
  formatShardLabel,
  isValidMutationShardCount,
  isValidUuid,
};

export type BatchKindName = "fuzz" | "mutation";
export type CiScheduleReadiness =
  "ready" | "project_disabled" | "app_not_installed" | "missing_branch_head";
export type SlotStatusName = "scheduled" | "active" | "completed" | "cancelled" | "missed";
export type SlotDisplayState =
  "booked" | "running" | "done" | "crashed" | "failed" | "missed" | "cancelled";
export type RepeatMode = "once" | "every_night" | "chosen_days";

export const WEEKDAY_KEYS = [
  "monday",
  "tuesday",
  "wednesday",
  "thursday",
  "friday",
  "saturday",
  "sunday",
] as const;

export type WeekdayKey = (typeof WEEKDAY_KEYS)[number];
export type DaysOfWeekValue = Record<WeekdayKey, boolean>;

export const WEEKDAY_LABELS: Record<WeekdayKey, { short: string; full: string }> = {
  monday: { short: "Mon", full: "Monday" },
  tuesday: { short: "Tue", full: "Tuesday" },
  wednesday: { short: "Wed", full: "Wednesday" },
  thursday: { short: "Thu", full: "Thursday" },
  friday: { short: "Fri", full: "Friday" },
  saturday: { short: "Sat", full: "Saturday" },
  sunday: { short: "Sun", full: "Sunday" },
};

export const MATERIALIZE_HORIZON_DAYS = 35;
export const SCHEDULE_DURATION_SECONDS_MIN = 60;
export const SCHEDULE_DURATION_SECONDS_MAX = 86_400;
export const MUTATION_SHARD_COUNT_DEFAULT = 7;
export const MUTATION_SHARD_PRESETS = [1, 4, 7, 14] as const;
export const DURATION_PRESETS_MINUTES = [60, 120, 240, 480] as const;
export const CALENDAR_HOURS = [
  0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
] as const;
export const COMMON_TIME_ZONES = [
  "UTC",
  "America/Sao_Paulo",
  "America/New_York",
  "America/Chicago",
  "America/Denver",
  "America/Los_Angeles",
  "Europe/London",
  "Europe/Berlin",
  "Europe/Paris",
  "Asia/Tokyo",
  "Asia/Singapore",
  "Australia/Sydney",
] as const;

const DATE_KEY_PATTERN = /^(\d{4})-(\d{2})-(\d{2})$/;
const DATE_KEY_YEAR_MIN = 1970;
const DATE_KEY_YEAR_MAX = 9998;
const TIME_OF_DAY_PATTERN = /^([01]\d|2[0-3]):([0-5]\d)$/;
const CAPACITY_UNIT_PATTERN = /^[a-z0-9]([a-z0-9_-]{0,62}[a-z0-9])?$/;
const IANA_TIME_ZONE_PATTERN = /^[A-Za-z0-9_+.-]+(\/[A-Za-z0-9_+.-]+)*$/;
const IANA_TIME_ZONE_DOT_SEGMENT_PATTERN = /(^|\/)\.\.?(\/|$)/;
const IANA_TIME_ZONE_BYTES_MAX = 64;
const MINUTES_PER_DAY = 1440;
const MS_PER_MINUTE = 60_000;
const MS_PER_SECOND = 1_000;
const MS_PER_DAY = 86_400_000;
const PARTS_FORMATTERS_MAX = 64;

assertInvariant(WEEKDAY_KEYS.length === 7, "WEEKDAY_KEYS must have 7 days");
assertInvariant(CALENDAR_HOURS.length === 24, "CALENDAR_HOURS must have 24 hours");
assertInvariant(
  CALENDAR_HOURS[0] === 0 && CALENDAR_HOURS[CALENDAR_HOURS.length - 1] === 23,
  "CALENDAR_HOURS must span 0..=23",
);
assertInvariant(MATERIALIZE_HORIZON_DAYS > 0, "MATERIALIZE_HORIZON_DAYS must be positive");
assertInvariant(
  SCHEDULE_DURATION_SECONDS_MIN > 0 &&
    SCHEDULE_DURATION_SECONDS_MIN < SCHEDULE_DURATION_SECONDS_MAX,
  "SCHEDULE_DURATION_SECONDS bounds must be ordered",
);
assertInvariant(
  MUTATION_SHARD_COUNT_MIN === 1 &&
    MUTATION_SHARD_COUNT_DEFAULT >= MUTATION_SHARD_COUNT_MIN &&
    MUTATION_SHARD_COUNT_DEFAULT <= MUTATION_SHARD_COUNT_MAX,
  "MUTATION_SHARD_COUNT bounds must be valid",
);
assertInvariant(MINUTES_PER_DAY === 24 * 60, "MINUTES_PER_DAY must be 1440");
assertInvariant(DATE_KEY_YEAR_MIN < DATE_KEY_YEAR_MAX, "DATE_KEY_YEAR bounds must be ordered");

export interface TargetView {
  publicId: string;
  name: string;
  kind: string;
  cpuMillicores: number;
  memoryMib: number;
  defaultDurationSeconds: number;
  enabled: boolean;
}

export type ProjectConfigState =
  { status: "not_synced" } | { status: "synced"; targets: TargetView[] };

export interface ProjectScheduleOption {
  publicId: string;
  slug: string;
  enabled: boolean;
  config: ProjectConfigState;
  configSyncError?: string | null;
}

export interface WorkerOption {
  name: string;
  status: WorkerStatusName;
  arch: string;
  fuzzCapable: boolean;
  paused: boolean;
  batchLane: WorkerBatchLaneView | null;
}

export interface MutationShardView {
  index: number;
  count: number;
}

export interface ShardCycleCoverageView {
  shardCount: number;
  nextShard: number;
  recentSlotsCount: number;
  coveredShards: number[];
}

export type RunStateName =
  "held" | "pending" | "waiting" | "running" | "succeeded" | "failed" | "cancelled";

export interface ScheduleLastRunView {
  runId: string;
  runPublicId: string;
  state: RunStateName;
  startedAt: string | null;
  finishedAt: string | null;
  failureReason: string | null;
}

export interface ScheduleView {
  publicId: string;
  projectPublicId: string;
  projectSlug: string;
  kind: BatchKindName;
  capacityUnit: string;
  daysOfWeek: DaysOfWeekValue;
  startMinuteOfDay: number;
  timeZone: string;
  durationSeconds: number;
  enabled: boolean;
  createdAt: string | null;
  updatedAt: string | null;
  shardCount: number | null;
  nextShard: number | null;
  shardCoverage: ShardCycleCoverageView | null;
  lastRun: ScheduleLastRunView | null;
}

export interface CiScheduleLastRunView {
  runId: string;
  scheduledAt: string;
}

export interface CiScheduleView {
  publicId: string;
  projectPublicId: string;
  projectSlug: string;
  name: string | null;
  cronExpression: string;
  refName: string;
  branch: string;
  timeZone: string;
  nextRunAt: string | null;
  lastFiredAt: string | null;
  lastRun: CiScheduleLastRunView | null;
  readiness: CiScheduleReadiness;
  createdAt: string | null;
  updatedAt: string | null;
}

export function ciScheduleReadinessLabel(readiness: CiScheduleReadiness): string {
  switch (readiness) {
    case "ready":
      return "Ready";
    case "project_disabled":
      return "Project disabled";
    case "app_not_installed":
      return "App not installed";
    case "missing_branch_head":
      return "Missing branch head";
    default:
      return assertNever(readiness);
  }
}

export function ciScheduleReadinessTone(readiness: CiScheduleReadiness): StatusTone {
  switch (readiness) {
    case "ready":
      return "ok";
    case "project_disabled":
      return "warning";
    case "app_not_installed":
    case "missing_branch_head":
      return "error";
    default:
      return assertNever(readiness);
  }
}

export function filterCiSchedulesByProject<T extends { projectSlug: string }>(
  schedules: readonly T[],
  projectSlug: string | null,
): T[] {
  if (!projectSlug) {
    return [...schedules];
  }
  return schedules.filter((schedule) => schedule.projectSlug === projectSlug);
}

export interface IdleRunView {
  id: string;
  publicId: string | null;
  projectId: string;
  projectSlug: string | null;
  trigger: "idle";
  state: RunStateName;
  createdAt: string | null;
  startedAt: string | null;
  finishedAt: string | null;
}

export function isActiveIdleRun(run: Pick<IdleRunView, "state">): boolean {
  return (
    run.state === "held" ||
    run.state === "pending" ||
    run.state === "waiting" ||
    run.state === "running"
  );
}

export function filterIdleRuns(
  runs: readonly IdleRunView[],
  filters: Pick<ScheduleFilters, "project" | "kind">,
): IdleRunView[] {
  if (filters.kind === "mutation") {
    return [];
  }
  const project = filters.project?.toLowerCase();
  if (!project) {
    return [...runs];
  }
  return runs.filter((run) => run.projectSlug?.toLowerCase() === project);
}

export type CiScheduleSkipReason = Exclude<CiScheduleReadiness, "ready">;

export type CiScheduleOutcomeView =
  | { kind: "upcoming" }
  | { kind: "started"; runId: string; state: RunStateName }
  | { kind: "skipped"; reason: CiScheduleSkipReason }
  | { kind: "missed" };

export interface CiScheduleOccurrenceView {
  scheduledAt: string;
  outcome: CiScheduleOutcomeView;
}

export interface CiScheduleRunCounts {
  upcoming: number;
  started: number;
  skipped: number;
  missed: number;
}

export interface CiScheduleHourView extends CiScheduleRunCounts {
  startsAt: string;
}

export interface CiScheduleRunsView {
  schedulePublicId: string | null;
  projectPublicId: string;
  projectSlug: string;
  name: string | null;
  cronExpression: string;
  branch: string;
  timeZone: string;
  runs:
    | { kind: "each"; occurrences: CiScheduleOccurrenceView[] }
    | { kind: "hourly"; hours: CiScheduleHourView[] };
}

interface CiCalendarEntryBase {
  key: string;
  label: string;
  projectSlug: string;
  cronExpression: string;
  timeZone: string;
  readiness: CiScheduleReadiness;
}

export interface CiCalendarRun extends CiCalendarEntryBase {
  kind: "run";
  minuteOfDay: number;
  scheduledAt: string;
  outcome: CiScheduleOutcomeView;
}

export interface CiCalendarFrequentRuns extends CiCalendarEntryBase {
  kind: "frequent";
  counts: CiScheduleRunCounts;
}

export type CiCalendarEntry = CiCalendarRun | CiCalendarFrequentRuns;

function compareCiCalendarEntries(a: CiCalendarEntry, b: CiCalendarEntry): number {
  if (a.kind === "run" && b.kind === "run") {
    return Date.parse(a.scheduledAt) - Date.parse(b.scheduledAt) || a.key.localeCompare(b.key);
  }
  if (a.kind === b.kind) {
    return a.key.localeCompare(b.key);
  }
  return a.kind === "run" ? -1 : 1;
}

export function groupCiScheduleRunsByDay(
  schedules: readonly CiScheduleRunsView[],
  readinessByPublicId: ReadonlyMap<string, CiScheduleReadiness>,
  weekStartDateKey: string,
  timeZone: string,
): Record<string, CiCalendarEntry[]> {
  const byDay: Record<string, CiCalendarEntry[]> = {};
  for (const dateKey of weekDateKeys(weekStartDateKey)) {
    byDay[dateKey] = [];
  }
  for (const schedule of schedules) {
    const { projectSlug, cronExpression, branch } = schedule;
    const base = {
      label: schedule.name ?? cronExpression,
      projectSlug,
      cronExpression,
      timeZone: schedule.timeZone,
      readiness: readinessByPublicId.get(schedule.schedulePublicId ?? "") ?? "ready",
    };
    const scheduleKey = [projectSlug, cronExpression, branch, schedule.timeZone].join("|");
    if (schedule.runs.kind === "each") {
      for (const { scheduledAt, outcome } of schedule.runs.occurrences) {
        const { dateKey, minuteOfDay } = getTimeZoneDateParts(new Date(scheduledAt), timeZone);
        byDay[dateKey]?.push({
          ...base,
          kind: "run",
          key: `${scheduleKey}|${scheduledAt}`,
          minuteOfDay,
          scheduledAt,
          outcome,
        });
      }
      continue;
    }
    const countsByDay = new Map<string, CiScheduleRunCounts>();
    for (const hour of schedule.runs.hours) {
      const dateKey = localDateKey(new Date(hour.startsAt), timeZone);
      const counts = countsByDay.get(dateKey) ?? { upcoming: 0, started: 0, skipped: 0, missed: 0 };
      counts.upcoming += hour.upcoming;
      counts.started += hour.started;
      counts.skipped += hour.skipped;
      counts.missed += hour.missed;
      countsByDay.set(dateKey, counts);
    }
    for (const [dateKey, counts] of countsByDay) {
      byDay[dateKey]?.push({ ...base, kind: "frequent", key: scheduleKey, counts });
    }
  }
  for (const entries of Object.values(byDay)) {
    entries.sort(compareCiCalendarEntries);
  }
  return byDay;
}

export function hasCiScheduleRunsInWeek(
  schedules: readonly CiScheduleRunsView[],
  weekStartDateKey: string,
  timeZone: string,
): boolean {
  assertInvariant(
    parseDateKey(weekStartDateKey) !== null,
    "hasCiScheduleRunsInWeek requires a valid weekStartDateKey",
  );
  assertInvariant(
    isValidIanaTimeZone(timeZone),
    "hasCiScheduleRunsInWeek requires a valid IANA time zone",
  );
  const days = new Set(weekDateKeys(weekStartDateKey));
  for (const schedule of schedules) {
    switch (schedule.runs.kind) {
      case "each":
        for (const occurrence of schedule.runs.occurrences) {
          const at = new Date(occurrence.scheduledAt);
          assertInvariant(
            !Number.isNaN(at.getTime()),
            "CI schedule occurrence scheduledAt must be a valid date",
          );
          if (days.has(localDateKey(at, timeZone))) {
            return true;
          }
        }
        break;
      case "hourly":
        for (const hour of schedule.runs.hours) {
          const at = new Date(hour.startsAt);
          assertInvariant(
            !Number.isNaN(at.getTime()),
            "CI schedule hour startsAt must be a valid date",
          );
          if (days.has(localDateKey(at, timeZone))) {
            return true;
          }
        }
        break;
      default:
        return assertNever(schedule.runs);
    }
  }
  return false;
}

export function shouldShowEmptySlotsBanner(
  filters: ScheduleFilters,
  filteredSlotsCount: number,
  hasVisibleCiRuns: boolean,
): boolean {
  assertInvariant(Number.isInteger(filteredSlotsCount), "filteredSlotsCount must be an integer");
  assertInvariant(filteredSlotsCount >= 0, "filteredSlotsCount must be non-negative");
  if (!hasActiveScheduleFilters(filters)) {
    return false;
  }
  if (filteredSlotsCount > 0) {
    return false;
  }
  if (filters.machine || filters.kind) {
    return true;
  }
  assertInvariant(
    Boolean(filters.project),
    "active filter without machine or kind must have a project",
  );
  return !hasVisibleCiRuns;
}

export interface CiCalendarStatus {
  label: string;
  tone: StatusTone | "missed";
}

export function ciCalendarFrequentStatus(
  counts: CiScheduleRunCounts,
  readiness: CiScheduleReadiness,
): CiCalendarStatus {
  const isBlocked = readiness !== "ready" && counts.upcoming > 0;
  const upcomingLabel = isBlocked
    ? `won't run: ${ciScheduleReadinessLabel(readiness).toLowerCase()}`
    : "upcoming";
  const parts: Array<[number, string]> = [
    [counts.started, "started"],
    [counts.skipped, "skipped"],
    [counts.missed, "missed"],
    [counts.upcoming, upcomingLabel],
  ];
  const label = parts
    .filter(([count]) => count > 0)
    .map(([count, name]) => `${count} ${name}`)
    .join(" · ");
  if (counts.missed > 0) {
    return { label, tone: "missed" };
  }
  if (isBlocked) {
    return { label, tone: ciScheduleReadinessTone(readiness) };
  }
  return { label, tone: counts.skipped > 0 ? "warning" : "neutral" };
}

export function ciCalendarRunStatus(
  outcome: CiScheduleOutcomeView,
  readiness: CiScheduleReadiness,
): CiCalendarStatus {
  switch (outcome.kind) {
    case "upcoming":
      return readiness === "ready"
        ? { label: "Upcoming", tone: "neutral" }
        : {
            label: `Won't run: ${ciScheduleReadinessLabel(readiness).toLowerCase()}`,
            tone: ciScheduleReadinessTone(readiness),
          };
    case "started":
      return { label: runStateLabel(outcome.state), tone: stateTone(outcome.state) };
    case "skipped":
      return {
        label: `Skipped: ${ciScheduleReadinessLabel(outcome.reason).toLowerCase()}`,
        tone: "warning",
      };
    case "missed":
      return { label: "Missed", tone: "missed" };
    default:
      return assertNever(outcome);
  }
}

export interface SlotView {
  publicId: string;
  projectPublicId: string;
  projectSlug: string;
  schedulePublicId: string | null;
  scheduleDate: string | null;
  scheduleTimeZone: string | null;
  kind: BatchKindName;
  capacityUnit: string;
  startsAt: string;
  endsAt: string;
  status: SlotStatusName;
  runId: string | null;
  runPublicId: string | null;
  runState: RunStateName | null;
  hasCrashedJob: boolean;
  failureReason: string | null;
  createdAt: string | null;
  updatedAt: string | null;
  shardIndex: number | null;
  shardCount: number | null;
}

export interface SlotRunView {
  id: string;
  publicId: string;
  state: string;
  cancelReason: string | null;
  refName: string;
  headSha: string;
  actor: string;
  createdAt: string | null;
  startedAt: string | null;
  finishedAt: string | null;
}

export interface SlotJobView {
  id: string;
  publicId: string;
  name: string;
  targetName: string;
  kind: string;
  state: string;
  attempt: number;
  maxAttempts: number;
  exitCode: number | null;
  budgetSeconds: number | null;
  shard: MutationShardView | null;
  startedAt: string | null;
  stoppingAt: string | null;
  finishedAt: string | null;
}

export interface SlotDetailView {
  slot: SlotView;
  schedule: ScheduleView | null;
  run: SlotRunView | null;
  jobs: SlotJobView[];
}

export type SelectedSlotState =
  | { kind: "none" }
  | { kind: "loaded"; detail: SlotDetailView }
  | { kind: "missing" }
  | { kind: "error"; message: string };

export interface TargetSlice {
  target: TargetView;
  seconds: number;
}

export interface SlotCalendarSegment {
  slot: SlotView;
  displayState: SlotDisplayState;
  dateKey: string;
  startMinute: number;
  endMinute: number;
  continuesFromPreviousDay: boolean;
  continuesToNextDay: boolean;
  lane: number;
  laneCount: number;
}

export interface BookingCandidateInput {
  capacityUnit: string;
  repeat: RepeatMode;
  startDate: string;
  startTime: string;
  durationMinutes: number;
  timeZone: string;
  daysOfWeek: DaysOfWeekValue;
  excludeSlotPublicId?: string | null;
  excludeSchedulePublicId?: string | null;
}

export interface BookingConflict {
  slot: SlotView;
  candidateStartsAt: string;
  candidateEndsAt: string;
}

export type BookingConflictCheck =
  | { ok: true; occurrenceCount: number }
  | { ok: false; reason: "invalid_input" | "past_window"; message: string }
  | { ok: false; reason: "conflict"; message: string; conflicts: BookingConflict[] };

export interface NextUpSummary {
  running: SlotView[];
  next: SlotView | null;
}

export function isValidCapacityUnit(value: string): boolean {
  return CAPACITY_UNIT_PATTERN.test(value.trim());
}

export interface ScheduleFilters {
  machine?: string | null;
  project?: string | null;
  kind?: BatchKindName | null;
}

export function hasActiveScheduleFilters(filters: ScheduleFilters): boolean {
  return Boolean(filters.machine || filters.project || filters.kind);
}

type ScheduleItem = Pick<SlotView, "capacityUnit" | "projectSlug" | "kind">;

export function filtersForBooking(filters: ScheduleFilters, item: ScheduleItem) {
  return {
    machine: filters.machine === item.capacityUnit ? item.capacityUnit : null,
    project:
      filters.project?.toLowerCase() === item.projectSlug.toLowerCase() ? item.projectSlug : null,
    kind: filters.kind === item.kind ? item.kind : null,
  };
}

export function filterScheduleItems<T extends ScheduleItem>(
  items: readonly T[],
  filters: ScheduleFilters,
): T[] {
  const project = filters.project?.toLowerCase();
  return items.filter(
    (item) =>
      (!filters.machine || item.capacityUnit === filters.machine) &&
      (!project || item.projectSlug.toLowerCase() === project) &&
      (!filters.kind || item.kind === filters.kind),
  );
}

export function buildProjectChoices(
  projects: readonly Pick<ProjectScheduleOption, "slug">[],
  extraSlugs: readonly string[] = [],
): string[] {
  const seen = new Map<string, string>();
  for (const project of projects) {
    const trimmed = project.slug.trim();
    const key = trimmed.toLowerCase();
    if (trimmed.length > 0 && !seen.has(key)) {
      seen.set(key, trimmed);
    }
  }
  for (const rawSlug of extraSlugs) {
    const trimmed = rawSlug.trim();
    const key = trimmed.toLowerCase();
    if (trimmed.length > 0 && !seen.has(key)) {
      seen.set(key, trimmed);
    }
  }
  return [...seen.values()].sort((a, b) => a.localeCompare(b));
}

export function formatShardCoverageSummary(coverage: ShardCycleCoverageView): string {
  const covered = coverage.coveredShards.length;
  const total = coverage.shardCount;
  if (coverage.recentSlotsCount === 0) {
    return `0/${total} shards run yet`;
  }
  const slotWord = coverage.recentSlotsCount === 1 ? "slot" : "slots";
  return `${covered}/${total} shards in last ${coverage.recentSlotsCount} ${slotWord}`;
}

export function shardCoveragePercent(coverage: ShardCycleCoverageView): number {
  if (coverage.shardCount <= 0) {
    return 0;
  }
  return Math.min(100, Math.round((coverage.coveredShards.length / coverage.shardCount) * 100));
}

export function everyNightDays(): DaysOfWeekValue {
  return {
    monday: true,
    tuesday: true,
    wednesday: true,
    thursday: true,
    friday: true,
    saturday: true,
    sunday: true,
  };
}

export function isEveryNight(days: DaysOfWeekValue): boolean {
  return WEEKDAY_KEYS.every((key) => days[key]);
}

export function hasAnyDaySelected(days: DaysOfWeekValue): boolean {
  return WEEKDAY_KEYS.some((key) => days[key]);
}

export function slotDisplayState(
  slot: Pick<SlotView, "status" | "hasCrashedJob" | "runState">,
): SlotDisplayState {
  switch (slot.status) {
    case "scheduled":
      return "booked";
    case "active":
      return "running";
    case "completed":
      if (slot.hasCrashedJob) {
        return "crashed";
      }
      return slot.runState === "failed" || slot.runState === "cancelled" ? slot.runState : "done";
    case "missed":
      return "missed";
    case "cancelled":
      return "cancelled";
    default:
      return assertNever(slot.status);
  }
}

export interface SlotRunProblem {
  title: string;
  reason: string | null;
}

export function slotRunProblem({
  slot,
  run,
}: Pick<SlotDetailView, "slot" | "run">): SlotRunProblem | null {
  switch (slot.runState) {
    case "failed":
      return {
        title: slot.hasCrashedJob ? "Crash detected" : "Run failed",
        reason: slot.failureReason,
      };
    case "cancelled": {
      const cancelReason = run?.cancelReason ?? null;
      return {
        title: "Run cancelled",
        reason:
          slot.failureReason ?? (cancelReason === null ? null : runCancelReasonLabel(cancelReason)),
      };
    }
    case "held":
    case "pending":
    case "waiting":
    case "running":
    case "succeeded":
    case null:
      return null;
    default:
      return assertNever(slot.runState);
  }
}

export interface SlotStateVisual {
  label: string;
  tone: StatusTone;
  blockClass: string;
  dotClass: string;
}

export const SLOT_STATE_VISUALS: Record<SlotDisplayState, SlotStateVisual> = {
  booked: {
    label: "booked",
    tone: "warning",
    blockClass:
      "border-status-warning-border bg-status-warning-bg text-status-warning-text " +
      "hover:border-status-warning-dot/70",
    dotClass: "bg-status-warning-dot",
  },
  running: {
    label: "running",
    tone: "info",
    blockClass:
      "border-status-info-border bg-status-info-bg text-status-info-text " +
      "hover:border-status-info-dot/75",
    dotClass: "bg-status-info-dot",
  },
  done: {
    label: "done",
    tone: "ok",
    blockClass:
      "border-status-ok-border bg-status-ok-bg text-status-ok-text " +
      "hover:border-status-ok-dot/70",
    dotClass: "bg-status-ok-dot",
  },
  crashed: {
    label: "crashed",
    tone: "error",
    blockClass:
      "border-status-error-border bg-status-error-bg text-status-error-text " +
      "hover:border-status-error-dot/75",
    dotClass: "bg-status-error-dot",
  },
  failed: {
    label: "failed",
    tone: "error",
    blockClass:
      "border-status-error-border bg-status-error-bg text-status-error-text " +
      "hover:border-status-error-dot/75",
    dotClass: "bg-status-error-dot",
  },
  missed: {
    label: "missed",
    tone: "warning",
    blockClass:
      "border-status-missed-border bg-status-missed-bg text-status-missed-text " +
      "hover:border-status-missed-text",
    dotClass: "bg-status-missed-dot",
  },
  cancelled: {
    label: "cancelled",
    tone: "neutral",
    blockClass:
      "border-status-neutral-border bg-status-neutral-bg text-status-neutral-text " +
      "hover:border-border-strong",
    dotClass: "bg-status-neutral-dot",
  },
};

export function jobStateTone(state: string): StatusTone {
  switch (state) {
    case "succeeded":
      return "ok";
    case "crashed":
    case "failed":
    case "timed_out":
    case "worker_lost":
      return "error";
    case "running":
    case "leased":
      return "info";
    case "stopping":
    case "preempted":
    case "incomplete":
      return "warning";
    case "cancelled":
    default:
      return "neutral";
  }
}

export function batchKindLabel(kind: BatchKindName): string {
  return kind === "fuzz" ? "Fuzz" : "Mutation";
}

export function stripJobKindPrefix(jobName: string): string {
  const colonIndex = jobName.indexOf(":");
  if (colonIndex === -1) {
    return jobName;
  }
  const prefix = jobName.slice(0, colonIndex);
  if (prefix === "fuzz" || prefix === "mutation") {
    const rest = jobName.slice(colonIndex + 1);
    return rest.length > 0 ? rest : jobName;
  }
  return jobName;
}

export function parseJobBudgetSeconds(specJson: string): number | null {
  try {
    const parsed: unknown = JSON.parse(specJson);
    if (typeof parsed !== "object" || parsed === null) {
      return null;
    }
    const raw = (parsed as Record<string, unknown>).duration_seconds;
    if (typeof raw === "number" && Number.isFinite(raw) && raw > 0) {
      return Math.floor(raw);
    }
    return null;
  } catch {
    return null;
  }
}

export function parseJobShard(specJson: string): MutationShardView | null {
  try {
    const parsed: unknown = JSON.parse(specJson);
    if (typeof parsed !== "object" || parsed === null) {
      return null;
    }
    const record = parsed as Record<string, unknown>;
    const index = record.shard_index;
    const count = record.shard_count;
    if (typeof index !== "number" || typeof count !== "number") {
      return null;
    }
    if (
      !isValidMutationShardCount(count) ||
      !Number.isInteger(index) ||
      index < 0 ||
      index >= count
    ) {
      return null;
    }
    return { index, count };
  } catch {
    return null;
  }
}

export function enabledTargetsForKind(
  project: ProjectScheduleOption | undefined,
  kind: BatchKindName,
): TargetView[] {
  if (!project || project.config.status !== "synced") {
    return [];
  }
  return project.config.targets
    .filter((target) => target.enabled && target.kind === kind)
    .slice()
    .sort((a, b) => a.publicId.localeCompare(b.publicId) || a.name.localeCompare(b.name));
}

export type MissingTargetsNoticeContext =
  { kind: "booking" } | { kind: "slot"; fallbackSlug: string };

export function missingTargetsNotice(
  project: ProjectScheduleOption | undefined,
  kind: BatchKindName,
  context: MissingTargetsNoticeContext,
): string {
  if (!project) {
    if (context.kind === "booking") {
      return "Choose a project to preview its targets.";
    }
    return (
      `No enabled ${kind} targets are configured for ${context.fallbackSlug}. ` +
      `Enable at least one ${kind} target before starting this slot.`
    );
  }
  switch (project.config.status) {
    case "not_synced": {
      const noun = context.kind === "booking" ? "schedule" : "slot";
      if (project.configSyncError) {
        return (
          `${project.slug}'s garimpo.toml failed to sync: ${project.configSyncError}. ` +
          `Fix garimpo.toml on its default branch before starting this ${noun}.`
        );
      }
      return (
        `${project.slug}'s garimpo.toml has never been synced. ` +
        `Push garimpo.toml to its default branch to sync targets ` +
        `before starting this ${noun}.`
      );
    }
    case "synced": {
      const base =
        context.kind === "booking"
          ? `${project.slug} has no enabled ${kind} targets. ` +
            `You can save the schedule, but starting it requires at least one enabled target.`
          : `No enabled ${kind} targets are configured for ${project.slug}. ` +
            `Enable at least one ${kind} target before starting this slot.`;
      return project.configSyncError
        ? `${base} Latest garimpo.toml sync failed: ${project.configSyncError}.`
        : base;
    }
    default:
      return assertNever(project.config);
  }
}

export function allocateTargetSlices(
  durationSeconds: number,
  targets: readonly TargetView[],
): TargetSlice[] {
  if (targets.length === 0 || !Number.isFinite(durationSeconds) || durationSeconds <= 0) {
    return [];
  }
  const total = Math.floor(durationSeconds);
  const count = targets.length;
  const base = Math.floor(total / count);
  let extra = total % count;
  let allocatedSum = 0;
  const slices = targets.map((target) => {
    const allocated = extra > 0 ? base + 1 : base;
    if (extra > 0) {
      extra -= 1;
    }
    const seconds = Math.max(1, allocated);
    allocatedSum += seconds;
    return { target, seconds };
  });
  assertInvariant(extra === 0, "target slice remainder must be fully distributed");
  assertInvariant(slices.length === count, "slice count must equal target count");
  if (total >= count) {
    assertInvariant(allocatedSum === total, "allocated slice sum must equal total budget");
  }
  return slices;
}

export function isValidIanaTimeZone(timeZone: string): boolean {
  const trimmed = timeZone.trim();
  if (
    trimmed.length === 0 ||
    trimmed.length > IANA_TIME_ZONE_BYTES_MAX ||
    !IANA_TIME_ZONE_PATTERN.test(trimmed) ||
    IANA_TIME_ZONE_DOT_SEGMENT_PATTERN.test(trimmed)
  ) {
    return false;
  }
  try {
    new Intl.DateTimeFormat("en-US", { timeZone: trimmed });
    return true;
  } catch {
    return false;
  }
}

export function canonicalTimeZone(timeZone: string): string {
  const trimmed = timeZone.trim();
  try {
    return new Intl.DateTimeFormat("en-US", { timeZone: trimmed }).resolvedOptions().timeZone;
  } catch {
    return trimmed;
  }
}

export function isDifferentTimeZone(
  scheduleTimeZone: string | null | undefined,
  browserTimeZone: string,
): boolean {
  if (!scheduleTimeZone) {
    return false;
  }
  return canonicalTimeZone(scheduleTimeZone) !== canonicalTimeZone(browserTimeZone);
}

export function parseDateKey(
  raw: string | null | undefined,
): { year: number; month: number; day: number } | null {
  if (typeof raw !== "string") {
    return null;
  }
  const match = DATE_KEY_PATTERN.exec(raw.trim());
  if (!match) {
    return null;
  }
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  if (year < DATE_KEY_YEAR_MIN || year > DATE_KEY_YEAR_MAX) {
    return null;
  }
  const probe = new Date(Date.UTC(year, month - 1, day));
  if (
    probe.getUTCFullYear() !== year ||
    probe.getUTCMonth() + 1 !== month ||
    probe.getUTCDate() !== day
  ) {
    return null;
  }
  return { year, month, day };
}

export function formatDateKey(year: number, month: number, day: number): string {
  return (
    `${String(year).padStart(4, "0")}-` +
    `${String(month).padStart(2, "0")}-` +
    `${String(day).padStart(2, "0")}`
  );
}

export function addDaysToDateKey(dateKey: string, deltaDays: number): string {
  const parsed = parseDateKey(dateKey);
  if (!parsed) {
    throw new Error(`Invalid dateKey: ${dateKey}`);
  }
  const probe = new Date(Date.UTC(parsed.year, parsed.month - 1, parsed.day + deltaDays));
  return formatDateKey(probe.getUTCFullYear(), probe.getUTCMonth() + 1, probe.getUTCDate());
}

export function weekdayOfDateKey(dateKey: string): WeekdayKey {
  const parsed = parseDateKey(dateKey);
  if (!parsed) {
    throw new Error(`Invalid dateKey: ${dateKey}`);
  }
  const day = new Date(Date.UTC(parsed.year, parsed.month - 1, parsed.day)).getUTCDay();
  const mondayBased = (day + 6) % 7;
  return WEEKDAY_KEYS[mondayBased];
}

export function startOfWeekDateKey(dateKey: string): string {
  const parsed = parseDateKey(dateKey);
  if (!parsed) {
    throw new Error(`Invalid dateKey: ${dateKey}`);
  }
  const day = new Date(Date.UTC(parsed.year, parsed.month - 1, parsed.day)).getUTCDay();
  const mondayOffset = (day + 6) % 7;
  return addDaysToDateKey(dateKey, -mondayOffset);
}

export function weekDateKeys(
  weekStartDateKey: string,
): readonly [string, string, string, string, string, string, string] {
  return [
    weekStartDateKey,
    addDaysToDateKey(weekStartDateKey, 1),
    addDaysToDateKey(weekStartDateKey, 2),
    addDaysToDateKey(weekStartDateKey, 3),
    addDaysToDateKey(weekStartDateKey, 4),
    addDaysToDateKey(weekStartDateKey, 5),
    addDaysToDateKey(weekStartDateKey, 6),
  ];
}

export interface LocalDateTimeParts {
  year: number;
  month: number;
  day: number;
  hour: number;
  minute: number;
  second: number;
  dateKey: string;
  minuteOfDay: number;
}

const partsFormatters = new Map<string, Intl.DateTimeFormat>();

function getPartsFormatter(timeZone: string): Intl.DateTimeFormat {
  const key = timeZone.trim();
  let formatter = partsFormatters.get(key);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat("en-US", {
      timeZone: key,
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
      hourCycle: "h23",
    });
    if (partsFormatters.size >= PARTS_FORMATTERS_MAX) {
      partsFormatters.clear();
    }
    partsFormatters.set(key, formatter);
  }
  return formatter;
}

export function getTimeZoneDateParts(date: Date, timeZone: string): LocalDateTimeParts {
  const parts = getPartsFormatter(timeZone).formatToParts(date);
  let year = 1970;
  let month = 1;
  let day = 1;
  let hour = 0;
  let minute = 0;
  let second = 0;
  for (const part of parts) {
    switch (part.type) {
      case "year":
        year = Number(part.value);
        break;
      case "month":
        month = Number(part.value);
        break;
      case "day":
        day = Number(part.value);
        break;
      case "hour":
        hour = Number(part.value) % 24;
        break;
      case "minute":
        minute = Number(part.value);
        break;
      case "second":
        second = Number(part.value);
        break;
    }
  }
  return {
    year,
    month,
    day,
    hour,
    minute,
    second,
    dateKey: formatDateKey(year, month, day),
    minuteOfDay: hour * 60 + minute,
  };
}

export function localDateKey(date: Date, timeZone: string): string {
  return getTimeZoneDateParts(date, timeZone).dateKey;
}

function timeZoneOffsetMs(utcMs: number, timeZone: string): number {
  const parts = getTimeZoneDateParts(new Date(utcMs), timeZone);
  const localAsUtc = Date.UTC(
    parts.year,
    parts.month - 1,
    parts.day,
    parts.hour,
    parts.minute,
    parts.second,
    0,
  );
  return localAsUtc - Math.floor(utcMs / MS_PER_SECOND) * MS_PER_SECOND;
}

export function localDateTimeToUtcMs(
  dateKey: string,
  minuteOfDay: number,
  timeZone: string,
): number | null {
  const parsed = parseDateKey(dateKey);
  if (!parsed) {
    return null;
  }
  if (!Number.isInteger(minuteOfDay) || minuteOfDay < 0 || minuteOfDay >= MINUTES_PER_DAY) {
    return null;
  }
  const trimmedZone = timeZone.trim();
  if (!isValidIanaTimeZone(trimmedZone)) {
    return null;
  }
  const hour = Math.floor(minuteOfDay / 60);
  const minute = minuteOfDay % 60;
  const wallUtc = Date.UTC(parsed.year, parsed.month - 1, parsed.day, hour, minute, 0, 0);
  const offset1 = timeZoneOffsetMs(wallUtc, trimmedZone);
  const guess1 = wallUtc - offset1;
  const offset2 = timeZoneOffsetMs(guess1, trimmedZone);
  const guess2 = wallUtc - offset2;
  if (guess2 !== guess1) {
    const check = getTimeZoneDateParts(new Date(guess2), trimmedZone);
    if (check.dateKey === dateKey && check.minuteOfDay === minuteOfDay) {
      return guess2;
    }
    return guess1;
  }
  return guess2;
}

export function parseTimeOfDayToMinute(raw: string): number | null {
  const match = TIME_OF_DAY_PATTERN.exec(raw.trim());
  if (!match) {
    return null;
  }
  return Number(match[1]) * 60 + Number(match[2]);
}

export function formatMinuteOfDay(minuteOfDay: number): string {
  const clamped = ((Math.floor(minuteOfDay) % MINUTES_PER_DAY) + MINUTES_PER_DAY) % MINUTES_PER_DAY;
  const hours = Math.floor(clamped / 60);
  const minutes = clamped % 60;
  return `${String(hours).padStart(2, "0")}:${String(minutes).padStart(2, "0")}`;
}

export function formatDaysOfWeekSummary(days: DaysOfWeekValue): string {
  if (isEveryNight(days)) {
    return "Every night";
  }
  const weekdaysOnly =
    days.monday &&
    days.tuesday &&
    days.wednesday &&
    days.thursday &&
    days.friday &&
    !days.saturday &&
    !days.sunday;
  if (weekdaysOnly) {
    return "Weekdays";
  }
  const weekendsOnly =
    !days.monday &&
    !days.tuesday &&
    !days.wednesday &&
    !days.thursday &&
    !days.friday &&
    days.saturday &&
    days.sunday;
  if (weekendsOnly) {
    return "Weekends";
  }
  const selected = WEEKDAY_KEYS.filter((key) => days[key]).map((key) => WEEKDAY_LABELS[key].short);
  return selected.length > 0 ? selected.join(", ") : "No days";
}

function dateKeyDayDelta(startDateKey: string, endDateKey: string): number {
  const start = parseDateKey(startDateKey);
  const end = parseDateKey(endDateKey);
  if (!start || !end) {
    return 0;
  }
  const startMs = Date.UTC(start.year, start.month - 1, start.day);
  const endMs = Date.UTC(end.year, end.month - 1, end.day);
  return Math.round((endMs - startMs) / MS_PER_DAY);
}

export function formatSlotTimeRange(
  startsAtIso: string,
  endsAtIso: string,
  timeZone: string,
): string {
  const start = new Date(startsAtIso);
  const end = new Date(endsAtIso);
  if (Number.isNaN(start.getTime()) || Number.isNaN(end.getTime())) {
    return "—";
  }
  const startParts = getTimeZoneDateParts(start, timeZone);
  const endParts = getTimeZoneDateParts(end, timeZone);
  const startText = formatMinuteOfDay(startParts.minuteOfDay);
  const endText = formatMinuteOfDay(endParts.minuteOfDay);
  const dayDelta = dateKeyDayDelta(startParts.dateKey, endParts.dateKey);
  if (dayDelta > 0) {
    return `${startText}–${endText} (+${dayDelta}d)`;
  }
  return `${startText}–${endText}`;
}

export function formatScheduleWindowInTimeZone(
  schedule: Pick<ScheduleView, "timeZone" | "startMinuteOfDay" | "durationSeconds">,
  targetTimeZone: string,
  referenceDate: Date = new Date(),
): string | null {
  assertInvariant(
    referenceDate instanceof Date,
    "formatScheduleWindowInTimeZone referenceDate must be a Date",
  );
  assertInvariant(
    Number.isFinite(referenceDate.getTime()),
    "formatScheduleWindowInTimeZone referenceDate must be a valid Date",
  );
  assertInvariant(
    Number.isInteger(schedule.startMinuteOfDay),
    "formatScheduleWindowInTimeZone startMinuteOfDay must be an integer",
  );
  assertInvariant(
    schedule.startMinuteOfDay >= 0 && schedule.startMinuteOfDay < MINUTES_PER_DAY,
    "formatScheduleWindowInTimeZone startMinuteOfDay must be within 0..1439",
  );
  assertInvariant(
    Number.isInteger(schedule.durationSeconds),
    "formatScheduleWindowInTimeZone durationSeconds must be an integer",
  );
  assertInvariant(
    schedule.durationSeconds >= 1 && schedule.durationSeconds <= SCHEDULE_DURATION_SECONDS_MAX,
    "formatScheduleWindowInTimeZone durationSeconds must be within 1..86400",
  );
  if (
    !isValidIanaTimeZone(targetTimeZone) ||
    !isValidIanaTimeZone(schedule.timeZone) ||
    !isDifferentTimeZone(schedule.timeZone, targetTimeZone)
  ) {
    return null;
  }
  const todayInScheduleTz = localDateKey(referenceDate, schedule.timeZone);
  const utcMs = localDateTimeToUtcMs(
    todayInScheduleTz,
    schedule.startMinuteOfDay,
    schedule.timeZone,
  );
  if (utcMs === null) {
    return null;
  }
  return formatSlotTimeRange(
    new Date(utcMs).toISOString(),
    new Date(utcMs + schedule.durationSeconds * MS_PER_SECOND).toISOString(),
    targetTimeZone,
  );
}

export function formatSlotDateTimeRange(
  startsAtIso: string,
  endsAtIso: string,
  timeZone: string,
): string {
  const start = new Date(startsAtIso);
  const end = new Date(endsAtIso);
  if (Number.isNaN(start.getTime()) || Number.isNaN(end.getTime())) {
    return "—";
  }
  const startLabel = formatDateTimeInZone(startsAtIso, timeZone);
  const startParts = getTimeZoneDateParts(start, timeZone);
  const endParts = getTimeZoneDateParts(end, timeZone);
  const endText = formatMinuteOfDay(endParts.minuteOfDay);
  const dayDelta = dateKeyDayDelta(startParts.dateKey, endParts.dateKey);
  if (dayDelta > 0) {
    return `${startLabel} – ${endText} (+${dayDelta}d)`;
  }
  return `${startLabel} – ${endText}`;
}

export function formatDateTimeInZone(iso: string, timeZone: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return "—";
  }
  return new Intl.DateTimeFormat("en-US", {
    timeZone: timeZone.trim(),
    weekday: "short",
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  }).format(date);
}

export function formatDayHeader(dateKey: string): {
  weekdayShort: string;
  monthDay: string;
  fullLabel: string;
} {
  const parsed = parseDateKey(dateKey);
  if (!parsed) {
    return { weekdayShort: dateKey, monthDay: "", fullLabel: dateKey };
  }
  const probe = new Date(Date.UTC(parsed.year, parsed.month - 1, parsed.day, 12, 0, 0));
  const weekdayShort = new Intl.DateTimeFormat("en-US", {
    timeZone: "UTC",
    weekday: "short",
  }).format(probe);
  const monthDay = new Intl.DateTimeFormat("en-US", {
    timeZone: "UTC",
    month: "short",
    day: "numeric",
  }).format(probe);
  const fullLabel = new Intl.DateTimeFormat("en-US", {
    timeZone: "UTC",
    weekday: "long",
    month: "short",
    day: "numeric",
  }).format(probe);
  return { weekdayShort, monthDay, fullLabel };
}

export function formatWeekRangeLabel(weekStartDateKey: string): string {
  const startParsed = parseDateKey(weekStartDateKey);
  const endKey = addDaysToDateKey(weekStartDateKey, 6);
  const endParsed = parseDateKey(endKey);
  if (!startParsed || !endParsed) {
    return weekStartDateKey;
  }
  const startDate = new Date(
    Date.UTC(startParsed.year, startParsed.month - 1, startParsed.day, 12, 0, 0),
  );
  const endDate = new Date(Date.UTC(endParsed.year, endParsed.month - 1, endParsed.day, 12, 0, 0));
  const startFmt = new Intl.DateTimeFormat("en-US", {
    timeZone: "UTC",
    month: "short",
    day: "numeric",
  }).format(startDate);
  const endFmt = new Intl.DateTimeFormat("en-US", {
    timeZone: "UTC",
    month: "short",
    day: "numeric",
    year: "numeric",
  }).format(endDate);
  return `${startFmt} – ${endFmt}`;
}

export function formatCountdown(targetIso: string, nowMs: number): string {
  const targetMs = Date.parse(targetIso);
  if (Number.isNaN(targetMs)) {
    return "—";
  }
  const diffSeconds = Math.floor((targetMs - nowMs) / MS_PER_SECOND);
  if (diffSeconds <= 0) {
    return "starting now";
  }
  if (diffSeconds < 60) {
    return "in <1m";
  }
  const days = Math.floor(diffSeconds / 86_400);
  const hours = Math.floor((diffSeconds % 86_400) / 3600);
  const minutes = Math.floor((diffSeconds % 3600) / 60);
  if (days > 0) {
    return hours > 0 ? `in ${days}d ${hours}h` : `in ${days}d`;
  }
  if (hours > 0) {
    return minutes > 0 ? `in ${hours}h ${minutes}m` : `in ${hours}h`;
  }
  return `in ${minutes}m`;
}

export function slotDurationSeconds(startsAtIso: string, endsAtIso: string): number {
  const startMs = Date.parse(startsAtIso);
  const endMs = Date.parse(endsAtIso);
  if (Number.isNaN(startMs) || Number.isNaN(endMs) || endMs <= startMs) {
    return 0;
  }
  return Math.round((endMs - startMs) / MS_PER_SECOND);
}

export function formatSliceDuration(seconds: number | null): string {
  return formatSecondsDuration(seconds);
}

interface RawSegment {
  slot: SlotView;
  displayState: SlotDisplayState;
  dateKey: string;
  startMinute: number;
  endMinute: number;
  continuesFromPreviousDay: boolean;
  continuesToNextDay: boolean;
}

function assignOverlapLanes(segments: RawSegment[]): SlotCalendarSegment[] {
  if (segments.length === 0) {
    return [];
  }
  const sorted = segments
    .slice()
    .sort(
      (a, b) =>
        a.startMinute - b.startMinute ||
        b.endMinute - a.endMinute ||
        a.slot.publicId.localeCompare(b.slot.publicId),
    );

  const result: SlotCalendarSegment[] = [];
  let clusterStart = 0;
  while (clusterStart < sorted.length) {
    let clusterEndMinute = sorted[clusterStart].endMinute;
    let clusterEnd = clusterStart + 1;
    while (clusterEnd < sorted.length && sorted[clusterEnd].startMinute < clusterEndMinute) {
      clusterEndMinute = Math.max(clusterEndMinute, sorted[clusterEnd].endMinute);
      clusterEnd += 1;
    }

    const laneEnds: number[] = [];
    const placed: Array<{ segment: RawSegment; lane: number }> = [];
    for (let i = clusterStart; i < clusterEnd; i += 1) {
      const seg = sorted[i];
      let assignedLane = -1;
      for (let lane = 0; lane < laneEnds.length; lane += 1) {
        if (laneEnds[lane] <= seg.startMinute) {
          assignedLane = lane;
          break;
        }
      }
      if (assignedLane === -1) {
        assignedLane = laneEnds.length;
        laneEnds.push(seg.endMinute);
      } else {
        laneEnds[assignedLane] = seg.endMinute;
      }
      placed.push({ segment: seg, lane: assignedLane });
    }

    const laneCount = Math.max(1, laneEnds.length);
    for (const item of placed) {
      assertInvariant(
        item.lane >= 0 && item.lane < laneCount,
        "assigned overlap lane must be within laneCount",
      );
      result.push({
        ...item.segment,
        lane: item.lane,
        laneCount,
      });
    }
    clusterStart = clusterEnd;
  }
  assertInvariant(result.length === segments.length, "overlap lane assignment must preserve count");
  return result;
}

export function segmentSlotsForWeek(
  slots: readonly SlotView[],
  weekStartDateKey: string,
  timeZone: string,
): Record<string, SlotCalendarSegment[]> {
  const days = weekDateKeys(weekStartDateKey);
  const byDayRaw: Record<string, RawSegment[]> = {};
  const dayBounds: Array<{ dateKey: string; startMs: number; endMs: number }> = [];

  for (const dateKey of days) {
    byDayRaw[dateKey] = [];
    const startMs = localDateTimeToUtcMs(dateKey, 0, timeZone);
    const nextDateKey = addDaysToDateKey(dateKey, 1);
    const endMs = localDateTimeToUtcMs(nextDateKey, 0, timeZone);
    if (startMs !== null && endMs !== null && endMs > startMs) {
      dayBounds.push({ dateKey, startMs, endMs });
    }
  }

  for (const slot of slots) {
    const slotStartMs = Date.parse(slot.startsAt);
    const slotEndMs = Date.parse(slot.endsAt);
    if (Number.isNaN(slotStartMs) || Number.isNaN(slotEndMs) || slotEndMs <= slotStartMs) {
      continue;
    }
    const displayState = slotDisplayState(slot);
    for (const bound of dayBounds) {
      if (slotEndMs <= bound.startMs || slotStartMs >= bound.endMs) {
        continue;
      }
      const clippedStart = Math.max(slotStartMs, bound.startMs);
      const clippedEnd = Math.min(slotEndMs, bound.endMs);
      const dayLengthMs = bound.endMs - bound.startMs;
      const startMinute = Math.max(
        0,
        Math.min(
          MINUTES_PER_DAY - 1,
          Math.round(((clippedStart - bound.startMs) / dayLengthMs) * MINUTES_PER_DAY),
        ),
      );
      const endMinute = Math.max(
        startMinute + 1,
        Math.min(
          MINUTES_PER_DAY,
          Math.round(((clippedEnd - bound.startMs) / dayLengthMs) * MINUTES_PER_DAY),
        ),
      );
      byDayRaw[bound.dateKey].push({
        slot,
        displayState,
        dateKey: bound.dateKey,
        startMinute,
        endMinute,
        continuesFromPreviousDay: slotStartMs < bound.startMs,
        continuesToNextDay: slotEndMs > bound.endMs,
      });
    }
  }

  const segmented: Record<string, SlotCalendarSegment[]> = {};
  for (const dateKey of days) {
    segmented[dateKey] = assignOverlapLanes(byDayRaw[dateKey]);
  }
  return segmented;
}

export function resolveNextUp(slots: readonly SlotView[], nowMs: number): NextUpSummary {
  const running: SlotView[] = [];
  let next: SlotView | null = null;
  let nextStartMs = Number.POSITIVE_INFINITY;

  for (const slot of slots) {
    const startMs = Date.parse(slot.startsAt);
    const endMs = Date.parse(slot.endsAt);
    if (Number.isNaN(startMs) || Number.isNaN(endMs)) {
      continue;
    }
    if (slot.status === "active") {
      running.push(slot);
    } else if (slot.status === "scheduled" && endMs > nowMs && startMs < nextStartMs) {
      next = slot;
      nextStartMs = startMs;
    }
  }

  running.sort((a, b) => Date.parse(a.startsAt) - Date.parse(b.startsAt));
  return { running, next };
}

export interface CandidateWindow {
  scheduleDate: string | null;
  startsAtMs: number;
  endsAtMs: number;
}

export function buildCandidateWindows(
  input: BookingCandidateInput,
  nowMs: number,
): CandidateWindow[] | null {
  const startMinute = parseTimeOfDayToMinute(input.startTime);
  if (startMinute === null) {
    return null;
  }
  if (
    !Number.isFinite(input.durationMinutes) ||
    input.durationMinutes < 1 ||
    input.durationMinutes > MINUTES_PER_DAY
  ) {
    return null;
  }
  const trimmedZone = input.timeZone.trim();
  if (!isValidIanaTimeZone(trimmedZone)) {
    return null;
  }
  const durationMs = Math.round(input.durationMinutes) * MS_PER_MINUTE;

  if (input.repeat === "once") {
    const startMs = localDateTimeToUtcMs(input.startDate, startMinute, trimmedZone);
    if (startMs === null) {
      return null;
    }
    return [{ scheduleDate: null, startsAtMs: startMs, endsAtMs: startMs + durationMs }];
  }

  const effectiveDays: DaysOfWeekValue =
    input.repeat === "every_night" ? everyNightDays() : input.daysOfWeek;
  if (!hasAnyDaySelected(effectiveDays)) {
    return null;
  }

  const todayInZone = localDateKey(new Date(nowMs), trimmedZone);
  const windows: CandidateWindow[] = [];
  for (let offset = -1; offset <= MATERIALIZE_HORIZON_DAYS; offset += 1) {
    const dateKey = addDaysToDateKey(todayInZone, offset);
    const weekday = weekdayOfDateKey(dateKey);
    if (!effectiveDays[weekday]) {
      continue;
    }
    const startMs = localDateTimeToUtcMs(dateKey, startMinute, trimmedZone);
    if (startMs === null) {
      continue;
    }
    const endMs = startMs + durationMs;
    if (endMs <= nowMs) {
      continue;
    }
    windows.push({ scheduleDate: dateKey, startsAtMs: startMs, endsAtMs: endMs });
  }
  return windows;
}

function slotHoldsReservation(status: SlotStatusName): boolean {
  return status === "scheduled" || status === "active" || status === "completed";
}

export function checkBookingConflicts(
  input: BookingCandidateInput,
  existingSlots: readonly SlotView[],
  nowMs: number,
  browserTimeZone: string,
): BookingConflictCheck {
  const unit = input.capacityUnit.trim();
  if (!isValidCapacityUnit(unit)) {
    return {
      ok: false,
      reason: "invalid_input",
      message:
        "Machine name must use lowercase letters, digits, '-', or '_', and start and end with a " +
        "letter or digit.",
    };
  }

  if (input.repeat === "chosen_days" && !hasAnyDaySelected(input.daysOfWeek)) {
    return {
      ok: false,
      reason: "invalid_input",
      message: "Select at least one day of the week.",
    };
  }

  const rawWindows = buildCandidateWindows(input, nowMs);
  if (rawWindows === null) {
    return {
      ok: false,
      reason: "invalid_input",
      message: "Enter a valid start time, duration (1m–24h), and time zone.",
    };
  }

  if (input.repeat === "once" && rawWindows.length === 1 && rawWindows[0].endsAtMs <= nowMs) {
    return {
      ok: false,
      reason: "past_window",
      message: "This slot window has already ended. Choose a future start time.",
    };
  }

  const keptScheduleDates = new Set<string>();
  if (input.excludeSchedulePublicId) {
    for (const slot of existingSlots) {
      if (slot.schedulePublicId !== input.excludeSchedulePublicId || !slot.scheduleDate) {
        continue;
      }
      const slotStartMs = Date.parse(slot.startsAt);
      const isDeletableFuture =
        slot.status === "scheduled" && !Number.isNaN(slotStartMs) && slotStartMs > nowMs;
      if (!isDeletableFuture) {
        keptScheduleDates.add(slot.scheduleDate);
      }
    }
  }

  const windows =
    keptScheduleDates.size > 0
      ? rawWindows.filter(
          (candidate) =>
            candidate.scheduleDate === null || !keptScheduleDates.has(candidate.scheduleDate),
        )
      : rawWindows;

  for (let i = 1; i < windows.length; i += 1) {
    const previous = windows[i - 1];
    const current = windows[i];
    if (previous.startsAtMs < current.endsAtMs && current.startsAtMs < previous.endsAtMs) {
      const when = formatDateTimeInZone(
        new Date(current.startsAtMs).toISOString(),
        browserTimeZone,
      );
      return {
        ok: false,
        reason: "invalid_input",
        message:
          `Consecutive occurrences overlap around ${when} (e.g. a 24h schedule across a DST ` +
          `transition). Shorten the duration.`,
      };
    }
  }

  const holdingSlots = existingSlots.filter((slot) => {
    if (slot.capacityUnit !== unit) {
      return false;
    }
    if (!slotHoldsReservation(slot.status)) {
      return false;
    }
    if (input.excludeSlotPublicId && slot.publicId === input.excludeSlotPublicId) {
      return false;
    }
    if (
      input.excludeSchedulePublicId &&
      slot.schedulePublicId === input.excludeSchedulePublicId &&
      slot.status === "scheduled"
    ) {
      const slotStartMs = Date.parse(slot.startsAt);
      if (!Number.isNaN(slotStartMs) && slotStartMs > nowMs) {
        return false;
      }
    }
    return true;
  });

  const conflicts: BookingConflict[] = [];
  for (const candidate of windows) {
    for (const existing of holdingSlots) {
      const existingStart = Date.parse(existing.startsAt);
      const existingEnd = Date.parse(existing.endsAt);
      if (Number.isNaN(existingStart) || Number.isNaN(existingEnd)) {
        continue;
      }
      if (candidate.startsAtMs < existingEnd && existingStart < candidate.endsAtMs) {
        conflicts.push({
          slot: existing,
          candidateStartsAt: new Date(candidate.startsAtMs).toISOString(),
          candidateEndsAt: new Date(candidate.endsAtMs).toISOString(),
        });
      }
    }
  }

  if (conflicts.length > 0) {
    const first = conflicts[0];
    const when = formatDateTimeInZone(first.slot.startsAt, browserTimeZone);
    const range = formatSlotTimeRange(first.slot.startsAt, first.slot.endsAt, browserTimeZone);
    const extra = conflicts.length > 1 ? ` (+${conflicts.length - 1} more)` : "";
    return {
      ok: false,
      reason: "conflict",
      message:
        `Conflicts with ${first.slot.projectSlug} ${first.slot.kind} on ` +
        `${first.slot.capacityUnit} (${when}, ${range})${extra}.`,
      conflicts,
    };
  }

  return { ok: true, occurrenceCount: windows.length };
}

export interface GridCellCoords {
  dayIndex: number;
  hourIndex: number;
}

export interface GridBookingPrefill {
  repeat: "once";
  startDate: string;
  startTime: string;
  timeZone: string;
  capacityUnit?: string;
}

export function gridCellStartMinute(hour: number): number {
  const safeHour = Number.isFinite(hour) ? Math.max(0, Math.min(23, Math.floor(hour))) : 0;
  const startMinute = safeHour * 60;
  assertInvariant(
    startMinute >= 0 && startMinute < MINUTES_PER_DAY,
    "gridCellStartMinute must stay within a day",
  );
  assertInvariant(startMinute % 60 === 0, "gridCellStartMinute must align to an hour");
  return startMinute;
}

export function nextGridCell(
  dayIndex: number,
  hourIndex: number,
  key: string,
  dayCount = 7,
  hourCount: number = CALENDAR_HOURS.length,
): GridCellCoords | null {
  if (
    !Number.isInteger(dayCount) ||
    dayCount <= 0 ||
    !Number.isInteger(hourCount) ||
    hourCount <= 0
  ) {
    return null;
  }
  if (!Number.isFinite(dayIndex) || !Number.isFinite(hourIndex)) {
    return null;
  }
  const maxDay = dayCount - 1;
  const maxHour = hourCount - 1;
  const safeDay = Math.max(0, Math.min(maxDay, Math.floor(dayIndex)));
  const safeHour = Math.max(0, Math.min(maxHour, Math.floor(hourIndex)));
  let next: GridCellCoords | null = null;
  switch (key) {
    case "ArrowUp":
      next = { dayIndex: safeDay, hourIndex: Math.max(0, safeHour - 1) };
      break;
    case "ArrowDown":
      next = { dayIndex: safeDay, hourIndex: Math.min(maxHour, safeHour + 1) };
      break;
    case "ArrowLeft":
      next = { dayIndex: Math.max(0, safeDay - 1), hourIndex: safeHour };
      break;
    case "ArrowRight":
      next = { dayIndex: Math.min(maxDay, safeDay + 1), hourIndex: safeHour };
      break;
    case "Home":
      next = { dayIndex: 0, hourIndex: safeHour };
      break;
    case "End":
      next = { dayIndex: maxDay, hourIndex: safeHour };
      break;
    default:
      return null;
  }
  assertInvariant(
    next.dayIndex >= 0 && next.dayIndex < dayCount,
    "nextGridCell dayIndex must be in bounds",
  );
  assertInvariant(
    next.hourIndex >= 0 && next.hourIndex < hourCount,
    "nextGridCell hourIndex must be in bounds",
  );
  return next;
}

export function buildGridBookingPrefill(
  dateKey: string,
  startMinute: number,
  browserTimeZone: string,
  machineFilter: string | null,
): GridBookingPrefill {
  assertInvariant(
    parseDateKey(dateKey) !== null,
    "buildGridBookingPrefill requires a valid dateKey",
  );
  assertInvariant(
    Number.isInteger(startMinute) && startMinute >= 0 && startMinute < MINUTES_PER_DAY,
    "buildGridBookingPrefill requires a valid startMinute",
  );
  const trimmedTimeZone = browserTimeZone.trim();
  assertInvariant(
    isValidIanaTimeZone(trimmedTimeZone),
    "buildGridBookingPrefill requires a valid IANA time zone",
  );
  const prefill: GridBookingPrefill = {
    repeat: "once",
    startDate: dateKey.trim(),
    startTime: formatMinuteOfDay(startMinute),
    timeZone: trimmedTimeZone,
  };
  const trimmedMachine = machineFilter?.trim() ?? "";
  if (trimmedMachine.length > 0 && isValidCapacityUnit(trimmedMachine)) {
    prefill.capacityUnit = trimmedMachine;
  }
  return prefill;
}

export type ScheduleQueryPrefill =
  | { openBooking: false }
  | {
      openBooking: true;
      projectPublicId: string | null;
      kind: BatchKindName | null;
    };

export function parseScheduleQueryPrefill(
  params: URLSearchParams,
  projects: readonly ProjectScheduleOption[],
): ScheduleQueryPrefill {
  const hasBook = params.has("book");
  const rawBook = params.get("book")?.trim().toLowerCase() ?? "";
  const explicitDisable = hasBook && (rawBook === "0" || rawBook === "false");
  if (explicitDisable) {
    return { openBooking: false };
  }

  const rawProject = params.get("project")?.trim() ?? "";
  let projectPublicId: string | null = null;
  if (rawProject.length > 0) {
    const lower = rawProject.toLowerCase();
    const matched =
      projects.find((project) => project.slug.toLowerCase() === lower) ??
      projects.find((project) => project.publicId.toLowerCase() === lower);
    if (matched) {
      projectPublicId = matched.publicId;
    }
  }

  const rawKind = params.get("kind")?.trim().toLowerCase() ?? "";
  const kind: BatchKindName | null = rawKind === "fuzz" || rawKind === "mutation" ? rawKind : null;

  const explicitEnable =
    hasBook && (rawBook === "" || rawBook === "1" || rawBook === "true" || rawBook === "yes");

  if (!explicitEnable && projectPublicId === null && kind === null) {
    return { openBooking: false };
  }

  return { openBooking: true, projectPublicId, kind };
}

export type MachineChoice =
  { kind: "paired"; name: string; worker: WorkerOption } | { kind: "unpaired"; name: string };

export interface WorkerBadgeChip {
  tone: StatusTone;
  label: string;
}

export function findWorkerByName(
  workers: readonly WorkerOption[],
  name: string | null | undefined,
): WorkerOption | null {
  const trimmed = name?.trim() ?? "";
  if (trimmed.length === 0) {
    return null;
  }
  return workers.find((worker) => worker.name.trim() === trimmed) ?? null;
}

export function buildMachineChoices(
  workers: readonly WorkerOption[],
  extraNames: readonly string[] = [],
  options?: { sort?: boolean },
): MachineChoice[] {
  const byName = new Map<string, MachineChoice>();
  for (const worker of workers) {
    const trimmed = worker.name.trim();
    if (trimmed.length > 0 && !byName.has(trimmed)) {
      byName.set(trimmed, { kind: "paired", name: trimmed, worker });
    }
  }
  for (const rawName of extraNames) {
    const trimmed = rawName.trim();
    if (trimmed.length > 0 && !byName.has(trimmed)) {
      byName.set(trimmed, { kind: "unpaired", name: trimmed });
    }
  }
  const list = [...byName.values()];
  if (options?.sort) {
    list.sort((a, b) => a.name.localeCompare(b.name));
  }
  assertInvariant(list.length === byName.size, "machine choices must be deduplicated");
  return list;
}

export function formatWorkerOptionLabel(choice: MachineChoice): string {
  assertInvariant(choice.name.trim().length > 0, "MachineChoice name must be non-empty");
  switch (choice.kind) {
    case "unpaired":
      return `${choice.name} · unpaired`;
    case "paired": {
      const worker = choice.worker;
      const parts = [
        choice.name,
        worker.status,
        workerArchLabel(worker.arch),
        worker.fuzzCapable ? "fuzz" : "no fuzz",
      ];
      if (worker.paused) {
        parts.push("paused");
      }
      if (worker.batchLane) {
        parts.push(
          `batch ${formatExactCores(worker.batchLane.maxCpuMillicores)}c / ` +
            `${worker.batchLane.maxMemoryMib} MiB`,
        );
      }
      return parts.join(" · ");
    }
    default:
      return assertNever(choice);
  }
}

export function workerMetadataBadges(worker: WorkerOption | null): WorkerBadgeChip[] {
  if (!worker) {
    return [{ tone: "neutral", label: "unpaired" }];
  }
  const chips: WorkerBadgeChip[] = [
    { tone: workerStatusTone(worker.status), label: worker.status },
    { tone: "neutral", label: workerArchLabel(worker.arch) },
    {
      tone: worker.fuzzCapable ? "info" : "neutral",
      label: worker.fuzzCapable ? "fuzz capable" : "no fuzz",
    },
  ];
  if (worker.paused) {
    chips.push({ tone: "warning", label: "paused" });
  }
  if (worker.batchLane) {
    chips.push({
      tone: "neutral",
      label:
        `batch ${formatExactCores(worker.batchLane.maxCpuMillicores)}c · ` +
        `${worker.batchLane.maxMemoryMib} MiB`,
    });
  }
  assertInvariant(chips.length >= 3, "paired worker badges must include status, arch, and fuzz");
  return chips;
}

export type BatchLaneCheckResult =
  { ok: true } | { ok: false; exceedingTargetIds: ReadonlySet<string>; message: string };

export function formatCpuMemory(cpuMillicores: number, memoryMib: number): string {
  return `${formatExactCores(cpuMillicores)} CPU · ${memoryMib} MiB`;
}

export function checkTargetsFitBatchLane(
  worker: WorkerOption | null,
  targets: readonly TargetView[],
): BatchLaneCheckResult {
  const lane = worker?.batchLane ?? null;
  if (!worker || !lane) {
    return { ok: true };
  }

  const exceeding = targets.filter(
    (target) =>
      target.enabled &&
      (target.cpuMillicores > lane.maxCpuMillicores || target.memoryMib > lane.maxMemoryMib),
  );
  if (exceeding.length === 0) {
    return { ok: true };
  }

  const laneLimit = formatCpuMemory(lane.maxCpuMillicores, lane.maxMemoryMib);
  const noun = exceeding.length === 1 ? "target" : "targets";
  const requests = exceeding
    .map((target) => `${target.name} (${formatCpuMemory(target.cpuMillicores, target.memoryMib)})`)
    .join(", ");
  return {
    ok: false,
    exceedingTargetIds: new Set(exceeding.map((target) => target.publicId)),
    message:
      `${worker.name.trim()} batch lane (${laneLimit}) cannot run ` +
      `${exceeding.length} enabled ${noun}: ${requests}.`,
  };
}

export function checkScheduleItemFitsBatchLane(
  item: Pick<ScheduleView | SlotView, "capacityUnit" | "projectPublicId" | "kind">,
  workers: readonly WorkerOption[],
  projects: readonly ProjectScheduleOption[],
): BatchLaneCheckResult {
  assertInvariant(
    item.kind === "fuzz" || item.kind === "mutation",
    "checkScheduleItemFitsBatchLane requires a valid batch kind",
  );
  const worker = findWorkerByName(workers, item.capacityUnit);
  const project = projects.find((candidate) => candidate.publicId === item.projectPublicId);
  const result = checkTargetsFitBatchLane(worker, enabledTargetsForKind(project, item.kind));
  if (!result.ok) {
    assertInvariant(
      result.exceedingTargetIds.size > 0,
      "failed batch-lane check must name at least one exceeding target",
    );
    assertInvariant(
      result.message.trim().length > 0,
      "failed batch-lane check must include a non-empty message",
    );
  }
  return result;
}

export interface ScheduleToggleControl {
  readonly blocked: boolean;
  readonly title: string | undefined;
  readonly ariaLabel: string;
}

export function scheduleToggleControl(
  schedule: Pick<ScheduleView, "enabled" | "projectSlug" | "kind">,
  batchLaneCheck: BatchLaneCheckResult,
): ScheduleToggleControl {
  assertInvariant(
    schedule.kind === "fuzz" || schedule.kind === "mutation",
    "scheduleToggleControl requires a valid batch kind",
  );
  assertInvariant(
    schedule.projectSlug.trim().length > 0,
    "scheduleToggleControl requires a non-empty projectSlug",
  );
  const target = `${schedule.projectSlug} ${schedule.kind}`;
  if (schedule.enabled) {
    return {
      blocked: false,
      title: undefined,
      ariaLabel: `Pause schedule for ${target}`,
    };
  }
  if (batchLaneCheck.ok) {
    return {
      blocked: false,
      title: undefined,
      ariaLabel: `Resume schedule for ${target}`,
    };
  }
  const reason = `${batchLaneCheck.message} Edit the schedule to pick a larger machine.`;
  return {
    blocked: true,
    title: reason,
    ariaLabel: `Resume schedule for ${target} unavailable: ${reason}`,
  };
}

export function workerBookingWarning(
  worker: WorkerOption | null,
  kind: BatchKindName,
): string | null {
  if (!worker) {
    return null;
  }
  const issues: string[] = [];
  switch (worker.status) {
    case "online":
      break;
    case "gated":
    case "offline":
    case "draining":
    case "revoked":
      issues.push(`is ${worker.status}`);
      break;
    case "unknown":
      issues.push("has unknown status");
      break;
    default:
      assertNever(worker.status);
  }
  if (worker.paused) {
    issues.push("is paused");
  }
  if (kind === "fuzz" && !worker.fuzzCapable) {
    issues.push("is not fuzz-capable");
  }
  if (issues.length === 0) {
    return null;
  }
  assertInvariant(issues.length > 0, "worker booking warning requires at least one issue");
  const joined =
    issues.length === 1
      ? issues[0]
      : issues.length === 2
        ? `${issues[0]} and ${issues[1]}`
        : `${issues.slice(0, -1).join(", ")}, and ${issues[issues.length - 1]}`;
  return (
    `Worker ${worker.name.trim()} ${joined}. ` +
    `Scheduled ${kind} slots may not start until a compatible online worker is available.`
  );
}
