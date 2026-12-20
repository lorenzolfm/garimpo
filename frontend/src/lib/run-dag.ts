import { formatDuration } from "$lib/format";
import { computeJobTimings, type JobTiming } from "$lib/run-waterfall";
import type { JobView, RunView } from "$lib/runs";

export type DagNode = {
  job: JobView;
  column: number;
  row: number;
  timing: JobTiming;
  durationMs: number;
  durationLabel: string;
  onCriticalPath: boolean;
  upstreamIds: ReadonlySet<string>;
  downstreamIds: ReadonlySet<string>;
};

export type DagColumn = {
  index: number;
  nodes: DagNode[];
};

export type DagEdge = {
  id: string;
  fromJobId: string;
  toJobId: string;
  fromColumn: number;
  fromRow: number;
  toColumn: number;
  toRow: number;
  onCriticalPath: boolean;
  isFailurePropagation: boolean;
};

export type JobLineage = {
  focusedId: string;
  upstreamIds: ReadonlySet<string>;
  downstreamIds: ReadonlySet<string>;
  relatedIds: ReadonlySet<string>;
};

export type RunDag = {
  columns: DagColumn[];
  nodes: DagNode[];
  edges: DagEdge[];
  nodeById: ReadonlyMap<string, DagNode>;
  criticalPathJobIds: string[];
  criticalPathJobSet: ReadonlySet<string>;
  criticalPathEdgeIds: ReadonlySet<string>;
  criticalPathDurationMs: number;
  criticalPathLabel: string;
};

const FAILURE_SOURCE_STATES = new Set([
  "failed",
  "crashed",
  "timed_out",
  "worker_lost",
  "incomplete",
]);

function topologicalOrder(jobs: readonly JobView[]): {
  ordered: JobView[];
  parentsById: Map<string, string[]>;
  childrenById: Map<string, string[]>;
} {
  const byName = new Map<string, JobView>();
  const orderIndex = new Map<string, number>();
  for (let i = 0; i < jobs.length; i += 1) {
    byName.set(jobs[i].name, jobs[i]);
    orderIndex.set(jobs[i].id, i);
  }

  const parentsById = new Map<string, string[]>();
  const childrenById = new Map<string, string[]>();
  const inDegree = new Map<string, number>();

  for (const job of jobs) {
    parentsById.set(job.id, []);
    childrenById.set(job.id, []);
    inDegree.set(job.id, 0);
  }

  for (const job of jobs) {
    const seen = new Set<string>();
    for (const depName of job.dependsOn ?? []) {
      const parent = byName.get(depName);
      if (parent === undefined || parent.id === job.id || seen.has(parent.id)) {
        continue;
      }
      seen.add(parent.id);
      parentsById.get(job.id)?.push(parent.id);
      childrenById.get(parent.id)?.push(job.id);
      inDegree.set(job.id, (inDegree.get(job.id) ?? 0) + 1);
    }
  }

  const ready: JobView[] = [];
  for (const job of jobs) {
    if ((inDegree.get(job.id) ?? 0) === 0) {
      ready.push(job);
    }
  }

  const ordered: JobView[] = [];
  const visited = new Set<string>();

  while (ready.length > 0) {
    ready.sort((a, b) => (orderIndex.get(a.id) ?? 0) - (orderIndex.get(b.id) ?? 0));
    const current = ready.shift();
    if (current === undefined || visited.has(current.id)) {
      continue;
    }
    visited.add(current.id);
    ordered.push(current);
    for (const childId of childrenById.get(current.id) ?? []) {
      const nextDegree = (inDegree.get(childId) ?? 0) - 1;
      inDegree.set(childId, nextDegree);
      if (nextDegree === 0) {
        const child = jobs.find((candidate) => candidate.id === childId);
        if (child !== undefined) {
          ready.push(child);
        }
      }
    }
  }

  for (const job of jobs) {
    if (!visited.has(job.id)) {
      ordered.push(job);
    }
  }

  return { ordered, parentsById, childrenById };
}

function collectTransitive(
  startId: string,
  adjacency: ReadonlyMap<string, string[]>,
): ReadonlySet<string> {
  const result = new Set<string>();
  const stack = [...(adjacency.get(startId) ?? [])];
  while (stack.length > 0) {
    const current = stack.pop();
    if (current === undefined || current === startId || result.has(current)) {
      continue;
    }
    result.add(current);
    for (const next of adjacency.get(current) ?? []) {
      if (!result.has(next)) {
        stack.push(next);
      }
    }
  }
  return result;
}

export function buildRunDag(run: RunView, jobs: readonly JobView[], now: Date): RunDag {
  if (jobs.length === 0) {
    return {
      columns: [],
      nodes: [],
      edges: [],
      nodeById: new Map(),
      criticalPathJobIds: [],
      criticalPathJobSet: new Set(),
      criticalPathEdgeIds: new Set(),
      criticalPathDurationMs: 0,
      criticalPathLabel: "0s",
    };
  }

  const timings = computeJobTimings(run, jobs, now);
  const { ordered, parentsById, childrenById } = topologicalOrder(jobs);
  const originalOrder = new Map<string, number>();
  for (let i = 0; i < jobs.length; i += 1) {
    originalOrder.set(jobs[i].id, i);
  }

  const columnById = new Map<string, number>();
  for (const job of ordered) {
    let col = 0;
    for (const parentId of parentsById.get(job.id) ?? []) {
      const parentCol = columnById.get(parentId);
      if (parentCol !== undefined) {
        col = Math.max(col, parentCol + 1);
      }
    }
    columnById.set(job.id, col);
  }

  const bestDurationById = new Map<string, number>();
  const bestDepthById = new Map<string, number>();
  const predecessorById = new Map<string, string | null>();

  for (const job of ordered) {
    const timing = timings.byJobId.get(job.id) ?? { waitMs: null, execMs: null, totalMs: 0 };
    const weightMs = timing.totalMs;
    let bestParentId: string | null = null;
    let bestParentMs = -1;
    let bestParentDepth = 0;

    for (const parentId of parentsById.get(job.id) ?? []) {
      const parentMs = bestDurationById.get(parentId);
      const parentDepth = bestDepthById.get(parentId) ?? 0;
      if (parentMs === undefined) {
        continue;
      }
      if (parentMs > bestParentMs || (parentMs === bestParentMs && parentDepth > bestParentDepth)) {
        bestParentMs = parentMs;
        bestParentDepth = parentDepth;
        bestParentId = parentId;
      }
    }

    bestDurationById.set(job.id, weightMs + Math.max(0, bestParentMs));
    bestDepthById.set(job.id, 1 + bestParentDepth);
    predecessorById.set(job.id, bestParentId);
  }

  let endJobId: string | null = null;
  let maxDurationMs = -1;
  let maxDepth = 0;
  for (const job of ordered) {
    const total = bestDurationById.get(job.id) ?? 0;
    const depth = bestDepthById.get(job.id) ?? 1;
    if (total > maxDurationMs || (total === maxDurationMs && depth > maxDepth)) {
      maxDurationMs = total;
      maxDepth = depth;
      endJobId = job.id;
    }
  }

  const criticalPathJobIds: string[] = [];
  const criticalPathJobSet = new Set<string>();
  const criticalPathEdgeIds = new Set<string>();
  const seenBacktrack = new Set<string>();
  let cursor = endJobId;
  while (cursor !== null && !seenBacktrack.has(cursor)) {
    seenBacktrack.add(cursor);
    criticalPathJobIds.push(cursor);
    criticalPathJobSet.add(cursor);
    const prev = predecessorById.get(cursor) ?? null;
    if (prev !== null) {
      criticalPathEdgeIds.add(`${prev}->${cursor}`);
    }
    cursor = prev;
  }
  criticalPathJobIds.reverse();

  const maxColumn = Math.max(0, ...Array.from(columnById.values()));
  const rawColumns: JobView[][] = Array.from({ length: maxColumn + 1 }, () => []);
  for (const job of jobs) {
    const col = columnById.get(job.id) ?? 0;
    rawColumns[col].push(job);
  }

  const nodes: DagNode[] = [];
  const nodeById = new Map<string, DagNode>();
  const columns: DagColumn[] = rawColumns.map((colJobs, colIndex) => {
    colJobs.sort((a, b) => (originalOrder.get(a.id) ?? 0) - (originalOrder.get(b.id) ?? 0));
    const colNodes = colJobs.map((job, rowIndex) => {
      const timing = timings.byJobId.get(job.id) ?? { waitMs: null, execMs: null, totalMs: 0 };
      const execMs = timing.execMs;
      const durationMs = execMs ?? timing.totalMs;
      const durationLabel =
        execMs !== null
          ? formatDuration(Math.floor(execMs / 1000))
          : timing.waitMs !== null
            ? formatDuration(Math.floor(timing.waitMs / 1000))
            : "—";
      const node: DagNode = {
        job,
        column: colIndex,
        row: rowIndex,
        timing,
        durationMs,
        durationLabel,
        onCriticalPath: criticalPathJobSet.has(job.id),
        upstreamIds: collectTransitive(job.id, parentsById),
        downstreamIds: collectTransitive(job.id, childrenById),
      };
      nodes.push(node);
      nodeById.set(job.id, node);
      return node;
    });
    return { index: colIndex, nodes: colNodes };
  });

  const edges: DagEdge[] = [];
  for (const node of nodes) {
    for (const parentId of parentsById.get(node.job.id) ?? []) {
      const parent = nodeById.get(parentId);
      if (parent === undefined) {
        continue;
      }
      const edgeId = `${parent.job.id}->${node.job.id}`;
      const isFailurePropagation =
        FAILURE_SOURCE_STATES.has(parent.job.state) &&
        (node.job.state === "skipped" || node.job.state === "cancelled");
      edges.push({
        id: edgeId,
        fromJobId: parent.job.id,
        toJobId: node.job.id,
        fromColumn: parent.column,
        fromRow: parent.row,
        toColumn: node.column,
        toRow: node.row,
        onCriticalPath: criticalPathEdgeIds.has(edgeId),
        isFailurePropagation,
      });
    }
  }

  const criticalPathDurationMs = Math.max(0, maxDurationMs);
  return {
    columns,
    nodes,
    edges,
    nodeById,
    criticalPathJobIds,
    criticalPathJobSet,
    criticalPathEdgeIds,
    criticalPathDurationMs,
    criticalPathLabel: formatDuration(Math.floor(criticalPathDurationMs / 1000)),
  };
}

export function lineageForJob(dag: RunDag, jobId: string | null): JobLineage | null {
  if (jobId === null) {
    return null;
  }
  const node = dag.nodeById.get(jobId);
  if (node === undefined) {
    return null;
  }
  const relatedIds = new Set<string>([jobId]);
  for (const id of node.upstreamIds) {
    relatedIds.add(id);
  }
  for (const id of node.downstreamIds) {
    relatedIds.add(id);
  }
  return {
    focusedId: jobId,
    upstreamIds: node.upstreamIds,
    downstreamIds: node.downstreamIds,
    relatedIds,
  };
}

export function nextDagNodeId(dag: RunDag, currentJobId: string, key: string): string | null {
  const current = dag.nodeById.get(currentJobId);
  if (current === undefined || dag.nodes.length === 0) {
    return null;
  }
  const currentCol = dag.columns[current.column];
  if (currentCol === undefined) {
    return null;
  }
  switch (key) {
    case "ArrowDown": {
      const nextRow = Math.min(currentCol.nodes.length - 1, current.row + 1);
      return currentCol.nodes[nextRow]?.job.id ?? null;
    }
    case "ArrowUp": {
      const prevRow = Math.max(0, current.row - 1);
      return currentCol.nodes[prevRow]?.job.id ?? null;
    }
    case "ArrowRight": {
      const nextCol = dag.columns[current.column + 1];
      if (nextCol === undefined || nextCol.nodes.length === 0) {
        return currentJobId;
      }
      const targetRow = Math.min(current.row, nextCol.nodes.length - 1);
      return nextCol.nodes[targetRow]?.job.id ?? null;
    }
    case "ArrowLeft": {
      const prevCol = dag.columns[current.column - 1];
      if (prevCol === undefined || prevCol.nodes.length === 0) {
        return currentJobId;
      }
      const targetRow = Math.min(current.row, prevCol.nodes.length - 1);
      return prevCol.nodes[targetRow]?.job.id ?? null;
    }
    case "Home":
      return dag.columns[0]?.nodes[0]?.job.id ?? null;
    case "End": {
      const lastCol = dag.columns[dag.columns.length - 1];
      return lastCol?.nodes[lastCol.nodes.length - 1]?.job.id ?? null;
    }
    default:
      return null;
  }
}
