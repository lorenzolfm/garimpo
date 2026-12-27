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
