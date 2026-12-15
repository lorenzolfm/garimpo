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
const RERUNNABLE_JOB_STATES = new Set(["failed", "cancelled", "timed_out", "worker_lost"]);

export const RUN_STATES = ["pending", "running", "succeeded", "failed", "cancelled"] as const;
export type RunStateFilter = (typeof RUN_STATES)[number];

export const RUN_LIMIT_OPTIONS = [50, 100, 250] as const;
export type RunLimitOption = (typeof RUN_LIMIT_OPTIONS)[number];
export const RUN_LIMIT_DEFAULT: RunLimitOption = 50;
export const RUN_LIMIT_MAX: RunLimitOption = 250;

const RUN_STATE_SET = new Set<string>(RUN_STATES);
const RUN_LIMIT_SET = new Set<number>(RUN_LIMIT_OPTIONS);

export type RunsPaging =
  { state: "more"; nextShow: number } | { state: "capped" } | { state: "complete" };

export const RUNS_SHOW_STEP = 100;
export const RUNS_SHOW_MAX = 100_000;

const RUNS_SHOW_RAW_CHARS_MAX = 18;
const RUNS_SHOW_MAX_DIGITS = String(RUNS_SHOW_MAX).length;

export function parseRunsShow(raw: string | null): number {
  if (
    raw === null ||
    raw.length === 0 ||
    raw.length > RUNS_SHOW_RAW_CHARS_MAX ||
    !/^[1-9][0-9]*$/.test(raw)
  ) {
    return RUNS_SHOW_STEP;
  }
  if (raw.length > RUNS_SHOW_MAX_DIGITS) {
    return RUNS_SHOW_MAX;
  }
  return Math.min(Number(raw), RUNS_SHOW_MAX);
}

export function runsPaging(show: number, hasOlder: boolean): RunsPaging {
  if (!hasOlder) {
    return { state: "complete" };
  }
  if (show >= RUNS_SHOW_MAX) {
    return { state: "capped" };
  }
  return { state: "more", nextShow: Math.min(show + RUNS_SHOW_STEP, RUNS_SHOW_MAX) };
}

export function isTerminalRun(state: string): boolean {
  return TERMINAL_RUN_STATES.has(state);
}

export function isRerunnableJob(state: string): boolean {
  return RERUNNABLE_JOB_STATES.has(state);
}

export function parseRunsLimit(raw: string | null | undefined): RunLimitOption {
  if (raw === null || raw === undefined || !/^\d+$/.test(raw.trim())) {
    return RUN_LIMIT_DEFAULT;
  }
  const parsed = Number.parseInt(raw.trim(), 10);
  return RUN_LIMIT_SET.has(parsed) ? (parsed as RunLimitOption) : RUN_LIMIT_DEFAULT;
}

export function parseRunStateFilter(raw: string | null | undefined): RunStateFilter | "" {
  if (raw === null || raw === undefined) {
    return "";
  }
  const normalized = raw.trim().toLowerCase();
  return RUN_STATE_SET.has(normalized) ? (normalized as RunStateFilter) : "";
}

export function formatWorkerLabel(
  workerId: string | null,
  workerNames: Record<string, string>,
): string | null {
  if (workerId === null) {
    return null;
  }
  const name = workerNames[workerId];
  return name !== undefined && name.length > 0 ? name : `worker #${workerId}`;
}

export function stateTone(state: string): string {
  switch (state) {
    case "succeeded":
      return "border-emerald-500/40 bg-emerald-500/10 text-emerald-300";
    case "failed":
    case "timed_out":
    case "worker_lost":
      return "border-rose-500/40 bg-rose-500/10 text-rose-300";
    case "cancelled":
      return "border-zinc-600 bg-zinc-800 text-zinc-300";
    case "running":
    case "leased":
      return "border-sky-500/40 bg-sky-500/10 text-sky-300";
    default:
      return "border-amber-500/40 bg-amber-500/10 text-amber-300";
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
