import { env } from "$env/dynamic/private";
import { AdminServiceClient } from "$lib/proto/garimpo/admin/v1/admin.grpc-client";
import { ControlServiceClient } from "$lib/proto/garimpo/v1/control.grpc-client";
import { GarimpoServiceClient } from "$lib/proto/garimpo/v1/garimpo.grpc-client";
import {
  type CallOptions,
  type ClientUnaryCall,
  Metadata,
  type ServiceError,
  credentials,
  status as grpcStatus,
} from "@grpc/grpc-js";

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

export type BackendErrorReason = "unreachable" | "timeout" | "configuration" | "invalid_response";

export type BackendStatus =
  | { state: "connected"; message: string; checkedAt: string }
  | {
      state: "error";
      reasonCode: BackendErrorReason;
      label: string;
      guidance: string;
      checkedAt: string;
    };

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

let ciClient: GarimpoServiceClient | undefined;
let controlClient: ControlServiceClient | undefined;
let adminClient: AdminServiceClient | undefined;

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
  if (response.message.length === 0) {
    throw new InvalidResponseError("gRPC Ping returned an empty message");
  }
  return response.message;
}

export function classifyBackendError(
  error: unknown,
  checkedAt: string = new Date().toISOString(),
): Extract<BackendStatus, { state: "error" }> {
  if (error instanceof EndpointConfigError) {
    return {
      state: "error",
      reasonCode: "configuration",
      label: "Backend configuration error",
      guidance: "Check the GARIMPO_GRPC_URL configuration on the server, then try again.",
      checkedAt,
    };
  }
  if ((error as Partial<ServiceError> | null)?.code === grpcStatus.DEADLINE_EXCEEDED) {
    return {
      state: "error",
      reasonCode: "timeout",
      label: "Connection timed out",
      guidance: "The control plane did not respond in time. Try again or inspect server logs.",
      checkedAt,
    };
  }
  if (error instanceof InvalidResponseError) {
    return {
      state: "error",
      reasonCode: "invalid_response",
      label: "Invalid backend response",
      guidance:
        "The control plane returned an empty or invalid response. Inspect server logs, then retry.",
      checkedAt,
    };
  }
  return {
    state: "error",
    reasonCode: "unreachable",
    label: "Control plane unreachable",
    guidance:
      "Could not reach the gRPC backend. Verify the control plane service is running, then retry.",
    checkedAt,
  };
}

export async function checkBackendStatus(): Promise<BackendStatus> {
  try {
    const message = await ping(STATUS_CHECK_TIMEOUT_MS);
    return { state: "connected", message, checkedAt: new Date().toISOString() };
  } catch (error) {
    console.error("Control plane status check failed:", error);
    return classifyBackendError(error);
  }
}
