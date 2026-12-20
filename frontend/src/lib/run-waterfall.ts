import type { StatusTone } from "$lib/components/ui";
import { formatDuration } from "$lib/format";
import { isFailingJobState } from "$lib/run-job-selection";
import { groupJobsByMatrixPrefix, type MatrixGroupRollup } from "$lib/run-matrix-groups";
import { isTerminalRun, stateTone, type JobView, type RunView } from "$lib/runs";

export type WaterfallSegment = {
  leftPct: number;
  widthPct: number;
  label: string;
};

export type WaterfallRow = {
  job: JobView;
  tone: StatusTone;
  isError: boolean;
  wait: WaterfallSegment | null;
  exec: WaterfallSegment | null;
};

export type WaterfallGroupChild = {
  readonly row: WaterfallRow;
  readonly displayName: string;
};

export type WaterfallEntry =
  | { readonly kind: "single"; readonly row: WaterfallRow }
  | {
      readonly kind: "group";
      readonly family: string;
      readonly children: readonly WaterfallGroupChild[];
      readonly rollup: MatrixGroupRollup;
      readonly tone: StatusTone;
      readonly isError: boolean;
      readonly wait: WaterfallSegment | null;
      readonly exec: WaterfallSegment | null;
      readonly spanLabel: string;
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
  entries: WaterfallEntry[];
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
  const { axisStart, totalMs, entries: timings } = computeRunTimings(run, jobs, now);
  const spanMs = Math.max(1, totalMs);

  function segment(start: number | null, end: number): WaterfallSegment | null {
    if (start === null || end < start) return null;
    const durationMs = end - start;
    return {
      leftPct: ((start - axisStart) / spanMs) * 100,
      widthPct: (durationMs / spanMs) * 100,
      label: formatDuration(Math.floor(durationMs / 1000)),
    };
  }

  const rowBoundsById = new Map<
    string,
    {
      row: WaterfallRow;
      waitStart: number | null;
      waitEnd: number | null;
      execStart: number | null;
      execEnd: number | null;
    }
  >();

  const rows = timings.map((timing) => {
    const wait = segment(timing.waitStart, timing.waitEnd);
    const exec = segment(timing.execStart, timing.execEnd);
    const row: WaterfallRow = {
      job: timing.job,
      tone: stateTone(timing.job.state),
      isError: isFailingJobState(timing.job.state),
      wait,
      exec,
    };
    rowBoundsById.set(timing.job.id, {
      row,
      waitStart: wait !== null ? timing.waitStart : null,
      waitEnd: wait !== null ? timing.waitEnd : null,
      execStart: exec !== null ? timing.execStart : null,
      execEnd: exec !== null ? timing.execEnd : null,
    });
    return row;
  });

  const entries: WaterfallEntry[] = groupJobsByMatrixPrefix(jobs).map((entry) => {
    if (entry.kind === "single") {
      const bounds = rowBoundsById.get(entry.job.id);
      if (bounds === undefined) {
        throw new Error(`Invariant violation: missing waterfall row for job ${entry.job.id}`);
      }
      return { kind: "single", row: bounds.row };
    }

    let minWaitStart: number | null = null;
    let maxWaitEnd: number | null = null;
    let minExecStart: number | null = null;
    let maxExecEnd: number | null = null;

    const children: WaterfallGroupChild[] = entry.items.map((item) => {
      const bounds = rowBoundsById.get(item.job.id);
      if (bounds === undefined) {
        throw new Error(`Invariant violation: missing waterfall row for job ${item.job.id}`);
      }
      if (bounds.waitStart !== null && bounds.waitEnd !== null) {
        minWaitStart =
          minWaitStart === null ? bounds.waitStart : Math.min(minWaitStart, bounds.waitStart);
        maxWaitEnd = maxWaitEnd === null ? bounds.waitEnd : Math.max(maxWaitEnd, bounds.waitEnd);
      }
      if (bounds.execStart !== null && bounds.execEnd !== null) {
        minExecStart =
          minExecStart === null ? bounds.execStart : Math.min(minExecStart, bounds.execStart);
        maxExecEnd = maxExecEnd === null ? bounds.execEnd : Math.max(maxExecEnd, bounds.execEnd);
      }
      return { row: bounds.row, displayName: item.displayName };
    });

    const groupWaitEnd =
      minWaitStart === null
        ? null
        : minExecStart !== null
          ? Math.max(minWaitStart, minExecStart)
          : maxWaitEnd;
    const wait =
      minWaitStart !== null && groupWaitEnd !== null ? segment(minWaitStart, groupWaitEnd) : null;
    const exec =
      minExecStart !== null && maxExecEnd !== null ? segment(minExecStart, maxExecEnd) : null;

    const earliest =
      minWaitStart !== null && minExecStart !== null
        ? Math.min(minWaitStart, minExecStart)
        : (minWaitStart ?? minExecStart);
    const latest =
      maxWaitEnd !== null && maxExecEnd !== null
        ? Math.max(maxWaitEnd, maxExecEnd)
        : (maxExecEnd ?? maxWaitEnd);
    const spanLabel =
      earliest !== null && latest !== null && latest >= earliest
        ? formatDuration(Math.floor((latest - earliest) / 1000))
        : "—";

    return {
      kind: "group",
      family: entry.family,
      children,
      rollup: entry.rollup,
      tone: entry.rollup.tone,
      isError: entry.rollup.failedCount > 0,
      wait,
      exec,
      spanLabel,
    };
  });

  return { totalLabel: formatDuration(Math.floor(totalMs / 1000)), rows, entries };
}
