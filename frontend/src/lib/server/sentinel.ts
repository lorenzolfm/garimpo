import {
  SentinelChangeDecision,
  SentinelChangeStatus,
  SentinelDecided,
  SentinelFindingState,
  SentinelProbeKind,
  type SentinelChange,
  type SentinelOpinions,
  type SentinelRegrades,
  type SentinelScorecard,
  type SentinelSweepReport,
  type SentinelTallies,
  type SentinelTally,
} from "$lib/proto/garimpo/v1/sentinel";
import { parseId } from "$lib/server/ci";
import { gradeName } from "$lib/server/inbox";
import { timestampToIso } from "$lib/server/auth";
import {
  describeGrpcError,
  grpcStatusToHttp,
  InvalidResponseError,
  SWEEP_TIMEOUT_MS,
  sentinel,
  unary,
} from "$lib/server/grpc";

const FINDINGS_MAX = 16;

function httpUrl(raw?: string) {
  const url = raw && URL.parse(raw);
  return url && ["https:", "http:"].includes(url.protocol) && !url.username && !url.password
    ? url.href
    : null;
}

function label(name?: string) {
  return name?.toLowerCase().replaceAll("_", " ") ?? "unknown";
}

function changedIn(tally: SentinelTally | undefined) {
  return tally ? tally.opened + tally.commented + tally.reopened + tally.quieted : 0;
}

function tallyView(tally: SentinelTally | undefined) {
  return [
    { name: "New", count: tally?.opened ?? 0 },
    { name: "Still happening", count: tally?.commented ?? 0 },
    { name: "Came back", count: tally?.reopened ?? 0 },
    { name: "Stopped", count: tally?.quieted ?? 0 },
    { name: "Kept", count: tally?.kept ?? 0 },
    { name: "Held", count: tally?.held ?? 0 },
    { name: "Already waiting", count: tally?.waiting ?? 0 },
  ];
}

function sweepReportView(report: SentinelSweepReport) {
  return {
    observed: report.findingsObserved,
    failures: report.probeFailures,
    failedProbes: report.failedProbes.map(({ probe, error }) => ({ probe, error })),
    tally: tallyView(report.tally),
    stepsTotal: report.stepsTotal,
    steps: report.steps.map(({ fingerprint, title, decided, reason, issueUrl }) => ({
      fingerprint,
      title,
      decided: label(SentinelDecided[decided]),
      reason: reason ?? null,
      issueUrl: httpUrl(issueUrl),
    })),
  };
}

export type SweepReportView = ReturnType<typeof sweepReportView>;

export async function listOpenFindings() {
  const client = sentinel();
  const { findings, nextPageToken } = await unary(client, client.listFindings, {
    state: { state: { oneofKind: "open", open: {} } },
    limit: FINDINGS_MAX,
    suggestedOnly: false,
  });
  return {
    findings: findings.map((finding) => ({
      fingerprint: finding.fingerprint,
      title: finding.title,
      subject: finding.subject,
      grade: gradeName(finding.grade),
      state: label(SentinelFindingState[finding.state]),
      lastSeen: timestampToIso(finding.lastSeen),
    })),
    hasMore: Boolean(nextPageToken),
  };
}

export async function getSentinelStatus() {
  const client = sentinel();
  const { pause, budget, lastSweep } = await unary(client, client.getSentinelStatus, {});
  return {
    pause: pause ? { at: timestampToIso(pause.pausedAt), reason: pause.reason } : null,
    budget: budget
      ? {
          lastHour: budget.suggestedLastHour,
          criticalLastHour: budget.criticalLastHour,
          perHour: budget.maxPerHour,
          lastDay: budget.suggestedLastDay,
          criticalLastDay: budget.criticalLastDay,
          perDay: budget.maxPerDay,
        }
      : null,
    lastSweep: lastSweep ? sweepReportView(lastSweep) : null,
  };
}

export async function hasFilingFailed(fingerprint: string, actionId: string) {
  const client = sentinel();
  const { finding, filing } = await unary(client, client.getFilingStatus, {
    fingerprint,
    actionId: parseId(actionId) ?? undefined,
  });
  if (finding?.fingerprint !== fingerprint) {
    throw new InvalidResponseError("GetFilingStatus returned the wrong finding");
  }
  return filing.oneofKind === "failed";
}

function talliesView(tallies?: SentinelTallies) {
  if (!tallies) throw new InvalidResponseError("Missing Sentinel tallies");
  const { raised, acted, dismissed, ignored, undecided, precision, minutesToAction } = tallies;
  if (precision !== undefined && !(precision >= 0 && precision <= 1)) {
    throw new InvalidResponseError("Sentinel precision must be between 0 and 1");
  }
  return {
    raised,
    acted,
    dismissed,
    ignored,
    undecided,
    precision: precision ?? null,
    minutesToAction: minutesToAction ?? null,
  };
}

function regradesView(regrades?: SentinelRegrades) {
  return { up: regrades?.up ?? 0, down: regrades?.down ?? 0 };
}

function opinionsView(opinions?: SentinelOpinions) {
  return {
    useful: opinions?.useful ?? 0,
    notWorthIt: opinions?.notWorthIt ?? 0,
    expected: opinions?.expected ?? 0,
    wrong: opinions?.wrong ?? 0,
  };
}

function scorecardView(scorecard: SentinelScorecard) {
  const { since, until, total, fixes, probes, regrades, opinions } = scorecard;
  return {
    since: timestampToIso(since),
    until: timestampToIso(until),
    total: talliesView(total),
    fixes: {
      gone: fixes?.gone ?? 0,
      reduced: fixes?.reduced ?? 0,
      unchanged: fixes?.unchanged ?? 0,
      tooEarly: fixes?.tooEarly ?? 0,
      unknown: fixes?.unknown ?? 0,
    },
    regrades: regradesView(regrades),
    opinions: opinionsView(opinions),
    probes: probes.map(({ probe, project, kind, tallies, regrades, opinions }) => ({
      probe,
      project: project ?? null,
      kind: label(SentinelProbeKind[kind]),
      ...talliesView(tallies),
      regrades: regradesView(regrades),
      opinions: opinionsView(opinions),
    })),
  };
}

function changeView(change: SentinelChange) {
  return {
    id: String(change.id),
    title: change.title,
    status: label(SentinelChangeStatus[change.status]),
    evidence: change.evidence,
    fileText: change.fileText ?? null,
    fingerprints: change.fingerprints,
    digest: change.digest,
    suggestedAt: timestampToIso(change.suggestedAt),
    decidedAt: change.decidedAt ? timestampToIso(change.decidedAt) : null,
    revertedAt: change.revertedAt ? timestampToIso(change.revertedAt) : null,
  };
}

export async function getLearning() {
  const client = sentinel();
  const { scorecard, changes } = await unary(client, client.getLearning, {});
  const views = changes.map(changeView);
  return {
    scorecard: scorecard ? scorecardView(scorecard) : null,
    suggested: views.filter((change) => change.status === "suggested"),
    accepted: views.filter((change) => change.status === "accepted"),
    past: views.filter((change) => change.status === "rejected" || change.status === "reverted"),
  };
}

export type LearningView = Awaited<ReturnType<typeof getLearning>>;

const DECISIONS = {
  accept: SentinelChangeDecision.ACCEPT,
  reject: SentinelChangeDecision.REJECT,
  revert: SentinelChangeDecision.REVERT,
} as const;

export type SentinelDecision = keyof typeof DECISIONS;

export async function decideChange(id: bigint, decision: SentinelDecision, digest: string) {
  const client = sentinel();
  const { change } = await unary(client, client.decideChange, {
    id,
    decision: DECISIONS[decision],
    digest,
  });
  if (!change || change.id !== id) {
    throw new InvalidResponseError("DecideChange returned the wrong change");
  }
  return changeView(change);
}

export async function sweepNow() {
  const client = sentinel();
  const result = await unary(client, client.sweepNow, {}, { timeoutMs: SWEEP_TIMEOUT_MS });
  return {
    observed: result.findingsObserved,
    failures: result.probeFailures,
    changed: changedIn(result.tally),
  };
}

export function sentinelProblem(caught: unknown) {
  const info = describeGrpcError(caught);
  return {
    status: grpcStatusToHttp(info.code),
    message: info.isUnavailable
      ? "Sentinel is temporarily unavailable. Please try again."
      : info.message,
  };
}
