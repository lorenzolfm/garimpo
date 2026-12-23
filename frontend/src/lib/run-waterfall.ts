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

export type StaticWaterfallRow = {
  readonly job: JobView;
  readonly index: number;
  readonly tone: StatusTone;
  readonly isError: boolean;
  readonly isSkipped: boolean;
  readonly waitStart: number | null;
  readonly fixedWaitEnd: number | null;
  readonly execStart: number | null;
  readonly fixedExecEnd: number | null;
};

export type StaticWaterfallGroupChild = {
  readonly row: StaticWaterfallRow;
  readonly displayName: string;
};

export type StaticWaterfallEntry =
  | { readonly kind: "single"; readonly key: string; readonly row: StaticWaterfallRow }
  | {
      readonly kind: "group";
      readonly key: string;
      readonly family: string;
      readonly children: readonly StaticWaterfallGroupChild[];
      readonly rollup: MatrixGroupRollup;
      readonly tone: StatusTone;
      readonly isError: boolean;
    };

export type RunTimingStaticModel = {
  readonly runStartMs: number | null;
  readonly runFinishedMs: number | null;
  readonly runIsTerminal: boolean;
  readonly minJobStartMs: number | null;
  readonly maxJobFinishedMs: number | null;
  readonly hasUnfinishedJob: boolean;
  readonly rows: readonly StaticWaterfallRow[];
  readonly rowByJobId: ReadonlyMap<string, StaticWaterfallRow>;
};

export type WaterfallStaticModel = RunTimingStaticModel & {
  readonly entries: readonly StaticWaterfallEntry[];
};

export type LiveRowTiming = {
  readonly waitStart: number | null;
  readonly waitEnd: number;
  readonly waitMs: number | null;
  readonly execStart: number | null;
  readonly execEnd: number;
  readonly execMs: number | null;
  readonly totalMs: number;
};

export type LiveRunTimings = RunJobTimings & {
  readonly rowTimings: readonly LiveRowTiming[];
};

export type WaterfallRowOverlay = {
  readonly wait: WaterfallSegment | null;
  readonly exec: WaterfallSegment | null;
};

export type WaterfallGroupOverlay = {
  readonly wait: WaterfallSegment | null;
  readonly exec: WaterfallSegment | null;
  readonly spanLabel: string;
};

export type WaterfallLiveOverlay = {
  readonly totalLabel: string;
  readonly rowOverlays: readonly WaterfallRowOverlay[];
  readonly groupOverlaysByFamily: ReadonlyMap<string, WaterfallGroupOverlay>;
};

function parseRunTimingStaticModel(run: RunView, jobs: readonly JobView[]): RunTimingStaticModel {
  const runStartMs = parseMs(run.createdAt) ?? parseMs(run.startedAt);
  const runIsTerminal = isTerminalRun(run.state);
  const runFinishedMs = runIsTerminal ? parseMs(run.finishedAt) : null;

  let minJobStartMs: number | null = null;
  let maxJobFinishedMs: number | null = null;
  let hasUnfinishedJob = false;
  const finishedByName = new Map<string, number>();

  const parsed = jobs.map((job) => {
    const created = parseMs(job.createdAt);
    const started = parseMs(job.startedAt);
    const finished = parseMs(job.finishedAt);
    if (created !== null) {
      minJobStartMs = minJobStartMs === null ? created : Math.min(minJobStartMs, created);
    }
    if (started !== null) {
      minJobStartMs = minJobStartMs === null ? started : Math.min(minJobStartMs, started);
    }
    if (finished !== null) {
      finishedByName.set(job.name, finished);
      maxJobFinishedMs =
        maxJobFinishedMs === null ? finished : Math.max(maxJobFinishedMs, finished);
    } else {
      hasUnfinishedJob = true;
    }
    return { job, created, started, finished };
  });

  const rowByJobId = new Map<string, StaticWaterfallRow>();
  const rows: StaticWaterfallRow[] = parsed.map(({ job, created, started, finished }, index) => {
    const isSkipped = job.state === "skipped";
    const row: StaticWaterfallRow = {
      job,
      index,
      tone: stateTone(job.state),
      isError: isFailingJobState(job.state),
      isSkipped,
      waitStart: isSkipped ? null : waitStartMs(job, created, finishedByName),
      fixedWaitEnd: isSkipped ? null : (started ?? finished),
      execStart: isSkipped ? null : started,
      fixedExecEnd: isSkipped ? null : finished,
    };
    rowByJobId.set(job.id, row);
    return row;
  });

  return {
    runStartMs,
    runFinishedMs,
    runIsTerminal,
    minJobStartMs,
    maxJobFinishedMs,
    hasUnfinishedJob,
    rows,
    rowByJobId,
  };
}

export function buildWaterfallStaticModel(
  run: RunView,
  jobs: readonly JobView[],
  knownFamilies?: ReadonlySet<string>,
): WaterfallStaticModel {
  const timingModel = parseRunTimingStaticModel(run, jobs);
  const entries: StaticWaterfallEntry[] = groupJobsByMatrixPrefix(jobs, knownFamilies).map(
    (entry) => {
      if (entry.kind === "single") {
        const row = timingModel.rowByJobId.get(entry.job.id);
        if (row === undefined) {
          throw new Error(`Invariant violation: missing waterfall row for job ${entry.job.id}`);
        }
        return { kind: "single", key: `job:${entry.job.id}`, row };
      }

      const children: StaticWaterfallGroupChild[] = entry.items.map((item) => {
        const row = timingModel.rowByJobId.get(item.job.id);
        if (row === undefined) {
          throw new Error(`Invariant violation: missing waterfall row for job ${item.job.id}`);
        }
        return { row, displayName: item.displayName };
      });

      return {
        kind: "group",
        key: `group:${entry.family}`,
        family: entry.family,
        children,
        rollup: entry.rollup,
        tone: entry.rollup.tone,
        isError: entry.rollup.failedCount > 0,
      };
    },
  );

  return { ...timingModel, entries };
}

export function evaluateRunTimings(staticModel: RunTimingStaticModel, now: Date): LiveRunTimings {
  const nowMs = now.getTime();
  const baseStart = staticModel.runStartMs ?? nowMs;
  const axisStart =
    staticModel.minJobStartMs !== null ? Math.min(baseStart, staticModel.minJobStartMs) : baseStart;
  let axisEnd = staticModel.runIsTerminal ? (staticModel.runFinishedMs ?? axisStart) : nowMs;
  if (staticModel.maxJobFinishedMs !== null) {
    axisEnd = Math.max(axisEnd, staticModel.maxJobFinishedMs);
  }
  if (staticModel.hasUnfinishedJob) {
    axisEnd = Math.max(axisEnd, nowMs);
  }
  const totalMs = Math.max(0, axisEnd - axisStart);

  const byJobId = new Map<string, JobTiming>();
  const rowTimings: LiveRowTiming[] = new Array(staticModel.rows.length);

  for (let i = 0; i < staticModel.rows.length; i += 1) {
    const row = staticModel.rows[i];
    if (row.isSkipped) {
      rowTimings[i] = {
        waitStart: null,
        waitEnd: nowMs,
        waitMs: null,
        execStart: null,
        execEnd: nowMs,
        execMs: null,
        totalMs: 0,
      };
      byJobId.set(row.job.id, { waitMs: null, execMs: null, totalMs: 0 });
      continue;
    }

    const waitStart = row.waitStart;
    const waitEnd = row.fixedWaitEnd ?? nowMs;
    const waitMs = waitStart !== null && waitEnd >= waitStart ? waitEnd - waitStart : null;
    const execStart = row.execStart;
    const execEnd = row.fixedExecEnd ?? nowMs;
    const execMs = execStart !== null && execEnd >= execStart ? execEnd - execStart : null;
    const jobTotalMs = (waitMs ?? 0) + (execMs ?? 0);

    rowTimings[i] = {
      waitStart,
      waitEnd,
      waitMs,
      execStart,
      execEnd,
      execMs,
      totalMs: jobTotalMs,
    };
    byJobId.set(row.job.id, { waitMs, execMs, totalMs: jobTotalMs });
  }

  return { axisStart, axisEnd, totalMs, byJobId, rowTimings };
}

export function computeJobTimings(
  run: RunView,
  jobs: readonly JobView[],
  now: Date,
): RunJobTimings {
  const staticModel = parseRunTimingStaticModel(run, jobs);
  const { axisStart, axisEnd, totalMs, byJobId } = evaluateRunTimings(staticModel, now);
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

export function buildWaterfallLiveOverlay(
  staticModel: WaterfallStaticModel,
  timings: LiveRunTimings,
): WaterfallLiveOverlay {
  const { axisStart, totalMs, rowTimings } = timings;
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

  const rowOverlays: WaterfallRowOverlay[] = new Array(staticModel.rows.length);
  for (let i = 0; i < staticModel.rows.length; i += 1) {
    const timing = rowTimings[i];
    rowOverlays[i] = {
      wait: segment(timing.waitStart, timing.waitEnd),
      exec: segment(timing.execStart, timing.execEnd),
    };
  }

  const groupOverlaysByFamily = new Map<string, WaterfallGroupOverlay>();
  for (const entry of staticModel.entries) {
    if (entry.kind !== "group") continue;

    let minWaitStart: number | null = null;
    let maxWaitEnd: number | null = null;
    let minExecStart: number | null = null;
    let maxExecEnd: number | null = null;

    for (const child of entry.children) {
      const idx = child.row.index;
      const rowOverlay = rowOverlays[idx];
      const timing = rowTimings[idx];
      if (rowOverlay.wait !== null && timing.waitStart !== null) {
        minWaitStart =
          minWaitStart === null ? timing.waitStart : Math.min(minWaitStart, timing.waitStart);
        maxWaitEnd = maxWaitEnd === null ? timing.waitEnd : Math.max(maxWaitEnd, timing.waitEnd);
      }
      if (rowOverlay.exec !== null && timing.execStart !== null) {
        minExecStart =
          minExecStart === null ? timing.execStart : Math.min(minExecStart, timing.execStart);
        maxExecEnd = maxExecEnd === null ? timing.execEnd : Math.max(maxExecEnd, timing.execEnd);
      }
    }

    const wait =
      minWaitStart !== null && maxWaitEnd !== null ? segment(minWaitStart, maxWaitEnd) : null;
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

    groupOverlaysByFamily.set(entry.family, { wait, exec, spanLabel });
  }

  return {
    totalLabel: formatDuration(Math.floor(totalMs / 1000)),
    rowOverlays,
    groupOverlaysByFamily,
  };
}

export function buildWaterfallTimeline(
  run: RunView,
  jobs: readonly JobView[],
  now: Date,
): WaterfallTimeline {
  const staticModel = buildWaterfallStaticModel(run, jobs);
  const timings = evaluateRunTimings(staticModel, now);
  const overlay = buildWaterfallLiveOverlay(staticModel, timings);

  const rows: WaterfallRow[] = staticModel.rows.map((staticRow) => {
    const rowOverlay = overlay.rowOverlays[staticRow.index];
    return {
      job: staticRow.job,
      tone: staticRow.tone,
      isError: staticRow.isError,
      wait: rowOverlay.wait,
      exec: rowOverlay.exec,
    };
  });

  const entries: WaterfallEntry[] = staticModel.entries.map((entry) => {
    if (entry.kind === "single") {
      return { kind: "single", row: rows[entry.row.index] };
    }
    const groupOverlay = overlay.groupOverlaysByFamily.get(entry.family);
    const children: WaterfallGroupChild[] = entry.children.map((child) => ({
      row: rows[child.row.index],
      displayName: child.displayName,
    }));
    return {
      kind: "group",
      family: entry.family,
      children,
      rollup: entry.rollup,
      tone: entry.tone,
      isError: entry.isError,
      wait: groupOverlay?.wait ?? null,
      exec: groupOverlay?.exec ?? null,
      spanLabel: groupOverlay?.spanLabel ?? "—",
    };
  });

  return { totalLabel: overlay.totalLabel, rows, entries };
}
