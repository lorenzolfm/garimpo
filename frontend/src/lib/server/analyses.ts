import {
  ANALYSES_SHOWN,
  type AnalysisBudgetsView,
  type AnalysisFailureName,
  type AnalysisKindName,
  type AnalysisRejectionName,
  type AnalysisStateName,
  type AnalysisTriggerName,
  type AnalysisView,
  type AnalystEvidenceView,
  type AnalystInsightStateName,
  type AnalystInsightView,
  type InsightDetailView,
  type InsightDismissalName,
  type InsightMeasurementView,
  type ProjectAnalysesView,
  type ProposedProbeStateName,
  type ProposedProbeView,
  type TriedProbeView,
} from "$lib/analyses";
import type { ChartPointView, SuggestionLevelName, SuggestionOptionView } from "$lib/loops";
import {
  isValidUuid,
  type ProbeThresholdView,
  type ProjectProbeSeverityName,
} from "$lib/observability";
import {
  AnalysisFailure,
  AnalysisItem,
  AnalysisKind,
  AnalysisRejectionReason,
  AnalysisSpentBudget,
  AnalysisState,
  AnalysisTrigger,
  AnalystInsightState,
  BetterDirection,
  InsightDismissal,
  ProposedProbeState,
  SuggestionLevel,
  type Analysis,
  type AnalysisBudgets,
  type AnalystEvidence,
  type AnalystInsight,
  type ChartPoint,
  type InsightMeasurement,
  type ProposedProbe,
  type SuggestionOption,
} from "$lib/proto/garimpo/v1/analyses";
import {
  InvalidResponseError,
  authMetadata,
  invariant,
  projectAnalyses,
  unary,
} from "$lib/server/grpc";
import {
  probeKindFromProto,
  severityFromProto,
  severityToProto,
  thresholdFromProto,
  thresholdToProto,
} from "$lib/server/observability";
import { iso } from "$lib/server/proto";

const REVIEW_TIMEOUT_MS = 60_000;

const KINDS: Partial<Record<AnalysisKind, AnalysisKindName>> = {
  [AnalysisKind.OBSERVE]: "observe",
  [AnalysisKind.INVESTIGATE]: "investigate",
};

export const TRIGGERS: Partial<Record<AnalysisTrigger, AnalysisTriggerName>> = {
  [AnalysisTrigger.MANUAL]: "manual",
  [AnalysisTrigger.FINDING]: "finding",
  [AnalysisTrigger.DAILY]: "daily",
  [AnalysisTrigger.CADENCE]: "cadence",
};

export const STATES: Partial<Record<AnalysisState, AnalysisStateName>> = {
  [AnalysisState.QUEUED]: "queued",
  [AnalysisState.LEASED]: "leased",
  [AnalysisState.VERIFYING]: "verifying",
  [AnalysisState.COMPLETED]: "completed",
  [AnalysisState.FAILED]: "failed",
  [AnalysisState.CANCELLED]: "cancelled",
};

export const FAILURES: Partial<Record<AnalysisFailure, AnalysisFailureName>> = {
  [AnalysisFailure.INVALID_RESULT]: "invalid_result",
  [AnalysisFailure.HARNESS_ERROR]: "harness_error",
  [AnalysisFailure.TIMEOUT]: "timeout",
  [AnalysisFailure.LEASE_EXPIRED]: "lease_expired",
  [AnalysisFailure.VERIFICATION_UNAVAILABLE]: "verification_unavailable",
  [AnalysisFailure.PAGE_UNREADABLE]: "page_unreadable",
};

export const REJECTIONS: Partial<Record<AnalysisRejectionReason, AnalysisRejectionName>> = {
  [AnalysisRejectionReason.INVALID]: "invalid",
  [AnalysisRejectionReason.CITES_NOTHING]: "cites_nothing",
  [AnalysisRejectionReason.UNKNOWN_RESULT]: "unknown_result",
  [AnalysisRejectionReason.VALUE_NOT_REPRODUCED]: "value_not_reproduced",
  [AnalysisRejectionReason.DUPLICATE]: "duplicate",
  [AnalysisRejectionReason.OUT_OF_SCOPE]: "out_of_scope",
  [AnalysisRejectionReason.NO_DATA]: "no_data",
  [AnalysisRejectionReason.ALWAYS_FIRING]: "always_firing",
  [AnalysisRejectionReason.TOO_MANY]: "too_many",
  [AnalysisRejectionReason.LACKS_TEMPLATE_EVIDENCE]: "lacks_template_evidence",
};

const ITEMS: Partial<Record<AnalysisItem, "probe" | "insight">> = {
  [AnalysisItem.PROBE]: "probe",
  [AnalysisItem.INSIGHT]: "insight",
};

export const LEVELS: Partial<Record<SuggestionLevel, SuggestionLevelName>> = {
  [SuggestionLevel.LOW]: "low",
  [SuggestionLevel.MEDIUM]: "medium",
  [SuggestionLevel.HIGH]: "high",
};

const PROPOSAL_STATES: Partial<Record<ProposedProbeState, ProposedProbeStateName>> = {
  [ProposedProbeState.OPEN]: "open",
  [ProposedProbeState.ACCEPTED]: "accepted",
  [ProposedProbeState.REJECTED]: "rejected",
};

const INSIGHT_STATES: Partial<Record<AnalystInsightState, AnalystInsightStateName>> = {
  [AnalystInsightState.OPEN]: "open",
  [AnalystInsightState.DISMISSED]: "dismissed",
  [AnalystInsightState.FILED]: "filed",
  [AnalystInsightState.MEASURING]: "measuring",
  [AnalystInsightState.CLOSED]: "closed",
  [AnalystInsightState.IMPROVED]: "improved",
  [AnalystInsightState.NO_CHANGE]: "no_change",
  [AnalystInsightState.WORSE]: "worse",
  [AnalystInsightState.UNCLEAR]: "unclear",
};

const DISMISSALS: Partial<Record<InsightDismissal, InsightDismissalName>> = {
  [InsightDismissal.WRONG]: "wrong",
  [InsightDismissal.KNOWN]: "known",
  [InsightDismissal.NOT_WORTH_IT]: "not_worth_it",
};

const DISMISSALS_TO_PROTO: Record<InsightDismissalName, InsightDismissal> = {
  wrong: InsightDismissal.WRONG,
  known: InsightDismissal.KNOWN,
  not_worth_it: InsightDismissal.NOT_WORTH_IT,
};

const DIRECTIONS: Partial<Record<BetterDirection, InsightMeasurementView["better"]>> = {
  [BetterDirection.LOWER]: "lower",
  [BetterDirection.HIGHER]: "higher",
};

export function named<Value extends number, Name>(
  names: Partial<Record<Value, Name>>,
  value: Value,
  field: string,
): Name {
  const name = names[value];
  if (name === undefined) {
    throw new InvalidResponseError(`Unexpected ${field} enum value: ${String(value)}`);
  }
  return name;
}

export { iso };

export function webUrl(raw: string | undefined): string | null {
  if (raw === undefined) {
    return null;
  }
  if (!/^https?:\/\//.test(raw)) {
    throw new InvalidResponseError("An address in the response isn't http(s)");
  }
  return raw;
}

export function pointViews(points: readonly ChartPoint[]): ChartPointView[] {
  return points.map((point) => ({
    at: new Date(Number(point.unixSeconds) * 1_000).toISOString(),
    value: point.value,
  }));
}

export function optionViews(options: readonly SuggestionOption[]): SuggestionOptionView[] {
  return options.map((option) => ({
    title: option.title,
    summary: option.summary,
    impact: option.impact,
    scope: option.scope,
    risk: option.risk,
    riskLevel: named(LEVELS, option.riskLevel, "SuggestionLevel"),
    issueTitle: option.issueTitle,
    issueBody: option.issueBody,
  }));
}

function proposalView(raw: ProposedProbe): ProposedProbeView {
  return {
    publicId: raw.publicId,
    name: raw.name,
    kind: probeKindFromProto(raw.kind),
    query: raw.query,
    threshold: thresholdFromProto(raw.threshold),
    windowSeconds: raw.windowSeconds,
    severity: severityFromProto(raw.severity),
    rationale: raw.rationale,
    pointsEvaluated: raw.pointsEvaluated,
    pointsFired: raw.pointsFired,
    points: pointViews(raw.points),
    feedName: raw.feedName ?? null,
    exploreUrl: webUrl(raw.exploreUrl),
    createdAt: iso(raw.createdAt),
    state: named(PROPOSAL_STATES, raw.state, "ProposedProbeState"),
    rejectReason: raw.rejectReason ?? null,
  };
}

function evidenceView(cited: AnalystEvidence): AnalystEvidenceView {
  return {
    kind: probeKindFromProto(cited.kind),
    query: cited.query,
    measure: cited.measure,
    series: cited.series ?? null,
    citedValue: cited.citedValue,
    observedValue: cited.observedValue,
    windowStart: iso(cited.windowStart),
    windowEnd: iso(cited.windowEnd),
    points: pointViews(cited.points),
    exploreUrl: webUrl(cited.exploreUrl),
  };
}

function insightView(raw: AnalystInsight): AnalystInsightView {
  return {
    publicId: raw.publicId,
    severity: severityFromProto(raw.severity),
    title: raw.title,
    summary: raw.summary,
    action: raw.action,
    evidence: raw.evidence.map(evidenceView),
    databaseEvidence: raw.databaseEvidence.map((cited) => ({
      savedQuery: cited.savedQuery ?? null,
      query: cited.query,
      askedAt: iso(cited.askedAt),
      column: cited.column ?? null,
      citedValue: cited.citedValue,
      observedValue: cited.observedValue,
    })),
    importance: raw.importance ?? null,
    confidence:
      raw.confidence === SuggestionLevel.UNSPECIFIED
        ? null
        : named(LEVELS, raw.confidence, "SuggestionLevel"),
    state: named(INSIGHT_STATES, raw.state, "AnalystInsightState"),
    dismissal:
      raw.dismissal === InsightDismissal.UNSPECIFIED
        ? null
        : named(DISMISSALS, raw.dismissal, "InsightDismissal"),
    dismissNote: raw.dismissNote ?? null,
    dismissedAt: iso(raw.dismissedAt),
    issueNumber: raw.issueNumber ?? null,
    issueUrl: webUrl(raw.issueUrl),
    filedAt: iso(raw.filedAt),
    issueClosedAt: iso(raw.issueClosedAt),
    measureAfter: iso(raw.measureAfter),
    harness: raw.harness ?? null,
    model: raw.model ?? null,
    createdAt: iso(raw.createdAt),
    similarDismissed: raw.similarDismissed,
  };
}

function measurementView(
  raw: InsightMeasurement,
  evidence: readonly AnalystEvidenceView[],
): InsightMeasurementView {
  const tracked = evidence[raw.evidence];
  if (tracked === undefined) {
    throw new InvalidResponseError("The tracked number isn't one that the insight cites");
  }
  return {
    evidence: tracked,
    better: named(DIRECTIONS, raw.better, "BetterDirection"),
    value: raw.value ?? null,
    windowStart: iso(raw.windowStart),
    windowEnd: iso(raw.windowEnd),
    measuredAt: iso(raw.measuredAt),
    points: pointViews(raw.points),
  };
}

export function analysisView(raw: Analysis): AnalysisView {
  return {
    publicId: raw.publicId,
    kind: named(KINDS, raw.kind, "AnalysisKind"),
    trigger: named(TRIGGERS, raw.trigger, "AnalysisTrigger"),
    state: named(STATES, raw.state, "AnalysisState"),
    findingFingerprint: raw.findingFingerprint ?? null,
    attempts: raw.attempts,
    attemptsMax: raw.attemptsMax,
    harness: raw.harness ?? null,
    model: raw.model ?? null,
    inputTokens: Number(raw.inputTokens),
    outputTokens: Number(raw.outputTokens),
    lastFailure:
      raw.lastFailure === AnalysisFailure.UNSPECIFIED
        ? null
        : named(FAILURES, raw.lastFailure, "AnalysisFailure"),
    summary: raw.summary ?? null,
    requestedAt: iso(raw.requestedAt),
    finishedAt: iso(raw.finishedAt),
    proposedProbes: raw.proposedProbes.map(proposalView),
    insights: raw.insights.map(insightView),
    rejections: raw.rejections.map((rejection) => ({
      item: named(ITEMS, rejection.item, "AnalysisItem"),
      title: rejection.title,
      reason: named(REJECTIONS, rejection.reason, "AnalysisRejectionReason"),
    })),
  };
}

function spentView(spent: AnalysisSpentBudget): AnalysisBudgetsView["spent"] {
  switch (spent) {
    case AnalysisSpentBudget.UNSPECIFIED:
      return null;
    case AnalysisSpentBudget.DAY:
      return "day";
    case AnalysisSpentBudget.PROJECT:
      return "project";
    default:
      throw new InvalidResponseError(`Unexpected AnalysisSpentBudget value: ${String(spent)}`);
  }
}

function budgetsView(raw: AnalysisBudgets | undefined): AnalysisBudgetsView {
  if (!raw) {
    throw new InvalidResponseError("List returned no analysis budgets");
  }
  return {
    usedToday: raw.usedToday,
    perDayMax: raw.perDayMax,
    usedTodayByProject: raw.usedTodayByProject,
    perProjectPerDayMax: raw.perProjectPerDayMax,
    resetsAt: iso(raw.resetsAt),
    spent: spentView(raw.spent),
  };
}

export async function listProjectAnalyses(
  token: string,
  projectPublicId: string,
): Promise<ProjectAnalysesView> {
  invariant(isValidUuid(projectPublicId), "listProjectAnalyses requires a project UUID");
  const client = projectAnalyses();
  const response = await unary(
    client,
    client.list,
    { projectPublicId, limit: ANALYSES_SHOWN },
    { metadata: authMetadata(token) },
  );
  return {
    enabled: response.enabled,
    budgets: budgetsView(response.budgets),
    analyses: response.analyses.map(analysisView),
    openProbes: response.openProbes.map(proposalView),
    insights: response.insights.map(insightView),
    runnerLastSeenAt: iso(response.runnerLastSeenAt),
    runnerOnline: response.runnerOnline,
  };
}

export async function setAnalysisEnabled(
  token: string,
  projectPublicId: string,
  enabled: boolean,
): Promise<{ enabled: boolean; cancelled: number }> {
  invariant(isValidUuid(projectPublicId), "setAnalysisEnabled requires a project UUID");
  const client = projectAnalyses();
  const response = await unary(
    client,
    client.setAnalysisEnabled,
    { projectPublicId, enabled },
    { metadata: authMetadata(token) },
  );
  return { enabled: response.enabled, cancelled: response.cancelled };
}

export async function requestAnalysis(
  token: string,
  projectPublicId: string,
  kind: AnalysisKindName,
): Promise<{ alreadyOpen: boolean }> {
  invariant(isValidUuid(projectPublicId), "requestAnalysis requires a project UUID");
  const client = projectAnalyses();
  const response = await unary(
    client,
    client.requestAnalysis,
    {
      projectPublicId,
      kind: kind === "observe" ? AnalysisKind.OBSERVE : AnalysisKind.INVESTIGATE,
    },
    { metadata: authMetadata(token) },
  );
  return { alreadyOpen: response.alreadyOpen };
}

export interface EditedProbe {
  query: string;
  threshold: ProbeThresholdView | null;
  windowSeconds: number;
}

export async function tryProbe(
  token: string,
  proposalPublicId: string,
  edited: EditedProbe,
): Promise<TriedProbeView> {
  invariant(isValidUuid(proposalPublicId), "tryProbe requires a proposal UUID");
  const client = projectAnalyses();
  const response = await unary(
    client,
    client.tryProbe,
    { proposalPublicId, ...edited, threshold: thresholdToProto(edited.threshold) },
    { metadata: authMetadata(token), timeoutMs: REVIEW_TIMEOUT_MS },
  );
  return {
    ...edited,
    pointsEvaluated: response.pointsEvaluated,
    pointsFired: response.pointsFired,
    points: pointViews(response.points),
  };
}

export async function acceptProbe(
  token: string,
  proposalPublicId: string,
  edited: EditedProbe & { name: string; severity: ProjectProbeSeverityName },
): Promise<{ name: string }> {
  invariant(isValidUuid(proposalPublicId), "acceptProbe requires a proposal UUID");
  const client = projectAnalyses();
  const response = await unary(
    client,
    client.acceptProbe,
    {
      proposalPublicId,
      ...edited,
      threshold: thresholdToProto(edited.threshold),
      severity: severityToProto(edited.severity),
    },
    { metadata: authMetadata(token) },
  );
  return { name: response.probeName };
}

export async function rejectProbe(
  token: string,
  proposalPublicId: string,
  reason: string,
): Promise<void> {
  invariant(isValidUuid(proposalPublicId), "rejectProbe requires a proposal UUID");
  const client = projectAnalyses();
  await unary(
    client,
    client.rejectProbe,
    { proposalPublicId, reason },
    { metadata: authMetadata(token) },
  );
}

export async function getAnalystInsight(
  token: string,
  insightPublicId: string,
): Promise<InsightDetailView> {
  invariant(isValidUuid(insightPublicId), "getAnalystInsight requires an insight UUID");
  const client = projectAnalyses();
  const response = await unary(
    client,
    client.getAnalystInsight,
    { insightPublicId },
    { metadata: authMetadata(token) },
  );
  if (!response.insight) {
    throw new InvalidResponseError("GetAnalystInsight returned no insight");
  }
  const insight = insightView(response.insight);
  const { recommendedOption, chosenOption, issueTitle, issueBody } = response;
  for (const option of [recommendedOption, chosenOption]) {
    if (option !== undefined && option >= response.options.length) {
      throw new InvalidResponseError("An option of the insight doesn't exist");
    }
  }
  const issue =
    issueTitle === undefined || issueBody === undefined
      ? null
      : { title: issueTitle, body: issueBody };
  if ((issue === null) === (response.options.length === 0)) {
    throw new InvalidResponseError("An insight has the text of an issue for each option, or one");
  }
  return {
    insight,
    projectSlug: response.projectSlug,
    options: optionViews(response.options),
    recommended: recommendedOption ?? null,
    chosen: chosenOption ?? null,
    issue,
    issueFooter: response.issueFooter,
    repository: response.repository,
    isPublic: response.isPublic,
    canFile: response.canFile,
    beingFiled: response.beingFiled,
    filingWasInterrupted: response.filingWasInterrupted,
    measurement: response.measurement
      ? measurementView(response.measurement, insight.evidence)
      : null,
  };
}

export async function fileAnalystInsight(
  token: string,
  insightPublicId: string,
  issue: { option: number | null; title: string; body: string },
): Promise<{ issueNumber: number }> {
  invariant(isValidUuid(insightPublicId), "fileAnalystInsight requires an insight UUID");
  const client = projectAnalyses();
  const response = await unary(
    client,
    client.fileAnalystInsight,
    {
      insightPublicId,
      option: issue.option ?? undefined,
      issueTitle: issue.title,
      issueBody: issue.body,
    },
    { metadata: authMetadata(token), timeoutMs: REVIEW_TIMEOUT_MS },
  );
  return { issueNumber: response.issueNumber };
}

export async function dismissAnalystInsight(
  token: string,
  insightPublicId: string,
  dismissal: InsightDismissalName,
  note: string,
): Promise<void> {
  invariant(isValidUuid(insightPublicId), "dismissAnalystInsight requires an insight UUID");
  const client = projectAnalyses();
  await unary(
    client,
    client.dismissAnalystInsight,
    {
      insightPublicId,
      dismissal: DISMISSALS_TO_PROTO[dismissal],
      note: note.trim() === "" ? undefined : note.trim(),
    },
    { metadata: authMetadata(token) },
  );
}
