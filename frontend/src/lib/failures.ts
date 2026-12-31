import { assertInvariant, assertNever } from "./invariant.ts";

export const FAILURE_CAUSES = Object.freeze([
  "code",
  "deploy",
  "infrastructure",
  "network",
  "timeout",
  "dependency",
  "unknown",
] as const);

export type FailureCauseName = (typeof FAILURE_CAUSES)[number];

export const FAILURE_TREND_RUNS = Object.freeze(["all", "main", "pull_requests"] as const);

export type FailureTrendRunsName = (typeof FAILURE_TREND_RUNS)[number];

export type FailureTrendDayView = {
  date: string;
  finishedRuns: number;
  failedRuns: Partial<Record<FailureCauseName, number>>;
};

export type FailureTrendFilter = {
  allProjects: boolean;
  runs: FailureTrendRunsName;
};

export type FailureTrendState = FailureTrendFilter &
  ({ kind: "ready"; days: FailureTrendDayView[] } | { kind: "error"; problem: string });

export const FAILURE_TREND_DAYS_MAX = 366;

export const FAILURE_CHART_VIEW_MODES = Object.freeze(["chart", "table"] as const);

export type FailureChartViewMode = (typeof FAILURE_CHART_VIEW_MODES)[number];

export const FAILURE_LEGEND_TOOLTIP_REASONS = Object.freeze([
  "hover",
  "focus",
  "hover-focus",
  "pinned",
] as const);

export type FailureLegendTooltipReason = (typeof FAILURE_LEGEND_TOOLTIP_REASONS)[number];

export type FailureLegendTooltipState =
  | { readonly kind: "closed" }
  | {
      readonly kind: "open";
      readonly cause: FailureCauseName;
      readonly reason: FailureLegendTooltipReason;
    };

export const CLOSED_LEGEND_TOOLTIP_STATE: FailureLegendTooltipState = Object.freeze({
  kind: "closed",
});

export type FailureLegendTooltipEvent =
  | { readonly kind: "mouse_enter"; readonly cause: FailureCauseName }
  | { readonly kind: "mouse_leave"; readonly cause: FailureCauseName }
  | { readonly kind: "focus"; readonly cause: FailureCauseName }
  | { readonly kind: "blur"; readonly cause: FailureCauseName }
  | { readonly kind: "toggle"; readonly cause: FailureCauseName }
  | { readonly kind: "dismiss" };

export type FailureReadoutState =
  | { readonly kind: "summary" }
  | { readonly kind: "preview"; readonly date: string }
  | { readonly kind: "pinned"; readonly date: string }
  | {
      readonly kind: "pinned_preview";
      readonly pinnedDate: string;
      readonly previewDate: string;
    };

export const SUMMARY_FAILURE_READOUT_STATE: FailureReadoutState = Object.freeze({
  kind: "summary",
});

export type FailureReadoutEvent =
  | { readonly kind: "preview"; readonly date: string }
  | { readonly kind: "toggle_pin"; readonly date: string; readonly keepPreview: boolean }
  | { readonly kind: "clear_preview" }
  | { readonly kind: "reset" };

export type ResolvedFailureReadout =
  | {
      readonly kind: "summary";
      readonly activeIndex: null;
      readonly activeDay: null;
      readonly activeDate: null;
      readonly pinnedDate: null;
      readonly isPinned: false;
    }
  | {
      readonly kind: "day";
      readonly activeIndex: number;
      readonly activeDay: FailureTrendDayView;
      readonly activeDate: string;
      readonly pinnedDate: string | null;
      readonly isPinned: boolean;
    };

const SUMMARY_RESOLVED_READOUT: ResolvedFailureReadout = Object.freeze({
  kind: "summary",
  activeIndex: null,
  activeDay: null,
  activeDate: null,
  pinnedDate: null,
  isPinned: false,
});

export type FailureXAxisTick = {
  readonly index: number;
  readonly label: string;
  readonly wideOnly: boolean;
  readonly align: "left" | "center" | "right";
  readonly leftPercent: number;
};

const CAUSE_DESCRIPTIONS: Record<FailureCauseName, string> = {
  code: "The build, test, lint or check itself failed.",
  deploy: "The deploy hand-off failed.",
  infrastructure: "The worker, its Nix daemon or its machine failed.",
  network: "A download or a request to another service failed.",
  timeout: "The job reached its time limit.",
  dependency: "A job that it needs failed.",
  unknown: "No pattern matched its log.",
};

const CAUSE_COLORS: Record<FailureCauseName, string> = {
  code: "var(--color-chart-blue)",
  deploy: "var(--color-chart-orange)",
  infrastructure: "var(--color-chart-aqua)",
  network: "var(--color-chart-violet)",
  timeout: "var(--color-chart-pink)",
  dependency: "var(--color-chart-green)",
  unknown: "var(--color-chart-neutral)",
};

const TREND_RUNS_LABELS: Record<FailureTrendRunsName, string> = {
  all: "All runs",
  main: "Default branch",
  pull_requests: "Pull requests",
};

export function failureCauseDescription(cause: FailureCauseName): string {
  return CAUSE_DESCRIPTIONS[cause];
}

export function failureCauseColor(cause: FailureCauseName): string {
  return CAUSE_COLORS[cause];
}

export function failureTrendRunsLabel(runs: FailureTrendRunsName): string {
  return TREND_RUNS_LABELS[runs];
}

export function parseFailureTrendFilter(params: URLSearchParams): FailureTrendFilter {
  const raw = params.get("runs");
  return {
    allProjects: params.get("failures") === "all-projects",
    runs: FAILURE_TREND_RUNS.find((name) => name === raw) ?? "all",
  };
}

export function writeFailureTrendFilter(params: URLSearchParams, filter: FailureTrendFilter): void {
  if (filter.allProjects) {
    params.set("failures", "all-projects");
  } else {
    params.delete("failures");
  }
  if (filter.runs === "all") {
    params.delete("runs");
  } else {
    params.set("runs", filter.runs);
  }
}

export function failedRunsOf(day: FailureTrendDayView): number {
  return FAILURE_CAUSES.reduce((total, cause) => total + (day.failedRuns[cause] ?? 0), 0);
}

export function failureShare(runs: number, finishedRuns: number): number | null {
  return finishedRuns > 0 ? runs / finishedRuns : null;
}

export function causesPresent(days: readonly FailureTrendDayView[]): FailureCauseName[] {
  return FAILURE_CAUSES.filter((cause) => days.some((day) => (day.failedRuns[cause] ?? 0) > 0));
}

export function sumFailureTrend(days: readonly FailureTrendDayView[]): FailureTrendDayView {
  const total: FailureTrendDayView = { date: "", finishedRuns: 0, failedRuns: {} };
  for (const day of days) {
    total.finishedRuns += day.finishedRuns;
    for (const cause of FAILURE_CAUSES) {
      const runs = day.failedRuns[cause] ?? 0;
      if (runs > 0) total.failedRuns[cause] = (total.failedRuns[cause] ?? 0) + runs;
    }
  }
  return total;
}

const SHARE_TOPS = [0.1, 0.2, 0.4, 0.6, 0.8, 1] as const;

export function failureShareTop(days: readonly FailureTrendDayView[]): number {
  const highest = Math.max(
    0,
    ...days.map((day) => failureShare(failedRunsOf(day), day.finishedRuns) ?? 0),
  );
  return SHARE_TOPS.find((top) => highest <= top) ?? 1;
}

export function isFailureCauseName(value: unknown): value is FailureCauseName {
  return typeof value === "string" && Object.hasOwn(CAUSE_DESCRIPTIONS, value);
}

export function isFailureChartViewMode(value: unknown): value is FailureChartViewMode {
  return value === "chart" || value === "table";
}

function isFailureLegendTooltipReason(value: unknown): value is FailureLegendTooltipReason {
  return value === "hover" || value === "focus" || value === "hover-focus" || value === "pinned";
}

function assertValidLegendTooltipState(state: FailureLegendTooltipState): void {
  assertInvariant(
    state !== null && typeof state === "object",
    "FailureLegendTooltipState must be an object",
  );
  if (state.kind === "closed") {
    return;
  }
  assertInvariant(
    state.kind === "open",
    `unknown FailureLegendTooltipState kind: ${String((state as { kind?: unknown }).kind)}`,
  );
  assertInvariant(
    isFailureCauseName(state.cause),
    `unknown FailureCauseName: ${String(state.cause)}`,
  );
  assertInvariant(
    isFailureLegendTooltipReason(state.reason),
    `unknown FailureLegendTooltipReason: ${String(state.reason)}`,
  );
}

function assertValidCause(cause: FailureCauseName): void {
  assertInvariant(isFailureCauseName(cause), `unknown FailureCauseName: ${String(cause)}`);
}

export function transitionLegendTooltip(
  state: FailureLegendTooltipState,
  event: FailureLegendTooltipEvent,
): FailureLegendTooltipState {
  assertValidLegendTooltipState(state);
  assertInvariant(
    event !== null && typeof event === "object",
    "FailureLegendTooltipEvent must be an object",
  );

  let next: FailureLegendTooltipState;
  switch (event.kind) {
    case "dismiss":
      next = CLOSED_LEGEND_TOOLTIP_STATE;
      break;
    case "mouse_enter":
      assertValidCause(event.cause);
      if (state.kind === "open" && state.cause === event.cause) {
        next =
          state.reason === "focus"
            ? { kind: "open", cause: event.cause, reason: "hover-focus" }
            : state;
      } else {
        next = { kind: "open", cause: event.cause, reason: "hover" };
      }
      break;
    case "mouse_leave":
      assertValidCause(event.cause);
      if (state.kind !== "open" || state.cause !== event.cause) {
        next = state;
      } else if (state.reason === "hover") {
        next = CLOSED_LEGEND_TOOLTIP_STATE;
      } else if (state.reason === "hover-focus") {
        next = { kind: "open", cause: event.cause, reason: "focus" };
      } else {
        next = state;
      }
      break;
    case "focus":
      assertValidCause(event.cause);
      if (state.kind === "open" && state.cause === event.cause) {
        next =
          state.reason === "hover"
            ? { kind: "open", cause: event.cause, reason: "hover-focus" }
            : state;
      } else {
        next = { kind: "open", cause: event.cause, reason: "focus" };
      }
      break;
    case "blur":
      assertValidCause(event.cause);
      if (state.kind !== "open" || state.cause !== event.cause) {
        next = state;
      } else if (state.reason === "hover-focus") {
        next = { kind: "open", cause: event.cause, reason: "hover" };
      } else if (state.reason === "focus" || state.reason === "pinned") {
        next = CLOSED_LEGEND_TOOLTIP_STATE;
      } else {
        next = state;
      }
      break;
    case "toggle":
      assertValidCause(event.cause);
      if (state.kind === "open" && state.cause === event.cause) {
        next =
          state.reason === "hover"
            ? { kind: "open", cause: event.cause, reason: "pinned" }
            : CLOSED_LEGEND_TOOLTIP_STATE;
      } else {
        next = { kind: "open", cause: event.cause, reason: "pinned" };
      }
      break;
    default:
      return assertNever(event, "FailureLegendTooltipEvent");
  }

  assertValidLegendTooltipState(next);
  return next;
}

function assertNonEmptyDate(date: string, label: string): void {
  assertInvariant(
    typeof date === "string" && date.trim().length > 0,
    `${label} must be a non-empty date string`,
  );
}

function assertValidReadoutState(state: FailureReadoutState): void {
  assertInvariant(
    state !== null && typeof state === "object",
    "FailureReadoutState must be an object",
  );
  switch (state.kind) {
    case "summary":
      return;
    case "preview":
    case "pinned":
      assertNonEmptyDate(state.date, `${state.kind}.date`);
      return;
    case "pinned_preview":
      assertNonEmptyDate(state.pinnedDate, "pinned_preview.pinnedDate");
      assertNonEmptyDate(state.previewDate, "pinned_preview.previewDate");
      assertInvariant(
        state.pinnedDate !== state.previewDate,
        "pinned_preview must have distinct pinnedDate and previewDate",
      );
      return;
    default:
      return assertNever(state, "FailureReadoutState");
  }
}

export function transitionFailureReadout(
  state: FailureReadoutState,
  event: FailureReadoutEvent,
): FailureReadoutState {
  assertValidReadoutState(state);
  assertInvariant(
    event !== null && typeof event === "object",
    "FailureReadoutEvent must be an object",
  );

  let next: FailureReadoutState;
  switch (event.kind) {
    case "reset":
      next = SUMMARY_FAILURE_READOUT_STATE;
      break;
    case "clear_preview":
      switch (state.kind) {
        case "summary":
        case "preview":
          next = SUMMARY_FAILURE_READOUT_STATE;
          break;
        case "pinned":
          next = state;
          break;
        case "pinned_preview":
          next = { kind: "pinned", date: state.pinnedDate };
          break;
        default:
          return assertNever(state, "FailureReadoutState");
      }
      break;
    case "preview":
      assertNonEmptyDate(event.date, "preview.date");
      switch (state.kind) {
        case "summary":
          next = { kind: "preview", date: event.date };
          break;
        case "preview":
          next = state.date === event.date ? state : { kind: "preview", date: event.date };
          break;
        case "pinned":
          next =
            state.date === event.date
              ? state
              : { kind: "pinned_preview", pinnedDate: state.date, previewDate: event.date };
          break;
        case "pinned_preview":
          if (state.pinnedDate === event.date) {
            next = { kind: "pinned", date: state.pinnedDate };
          } else if (state.previewDate === event.date) {
            next = state;
          } else {
            next = {
              kind: "pinned_preview",
              pinnedDate: state.pinnedDate,
              previewDate: event.date,
            };
          }
          break;
        default:
          return assertNever(state, "FailureReadoutState");
      }
      break;
    case "toggle_pin": {
      assertNonEmptyDate(event.date, "toggle_pin.date");
      assertInvariant(
        typeof event.keepPreview === "boolean",
        "toggle_pin.keepPreview must be a boolean",
      );
      const currentPinned =
        state.kind === "pinned"
          ? state.date
          : state.kind === "pinned_preview"
            ? state.pinnedDate
            : null;
      if (currentPinned === event.date) {
        next = event.keepPreview
          ? { kind: "preview", date: event.date }
          : SUMMARY_FAILURE_READOUT_STATE;
      } else {
        next = { kind: "pinned", date: event.date };
      }
      break;
    }
    default:
      return assertNever(event, "FailureReadoutEvent");
  }

  assertValidReadoutState(next);
  return next;
}

function assertBoundedDays(days: readonly FailureTrendDayView[]): void {
  assertInvariant(Array.isArray(days), "days must be an array");
  assertInvariant(
    days.length <= FAILURE_TREND_DAYS_MAX,
    `days length ${days.length} exceeds FAILURE_TREND_DAYS_MAX (${FAILURE_TREND_DAYS_MAX})`,
  );
}

function findDayIndex(days: readonly FailureTrendDayView[], date: string): number | null {
  for (let index = 0; index < days.length; index += 1) {
    if (days[index].date === date) {
      return index;
    }
  }
  return null;
}

export function resolveFailureReadout(
  days: readonly FailureTrendDayView[],
  state: FailureReadoutState,
): ResolvedFailureReadout {
  assertBoundedDays(days);
  assertValidReadoutState(state);

  let resolved: ResolvedFailureReadout;
  switch (state.kind) {
    case "summary":
      resolved = SUMMARY_RESOLVED_READOUT;
      break;
    case "preview": {
      const index = findDayIndex(days, state.date);
      resolved =
        index === null
          ? SUMMARY_RESOLVED_READOUT
          : {
              kind: "day",
              activeIndex: index,
              activeDay: days[index],
              activeDate: state.date,
              pinnedDate: null,
              isPinned: false,
            };
      break;
    }
    case "pinned": {
      const index = findDayIndex(days, state.date);
      resolved =
        index === null
          ? SUMMARY_RESOLVED_READOUT
          : {
              kind: "day",
              activeIndex: index,
              activeDay: days[index],
              activeDate: state.date,
              pinnedDate: state.date,
              isPinned: true,
            };
      break;
    }
    case "pinned_preview": {
      const previewIndex = findDayIndex(days, state.previewDate);
      const pinnedIndex = findDayIndex(days, state.pinnedDate);
      if (previewIndex !== null) {
        resolved = {
          kind: "day",
          activeIndex: previewIndex,
          activeDay: days[previewIndex],
          activeDate: state.previewDate,
          pinnedDate: pinnedIndex !== null ? state.pinnedDate : null,
          isPinned: false,
        };
      } else if (pinnedIndex !== null) {
        resolved = {
          kind: "day",
          activeIndex: pinnedIndex,
          activeDay: days[pinnedIndex],
          activeDate: state.pinnedDate,
          pinnedDate: state.pinnedDate,
          isPinned: true,
        };
      } else {
        resolved = SUMMARY_RESOLVED_READOUT;
      }
      break;
    }
    default:
      return assertNever(state, "FailureReadoutState");
  }

  if (resolved.kind === "day") {
    assertInvariant(
      Number.isInteger(resolved.activeIndex) &&
        resolved.activeIndex >= 0 &&
        resolved.activeIndex < days.length,
      "resolved activeIndex must be within days bounds",
    );
    assertInvariant(
      resolved.activeDay === days[resolved.activeIndex],
      "resolved activeDay must match days[activeIndex]",
    );
    if (resolved.isPinned) {
      assertInvariant(
        resolved.pinnedDate === resolved.activeDate,
        "pinned readout must match pinnedDate",
      );
    }
  }
  return resolved;
}

export function failureReadoutKeyEvent(
  key: string,
  days: readonly FailureTrendDayView[],
  activeIndex: number | null,
  state: FailureReadoutState,
): FailureReadoutEvent | null {
  assertBoundedDays(days);
  assertValidReadoutState(state);
  if (activeIndex !== null) {
    assertInvariant(
      Number.isInteger(activeIndex) && activeIndex >= 0 && activeIndex < days.length,
      `activeIndex ${String(activeIndex)} out of bounds for ${days.length} days`,
    );
  }
  if (days.length === 0) {
    return null;
  }

  const last = days.length - 1;
  const current = activeIndex ?? last;
  switch (key) {
    case "ArrowLeft":
    case "ArrowDown":
      return { kind: "preview", date: days[Math.max(0, current - 1)].date };
    case "ArrowRight":
    case "ArrowUp":
      return { kind: "preview", date: days[Math.min(last, current + 1)].date };
    case "Home":
      return { kind: "preview", date: days[0].date };
    case "End":
      return { kind: "preview", date: days[last].date };
    case "Enter":
    case " ":
      return { kind: "toggle_pin", date: days[current].date, keepPreview: false };
    case "Escape":
      return state.kind === "summary" ? null : { kind: "reset" };
    default:
      return null;
  }
}

function formatTickLabel(date: string): string {
  assertNonEmptyDate(date, "day.date");
  const label = date.length > 5 ? date.slice(5) : date;
  assertInvariant(label.length > 0, "X-axis tick label must be non-empty");
  return label;
}

export function failureXAxisTicks(days: readonly FailureTrendDayView[]): FailureXAxisTick[] {
  assertBoundedDays(days);
  const len = days.length;
  if (len === 0) return [];
  if (len === 1) {
    return [
      {
        index: 0,
        label: formatTickLabel(days[0].date),
        wideOnly: false,
        align: "center",
        leftPercent: 50,
      },
    ];
  }

  const makeTick = (index: number, wideOnly: boolean): FailureXAxisTick => {
    assertInvariant(
      Number.isInteger(index) && index >= 0 && index < len,
      `X-axis tick index ${String(index)} out of bounds 0..${len}`,
    );
    if (index === 0) {
      return {
        index,
        label: formatTickLabel(days[index].date),
        wideOnly,
        align: "left",
        leftPercent: 0,
      };
    }
    if (index === len - 1) {
      return {
        index,
        label: formatTickLabel(days[index].date),
        wideOnly,
        align: "right",
        leftPercent: 100,
      };
    }
    return {
      index,
      label: formatTickLabel(days[index].date),
      wideOnly,
      align: "center",
      leftPercent: ((index + 0.5) / len) * 100,
    };
  };

  let ticks: FailureXAxisTick[];
  if (len <= 6) {
    const mid = Math.floor((len - 1) / 2);
    const indices = Array.from(new Set([0, mid, len - 1]));
    ticks = indices.map((index) => makeTick(index, false));
  } else {
    const q1 = Math.round((len - 1) * 0.25);
    const mid = Math.round((len - 1) * 0.5);
    const q3 = Math.round((len - 1) * 0.75);
    ticks = [
      makeTick(0, false),
      makeTick(q1, true),
      makeTick(mid, false),
      makeTick(q3, true),
      makeTick(len - 1, false),
    ];
  }

  assertInvariant(ticks.length >= 2 && ticks.length <= 5, "tick count must be in 2..=5");
  assertInvariant(
    ticks[0].index === 0 && ticks[0].align === "left" && ticks[0].leftPercent === 0,
    "first X-axis tick must be clamped left at 0%",
  );
  const lastTick = ticks[ticks.length - 1];
  assertInvariant(
    lastTick.index === len - 1 && lastTick.align === "right" && lastTick.leftPercent === 100,
    "last X-axis tick must be clamped right at 100%",
  );
  for (let i = 0; i < ticks.length; i += 1) {
    assertInvariant(
      ticks[i].leftPercent >= 0 && ticks[i].leftPercent <= 100,
      "X-axis tick leftPercent must be in 0..=100",
    );
    if (i > 0) {
      assertInvariant(
        ticks[i].index > ticks[i - 1].index,
        "X-axis tick indices must be strictly increasing",
      );
    }
  }
  return ticks;
}
