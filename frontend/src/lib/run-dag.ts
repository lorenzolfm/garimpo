import { formatDuration } from "$lib/format";
import { computeJobTimings, type JobTiming, type RunJobTimings } from "$lib/run-waterfall";
import type { JobView, RunView } from "$lib/runs";

export type StaticDagNode = {
  readonly job: JobView;
  readonly index: number;
  readonly column: number;
  readonly row: number;
  readonly upstreamIds: ReadonlySet<string>;
  readonly downstreamIds: ReadonlySet<string>;
};

export type StaticDagColumn = {
  readonly index: number;
  readonly nodes: readonly StaticDagNode[];
};

export type StaticDagEdge = {
  readonly id: string;
  readonly fromJobId: string;
  readonly toJobId: string;
  readonly fromColumn: number;
  readonly fromRow: number;
  readonly toColumn: number;
  readonly toRow: number;
  readonly isFailurePropagation: boolean;
};

export type DagTopology = {
  readonly columns: readonly StaticDagColumn[];
  readonly nodes: readonly StaticDagNode[];
  readonly edges: readonly StaticDagEdge[];
  readonly nodeById: ReadonlyMap<string, StaticDagNode>;
  readonly ordered: readonly JobView[];
  readonly parentsById: ReadonlyMap<string, readonly string[]>;
};

export type DagNodeTimingOverlay = {
  readonly timing: JobTiming;
  readonly durationMs: number;
  readonly durationLabel: string;
};

export type DagLiveOverlay = {
  readonly criticalPathJobIds: readonly string[];
  readonly criticalPathJobSet: ReadonlySet<string>;
  readonly criticalPathEdgeIds: ReadonlySet<string>;
  readonly criticalPathDurationMs: number;
  readonly criticalPathLabel: string;
  readonly nodeDurations: readonly DagNodeTimingOverlay[];
};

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

type LineageGraph = {
  readonly nodeById: ReadonlyMap<
    string,
    {
      readonly upstreamIds: ReadonlySet<string>;
      readonly downstreamIds: ReadonlySet<string>;
    }
  >;
};

type NavigableDag = {
  readonly columns: readonly {
    readonly nodes: readonly { readonly job: JobView }[];
  }[];
  readonly nodes: readonly { readonly job: JobView }[];
  readonly nodeById: ReadonlyMap<string, { readonly column: number; readonly row: number }>;
};

const ZERO_TIMING: JobTiming = { waitMs: null, execMs: null, totalMs: 0 };

const MAX_DAG_NODES = 1024;

const FAILURE_SOURCE_STATES = new Set([
  "failed",
  "crashed",
  "timed_out",
  "worker_lost",
  "incomplete",
]);

function insertDescendingByOrder(
  ready: JobView[],
  job: JobView,
  orderIndex: ReadonlyMap<string, number>,
): void {
  const rank = orderIndex.get(job.id) ?? 0;
  let low = 0;
  let high = ready.length;
  while (low < high) {
    const mid = (low + high) >>> 1;
    const midRank = orderIndex.get(ready[mid].id) ?? 0;
    if (midRank > rank) {
      low = mid + 1;
    } else {
      high = mid;
    }
  }
  ready.splice(low, 0, job);
}

function topologicalOrder(jobs: readonly JobView[]): {
  ordered: JobView[];
  parentsById: Map<string, string[]>;
  childrenById: Map<string, string[]>;
} {
  if (jobs.length > MAX_DAG_NODES) {
    throw new Error(`Invariant violation: DAG job count ${jobs.length} exceeds ${MAX_DAG_NODES}`);
  }
  const byName = new Map<string, JobView>();
  const byId = new Map<string, JobView>();
  const orderIndex = new Map<string, number>();
  for (let i = 0; i < jobs.length; i += 1) {
    const job = jobs[i];
    if (!byName.has(job.name)) {
      byName.set(job.name, job);
    }
    byId.set(job.id, job);
    orderIndex.set(job.id, i);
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
      insertDescendingByOrder(ready, job, orderIndex);
    }
  }

  const ordered: JobView[] = [];
  const visited = new Set<string>();

  while (ready.length > 0 && ordered.length < jobs.length) {
    const current = ready.pop();
    if (current === undefined || visited.has(current.id)) {
      continue;
    }
    visited.add(current.id);
    ordered.push(current);
    for (const childId of childrenById.get(current.id) ?? []) {
      const nextDegree = (inDegree.get(childId) ?? 0) - 1;
      inDegree.set(childId, nextDegree);
      if (nextDegree === 0) {
        const child = byId.get(childId);
        if (child !== undefined) {
          insertDescendingByOrder(ready, child, orderIndex);
        }
      }
    }
  }

  if (visited.size !== jobs.length) {
    for (const job of jobs) {
      if (!visited.has(job.id)) {
        const acyclicParents = (parentsById.get(job.id) ?? []).filter((parentId) =>
          visited.has(parentId),
        );
        parentsById.set(job.id, acyclicParents);
        const acyclicChildren = (childrenById.get(job.id) ?? []).filter((childId) =>
          visited.has(childId),
        );
        childrenById.set(job.id, acyclicChildren);
        ordered.push(job);
      }
    }
  }

  return { ordered, parentsById, childrenById };
}

function collectTransitive(
  startId: string,
  adjacency: ReadonlyMap<string, string[]>,
  nodeCount: number,
): ReadonlySet<string> {
  const result = new Set<string>();
  const stack = [...(adjacency.get(startId) ?? [])];
  let steps = 0;
  const maxSteps = nodeCount * nodeCount + nodeCount;
  while (stack.length > 0 && steps < maxSteps) {
    steps += 1;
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

function contributesToCriticalPath(job: JobView, timing: JobTiming): boolean {
  if (job.state === "skipped") {
    return false;
  }
  if (job.state === "cancelled" && job.startedAt === null) {
    return false;
  }
  if (job.state === "queued" && timing.waitMs === null) {
    return false;
  }
  return true;
}

export function buildDagTopology(jobs: readonly JobView[]): DagTopology {
  if (jobs.length === 0) {
    return {
      columns: [],
      nodes: [],
      edges: [],
      nodeById: new Map(),
      ordered: [],
      parentsById: new Map(),
    };
  }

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

  const maxColumn = Math.max(0, ...Array.from(columnById.values()));
  const rawColumns: JobView[][] = Array.from({ length: maxColumn + 1 }, () => []);
  for (const job of jobs) {
    const col = columnById.get(job.id) ?? 0;
    rawColumns[col].push(job);
  }

  const nodes: StaticDagNode[] = [];
  const nodeById = new Map<string, StaticDagNode>();
  const columns: StaticDagColumn[] = rawColumns.map((colJobs, colIndex) => {
    colJobs.sort((a, b) => (originalOrder.get(a.id) ?? 0) - (originalOrder.get(b.id) ?? 0));
    const colNodes = colJobs.map((job, rowIndex) => {
      const node: StaticDagNode = {
        job,
        index: nodes.length,
        column: colIndex,
        row: rowIndex,
        upstreamIds: collectTransitive(job.id, parentsById, jobs.length),
        downstreamIds: collectTransitive(job.id, childrenById, jobs.length),
      };
      nodes.push(node);
      nodeById.set(job.id, node);
      return node;
    });
    return { index: colIndex, nodes: colNodes };
  });

  const edges: StaticDagEdge[] = [];
  for (const node of nodes) {
    for (const parentId of parentsById.get(node.job.id) ?? []) {
      const parent = nodeById.get(parentId);
      if (parent === undefined) {
        continue;
      }
      if (parent.column >= node.column) {
        throw new Error("Invariant violation: dependency must precede its consumer");
      }
      const edgeId = `${parent.job.id}->${node.job.id}`;
      const downstreamBlocked =
        node.job.state === "skipped" ||
        (node.job.state === "cancelled" && node.job.startedAt === null);
      const isFailurePropagation = FAILURE_SOURCE_STATES.has(parent.job.state) && downstreamBlocked;
      edges.push({
        id: edgeId,
        fromJobId: parent.job.id,
        toJobId: node.job.id,
        fromColumn: parent.column,
        fromRow: parent.row,
        toColumn: node.column,
        toRow: node.row,
        isFailurePropagation,
      });
    }
  }

  return { columns, nodes, edges, nodeById, ordered, parentsById };
}

export function buildDagLiveOverlay(topology: DagTopology, timings: RunJobTimings): DagLiveOverlay {
  if (topology.nodes.length === 0) {
    return {
      criticalPathJobIds: [],
      criticalPathJobSet: new Set(),
      criticalPathEdgeIds: new Set(),
      criticalPathDurationMs: 0,
      criticalPathLabel: "0s",
      nodeDurations: [],
    };
  }

  const bestDurationById = new Map<string, number>();
  const bestDepthById = new Map<string, number>();
  const predecessorById = new Map<string, string | null>();
  const eligibleEndIds = new Set<string>();

  for (const job of topology.ordered) {
    const timing = timings.byJobId.get(job.id) ?? ZERO_TIMING;
    const contributes = contributesToCriticalPath(job, timing);
    const weightMs = contributes ? timing.totalMs : 0;
    if (contributes) {
      eligibleEndIds.add(job.id);
    }
    let bestParentId: string | null = null;
    let bestParentMs = -1;
    let bestParentDepth = 0;

    for (const parentId of topology.parentsById.get(job.id) ?? []) {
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
    bestDepthById.set(job.id, (contributes ? 1 : 0) + bestParentDepth);
    predecessorById.set(job.id, bestParentId);
  }

  let endJobId: string | null = null;
  let maxDurationMs = -1;
  let maxDepth = 0;
  for (const job of topology.ordered) {
    if (!eligibleEndIds.has(job.id)) {
      continue;
    }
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
  while (
    cursor !== null &&
    !seenBacktrack.has(cursor) &&
    seenBacktrack.size < topology.nodes.length
  ) {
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

  const nodeDurations: DagNodeTimingOverlay[] = new Array(topology.nodes.length);
  for (let i = 0; i < topology.nodes.length; i += 1) {
    const node = topology.nodes[i];
    const timing = timings.byJobId.get(node.job.id) ?? ZERO_TIMING;
    const execMs = timing.execMs;
    const durationMs = execMs ?? timing.totalMs;
    const durationLabel =
      execMs !== null
        ? formatDuration(Math.floor(execMs / 1000))
        : timing.waitMs !== null
          ? formatDuration(Math.floor(timing.waitMs / 1000))
          : "—";
    nodeDurations[i] = { timing, durationMs, durationLabel };
  }

  const criticalPathDurationMs = Math.max(0, maxDurationMs);
  return {
    criticalPathJobIds,
    criticalPathJobSet,
    criticalPathEdgeIds,
    criticalPathDurationMs,
    criticalPathLabel: formatDuration(Math.floor(criticalPathDurationMs / 1000)),
    nodeDurations,
  };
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

  const topology = buildDagTopology(jobs);
  const timings = computeJobTimings(run, jobs, now);
  const overlay = buildDagLiveOverlay(topology, timings);

  const nodes: DagNode[] = [];
  const nodeById = new Map<string, DagNode>();
  const columns: DagColumn[] = topology.columns.map((column) => {
    const colNodes = column.nodes.map((staticNode) => {
      const duration = overlay.nodeDurations[staticNode.index];
      const node: DagNode = {
        job: staticNode.job,
        column: staticNode.column,
        row: staticNode.row,
        timing: duration.timing,
        durationMs: duration.durationMs,
        durationLabel: duration.durationLabel,
        onCriticalPath: overlay.criticalPathJobSet.has(staticNode.job.id),
        upstreamIds: staticNode.upstreamIds,
        downstreamIds: staticNode.downstreamIds,
      };
      nodes.push(node);
      nodeById.set(staticNode.job.id, node);
      return node;
    });
    return { index: column.index, nodes: colNodes };
  });

  const edges: DagEdge[] = topology.edges.map((edge) => ({
    ...edge,
    onCriticalPath: overlay.criticalPathEdgeIds.has(edge.id),
  }));

  return {
    columns,
    nodes,
    edges,
    nodeById,
    criticalPathJobIds: [...overlay.criticalPathJobIds],
    criticalPathJobSet: overlay.criticalPathJobSet,
    criticalPathEdgeIds: overlay.criticalPathEdgeIds,
    criticalPathDurationMs: overlay.criticalPathDurationMs,
    criticalPathLabel: overlay.criticalPathLabel,
  };
}

export function lineageForJob(dag: LineageGraph, jobId: string | null): JobLineage | null {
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

export function nextDagNodeId(dag: NavigableDag, currentJobId: string, key: string): string | null {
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
