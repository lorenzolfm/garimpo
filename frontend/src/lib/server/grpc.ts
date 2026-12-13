import { env } from "$env/dynamic/private";
import { AdminServiceClient } from "$lib/proto/garimpo/admin/v1/admin.grpc-client";
import { ControlServiceClient } from "$lib/proto/garimpo/v1/control.grpc-client";
import type { FleetProject, FleetRun, Machine } from "$lib/proto/garimpo/v1/garimpo";
import { GarimpoServiceClient } from "$lib/proto/garimpo/v1/garimpo.grpc-client";
import type { Timestamp } from "$lib/proto/google/protobuf/timestamp";
import {
  type CallOptions,
  type ClientUnaryCall,
  Metadata,
  type ServiceError,
  credentials,
  status as grpcStatus,
} from "@grpc/grpc-js";

export const SESSION_COOKIE = "garimpo_session";

const CHANNEL_OPTIONS = {
  "grpc.keepalive_time_ms": 60_000,
  "grpc.keepalive_timeout_ms": 20_000,
  "grpc.keepalive_permit_without_calls": 1,
};

const TIMEOUT_MS_DEFAULT = 5_000;
const TIMEOUT_MS_MAX = 30_000;
const STATUS_CHECK_TIMEOUT_MS = 2_000;
const DEV_GARIMPO_GRPC_TARGET = "127.0.0.1:50051";
const DEV_GARIMPO_ADMIN_GRPC_TARGET = "127.0.0.1:50052";

export type BackendStatus =
  { state: "connected" } | { state: "error"; label: string; guidance: string };

export class EndpointConfigError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "EndpointConfigError";
  }
}

let ciClient: GarimpoServiceClient | undefined;
let controlClient: ControlServiceClient | undefined;
let adminClient: AdminServiceClient | undefined;

export interface MachineDto {
  id: string;
  name: string;
  os: string;
  arch: string;
  nixSystem: string;
  cpuCores: number;
  online: boolean;
  lastHeartbeatAtMs: number;
  createdAtMs: number;
}

export interface ProjectDto {
  id: string;
  name: string;
  repoUrl: string;
  defaultBranch: string;
  targetNixSystem: string;
  createdAtMs: number;
}

export interface RunDto {
  id: string;
  projectId: string;
  projectName: string;
  machineId: string;
  machineName: string;
  gitRef: string;
  jobType: string;
  targetNixSystem: string;
  status: string;
  exitCode: number | null;
  logTail: string;
  createdAtMs: number;
  startedAtMs: number | null;
  finishedAtMs: number | null;
}

export interface OverviewDto {
  serverTimeMs: number;
  machines: MachineDto[];
  projects: ProjectDto[];
  runs: RunDto[];
}

function parseEndpoint(name: string, raw: string | undefined, devDefault: string): string {
  if (raw === undefined) {
    if (env.NODE_ENV === "production") {
      throw new EndpointConfigError(`${name} is required when NODE_ENV=production`);
    }
    return devDefault;
  }
  const trimmed = raw.trim();
  if (trimmed.length === 0) {
    throw new EndpointConfigError(`${name} must not be empty`);
  }
  if (/\s/.test(trimmed)) {
    throw new EndpointConfigError(`${name} must not contain whitespace`);
  }
  if (/^https?:\/\//i.test(trimmed)) {
    throw new EndpointConfigError(`${name} must be a gRPC target (host:port), not an HTTP URL`);
  }
  return trimmed;
}

export function getPublicGrpcTarget(): string {
  return parseEndpoint("GARIMPO_GRPC_URL", env.GARIMPO_GRPC_URL, DEV_GARIMPO_GRPC_TARGET);
}

export function ci(): GarimpoServiceClient {
  if (!ciClient) {
    ciClient = new GarimpoServiceClient(
      getPublicGrpcTarget(),
      credentials.createInsecure(),
      CHANNEL_OPTIONS,
    );
  }
  return ciClient;
}

export function control(): ControlServiceClient {
  if (!controlClient) {
    controlClient = new ControlServiceClient(
      parseEndpoint("GARIMPO_GRPC_URL", env.GARIMPO_GRPC_URL, DEV_GARIMPO_GRPC_TARGET),
      credentials.createInsecure(),
      CHANNEL_OPTIONS,
    );
  }
  return controlClient;
}

export function admin(): AdminServiceClient {
  if (!adminClient) {
    adminClient = new AdminServiceClient(
      parseEndpoint(
        "GARIMPO_ADMIN_GRPC_URL",
        env.GARIMPO_ADMIN_GRPC_URL,
        DEV_GARIMPO_ADMIN_GRPC_TARGET,
      ),
      credentials.createInsecure(),
      CHANNEL_OPTIONS,
    );
  }
  return adminClient;
}

type UnaryMethod<Req, Res> = (
  req: Req,
  metadata: Metadata,
  options: CallOptions,
  callback: (err: ServiceError | null, res?: Res) => void,
) => ClientUnaryCall;

export function unary<Client, Req, Res>(
  client: Client,
  method: UnaryMethod<Req, Res>,
  request: Req,
  options: { metadata?: Metadata; timeoutMs?: number } = {},
): Promise<Res> {
  const metadata = options.metadata ?? new Metadata();
  const timeoutMs = options.timeoutMs ?? TIMEOUT_MS_DEFAULT;
  if (!Number.isInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > TIMEOUT_MS_MAX) {
    return Promise.reject(
      new RangeError(`gRPC timeoutMs must be an integer in 1..${TIMEOUT_MS_MAX}, got ${timeoutMs}`),
    );
  }
  const callOptions: CallOptions = { deadline: Date.now() + timeoutMs };
  return new Promise((resolve, reject) => {
    method.call(client, request, metadata, callOptions, (err, res) => {
      if (err) {
        reject(err);
      } else if (res === undefined) {
        reject(new Error("gRPC call returned no response"));
      } else {
        resolve(res);
      }
    });
  });
}

function bearerMetadata(sessionToken: string | undefined): Metadata {
  const metadata = new Metadata();
  if (sessionToken && sessionToken.trim().length > 0) {
    metadata.set("authorization", `Bearer ${sessionToken.trim()}`);
  }
  return metadata;
}

function timestampToMs(ts: Timestamp | undefined): number {
  if (!ts) return 0;
  return Number(ts.seconds) * 1000 + Math.floor(ts.nanos / 1_000_000);
}

function mapMachine(m: Machine): MachineDto {
  return {
    id: m.id,
    name: m.name,
    os: m.os,
    arch: m.arch,
    nixSystem: m.nixSystem,
    cpuCores: m.cpuCores,
    online: m.online,
    lastHeartbeatAtMs: timestampToMs(m.lastHeartbeatAt),
    createdAtMs: timestampToMs(m.createdAt),
  };
}

function mapProject(p: FleetProject): ProjectDto {
  return {
    id: p.id,
    name: p.name,
    repoUrl: p.repoUrl,
    defaultBranch: p.defaultBranch,
    targetNixSystem: p.targetNixSystem,
    createdAtMs: timestampToMs(p.createdAt),
  };
}

function mapRun(r: FleetRun): RunDto {
  return {
    id: r.id,
    projectId: r.projectId,
    projectName: r.projectName,
    machineId: r.machineId,
    machineName: r.machineName,
    gitRef: r.gitRef,
    jobType: r.jobType,
    targetNixSystem: r.targetNixSystem,
    status: r.status,
    exitCode: r.exitCode ?? null,
    logTail: r.logTail,
    createdAtMs: timestampToMs(r.createdAt),
    startedAtMs: r.startedAt ? timestampToMs(r.startedAt) : null,
    finishedAtMs: r.finishedAt ? timestampToMs(r.finishedAt) : null,
  };
}

export function grpcErrorInfo(error: unknown): {
  unauthenticated: boolean;
  code: number | undefined;
  message: string;
} {
  if (typeof error === "object" && error !== null && "code" in error) {
    const err = error as ServiceError;
    return {
      unauthenticated: err.code === grpcStatus.UNAUTHENTICATED,
      code: err.code,
      message: err.details || err.message || "gRPC request failed",
    };
  }
  return {
    unauthenticated: false,
    code: undefined,
    message: error instanceof Error ? error.message : "Unexpected error",
  };
}

export async function ping(timeoutMs: number = TIMEOUT_MS_DEFAULT): Promise<string> {
  const client = ci();
  const response = await unary(client, client.ping, {}, { timeoutMs });
  if (response.message.length === 0) {
    throw new Error("gRPC Ping returned an empty message");
  }
  return response.message;
}

export async function getOverview(): Promise<OverviewDto> {
  const client = ci();
  const response = await unary(client, client.getOverview, {});
  return {
    serverTimeMs: timestampToMs(response.serverTime) || Date.now(),
    machines: response.machines.map(mapMachine),
    projects: response.projects.map(mapProject),
    runs: response.runs.map(mapRun),
  };
}

export async function listMachines(): Promise<MachineDto[]> {
  const client = ci();
  const response = await unary(client, client.listMachines, {});
  return response.machines.map(mapMachine);
}

export async function listProjects(): Promise<ProjectDto[]> {
  const client = ci();
  const response = await unary(client, client.listFleetProjects, {});
  return response.projects.map(mapProject);
}

export async function listRuns(filter?: {
  projectId?: string;
  status?: string;
}): Promise<RunDto[]> {
  const client = ci();
  const response = await unary(client, client.listFleetRuns, {
    projectId: filter?.projectId,
    status: filter?.status,
  });
  return response.runs.map(mapRun);
}

export async function createPairingToken(
  sessionToken: string | undefined,
  label: string,
): Promise<{ token: string; expiresAtMs: number }> {
  const client = ci();
  const response = await unary(
    client,
    client.issuePairingToken,
    { label },
    { metadata: bearerMetadata(sessionToken) },
  );
  return {
    token: response.token,
    expiresAtMs: timestampToMs(response.expiresAt),
  };
}

export async function registerProject(
  sessionToken: string | undefined,
  input: {
    name: string;
    repoUrl: string;
    defaultBranch: string;
    targetNixSystem: string;
  },
): Promise<ProjectDto> {
  const client = ci();
  const response = await unary(client, client.registerProject, input, {
    metadata: bearerMetadata(sessionToken),
  });
  if (!response.project) {
    throw new Error("Server returned no project");
  }
  return mapProject(response.project);
}

export async function dispatchRun(
  sessionToken: string | undefined,
  input: {
    projectId: string;
    gitRef: string;
    jobType: string;
  },
): Promise<RunDto> {
  const client = ci();
  const response = await unary(client, client.dispatchRun, input, {
    metadata: bearerMetadata(sessionToken),
  });
  if (!response.run) {
    throw new Error("Server returned no run");
  }
  return mapRun(response.run);
}

export async function adminSignIn(input: {
  email: string;
  password: string;
  totpCode?: string;
}): Promise<{ sessionToken: string; passwordMustChange: boolean }> {
  const client = admin();
  const secondFactor =
    input.totpCode && input.totpCode.trim().length > 0
      ? { oneofKind: "totpCode" as const, totpCode: input.totpCode.trim() }
      : { oneofKind: "none" as const, none: {} };
  const response = await unary(
    client,
    client.signIn,
    {
      email: input.email,
      password: input.password,
      secondFactor,
    },
    { timeoutMs: 10_000 },
  );
  return {
    sessionToken: response.sessionToken,
    passwordMustChange: response.passwordMustChange,
  };
}

export async function adminWhoAmI(sessionToken: string | undefined): Promise<string | null> {
  if (!sessionToken || sessionToken.trim().length === 0) {
    return null;
  }
  const client = admin();
  try {
    const response = await unary(
      client,
      client.whoAmI,
      {},
      { metadata: bearerMetadata(sessionToken) },
    );
    return response.publicId || null;
  } catch {
    return null;
  }
}

export async function adminSignOut(sessionToken: string | undefined): Promise<void> {
  if (!sessionToken || sessionToken.trim().length === 0) {
    return;
  }
  const client = admin();
  try {
    await unary(client, client.signOut, {}, { metadata: bearerMetadata(sessionToken) });
  } catch {
    // Ignore errors when clearing local session
  }
}

export function classifyBackendError(error: unknown): Extract<BackendStatus, { state: "error" }> {
  if (error instanceof EndpointConfigError) {
    return {
      state: "error",
      label: "Backend configuration error",
      guidance: "Check the GARIMPO_GRPC_URL configuration on the server, then try again.",
    };
  }
  if ((error as Partial<ServiceError> | null)?.code === grpcStatus.DEADLINE_EXCEEDED) {
    return {
      state: "error",
      label: "Connection timed out",
      guidance: "The control plane did not respond in time. Try again or inspect server logs.",
    };
  }
  return {
    state: "error",
    label: "Control plane unreachable",
    guidance: "Verify the backend service is running, then try again.",
  };
}

export async function checkBackendStatus(): Promise<BackendStatus> {
  try {
    await ping(STATUS_CHECK_TIMEOUT_MS);
    return { state: "connected" };
  } catch (error) {
    console.error("Control plane status check failed:", error);
    return classifyBackendError(error);
  }
}
