import type { StatusTone } from "$lib/components/ui";
import { formatDuration } from "$lib/format";
import { isFailingJobState } from "$lib/run-job-selection";
import { isTerminalRun, stateTone, type JobView, type RunView } from "$lib/runs";

type Segment = {
  leftPct: number;
  widthPct: number;
  label: string;
};

type WaterfallRow = {
  job: JobView;
  tone: StatusTone;
  isError: boolean;
  wait: Segment | null;
  exec: Segment | null;
};

export type JobTiming = {
  waitMs: number | null;
  execMs: number | null;
  totalMs: number;
};

export type RunJobTimings = {
  axisStart: number;
  axisEnd: number;
  totalMs: number;
  byJobId: ReadonlyMap<string, JobTiming>;
};

export type WaterfallTimeline = {
  totalLabel: string;
  rows: WaterfallRow[];
};

type ComputedJobTiming = {
  job: JobView;
  waitStart: number | null;
  waitEnd: number;
  waitMs: number | null;
  execStart: number | null;
  execEnd: number;
  execMs: number | null;
  totalMs: number;
};

function computeRunTimings(
  run: RunView,
  jobs: readonly JobView[],
  now: Date,
): {
  axisStart: number;
  axisEnd: number;
  totalMs: number;
  entries: ComputedJobTiming[];
} {
  const nowMs = now.getTime();
  let axisStart = parseMs(run.createdAt) ?? parseMs(run.startedAt) ?? nowMs;
  let axisEnd = isTerminalRun(run.state) ? (parseMs(run.finishedAt) ?? axisStart) : nowMs;
  const finishedByName = new Map<string, number>();
  const parsed = jobs.map((job) => {
    const created = parseMs(job.createdAt);
    const started = parseMs(job.startedAt);
    const finished = parseMs(job.finishedAt);
    if (created !== null) axisStart = Math.min(axisStart, created);
    if (started !== null) axisStart = Math.min(axisStart, started);
    if (finished !== null) finishedByName.set(job.name, finished);
    axisEnd = Math.max(axisEnd, finished ?? nowMs);
    return { job, created, started, finished };
  });
  const totalMs = Math.max(0, axisEnd - axisStart);
  const entries = parsed.map(({ job, created, started, finished }) => {
    if (job.state === "skipped") {
      return {
        job,
        waitStart: null,
        waitEnd: nowMs,
        waitMs: null,
        execStart: null,
        execEnd: nowMs,
        execMs: null,
        totalMs: 0,
      };
    }
    const waitStart = waitStartMs(job, created, finishedByName);
    const waitEnd = started ?? finished ?? nowMs;
    const waitMs = waitStart !== null && waitEnd >= waitStart ? waitEnd - waitStart : null;
    const execStart = started;
    const execEnd = finished ?? nowMs;
    const execMs = execStart !== null && execEnd >= execStart ? execEnd - execStart : null;
    return {
      job,
      waitStart,
      waitEnd,
      waitMs,
      execStart,
      execEnd,
      execMs,
      totalMs: (waitMs ?? 0) + (execMs ?? 0),
    };
  });
  return { axisStart, axisEnd, totalMs, entries };
}

export function computeJobTimings(
  run: RunView,
  jobs: readonly JobView[],
  now: Date,
): RunJobTimings {
  const { axisStart, axisEnd, totalMs, entries } = computeRunTimings(run, jobs, now);
  const byJobId = new Map<string, JobTiming>();
  for (const entry of entries) {
    byJobId.set(entry.job.id, {
      waitMs: entry.waitMs,
      execMs: entry.execMs,
      totalMs: entry.totalMs,
    });
  }
  return { axisStart, axisEnd, totalMs, byJobId };
}

export function nextWaterfallIndex(
  currentIndex: number,
  key: string,
  count: number,
): number | null {
  if (!Number.isInteger(count) || count <= 0) return null;
  if (!Number.isInteger(currentIndex) || currentIndex < 0 || currentIndex >= count) return null;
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
  if (!iso) return null;
  const value = Date.parse(iso);
  return Number.isNaN(value) ? null : value;
}

function waitStartMs(
  job: JobView,
  created: number | null,
  finishedByName: ReadonlyMap<string, number>,
): number | null {
  // A lease overwrites updatedAt. The original creation time predates all retries.
  if (job.state !== "queued" && job.attempt > 0) {
    if (job.attempt > 1 || job.workerId === null) return null;
  }
  let start = job.state === "queued" && job.attempt > 0 ? parseMs(job.updatedAt) : created;
  if (start === null) return null;
  for (const name of job.dependsOn ?? []) {
    const finished = finishedByName.get(name);
    if (finished === undefined) return null;
    start = Math.max(start, finished);
  }
  return start;
}

export function buildWaterfallTimeline(
  run: RunView,
  jobs: readonly JobView[],
  now: Date,
): WaterfallTimeline {
  const { axisStart, totalMs, entries } = computeRunTimings(run, jobs, now);
  const spanMs = Math.max(1, totalMs);

  function segment(start: number | null, end: number): Segment | null {
    if (start === null || end < start) return null;
    const durationMs = end - start;
    return {
      leftPct: ((start - axisStart) / spanMs) * 100,
      widthPct: (durationMs / spanMs) * 100,
      label: formatDuration(Math.floor(durationMs / 1000)),
    };
  }

  const rows = entries.map((entry) => ({
    job: entry.job,
    tone: stateTone(entry.job.state),
    isError: isFailingJobState(entry.job.state),
    wait: segment(entry.waitStart, entry.waitEnd),
    exec: segment(entry.execStart, entry.execEnd),
  }));
  return { totalLabel: formatDuration(Math.floor(totalMs / 1000)), rows };
}
