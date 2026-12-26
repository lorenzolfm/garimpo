import * as env from "$app/env/private";
import type { FailureCauseName, FailureTrendDayView, FailureTrendRunsName } from "$lib/failures";
import type { InsightSignalKindName, ListedInsightView } from "$lib/insights";
import type {
  CacheMachineInventoryView,
  CacheMachineView,
  CodeRuleView,
  OwnerBudgetName,
  PairingTokenView,
  WorkerView,
} from "$lib/machines";
import { parseMachineKey } from "$lib/machines";
import {
  NOTIFICATION_CHANNELS_PER_PROJECT_MAX,
  type NotificationChannelKindView,
  type NotificationDeliveryStatusView,
  type ProjectNotificationChannelView,
  type TestDeliveryView,
  type TriggerEventFilterView,
} from "$lib/notifications";
import type {
  InsightLifecycleView,
  InsightMetricName,
  InsightScopeView,
  InsightTarget,
  InsightView,
  ProjectPerformanceView,
} from "$lib/performance";
import {
  DISPATCH_INPUTS_MAX,
  RUNS_SHOW_MAX,
  parseStepArtifactPath,
  type AnnotationStyle as AnnotationStyleName,
  type DispatchInputSpecView,
  type DispatchInputTypeName,
  type JobEarlierAttemptView,
  type JobRetryName,
  type JobView,
  type LogChunkView,
  type LogStreamName,
  type RunActivityView,
  type RunAnnotationView,
  type RunView,
  type StepArtifactView,
} from "$lib/runs";
import {
  PROJECT_SECRET_PLAINTEXT_BYTES_MAX,
  SECRETS_PER_PROJECT_MAX,
  validateBranchPattern,
  validateSecretName,
  type ProjectSecretMetaView,
} from "$lib/secrets";
import type {
  WebhookDeliveryDetailView,
  WebhookDeliveryStatusName,
  WebhookDeliveryView,
} from "$lib/webhooks";
import {
  DispatchInputType,
  FailureTrendRuns,
  type DispatchInputSpec,
  type GetProjectPerformanceResponse,
  type GetRunResponse,
  type ListCacheMachinesResponse,
  type ListRunsResponse,
  type ListUndeclaredReposResponse,
  type RegisteredCacheMachine,
} from "$lib/proto/garimpo/v1/control";
import type { FailureTrendDay } from "$lib/proto/garimpo/v1/control";
import type {
  Insight,
  InsightMetricInput,
  InsightScope,
  Job,
  JobEarlierAttempt,
  JobLogChunk,
  NewJobInput,
  Project,
  ProjectNotificationChannelMeta,
  ProjectSecretMeta,
  Run,
  RunActivity,
  RunAnnotation,
  WebhookDelivery,
  Worker,
} from "$lib/proto/garimpo/v1/types";
import {
  FailureCause,
  AnnotationStyle,
  InsightMetric,
  InsightSignalKind,
  JobExpectedSizeSource,
  JobKind,
  JobLogStream,
  JobRetryKind,
  JobState,
  NotificationChannelKind,
  NotificationDeliveryStatus,
  RunCancelReason,
  RunPriority,
  RunPriorityReason,
  RunSender,
  RunState,
  RunTriggerEvent,
  WebhookDeliveryStatus,
  WorkerArch,
  WorkerOwnerBudget,
  WorkerOs,
} from "$lib/proto/garimpo/v1/types";
import type { Duration } from "$lib/proto/google/protobuf/duration";
import {
  InvalidResponseError,
  SWEEP_TIMEOUT_MS,
  ServerConfigError,
  authMetadata,
  control,
  describeGrpcError,
  invariant,
  isServiceError,
  projects,
  runs,
  unary,
} from "$lib/server/grpc";
import {
  enumName,
  iso,
  projectMode,
  requireIso,
  workerBatchLaneView,
  workerGateKindName,
  workerStatusName,
  type ProjectModeName,
} from "$lib/server/proto";
import { status as GrpcStatus } from "@grpc/grpc-js";

const MANUAL_JOB_NAME = "nix-eval";
export const PROJECTS_LIMIT = 200;
export const RUNS_FETCH_MAX = 250;
export const RUNS_LOAD_TIMEOUT_MS = 30_000;
export const WORKERS_LIMIT = 200;

const RUNS_PAGE_TIMEOUT_MS = 5_000;

const GITHUB_API = "https://api.github.com";
const GITHUB_TIMEOUT_MS = 10_000;
const DEV_RUN_ACTOR = "garimpo-ui";
const ID_PATTERN = /^[1-9][0-9]{0,18}$/;
const COMMIT_PATTERN = /^[0-9a-f]{40}$/;
const BRANCH_PATTERN = /^[A-Za-z0-9._/-]{1,244}$/;
const ACTOR_PATTERN = /^[A-Za-z0-9]([A-Za-z0-9-]{0,37}[A-Za-z0-9])?$/;
const INT64_MAX = 9_223_372_036_854_775_807n;

export { iso, projectMode, type ProjectModeName };

function missingInsightTimestamp(field: string): Error {
  return new Error(`insight response missing required timestamp '${field}'`);
}

function missingNotificationChannelTimestamp(field: string): Error {
  return new Error(`notification channel response missing required timestamp '${field}'`);
}

function runPriority(priority: RunPriority): RunView["priority"] {
  switch (priority) {
    case RunPriority.HIGH:
      return "high";
    case RunPriority.NORMAL:
      return "normal";
    case RunPriority.LOW:
      return "low";
    default:
      return null;
  }
}

function runPriorityReason(reason: RunPriorityReason): RunView["priorityReason"] {
  switch (reason) {
    case RunPriorityReason.PUSH:
      return "push";
    case RunPriorityReason.PROJECT_SETTING:
      return "project_setting";
    case RunPriorityReason.HUMAN_SENDER:
      return "human_sender";
    case RunPriorityReason.EARLIER_HUMAN_PUSH:
      return "earlier_human_push";
    case RunPriorityReason.BOT_SENDER:
      return "bot_sender";
    case RunPriorityReason.STARTED_BY_PERSON:
      return "started_by_person";
    case RunPriorityReason.SENDER_TYPE_UNAVAILABLE:
      return "sender_type_unavailable";
    case RunPriorityReason.BOT_ACTOR:
      return "bot_actor";
    case RunPriorityReason.DEFAULT:
      return "default";
    default:
      return null;
  }
}

function durationSeconds(duration: Duration | undefined): number {
  return duration === undefined ? 0 : Number(duration.seconds) + duration.nanos / 1e9;
}

function runActivityView(activity: RunActivity): RunActivityView {
  return {
    heldSeconds: durationSeconds(activity.held),
    waitingSeconds: durationSeconds(activity.waiting),
    runningSeconds: durationSeconds(activity.running),
    stateSince: iso(activity.stateSince),
    releasedAt: iso(activity.releasedAt),
  };
}

function runSenderName(sender: RunSender): "person" | "bot" {
  switch (sender) {
    case RunSender.PERSON:
      return "person";
    case RunSender.BOT:
      return "bot";
    default:
      throw new InvalidResponseError(`Unknown RunSender: ${String(sender)}`);
  }
}

function failureCauseName(cause: FailureCause): FailureCauseName | null {
  switch (cause) {
    case FailureCause.UNSPECIFIED:
      return null;
    case FailureCause.CODE:
      return "code";
    case FailureCause.DEPLOY:
      return "deploy";
    case FailureCause.INFRASTRUCTURE:
      return "infrastructure";
    case FailureCause.NETWORK:
      return "network";
    case FailureCause.TIMEOUT:
      return "timeout";
    case FailureCause.UNKNOWN:
      return "unknown";
    case FailureCause.DEPENDENCY:
      return "dependency";
    default:
      throw new InvalidResponseError(`Unknown FailureCause: ${String(cause)}`);
  }
}

function jobRetryName(retry: JobRetryKind): JobRetryName {
  switch (retry) {
    case JobRetryKind.AUTOMATIC:
      return "automatic";
    case JobRetryKind.SETTING:
      return "setting";
    case JobRetryKind.MANUAL:
      return "manual";
    default:
      throw new InvalidResponseError(`Unknown JobRetryKind: ${String(retry)}`);
  }
}

function earlierAttemptView(earlier: JobEarlierAttempt): JobEarlierAttemptView {
  return {
    attempt: earlier.attempt,
    cause: failureCauseName(earlier.cause) ?? "unknown",
    line: earlier.line ?? null,
    workerName: earlier.workerName,
    retry: jobRetryName(earlier.retry),
    retriedAt: iso(earlier.retriedAt),
  };
}

export function runView(run: Run): RunView {
  return {
    id: run.id.toString(),
    publicId: run.publicId ?? null,
    projectId: run.projectId.toString(),
    trigger: enumName(RunTriggerEvent, run.triggerEvent),
    refName: run.refName,
    headSha: run.headSha,
    actor: run.actor,
    priority: runPriority(run.priority),
    priorityReason: runPriorityReason(run.priorityReason),
    prSenderIsBot: run.prSenderIsBot,
    ciSchedule: run.ciSchedule
      ? { name: run.ciSchedule.name ?? null, cronExpression: run.ciSchedule.cronExpression }
      : null,
    state: enumName(RunState, run.state),
    cancelReason:
      run.cancelReason === undefined ? null : enumName(RunCancelReason, run.cancelReason),
    failureCause: failureCauseName(run.failureCause),
    supersededByRunId:
      run.supersededByRunId === undefined ? null : run.supersededByRunId.toString(),
    createdAt: iso(run.createdAt),
    startedAt: iso(run.startedAt),
    finishedAt: iso(run.finishedAt),
    activity: run.activity === undefined ? null : runActivityView(run.activity),
    inputs: { ...(run.inputs ?? {}) },
  };
}

function dispatchInputTypeName(kind: DispatchInputType): DispatchInputTypeName {
  switch (kind) {
    case DispatchInputType.STRING:
      return "string";
    case DispatchInputType.BOOLEAN:
      return "boolean";
    case DispatchInputType.CHOICE:
      return "choice";
    case DispatchInputType.NUMBER:
      return "number";
    default:
      throw new InvalidResponseError(`Unknown DispatchInputType: ${String(kind)}`);
  }
}

export function dispatchInputSpecView(spec: DispatchInputSpec): DispatchInputSpecView {
  if (spec.name.trim().length === 0) {
    throw new InvalidResponseError("GetDispatchInputs returned a spec with an empty name.");
  }
  return {
    name: spec.name,
    inputType: dispatchInputTypeName(spec.inputType),
    description: spec.description ?? null,
    defaultValue: spec.defaultValue ?? null,
    required: spec.required,
    options: [...(spec.options ?? [])],
  };
}

export async function getDispatchInputs(
  sessionToken: string,
  projectId: bigint,
  branch: string,
): Promise<DispatchInputSpecView[]> {
  const client = control();
  const response = await unary(
    client,
    client.getDispatchInputs,
    { projectId, branch },
    { metadata: authMetadata(sessionToken) },
  );
  if (response.inputs.length > DISPATCH_INPUTS_MAX) {
    throw new InvalidResponseError(
      `GetDispatchInputs returned ${response.inputs.length} inputs, max ${DISPATCH_INPUTS_MAX}.`,
    );
  }
  return response.inputs.map(dispatchInputSpecView);
}

function expectedSizeSourceName(source: JobExpectedSizeSource): "default" | "measured" | "unknown" {
  switch (source) {
    case JobExpectedSizeSource.DEFAULT:
      return "default";
    case JobExpectedSizeSource.MEASURED:
      return "measured";
    default:
      return "unknown";
  }
}

export function jobView(job: Job): JobView {
  return {
    id: job.id.toString(),
    publicId: job.publicId ?? null,
    name: job.name,
    kind: enumName(JobKind, job.kind),
    state: enumName(JobState, job.state),
    attempt: job.attempt,
    maxAttempts: job.maxAttempts,
    workerId: job.workerId === undefined ? null : job.workerId.toString(),
    waitReason: job.waitReason ?? null,
    placement: job.placement ?? null,
    measuredSize:
      job.measuredSize === undefined
        ? null
        : {
            peakMemoryMib: job.measuredSize.peakMemoryMib ?? null,
            cpuTimeMs:
              job.measuredSize.cpuTimeMs === undefined
                ? null
                : job.measuredSize.cpuTimeMs.toString(),
            cpuCoresMillicores: job.measuredSize.cpuCoresMillicores ?? null,
            wallTimeMs:
              job.measuredSize.wallTimeMs === undefined
                ? null
                : job.measuredSize.wallTimeMs.toString(),
          },
    expectedSize:
      job.expectedSize === undefined
        ? null
        : {
            memoryMib: job.expectedSize.memoryMib,
            coresMillicores: job.expectedSize.coresMillicores,
            memorySampleCount: job.expectedSize.memorySampleCount,
            coresSampleCount: job.expectedSize.coresSampleCount,
            memorySource: expectedSizeSourceName(job.expectedSize.memorySource),
            coresSource: expectedSizeSourceName(job.expectedSize.coresSource),
          },
    exitCode: job.exitCode ?? null,
    replacedByRunId: job.replacedByRunId?.toString(),
    reusedFromRunId: job.reusedFromRunId?.toString(),
    summary: job.summaryMarkdown ?? null,
    networkFailure: job.networkFailure,
    failureCause: failureCauseName(job.failureCause),
    failureLine: job.failureLine ?? null,
    earlierAttempts: (job.earlierAttempts ?? []).map(earlierAttemptView),
    retryAt: iso(job.retryAt),
    lostOnWorkers: [...(job.lostOnWorkers ?? [])],
    lostLeaseTerminal: job.lostLeaseTerminal,
    leaseExpiresAt: iso(job.leaseExpiresAt),
    createdAt: iso(job.createdAt),
    updatedAt: iso(job.updatedAt),
    startedAt: iso(job.startedAt),
    finishedAt: iso(job.finishedAt),
    dependsOn: [...(job.dependsOn ?? [])],
  };
}

export function runJobViews(
  response: Pick<GetRunResponse, "jobs" | "jobIdsWaitingForDeployWorker">,
): JobView[] {
  const waiting = new Set(response.jobIdsWaitingForDeployWorker ?? []);
  return response.jobs.map((job) => ({
    ...jobView(job),
    waitsForDeployWorker: waiting.has(job.id),
  }));
}

function annotationStyleName(style: AnnotationStyle): AnnotationStyleName {
  switch (style) {
    case AnnotationStyle.INFO:
      return "info";
    case AnnotationStyle.SUCCESS:
      return "success";
    case AnnotationStyle.WARNING:
      return "warning";
    case AnnotationStyle.ERROR:
      return "error";
    default:
      throw new InvalidResponseError(`Unknown AnnotationStyle: ${String(style)}`);
  }
}

export function runAnnotationView(annotation: RunAnnotation): RunAnnotationView {
  if (annotation.id <= 0n) {
    throw new InvalidResponseError(`RunAnnotation.id must be positive: ${annotation.id}`);
  }
  if (annotation.runId <= 0n) {
    throw new InvalidResponseError(`RunAnnotation.run_id must be positive: ${annotation.runId}`);
  }
  if (annotation.jobId <= 0n) {
    throw new InvalidResponseError(`RunAnnotation.job_id must be positive: ${annotation.jobId}`);
  }
  if (annotation.context.length === 0) {
    throw new InvalidResponseError("RunAnnotation.context must be non-empty");
  }
  if (annotation.markdown.length === 0) {
    throw new InvalidResponseError("RunAnnotation.markdown must be non-empty");
  }
  return {
    id: annotation.id.toString(),
    runId: annotation.runId.toString(),
    jobId: annotation.jobId.toString(),
    context: annotation.context,
    style: annotationStyleName(annotation.style),
    markdown: annotation.markdown,
    createdAt: iso(annotation.createdAt),
    updatedAt: iso(annotation.updatedAt),
  };
}

function streamName(stream: JobLogStream): LogStreamName {
  switch (stream) {
    case JobLogStream.STDOUT:
      return "stdout";
    case JobLogStream.STDERR:
      return "stderr";
    default:
      return "system";
  }
}

export function logChunkView(chunk: JobLogChunk): LogChunkView {
  return {
    receivedAt: iso(chunk.receivedAt) ?? undefined,
    jobId: chunk.jobId.toString(),
    seq: chunk.seq.toString(),
    stream: streamName(chunk.stream),
    data: Buffer.from(chunk.data).toString("base64"),
  };
}

export function parseId(raw: string | null | undefined): bigint | null {
  if (raw === null || raw === undefined || !ID_PATTERN.test(raw)) {
    return null;
  }
  const value = BigInt(raw);
  return value <= INT64_MAX ? value : null;
}

export { isServiceError as isGrpcError };

export function grpcCode(caught: unknown): GrpcStatus | null {
  return isServiceError(caught) ? caught.code : null;
}

export function grpcProblem(caught: unknown): string {
  return describeGrpcError(caught, { service: "control" }).message;
}

const RUN_ACTOR_USER_MESSAGE =
  "Manual runs are not configured on this server. " +
  "Ask an administrator to check the server configuration, then try again.";

export function manualRunJobs(project: Project): NewJobInput[] {
  return [
    {
      name: MANUAL_JOB_NAME,
      kind: { kind: { oneofKind: "nixEval", nixEval: {} } },
      dependsOn: [],
      requiredArch: { arch: { oneofKind: "x8664", x8664: {} } },
      requiredLabels: project.defaultLabels,
      specJson: "{}",
      maxAttempts: 1,
    },
  ];
}

export function runActor(): string {
  const raw = env.GARIMPO_RUN_ACTOR;
  if (raw === undefined) {
    if (env.NODE_ENV === "production") {
      throw new ServerConfigError(
        "GARIMPO_RUN_ACTOR is required when NODE_ENV=production",
        RUN_ACTOR_USER_MESSAGE,
      );
    }
    return DEV_RUN_ACTOR;
  }
  const actor = raw.trim();
  if (!ACTOR_PATTERN.test(actor) || actor.includes("--")) {
    throw new ServerConfigError("GARIMPO_RUN_ACTOR must be a GitHub login", RUN_ACTOR_USER_MESSAGE);
  }
  return actor;
}

export function parseBranch(raw: string): string | null {
  const branch = raw.trim();
  if (
    !BRANCH_PATTERN.test(branch) ||
    branch.includes("..") ||
    branch.includes("//") ||
    branch.startsWith("-") ||
    branch.endsWith(".") ||
    branch.split("/").some((part) => part.startsWith(".") || part.endsWith(".lock")) ||
    branch.startsWith("/") ||
    branch.endsWith("/")
  ) {
    return null;
  }
  return branch;
}

export function parseCommit(raw: string): string | null {
  const sha = raw.trim().toLowerCase();
  return COMMIT_PATTERN.test(sha) ? sha : null;
}

export type ResolvedCommit = { ok: true; sha: string } | { ok: false; problem: string };
export type ResolvedRepoId = { ok: true; repoId: bigint } | { ok: false; problem: string };

function githubHeaders(accept: string): Record<string, string> {
  return {
    accept,
    "x-github-api-version": "2022-11-28",
    "user-agent": "garimpo-web",
  };
}

export async function resolveCommit(project: Project, branch: string): Promise<ResolvedCommit> {
  const headers = githubHeaders("application/vnd.github.sha");
  const token = env.GARIMPO_GITHUB_TOKEN?.trim();
  const hasToken = token !== undefined && token.length > 0;
  if (hasToken) {
    headers.authorization = `Bearer ${token}`;
  }

  const url =
    `${GITHUB_API}/repos/${encodeURIComponent(project.githubOwner)}/` +
    `${encodeURIComponent(project.githubRepo)}/commits/${encodeURIComponent(branch)}`;
  let response: Response;
  try {
    response = await fetch(url, { headers, signal: AbortSignal.timeout(GITHUB_TIMEOUT_MS) });
  } catch (caught) {
    console.error("Resolving a branch on GitHub failed:", caught);
    return {
      ok: false,
      problem:
        "Could not reach GitHub to look up that branch. " +
        "Try again or paste a 40-character commit SHA.",
    };
  }
  if (!response.ok) {
    const repoSlug = `${project.githubOwner}/${project.githubRepo}`;
    console.error(
      `GitHub answered ${response.status} for ${repoSlug}@${branch} ` +
        `(GARIMPO_GITHUB_TOKEN ${hasToken ? "configured" : "not configured"})`,
    );
    if (response.status === 404) {
      return {
        ok: false,
        problem: hasToken
          ? `Could not find branch '${branch}' on GitHub. ` +
            "Check the branch name or paste a 40-character commit SHA to run manually."
          : `Could not find branch '${branch}' on GitHub. ` +
            "If this repository is private, paste a 40-character commit SHA to run manually.",
      };
    }
    if (response.status === 401 || response.status === 403) {
      return {
        ok: false,
        problem:
          `GitHub denied access to ${repoSlug}. ` +
          "Paste a 40-character commit SHA to run manually, or try again later.",
      };
    }
    return {
      ok: false,
      problem:
        `GitHub could not resolve branch '${branch}' right now. ` +
        "Try again or paste a 40-character commit SHA.",
    };
  }
  let sha: string | null;
  try {
    sha = parseCommit(await response.text());
  } catch (caught) {
    console.error("Reading the GitHub commit SHA failed:", caught);
    sha = null;
  }
  if (sha === null) {
    return {
      ok: false,
      problem:
        `GitHub returned an unexpected response for branch '${branch}'. ` +
        "Try again or paste a 40-character commit SHA.",
    };
  }
  return { ok: true, sha };
}

export async function resolveGitHubRepoId(owner: string, repo: string): Promise<ResolvedRepoId> {
  const url = `${GITHUB_API}/repos/${encodeURIComponent(owner)}/${encodeURIComponent(repo)}`;
  const headers = githubHeaders("application/vnd.github+json");
  let response: Response;
  try {
    response = await fetch(url, {
      headers,
      redirect: "error",
      signal: AbortSignal.timeout(GITHUB_TIMEOUT_MS),
    });
  } catch (caught) {
    console.error(`Looking up GitHub repository ${owner}/${repo} failed:`, caught);
    return {
      ok: false,
      problem:
        `Could not reach GitHub to look up ${owner}/${repo}. ` +
        "Expand Advanced and enter the repository ID manually, or try again later.",
    };
  }
  if (!response.ok) {
    console.error(`GitHub repo lookup answered ${response.status} for ${owner}/${repo}`);
    return {
      ok: false,
      problem:
        `Could not look up ${owner}/${repo} on GitHub. ` +
        "If this repository is private, expand Advanced and enter the repository ID manually.",
    };
  }
  try {
    const body: unknown = await response.json();
    if (
      typeof body !== "object" ||
      body === null ||
      !("id" in body) ||
      typeof body.id !== "number" ||
      !Number.isSafeInteger(body.id) ||
      body.id <= 0
    ) {
      return {
        ok: false,
        problem:
          `GitHub returned an unexpected response for ${owner}/${repo}. ` +
          "Expand Advanced and enter the repository ID manually.",
      };
    }
    return { ok: true, repoId: BigInt(body.id) };
  } catch (caught) {
    console.error(`Parsing GitHub repository metadata for ${owner}/${repo} failed:`, caught);
    return {
      ok: false,
      problem:
        `GitHub returned an unexpected response for ${owner}/${repo}. ` +
        "Expand Advanced and enter the repository ID manually.",
    };
  }
}

export async function listProjects(sessionToken: string): Promise<Project[]> {
  const client = control();
  const response = await unary(
    client,
    client.listProjects,
    { limit: PROJECTS_LIMIT },
    { metadata: authMetadata(sessionToken) },
  );
  return response.projects;
}

export async function listUndeclaredRepos(
  sessionToken: string,
): Promise<ListUndeclaredReposResponse> {
  const client = control();
  return unary(
    client,
    client.listUndeclaredRepos,
    {},
    { metadata: authMetadata(sessionToken), timeoutMs: 10_000 },
  );
}

export async function listWorkers(sessionToken: string): Promise<Worker[]> {
  const client = control();
  const response = await unary(
    client,
    client.listWorkers,
    { limit: WORKERS_LIMIT },
    { metadata: authMetadata(sessionToken) },
  );
  return response.workers;
}

export async function listCacheMachines(sessionToken: string): Promise<ListCacheMachinesResponse> {
  const client = control();
  return unary(client, client.listCacheMachines, {}, { metadata: authMetadata(sessionToken) });
}

function codeRuleInput(rule: CodeRuleView) {
  switch (rule.kind) {
    case "any-run":
      return { rule: { oneofKind: "anyRun" as const, anyRun: {} } };
    case "person-pushed":
      return { rule: { oneofKind: "personPushed" as const, personPushed: {} } };
    case "named-projects":
      return {
        rule: { oneofKind: "namedProjects" as const, namedProjects: { projects: rule.projects } },
      };
  }
}

function codeRuleView(worker: Worker): CodeRuleView | undefined {
  const rule = worker.codeRule?.rule;
  switch (rule?.oneofKind) {
    case "anyRun":
      return { kind: "any-run", projects: [] };
    case "personPushed":
      return { kind: "person-pushed", projects: [] };
    case "namedProjects":
      return { kind: "named-projects", projects: rule.namedProjects.projects };
    case undefined:
      return undefined;
  }
}

export type CreatePairingTokenInput = {
  machineName: string;
  labels: string[];
  codeRule: CodeRuleView;
  ttlSeconds: number;
};

export async function createPairingToken(
  sessionToken: string,
  input: CreatePairingTokenInput,
): Promise<PairingTokenView> {
  const client = control();
  const response = await unary(
    client,
    client.createPairingToken,
    {
      labels: input.labels,
      machineName: input.machineName,
      codeRule: codeRuleInput(input.codeRule),
      ttl: { seconds: BigInt(input.ttlSeconds), nanos: 0 },
    },
    { metadata: authMetadata(sessionToken) },
  );
  const expiresAt = iso(response.expiresAt);
  if (response.tokenId <= 0n || response.token.length === 0 || expiresAt === null) {
    throw new Error("CreatePairingToken returned an incomplete token.");
  }
  return {
    machineName: input.machineName,
    labels: [...input.labels],
    tokenId: response.tokenId.toString(),
    token: response.token,
    expiresAt,
  };
}

export type UpdateWorkerInput = {
  workerId: bigint;
  paused?: boolean;
  maxConcurrency?: number;
  labels?: string[];
  drain?: boolean;
  budgetLeasing?: boolean;
  budget?: {
    coresMillicores: number;
    memoryMib: number;
    maxJobs?: number;
    memoryFloorMib?: number;
  };
  clearBudget?: boolean;
  codeRule?: CodeRuleView;
  fallback?: boolean;
};

export async function updateWorker(
  sessionToken: string,
  input: UpdateWorkerInput,
): Promise<Worker> {
  const client = control();
  const response = await unary(
    client,
    client.updateWorker,
    {
      workerId: input.workerId,
      paused: input.paused,
      maxConcurrency: input.maxConcurrency,
      labels: input.labels === undefined ? undefined : { labels: input.labels },
      drain: input.drain,
      budgetLeasing: input.budgetLeasing,
      budget: input.budget,
      clearBudget: input.clearBudget ?? false,
      codeRule: input.codeRule === undefined ? undefined : codeRuleInput(input.codeRule),
      fallback: input.fallback,
    },
    { metadata: authMetadata(sessionToken) },
  );
  if (response.worker === undefined) {
    throw new Error("UpdateWorker returned no worker.");
  }
  return response.worker;
}

export async function revokeWorker(sessionToken: string, workerId: bigint): Promise<Worker> {
  const client = control();
  const response = await unary(
    client,
    client.revokeWorker,
    { workerId },
    { metadata: authMetadata(sessionToken) },
  );
  if (response.worker === undefined) {
    throw new Error("RevokeWorker returned no worker.");
  }
  return response.worker;
}

export type RunsPageFetcher = (
  request: { limit: number; beforeId?: bigint },
  timeoutMs: number,
) => Promise<ListRunsResponse>;

export async function collectRunsPages(
  show: number,
  fetchPage: RunsPageFetcher,
  nowMs: () => number = Date.now,
): Promise<{ runs: Run[]; hasOlder: boolean }> {
  invariant(
    Number.isInteger(show) && show >= 1 && show <= RUNS_SHOW_MAX,
    `show must be an integer in 1..=${RUNS_SHOW_MAX}`,
  );
  const pagesMax = Math.ceil(show / RUNS_FETCH_MAX);
  const deadlineMs = nowMs() + RUNS_LOAD_TIMEOUT_MS;
  const runs: Run[] = [];
  let beforeId: bigint | undefined = undefined;
  let hasOlder = true;

  for (let page = 0; hasOlder && runs.length < show; page += 1) {
    invariant(page < pagesMax, "ListRuns paging exceeded page bound");
    const remainingMs = Math.floor(deadlineMs - nowMs());
    if (remainingMs <= 0) {
      throw new Error("ListRuns timed out while loading runs");
    }
    const limit = Math.min(RUNS_FETCH_MAX, show - runs.length);
    invariant(limit >= 1 && limit <= RUNS_FETCH_MAX, "ListRuns limit out of range");
    const response = await fetchPage(
      { limit, beforeId },
      Math.min(RUNS_PAGE_TIMEOUT_MS, remainingMs),
    );
    invariant(
      response.runs.length <= limit,
      `ListRuns returned ${response.runs.length} runs for limit ${limit}`,
    );
    let previousId: bigint | undefined = beforeId;
    for (const run of response.runs) {
      invariant(run.id > 0n, "ListRuns returned non-positive run id");
      if (previousId !== undefined) {
        invariant(run.id < previousId, "ListRuns runs must be strictly descending by id");
      }
      previousId = run.id;
    }
    const nextBeforeId = response.nextBeforeId;
    if (nextBeforeId !== undefined) {
      invariant(response.runs.length === limit, "ListRuns set next_before_id on a short page");
      invariant(
        nextBeforeId === previousId,
        "ListRuns next_before_id must equal the last run id in the page",
      );
    }
    runs.push(...response.runs);
    beforeId = nextBeforeId;
    hasOlder = nextBeforeId !== undefined;
  }

  invariant(runs.length <= show, "ListRuns returned more runs than requested");
  return { runs, hasOlder };
}

export async function listHeldRuns(
  sessionToken: string,
  projectId: bigint | null,
): Promise<{ runs: Run[]; hasMore: boolean }> {
  const client = control();
  const metadata = authMetadata(sessionToken);
  const filter = projectId === null ? {} : { projectId };
  const { runs, hasOlder } = await collectRunsPages(RUNS_FETCH_MAX, (request, timeoutMs) =>
    unary(
      client,
      client.listRuns,
      { ...request, ...filter, state: RunState.HELD },
      { metadata, timeoutMs },
    ),
  );
  for (const run of runs) {
    invariant(run.state === RunState.HELD, "ListRuns state mismatch");
    invariant(projectId === null || run.projectId === projectId, "ListRuns project mismatch");
  }
  return { runs, hasMore: hasOlder };
}

export type ReleaseHeldRunOutcome =
  | { kind: "released" }
  | { kind: "started_another"; startedRunId: bigint }
  | { kind: "not_held" }
  | { kind: "project_missing" };

export async function releaseHeldRun(
  sessionToken: string,
  runId: bigint,
): Promise<ReleaseHeldRunOutcome> {
  const client = control();
  const metadata = authMetadata(sessionToken);
  const [current, projects] = await Promise.all([
    unary(client, client.getRun, { runId }, { metadata }),
    listProjects(sessionToken),
  ]);
  const run = current.run;
  invariant(run !== undefined, `GetRun returned no run for #${runId}`);
  invariant(run.id === runId, `GetRun returned run #${run.id}, expected #${runId}`);
  if (run.state !== RunState.HELD) {
    return { kind: "not_held" };
  }
  const project = projects.find((candidate) => candidate.id === run.projectId);
  if (project === undefined) {
    return { kind: "project_missing" };
  }
  const response = await unary(
    client,
    client.triggerRun,
    {
      projectId: run.projectId,
      trigger: { oneofKind: "manual", manual: { inputs: {} } },
      refName: run.refName,
      headSha: run.headSha,
      actor: runActor(),
      jobs: manualRunJobs(project),
    },
    { metadata },
  );
  invariant(response.run !== undefined, `TriggerRun returned no run for #${runId}`);
  return response.run.id === runId
    ? { kind: "released" }
    : { kind: "started_another", startedRunId: response.run.id };
}

function workerCapabilities(worker: Worker): string[] {
  const caps: string[] = [];
  if (worker.capabilities?.nix) {
    caps.push("nix");
  }
  if (worker.capabilities?.nixEvalJobs) {
    caps.push("nix-eval-jobs");
  }
  if (worker.capabilities?.podman) {
    caps.push("podman");
  }
  if (worker.capabilities?.docker) {
    caps.push("docker");
  }
  if (worker.capabilities?.fuzz) {
    caps.push("fuzz");
  }
  return caps;
}

function ownerBudgetName(applies: WorkerOwnerBudget | undefined): OwnerBudgetName | null {
  switch (applies) {
    case WorkerOwnerBudget.AWAY:
      return "away";
    case WorkerOwnerBudget.PRESENT:
      return "present";
    case WorkerOwnerBudget.SUSPENDED:
      return "suspended";
    default:
      return null;
  }
}

export function workerView(worker: Worker): WorkerView {
  return {
    id: worker.id.toString(),
    name: worker.name,
    status: workerStatusName(worker.status),
    gate:
      worker.gate === undefined
        ? null
        : {
            kind: workerGateKindName(worker.gate.kind),
            reason: worker.gate.reason,
            since: iso(worker.gate.since),
          },
    headroom:
      worker.headroom === undefined
        ? null
        : {
            coresFreeMillicores: worker.headroom.coresFreeMillicores ?? null,
            memoryAvailableMib: worker.headroom.memoryAvailableMib ?? null,
            rootDiskFreeMib:
              worker.headroom.rootDiskFreeMib === undefined
                ? null
                : worker.headroom.rootDiskFreeMib.toString(),
            nixStoreDiskFreeMib:
              worker.headroom.nixStoreDiskFreeMib === undefined
                ? null
                : worker.headroom.nixStoreDiskFreeMib.toString(),
            ownerActive: worker.headroom.ownerActive ?? null,
            reportedAt: iso(worker.headroom.reportedAt),
            stale: worker.headroom.stale,
          },
    budgetLeasing: worker.budgetLeasing,
    budget:
      worker.budget === undefined
        ? null
        : {
            coresMillicores: worker.budget.coresMillicores,
            memoryMib: worker.budget.memoryMib,
            maxJobs: worker.budget.maxJobs ?? 0,
            memoryFloorMib: worker.budget.memoryFloorMib ?? 0,
          },
    budgetReservation:
      worker.budgetReservation === undefined
        ? null
        : {
            jobId: worker.budgetReservation.jobId.toString(),
            skips: worker.budgetReservation.skips,
          },
    supportsBudgetLeasing: worker.supportsBudgetLeasing,
    ownerBudget: ownerBudgetName(worker.ownerBudget),
    budgetLimit:
      worker.budgetLimit === undefined
        ? null
        : {
            coresMillicores: worker.budgetLimit.coresMillicores,
            memoryMib: worker.budgetLimit.memoryMib,
          },
    nixDaemonMemory:
      worker.nixDaemonMemory === undefined
        ? null
        : {
            limitMib: worker.nixDaemonMemory.limitMib,
            roomMib: worker.nixDaemonMemory.roomMib,
          },
    codeRule: codeRuleView(worker),
    os: enumName(WorkerOs, worker.os),
    arch: enumName(WorkerArch, worker.arch),
    cpuCores: worker.hardware?.cpuCores ?? 0,
    memoryMib: worker.hardware?.memoryMib ?? 0,
    diskFreeMib: (worker.hardware?.diskFreeMib ?? 0n).toString(),
    capabilities: workerCapabilities(worker),
    batchLane: workerBatchLaneView(worker),
    labels: worker.labels,
    maxConcurrency: worker.maxConcurrency,
    blockedCiSlots: worker.blockedCiSlots,
    blockedCiSlotsBy: worker.blockedCiSlotsBy ?? null,
    paused: worker.paused,
    acceptingWork: worker.acceptingWork,
    fallback: worker.fallback,
    lastHeartbeatAt: iso(worker.lastHeartbeatAt),
    revokedAt: iso(worker.revokedAt),
  };
}

export function cacheMachineView(machine: RegisteredCacheMachine): CacheMachineView {
  const registeredAt = iso(machine.registeredAt);
  invariant(registeredAt !== null, `Cache machine ${machine.id} has no registration time`);
  return {
    id: machine.id.toString(),
    name: machine.name,
    publicKey: machine.publicKey,
    keyName: parseMachineKey(machine.publicKey).keyName,
    registeredAt,
    revokedAt: iso(machine.revokedAt),
  };
}

export function cacheMachineInventoryView(
  response: ListCacheMachinesResponse,
): CacheMachineInventoryView {
  invariant(
    response.machines.length <= response.machinesMax,
    "ListCacheMachines returned more machines than its maximum",
  );
  return {
    machines: response.machines.map(cacheMachineView),
    machinesMax: response.machinesMax,
    usedBytes: response.machineBytesUsed.toString(),
    maxBytes: response.machineBytesMax.toString(),
  };
}

export type ProjectSummary = {
  slug: string;
  mode: ProjectModeName;
  holdBotPullRequests: boolean;
};

export function mapProjectSummaries(
  projects: readonly Pick<Project, "id" | "slug" | "mode" | "holdBotPullRequests">[],
): Record<string, ProjectSummary> {
  invariant(projects.length <= PROJECTS_LIMIT, "ListProjects exceeded its requested limit");
  const summaries: Record<string, ProjectSummary> = {};
  for (const project of projects) {
    const id = project.id.toString();
    invariant(!Object.hasOwn(summaries, id), `ListProjects repeated project #${id}`);
    summaries[id] = {
      slug: project.slug,
      mode: projectMode(project.mode),
      holdBotPullRequests: project.holdBotPullRequests,
    };
  }
  return summaries;
}

function insightMetricName(metric: InsightMetric): InsightMetricName {
  switch (metric) {
    case InsightMetric.RUN_DURATION_P50:
      return "run_duration_p50";
    case InsightMetric.RUN_DURATION_P95:
      return "run_duration_p95";
    case InsightMetric.JOB_DURATION_P50:
      return "job_duration_p50";
    case InsightMetric.JOB_DURATION_P95:
      return "job_duration_p95";
    case InsightMetric.QUEUE_WAIT_P50:
      return "queue_wait_p50";
    case InsightMetric.QUEUE_WAIT_P95:
      return "queue_wait_p95";
    case InsightMetric.WORKER_UTILISATION:
      return "worker_utilisation";
    case InsightMetric.FAILURE_RATE:
      return "failure_rate";
    case InsightMetric.INFRA_FAILURE_RATE:
      return "infra_failure_rate";
    case InsightMetric.CODE_FAILURE_RATE:
      return "code_failure_rate";
    case InsightMetric.FLAKY_RATE:
      return "flaky_rate";
    case InsightMetric.MUTATION_CLUSTER_SURVIVORS:
      return "mutation_cluster_survivors";
    default:
      throw new Error(`unexpected InsightMetric enum value: ${String(metric)}`);
  }
}

function insightScopeView(scope: Insight["scope"]): InsightScopeView {
  switch (scope?.scope.oneofKind) {
    case "project":
      return { kind: "project" };
    case "checkName":
      return { kind: "check", name: scope.scope.checkName };
    case "machineName":
      return { kind: "machine", name: scope.scope.machineName };
    default:
      throw new Error(`insight response missing valid scope (${String(scope?.scope.oneofKind)})`);
  }
}

function insightLifecycleView(lifecycle: Insight["lifecycle"]): InsightLifecycleView {
  switch (lifecycle.oneofKind) {
    case "open":
      return {
        state: "open",
        githubIssueNumber: lifecycle.open.githubIssueNumber ?? null,
      };
    case "tracking":
      return {
        state: "tracking",
        githubIssueNumber: lifecycle.tracking.githubIssueNumber,
        trackingStartedAt: requireIso(
          lifecycle.tracking.trackingStartedAt,
          "tracking_started_at",
          missingInsightTimestamp,
        ),
      };
    case "improved":
    case "noChange":
    case "worse": {
      const resolved =
        lifecycle.oneofKind === "improved"
          ? lifecycle.improved
          : lifecycle.oneofKind === "noChange"
            ? lifecycle.noChange
            : lifecycle.worse;
      const state =
        lifecycle.oneofKind === "improved"
          ? "improved"
          : lifecycle.oneofKind === "noChange"
            ? "no_change"
            : "worse";
      if (!resolved.evaluation) {
        throw new Error(`resolved insight (${state}) missing evaluation payload`);
      }
      return {
        state,
        githubIssueNumber: resolved.githubIssueNumber,
        trackingStartedAt: requireIso(
          resolved.trackingStartedAt,
          "tracking_started_at",
          missingInsightTimestamp,
        ),
        evaluation: {
          resultValue: resolved.evaluation.resultValue,
          windowStart: requireIso(
            resolved.evaluation.windowStart,
            "evaluation.window_start",
            missingInsightTimestamp,
          ),
          windowEnd: requireIso(
            resolved.evaluation.windowEnd,
            "evaluation.window_end",
            missingInsightTimestamp,
          ),
          sampleCount: resolved.evaluation.sampleCount,
          evaluatedAt: requireIso(
            resolved.evaluation.evaluatedAt,
            "evaluation.evaluated_at",
            missingInsightTimestamp,
          ),
        },
      };
    }
    default:
      throw new Error("insight response missing lifecycle oneof");
  }
}

function insightSignalKindName(kind: InsightSignalKind): InsightSignalKindName {
  switch (kind) {
    case InsightSignalKind.FUZZ:
      return "fuzz";
    case InsightSignalKind.MUTATION:
      return "mutation";
    case InsightSignalKind.LOGS:
      return "logs";
    case InsightSignalKind.METRICS:
      return "metrics";
    case InsightSignalKind.TRACES:
      return "traces";
    case InsightSignalKind.CI:
      return "ci";
    default:
      throw new Error(`unexpected InsightSignalKind enum value: ${String(kind)}`);
  }
}

function listedInsightView(insight: Insight): ListedInsightView {
  return {
    id: insight.id.toString(),
    projectId: insight.projectId.toString(),
    signalKind: insightSignalKindName(insight.signalKind),
    title: insight.title,
    confidence: insight.confidence,
    rankScore: insight.rankScore,
    state: insightLifecycleView(insight.lifecycle).state,
  };
}

export function insightView(insight: Insight): InsightView {
  const lifecycle = insightLifecycleView(insight.lifecycle);
  return {
    id: insight.id.toString(),
    projectId: insight.projectId.toString(),
    metric: insightMetricName(insight.metric),
    scope: insightScopeView(insight.scope),
    title: insight.title,
    action: insight.action,
    baselineValue: insight.baselineValue,
    baselineWindowStart: iso(insight.baselineWindowStart),
    baselineWindowEnd: iso(insight.baselineWindowEnd),
    baselineSampleCount: insight.baselineSampleCount,
    thresholdRatio: insight.thresholdRatio,
    reflectWindowDays: insight.reflectWindowDays,
    reflectMinRuns: insight.reflectMinRuns,
    createdAt: iso(insight.createdAt),
    updatedAt: iso(insight.updatedAt),
    ...lifecycle,
  };
}

export function projectPerformanceView(
  response: GetProjectPerformanceResponse,
): ProjectPerformanceView {
  const project = response.project;
  const summary = response.summary;
  return {
    project: {
      id: (project?.id ?? 0n).toString(),
      slug: project?.slug ?? "",
      repository: project ? `${project.githubOwner}/${project.githubRepo}` : "",
    },
    windowStart: iso(response.windowStart),
    windowEnd: iso(response.windowEnd),
    summary: {
      totalRuns: summary?.totalRuns ?? 0,
      runP50Seconds: summary?.runP50Seconds ?? null,
      runP95Seconds: summary?.runP95Seconds ?? null,
      queueWaitP50Seconds: summary?.queueWaitP50Seconds ?? null,
      queueWaitP95Seconds: summary?.queueWaitP95Seconds ?? null,
      totalTerminalJobs: summary?.totalTerminalJobs ?? 0,
      infraFailures: summary?.infraFailures ?? 0,
      codeFailures: summary?.codeFailures ?? 0,
      infraFailureRate: summary?.infraFailureRate ?? 0,
      codeFailureRate: summary?.codeFailureRate ?? 0,
      flakyPairs: summary?.flakyPairs ?? 0,
      evaluatedPairs: summary?.evaluatedPairs ?? 0,
      flakyRate: summary?.flakyRate ?? 0,
    },
    runDurationDaily: response.runDurationDaily.map((d) => ({
      date: d.date,
      sampleCount: d.sampleCount,
      p50Seconds: d.p50Seconds ?? null,
      p95Seconds: d.p95Seconds ?? null,
    })),
    pushToResult: response.pushToResult.map((series) => ({
      sender: runSenderName(series.sender),
      daily: series.daily.map((d) => ({
        date: d.date,
        sampleCount: d.sampleCount,
        resultP50Seconds: d.resultP50Seconds ?? null,
        resultP95Seconds: d.resultP95Seconds ?? null,
        waitingP50Seconds: d.waitingP50Seconds ?? null,
        runningP50Seconds: d.runningP50Seconds ?? null,
      })),
    })),
    checkDurationSeries: response.checkDurationSeries.map((c) => ({
      checkName: c.checkName,
      sampleCount: c.sampleCount,
      p50Seconds: c.p50Seconds ?? null,
      p95Seconds: c.p95Seconds ?? null,
      infraFailures: c.infraFailures,
      codeFailures: c.codeFailures,
      evaluatedCommits: c.evaluatedCommits,
      flakyCommits: c.flakyCommits,
      daily: c.daily.map((d) => ({
        date: d.date,
        sampleCount: d.sampleCount,
        p50Seconds: d.p50Seconds ?? null,
        p95Seconds: d.p95Seconds ?? null,
      })),
    })),
    queueWaitDaily: response.queueWaitDaily.map((d) => ({
      date: d.date,
      sampleCount: d.sampleCount,
      p50Seconds: d.p50Seconds ?? null,
      p95Seconds: d.p95Seconds ?? null,
    })),
    workerUtilisation: response.workerUtilisation.map((w) => ({
      workerId: w.workerId.toString(),
      workerName: w.workerName,
      status: workerStatusName(w.status),
      maxConcurrency: w.maxConcurrency,
      totalBusySeconds: w.totalBusySeconds,
      overallUtilisation: w.overallUtilisation,
      daily: w.daily.map((d) => ({
        date: d.date,
        busySeconds: d.busySeconds,
        capacitySeconds: d.capacitySeconds,
        utilisation: d.utilisation,
      })),
    })),
    failureRateDaily: response.failureRateDaily.map((d) => ({
      date: d.date,
      totalJobs: d.totalJobs,
      succeededJobs: d.succeededJobs,
      infraFailures: d.infraFailures,
      codeFailures: d.codeFailures,
      infraFailureRate: d.infraFailureRate,
      codeFailureRate: d.codeFailureRate,
    })),
    flakyRateDaily: response.flakyRateDaily.map((d) => ({
      date: d.date,
      evaluatedPairs: d.evaluatedPairs,
      flakyPairs: d.flakyPairs,
      flakyRate: d.flakyRate,
    })),
    flakyChecks: response.flakyChecks.map((item) => ({
      checkName: item.checkName,
      evaluatedCommits: item.evaluatedCommits,
      flakyCommits: item.flakyCommits,
      flakyRate: item.flakyRate,
    })),
    insights: response.insights.map(insightView),
  };
}

export async function getProjectPerformance(
  sessionToken: string,
  projectId: bigint,
  windowDays: number,
): Promise<ProjectPerformanceView> {
  const client = control();
  const response = await unary(
    client,
    client.getProjectPerformance,
    {
      projectId,
      windowDays,
    },
    { metadata: authMetadata(sessionToken) },
  );
  return projectPerformanceView(response);
}

function failureTrendRuns(runs: FailureTrendRunsName): FailureTrendRuns {
  switch (runs) {
    case "all":
      return FailureTrendRuns.ALL;
    case "main":
      return FailureTrendRuns.DEFAULT_BRANCH;
    case "pull_requests":
      return FailureTrendRuns.PULL_REQUESTS;
  }
}

function failureTrendDay(day: FailureTrendDay): FailureTrendDayView {
  const failedRuns: FailureTrendDayView["failedRuns"] = {};
  for (const { cause, runs } of day.failedRuns) {
    const name = failureCauseName(cause);
    if (name === null) {
      throw new InvalidResponseError("GetFailureTrend returned failed runs without a cause.");
    }
    failedRuns[name] = runs;
  }
  return { date: day.date, finishedRuns: day.finishedRuns, failedRuns };
}

export async function getFailureTrend(
  sessionToken: string,
  projectId: bigint | undefined,
  runs: FailureTrendRunsName,
  windowDays: number,
): Promise<FailureTrendDayView[]> {
  const client = control();
  const response = await unary(
    client,
    client.getFailureTrend,
    {
      projectId,
      runs: failureTrendRuns(runs),
      windowDays,
    },
    { metadata: authMetadata(sessionToken) },
  );
  return response.days.map(failureTrendDay);
}

function insightMetricInput(metric: InsightMetricName): InsightMetricInput {
  switch (metric) {
    case "run_duration_p50":
      return { metric: { oneofKind: "runDurationP50", runDurationP50: {} } };
    case "run_duration_p95":
      return { metric: { oneofKind: "runDurationP95", runDurationP95: {} } };
    case "job_duration_p50":
      return { metric: { oneofKind: "jobDurationP50", jobDurationP50: {} } };
    case "job_duration_p95":
      return { metric: { oneofKind: "jobDurationP95", jobDurationP95: {} } };
    case "queue_wait_p50":
      return { metric: { oneofKind: "queueWaitP50", queueWaitP50: {} } };
    case "queue_wait_p95":
      return { metric: { oneofKind: "queueWaitP95", queueWaitP95: {} } };
    case "worker_utilisation":
      return { metric: { oneofKind: "workerUtilisation", workerUtilisation: {} } };
    case "failure_rate":
      return { metric: { oneofKind: "failureRate", failureRate: {} } };
    case "infra_failure_rate":
      return { metric: { oneofKind: "infraFailureRate", infraFailureRate: {} } };
    case "code_failure_rate":
      return { metric: { oneofKind: "codeFailureRate", codeFailureRate: {} } };
    case "flaky_rate":
      return { metric: { oneofKind: "flakyRate", flakyRate: {} } };
    case "mutation_cluster_survivors":
      return { metric: { oneofKind: "mutationClusterSurvivors", mutationClusterSurvivors: {} } };
  }
}

function insightScopeInput(scope: InsightScopeView): InsightScope {
  switch (scope.kind) {
    case "project":
      return { scope: { oneofKind: "project", project: {} } };
    case "check":
      return { scope: { oneofKind: "checkName", checkName: scope.name } };
    case "machine":
      return { scope: { oneofKind: "machineName", machineName: scope.name } };
  }
}

export type CreateInsightParams = InsightTarget & {
  projectSlug: string;
  title: string;
  action: string;
  githubIssueNumber?: number;
  baselineDays?: number;
  thresholdRatio?: number;
  reflectWindowDays?: number;
  reflectMinRuns?: number;
};

export async function createInsight(
  sessionToken: string,
  params: CreateInsightParams,
): Promise<InsightView> {
  const client = control();
  const response = await unary(
    client,
    client.createInsight,
    {
      projectSlug: params.projectSlug,
      metric: insightMetricInput(params.metric),
      scope: insightScopeInput(params.scope),
      title: params.title,
      action: params.action,
      githubIssueNumber: params.githubIssueNumber,
      baselineDays: params.baselineDays,
      thresholdRatio: params.thresholdRatio,
      reflectWindowDays: params.reflectWindowDays,
      reflectMinRuns: params.reflectMinRuns,
    },
    { metadata: authMetadata(sessionToken) },
  );
  if (!response.insight) {
    throw new Error("CreateInsight response missing insight payload");
  }
  return insightView(response.insight);
}

export async function listInsights(
  sessionToken: string,
  limit: number,
): Promise<ListedInsightView[]> {
  const client = control();
  const response = await unary(
    client,
    client.listInsights,
    { limit },
    { metadata: authMetadata(sessionToken) },
  );
  return response.insights.map(listedInsightView);
}

export async function sweepInsights(
  sessionToken: string,
): Promise<{ created: number; updated: number }> {
  const client = control();
  const { created, updated } = await unary(
    client,
    client.sweepInsights,
    {},
    { metadata: authMetadata(sessionToken), timeoutMs: SWEEP_TIMEOUT_MS },
  );
  return { created, updated };
}

function projectSecretMetaView(secret: ProjectSecretMeta): ProjectSecretMetaView {
  if (secret.id <= 0n) {
    throw new InvalidResponseError(
      `ProjectSecretMeta.id must be positive, got ${secret.id.toString()}`,
    );
  }
  if (secret.projectId <= 0n) {
    throw new InvalidResponseError(
      `ProjectSecretMeta.projectId must be positive, got ${secret.projectId.toString()}`,
    );
  }
  const nameCheck = validateSecretName(secret.name);
  if (!nameCheck.ok || nameCheck.value !== secret.name) {
    throw new InvalidResponseError(`ProjectSecretMeta.name is invalid: ${secret.name}`);
  }
  const branchCheck = validateBranchPattern(secret.branchPattern);
  if (!branchCheck.ok || branchCheck.value !== secret.branchPattern) {
    throw new InvalidResponseError(
      `ProjectSecretMeta.branchPattern is invalid: ${secret.branchPattern}`,
    );
  }
  const createdAt = iso(secret.createdAt);
  if (createdAt === null) {
    throw new InvalidResponseError("ProjectSecretMeta.createdAt is required");
  }
  const updatedAt = iso(secret.updatedAt);
  if (updatedAt === null) {
    throw new InvalidResponseError("ProjectSecretMeta.updatedAt is required");
  }
  if (Date.parse(updatedAt) < Date.parse(createdAt)) {
    throw new InvalidResponseError("ProjectSecretMeta.updatedAt precedes createdAt");
  }
  return {
    id: secret.id.toString(),
    projectId: secret.projectId.toString(),
    name: nameCheck.value,
    branchPattern: branchCheck.value,
    createdAt,
    updatedAt,
  };
}

export async function getProjectIdBySlug(token: string, slug: string): Promise<bigint> {
  invariant(slug.trim().length > 0, "getProjectIdBySlug requires a non-empty slug");
  const client = projects();
  const response = await unary(
    client,
    client.getProject,
    {
      lookup: { oneofKind: "slug", slug },
    },
    { metadata: authMetadata(token) },
  );
  if (!response.project) {
    throw new InvalidResponseError("GetProject response missing project");
  }
  if (response.project.id <= 0n) {
    throw new InvalidResponseError(
      `GetProject returned non-positive project id ${response.project.id.toString()}`,
    );
  }
  if (response.project.slug !== slug) {
    throw new InvalidResponseError(
      `GetProject returned unexpected slug ${response.project.slug} for ${slug}`,
    );
  }
  return response.project.id;
}

export async function listProjectSecrets(
  token: string,
  projectId: bigint,
): Promise<ProjectSecretMetaView[]> {
  invariant(projectId > 0n, "listProjectSecrets requires a positive projectId");
  const client = control();
  const response = await unary(
    client,
    client.listProjectSecrets,
    { projectId },
    { metadata: authMetadata(token) },
  );
  if (response.secrets.length > SECRETS_PER_PROJECT_MAX) {
    throw new InvalidResponseError(
      `ListProjectSecrets returned ${response.secrets.length} secrets, exceeding ` +
        `${SECRETS_PER_PROJECT_MAX}`,
    );
  }
  const seenIds = new Set<string>();
  const views: ProjectSecretMetaView[] = [];
  for (const secret of response.secrets) {
    if (secret.projectId !== projectId) {
      throw new InvalidResponseError(
        `ListProjectSecrets returned secret ${secret.id.toString()} for unexpected project ` +
          `${secret.projectId.toString()}`,
      );
    }
    const view = projectSecretMetaView(secret);
    if (seenIds.has(view.id)) {
      throw new InvalidResponseError(`ListProjectSecrets returned duplicate secret id ${view.id}`);
    }
    seenIds.add(view.id);
    views.push(view);
  }
  return views;
}

export async function saveProjectSecret(
  token: string,
  params: {
    target: { mode: "create" } | { mode: "rotate"; secretId: bigint };
    projectId: bigint;
    name: string;
    branchPattern: string;
    plaintextValue: Uint8Array;
  },
): Promise<ProjectSecretMetaView> {
  invariant(params.projectId > 0n, "saveProjectSecret requires a positive projectId");
  const nameCheck = validateSecretName(params.name);
  invariant(
    nameCheck.ok && nameCheck.value === params.name,
    "saveProjectSecret requires a valid secret name",
  );
  const branchCheck = validateBranchPattern(params.branchPattern);
  invariant(
    branchCheck.ok && branchCheck.value === params.branchPattern,
    "saveProjectSecret requires a valid branch pattern",
  );
  invariant(
    params.plaintextValue.length >= 1 &&
      params.plaintextValue.length <= PROJECT_SECRET_PLAINTEXT_BYTES_MAX,
    "saveProjectSecret requires plaintext within 1..=65536 bytes",
  );
  const { target } = params;
  const client = control();
  const response = await unary(
    client,
    client.saveProjectSecret,
    {
      secret: {
        projectId: params.projectId,
        name: params.name,
        branchPattern: params.branchPattern,
        plaintextValue: params.plaintextValue,
      },
      mode:
        target.mode === "create"
          ? { oneofKind: "create", create: {} }
          : { oneofKind: "rotateId", rotateId: target.secretId },
    },
    { metadata: authMetadata(token) },
  );
  if (!response.secret) {
    throw new InvalidResponseError("SaveProjectSecret response missing secret metadata");
  }
  const view = projectSecretMetaView(response.secret);
  if (
    response.secret.projectId !== params.projectId ||
    (target.mode === "rotate" && response.secret.id !== target.secretId) ||
    view.name !== params.name ||
    view.branchPattern !== params.branchPattern
  ) {
    throw new InvalidResponseError("SaveProjectSecret response metadata does not match request");
  }
  return view;
}

export async function deleteProjectSecret(
  token: string,
  params: {
    projectId: bigint;
    secretId: bigint;
  },
): Promise<void> {
  invariant(params.projectId > 0n, "deleteProjectSecret requires a positive projectId");
  invariant(params.secretId > 0n, "deleteProjectSecret requires a positive secretId");
  const client = control();
  await unary(
    client,
    client.deleteProjectSecret,
    {
      projectId: params.projectId,
      secretId: params.secretId,
    },
    { metadata: authMetadata(token) },
  );
}

const NOTIFICATION_TIMEOUT_MS = 15_000;

function notificationChannelKindView(kind: NotificationChannelKind): NotificationChannelKindView {
  switch (kind) {
    case NotificationChannelKind.TELEGRAM:
      return "telegram";
    case NotificationChannelKind.WEBHOOK:
      return "webhook";
    default:
      throw new InvalidResponseError(`Unknown NotificationChannelKind: ${kind}`);
  }
}

function notificationDeliveryStatusView(
  status: NotificationDeliveryStatus | undefined,
): NotificationDeliveryStatusView | null {
  if (status === undefined || status === NotificationDeliveryStatus.UNSPECIFIED) {
    return null;
  }
  switch (status) {
    case NotificationDeliveryStatus.SUCCEEDED:
      return "succeeded";
    case NotificationDeliveryStatus.FAILED:
      return "failed";
    default:
      throw new InvalidResponseError(`Unknown NotificationDeliveryStatus: ${status}`);
  }
}

function triggerEventToProto(event: TriggerEventFilterView): RunTriggerEvent {
  switch (event) {
    case "push":
      return RunTriggerEvent.PUSH;
    case "pull_request":
      return RunTriggerEvent.PULL_REQUEST;
    case "schedule":
      return RunTriggerEvent.SCHEDULE;
    case "idle":
      return RunTriggerEvent.IDLE;
    case "manual":
      return RunTriggerEvent.MANUAL;
  }
}

function triggerEventFromProto(event: RunTriggerEvent): TriggerEventFilterView {
  switch (event) {
    case RunTriggerEvent.PUSH:
      return "push";
    case RunTriggerEvent.PULL_REQUEST:
      return "pull_request";
    case RunTriggerEvent.SCHEDULE:
      return "schedule";
    case RunTriggerEvent.IDLE:
      return "idle";
    case RunTriggerEvent.MANUAL:
      return "manual";
    default:
      throw new InvalidResponseError(`Unknown RunTriggerEvent: ${event}`);
  }
}

function notificationChannelView(
  channel: ProjectNotificationChannelMeta,
): ProjectNotificationChannelView {
  return {
    id: channel.id.toString(),
    projectId: channel.projectId.toString(),
    name: channel.name,
    kind: notificationChannelKindView(channel.kind),
    targetPreview: channel.targetPreview,
    telegramChatId: channel.telegramChatId ?? null,
    hasSigningSecret: channel.hasSigningSecret,
    enabled: channel.enabled,
    notifyOnFailure: channel.notifyOnFailure,
    notifyOnRecovery: channel.notifyOnRecovery,
    notifyOnFuzzCrash: channel.notifyOnFuzzCrash,
    branchPattern: channel.branchPattern ?? null,
    triggerEvents: channel.triggerEvents.map((event) => triggerEventFromProto(event)),
    lastDeliveryAt: iso(channel.lastDeliveryAt),
    lastDeliveryStatus: notificationDeliveryStatusView(channel.lastDeliveryStatus),
    lastDeliveryHttpStatus: channel.lastDeliveryHttpStatus ?? null,
    lastDeliveryError: channel.lastDeliveryError ?? null,
    createdAt: requireIso(channel.createdAt, "created_at", missingNotificationChannelTimestamp),
    updatedAt: requireIso(channel.updatedAt, "updated_at", missingNotificationChannelTimestamp),
  };
}

export async function listProjectNotificationChannels(
  token: string,
  projectId: bigint,
): Promise<ProjectNotificationChannelView[]> {
  invariant(projectId > 0n, "listProjectNotificationChannels requires a positive projectId");
  const client = control();
  const response = await unary(
    client,
    client.listNotifyChannels,
    { projectId },
    { metadata: authMetadata(token) },
  );
  if (response.channels.length > NOTIFICATION_CHANNELS_PER_PROJECT_MAX) {
    throw new InvalidResponseError(
      `ListNotifyChannels returned ${response.channels.length} channels, exceeding ` +
        `${NOTIFICATION_CHANNELS_PER_PROJECT_MAX}`,
    );
  }
  return response.channels.map((channel) => notificationChannelView(channel));
}

export async function createProjectNotificationChannel(
  token: string,
  params: {
    projectId: bigint;
    name: string;
    target:
      | { kind: "telegram"; botToken: string; chatId: string }
      | { kind: "webhook"; url: string; signingSecret: Uint8Array | null };
    enabled: boolean;
    notifyOnFailure: boolean;
    notifyOnRecovery: boolean;
    notifyOnFuzzCrash: boolean;
    branchPattern: string | null;
    triggerEvents: TriggerEventFilterView[];
  },
): Promise<ProjectNotificationChannelView> {
  invariant(
    params.projectId > 0n,
    "createProjectNotificationChannel requires a positive projectId",
  );
  const client = control();
  const response = await unary(
    client,
    client.createNotifyChannel,
    {
      projectId: params.projectId,
      name: params.name,
      target:
        params.target.kind === "telegram"
          ? {
              oneofKind: "telegram",
              telegram: {
                botToken: params.target.botToken,
                chatId: params.target.chatId,
              },
            }
          : {
              oneofKind: "webhook",
              webhook: {
                url: params.target.url,
                signingSecret: params.target.signingSecret ?? undefined,
              },
            },
      enabled: params.enabled,
      notifyOnFailure: params.notifyOnFailure,
      notifyOnRecovery: params.notifyOnRecovery,
      notifyOnFuzzCrash: params.notifyOnFuzzCrash,
      branchPattern: params.branchPattern ?? undefined,
      triggerEvents: params.triggerEvents.map((event) => triggerEventToProto(event)),
    },
    { metadata: authMetadata(token), timeoutMs: NOTIFICATION_TIMEOUT_MS },
  );
  if (!response.channel) {
    throw new InvalidResponseError("CreateNotifyChannel response missing channel metadata");
  }
  return notificationChannelView(response.channel);
}

export async function updateProjectNotificationChannel(
  token: string,
  params: {
    projectId: bigint;
    channelId: bigint;
    name: string;
    rotateTarget?: string;
    telegramChatId?: string;
    replaceSigningSecret?: Uint8Array;
    clearSigningSecret: boolean;
    enabled: boolean;
    notifyOnFailure: boolean;
    notifyOnRecovery: boolean;
    notifyOnFuzzCrash: boolean;
    branchPattern: string | null;
    triggerEvents: TriggerEventFilterView[];
  },
): Promise<ProjectNotificationChannelView> {
  invariant(
    params.projectId > 0n,
    "updateProjectNotificationChannel requires a positive projectId",
  );
  invariant(
    params.channelId > 0n,
    "updateProjectNotificationChannel requires a positive channelId",
  );
  const client = control();
  const response = await unary(
    client,
    client.updateNotifyChannel,
    {
      projectId: params.projectId,
      channelId: params.channelId,
      name: params.name,
      rotateTarget: params.rotateTarget,
      telegramChatId: params.telegramChatId,
      replaceSigningSecret: params.replaceSigningSecret,
      clearSigningSecret: params.clearSigningSecret,
      enabled: params.enabled,
      notifyOnFailure: params.notifyOnFailure,
      notifyOnRecovery: params.notifyOnRecovery,
      notifyOnFuzzCrash: params.notifyOnFuzzCrash,
      branchPattern: params.branchPattern ?? undefined,
      triggerEvents: params.triggerEvents.map((event) => triggerEventToProto(event)),
    },
    { metadata: authMetadata(token), timeoutMs: NOTIFICATION_TIMEOUT_MS },
  );
  if (!response.channel) {
    throw new InvalidResponseError("UpdateNotifyChannel response missing channel metadata");
  }
  return notificationChannelView(response.channel);
}

export async function deleteProjectNotificationChannel(
  token: string,
  params: {
    projectId: bigint;
    channelId: bigint;
  },
): Promise<void> {
  invariant(
    params.projectId > 0n,
    "deleteProjectNotificationChannel requires a positive projectId",
  );
  invariant(
    params.channelId > 0n,
    "deleteProjectNotificationChannel requires a positive channelId",
  );
  const client = control();
  await unary(
    client,
    client.deleteNotifyChannel,
    {
      projectId: params.projectId,
      channelId: params.channelId,
    },
    { metadata: authMetadata(token) },
  );
}

export async function testProjectNotificationChannel(
  token: string,
  params: {
    projectId: bigint;
    channelId: bigint;
  },
): Promise<TestDeliveryView> {
  invariant(params.projectId > 0n, "testProjectNotificationChannel requires a positive projectId");
  invariant(params.channelId > 0n, "testProjectNotificationChannel requires a positive channelId");
  const client = control();
  const response = await unary(
    client,
    client.testNotifyChannel,
    {
      projectId: params.projectId,
      channelId: params.channelId,
    },
    { metadata: authMetadata(token), timeoutMs: NOTIFICATION_TIMEOUT_MS },
  );
  return {
    delivered: response.delivered,
    httpStatus: response.httpStatus ?? null,
    error: response.error ?? null,
  };
}

function parseStepArtifactName(metadataJson: string): string | null {
  const metadata: unknown = JSON.parse(metadataJson);
  if (metadata === null || typeof metadata !== "object" || !("artifact_name" in metadata)) {
    return null;
  }
  return typeof metadata.artifact_name === "string" ? metadata.artifact_name : null;
}

function artifactSizeToNumber(sizeBytes: bigint): number {
  if (sizeBytes < 0n || sizeBytes > BigInt(Number.MAX_SAFE_INTEGER)) {
    throw new InvalidResponseError(`artifact size_bytes out of range: ${sizeBytes.toString()}`);
  }
  return Number(sizeBytes);
}

export async function listRunStepArtifacts(
  runPublicId: string,
  jobs: readonly JobView[],
  sessionToken: string,
): Promise<StepArtifactView[]> {
  const client = runs();
  const response = await unary(
    client,
    client.listArtifacts,
    {
      runPublicId,
      kind: { kind: { oneofKind: "stepArtifact", stepArtifact: {} } },
      unacknowledgedOnly: false,
    },
    { metadata: authMetadata(sessionToken) },
  );
  const jobsByPublicId = new Map<string, JobView>();
  for (const job of jobs) {
    if (job.publicId) {
      jobsByPublicId.set(job.publicId, job);
    }
  }
  return response.artifacts.map((artifact) => {
    const job = jobsByPublicId.get(artifact.jobPublicId) ?? null;
    const location = parseStepArtifactPath(artifact.relativePath);
    if (location === null) {
      throw new InvalidResponseError(`unexpected step artifact path: ${artifact.relativePath}`);
    }
    return {
      publicId: artifact.publicId,
      jobId: job?.id ?? null,
      jobPublicId: artifact.jobPublicId,
      jobName: job?.name ?? artifact.jobPublicId,
      attempt: location.attempt,
      displayPath: location.storedPath,
      artifactName: parseStepArtifactName(artifact.metadataJson),
      sizeBytes: artifactSizeToNumber(artifact.sizeBytes),
      createdAt: iso(artifact.createdAt),
    };
  });
}

function webhookDeliveryStatusName(status: WebhookDeliveryStatus): WebhookDeliveryStatusName {
  switch (status) {
    case WebhookDeliveryStatus.ACCEPTED:
      return "accepted";
    case WebhookDeliveryStatus.DEDUPLICATED:
      return "deduplicated";
    case WebhookDeliveryStatus.DUPLICATE:
      return "duplicate";
    case WebhookDeliveryStatus.IGNORED:
      return "ignored";
    case WebhookDeliveryStatus.REJECTED:
      return "rejected";
    case WebhookDeliveryStatus.BAD_REQUEST:
      return "bad_request";
    case WebhookDeliveryStatus.INVALID_SIGNATURE:
      return "invalid_signature";
    case WebhookDeliveryStatus.UNSPECIFIED:
      return "unknown";
  }
}

function protoWebhookDeliveryStatus(
  status: WebhookDeliveryStatusName | null | undefined,
): WebhookDeliveryStatus | undefined {
  switch (status) {
    case "accepted":
      return WebhookDeliveryStatus.ACCEPTED;
    case "deduplicated":
      return WebhookDeliveryStatus.DEDUPLICATED;
    case "duplicate":
      return WebhookDeliveryStatus.DUPLICATE;
    case "ignored":
      return WebhookDeliveryStatus.IGNORED;
    case "rejected":
      return WebhookDeliveryStatus.REJECTED;
    case "bad_request":
      return WebhookDeliveryStatus.BAD_REQUEST;
    case "invalid_signature":
      return WebhookDeliveryStatus.INVALID_SIGNATURE;
    default:
      return undefined;
  }
}

function webhookDeliveryView(delivery: WebhookDelivery): WebhookDeliveryView {
  if (!delivery.deliveryId) {
    throw new InvalidResponseError("WebhookDelivery.delivery_id must be non-empty");
  }
  return {
    deliveryId: delivery.deliveryId,
    eventName: delivery.eventName,
    receivedAt: iso(delivery.receivedAt),
    status: webhookDeliveryStatusName(delivery.status),
    reason: delivery.reason ?? null,
    httpStatus: delivery.httpStatus ?? null,
    projectId: delivery.projectId !== undefined ? delivery.projectId.toString() : null,
    githubRepoId: delivery.githubRepoId !== undefined ? delivery.githubRepoId.toString() : null,
    action: delivery.action ?? null,
    refName: delivery.refName ?? null,
    headSha: delivery.headSha ?? null,
    actor: delivery.actor ?? null,
    runId: delivery.runId !== undefined ? delivery.runId.toString() : null,
    deduplicatedRunId:
      delivery.deduplicatedRunId !== undefined ? delivery.deduplicatedRunId.toString() : null,
    jobId: delivery.jobId !== undefined ? delivery.jobId.toString() : null,
    replayedFromDeliveryId: delivery.replayedFromDeliveryId ?? null,
    payloadAvailable: delivery.payloadAvailable,
    payloadExpired: delivery.payloadExpired,
    payloadBytes: delivery.payloadBytes ?? null,
    payloadExpiresAt: iso(delivery.payloadExpiresAt),
  };
}

export interface WebhookDeliveryListFilters {
  status?: WebhookDeliveryStatusName | null;
  eventName?: string | null;
  limit?: number;
  beforeDeliveryId?: string | null;
}

export async function listProjectWebhookDeliveries(
  token: string,
  projectId: bigint,
  filters: WebhookDeliveryListFilters = {},
): Promise<{ deliveries: WebhookDeliveryView[]; nextBeforeDeliveryId: string | null }> {
  invariant(projectId > 0n, "listProjectWebhookDeliveries requires a positive projectId");
  const client = control();
  const response = await unary(
    client,
    client.listWebhookDeliveries,
    {
      scope: { oneofKind: "projectId", projectId },
      status: protoWebhookDeliveryStatus(filters.status),
      eventName: filters.eventName || undefined,
      limit: filters.limit ?? 50,
      beforeDeliveryId: filters.beforeDeliveryId || undefined,
    },
    { metadata: authMetadata(token) },
  );
  return {
    deliveries: response.deliveries.map(webhookDeliveryView),
    nextBeforeDeliveryId: response.nextBeforeDeliveryId ?? null,
  };
}

export async function listUnmatchedWebhookDeliveries(
  token: string,
  filters: WebhookDeliveryListFilters = {},
): Promise<{ deliveries: WebhookDeliveryView[]; nextBeforeDeliveryId: string | null }> {
  const client = control();
  const response = await unary(
    client,
    client.listWebhookDeliveries,
    {
      scope: { oneofKind: "unmatched", unmatched: {} },
      status: protoWebhookDeliveryStatus(filters.status),
      eventName: filters.eventName || undefined,
      limit: filters.limit ?? 50,
      beforeDeliveryId: filters.beforeDeliveryId || undefined,
    },
    { metadata: authMetadata(token) },
  );
  return {
    deliveries: response.deliveries.map(webhookDeliveryView),
    nextBeforeDeliveryId: response.nextBeforeDeliveryId ?? null,
  };
}

export async function getWebhookDelivery(
  token: string,
  deliveryId: string,
): Promise<WebhookDeliveryDetailView> {
  invariant(deliveryId.trim().length > 0, "getWebhookDelivery requires a deliveryId");
  const client = control();
  const response = await unary(
    client,
    client.getWebhookDelivery,
    { deliveryId },
    { metadata: authMetadata(token) },
  );
  if (!response.delivery) {
    throw new InvalidResponseError("GetWebhookDelivery response missing delivery");
  }
  return {
    delivery: webhookDeliveryView(response.delivery),
    payloadJson: response.payloadJson ?? null,
  };
}

export async function replayWebhookDelivery(
  token: string,
  deliveryId: string,
): Promise<WebhookDeliveryView> {
  invariant(deliveryId.trim().length > 0, "replayWebhookDelivery requires a deliveryId");
  const client = control();
  const response = await unary(
    client,
    client.replayWebhookDelivery,
    { deliveryId },
    { metadata: authMetadata(token) },
  );
  if (!response.delivery) {
    throw new InvalidResponseError("ReplayWebhookDelivery response missing delivery");
  }
  return webhookDeliveryView(response.delivery);
}
