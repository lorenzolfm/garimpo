import type { StatusTone } from "$lib/components/ui";

export type RunView = {
  id: string;
  projectId: string;
  trigger: string;
  refName: string;
  headSha: string;
  actor: string;
  state: string;
  cancelReason: string | null;
  createdAt: string | null;
  startedAt: string | null;
  finishedAt: string | null;
};

export type JobView = {
  id: string;
  name: string;
  kind: string;
  state: string;
  attempt: number;
  maxAttempts: number;
  workerId: string | null;
  exitCode: number | null;
  summary: string | null;
  leaseExpiresAt: string | null;
  startedAt: string | null;
  finishedAt: string | null;
};

export type LogStreamName = "stdout" | "stderr" | "system";

export type LogChunkView = {
  jobId: string;
  seq: string;
  stream: LogStreamName;
  data: string;
};

export type RunSnapshot = {
  run: RunView;
  jobs: JobView[];
};

const TERMINAL_RUN_STATES = new Set(["succeeded", "failed", "cancelled"]);

export function isTerminalRun(state: string): boolean {
  return TERMINAL_RUN_STATES.has(state);
}

export function stateTone(state: string): StatusTone {
  switch (state) {
    case "succeeded":
      return "ok";
    case "failed":
    case "timed_out":
    case "worker_lost":
      return "error";
    case "cancelled":
      return "neutral";
    case "running":
    case "leased":
      return "info";
    default:
      return "warning";
  }
}

export function shortSha(sha: string): string {
  return sha.slice(0, 12);
}

export function formatTime(iso: string | null): string {
  if (iso === null) {
    return "—";
  }
  return new Date(iso).toLocaleString();
}

export function formatDuration(startIso: string | null, endIso: string | null, now: Date): string {
  if (startIso === null) {
    return "—";
  }
  const end = endIso === null ? now : new Date(endIso);
  const totalSeconds = Math.max(
    0,
    Math.floor((end.getTime() - new Date(startIso).getTime()) / 1000),
  );
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  if (hours > 0) {
    return `${hours}h ${String(minutes).padStart(2, "0")}m`;
  }
  if (minutes > 0) {
    return `${minutes}m ${String(seconds).padStart(2, "0")}s`;
  }
  return `${seconds}s`;
}
