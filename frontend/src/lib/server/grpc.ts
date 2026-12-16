import { env } from "$env/dynamic/private";
import {
  type BackendConnectedStatus,
  type BackendErrorReason,
  type BackendErrorStatus,
  type BackendStatus,
  makeBackendConnectedStatus,
  makeBackendErrorStatus,
} from "$lib/backend-status";
import { AdminServiceClient } from "$lib/proto/garimpo/admin/v1/admin.grpc-client";
import { ControlServiceClient } from "$lib/proto/garimpo/v1/control.grpc-client";
import { ProjectsServiceClient } from "$lib/proto/garimpo/v1/projects.grpc-client";
import { RunsServiceClient } from "$lib/proto/garimpo/v1/runs.grpc-client";
import { SchedulesServiceClient } from "$lib/proto/garimpo/v1/schedules.grpc-client";
import { SentinelServiceClient } from "$lib/proto/garimpo/v1/sentinel.grpc-client";
import { GarimpoServiceClient } from "$lib/proto/garimpo/v1/garimpo.grpc-client";
import {
  type CallOptions,
  type ClientUnaryCall,
  Metadata,
  type ServiceError,
  credentials,
  status as grpcStatus,
} from "@grpc/grpc-js";

export { grpcStatus as GrpcStatus };

const CHANNEL_OPTIONS = {
  "grpc.keepalive_time_ms": 60_000,
  "grpc.keepalive_timeout_ms": 20_000,
  "grpc.keepalive_permit_without_calls": 1,
};

const TIMEOUT_MS_DEFAULT = 5_000;
export const SWEEP_TIMEOUT_MS = 125_000;
const TIMEOUT_MS_MAX = SWEEP_TIMEOUT_MS;
const STATUS_CHECK_TIMEOUT_MS = 2_000;
const DEV_GARIMPO_GRPC_TARGET = "127.0.0.1:50051";
const DEV_GARIMPO_ADMIN_GRPC_TARGET = "127.0.0.1:50052";

export type { BackendConnectedStatus, BackendErrorReason, BackendErrorStatus, BackendStatus };

export class EndpointConfigError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "EndpointConfigError";
  }
}

export class InvalidResponseError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "InvalidResponseError";
  }
}

const HEADER_SAFE_TOKEN_PATTERN = /^[A-Za-z0-9_-]+$/;

const SAFE_UNAVAILABLE_MESSAGES = new Set([
  "the database is unavailable, try again",
  "every password check is in use: try again",
]);

const CLIENT_SAFE_STATUS_CODES = new Set<grpcStatus>([
  grpcStatus.INVALID_ARGUMENT,
  grpcStatus.UNAUTHENTICATED,
  grpcStatus.PERMISSION_DENIED,
  grpcStatus.NOT_FOUND,
  grpcStatus.ALREADY_EXISTS,
  grpcStatus.FAILED_PRECONDITION,
  grpcStatus.ABORTED,
  grpcStatus.RESOURCE_EXHAUSTED,
]);

let ciClient: GarimpoServiceClient | undefined;
let sentinelClient: SentinelServiceClient | undefined;
let controlClient: ControlServiceClient | undefined;
let projectsClient: ProjectsServiceClient | undefined;
let runsClient: RunsServiceClient | undefined;
let schedulesClient: SchedulesServiceClient | undefined;
let adminClient: AdminServiceClient | undefined;

export function invariant(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(`Invariant violation: ${message}`);
  }
}

invariant(
  Number.isInteger(STATUS_CHECK_TIMEOUT_MS) &&
    STATUS_CHECK_TIMEOUT_MS >= 1 &&
    STATUS_CHECK_TIMEOUT_MS <= TIMEOUT_MS_MAX,
  "STATUS_CHECK_TIMEOUT_MS must be within valid unary timeout bounds",
);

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

export function ci(): GarimpoServiceClient {
  if (!ciClient) {
    ciClient = new GarimpoServiceClient(
      parseEndpoint("GARIMPO_GRPC_URL", env.GARIMPO_GRPC_URL, DEV_GARIMPO_GRPC_TARGET),
      credentials.createInsecure(),
      CHANNEL_OPTIONS,
    );
  }
  return ciClient;
}

export function control(): ControlServiceClient {
  if (!controlClient) {
    controlClient = new ControlServiceClient(
      parseEndpoint(
        "GARIMPO_ADMIN_GRPC_URL",
        env.GARIMPO_ADMIN_GRPC_URL,
        DEV_GARIMPO_ADMIN_GRPC_TARGET,
      ),
      credentials.createInsecure(),
      CHANNEL_OPTIONS,
    );
  }
  return controlClient;
}

export function sentinel(): SentinelServiceClient {
  return (sentinelClient ??= new SentinelServiceClient(
    parseEndpoint("GARIMPO_GRPC_URL", env.GARIMPO_GRPC_URL, DEV_GARIMPO_GRPC_TARGET),
    credentials.createInsecure(),
    CHANNEL_OPTIONS,
  ));
}

export function projects(): ProjectsServiceClient {
  return (projectsClient ??= new ProjectsServiceClient(
    parseEndpoint(
      "GARIMPO_ADMIN_GRPC_URL",
      env.GARIMPO_ADMIN_GRPC_URL,
      DEV_GARIMPO_ADMIN_GRPC_TARGET,
    ),
    credentials.createInsecure(),
    CHANNEL_OPTIONS,
  ));
}

export function runs(): RunsServiceClient {
  return (runsClient ??= new RunsServiceClient(
    parseEndpoint(
      "GARIMPO_ADMIN_GRPC_URL",
      env.GARIMPO_ADMIN_GRPC_URL,
      DEV_GARIMPO_ADMIN_GRPC_TARGET,
    ),
    credentials.createInsecure(),
    CHANNEL_OPTIONS,
  ));
}

export function schedules(): SchedulesServiceClient {
  return (schedulesClient ??= new SchedulesServiceClient(
    parseEndpoint("GARIMPO_GRPC_URL", env.GARIMPO_GRPC_URL, DEV_GARIMPO_GRPC_TARGET),
    credentials.createInsecure(),
    CHANNEL_OPTIONS,
  ));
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

export function authMetadata(token: string): Metadata {
  invariant(
    token.length > 0 && HEADER_SAFE_TOKEN_PATTERN.test(token),
    "session token must be non-empty header-safe base64url",
  );
  const metadata = new Metadata();
  metadata.set("authorization", `Bearer ${token}`);
  return metadata;
}

export function isServiceError(error: unknown): error is ServiceError {
  return (
    error instanceof Error && "code" in error && typeof (error as ServiceError).code === "number"
  );
}

export interface GrpcErrorInfo {
  code: grpcStatus;
  message: string;
  isUnauthenticated: boolean;
  isPermissionDenied: boolean;
  isUnavailable: boolean;
  isFailedPrecondition: boolean;
  isInvalidArgument: boolean;
  isAlreadyExists: boolean;
  isNotFound: boolean;
}

function sanitizeGrpcMessage(code: grpcStatus, rawMessage: string): string {
  if (CLIENT_SAFE_STATUS_CODES.has(code) && rawMessage.length > 0) {
    return rawMessage;
  }
  if (code === grpcStatus.UNAVAILABLE) {
    if (SAFE_UNAVAILABLE_MESSAGES.has(rawMessage)) {
      return rawMessage;
    }
    return "Admin service is temporarily unavailable. Please try again.";
  }
  if (code === grpcStatus.DEADLINE_EXCEEDED) {
    return "Admin service request timed out. Please try again.";
  }
  return "An unexpected error occurred. Please try again.";
}

export function describeGrpcError(error: unknown): GrpcErrorInfo {
  if (isServiceError(error)) {
    const code = error.code;
    const rawMessage = error.details || error.message || "";
    const message = sanitizeGrpcMessage(code, rawMessage);
    if (!CLIENT_SAFE_STATUS_CODES.has(code) && !SAFE_UNAVAILABLE_MESSAGES.has(rawMessage)) {
      console.error(`gRPC error [${grpcStatus[code] ?? code}]: ${rawMessage}`);
    }
    return {
      code,
      message,
      isUnauthenticated: code === grpcStatus.UNAUTHENTICATED,
      isPermissionDenied: code === grpcStatus.PERMISSION_DENIED,
      isUnavailable: code === grpcStatus.UNAVAILABLE || code === grpcStatus.DEADLINE_EXCEEDED,
      isFailedPrecondition: code === grpcStatus.FAILED_PRECONDITION,
      isInvalidArgument: code === grpcStatus.INVALID_ARGUMENT,
      isAlreadyExists: code === grpcStatus.ALREADY_EXISTS,
      isNotFound: code === grpcStatus.NOT_FOUND,
    };
  }
  console.error("Unexpected non-gRPC error:", error);
  return {
    code: grpcStatus.UNKNOWN,
    message: "An unexpected error occurred. Please try again.",
    isUnauthenticated: false,
    isPermissionDenied: false,
    isUnavailable: false,
    isFailedPrecondition: false,
    isInvalidArgument: false,
    isAlreadyExists: false,
    isNotFound: false,
  };
}

export function grpcStatusToHttp(code: grpcStatus): number {
  switch (code) {
    case grpcStatus.INVALID_ARGUMENT:
      return 400;
    case grpcStatus.UNAUTHENTICATED:
      return 401;
    case grpcStatus.PERMISSION_DENIED:
      return 403;
    case grpcStatus.NOT_FOUND:
      return 404;
    case grpcStatus.ALREADY_EXISTS:
    case grpcStatus.ABORTED:
      return 409;
    case grpcStatus.FAILED_PRECONDITION:
      return 412;
    case grpcStatus.RESOURCE_EXHAUSTED:
      return 429;
    case grpcStatus.UNAVAILABLE:
    case grpcStatus.DEADLINE_EXCEEDED:
      return 503;
    default:
      return 500;
  }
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
        reject(new InvalidResponseError("gRPC call returned no response"));
      } else {
        resolve(res);
      }
    });
  });
}

export async function ping(timeoutMs: number): Promise<string> {
  const client = ci();
  const response = await unary(client, client.ping, {}, { timeoutMs });
  if (response.message.trim().length === 0) {
    throw new InvalidResponseError("gRPC Ping returned an empty message");
  }
  return response.message;
}

export function classifyBackendError(error: unknown): BackendErrorStatus {
  if (error instanceof EndpointConfigError) {
    return makeBackendErrorStatus("configuration");
  }
  if (isServiceError(error) && error.code === grpcStatus.DEADLINE_EXCEEDED) {
    return makeBackendErrorStatus("timeout");
  }
  if (error instanceof InvalidResponseError) {
    return makeBackendErrorStatus("invalid_response");
  }
  return makeBackendErrorStatus("unreachable");
}

export async function checkBackendStatus(): Promise<BackendStatus> {
  try {
    await ping(STATUS_CHECK_TIMEOUT_MS);
    return makeBackendConnectedStatus();
  } catch (error) {
    console.error("Control plane status check failed:", error);
    return classifyBackendError(error);
  }
}
