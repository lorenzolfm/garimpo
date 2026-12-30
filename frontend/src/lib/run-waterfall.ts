import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";
import { formatDuration } from "$lib/format";
import { assertInvariant } from "$lib/invariant";
import { isFailingJobState } from "$lib/run-job-selection";
import { groupJobsByMatrixPrefix, type MatrixGroupRollup } from "$lib/run-matrix-groups";
import { isTerminalRun, stateTone, type JobView, type RunView } from "$lib/runs";

export type WaterfallSegment = {
  readonly leftPct: number;
  readonly widthPct: number;
  readonly label: string;
};

export type WaterfallRow = {
  readonly job: JobView;
  readonly tone: StatusTone;
  readonly isError: boolean;
  readonly waitStartMs: number | null;
  readonly waitEndMs: number | null;
  readonly execStartMs: number | null;
  readonly execEndMs: number | null;
};

export type WaterfallGroupChild = {
  readonly row: WaterfallRow;
  readonly displayName: string;
};

export type WaterfallGroupEntry = {
  readonly kind: "group";
  readonly key: string;
  readonly family: string;
  readonly children: readonly WaterfallGroupChild[];
  readonly rollup: MatrixGroupRollup;
  readonly tone: StatusTone;
  readonly isError: boolean;
};

export type WaterfallEntry =
  | { readonly kind: "single"; readonly key: string; readonly row: WaterfallRow }
  | WaterfallGroupEntry;

export type WaterfallStaticModel = {
  readonly runStartMs: number | null;
  readonly runFinishedMs: number | null;
  readonly runIsTerminal: boolean;
  readonly minJobStartMs: number | null;
  readonly maxJobFinishedMs: number | null;
  readonly hasUnfinishedJob: boolean;
  readonly rows: readonly WaterfallRow[];
  readonly entries: readonly WaterfallEntry[];
};

export type TimeSpan = {
  readonly startMs: number;
  readonly endMs: number;
};

export type JobTiming = {
  readonly wait: TimeSpan | null;
  readonly exec: TimeSpan | null;
};

export type LiveRunTimings = {
  readonly axisStartMs: number;
  readonly totalMs: number;
  readonly byJobId: ReadonlyMap<string, JobTiming>;
};

export type WaterfallRowOverlay = {
  readonly wait: WaterfallSegment | null;
  readonly exec: WaterfallSegment | null;
};

export type WaterfallGroupOverlay = WaterfallRowOverlay & {
  readonly spanLabel: string;
};

export type WaterfallLiveOverlay = {
  readonly totalLabel: string;
  readonly rowByJobId: ReadonlyMap<string, WaterfallRowOverlay>;
  readonly groupByFamily: ReadonlyMap<string, WaterfallGroupOverlay>;
};

export function buildWaterfallStaticModel(
  run: RunView,
  jobs: readonly JobView[],
  knownFamilies?: ReadonlySet<string>,
): WaterfallStaticModel {
  const runIsTerminal = isTerminalRun(run.state);
  let minJobStartMs: number | null = null;
  let maxJobFinishedMs: number | null = null;
  let hasUnfinishedJob = false;
  const finishedByName = new Map<string, number>();

  const parsed = jobs.map((job) => {
    const created = parseMs(job.createdAt);
    const started = parseMs(job.startedAt);
    const finished = parseMs(job.finishedAt);
    if (created !== null) {
      minJobStartMs = Math.min(minJobStartMs ?? created, created);
    }
    if (started !== null) {
      minJobStartMs = Math.min(minJobStartMs ?? started, started);
    }
    if (finished !== null) {
      finishedByName.set(job.name, finished);
      maxJobFinishedMs = Math.max(maxJobFinishedMs ?? finished, finished);
    } else {
      hasUnfinishedJob = true;
    }
    return { job, created, started, finished };
  });

  const rowByJobId = new Map<string, WaterfallRow>();
  const rows = parsed.map(({ job, created, started, finished }) => {
    const isSkipped = job.state === "skipped";
    const row: WaterfallRow = {
      job,
      tone: stateTone(job.state),
      isError: isFailingJobState(job.state),
      waitStartMs: isSkipped ? null : waitStartMs(job, created, finishedByName),
      waitEndMs: started ?? finished,
      execStartMs: isSkipped ? null : started,
      execEndMs: finished,
    };
    rowByJobId.set(job.id, row);
    return row;
  });

  function requireRow(jobId: string): WaterfallRow {
    const row = rowByJobId.get(jobId);
    assertInvariant(row !== undefined, `missing waterfall row for job ${jobId}`);
    return row;
  }

  const entries = groupJobsByMatrixPrefix(jobs, knownFamilies).map((entry): WaterfallEntry => {
    if (entry.kind === "single") {
      return { kind: "single", key: `job:${entry.job.id}`, row: requireRow(entry.job.id) };
    }
    return {
      kind: "group",
      key: waterfallParentGroupKey(entry.family),
      family: entry.family,
      children: entry.items.map((item) => ({
        row: requireRow(item.job.id),
        displayName: item.displayName,
      })),
      rollup: entry.rollup,
      tone: entry.rollup.tone,
      isError: entry.rollup.failedCount > 0,
    };
  });

  return {
    runStartMs: parseMs(run.createdAt) ?? parseMs(run.startedAt),
    runFinishedMs: runIsTerminal ? parseMs(run.finishedAt) : null,
    runIsTerminal,
    minJobStartMs,
    maxJobFinishedMs,
    hasUnfinishedJob,
    rows,
    entries,
  };
}

export function evaluateRunTimings(staticModel: WaterfallStaticModel, now: Date): LiveRunTimings {
  const nowMs = now.getTime();
  const runStartMs = staticModel.runStartMs ?? nowMs;
  const axisStartMs = Math.min(runStartMs, staticModel.minJobStartMs ?? runStartMs);
  let axisEndMs = staticModel.runIsTerminal ? (staticModel.runFinishedMs ?? runStartMs) : nowMs;
  if (staticModel.maxJobFinishedMs !== null) {
    axisEndMs = Math.max(axisEndMs, staticModel.maxJobFinishedMs);
  }
  if (staticModel.hasUnfinishedJob) {
    axisEndMs = Math.max(axisEndMs, nowMs);
  }

  const byJobId = new Map<string, JobTiming>();
  for (const row of staticModel.rows) {
    byJobId.set(row.job.id, {
      wait: timeSpan(row.waitStartMs, row.waitEndMs ?? nowMs),
      exec: timeSpan(row.execStartMs, row.execEndMs ?? nowMs),
    });
  }
  return { axisStartMs, totalMs: Math.max(0, axisEndMs - axisStartMs), byJobId };
}

export function requireJobTiming(timings: LiveRunTimings, jobId: string): JobTiming {
  const timing = timings.byJobId.get(jobId);
  assertInvariant(timing !== undefined, `missing timing for job ${jobId}`);
  return timing;
}

export function spanDurationMs(span: TimeSpan | null): number {
  return span === null ? 0 : span.endMs - span.startMs;
}

export function spanLabel(span: TimeSpan | null): string {
  return span === null ? "—" : formatDuration(Math.floor(spanDurationMs(span) / 1000));
}

function timeSpan(startMs: number | null, endMs: number): TimeSpan | null {
  return startMs !== null && endMs >= startMs ? { startMs, endMs } : null;
}

function unionSpan(a: TimeSpan | null, b: TimeSpan | null): TimeSpan | null {
  if (a === null || b === null) {
    return a ?? b;
  }
  return { startMs: Math.min(a.startMs, b.startMs), endMs: Math.max(a.endMs, b.endMs) };
}

export function formatEmbeddedWaterfallDuration(
  wait: WaterfallSegment | null,
  exec: WaterfallSegment | null,
  isSkipped: boolean,
  stateLabel: string,
): string {
  assertInvariant(stateLabel.trim().length > 0, "stateLabel must be non-empty");
  if (isSkipped) {
    return stateLabel;
  }
  if (wait !== null) {
    assertInvariant(wait.label.trim().length > 0, "wait.label must be non-empty");
    if (exec !== null) {
      assertInvariant(exec.label.trim().length > 0, "exec.label must be non-empty");
    }
    return `wait ${wait.label} · exec ${exec?.label ?? "—"}`;
  }
  if (exec !== null) {
    assertInvariant(exec.label.trim().length > 0, "exec.label must be non-empty");
    return exec.label;
  }
  return "—";
}

export function waterfallParentGroupKey(family: string): string {
  assertInvariant(family.trim().length > 0, "matrix family must be non-empty");
  return `group:${family}`;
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
  const { axisStartMs, totalMs } = timings;
  const axisSpanMs = Math.max(1, totalMs);

  function segment(span: TimeSpan | null): WaterfallSegment | null {
    if (span === null) return null;
    return {
      leftPct: ((span.startMs - axisStartMs) / axisSpanMs) * 100,
      widthPct: (spanDurationMs(span) / axisSpanMs) * 100,
      label: spanLabel(span),
    };
  }

  const rowByJobId = new Map<string, WaterfallRowOverlay>();
  for (const { job } of staticModel.rows) {
    const { wait, exec } = requireJobTiming(timings, job.id);
    rowByJobId.set(job.id, { wait: segment(wait), exec: segment(exec) });
  }

  const groupByFamily = new Map<string, WaterfallGroupOverlay>();
  for (const entry of staticModel.entries) {
    if (entry.kind !== "group") continue;
    let wait: TimeSpan | null = null;
    let exec: TimeSpan | null = null;
    for (const { row } of entry.children) {
      const timing = requireJobTiming(timings, row.job.id);
      wait = unionSpan(wait, timing.wait);
      exec = unionSpan(exec, timing.exec);
    }
    groupByFamily.set(entry.family, {
      wait: segment(wait),
      exec: segment(exec),
      spanLabel: spanLabel(unionSpan(wait, exec)),
    });
  }

  return { totalLabel: formatDuration(Math.floor(totalMs / 1000)), rowByJobId, groupByFamily };
}
