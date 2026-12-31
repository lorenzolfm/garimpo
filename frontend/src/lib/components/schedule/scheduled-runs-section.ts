import type { Snippet } from "svelte";
import { assertInvariant } from "$lib/invariant";
import { RUN_STATES } from "$lib/runs";
import {
  formatScheduleWindowInTimeZone,
  type RunStateName,
  type ScheduleLastRunView,
  type ScheduleView,
} from "$lib/schedule";

export { formatScheduleWindowInTimeZone };

export type InternalPath = `/${string}`;

export const SCHEDULED_RUNS_MAX = 256;

const WHITESPACE_OR_CONTROL_PATTERN = /[\s\u0000-\u001f\u007f]/;
const UNSAFE_PATH_CHAR_PATTERN = /[\\\s\u0000-\u001f\u007f]/;
const POSITIVE_INTEGER_ID_PATTERN = /^[1-9]\d*$/;
const VALID_RUN_STATES: ReadonlySet<RunStateName> = new Set<RunStateName>(RUN_STATES);

assertInvariant(Number.isInteger(SCHEDULED_RUNS_MAX), "SCHEDULED_RUNS_MAX must be an integer");
assertInvariant(SCHEDULED_RUNS_MAX > 0, "SCHEDULED_RUNS_MAX must be positive");
assertInvariant(VALID_RUN_STATES.size === RUN_STATES.length, "RUN_STATES must be unique");

export type ScheduleLastRunSummary =
  | {
      readonly kind: "problem";
      readonly runId: string;
      readonly state: "failed";
      readonly href: InternalPath;
      readonly failureReason: string | null;
    }
  | {
      readonly kind: "problem";
      readonly runId: string;
      readonly state: "cancelled";
      readonly href: InternalPath;
      readonly failureReason: string;
    }
  | {
      readonly kind: "status";
      readonly runId: string;
      readonly state: Exclude<RunStateName, "failed">;
      readonly href: InternalPath;
    };

export interface ScheduledRunsSectionInput {
  readonly schedules: readonly ScheduleView[];
  readonly heading: string;
  readonly headingId: string;
  readonly manageHref: InternalPath;
  readonly cardBody?: Snippet<[ScheduleView]>;
}

export interface ScheduledRunCardView {
  readonly schedule: ScheduleView;
  readonly lastRun: ScheduleLastRunSummary | null;
}

export interface ScheduledRunsSectionState {
  readonly heading: string;
  readonly headingId: string;
  readonly manageHref: InternalPath;
  readonly cards: readonly ScheduledRunCardView[];
}

export function resolveScheduleLastRun(
  lastRun: ScheduleLastRunView | null | undefined,
): ScheduleLastRunSummary | null {
  if (lastRun === null || lastRun === undefined) {
    return null;
  }
  assertInvariant(
    typeof lastRun === "object",
    "ScheduledRunsSection schedule.lastRun must be an object or null",
  );
  assertInvariant(
    typeof lastRun.state === "string",
    `ScheduledRunsSection lastRun.state is invalid: ${String(lastRun.state)}`,
  );
  assertInvariant(
    VALID_RUN_STATES.has(lastRun.state),
    `ScheduledRunsSection lastRun.state is invalid: ${String(lastRun.state)}`,
  );
  assertInvariant(
    typeof lastRun.runId === "string",
    "ScheduledRunsSection lastRun.runId must be a string",
  );
  assertInvariant(
    POSITIVE_INTEGER_ID_PATTERN.test(lastRun.runId),
    `ScheduledRunsSection lastRun.runId must be a positive integer, got ${lastRun.runId}`,
  );
  const rawReason = lastRun.failureReason;
  assertInvariant(
    rawReason === null || rawReason === undefined || typeof rawReason === "string",
    "ScheduledRunsSection lastRun.failureReason must be a string or null",
  );
  const trimmedReason = rawReason?.trim() ?? "";
  const failureReason = trimmedReason.length > 0 ? trimmedReason : null;
  if (failureReason !== null) {
    assertInvariant(
      lastRun.state === "failed" || lastRun.state === "cancelled",
      `ScheduledRunsSection lastRun.failureReason is invalid on state '${lastRun.state}'`,
    );
  }
  const href: InternalPath = `/runs/${lastRun.runId}`;
  if (lastRun.state === "failed") {
    return {
      kind: "problem",
      runId: lastRun.runId,
      state: "failed",
      href,
      failureReason,
    };
  }
  if (lastRun.state === "cancelled" && failureReason !== null) {
    return {
      kind: "problem",
      runId: lastRun.runId,
      state: "cancelled",
      href,
      failureReason,
    };
  }
  return {
    kind: "status",
    runId: lastRun.runId,
    state: lastRun.state,
    href,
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
      lastRun: resolveScheduleLastRun(schedule.lastRun),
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
