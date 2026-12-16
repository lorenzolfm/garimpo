import {
  SentinelActionKind,
  SentinelActionStatus,
  SentinelFindingState,
  SentinelSeverity,
  type SentinelAction,
  type SentinelFinding,
  type SentinelFindingStateChoice,
  type SentinelSeverityChoice,
} from "$lib/proto/garimpo/v1/sentinel";
import type { StepUpProof } from "$lib/proto/garimpo/admin/v1/admin";
import { timestampToIso, verifyStepUp } from "$lib/server/auth";
import {
  describeGrpcError,
  grpcStatusToHttp,
  InvalidResponseError,
  SWEEP_TIMEOUT_MS,
  sentinel,
  unary,
} from "$lib/server/grpc";

const FINDINGS_LIMIT = 256;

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
    evidence: finding.evidenceJson,
    links: finding.links.flatMap(({ label, url }) => {
      const href = httpUrl(url);
      return href ? [{ label, href }] : [];
    }),
    issueUrl: httpUrl(finding.issueUrl),
    issueLabel: finding.issueNumber
      ? `${finding.issueRepo ?? ""}#${finding.issueNumber}`
      : "View issue",
  };
}

function actionView(action: SentinelAction) {
  return {
    id: String(action.id),
    fingerprint: action.fingerprint,
    kind: label(SentinelActionKind[action.kind]),
    status: label(SentinelActionStatus[action.status]),
    reason: action.reason,
    issueUrl: httpUrl(action.issueUrl),
  };
}

export async function listFindings(params: URLSearchParams) {
  const state = choice(STATES, params.get("state"));
  const severity = choice(SEVERITIES, params.get("severity"));
  const client = sentinel();
  const result = await unary(client, client.listFindings, {
    state: state && { state },
    minSeverity: severity && { severity },
    limit: FINDINGS_LIMIT,
  });
  return {
    state: state?.oneofKind ?? "",
    severity: severity?.oneofKind ?? "",
    findings: result.findings.map(findingView),
    atLimit: result.findings.length === FINDINGS_LIMIT,
  };
}

export async function getFinding(fingerprint: string) {
  const client = sentinel();
  const { finding, actions } = await unary(client, client.getFinding, { fingerprint });
  if (!finding) throw new InvalidResponseError("GetFinding returned no finding");
  return { finding: findingView(finding), actions: actions.map(actionView) };
}

export async function fileIssue(token: string, proof: StepUpProof, fingerprint: string) {
  await verifyStepUp(token, proof);
  const client = sentinel();
  const { action } = await unary(client, client.fileIssue, { fingerprint });
  if (!action) throw new InvalidResponseError("FileIssue returned no action");
  return String(action.id);
}

export async function muteFinding(fingerprint: string, reason: string) {
  const client = sentinel();
  await unary(client, client.mute, { fingerprint, reason });
}

export async function sweepNow() {
  const client = sentinel();
  const result = await unary(client, client.sweepNow, {}, { timeoutMs: SWEEP_TIMEOUT_MS });
  return {
    observed: result.findingsObserved,
    failures: result.probeFailures,
    tally: result.tally,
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
