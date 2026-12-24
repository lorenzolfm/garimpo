import type { ChartPointView, SuggestionLevelName, SuggestionOptionView } from "$lib/loops";
import type {
  ProbeThresholdView,
  ProjectProbeKindName,
  ProjectProbeSeverityName,
} from "$lib/observability";

export const ANALYSES_SHOWN = 10;

export const ANALYSIS_KINDS = ["observe", "investigate"] as const;
export type AnalysisKindName = (typeof ANALYSIS_KINDS)[number];

export type AnalysisTriggerName = "manual" | "finding" | "daily" | "cadence";

export type AnalysisStateName =
  "queued" | "leased" | "verifying" | "completed" | "failed" | "cancelled";

export type AnalysisFailureName =
  | "invalid_result"
  | "harness_error"
  | "timeout"
  | "lease_expired"
  | "verification_unavailable"
  | "page_unreadable";

export type AnalysisRejectionName =
  | "invalid"
  | "cites_nothing"
  | "unknown_result"
  | "value_not_reproduced"
  | "duplicate"
  | "out_of_scope"
  | "no_data"
  | "always_firing"
  | "too_many"
  | "lacks_template_evidence";

export interface AnalysisBudgetsView {
  usedToday: number;
  perDayMax: number;
  usedTodayByProject: number;
  perProjectPerDayMax: number;
  resetsAt: string | null;
  spent: "day" | "project" | null;
}

export type ProposedProbeStateName = "open" | "accepted" | "rejected";

export type AnalystInsightStateName =
  | "open"
  | "dismissed"
  | "filed"
  | "measuring"
  | "closed"
  | "improved"
  | "no_change"
  | "worse"
  | "unclear";

export const INSIGHT_DISMISSALS = [
  { id: "wrong", label: "Wrong", description: "What it says isn't true" },
  { id: "known", label: "Known", description: "Someone knows this already" },
  { id: "not_worth_it", label: "Not worth it", description: "True, but not worth the time" },
] as const;
export type InsightDismissalName = (typeof INSIGHT_DISMISSALS)[number]["id"];

export interface ProposedProbeView {
  publicId: string;
  name: string;
  kind: ProjectProbeKindName;
  query: string;
  threshold: ProbeThresholdView | null;
  windowSeconds: number;
  severity: ProjectProbeSeverityName;
  rationale: string;
  pointsEvaluated: number;
  pointsFired: number;
  points: ChartPointView[];
  feedName: string | null;
  exploreUrl: string | null;
  createdAt: string | null;
  state: ProposedProbeStateName;
  rejectReason: string | null;
}

export interface TriedProbeView {
  query: string;
  threshold: ProbeThresholdView | null;
  windowSeconds: number;
  pointsEvaluated: number;
  pointsFired: number;
  points: ChartPointView[];
}

export interface ProbeReviewView {
  proposalPublicId: string;
  problem: string | null;
  tried: TriedProbeView | null;
}

export interface AnalystEvidenceView {
  kind: ProjectProbeKindName;
  query: string;
  measure: string;
  series: string | null;
  citedValue: number;
  observedValue: number;
  windowStart: string | null;
  windowEnd: string | null;
  points: ChartPointView[];
  exploreUrl: string | null;
}

export interface AnalystDatabaseEvidenceView {
  savedQuery: string | null;
  query: string;
  askedAt: string | null;
  column: string | null;
  citedValue: number;
  observedValue: number;
}

export interface AnalystInsightView {
  publicId: string;
  severity: ProjectProbeSeverityName;
  title: string;
  summary: string;
  action: string;
  evidence: AnalystEvidenceView[];
  databaseEvidence: AnalystDatabaseEvidenceView[];
  importance: string | null;
  confidence: SuggestionLevelName | null;
  state: AnalystInsightStateName;
  dismissal: InsightDismissalName | null;
  dismissNote: string | null;
  dismissedAt: string | null;
  issueNumber: number | null;
  issueUrl: string | null;
  filedAt: string | null;
  issueClosedAt: string | null;
  measureAfter: string | null;
  harness: string | null;
  model: string | null;
  createdAt: string | null;
  similarDismissed: number;
}

export interface InsightMeasurementView {
  evidence: AnalystEvidenceView;
  better: "lower" | "higher";
  value: number | null;
  windowStart: string | null;
  windowEnd: string | null;
  measuredAt: string | null;
  points: ChartPointView[];
}

export interface InsightDetailView {
  insight: AnalystInsightView;
  projectSlug: string;
  options: SuggestionOptionView[];
  recommended: number | null;
  chosen: number | null;
  issue: { title: string; body: string } | null;
  issueFooter: string;
  repository: string;
  isPublic: boolean;
  canFile: boolean;
  beingFiled: boolean;
  filingWasInterrupted: boolean;
  measurement: InsightMeasurementView | null;
}

export interface AnalysisView {
  publicId: string;
  kind: AnalysisKindName;
  trigger: AnalysisTriggerName;
  state: AnalysisStateName;
  findingFingerprint: string | null;
  attempts: number;
  attemptsMax: number;
  harness: string | null;
  model: string | null;
  inputTokens: number;
  outputTokens: number;
  lastFailure: AnalysisFailureName | null;
  summary: string | null;
  requestedAt: string | null;
  finishedAt: string | null;
  proposedProbes: ProposedProbeView[];
  insights: AnalystInsightView[];
  rejections: { item: "probe" | "insight"; title: string; reason: AnalysisRejectionName }[];
}

export interface ProjectAnalysesView {
  enabled: boolean;
  budgets: AnalysisBudgetsView;
  analyses: AnalysisView[];
  openProbes: ProposedProbeView[];
  insights: AnalystInsightView[];
  runnerLastSeenAt: string | null;
  runnerOnline: boolean;
}

const FAILURES: Record<AnalysisFailureName, string> = {
  invalid_result: "the answer didn't match the schema",
  harness_error: "the agent stopped with an error",
  timeout: "it ran out of time",
  lease_expired: "the runner went silent",
  verification_unavailable: "the data source didn't answer during verification",
  page_unreadable: "the browser couldn't open or draw the page",
};

const REJECTIONS: Record<AnalysisRejectionName, string> = {
  invalid: "it isn't valid",
  cites_nothing: "it cites no evidence",
  unknown_result: "it cites a result this analysis didn't read",
  value_not_reproduced: "the cited value no longer holds",
  duplicate: "it repeats one that is already there",
  out_of_scope: "its query leaves the project's scope",
  no_data: "its query returns no data",
  always_firing: "it would fire most of the time",
  too_many: "too many are waiting already",
  lacks_template_evidence: "it lacks the evidence that its loop template needs",
};

export function failureText(failure: AnalysisFailureName): string {
  return FAILURES[failure];
}

export function rejectionText(reason: AnalysisRejectionName): string {
  return REJECTIONS[reason];
}

export function analysisTitle(
  analysis: Pick<AnalysisView, "kind" | "trigger" | "findingFingerprint">,
): string {
  if (analysis.kind === "observe") {
    return "Propose probes";
  }
  if (analysis.findingFingerprint !== null) {
    return `Explain finding ${analysis.findingFingerprint}`;
  }
  return analysis.trigger === "daily" ? "Daily review" : "Review";
}

export function analysisStateBadge(state: AnalysisStateName): {
  tone: "ok" | "error" | "info" | "neutral";
  label: string;
} {
  switch (state) {
    case "queued":
      return { tone: "neutral", label: "Queued" };
    case "leased":
      return { tone: "info", label: "Running" };
    case "verifying":
      return { tone: "info", label: "Verifying" };
    case "completed":
      return { tone: "ok", label: "Completed" };
    case "failed":
      return { tone: "error", label: "Failed" };
    case "cancelled":
      return { tone: "neutral", label: "Cancelled" };
  }
}

export function budgetText(budgets: AnalysisBudgetsView): string {
  return (
    `${budgets.usedTodayByProject} of ${budgets.perProjectPerDayMax} for this project, ` +
    `${budgets.usedToday} of ${budgets.perDayMax} for all projects`
  );
}

export function spentBudgetText(budgets: AnalysisBudgetsView): string | null {
  switch (budgets.spent) {
    case null:
      return null;
    case "day":
      return (
        `All projects together used today's ${budgets.perDayMax} analyses. ` +
        "New ones wait until 00:00 UTC."
      );
    case "project":
      return (
        `This project used its ${budgets.perProjectPerDayMax} analyses of today. ` +
        "New ones wait until 00:00 UTC."
      );
  }
}

export function isOpen(state: AnalysisStateName): boolean {
  return state === "queued" || state === "leased" || state === "verifying";
}

export function parseAnalysisKind(raw: string): AnalysisKindName | null {
  return ANALYSIS_KINDS.find((kind) => kind === raw) ?? null;
}

type Tone = "ok" | "error" | "warning" | "info" | "neutral";

const INSIGHT_STATES: Record<
  AnalystInsightStateName,
  { tone: Tone; label: string; next: string; isFollowed: boolean }
> = {
  open: {
    tone: "warning",
    label: "Open",
    next: "Hand it to GitHub, or dismiss it and say why.",
    isFollowed: false,
  },
  dismissed: {
    tone: "neutral",
    label: "Dismissed",
    next: "Done. The next analysis reads why.",
    isFollowed: false,
  },
  filed: {
    tone: "info",
    label: "Issue filed",
    next: "garimpo waits until the issue closes.",
    isFollowed: true,
  },
  measuring: {
    tone: "info",
    label: "Measuring",
    next: "The issue closed. garimpo reads the tracked number again once it had time to change.",
    isFollowed: true,
  },
  closed: {
    tone: "neutral",
    label: "Closed",
    next: "The issue closed. No number of this insight can show whether it helped.",
    isFollowed: false,
  },
  improved: {
    tone: "ok",
    label: "Improved",
    next: "The tracked number got better. The next analysis reads this.",
    isFollowed: false,
  },
  no_change: {
    tone: "warning",
    label: "No change",
    next: "The tracked number is about the same. The next analysis reads this.",
    isFollowed: false,
  },
  worse: {
    tone: "error",
    label: "Worse",
    next: "The tracked number got worse. The next analysis reads this.",
    isFollowed: false,
  },
  unclear: {
    tone: "neutral",
    label: "Unclear",
    next: "garimpo couldn't tell whether it helped.",
    isFollowed: false,
  },
};

export function insightBadge(state: AnalystInsightStateName): { tone: Tone; label: string } {
  return INSIGHT_STATES[state];
}

export function insightNextStep(state: AnalystInsightStateName): string {
  return INSIGHT_STATES[state].next;
}

export function insightsByProgress(insights: readonly AnalystInsightView[]) {
  const isFollowed = ({ state }: AnalystInsightView) => INSIGHT_STATES[state].isFollowed;
  const isOpenInsight = ({ state }: AnalystInsightView) => state === "open";
  return {
    open: insights.filter(isOpenInsight),
    followed: insights.filter(isFollowed),
    done: insights.filter((insight) => !isOpenInsight(insight) && !isFollowed(insight)),
  };
}

export function insightHref(projectSlug: string, publicId: string): string {
  return `/projects/${encodeURIComponent(projectSlug)}/observability/insights/${publicId}`;
}

export function parseDismissal(raw: string): InsightDismissalName | null {
  return INSIGHT_DISMISSALS.find(({ id }) => id === raw)?.id ?? null;
}

export function authorText(author: { harness: string | null; model: string | null }): string {
  if (author.harness === null) {
    return "An agent";
  }
  return author.model === null ? author.harness : `${author.harness} with ${author.model}`;
}

function isBreached(threshold: ProbeThresholdView | null, value: number): boolean {
  if (threshold === null) {
    return value > 0;
  }
  switch (threshold.comparator) {
    case "gt":
      return value > threshold.value;
    case "gte":
      return value >= threshold.value;
    case "lt":
      return value < threshold.value;
    case "lte":
      return value <= threshold.value;
  }
}

function looksForLow(threshold: ProbeThresholdView | null): boolean {
  return threshold?.comparator === "lt" || threshold?.comparator === "lte";
}

export function firingOf(
  tried: TriedProbeView,
  edited: Pick<TriedProbeView, "query" | "threshold" | "windowSeconds">,
): { evaluated: number; fired: number } | null {
  const isSameRead =
    tried.query.trim() === edited.query.trim() &&
    tried.windowSeconds === edited.windowSeconds &&
    looksForLow(tried.threshold) === looksForLow(edited.threshold);
  if (!isSameRead) {
    return null;
  }
  const isSameThreshold =
    tried.threshold?.comparator === edited.threshold?.comparator &&
    tried.threshold?.value === edited.threshold?.value;
  if (isSameThreshold) {
    return { evaluated: tried.pointsEvaluated, fired: tried.pointsFired };
  }
  if (tried.points.length !== tried.pointsEvaluated) {
    return null;
  }
  const fired = tried.points.filter(({ value }) => isBreached(edited.threshold, value)).length;
  return { evaluated: tried.pointsEvaluated, fired };
}
