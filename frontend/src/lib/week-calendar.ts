import { assertInvariant } from "$lib/invariant";
import {
  CALENDAR_HOURS,
  SLOT_STATE_VISUALS,
  addDaysToDateKey,
  checkScheduleItemFitsBatchLane,
  formatMinuteOfDay,
  formatShardLabel,
  formatSlotTimeRange,
  isValidIanaTimeZone,
  localDateTimeToUtcMs,
  parseDateKey,
  type BatchLaneCheckResult,
  type CiCalendarEntry,
  type LocalDateTimeParts,
  type ProjectScheduleOption,
  type SlotCalendarSegment,
  type SlotView,
  type WorkerOption,
} from "$lib/schedule";

export const IDLE_COLLAPSE_HOURS_MIN = 3;
export const VISIBLE_LANES_MAX = 2;
export const SLOT_BATCH_LANE_CHECKS_MAX = 2048;

const HOURS_PER_DAY = CALENDAR_HOURS.length;
const MINUTES_PER_HOUR = 60;

assertInvariant(IDLE_COLLAPSE_HOURS_MIN > 0, "IDLE_COLLAPSE_HOURS_MIN must be positive");
assertInvariant(IDLE_COLLAPSE_HOURS_MIN <= HOURS_PER_DAY, "IDLE_COLLAPSE_HOURS_MIN must fit a day");
assertInvariant(VISIBLE_LANES_MAX > 0, "VISIBLE_LANES_MAX must be positive");
assertInvariant(
  Number.isInteger(SLOT_BATCH_LANE_CHECKS_MAX),
  "SLOT_BATCH_LANE_CHECKS_MAX must be an integer",
);
assertInvariant(SLOT_BATCH_LANE_CHECKS_MAX > 0, "SLOT_BATCH_LANE_CHECKS_MAX must be positive");

interface BandSpan {
  id: string;
  startHour: number;
  endHour: number;
}

export interface HoursBand extends BandSpan {
  kind: "hours";
}

export interface IdleBand extends BandSpan {
  kind: "idle";
  expanded: boolean;
}

export type CalendarBand = HoursBand | IdleBand;

export interface CalendarBandsInput {
  days: readonly string[];
  segmentsByDay: Readonly<Record<string, readonly SlotCalendarSegment[]>>;
  ciEntriesByDay: Readonly<Record<string, readonly CiCalendarEntry[]>>;
  now: Pick<LocalDateTimeParts, "dateKey" | "hour">;
  expandedHours: ReadonlySet<number>;
}

export interface OverflowGroup {
  id: string;
  startMinute: number;
  endMinute: number;
  hiddenCount: number;
  segments: readonly SlotCalendarSegment[];
}

export function bandHours(band: BandSpan): readonly number[] {
  return CALENDAR_HOURS.slice(band.startHour, band.endHour);
}

export function bandRangeLabel(band: BandSpan): string {
  const end =
    band.endHour === HOURS_PER_DAY ? "24:00" : formatMinuteOfDay(band.endHour * MINUTES_PER_HOUR);
  return `${formatMinuteOfDay(band.startHour * MINUTES_PER_HOUR)} – ${end}`;
}

function occupiedHours(input: CalendarBandsInput): ReadonlySet<number> {
  const occupied = new Set<number>();
  for (const dateKey of input.days) {
    for (const segment of input.segmentsByDay[dateKey]) {
      const endHour = Math.ceil(segment.endMinute / MINUTES_PER_HOUR);
      assertInvariant(segment.startMinute >= 0, "segment must start within the day");
      assertInvariant(segment.startMinute < segment.endMinute, "segment must not be empty");
      assertInvariant(endHour <= HOURS_PER_DAY, "segment must end within the day");
      for (
        let hour = Math.floor(segment.startMinute / MINUTES_PER_HOUR);
        hour < endHour;
        hour += 1
      ) {
        occupied.add(hour);
      }
    }
    for (const entry of input.ciEntriesByDay[dateKey]) {
      if (entry.kind === "run") {
        occupied.add(Math.floor(entry.minuteOfDay / MINUTES_PER_HOUR));
      }
    }
    if (dateKey === input.now.dateKey) {
      occupied.add(input.now.hour);
    }
  }
  return occupied;
}

export function buildCalendarBands(input: CalendarBandsInput): CalendarBand[] {
  const occupied = occupiedHours(input);
  const bands: CalendarBand[] = [];
  let startHour = 0;
  while (startHour < HOURS_PER_DAY) {
    const isOccupied = occupied.has(startHour);
    let endHour = startHour + 1;
    while (endHour < HOURS_PER_DAY && occupied.has(endHour) === isOccupied) {
      endHour += 1;
    }
    const previous = bands.at(-1);
    if (!isOccupied && endHour - startHour >= IDLE_COLLAPSE_HOURS_MIN) {
      const span = { id: `idle-${startHour}`, startHour, endHour };
      const expanded = bandHours(span).every((hour) => input.expandedHours.has(hour));
      bands.push({ kind: "idle", ...span, expanded });
    } else if (previous?.kind === "hours") {
      previous.endHour = endHour;
    } else {
      bands.push({ kind: "hours", id: `hours-${startHour}`, startHour, endHour });
    }
    startHour = endHour;
  }
  const hoursCovered = bands.reduce((total, band) => total + bandHours(band).length, 0);
  assertInvariant(hoursCovered === HOURS_PER_DAY, "calendar bands must cover each hour once");
  return bands;
}

export function visibleBandHours(bands: readonly CalendarBand[]): number[] {
  return bands.flatMap((band) => (band.kind === "hours" || band.expanded ? bandHours(band) : []));
}

export function resolveFocusedHour(
  focusedHour: number | null,
  visibleHours: readonly number[],
): number | null {
  if (visibleHours.length === 0) {
    return null;
  }
  if (focusedHour === null) {
    return visibleHours[0];
  }
  return visibleHours.find((hour) => hour >= focusedHour) ?? visibleHours[visibleHours.length - 1];
}

export function groupHiddenSegments(segments: readonly SlotCalendarSegment[]): OverflowGroup[] {
  const spans: Array<Omit<OverflowGroup, "segments">> = [];
  for (const segment of segments) {
    if (segment.lane < VISIBLE_LANES_MAX) {
      continue;
    }
    const span = spans.at(-1);
    if (span === undefined || segment.startMinute >= span.endMinute) {
      spans.push({
        id: `overflow-${segment.dateKey}-${segment.slot.publicId}`,
        startMinute: segment.startMinute,
        endMinute: segment.endMinute,
        hiddenCount: 1,
      });
    } else {
      assertInvariant(segment.startMinute >= span.startMinute, "segments must be sorted by start");
      span.endMinute = Math.max(span.endMinute, segment.endMinute);
      span.hiddenCount += 1;
    }
  }
  return spans.map((span) => {
    const overlapping = segments.filter(
      (segment) => segment.startMinute < span.endMinute && segment.endMinute > span.startMinute,
    );
    assertInvariant(
      overlapping.length > span.hiddenCount,
      "a hidden segment must overlap a visible one",
    );
    return { ...span, segments: overlapping };
  });
}

export interface SegmentAriaLabelOptions {
  readonly exceedsBatchLane?: boolean;
}

export function buildSlotBatchLaneChecks(
  slots: readonly SlotView[],
  workers: readonly WorkerOption[],
  projects: readonly ProjectScheduleOption[],
): Map<string, BatchLaneCheckResult> {
  assertInvariant(
    slots.length <= SLOT_BATCH_LANE_CHECKS_MAX,
    `slot count ${slots.length} exceeds SLOT_BATCH_LANE_CHECKS_MAX (${SLOT_BATCH_LANE_CHECKS_MAX})`,
  );
  const checks = new Map<string, BatchLaneCheckResult>();
  const cacheByKey = new Map<string, BatchLaneCheckResult>();
  for (const slot of slots) {
    if (slot.status !== "scheduled") {
      continue;
    }
    assertInvariant(slot.publicId.trim().length > 0, "scheduled slot publicId must be non-empty");
    const cacheKey = `${slot.capacityUnit}\0${slot.projectPublicId}\0${slot.kind}`;
    let result = cacheByKey.get(cacheKey);
    if (result === undefined) {
      result = checkScheduleItemFitsBatchLane(slot, workers, projects);
      cacheByKey.set(cacheKey, result);
    }
    checks.set(slot.publicId, result);
  }
  assertInvariant(
    checks.size <= slots.length,
    "slot batch lane check count must not exceed slot count",
  );
  return checks;
}

export function hasExceedingScheduledSlotInWeek(
  slots: readonly SlotView[],
  batchLaneChecks: ReadonlyMap<string, BatchLaneCheckResult>,
  weekStartDateKey: string,
  timeZone: string,
): boolean {
  assertInvariant(
    slots.length <= SLOT_BATCH_LANE_CHECKS_MAX,
    `slot count ${slots.length} exceeds SLOT_BATCH_LANE_CHECKS_MAX (${SLOT_BATCH_LANE_CHECKS_MAX})`,
  );
  assertInvariant(
    parseDateKey(weekStartDateKey) !== null,
    "hasExceedingScheduledSlotInWeek requires a valid weekStartDateKey",
  );
  assertInvariant(
    isValidIanaTimeZone(timeZone),
    "hasExceedingScheduledSlotInWeek requires a valid IANA time zone",
  );
  const weekStartMs = localDateTimeToUtcMs(weekStartDateKey, 0, timeZone);
  const weekEndMs = localDateTimeToUtcMs(addDaysToDateKey(weekStartDateKey, 7), 0, timeZone);
  if (weekStartMs === null || weekEndMs === null || weekEndMs <= weekStartMs) {
    return false;
  }
  for (const slot of slots) {
    if (slot.status !== "scheduled") {
      continue;
    }
    const check = batchLaneChecks.get(slot.publicId);
    if (check === undefined || check.ok) {
      continue;
    }
    const slotStartMs = Date.parse(slot.startsAt);
    const slotEndMs = Date.parse(slot.endsAt);
    if (Number.isNaN(slotStartMs) || Number.isNaN(slotEndMs) || slotEndMs <= slotStartMs) {
      continue;
    }
    if (slotStartMs < weekEndMs && slotEndMs > weekStartMs) {
      return true;
    }
  }
  return false;
}

export function isSegmentExceedingBatchLane(
  segment: SlotCalendarSegment,
  batchLaneChecks?: ReadonlyMap<string, BatchLaneCheckResult>,
): boolean {
  assertInvariant(
    segment.slot.publicId.trim().length > 0,
    "isSegmentExceedingBatchLane requires a non-empty slot publicId",
  );
  if (segment.slot.status === "scheduled") {
    assertInvariant(
      segment.displayState === "booked",
      "scheduled calendar segment must have displayState 'booked'",
    );
  }
  if (segment.slot.status !== "scheduled" || batchLaneChecks === undefined) {
    return false;
  }
  const check = batchLaneChecks.get(segment.slot.publicId);
  if (check === undefined || check.ok) {
    return false;
  }
  assertInvariant(
    check.exceedingTargetIds.size > 0,
    "failed batch-lane check must name at least one exceeding target",
  );
  return true;
}

export function segmentAriaLabel(
  segment: SlotCalendarSegment,
  timeZone: string,
  options?: SegmentAriaLabelOptions,
): string {
  const { slot } = segment;
  assertInvariant(
    slot.projectSlug.trim().length > 0,
    "segmentAriaLabel requires a non-empty projectSlug",
  );
  assertInvariant(
    slot.capacityUnit.trim().length > 0,
    "segmentAriaLabel requires a non-empty capacityUnit",
  );
  assertInvariant(
    isValidIanaTimeZone(timeZone),
    "segmentAriaLabel requires a valid IANA time zone",
  );
  const range = formatSlotTimeRange(slot.startsAt, slot.endsAt, timeZone);
  const state = SLOT_STATE_VISUALS[segment.displayState].label;
  const shard = formatShardLabel(slot.shardIndex, slot.shardCount);
  const shardPart = shard ? `, ${shard}` : "";
  const lanePart =
    slot.status === "scheduled" && options?.exceedsBatchLane === true
      ? ", exceeds worker batch lane"
      : "";
  return (
    `${slot.projectSlug} ${slot.kind}${shardPart}, ` +
    `${state}${lanePart}, ${range} on ${slot.capacityUnit}`
  );
}
