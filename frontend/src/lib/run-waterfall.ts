import type { StatusTone } from "$lib/components/ui";
import { formatDuration as formatDurationSeconds } from "$lib/format";
import { isTerminalRun, stateTone, type JobView, type RunView } from "$lib/runs";

const ERROR_JOB_STATES = new Set(["failed", "crashed", "timed_out", "worker_lost"]);
const AUTO_COLLAPSE_THRESHOLD = 4;

export type WaterfallRow = {
  job: JobView;
  tone: StatusTone;
  isError: boolean;
  waitLeftPct: number;
  waitWidthPct: number;
  execLeftPct: number;
  execWidthPct: number;
  waitLabel: string;
  execLabel: string;
  hasWait: boolean;
  hasExec: boolean;
  dependsOn: string[];
};

export type WaterfallTimeline = {
  totalLabel: string;
  totalMs: number;
  rows: WaterfallRow[];
};

export function isErrorJobState(state: string): boolean {
  return ERROR_JOB_STATES.has(state);
}

export function firstFailedJob(jobs: readonly JobView[]): JobView | null {
  return jobs.find((job) => isErrorJobState(job.state)) ?? null;
}

export function defaultJobCollapsed(job: JobView, totalJobs: number): boolean {
  if (totalJobs <= AUTO_COLLAPSE_THRESHOLD) {
    return false;
  }
  return job.state === "succeeded";
}

export function nextWaterfallIndex(
  currentIndex: number,
  key: string,
  count: number,
): number | null {
  if (count <= 0) {
    return null;
  }
  switch (key) {
    case "ArrowDown":
      return Math.min(count - 1, currentIndex + 1);
    case "ArrowUp":
      return Math.max(0, currentIndex - 1);
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}

function parseMs(iso: string | null | undefined): number | null {
  if (!iso) {
    return null;
  }
  const value = new Date(iso).getTime();
  return Number.isNaN(value) ? null : value;
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function formatMs(ms: number | null): string {
  if (ms === null || !Number.isFinite(ms) || ms < 0) {
    return "—";
  }
  return formatDurationSeconds(Math.floor(ms / 1000));
}

export function buildWaterfallTimeline(
  run: RunView,
  jobs: readonly JobView[],
  now: Date,
): WaterfallTimeline {
  const nowMs = now.getTime();
  const startCandidates: number[] = [];
  const endCandidates: number[] = [];

  const runCreated = parseMs(run.createdAt);
  const runStarted = parseMs(run.startedAt);
  const runFinished = parseMs(run.finishedAt);

  if (runCreated !== null) startCandidates.push(runCreated);
  if (runStarted !== null) startCandidates.push(runStarted);
  if (runFinished !== null) endCandidates.push(runFinished);

  let anyActive = !isTerminalRun(run.state);

  for (const job of jobs) {
    const created = parseMs(job.createdAt);
    const started = parseMs(job.startedAt);
    const finished = parseMs(job.finishedAt);
    if (created !== null) startCandidates.push(created);
    if (started !== null) startCandidates.push(started);
    if (finished !== null) {
      endCandidates.push(finished);
    } else if (job.state === "queued" || job.state === "leased" || job.state === "running") {
      anyActive = true;
    }
  }

  const axisStartMs = startCandidates.length > 0 ? Math.min(...startCandidates) : nowMs;
  if (anyActive || endCandidates.length === 0) {
    endCandidates.push(nowMs);
  }
  const axisEndMs = Math.max(axisStartMs, ...endCandidates);
  const totalMs = Math.max(0, axisEndMs - axisStartMs);
  const spanMs = Math.max(1, totalMs);

  const rows: WaterfallRow[] = jobs.map((job) => {
    const jobCreated = parseMs(job.createdAt) ?? runCreated;
    const jobStarted = parseMs(job.startedAt);
    const jobFinished = parseMs(job.finishedAt);

    const waitEndRaw = jobStarted ?? jobFinished ?? nowMs;
    const hasWait = jobCreated !== null;
    const waitStartClamped = hasWait ? clamp(jobCreated, axisStartMs, axisEndMs) : axisStartMs;
    const waitEndClamped = hasWait ? clamp(waitEndRaw, waitStartClamped, axisEndMs) : axisStartMs;
    const waitMs = hasWait ? Math.max(0, waitEndRaw - jobCreated) : null;

    const hasExec = jobStarted !== null;
    const execEndRaw = jobFinished ?? nowMs;
    const execStartClamped = hasExec ? clamp(jobStarted, axisStartMs, axisEndMs) : axisStartMs;
    const execEndClamped = hasExec ? clamp(execEndRaw, execStartClamped, axisEndMs) : axisStartMs;
    const execMs = hasExec ? Math.max(0, execEndRaw - jobStarted) : null;

    return {
      job,
      tone: stateTone(job.state),
      isError: isErrorJobState(job.state),
      waitLeftPct: hasWait ? ((waitStartClamped - axisStartMs) / spanMs) * 100 : 0,
      waitWidthPct: hasWait ? ((waitEndClamped - waitStartClamped) / spanMs) * 100 : 0,
      execLeftPct: hasExec ? ((execStartClamped - axisStartMs) / spanMs) * 100 : 0,
      execWidthPct: hasExec ? ((execEndClamped - execStartClamped) / spanMs) * 100 : 0,
      waitLabel: formatMs(waitMs),
      execLabel: formatMs(execMs),
      hasWait,
      hasExec,
      dependsOn: job.dependsOn ?? [],
    };
  });

  return {
    totalLabel: formatMs(totalMs),
    totalMs,
    rows,
  };
}
