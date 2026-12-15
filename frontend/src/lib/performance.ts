import type { WorkerStatusName } from "$lib/machines";

export type InsightMetricName =
  | "run_duration_p50"
  | "run_duration_p95"
  | "job_duration_p50"
  | "job_duration_p95"
  | "queue_wait_p50"
  | "queue_wait_p95"
  | "worker_utilisation"
  | "failure_rate"
  | "infra_failure_rate"
  | "code_failure_rate"
  | "flaky_rate";

export type InsightStateName = "open" | "tracking" | "improved" | "no_change" | "worse";

export type InsightScopeView =
  { kind: "project" } | { kind: "check"; name: string } | { kind: "machine"; name: string };

export type InsightEvaluationView = {
  resultValue: number;
  windowStart: string;
  windowEnd: string;
  sampleCount: number;
  evaluatedAt: string;
};

export type InsightLifecycleView =
  | { state: "open"; githubIssueNumber: number | null }
  | { state: "tracking"; githubIssueNumber: number; trackingStartedAt: string }
  | {
      state: "improved" | "no_change" | "worse";
      githubIssueNumber: number;
      trackingStartedAt: string;
      evaluation: InsightEvaluationView;
    };

export type InsightView = {
  id: string;
  projectId: string;
  metric: InsightMetricName;
  scope: InsightScopeView;
  title: string;
  action: string;
  baselineValue: number;
  baselineWindowStart: string | null;
  baselineWindowEnd: string | null;
  baselineSampleCount: number;
  thresholdRatio: number;
  reflectWindowDays: number;
  reflectMinRuns: number;
  createdAt: string | null;
  updatedAt: string | null;
} & InsightLifecycleView;

export type DailyDurationView = {
  date: string;
  sampleCount: number;
  p50Seconds: number | null;
  p95Seconds: number | null;
};

export type CheckDurationView = {
  checkName: string;
  sampleCount: number;
  p50Seconds: number | null;
  p95Seconds: number | null;
  infraFailures: number;
  codeFailures: number;
  evaluatedCommits: number;
  flakyCommits: number;
  daily: DailyDurationView[];
};

export type DailyFailureView = {
  date: string;
  totalJobs: number;
  succeededJobs: number;
  infraFailures: number;
  codeFailures: number;
  infraFailureRate: number;
  codeFailureRate: number;
};

export type DailyFlakyView = {
  date: string;
  evaluatedPairs: number;
  flakyPairs: number;
  flakyRate: number;
};

export type FlakyCheckView = {
  checkName: string;
  evaluatedCommits: number;
  flakyCommits: number;
  flakyRate: number;
};

export type DailyWorkerUtilisationView = {
  date: string;
  busySeconds: number;
  capacitySeconds: number;
  utilisation: number;
};

export type WorkerUtilisationView = {
  workerId: string;
  workerName: string;
  status: WorkerStatusName;
  maxConcurrency: number;
  totalBusySeconds: number;
  overallUtilisation: number;
  daily: DailyWorkerUtilisationView[];
};

export type PerformanceSummaryView = {
  totalRuns: number;
  runP50Seconds: number | null;
  runP95Seconds: number | null;
  queueWaitP50Seconds: number | null;
  queueWaitP95Seconds: number | null;
  totalTerminalJobs: number;
  infraFailures: number;
  codeFailures: number;
  infraFailureRate: number;
  codeFailureRate: number;
  flakyPairs: number;
  evaluatedPairs: number;
  flakyRate: number;
};

export type PerformanceProjectOption = {
  id: string;
  slug: string;
  repository: string;
};

export type NonEmptyPerformanceProjects = [PerformanceProjectOption, ...PerformanceProjectOption[]];

export type PerformancePageState =
  | { kind: "empty" }
  | { kind: "projects_error"; problem: string }
  | {
      kind: "performance_error";
      projects: NonEmptyPerformanceProjects;
      selectedSlug: string;
      selectedCheck: string | null;
      problem: string;
    }
  | {
      kind: "ready";
      projects: NonEmptyPerformanceProjects;
      selectedSlug: string;
      selectedCheck: string | null;
      performance: ProjectPerformanceView;
    };

export type ProjectPerformanceView = {
  project: PerformanceProjectOption;
  windowStart: string | null;
  windowEnd: string | null;
  summary: PerformanceSummaryView;
  runDurationDaily: DailyDurationView[];
  checkDurationSeries: CheckDurationView[];
  queueWaitDaily: DailyDurationView[];
  workerUtilisation: WorkerUtilisationView[];
  failureRateDaily: DailyFailureView[];
  flakyRateDaily: DailyFlakyView[];
  flakyChecks: FlakyCheckView[];
  insights: InsightView[];
};

export type ChartAnnotation = {
  insightId: string;
  date: string;
  xRatio: number;
  label: string;
  tooltip: string;
  state: InsightStateName;
};

export type AnnotationPillLayout = {
  date: string;
  xRatio: number;
  lineX: number;
  pillX: number;
  pillWidth: number;
  lane: number;
  label: string;
  tooltip: string;
  state: InsightStateName;
  primaryInsightId: string;
  items: ChartAnnotation[];
};

export const WORKER_COLORS = ["#34d399", "#38bdf8", "#fbbf24", "#c084fc", "#fb7185"] as const;

export const WORKER_DASH_PATTERNS: readonly (string | undefined)[] = [
  undefined,
  "6 3",
  "2 3",
  "6 2 2 2",
];

export function workerSeriesStyle(index: number): { color: string; dashArray?: string } {
  const safeIndex = Math.max(0, Math.floor(index));
  const color = WORKER_COLORS[safeIndex % WORKER_COLORS.length];
  const patternIndex = Math.floor(safeIndex / WORKER_COLORS.length) % WORKER_DASH_PATTERNS.length;
  const dashArray = WORKER_DASH_PATTERNS[patternIndex];
  return dashArray ? { color, dashArray } : { color };
}

export type WindowDays = 7 | 14 | 30 | 90;

const WINDOW_OPTIONS: readonly WindowDays[] = [7, 14, 30, 90];

export function windowOptions(): readonly WindowDays[] {
  return WINDOW_OPTIONS;
}

export function parseWindowDays(raw: string | null): WindowDays {
  if (raw === "7") return 7;
  if (raw === "14") return 14;
  if (raw === "90") return 90;
  return 30;
}

const CHECK_NAME_PATTERN = /^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$/;

export function parseCheckName(raw: string | null): string | null {
  if (raw === null) return null;
  return CHECK_NAME_PATTERN.test(raw) ? raw : null;
}

export function resolveServerSelectedCheck(
  series: readonly CheckDurationView[],
  requestedCheck: string | null,
): string | null {
  if (requestedCheck === null) return null;
  if (series.length === 0) return requestedCheck;
  return series.some((item) => item.checkName === requestedCheck) ? requestedCheck : null;
}

export function resolveActiveCheck(
  series: readonly CheckDurationView[],
  selectedCheckName: string | null,
): CheckDurationView | null {
  if (series.length === 0) return null;
  if (selectedCheckName !== null) {
    const match = series.find((item) => item.checkName === selectedCheckName);
    if (match !== undefined) return match;
  }
  return series[0];
}

export function isRatioMetric(metric: InsightMetricName): boolean {
  return (
    metric === "worker_utilisation" ||
    metric === "failure_rate" ||
    metric === "infra_failure_rate" ||
    metric === "code_failure_rate" ||
    metric === "flaky_rate"
  );
}

export function formatSeconds(seconds: number | null): string {
  if (seconds === null || !Number.isFinite(seconds) || seconds < 0) {
    return "—";
  }
  if (seconds < 10) {
    return `${seconds.toFixed(1)}s`;
  }
  const rounded = Math.round(seconds);
  const hours = Math.floor(rounded / 3600);
  const minutes = Math.floor((rounded % 3600) / 60);
  const secs = rounded % 60;
  if (hours > 0) {
    return `${hours}h ${String(minutes).padStart(2, "0")}m`;
  }
  if (minutes > 0) {
    return `${minutes}m ${String(secs).padStart(2, "0")}s`;
  }
  return `${secs}s`;
}

export function formatPercent(ratio: number | null): string {
  if (ratio === null || !Number.isFinite(ratio)) {
    return "—";
  }
  return `${(Math.max(0, ratio) * 100).toFixed(1)}%`;
}

export function formatMetricValue(metric: InsightMetricName, value: number | null): string {
  if (value === null) {
    return "—";
  }
  return isRatioMetric(metric) ? formatPercent(value) : formatSeconds(value);
}

export function formatDeltaPercent(
  baseline: number,
  result: number | null,
  metric: InsightMetricName,
): string {
  if (
    result === null ||
    !Number.isFinite(baseline) ||
    !Number.isFinite(result) ||
    baseline < 0 ||
    result < 0
  ) {
    return "—";
  }
  if (baseline === 0) {
    if (result === 0) return "0.0%";
    if (!isRatioMetric(metric)) {
      return `+${formatSeconds(result)}`;
    }
    return `+${(result * 100).toFixed(1)}pp`;
  }
  const pct = ((result - baseline) / baseline) * 100;
  const sign = pct > 0 ? "+" : "";
  return `${sign}${pct.toFixed(1)}%`;
}

export function formatScope(scope: InsightScopeView): string {
  switch (scope.kind) {
    case "project":
      return "project";
    case "check":
      return `check:${scope.name}`;
    case "machine":
      return `machine:${scope.name}`;
  }
}

export function metricLabel(metric: InsightMetricName): string {
  switch (metric) {
    case "run_duration_p50":
      return "Run duration p50";
    case "run_duration_p95":
      return "Run duration p95";
    case "job_duration_p50":
      return "Job duration p50";
    case "job_duration_p95":
      return "Job duration p95";
    case "queue_wait_p50":
      return "Queue wait p50";
    case "queue_wait_p95":
      return "Queue wait p95";
    case "worker_utilisation":
      return "Worker utilisation";
    case "failure_rate":
      return "Failure rate";
    case "infra_failure_rate":
      return "Infra failure rate";
    case "code_failure_rate":
      return "Code failure rate";
    case "flaky_rate":
      return "Flaky check rate";
  }
}

export function insightStateLabel(state: InsightStateName): string {
  switch (state) {
    case "open":
      return "open";
    case "tracking":
      return "tracking";
    case "improved":
      return "improved";
    case "no_change":
      return "no change";
    case "worse":
      return "worse";
  }
}

export function insightStateTone(state: InsightStateName): string {
  switch (state) {
    case "improved":
      return "border-emerald-500/40 bg-emerald-500/10 text-emerald-300";
    case "worse":
      return "border-rose-500/40 bg-rose-500/10 text-rose-300";
    case "tracking":
      return "border-sky-500/40 bg-sky-500/10 text-sky-300";
    case "no_change":
      return "border-zinc-600 bg-zinc-800/80 text-zinc-300";
    case "open":
      return "border-amber-500/40 bg-amber-500/10 text-amber-300";
  }
}

export function annotationStroke(state: InsightStateName): string {
  switch (state) {
    case "improved":
      return "#34d399";
    case "worse":
      return "#fb7185";
    case "tracking":
      return "#38bdf8";
    case "no_change":
      return "#a1a1aa";
    case "open":
      return "#fbbf24";
  }
}

export function buildAnnotations(
  insights: InsightView[],
  dates: string[],
  metrics?: readonly InsightMetricName[],
): ChartAnnotation[] {
  if (dates.length === 0) {
    return [];
  }
  const indexByDate = new Map<string, number>();
  dates.forEach((date, idx) => indexByDate.set(date, idx));
  const denom = Math.max(1, dates.length - 1);
  const out: ChartAnnotation[] = [];
  for (const insight of insights) {
    if (metrics && !metrics.includes(insight.metric)) {
      continue;
    }
    const anchorIso = insight.state === "open" ? insight.createdAt : insight.trackingStartedAt;
    if (!anchorIso) {
      continue;
    }
    const anchorDate = anchorIso.slice(0, 10);
    const idx = indexByDate.get(anchorDate);
    if (idx === undefined) {
      continue;
    }
    const xRatio = dates.length === 1 ? 0.5 : idx / denom;
    const label =
      insight.githubIssueNumber !== null ? `#${insight.githubIssueNumber}` : `i${insight.id}`;
    const before = formatMetricValue(insight.metric, insight.baselineValue);
    const after =
      insight.state === "improved" || insight.state === "no_change" || insight.state === "worse"
        ? ` -> ${formatMetricValue(insight.metric, insight.evaluation.resultValue)}`
        : "";
    out.push({
      insightId: insight.id,
      date: anchorDate,
      xRatio,
      label,
      tooltip: `${insight.title} (${insightStateLabel(insight.state)}: ${before}${after})`,
      state: insight.state,
    });
  }
  return out;
}

export function layoutAnnotationPills(
  annotations: ChartAnnotation[],
  plotLeft: number,
  plotWidth: number,
  minGap = 4,
): AnnotationPillLayout[] {
  if (annotations.length === 0) {
    return [];
  }
  const byDate = new Map<string, ChartAnnotation[]>();
  for (const ann of annotations) {
    const existing = byDate.get(ann.date);
    if (existing) {
      existing.push(ann);
    } else {
      byDate.set(ann.date, [ann]);
    }
  }
  const minX = plotLeft;
  const maxX = plotLeft + plotWidth;
  const grouped = Array.from(byDate.values()).sort((a, b) => a[0].xRatio - b[0].xRatio);
  const laneRightEdges: number[] = [];
  const laidOut: AnnotationPillLayout[] = [];

  for (const items of grouped) {
    const first = items[0];
    const label = items.length === 1 ? first.label : `${first.label} +${items.length - 1}`;
    const tooltip =
      items.length === 1
        ? first.tooltip
        : items.map((item) => `${item.label}: ${item.tooltip}`).join(" · ");
    const pillWidth = Math.max(28, Math.ceil(label.length * 6.2 + 12));
    const lineX = plotLeft + first.xRatio * plotWidth;
    const rawPillX = lineX - pillWidth / 2;
    const pillX = Math.max(minX, Math.min(rawPillX, maxX - pillWidth));

    let lane = laneRightEdges.findIndex((rightEdge) => rightEdge + minGap <= pillX);
    if (lane === -1) {
      lane = laneRightEdges.length;
      laneRightEdges.push(pillX + pillWidth);
    } else {
      laneRightEdges[lane] = pillX + pillWidth;
    }

    laidOut.push({
      date: first.date,
      xRatio: first.xRatio,
      lineX,
      pillX,
      pillWidth,
      lane,
      label,
      tooltip,
      state: first.state,
      primaryInsightId: first.insightId,
      items,
    });
  }

  return laidOut;
}

export function maxSeriesValue(seriesList: (number | null)[][], floor = 1): number {
  let max = 0;
  for (const series of seriesList) {
    for (const val of series) {
      if (val !== null && Number.isFinite(val) && val > max) {
        max = val;
      }
    }
  }
  return max > 0 ? max * 1.15 : floor;
}

export function buildLinePath(
  values: (number | null)[],
  plotWidth: number,
  plotHeight: number,
  maxVal: number,
  padLeft: number,
  padTop: number,
): string {
  if (values.length === 0 || maxVal <= 0) {
    return "";
  }
  const denom = Math.max(1, values.length - 1);
  let path = "";
  let penDown = false;
  for (let i = 0; i < values.length; i += 1) {
    const val = values[i];
    if (val === null || !Number.isFinite(val)) {
      penDown = false;
      continue;
    }
    const x = padLeft + (values.length === 1 ? plotWidth / 2 : (i / denom) * plotWidth);
    const clamped = Math.max(0, Math.min(val, maxVal));
    const y = padTop + plotHeight - (clamped / maxVal) * plotHeight;
    path += `${penDown ? "L" : "M"}${x.toFixed(1)},${y.toFixed(1)}`;
    penDown = true;
  }
  return path;
}
