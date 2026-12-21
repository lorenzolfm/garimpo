import type { WorkerStatusName } from "$lib/machines";
import { ProjectMode, WorkerStatus } from "$lib/proto/garimpo/v1/types";
import { Timestamp } from "$lib/proto/google/protobuf/timestamp";
import { InvalidResponseError } from "$lib/server/grpc";

export type ProjectModeName = "gate" | "shadow";

export type ProjectModeOptions = {
  strict?: boolean;
};

export type RequireIsoOptions = {
  createError?: (field: string) => Error;
};

export function iso(timestamp: Timestamp | undefined): string | null {
  return timestamp === undefined ? null : Timestamp.toDate(timestamp).toISOString();
}

export function timestampToIso(timestamp?: Timestamp): string | null {
  if (!timestamp) {
    return null;
  }
  const ms = Number(timestamp.seconds) * 1000 + Math.floor(timestamp.nanos / 1_000_000);
  if (!Number.isFinite(ms)) {
    return null;
  }
  const date = new Date(ms);
  if (Number.isNaN(date.getTime())) {
    return null;
  }
  return date.toISOString();
}

export function requireIso(
  timestamp: Timestamp | undefined,
  field: string,
  options?: RequireIsoOptions,
): string {
  const value = iso(timestamp);
  if (value === null) {
    throw options?.createError
      ? options.createError(field)
      : new Error(`Response missing required timestamp '${field}'`);
  }
  return value;
}

export function enumName(names: object, value: number): string {
  const name: unknown = (names as Record<number, unknown>)[value];
  return typeof name === "string" ? name.toLowerCase() : `unknown(${value})`;
}

export function workerStatusName(status: WorkerStatus): WorkerStatusName {
  switch (status) {
    case WorkerStatus.ONLINE:
      return "online";
    case WorkerStatus.GATED:
      return "gated";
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

export function projectMode(mode: ProjectMode, options?: ProjectModeOptions): ProjectModeName {
  switch (mode) {
    case ProjectMode.SHADOW:
      return "shadow";
    case ProjectMode.GATE:
      return "gate";
    case ProjectMode.UNSPECIFIED:
      if (options?.strict) {
        throw new InvalidResponseError(`Unexpected ProjectMode value: ${String(mode)}`);
      }
      return "gate";
    default:
      if (options?.strict) {
        throw new InvalidResponseError(`Unexpected ProjectMode value: ${String(mode)}`);
      }
      throw new Error(`unexpected ProjectMode enum value: ${String(mode)}`);
  }
}
