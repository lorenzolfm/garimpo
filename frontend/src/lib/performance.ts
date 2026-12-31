import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";
import { assertInvariant } from "./invariant.ts";
import { parseMachineName, type WorkerStatusName } from "./machines.ts";

export const INSIGHT_STATES = Object.freeze([
  "open",
  "tracking",
  "improved",
  "no_change",
  "worse",
] as const);

export type InsightStateName = (typeof INSIGHT_STATES)[number];

export type InsightScopeKind = "project" | "check" | "machine";

export type InsightScopeView =
  { kind: "project" } | { kind: "check"; name: string } | { kind: "machine"; name: string };

const ALL_SCOPE_KINDS = ["project", "check", "machine"] as const;
const METRIC_SCOPES = {
  job_duration_p95: ALL_SCOPE_KINDS,
  job_duration_p50: ALL_SCOPE_KINDS,
  run_duration_p95: ["project"],
  run_duration_p50: ["project"],
  queue_wait_p95: ALL_SCOPE_KINDS,
  queue_wait_p50: ALL_SCOPE_KINDS,
  worker_utilisation: ["machine"],
  failure_rate: ALL_SCOPE_KINDS,
  infra_failure_rate: ALL_SCOPE_KINDS,
  code_failure_rate: ALL_SCOPE_KINDS,
  flaky_rate: ALL_SCOPE_KINDS,
  mutation_cluster_survivors: ["project"],
} as const satisfies Record<string, readonly InsightScopeKind[]>;

export type InsightMetricName = keyof typeof METRIC_SCOPES;

export type InsightTarget = {
  [M in InsightMetricName]: {
    metric: M;
    scope: Extract<InsightScopeView, { kind: (typeof METRIC_SCOPES)[M][number] }>;
  };
}[InsightMetricName];

export const ALL_INSIGHT_METRICS = Object.freeze(
  Object.keys(METRIC_SCOPES).filter(isInsightMetricName),
);

export type CreateInsightFormValues = {
  metric: string;
  scope: string;
  title: string;
  action: string;
  githubIssueNumber: string;
  baselineDays: string;
  thresholdPercent: string;
  reflectWindowDays: string;
  reflectMinRuns: string;
};

export type CreateInsightFieldErrors = Partial<Record<keyof CreateInsightFormValues, string>>;

export type CreateInsightFailure = {
  fieldErrors: CreateInsightFieldErrors;
  problem: string;
};

export type ScopeOption = {
  value: string;
  label: string;
  kind: InsightScopeKind;
};

export function isInsightMetricName(raw: string): raw is InsightMetricName {
  return Object.hasOwn(METRIC_SCOPES, raw);
}

export function allowedScopeKindsForMetric(metric: InsightMetricName): readonly InsightScopeKind[] {
  return METRIC_SCOPES[metric];
}

export function isInsightTarget(target: {
  metric: InsightMetricName;
  scope: InsightScopeView;
}): target is InsightTarget {
  return metricAllowsScopeKind(target.metric, target.scope.kind);
}

export function metricAllowsScopeKind(metric: InsightMetricName, kind: InsightScopeKind): boolean {
  return allowedScopeKindsForMetric(metric).includes(kind);
}

export function parseInsightScope(raw: string): InsightScopeView | null {
  const trimmed = raw.trim();
  if (trimmed === "project") {
    return { kind: "project" };
  }
  if (trimmed.startsWith("check:")) {
    const name = parseCheckName(trimmed.slice("check:".length));
    return name === null ? null : { kind: "check", name };
  }
  if (trimmed.startsWith("machine:")) {
    const name = parseMachineName(trimmed.slice("machine:".length));
    return name.ok ? { kind: "machine", name: name.value } : null;
  }
  return null;
}

export function buildScopeOptions(
  metric: InsightMetricName,
  projectSlug: string,
  checkNames: readonly string[],
  machineNames: readonly string[],
): ScopeOption[] {
  const allowed = allowedScopeKindsForMetric(metric);
  const options: ScopeOption[] = [];
  if (allowed.includes("check")) {
    const seenChecks = new Set<string>();
    for (const name of checkNames) {
      if (name.length > 0 && !seenChecks.has(name)) {
        seenChecks.add(name);
        options.push({ value: `check:${name}`, label: `check:${name}`, kind: "check" });
      }
    }
  }
  if (allowed.includes("machine")) {
    const seenMachines = new Set<string>();
    for (const name of machineNames) {
      if (name.length > 0 && !seenMachines.has(name)) {
        seenMachines.add(name);
        options.push({ value: `machine:${name}`, label: `machine:${name}`, kind: "machine" });
      }
    }
  }
  if (allowed.includes("project")) {
    options.push({ value: "project", label: `project:${projectSlug}`, kind: "project" });
  }
  return options;
}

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
      unknownRequestedSlug?: string | null;
      selectedCheck: string | null;
      problem: string;
    }
  | {
      kind: "ready";
      projects: NonEmptyPerformanceProjects;
      selectedSlug: string;
      unknownRequestedSlug?: string | null;
      selectedCheck: string | null;
      performance: ProjectPerformanceView;
    };

export type DailyRunTimeView = {
  date: string;
  sampleCount: number;
  resultP50Seconds: number | null;
  resultP95Seconds: number | null;
  waitingP50Seconds: number | null;
  runningP50Seconds: number | null;
};

export type RunTimeSeriesView = {
  sender: "person" | "bot";
  daily: DailyRunTimeView[];
};

export type ProjectPerformanceView = {
  project: PerformanceProjectOption;
  windowStart: string | null;
  windowEnd: string | null;
  summary: PerformanceSummaryView;
  runDurationDaily: DailyDurationView[];
  pushToResult?: RunTimeSeriesView[];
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
  title: string;
  before: string;
} & (
  | { state: "open" | "tracking"; evaluation: null }
  | {
      state: "improved" | "no_change" | "worse";
      evaluation: { after: string; delta: string };
    }
);

export type AnnotationEncoding = {
  readonly stroke: string;
  readonly dashArray: string;
  readonly prefix: string;
  readonly label: string;
};

export type SeriesMarkerShape = "circle" | "diamond" | "square" | "triangle";

export type SeriesDashPattern = "solid" | "dashed" | "dotted" | "dash-dot";

export type WorkerSeriesStyle = {
  color: string;
  dashPattern: SeriesDashPattern;
  markerShape: SeriesMarkerShape;
};

export type AnnotationLayoutItem = {
  leftRatio: number;
  row: number;
  annotations: [ChartAnnotation, ...ChartAnnotation[]];
};

const WORKER_COLORS = [
  "var(--color-chart-aqua)",
  "var(--color-chart-orange)",
  "var(--color-chart-green)",
  "var(--color-chart-pink)",
  "var(--color-chart-violet)",
] as const;
const WORKER_DASH_PATTERNS: readonly SeriesDashPattern[] = [
  "solid",
  "dashed",
  "dotted",
  "dash-dot",
];
const WORKER_MARKER_SHAPES: readonly SeriesMarkerShape[] = [
  "circle",
  "diamond",
  "square",
  "triangle",
];

export function seriesDashArray(pattern?: SeriesDashPattern, dashed = false): string | undefined {
  switch (pattern ?? (dashed ? "dashed" : "solid")) {
    case "solid":
      return undefined;
    case "dashed":
      return "6 4";
    case "dotted":
      return "2 3";
    case "dash-dot":
      return "7 3 2 3";
  }
}

export function workerSeriesStyle(index: number): WorkerSeriesStyle {
  const safeIndex = Math.max(0, Math.floor(index));
  const cycle = Math.floor(safeIndex / WORKER_MARKER_SHAPES.length);
  return {
    color: WORKER_COLORS[safeIndex % WORKER_COLORS.length],
    dashPattern: WORKER_DASH_PATTERNS[cycle % WORKER_DASH_PATTERNS.length],
    markerShape: WORKER_MARKER_SHAPES[safeIndex % WORKER_MARKER_SHAPES.length],
  };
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

export const DEFAULT_RETRY_ERROR_MESSAGE = "Retry request failed.";

export const PERFORMANCE_DEPENDENCY = "garimpo:performance";
export const PROJECT_OBSERVABILITY_DEPENDENCY = "garimpo:project-observability";

export type PerformanceDependency =
  typeof PERFORMANCE_DEPENDENCY | typeof PROJECT_OBSERVABILITY_DEPENDENCY;

export const PERFORMANCE_ROUTE_IDS = Object.freeze({
  [PERFORMANCE_DEPENDENCY]: "/performance",
  [PROJECT_OBSERVABILITY_DEPENDENCY]: "/projects/[slug]/observability",
} as const satisfies Record<PerformanceDependency, string>);

export type PerformanceRouteId = (typeof PERFORMANCE_ROUTE_IDS)[PerformanceDependency];

const RETRY_ERROR_LABELS: Readonly<Record<PerformanceDependency, string>> = Object.freeze({
  [PERFORMANCE_DEPENDENCY]: "Retry performance load failed:",
  [PROJECT_OBSERVABILITY_DEPENDENCY]: "Retry observability load failed:",
});

assertInvariant(
  DEFAULT_RETRY_ERROR_MESSAGE.trim().length > 0,
  "DEFAULT_RETRY_ERROR_MESSAGE must be non-empty",
);

function isPerformanceDependency(value: string): value is PerformanceDependency {
  return Object.hasOwn(RETRY_ERROR_LABELS, value);
}

export function performanceRouteId(dependency: PerformanceDependency): PerformanceRouteId {
  assertInvariant(
    isPerformanceDependency(dependency),
    `unknown performance dependency: ${String(dependency)}`,
  );
  const routeId = PERFORMANCE_ROUTE_IDS[dependency];
  assertInvariant(routeId.startsWith("/"), "performance route id must start with '/'");
  return routeId;
}

export type ReadonlyUrl = Readonly<Omit<URL, "searchParams">>;

export type SelectedCheckQuerySyncResult = "unchanged" | "synced" | "url_sync_failed";

export type SyncSelectedCheckQueryOptions<TState> = {
  readonly checkName: string;
  readonly checkDurationSeries: readonly Pick<CheckDurationView, "checkName">[];
  readonly selectedCheckName: string | null;
  readonly currentUrl: ReadonlyUrl;
  readonly pageState: TState;
  readonly onSelect: (checkName: string) => void;
  readonly replaceState: (url: URL, state: TState) => void;
};

export function syncSelectedCheckQuery<TState>(
  options: SyncSelectedCheckQueryOptions<TState>,
): SelectedCheckQuerySyncResult {
  assertInvariant(
    Array.isArray(options.checkDurationSeries),
    "checkDurationSeries must be an array",
  );
  assertInvariant(
    typeof options.currentUrl === "object" &&
      options.currentUrl !== null &&
      typeof options.currentUrl.href === "string" &&
      options.currentUrl.href.length > 0,
    "currentUrl must be a URL",
  );
  if (options.selectedCheckName === options.checkName) return "unchanged";
  if (!options.checkDurationSeries.some((item) => item.checkName === options.checkName)) {
    return "unchanged";
  }
  const nextUrl = new URL(options.currentUrl.href);
  nextUrl.searchParams.set("check", options.checkName);
  assertInvariant(
    nextUrl.searchParams.get("check") === options.checkName,
    "synced URL check query parameter must match selected check",
  );
  options.onSelect(options.checkName);
  try {
    options.replaceState(nextUrl, options.pageState);
    return "synced";
  } catch (caught) {
    console.error("Failed to sync selected check to URL:", caught);
    return "url_sync_failed";
  }
}

export type RetryInvalidationResult = "skipped" | "succeeded" | "failed";

export type RunRetryInvalidationOptions = {
  readonly isPending: boolean;
  readonly dependency: PerformanceDependency;
  readonly invalidate: (dependency: PerformanceDependency) => Promise<void>;
  readonly setRetrying: (retrying: boolean) => void;
  readonly clearFailure: () => void;
  readonly onFailure: (message: string) => void;
};

function formatRetryErrorMessage(caught: unknown): string {
  const trimmed = caught instanceof Error ? caught.message.trim() : "";
  const message = trimmed.length > 0 ? trimmed : DEFAULT_RETRY_ERROR_MESSAGE;
  assertInvariant(message.length > 0, "retry error message must be non-empty");
  return message;
}

export async function runRetryInvalidation(
  options: RunRetryInvalidationOptions,
): Promise<RetryInvalidationResult> {
  assertInvariant(typeof options.isPending === "boolean", "isPending must be a boolean");
  assertInvariant(
    isPerformanceDependency(options.dependency),
    `unknown performance dependency: ${String(options.dependency)}`,
  );
  if (options.isPending) return "skipped";
  const errorLabel = RETRY_ERROR_LABELS[options.dependency];
  assertInvariant(errorLabel.trim().length > 0, "retry error label must be non-empty");
  options.setRetrying(true);
  try {
    options.clearFailure();
    try {
      await options.invalidate(options.dependency);
      return "succeeded";
    } catch (caught) {
      console.error(errorLabel, caught);
      options.onFailure(formatRetryErrorMessage(caught));
      return "failed";
    }
  } finally {
    options.setRetrying(false);
  }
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

export function isCountMetric(metric: InsightMetricName): boolean {
  return metric === "mutation_cluster_survivors";
}

export function formatSurvivorCount(value: number | null): string {
  if (value === null || !Number.isFinite(value) || value < 0) {
    return "—";
  }
  const rounded = Math.round(value);
  return rounded === 1 ? "1 survivor" : `${rounded} survivors`;
}

export function formatMetricValue(metric: InsightMetricName, value: number | null): string {
  if (value === null) {
    return "—";
  }
  if (isRatioMetric(metric)) {
    return formatPercent(value);
  }
  if (isCountMetric(metric)) {
    return formatSurvivorCount(value);
  }
  return formatSeconds(value);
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
    if (isCountMetric(metric)) {
      return `+${Math.round(result)}`;
    }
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
    case "mutation_cluster_survivors":
      return "Mutation cluster survivors";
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

export function insightStateTone(state: InsightStateName): StatusTone {
  switch (state) {
    case "improved":
      return "ok";
    case "worse":
      return "error";
    case "tracking":
      return "info";
    case "no_change":
      return "neutral";
    case "open":
      return "warning";
  }
}

const ANNOTATION_ENCODINGS: Readonly<Record<InsightStateName, AnnotationEncoding>> = Object.freeze({
  improved: Object.freeze({
    stroke: "var(--color-status-ok-text)",
    dashArray: "6 2",
    prefix: "IMP",
    label: insightStateLabel("improved"),
  }),
  worse: Object.freeze({
    stroke: "var(--color-status-error-text)",
    dashArray: "2 2",
    prefix: "WRS",
    label: insightStateLabel("worse"),
  }),
  tracking: Object.freeze({
    stroke: "var(--color-status-info-text)",
    dashArray: "6 2 2 2",
    prefix: "TRK",
    label: insightStateLabel("tracking"),
  }),
  no_change: Object.freeze({
    stroke: "var(--color-status-neutral-text)",
    dashArray: "4 4",
    prefix: "EQ",
    label: insightStateLabel("no_change"),
  }),
  open: Object.freeze({
    stroke: "var(--color-status-warning-text)",
    dashArray: "1 3",
    prefix: "OPN",
    label: insightStateLabel("open"),
  }),
});

export function annotationEncoding(state: InsightStateName): AnnotationEncoding {
  switch (state) {
    case "improved":
      return ANNOTATION_ENCODINGS.improved;
    case "worse":
      return ANNOTATION_ENCODINGS.worse;
    case "tracking":
      return ANNOTATION_ENCODINGS.tracking;
    case "no_change":
      return ANNOTATION_ENCODINGS.no_change;
    case "open":
      return ANNOTATION_ENCODINGS.open;
    default: {
      const unexpected: never = state;
      throw new Error(`unexpected insight state: ${String(unexpected)}`);
    }
  }
}

export function annotationStroke(state: InsightStateName): string {
  return annotationEncoding(state).stroke;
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
    const anchor = {
      insightId: insight.id,
      title: insight.title,
      date: anchorDate,
      xRatio,
      label,
      before,
    };
    if (insight.state === "open" || insight.state === "tracking") {
      out.push({ ...anchor, state: insight.state, evaluation: null });
    } else {
      const result = insight.evaluation.resultValue;
      out.push({
        ...anchor,
        state: insight.state,
        evaluation: {
          after: formatMetricValue(insight.metric, result),
          delta: formatDeltaPercent(insight.baselineValue, result, insight.metric),
        },
      });
    }
  }
  return out;
}

const ANNOTATION_SLOT_WIDTH_PX = 80;

export function layoutAnnotations(
  annotations: ChartAnnotation[],
  railWidth: number,
): { items: AnnotationLayoutItem[]; rowCount: number; widthRatio: number } {
  const widthRatio = railWidth > 0 ? Math.min(1, ANNOTATION_SLOT_WIDTH_PX / railWidth) : 0.25;
  const sorted = [...annotations].sort(
    (a, b) => a.xRatio - b.xRatio || a.insightId.localeCompare(b.insightId),
  );
  const lastInRow: AnnotationLayoutItem[] = [];
  const items: AnnotationLayoutItem[] = [];
  for (const ann of sorted) {
    const leftRatio = Math.max(0, Math.min(1 - widthRatio, ann.xRatio - widthRatio / 2));
    let row = lastInRow.findIndex((item) => item.leftRatio + widthRatio <= leftRatio);
    if (row === -1) row = lastInRow.length;
    if (row < 2) {
      const item: AnnotationLayoutItem = { leftRatio, row, annotations: [ann] };
      items.push(item);
      lastInRow[row] = item;
    } else {
      const [first, second] = lastInRow;
      const firstGap = ann.xRatio - first.annotations[0].xRatio;
      const secondGap = ann.xRatio - second.annotations[0].xRatio;
      const closest = firstGap < secondGap ? first : second;
      closest.annotations.push(ann);
    }
  }
  return { items, rowCount: lastInRow.length, widthRatio };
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
