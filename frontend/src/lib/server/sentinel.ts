import {
  SentinelActionKind,
  SentinelActionStatus,
  SentinelFindingState,
  SentinelProbeKind,
  SentinelSeverity,
  type GetFilingStatusResponse,
  type SentinelAction,
  type SentinelFinding,
  type SentinelFindingStateChoice,
  type SentinelSuggestion,
  type SentinelSeverityChoice,
} from "$lib/proto/garimpo/v1/sentinel";
import type { StepUpProof } from "$lib/proto/garimpo/admin/v1/admin";
import { parseId } from "$lib/server/ci";
import { timestampToIso, verifyStepUp } from "$lib/server/auth";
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

function suggestionView(suggestion: SentinelSuggestion) {
  return {
    digest: suggestion.digest,
    kind: label(SentinelActionKind[suggestion.kind]),
    createdAt: timestampToIso(suggestion.createdAt),
    repo: suggestion.repo,
    issueNumber: suggestion.issueNumber === undefined ? undefined : String(suggestion.issueNumber),
    title: suggestion.title ?? null,
    body: suggestion.body,
    labels: suggestion.labels,
    closesIssue: suggestion.closesIssue,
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

function filingView(filing: GetFilingStatusResponse["filing"]) {
  switch (filing.oneofKind) {
    case "idle":
      return null;
    case "queuedActionId":
      return { status: "enqueued", id: String(filing.queuedActionId) } as const;
    case "filedIssue": {
      const href = httpUrl(filing.filedIssue.url);
      const issue = href ? { href, label: filing.filedIssue.label } : null;
      return { status: "succeeded", issue } as const;
    }
    case "failed":
      return { status: "failed" } as const;
    default:
      throw new InvalidResponseError("Missing GitHub filing status");
  }
}

export async function getFilingStatus(fingerprint: string, actionId: string | null) {
  const client = sentinel();
  const { finding, filing, suggestion } = await unary(client, client.getFilingStatus, {
    fingerprint,
    actionId: parseId(actionId) ?? undefined,
  });
  if (!finding || finding.fingerprint !== fingerprint) {
    throw new InvalidResponseError("GetFilingStatus returned the wrong finding");
  }
  return {
    finding: findingView(finding),
    filing: filingView(filing),
    suggestion: suggestion ? suggestionView(suggestion) : null,
  };
}

export async function fileIssue(
  token: string,
  proof: StepUpProof,
  fingerprint: string,
  suggestionDigest: string,
) {
  await verifyStepUp(token, proof);
  const client = sentinel();
  const { action } = await unary(client, client.fileIssue, {
    fingerprint,
    suggestionDigest: suggestionDigest || undefined,
  });
  if (!action || action.id <= 0n || action.fingerprint !== fingerprint) {
    throw new InvalidResponseError("FileIssue returned no matching action");
  }
  return String(action.id);
}

export async function muteFinding(fingerprint: string, reason: string) {
  const client = sentinel();
  await unary(client, client.mute, { fingerprint, reason });
}

export async function snoozeFinding(fingerprint: string, hours: number) {
  const client = sentinel();
  await unary(client, client.snooze, { fingerprint, hours });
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
