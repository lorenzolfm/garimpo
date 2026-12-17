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
};

export type StitchInsightLifecycleView =
  InsightLifecycleView | { state: "dismissed"; githubIssueNumber: number | null };

export type StitchInsightView = {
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
} & StitchInsightLifecycleView;

export type StitchStage =
  "open" | "issue_filed" | "tracking" | "improved" | "no_change" | "worse" | "dismissed";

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
  insights: readonly StitchInsightView[],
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
  insights: readonly StitchInsightView[],
  filter: SignalFilterId,
): StitchInsightView[] {
  return insights
    .filter((insight) => matchesSignalFilter(insight.signalKind, filter))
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

export function stitchStage(insight: StitchInsightView): StitchStage {
  if (insight.state === "open") {
    return insight.githubIssueNumber !== null ? "issue_filed" : "open";
  }
  return insight.state;
}

export function stitchStageLabel(stage: StitchStage): string {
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

export function stitchStageTone(stage: StitchStage): StatusTone {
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

export function formatConfidence(confidence: number): string {
  if (!Number.isFinite(confidence)) return "—";
  const pct = Math.round(Math.max(0, Math.min(1, confidence)) * 100);
  return `${pct}% confidence`;
}

export function formatReflectSummary(insight: StitchInsightView): string | null {
  const before = formatMetricValue(insight.metric, insight.baselineValue);
  if (insight.state === "improved" || insight.state === "no_change" || insight.state === "worse") {
    const after = formatMetricValue(insight.metric, insight.evaluation.resultValue);
    const delta = formatDeltaPercent(
      insight.baselineValue,
      insight.evaluation.resultValue,
      insight.metric,
    );
    return `${stitchStageLabel(insight.state)}: ${before} → ${after} (${delta})`;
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
