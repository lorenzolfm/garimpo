import { env } from "$env/dynamic/private";
import type { WorkerStatusName, WorkerView } from "$lib/machines";
import type { LogChunkView, LogStreamName, JobView, RunView } from "$lib/runs";
import type { Job, JobLogChunk, Project, Run, Worker } from "$lib/proto/garimpo/v1/types";
import {
  JobKind,
  JobLogStream,
  JobState,
  RunCancelReason,
  RunState,
  RunTriggerEvent,
  WorkerArch,
  WorkerOs,
  WorkerStatus,
} from "$lib/proto/garimpo/v1/types";
import { Timestamp } from "$lib/proto/google/protobuf/timestamp";
import { control, unary } from "$lib/server/grpc";
import { status as GrpcStatus, type ServiceError } from "@grpc/grpc-js";

export const MANUAL_JOB_NAME = "flake-check";
export const PROJECTS_LIMIT = 200;
export const RUNS_LIMIT = 50;
export const WORKERS_LIMIT = 200;

const GITHUB_API = "https://api.github.com";
const GITHUB_TIMEOUT_MS = 10_000;
const DEV_RUN_ACTOR = "garimpo-ui";
const ID_PATTERN = /^[1-9][0-9]{0,18}$/;
const COMMIT_PATTERN = /^[0-9a-f]{40}$/;
const BRANCH_PATTERN = /^[A-Za-z0-9._/-]{1,200}$/;
const ACTOR_PATTERN = /^[A-Za-z0-9]([A-Za-z0-9-]{0,37}[A-Za-z0-9])?$/;
const INT64_MAX = 9_223_372_036_854_775_807n;

function iso(timestamp: Timestamp | undefined): string | null {
  return timestamp === undefined ? null : Timestamp.toDate(timestamp).toISOString();
}

function enumName(names: object, value: number): string {
  const name: unknown = (names as Record<number, unknown>)[value];
  return typeof name === "string" ? name.toLowerCase() : `unknown(${value})`;
}

export function runView(run: Run): RunView {
  return {
    id: run.id.toString(),
    projectId: run.projectId.toString(),
    trigger: enumName(RunTriggerEvent, run.triggerEvent),
    refName: run.refName,
    headSha: run.headSha,
    actor: run.actor,
    state: enumName(RunState, run.state),
    cancelReason:
      run.cancelReason === undefined ? null : enumName(RunCancelReason, run.cancelReason),
    createdAt: iso(run.createdAt),
    startedAt: iso(run.startedAt),
    finishedAt: iso(run.finishedAt),
  };
}

export function jobView(job: Job): JobView {
  return {
    id: job.id.toString(),
    name: job.name,
    kind: enumName(JobKind, job.kind),
    state: enumName(JobState, job.state),
    attempt: job.attempt,
    maxAttempts: job.maxAttempts,
    workerId: job.workerId === undefined ? null : job.workerId.toString(),
    exitCode: job.exitCode ?? null,
    summary: job.summaryMarkdown ?? null,
    leaseExpiresAt: iso(job.leaseExpiresAt),
    startedAt: iso(job.startedAt),
    finishedAt: iso(job.finishedAt),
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

export function isGrpcError(caught: unknown): caught is ServiceError {
  return (
    typeof caught === "object" &&
    caught !== null &&
    "code" in caught &&
    typeof (caught as { code: unknown }).code === "number" &&
    "details" in caught
  );
}

export function grpcCode(caught: unknown): GrpcStatus | null {
  return isGrpcError(caught) ? caught.code : null;
}

export function grpcProblem(caught: unknown): string {
  if (!isGrpcError(caught)) {
    return caught instanceof Error ? caught.message : "unexpected error";
  }
  if (caught.code === GrpcStatus.UNAVAILABLE) {
    return "garimpo is unreachable";
  }
  return caught.details.length > 0 ? caught.details : GrpcStatus[caught.code];
}

export function runActor(): string {
  const raw = env.GARIMPO_RUN_ACTOR;
  if (raw === undefined) {
    if (env.NODE_ENV === "production") {
      throw new Error("GARIMPO_RUN_ACTOR is required when NODE_ENV=production");
    }
    return DEV_RUN_ACTOR;
  }
  const actor = raw.trim();
  if (!ACTOR_PATTERN.test(actor) || actor.includes("--")) {
    throw new Error("GARIMPO_RUN_ACTOR must be a GitHub login");
  }
  return actor;
}

export function parseBranch(raw: string): string | null {
  const branch = raw.trim();
  if (
    !BRANCH_PATTERN.test(branch) ||
    branch.includes("..") ||
    branch.includes("//") ||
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

export async function resolveCommit(project: Project, branch: string): Promise<ResolvedCommit> {
  const url =
    `${GITHUB_API}/repos/${encodeURIComponent(project.githubOwner)}/` +
    `${encodeURIComponent(project.githubRepo)}/commits/${encodeURIComponent(branch)}`;
  const headers: Record<string, string> = {
    accept: "application/vnd.github.sha",
    "x-github-api-version": "2022-11-28",
    "user-agent": "garimpo-web",
  };
  const token = env.GARIMPO_GITHUB_TOKEN?.trim();
  if (token !== undefined && token.length > 0) {
    headers.authorization = `Bearer ${token}`;
  }
  let response: Response;
  try {
    response = await fetch(url, { headers, signal: AbortSignal.timeout(GITHUB_TIMEOUT_MS) });
  } catch (caught) {
    console.error("resolving a branch on GitHub failed:", caught);
    return { ok: false, problem: "GitHub is unreachable; paste a commit SHA instead." };
  }
  if (!response.ok) {
    const hint =
      response.status === 404 && token === undefined
        ? " If the repository is private, set GARIMPO_GITHUB_TOKEN or paste a commit SHA."
        : "";
    return {
      ok: false,
      problem:
        `GitHub answered ${response.status} for ` +
        `${project.githubOwner}/${project.githubRepo}@${branch}.${hint}`,
    };
  }
  const sha = parseCommit(await response.text());
  if (sha === null) {
    return { ok: false, problem: "GitHub did not answer with a commit SHA." };
  }
  return { ok: true, sha };
}

export async function listProjects(): Promise<Project[]> {
  const client = control();
  const response = await unary(client, client.listProjects, { limit: PROJECTS_LIMIT });
  return response.projects;
}

export async function listWorkers(): Promise<Worker[]> {
  const client = control();
  const response = await unary(client, client.listWorkers, { limit: WORKERS_LIMIT });
  return response.workers;
}

export type CreatePairingTokenInput = {
  machineName?: string;
  labels: string[];
  ttlSeconds?: number;
};

export type CreatedPairingToken = {
  tokenId: string;
  token: string;
  expiresAt: string | null;
};

export async function createPairingToken(
  input: CreatePairingTokenInput,
): Promise<CreatedPairingToken> {
  const client = control();
  const response = await unary(client, client.createPairingToken, {
    labels: input.labels,
    machineName: input.machineName,
    ttl:
      input.ttlSeconds === undefined ? undefined : { seconds: BigInt(input.ttlSeconds), nanos: 0 },
  });
  return {
    tokenId: response.tokenId.toString(),
    token: response.token,
    expiresAt: iso(response.expiresAt),
  };
}

export type UpdateWorkerInput = {
  workerId: bigint;
  paused?: boolean;
  maxConcurrency?: number;
  labels?: string[];
  drain?: boolean;
};

export async function updateWorker(input: UpdateWorkerInput): Promise<Worker> {
  const client = control();
  const response = await unary(client, client.updateWorker, {
    workerId: input.workerId,
    paused: input.paused,
    maxConcurrency: input.maxConcurrency,
    labels: input.labels === undefined ? undefined : { labels: input.labels },
    drain: input.drain,
  });
  if (response.worker === undefined) {
    throw new Error("UpdateWorker returned no worker.");
  }
  return response.worker;
}

export async function revokeWorker(workerId: bigint): Promise<Worker> {
  const client = control();
  const response = await unary(client, client.revokeWorker, { workerId });
  if (response.worker === undefined) {
    throw new Error("RevokeWorker returned no worker.");
  }
  return response.worker;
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
  if (worker.capabilities?.attic) {
    caps.push("attic");
  }
  return caps;
}

function workerStatusName(status: WorkerStatus): WorkerStatusName {
  switch (status) {
    case WorkerStatus.ONLINE:
      return "online";
    case WorkerStatus.OFFLINE:
      return "offline";
    case WorkerStatus.DRAINING:
      return "draining";
    case WorkerStatus.REVOKED:
      return "revoked";
    default:
      return "unknown";
  }
}

export function workerView(worker: Worker): WorkerView {
  return {
    id: worker.id.toString(),
    name: worker.name,
    status: workerStatusName(worker.status),
    os: enumName(WorkerOs, worker.os),
    arch: enumName(WorkerArch, worker.arch),
    cpuCores: worker.hardware?.cpuCores ?? 0,
    memoryMib: worker.hardware?.memoryMib ?? 0,
    diskFreeMib: (worker.hardware?.diskFreeMib ?? 0n).toString(),
    capabilities: workerCapabilities(worker),
    labels: worker.labels,
    maxConcurrency: worker.maxConcurrency,
    paused: worker.paused,
    acceptingWork: worker.acceptingWork,
    lastHeartbeatAt: iso(worker.lastHeartbeatAt),
    revokedAt: iso(worker.revokedAt),
  };
}

export async function projectSlugs(): Promise<Record<string, string>> {
  const slugs: Record<string, string> = {};
  for (const project of await listProjects()) {
    slugs[project.id.toString()] = project.slug;
  }
  return slugs;
}
