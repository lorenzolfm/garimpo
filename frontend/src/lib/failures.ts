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

export type FailureChartViewMode = "chart" | "table";

export type FailureLegendTooltipReason = "hover" | "focus" | "hover-focus" | "pinned";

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

export type FailureXAxisTick = {
  readonly index: number;
  readonly label: string;
  readonly compactOnly: boolean;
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

export function transitionLegendTooltip(
  state: FailureLegendTooltipState,
  event: FailureLegendTooltipEvent,
): FailureLegendTooltipState {
  switch (event.kind) {
    case "dismiss":
      return CLOSED_LEGEND_TOOLTIP_STATE;
    case "mouse_enter":
      if (state.kind === "open" && state.cause === event.cause) {
        return state.reason === "focus"
          ? { kind: "open", cause: event.cause, reason: "hover-focus" }
          : state;
      }
      return { kind: "open", cause: event.cause, reason: "hover" };
    case "mouse_leave":
      if (state.kind !== "open" || state.cause !== event.cause) {
        return state;
      }
      if (state.reason === "hover") {
        return CLOSED_LEGEND_TOOLTIP_STATE;
      }
      if (state.reason === "hover-focus") {
        return { kind: "open", cause: event.cause, reason: "focus" };
      }
      return state;
    case "focus":
      if (state.kind === "open" && state.cause === event.cause) {
        return state.reason === "hover"
          ? { kind: "open", cause: event.cause, reason: "hover-focus" }
          : state;
      }
      return { kind: "open", cause: event.cause, reason: "focus" };
    case "blur":
      if (state.kind !== "open" || state.cause !== event.cause) {
        return state;
      }
      if (state.reason === "hover-focus") {
        return { kind: "open", cause: event.cause, reason: "hover" };
      }
      if (state.reason === "focus" || state.reason === "pinned") {
        return CLOSED_LEGEND_TOOLTIP_STATE;
      }
      return state;
    case "toggle":
      if (state.kind === "open" && state.cause === event.cause) {
        return state.reason === "hover"
          ? { kind: "open", cause: event.cause, reason: "pinned" }
          : CLOSED_LEGEND_TOOLTIP_STATE;
      }
      return { kind: "open", cause: event.cause, reason: "pinned" };
  }
}

export function failureXAxisTicks(days: readonly FailureTrendDayView[]): FailureXAxisTick[] {
  const len = days.length;
  if (len === 0) return [];
  if (len === 1) {
    return [
      {
        index: 0,
        label: days[0].date.slice(5),
        compactOnly: false,
        align: "center",
        leftPercent: 50,
      },
    ];
  }

  const makeTick = (index: number, compactOnly: boolean): FailureXAxisTick => {
    if (index === 0) {
      return {
        index,
        label: days[index].date.slice(5),
        compactOnly,
        align: "left",
        leftPercent: 0,
      };
    }
    if (index === len - 1) {
      return {
        index,
        label: days[index].date.slice(5),
        compactOnly,
        align: "right",
        leftPercent: 100,
      };
    }
    return {
      index,
      label: days[index].date.slice(5),
      compactOnly,
      align: "center",
      leftPercent: ((index + 0.5) / len) * 100,
    };
  };

  if (len <= 6) {
    const mid = Math.floor((len - 1) / 2);
    const indices = Array.from(new Set([0, mid, len - 1]));
    return indices.map((index) => makeTick(index, false));
  }

  const q1 = Math.round((len - 1) * 0.25);
  const mid = Math.round((len - 1) * 0.5);
  const q3 = Math.round((len - 1) * 0.75);
  return [
    makeTick(0, false),
    makeTick(q1, true),
    makeTick(mid, false),
    makeTick(q3, true),
    makeTick(len - 1, false),
  ];
}
