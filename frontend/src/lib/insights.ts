import {
  formatDeltaPercent,
  formatMetricValue,
  type InsightLifecycleView,
  type InsightMetricName,
  type InsightScopeView,
} from "./performance.ts";
import type { StatusTone } from "./components/ui/StatusBadge.svelte";

export const SIGNAL_KINDS = Object.freeze([
  "fuzz",
  "mutation",
  "logs",
  "metrics",
  "traces",
  "ci",
] as const);

export type InsightSignalKindName = (typeof SIGNAL_KINDS)[number];

export const SIGNAL_FILTER_TABS = Object.freeze([
  { id: "all", label: "All" },
  { id: "fuzz", label: "Fuzzing" },
  { id: "mutation", label: "Mutation" },
  { id: "metrics", label: "Metrics" },
  { id: "logs", label: "Logs" },
  { id: "traces", label: "Traces" },
] as const);

export type SignalFilterId = (typeof SIGNAL_FILTER_TABS)[number]["id"];

export type OptionEffortName = "low" | "medium" | "high";

export type InsightOptionView = {
  title: string;
  tradeoffs: string;
  effort: OptionEffortName;
  recommended: boolean;
};

export type InsightEvidenceView = {
  summary: string;
  metricName: string | null;
  query: string | null;
  link: string | null;
  linkLabel: string | null;
  sampleCount: number;
  details: string[];
  affectedProjects?: string[];
};

export type InsightCardLifecycleView =
  InsightLifecycleView | { state: "dismissed"; githubIssueNumber: number | null };

export type InsightCardView = {
  id: string;
  projectId: string;
  signalKind: InsightSignalKindName;
  fingerprint: string | null;
  metric: InsightMetricName;
  scope: InsightScopeView;
  title: string;
  summary: string | null;
  action: string;
  evidence: InsightEvidenceView;
  options: InsightOptionView[];
  expectedImpact: string | null;
  confidence: number;
  rankScore: number;
  expiryReason?: string;
  previousInsightId?: string;
  recheckNote?: string;
  resolvedAt?: string;
  resolvedReason?: string;
  chosenOption: string | null;
  baselineValue: number;
  baselineWindowStart: string | null;
  baselineWindowEnd: string | null;
  baselineSampleCount: number;
  thresholdRatio: number;
  reflectWindowDays: number;
  reflectMinRuns: number;
  createdAt: string | null;
  updatedAt: string | null;
} & InsightCardLifecycleView;

export type InsightStage =
  "open" | "issue_filed" | "tracking" | "improved" | "no_change" | "worse" | "dismissed";

export const STAGE_FILTER_PILLS = Object.freeze([
  { id: "all", label: "All stages" },
  { id: "open", label: "Open" },
  { id: "issue_filed", label: "Issue filed" },
  { id: "tracking", label: "Tracking" },
  { id: "improved", label: "Improved" },
  { id: "no_change", label: "No change" },
  { id: "worse", label: "Worse" },
] as const satisfies ReadonlyArray<{
  id: "all" | Exclude<InsightStage, "dismissed">;
  label: string;
}>);

export type StageFilterId = (typeof STAGE_FILTER_PILLS)[number]["id"];

type InitialCardSelection = { kind: "none" } | { kind: "focused"; insightId: string };

export type CardSelection =
  | InitialCardSelection
  | { kind: "handoff_armed"; insightId: string }
  | { kind: "dismiss_armed"; insightId: string };

export type InsightsProjectOption = {
  id: string;
  slug: string;
  repository: string;
};

export type SweepInsightsResult = {
  projectsScanned: number;
  suggestionsGenerated: number;
  created: number;
  updated: number;
  skipped: number;
};

export function parseSignalFilter(raw: string | null): SignalFilterId {
  if (raw === null) return "all";
  const normalized = raw.trim().toLowerCase();
  if (
    normalized === "all" ||
    normalized === "fuzz" ||
    normalized === "mutation" ||
    normalized === "metrics" ||
    normalized === "logs" ||
    normalized === "traces"
  ) {
    return normalized;
  }
  return "all";
}

export function matchesSignalFilter(kind: InsightSignalKindName, filter: SignalFilterId): boolean {
  if (filter === "all") return true;
  if (filter === "metrics") return kind === "metrics" || kind === "ci";
  return kind === filter;
}

export function countBySignalTab(
  insights: readonly InsightCardView[],
): Record<SignalFilterId, number> {
  const counts: Record<SignalFilterId, number> = {
    all: insights.length,
    fuzz: 0,
    mutation: 0,
    metrics: 0,
    logs: 0,
    traces: 0,
  };
  for (const insight of insights) {
    if (insight.signalKind === "fuzz") counts.fuzz += 1;
    else if (insight.signalKind === "mutation") counts.mutation += 1;
    else if (insight.signalKind === "metrics" || insight.signalKind === "ci") counts.metrics += 1;
    else if (insight.signalKind === "logs") counts.logs += 1;
    else if (insight.signalKind === "traces") counts.traces += 1;
  }
  return counts;
}

export function parseStageFilter(raw: string | null): StageFilterId {
  if (raw === null) return "all";
  const normalized = raw.trim().toLowerCase();
  for (const pill of STAGE_FILTER_PILLS) {
    if (pill.id === normalized) return pill.id;
  }
  return "all";
}

export function canHandoffStage(stage: InsightStage): boolean {
  return stage === "open";
}

export function canDismissStage(stage: InsightStage): boolean {
  return stage === "open" || stage === "issue_filed";
}

export function initialCardSelection(
  focusId: string | null | undefined,
  insights: readonly InsightCardView[],
): InitialCardSelection {
  if (!focusId) return { kind: "none" };
  const match = insights.find((item) => item.id === focusId);
  return match ? { kind: "focused", insightId: match.id } : { kind: "none" };
}

export function reconcileCardSelection(
  selection: CardSelection,
  insights: readonly InsightCardView[],
): CardSelection {
  if (selection.kind === "none") return selection;
  const insight = insights.find((item) => item.id === selection.insightId);
  if (insight === undefined) {
    return { kind: "none" };
  }
  if (selection.kind === "handoff_armed" && !canHandoffStage(insightStage(insight))) {
    return { kind: "focused", insightId: insight.id };
  }
  if (selection.kind === "dismiss_armed" && !canDismissStage(insightStage(insight))) {
    return { kind: "focused", insightId: insight.id };
  }
  return selection;
}

export function stepCardSelection(
  selection: CardSelection,
  insights: readonly InsightCardView[],
  direction: "next" | "prev",
): CardSelection {
  if (insights.length === 0) return { kind: "none" };
  const currentIndex =
    selection.kind === "none" ? -1 : insights.findIndex((item) => item.id === selection.insightId);
  if (currentIndex === -1) {
    return { kind: "focused", insightId: insights[0].id };
  }
  const nextIndex =
    direction === "next"
      ? Math.min(currentIndex + 1, insights.length - 1)
      : Math.max(currentIndex - 1, 0);
  if (nextIndex === currentIndex) {
    return selection;
  }
  return { kind: "focused", insightId: insights[nextIndex].id };
}

export function armCardHandoff(insight: InsightCardView): CardSelection {
  if (!canHandoffStage(insightStage(insight))) {
    return { kind: "focused", insightId: insight.id };
  }
  return { kind: "handoff_armed", insightId: insight.id };
}

export function cancelCardHandoff(selection: CardSelection, insightId?: string): CardSelection {
  if (selection.kind !== "handoff_armed") return selection;
  if (insightId !== undefined && selection.insightId !== insightId) return selection;
  return { kind: "focused", insightId: selection.insightId };
}

export function armCardDismiss(insight: InsightCardView): CardSelection {
  if (!canDismissStage(insightStage(insight))) {
    return { kind: "focused", insightId: insight.id };
  }
  return { kind: "dismiss_armed", insightId: insight.id };
}

export function cancelCardDismiss(selection: CardSelection, insightId?: string): CardSelection {
  if (selection.kind !== "dismiss_armed") return selection;
  if (insightId !== undefined && selection.insightId !== insightId) return selection;
  return { kind: "focused", insightId: selection.insightId };
}

export function cancelCardConfirmation(
  selection: CardSelection,
  insightId?: string,
): CardSelection {
  if (selection.kind !== "handoff_armed" && selection.kind !== "dismiss_armed") return selection;
  if (insightId !== undefined && selection.insightId !== insightId) return selection;
  return { kind: "focused", insightId: selection.insightId };
}

export function formatSelectionAnnouncement(
  selection: CardSelection,
  insights: readonly InsightCardView[],
  projectById: ReadonlyMap<string, InsightsProjectOption>,
  selectedOptionIndex?: number | null,
): string {
  if (selection.kind === "none") return "";
  const index = insights.findIndex((item) => item.id === selection.insightId);
  if (index === -1) return "";
  const insight = insights[index];
  const position = `Insight ${index + 1} of ${insights.length}`;
  if (selection.kind === "handoff_armed") {
    const project = projectById.get(insight.projectId) ?? null;
    const optionIdx =
      selectedOptionIndex !== undefined &&
      selectedOptionIndex !== null &&
      selectedOptionIndex >= 0 &&
      selectedOptionIndex < insight.options.length
        ? selectedOptionIndex
        : defaultOptionIndex(insight.options);
    const chosenOption = insight.options[optionIdx] ?? null;
    const repoPart = project ? ` in ${project.repository}` : "";
    const optionPart = chosenOption ? ` using '${chosenOption.title}'` : "";
    return (
      `Confirm filing GitHub issue${repoPart}${optionPart} for ${insight.title}. ` +
      "Press f or confirm to file, or Escape to cancel."
    );
  }
  if (selection.kind === "dismiss_armed") {
    return (
      `Confirm dismissing ${position}: ${insight.title}. ` +
      "Press d or confirm to dismiss, or Escape to cancel."
    );
  }
  return `${position}: ${insight.title}`;
}

export function matchesStageFilter(stage: InsightStage, filter: StageFilterId): boolean {
  if (filter === "all") return true;
  return stage === filter;
}

export function countByStage(insights: readonly InsightCardView[]): Record<StageFilterId, number> {
  const counts: Record<StageFilterId, number> = {
    all: insights.length,
    open: 0,
    issue_filed: 0,
    tracking: 0,
    improved: 0,
    no_change: 0,
    worse: 0,
  };
  for (const insight of insights) {
    const stage = insightStage(insight);
    if (stage !== "dismissed") {
      counts[stage] += 1;
    }
  }
  return counts;
}

function compareInsightIdsDesc(left: string, right: string): number {
  if (/^[0-9]+$/.test(left) && /^[0-9]+$/.test(right)) {
    const leftId = BigInt(left);
    const rightId = BigInt(right);
    if (rightId > leftId) return 1;
    if (rightId < leftId) return -1;
    return 0;
  }
  return right.localeCompare(left);
}

export function filterAndRankInsights(
  insights: readonly InsightCardView[],
  filter: SignalFilterId,
  stageFilter: StageFilterId = "all",
): InsightCardView[] {
  return insights
    .filter(
      (insight) =>
        matchesSignalFilter(insight.signalKind, filter) &&
        matchesStageFilter(insightStage(insight), stageFilter),
    )
    .sort((left, right) => {
      if (right.rankScore !== left.rankScore) {
        return right.rankScore - left.rankScore;
      }
      if (right.confidence !== left.confidence) {
        return right.confidence - left.confidence;
      }
      return compareInsightIdsDesc(left.id, right.id);
    });
}

export function defaultOptionIndex(options: readonly InsightOptionView[]): number {
  const rec = options.findIndex((option) => option.recommended);
  return rec >= 0 ? rec : 0;
}

export function signalKindLabel(kind: InsightSignalKindName): string {
  switch (kind) {
    case "fuzz":
      return "Fuzzing";
    case "mutation":
      return "Mutation";
    case "logs":
      return "Logs";
    case "metrics":
      return "Metrics";
    case "traces":
      return "Traces";
    case "ci":
      return "CI";
  }
}

export function signalKindTone(kind: InsightSignalKindName): StatusTone {
  switch (kind) {
    case "fuzz":
      return "error";
    case "mutation":
      return "warning";
    case "logs":
      return "info";
    case "metrics":
      return "ok";
    case "traces":
      return "info";
    case "ci":
      return "neutral";
  }
}

export function insightStage(insight: InsightCardView): InsightStage {
  if (insight.state === "open") {
    return insight.githubIssueNumber !== null ? "issue_filed" : "open";
  }
  return insight.state;
}

export function insightStageLabel(stage: InsightStage): string {
  switch (stage) {
    case "open":
      return "Open";
    case "issue_filed":
      return "Issue filed";
    case "tracking":
      return "Tracking";
    case "improved":
      return "Improved";
    case "no_change":
      return "No change";
    case "worse":
      return "Worse";
    case "dismissed":
      return "Dismissed";
  }
}

export function insightStatus(insight: InsightCardView): { label: string; tone: StatusTone } {
  const stage = insightStage(insight);
  if (insight.resolvedReason !== undefined) {
    const outcome = stage === "issue_filed" ? "" : ` · ${insightStageLabel(stage)}`;
    return { label: `Resolved${outcome}`, tone: "ok" };
  }
  if (insight.expiryReason !== undefined) return { label: "Expired", tone: "neutral" };
  return { label: insightStageLabel(stage), tone: insightStageTone(stage) };
}

export function insightStageTone(stage: InsightStage): StatusTone {
  switch (stage) {
    case "open":
      return "warning";
    case "issue_filed":
      return "info";
    case "tracking":
      return "info";
    case "improved":
      return "ok";
    case "no_change":
      return "neutral";
    case "worse":
      return "error";
    case "dismissed":
      return "neutral";
  }
}

export function effortLabel(effort: OptionEffortName): string {
  switch (effort) {
    case "low":
      return "Low effort";
    case "medium":
      return "Medium effort";
    case "high":
      return "High effort";
  }
}

const SWEPT_METRIC =
  /^metrics:(slowest-check|shared-derivation|flaky-check|cargo-cache-miss|queue-wait):/;

const PERIOD_DAY = new Intl.DateTimeFormat("en-GB", {
  day: "numeric",
  month: "short",
  year: "numeric",
  timeZone: "UTC",
});

export function formatBaselinePeriod(insight: InsightCardView): string | null {
  const { fingerprint, baselineWindowStart, baselineWindowEnd } = insight;
  if (fingerprint !== null && !SWEPT_METRIC.test(fingerprint)) return null;
  if (baselineWindowStart === null || baselineWindowEnd === null) return null;
  const [start, end] = [baselineWindowStart, baselineWindowEnd].map((raw) => new Date(raw));
  if (Number.isNaN(start.getTime()) || Number.isNaN(end.getTime())) return null;
  return `${PERIOD_DAY.format(start)} to ${PERIOD_DAY.format(end)} UTC`;
}

export function formatConfidence(confidence: number): string {
  if (!Number.isFinite(confidence)) return "—";
  const pct = Math.round(Math.max(0, Math.min(1, confidence)) * 100);
  return `${pct}% confidence`;
}

export function formatReflectSummary(insight: InsightCardView): string | null {
  const before = formatMetricValue(insight.metric, insight.baselineValue);
  if (insight.state === "improved" || insight.state === "no_change" || insight.state === "worse") {
    const after = formatMetricValue(insight.metric, insight.evaluation.resultValue);
    const delta = formatDeltaPercent(
      insight.baselineValue,
      insight.evaluation.resultValue,
      insight.metric,
    );
    return `${insightStageLabel(insight.state)}: ${before} → ${after} (${delta})`;
  }
  if (insight.state === "tracking") {
    const windowSummary = `${insight.reflectWindowDays}d / ${insight.reflectMinRuns} runs`;
    return `Tracking baseline ${before} (${windowSummary})`;
  }
  return null;
}

export function safeEvidenceHref(link: string | null): string | null {
  if (link === null) return null;
  const trimmed = link.trim();
  if (trimmed.length === 0) return null;
  if (trimmed.startsWith("/") && !trimmed.startsWith("//")) {
    return trimmed;
  }
  if (trimmed.startsWith("https://") || trimmed.startsWith("http://")) {
    return trimmed;
  }
  return null;
}

export function isExternalHref(href: string): boolean {
  return href.startsWith("https://") || href.startsWith("http://");
}

export function recurrenceHref(previousInsightId: string, actionQuery = ""): string {
  const current = new URLSearchParams(actionQuery);
  const params = new URLSearchParams();
  const project = current.get("project")?.trim();
  if (project) params.set("project", project);
  const signal = parseSignalFilter(current.get("signal"));
  if (signal !== "all") params.set("signal", signal);
  params.set("dismissed", "1");
  params.set("focus", previousInsightId);
  return `/insights?${params.toString()}#insight-card-${previousInsightId}`;
}
