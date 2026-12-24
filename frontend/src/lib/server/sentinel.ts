import {
  SentinelActionKind,
  SentinelActionStatus,
  SentinelChangeDecision,
  SentinelChangeStatus,
  SentinelFindingState,
  SentinelProbeKind,
  SentinelSeverity,
  type SentinelAction,
  type SentinelChange,
  type SentinelFinding,
  type SentinelFindingStateChoice,
  type SentinelOpinions,
  type SentinelRegrades,
  type SentinelScorecard,
  type SentinelSeverityChoice,
  type SentinelTallies,
} from "$lib/proto/garimpo/v1/sentinel";
import { parseId } from "$lib/server/ci";
import { timestampToIso } from "$lib/server/auth";
import {
  describeGrpcError,
  grpcStatusToHttp,
  InvalidResponseError,
  SWEEP_TIMEOUT_MS,
  sentinel,
  unary,
} from "$lib/server/grpc";

const FINDINGS_PAGE_SIZE = 16;

const STATES = {
  held: { oneofKind: "held", held: {} },
  open: { oneofKind: "open", open: {} },
  quiet: { oneofKind: "quiet", quiet: {} },
  closedCompleted: { oneofKind: "closedCompleted", closedCompleted: {} },
  closedNotPlanned: { oneofKind: "closedNotPlanned", closedNotPlanned: {} },
  muted: { oneofKind: "muted", muted: {} },
} as const satisfies Record<string, SentinelFindingStateChoice["state"]>;

const SEVERITIES = {
  info: { oneofKind: "info", info: {} },
  warning: { oneofKind: "warning", warning: {} },
  critical: { oneofKind: "critical", critical: {} },
} as const satisfies Record<string, SentinelSeverityChoice["severity"]>;

function choice<T extends object>(options: T, key: string | null) {
  return key && Object.hasOwn(options, key) ? options[key as keyof T] : undefined;
}

function httpUrl(raw?: string) {
  const url = raw && URL.parse(raw);
  return url && ["https:", "http:"].includes(url.protocol) && !url.username && !url.password
    ? url.href
    : null;
}

function label(name?: string) {
  return name?.toLowerCase().replaceAll("_", " ") ?? "unknown";
}

function issueLink(source: Pick<SentinelFinding, "issueUrl" | "issueRepo" | "issueNumber">) {
  const href = httpUrl(source.issueUrl);
  if (!href) return null;
  const label =
    source.issueNumber && source.issueRepo
      ? `${source.issueRepo}#${source.issueNumber}`
      : "View issue";
  return { href, label };
}

function inboxEvidence(finding: SentinelFinding) {
  if (finding.kind !== SentinelProbeKind.LOGS) return finding.evidenceJson;
  try {
    const evidence: unknown = JSON.parse(finding.evidenceJson);
    return JSON.stringify(evidence, (key, value) => (key === "example" ? undefined : value));
  } catch {
    return "Log evidence unavailable.";
  }
}

function findingView(finding: SentinelFinding) {
  return {
    fingerprint: finding.fingerprint,
    title: finding.title,
    subject: finding.subject,
    probe: finding.probe,
    severity: label(SentinelSeverity[finding.severity]),
    state: label(SentinelFindingState[finding.state]),
    lastSeen: timestampToIso(finding.lastSeen),
    holdReason: finding.holdReason,
    muteReason: finding.muteReason,
    runbook: finding.runbook,
    evidence: inboxEvidence(finding),
    links: finding.links.flatMap(({ label, url }) => {
      const href = httpUrl(url);
      return href ? [{ label, href }] : [];
    }),
    issue: issueLink(finding),
    suggested:
      finding.suggested === undefined ? null : label(SentinelActionKind[finding.suggested]),
    snoozedUntil: finding.snoozedUntil ? timestampToIso(finding.snoozedUntil) : null,
  };
}

function actionView(action: SentinelAction) {
  return {
    id: String(action.id),
    fingerprint: action.fingerprint,
    kind: label(SentinelActionKind[action.kind]),
    status: label(SentinelActionStatus[action.status]),
    reason: action.reason,
  };
}

export async function listFindings(params: URLSearchParams) {
  const suggestedOnly = params.get("state") === "suggested";
  const state = choice(STATES, params.get("state"));
  const severity = choice(SEVERITIES, params.get("severity"));
  const client = sentinel();
  const result = await unary(client, client.listFindings, {
    state: state && { state },
    minSeverity: severity && { severity },
    limit: FINDINGS_PAGE_SIZE,
    pageToken: params.get("after") ?? undefined,
    suggestedOnly,
  });
  return {
    state: suggestedOnly ? "suggested" : (state?.oneofKind ?? ""),
    severity: severity?.oneofKind ?? "",
    findings: result.findings.map(findingView),
    after: params.get("after"),
    next: result.nextPageToken,
  };
}

export async function getSentinelStatus() {
  const client = sentinel();
  const { pause, sweptAt, waiting, budget } = await unary(client, client.getSentinelStatus, {});
  return {
    pause: pause ? { at: timestampToIso(pause.pausedAt), reason: pause.reason } : null,
    sweptAt: sweptAt ? timestampToIso(sweptAt) : null,
    waiting,
    budget: budget
      ? {
          lastHour: budget.suggestedLastHour,
          perHour: budget.maxPerHour,
          lastDay: budget.suggestedLastDay,
          perDay: budget.maxPerDay,
        }
      : null,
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

export async function muteFinding(fingerprint: string, reason: string) {
  const client = sentinel();
  await unary(client, client.mute, { fingerprint, reason });
}

export async function snoozeFinding(fingerprint: string, hours: number) {
  const client = sentinel();
  await unary(client, client.snooze, { fingerprint, hours });
}

function talliesView(tallies?: SentinelTallies) {
  if (!tallies) throw new InvalidResponseError("Missing Sentinel tallies");
  const { raised, acted, dismissed, ignored, undecided, precision, minutesToAction } = tallies;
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

export type SentinelChangeView = ReturnType<typeof changeView>;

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
  const tally = result.tally;
  return {
    observed: result.findingsObserved,
    failures: result.probeFailures,
    tally: tally && {
      opened: tally.opened,
      commented: tally.commented,
      reopened: tally.reopened,
      quieted: tally.quieted,
      kept: tally.kept,
      held: tally.held,
      waiting: tally.waiting,
    },
    actions: result.actions.map(actionView),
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
