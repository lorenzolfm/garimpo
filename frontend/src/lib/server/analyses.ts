import {
  ANALYSES_SHOWN,
  type AnalysisBudgetsView,
  type AnalysisFailureName,
  type AnalysisKindName,
  type AnalysisRejectionName,
  type AnalysisStateName,
  type AnalysisTriggerName,
  type AnalysisView,
  type AnalystInsightView,
  type ProjectAnalysesView,
  type ProposedProbeView,
} from "$lib/analyses";
import { isValidUuid } from "$lib/observability";
import {
  AnalysisFailure,
  AnalysisItem,
  AnalysisKind,
  AnalysisRejectionReason,
  AnalysisSpentBudget,
  AnalysisState,
  AnalysisTrigger,
  type Analysis,
  type AnalysisBudgets,
  type AnalystInsight,
  type ProposedProbe,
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
  thresholdFromProto,
} from "$lib/server/observability";
import { iso } from "$lib/server/proto";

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
  };
}

function insightView(raw: AnalystInsight): AnalystInsightView {
  return {
    publicId: raw.publicId,
    severity: severityFromProto(raw.severity),
    title: raw.title,
    summary: raw.summary,
    action: raw.action,
    evidence: raw.evidence.map((cited) => ({
      query: cited.query,
      measure: cited.measure,
      series: cited.series ?? null,
      citedValue: cited.citedValue,
      observedValue: cited.observedValue,
      windowStart: iso(cited.windowStart),
      windowEnd: iso(cited.windowEnd),
    })),
    databaseEvidence: raw.databaseEvidence.map((cited) => ({
      savedQuery: cited.savedQuery ?? null,
      query: cited.query,
      askedAt: iso(cited.askedAt),
      column: cited.column ?? null,
      citedValue: cited.citedValue,
      observedValue: cited.observedValue,
    })),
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
