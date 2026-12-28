import type { Snippet } from "svelte";
import { assertInvariant } from "$lib/invariant";
import type { ScheduleLastRunView, ScheduleView } from "$lib/schedule";

export type InternalPath = `/${string}`;

export const SCHEDULED_RUNS_MAX = 256;

const WHITESPACE_OR_CONTROL_PATTERN = /[\s\u0000-\u001f\u007f]/;
const UNSAFE_PATH_CHAR_PATTERN = /[\\\s\u0000-\u001f\u007f]/;
const POSITIVE_INTEGER_ID_PATTERN = /^[1-9]\d*$/;

assertInvariant(Number.isInteger(SCHEDULED_RUNS_MAX), "SCHEDULED_RUNS_MAX must be an integer");
assertInvariant(SCHEDULED_RUNS_MAX > 0, "SCHEDULED_RUNS_MAX must be positive");

export interface FailedScheduleRunView {
  readonly runId: string;
  readonly href: InternalPath;
  readonly failureReason: string | null;
}

export interface ScheduledRunsSectionInput {
  readonly schedules: readonly ScheduleView[];
  readonly heading: string;
  readonly headingId: string;
  readonly manageHref: InternalPath;
  readonly cardBody?: Snippet<[ScheduleView]>;
}

export interface ScheduledRunCardView {
  readonly schedule: ScheduleView;
  readonly failedLastRun: FailedScheduleRunView | null;
}

export interface ScheduledRunsSectionState {
  readonly heading: string;
  readonly headingId: string;
  readonly manageHref: InternalPath;
  readonly cards: readonly ScheduledRunCardView[];
}

export function resolveFailedScheduleLastRun(
  lastRun: ScheduleLastRunView | null | undefined,
): FailedScheduleRunView | null {
  if (lastRun === null || lastRun === undefined) {
    return null;
  }
  assertInvariant(
    typeof lastRun === "object",
    "ScheduledRunsSection schedule.lastRun must be an object or null",
  );
  if (lastRun.state !== "failed") {
    return null;
  }
  assertInvariant(
    typeof lastRun.runId === "string",
    "ScheduledRunsSection failed lastRun.runId must be a string",
  );
  assertInvariant(
    POSITIVE_INTEGER_ID_PATTERN.test(lastRun.runId),
    `ScheduledRunsSection failed lastRun.runId must be a positive integer, got ${lastRun.runId}`,
  );
  const rawReason = lastRun.failureReason;
  assertInvariant(
    rawReason === null || rawReason === undefined || typeof rawReason === "string",
    "ScheduledRunsSection failed lastRun.failureReason must be a string or null",
  );
  const trimmedReason = rawReason?.trim() ?? "";
  return {
    runId: lastRun.runId,
    href: `/runs/${lastRun.runId}`,
    failureReason: trimmedReason.length > 0 ? trimmedReason : null,
  };
}

export function resolveScheduledRunsSectionState(
  input: ScheduledRunsSectionInput,
): ScheduledRunsSectionState {
  assertInvariant(
    Array.isArray(input.schedules),
    "ScheduledRunsSection schedules must be an array",
  );
  assertInvariant(
    input.schedules.length <= SCHEDULED_RUNS_MAX,
    `ScheduledRunsSection schedule count ${input.schedules.length} exceeds ${SCHEDULED_RUNS_MAX}`,
  );
  assertInvariant(
    typeof input.heading === "string",
    "ScheduledRunsSection heading must be a string",
  );
  const heading = input.heading.trim();
  assertInvariant(heading.length > 0, "ScheduledRunsSection heading must be non-empty");
  assertInvariant(
    typeof input.headingId === "string",
    "ScheduledRunsSection headingId must be a string",
  );
  assertInvariant(input.headingId.length > 0, "ScheduledRunsSection headingId must be non-empty");
  assertInvariant(
    !WHITESPACE_OR_CONTROL_PATTERN.test(input.headingId),
    "ScheduledRunsSection headingId must not contain whitespace or control characters",
  );
  assertInvariant(
    typeof input.manageHref === "string",
    "ScheduledRunsSection manageHref must be a string",
  );
  assertInvariant(
    input.manageHref.startsWith("/"),
    `ScheduledRunsSection manageHref must start with '/', got ${input.manageHref}`,
  );
  assertInvariant(
    !input.manageHref.startsWith("//"),
    `ScheduledRunsSection manageHref must not be protocol-relative, got ${input.manageHref}`,
  );
  assertInvariant(
    !UNSAFE_PATH_CHAR_PATTERN.test(input.manageHref),
    `ScheduledRunsSection manageHref contains unsafe characters: ${input.manageHref}`,
  );
  assertInvariant(
    input.cardBody === undefined || typeof input.cardBody === "function",
    "ScheduledRunsSection cardBody must be a snippet function when provided",
  );

  const seenPublicIds = new Set<string>();
  const cards: ScheduledRunCardView[] = [];
  for (const schedule of input.schedules) {
    assertInvariant(
      schedule !== null && typeof schedule === "object",
      "ScheduledRunsSection schedule entry must be an object",
    );
    assertInvariant(
      typeof schedule.publicId === "string",
      "ScheduledRunsSection schedule.publicId must be a string",
    );
    assertInvariant(
      schedule.publicId.trim().length > 0,
      "ScheduledRunsSection schedule.publicId must be non-empty",
    );
    assertInvariant(
      !seenPublicIds.has(schedule.publicId),
      `ScheduledRunsSection duplicate schedule.publicId: ${schedule.publicId}`,
    );
    assertInvariant(
      typeof schedule.capacityUnit === "string" && schedule.capacityUnit.trim().length > 0,
      "ScheduledRunsSection schedule.capacityUnit must be non-empty",
    );
    assertInvariant(
      typeof schedule.timeZone === "string" && schedule.timeZone.trim().length > 0,
      "ScheduledRunsSection schedule.timeZone must be non-empty",
    );
    assertInvariant(
      typeof schedule.enabled === "boolean",
      "ScheduledRunsSection schedule.enabled must be a boolean",
    );
    seenPublicIds.add(schedule.publicId);
    cards.push({
      schedule,
      failedLastRun: resolveFailedScheduleLastRun(schedule.lastRun),
    });
  }

  assertInvariant(
    cards.length === input.schedules.length,
    "ScheduledRunsSection resolved card count must match schedules length",
  );
  return {
    heading,
    headingId: input.headingId,
    manageHref: input.manageHref,
    cards,
  };
}
