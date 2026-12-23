import { formatDuration } from "$lib/format";
import { groupJobsByMatrixPrefix, type MatrixGroupRollup } from "$lib/run-matrix-groups";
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

export type DagGroupChild = {
  readonly node: DagNode;
  readonly displayName: string;
};

export type DagGroupEntry = {
  readonly kind: "group";
  readonly id: string;
  readonly column: number;
  readonly family: string;
  readonly nodes: readonly [DagGroupChild, ...DagGroupChild[]];
  readonly rollup: MatrixGroupRollup;
  readonly onCriticalPath: boolean;
};

export type DagColumnEntry = { readonly kind: "single"; readonly node: DagNode } | DagGroupEntry;

export type DagColumn = {
  index: number;
  nodes: DagNode[];
  entries: DagColumnEntry[];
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

export type ResolvedDagEdge = {
  readonly id: string;
  readonly fromAnchorId: string;
  readonly toAnchorId: string;
  readonly fromColumn: number;
  readonly fromRow: number;
  readonly toColumn: number;
  readonly toRow: number;
  readonly onCriticalPath: boolean;
  readonly isFailurePropagation: boolean;
  readonly edges: readonly DagEdge[];
};

export type DagFocusItem =
  | {
      readonly kind: "group";
      readonly id: string;
      readonly column: number;
      readonly row: number;
      readonly entry: DagGroupEntry;
    }
  | {
      readonly kind: "node";
      readonly id: string;
      readonly column: number;
      readonly row: number;
      readonly node: DagNode;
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
  const eligibleEndIds = new Set<string>();

  for (const job of ordered) {
    const timing = timings.byJobId.get(job.id) ?? { waitMs: null, execMs: null, totalMs: 0 };
    const contributes = contributesToCriticalPath(job, timing);
    const weightMs = contributes ? timing.totalMs : 0;
    if (contributes) {
      eligibleEndIds.add(job.id);
    }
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
    bestDepthById.set(job.id, (contributes ? 1 : 0) + bestParentDepth);
    predecessorById.set(job.id, bestParentId);
  }

  let endJobId: string | null = null;
  let maxDurationMs = -1;
  let maxDepth = 0;
  for (const job of ordered) {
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
  while (cursor !== null && !seenBacktrack.has(cursor) && seenBacktrack.size < jobs.length) {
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
        upstreamIds: collectTransitive(job.id, parentsById, jobs.length),
        downstreamIds: collectTransitive(job.id, childrenById, jobs.length),
      };
      nodes.push(node);
      nodeById.set(job.id, node);
      return node;
    });
    const entries: DagColumnEntry[] = [];
    for (const grouped of groupJobsByMatrixPrefix(colJobs)) {
      if (grouped.kind === "single") {
        const node = nodeById.get(grouped.job.id);
        if (node !== undefined) {
          entries.push({ kind: "single", node });
        }
      } else {
        const children: DagGroupChild[] = [];
        for (const item of grouped.items) {
          const node = nodeById.get(item.job.id);
          if (node !== undefined) {
            children.push({ node, displayName: item.displayName });
          }
        }
        if (children.length > 0) {
          const [firstChild, ...restChildren] = children;
          entries.push({
            kind: "group",
            id: `group:${colIndex}:${grouped.family}`,
            column: colIndex,
            family: grouped.family,
            nodes: [firstChild, ...restChildren],
            rollup: grouped.rollup,
            onCriticalPath: children.some((child) => child.node.onCriticalPath),
          });
        }
      }
    }
    return { index: colIndex, nodes: colNodes, entries };
  });

  const edges: DagEdge[] = [];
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

export function resolveDagEdges(
  dag: RunDag,
  collapsedGroupIds: ReadonlySet<string>,
): ResolvedDagEdge[] {
  const anchorByJobId = new Map<string, string>();
  for (const column of dag.columns) {
    for (const entry of column.entries) {
      if (entry.kind === "group" && collapsedGroupIds.has(entry.id)) {
        for (const child of entry.nodes) {
          anchorByJobId.set(child.node.job.id, entry.id);
        }
      }
    }
  }

  const bundles = new Map<
    string,
    {
      fromAnchorId: string;
      toAnchorId: string;
      fromColumn: number;
      fromRow: number;
      toColumn: number;
      toRow: number;
      onCriticalPath: boolean;
      isFailurePropagation: boolean;
      edges: DagEdge[];
    }
  >();

  for (const edge of dag.edges) {
    const fromAnchorId = anchorByJobId.get(edge.fromJobId) ?? edge.fromJobId;
    const toAnchorId = anchorByJobId.get(edge.toJobId) ?? edge.toJobId;
    if (fromAnchorId === toAnchorId) {
      continue;
    }
    const key = `${fromAnchorId}->${toAnchorId}`;
    const existing = bundles.get(key);
    if (existing === undefined) {
      bundles.set(key, {
        fromAnchorId,
        toAnchorId,
        fromColumn: edge.fromColumn,
        fromRow: edge.fromRow,
        toColumn: edge.toColumn,
        toRow: edge.toRow,
        onCriticalPath: edge.onCriticalPath,
        isFailurePropagation: edge.isFailurePropagation,
        edges: [edge],
      });
    } else {
      existing.onCriticalPath = existing.onCriticalPath || edge.onCriticalPath;
      existing.isFailurePropagation = existing.isFailurePropagation || edge.isFailurePropagation;
      existing.edges.push(edge);
    }
  }

  return Array.from(bundles.entries(), ([key, bundle]) => ({
    id: bundle.edges.length === 1 ? bundle.edges[0].id : key,
    fromAnchorId: bundle.fromAnchorId,
    toAnchorId: bundle.toAnchorId,
    fromColumn: bundle.fromColumn,
    fromRow: bundle.fromRow,
    toColumn: bundle.toColumn,
    toRow: bundle.toRow,
    onCriticalPath: bundle.onCriticalPath,
    isFailurePropagation: bundle.isFailurePropagation,
    edges: bundle.edges,
  }));
}

export function buildVisibleDagFocusColumns(
  dag: RunDag,
  collapsedGroupIds: ReadonlySet<string>,
): DagFocusItem[][] {
  return dag.columns.map((column) => {
    const items: DagFocusItem[] = [];
    for (const entry of column.entries) {
      if (entry.kind === "single") {
        items.push({
          kind: "node",
          id: entry.node.job.id,
          column: column.index,
          row: items.length,
          node: entry.node,
        });
      } else {
        items.push({
          kind: "group",
          id: entry.id,
          column: column.index,
          row: items.length,
          entry,
        });
        if (!collapsedGroupIds.has(entry.id)) {
          for (const child of entry.nodes) {
            items.push({
              kind: "node",
              id: child.node.job.id,
              column: column.index,
              row: items.length,
              node: child.node,
            });
          }
        }
      }
    }
    return items;
  });
}

export function nextDagFocusId(
  columns: readonly (readonly DagFocusItem[])[],
  currentFocusId: string,
  key: string,
): string | null {
  let current: DagFocusItem | undefined;
  for (const col of columns) {
    const found = col.find((item) => item.id === currentFocusId);
    if (found !== undefined) {
      current = found;
      break;
    }
  }
  if (current === undefined) {
    return null;
  }
  const currentCol = columns[current.column];
  if (currentCol === undefined || currentCol.length === 0) {
    return null;
  }
  switch (key) {
    case "ArrowDown": {
      const nextRow = Math.min(currentCol.length - 1, current.row + 1);
      return currentCol[nextRow]?.id ?? null;
    }
    case "ArrowUp": {
      const prevRow = Math.max(0, current.row - 1);
      return currentCol[prevRow]?.id ?? null;
    }
    case "ArrowRight": {
      const nextCol = columns[current.column + 1];
      if (nextCol === undefined || nextCol.length === 0) {
        return currentFocusId;
      }
      const targetRow = Math.min(current.row, nextCol.length - 1);
      return nextCol[targetRow]?.id ?? null;
    }
    case "ArrowLeft": {
      const prevCol = columns[current.column - 1];
      if (prevCol === undefined || prevCol.length === 0) {
        return currentFocusId;
      }
      const targetRow = Math.min(current.row, prevCol.length - 1);
      return prevCol[targetRow]?.id ?? null;
    }
    case "Home":
      return columns[0]?.[0]?.id ?? null;
    case "End": {
      const lastCol = columns[columns.length - 1];
      return lastCol?.[lastCol.length - 1]?.id ?? null;
    }
    default:
      return null;
  }
}
