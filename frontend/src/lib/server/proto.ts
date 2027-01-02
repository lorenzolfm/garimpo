import type { WorkerBatchLaneView, WorkerGateKindName, WorkerStatusName } from "$lib/machines";
import {
  ProjectMode,
  ProjectVisibility,
  WorkerGateKind,
  WorkerStatus,
  type Worker,
} from "$lib/proto/garimpo/v1/types";
import { Timestamp } from "$lib/proto/google/protobuf/timestamp";
import { InvalidResponseError } from "$lib/server/grpc";

export type ProjectModeName = "gate" | "shadow";
export type ProjectVisibilityName = "public" | "private";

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
  createError: (field: string) => Error,
): string {
  const value = iso(timestamp);
  if (value === null) {
    throw createError(field);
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

export function workerGateKindName(kind: WorkerGateKind): WorkerGateKindName {
  switch (kind) {
    case WorkerGateKind.DISK:
      return "disk";
    case WorkerGateKind.INHIBIT:
      return "inhibit";
    case WorkerGateKind.POWER:
      return "power";
    case WorkerGateKind.IDLE:
      return "idle";
    case WorkerGateKind.TIME_WINDOW:
      return "time_window";
    case WorkerGateKind.PROCESS:
      return "process";
    case WorkerGateKind.GPU:
      return "gpu";
    case WorkerGateKind.MEMORY:
      return "memory";
    case WorkerGateKind.CONFLICT_UNIT:
      return "conflict_unit";
    case WorkerGateKind.CUSTOM:
      return "custom";
    case WorkerGateKind.PRESSURE:
      return "pressure";
    default:
      return "unknown";
  }
}

export function workerBatchLaneView(
  worker: Pick<Worker, "capabilities">,
): WorkerBatchLaneView | null {
  const lane = worker.capabilities?.batchLane;
  return lane === undefined
    ? null
    : { maxCpuMillicores: lane.maxCpuMillicores, maxMemoryMib: lane.maxMemoryMib };
}

export function projectMode(mode: ProjectMode): ProjectModeName {
  switch (mode) {
    case ProjectMode.SHADOW:
      return "shadow";
    case ProjectMode.GATE:
    case ProjectMode.UNSPECIFIED:
      return "gate";
    default:
      throw new Error(`unexpected ProjectMode enum value: ${String(mode)}`);
  }
}

export function requireProjectMode(mode: ProjectMode): ProjectModeName {
  switch (mode) {
    case ProjectMode.SHADOW:
      return "shadow";
    case ProjectMode.GATE:
      return "gate";
    default:
      throw new InvalidResponseError(`Unexpected ProjectMode value: ${String(mode)}`);
  }
}

export function projectVisibility(
  visibility: ProjectVisibility | undefined,
): ProjectVisibilityName {
  switch (visibility) {
    case ProjectVisibility.PUBLIC:
      return "public";
    case ProjectVisibility.PRIVATE:
    case ProjectVisibility.UNSPECIFIED:
    case undefined:
      return "private";
    default:
      throw new Error(`unexpected ProjectVisibility enum value: ${String(visibility)}`);
  }
}

export function requireProjectVisibility(visibility: ProjectVisibility): ProjectVisibilityName {
  switch (visibility) {
    case ProjectVisibility.PUBLIC:
      return "public";
    case ProjectVisibility.PRIVATE:
      return "private";
    default:
      throw new InvalidResponseError(`Unexpected ProjectVisibility value: ${String(visibility)}`);
  }
}
