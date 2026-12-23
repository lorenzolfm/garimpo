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
}

export interface AnalystEvidenceView {
  query: string;
  measure: string;
  series: string | null;
  citedValue: number;
  observedValue: number;
  windowStart: string | null;
  windowEnd: string | null;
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
}

export interface AnalysisInsightDraft {
  readonly metric: "failure_rate";
  readonly scope: "project";
  readonly title: string;
  readonly action: string;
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

const UTF8_ENCODER = new TextEncoder();
const INSIGHT_TITLE_MAX_BYTES = 200;
const INSIGHT_ACTION_MAX_BYTES = 1024;
const ELLIPSIS = "…";
const ELLIPSIS_BYTES = UTF8_ENCODER.encode(ELLIPSIS).length;
const TITLE_DISALLOWED_CONTROL = /[\u0000-\u001f\u007f]/;
const ACTION_DISALLOWED_CONTROL = /[\u0000-\u0008\u000b-\u001f\u007f]/;

function utf8ByteLength(text: string): number {
  return UTF8_ENCODER.encode(text).length;
}

function sanitizeSingleLine(raw: string): string {
  return raw.replace(/[\u0000-\u001f\u007f]+/g, " ").trim();
}

function sanitizeActionText(raw: string): string {
  return raw
    .replace(/\r\n?/g, "\n")
    .replace(/[\u0000-\u0008\u000b-\u001f\u007f]/g, "")
    .trim();
}

function truncateUtf8(text: string, maxBytes: number): string {
  if (!Number.isInteger(maxBytes) || maxBytes < ELLIPSIS_BYTES) {
    throw new Error(`Invariant violation: invalid maxBytes ${String(maxBytes)}`);
  }
  if (utf8ByteLength(text) <= maxBytes) {
    return text;
  }
  const budget = maxBytes - ELLIPSIS_BYTES;
  let used = 0;
  let out = "";
  for (const ch of text) {
    const size = utf8ByteLength(ch);
    if (used + size > budget) {
      break;
    }
    out += ch;
    used += size;
  }
  const result = `${out.trimEnd()}${ELLIPSIS}`;
  if (utf8ByteLength(result) > maxBytes) {
    throw new Error("Invariant violation: truncated UTF-8 text exceeded maxBytes");
  }
  return result;
}

export function buildAnalysisInsightDraft(
  insight: Pick<AnalystInsightView, "title" | "action">,
): AnalysisInsightDraft {
  const title = truncateUtf8(sanitizeSingleLine(insight.title), INSIGHT_TITLE_MAX_BYTES);
  const action = truncateUtf8(sanitizeActionText(insight.action), INSIGHT_ACTION_MAX_BYTES);
  if (utf8ByteLength(title) > INSIGHT_TITLE_MAX_BYTES) {
    throw new Error("Invariant violation: analysis insight draft title exceeded max bytes");
  }
  if (TITLE_DISALLOWED_CONTROL.test(title)) {
    throw new Error("Invariant violation: analysis insight draft title contained control chars");
  }
  if (utf8ByteLength(action) > INSIGHT_ACTION_MAX_BYTES) {
    throw new Error("Invariant violation: analysis insight draft action exceeded max bytes");
  }
  if (ACTION_DISALLOWED_CONTROL.test(action)) {
    throw new Error("Invariant violation: analysis insight draft action contained control chars");
  }
  return {
    metric: "failure_rate",
    scope: "project",
    title,
    action,
  };
}
