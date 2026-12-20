import type { StatusTone } from "$lib/components/ui";
import { jobStateLabel } from "$lib/labels";
import { isFailingJobState } from "$lib/run-job-selection";
import { stateTone, type JobView } from "$lib/runs";

export type PipelineViewMode = "graph" | "timeline";

export type DagEdgeKind = "ok" | "blocked" | "skipped" | "neutral";

export interface DagNode {
  readonly job: JobView;
  readonly column: number;
  readonly row: number;
  readonly index: number;
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
  readonly tone: StatusTone;
  readonly appearance: "error" | "skipped" | "normal";
  readonly dependencies: readonly string[];
}

export interface DagEdge {
  readonly id: string;
  readonly fromJobId: string;
  readonly toJobId: string;
  readonly fromName: string;
  readonly toName: string;
  readonly path: string;
  readonly kind: DagEdgeKind;
}

export interface PipelineDag {
  readonly columns: readonly (readonly DagNode[])[];
  readonly nodes: readonly DagNode[];
  readonly edges: readonly DagEdge[];
  readonly width: number;
  readonly height: number;
}

const NODE_WIDTH = 256;
const NODE_HEIGHT = 64;
const COLUMN_GAP = 84;
const ROW_GAP = 16;
const PADDING_X = 20;
const PADDING_Y = 20;
const LANE_SPACING = 4;
const LANE_COUNT = Math.floor(PADDING_Y / LANE_SPACING) - 1;

const UPSTREAM_BLOCKING_STATES = new Set(["failed", "timed_out", "crashed", "worker_lost"]);

export function hasJobDependencies(jobs: readonly JobView[]): boolean {
  return jobs.some((job) => (job.dependsOn?.length ?? 0) > 0);
}

export function defaultPipelineViewMode(jobs: readonly JobView[]): PipelineViewMode {
  return hasJobDependencies(jobs) ? "graph" : "timeline";
}

function classifyEdge(from: JobView, to: JobView): DagEdgeKind {
  const downstreamBlocked =
    to.state === "skipped" || (to.state === "cancelled" && to.startedAt === null);
  if (UPSTREAM_BLOCKING_STATES.has(from.state) && downstreamBlocked) {
    return "blocked";
  }
  if (from.state === "succeeded") {
    return "ok";
  }
  if (from.state === "skipped" || to.state === "skipped") {
    return "skipped";
  }
  return "neutral";
}

function buildEdgePath(from: DagNode, to: DagNode, longEdgeIndex: number): string {
  if (from.column >= to.column) {
    throw new Error("Invariant violation: dependency must precede its consumer");
  }
  const x1 = from.x + from.width;
  const y1 = from.y + from.height / 2;
  const x2 = to.x;
  const y2 = to.y + to.height / 2;
  if (to.column > from.column + 1) {
    const lane = (1 + (longEdgeIndex % LANE_COUNT)) * LANE_SPACING;
    const bend = COLUMN_GAP / 2 - lane;
    return (
      `M ${x1} ${y1} q ${bend} 0 ${bend} -${bend} V ${lane} ` +
      `H ${x2 - bend} V ${y2 - bend} q 0 ${bend} ${bend} ${bend}`
    );
  }
  const dx = COLUMN_GAP / 2;
  return `M ${x1} ${y1} C ${x1 + dx} ${y1}, ${x2 - dx} ${y2}, ${x2} ${y2}`;
}

export function buildPipelineDag(jobs: readonly JobView[]): PipelineDag {
  if (jobs.length === 0) {
    return { columns: [], nodes: [], edges: [], width: 0, height: 0 };
  }

  const indexByName = new Map<string, number>();
  for (let i = 0; i < jobs.length; i += 1) {
    if (!indexByName.has(jobs[i].name)) {
      indexByName.set(jobs[i].name, i);
    }
  }

  const validDepsByIndex: number[][] = jobs.map((job, jobIndex) => {
    const seen = new Set<number>();
    const deps: number[] = [];
    for (const depName of job.dependsOn ?? []) {
      const depIndex = indexByName.get(depName);
      if (depIndex !== undefined && depIndex !== jobIndex && !seen.has(depIndex)) {
        seen.add(depIndex);
        deps.push(depIndex);
      }
    }
    return deps;
  });

  const children = jobs.map((): number[] => []);
  const ready: number[] = [];
  const pending = validDepsByIndex.map((parents, index) => {
    for (const parent of parents) children[parent].push(index);
    if (parents.length === 0) ready.push(index);
    return parents.length;
  });
  const layers = new Array<number>(jobs.length).fill(0);
  let maxLayer = 0;
  for (let cursor = 0; cursor < ready.length; cursor += 1) {
    const parent = ready[cursor];
    for (const child of children[parent]) {
      layers[child] = Math.max(layers[child], layers[parent] + 1);
      maxLayer = Math.max(maxLayer, layers[child]);
      pending[child] -= 1;
      if (pending[child] === 0) ready.push(child);
    }
  }

  if (ready.length !== jobs.length) {
    for (const [index, count] of pending.entries()) {
      if (count > 0) {
        validDepsByIndex[index] = validDepsByIndex[index].filter((parent) => pending[parent] === 0);
      }
    }
  }

  const rawColumns: number[][] = Array.from({ length: maxLayer + 1 }, () => []);
  for (let i = 0; i < jobs.length; i += 1) {
    rawColumns[layers[i]].push(i);
  }

  const rowOrder: number[] = [];
  const barycenters: number[] = [];
  for (let col = 0; col < rawColumns.length; col += 1) {
    const entries = rawColumns[col];
    if (col > 0) {
      for (const index of entries) {
        const parents = validDepsByIndex[index];
        const sum = parents.reduce((total, parent) => total + rowOrder[parent], 0);
        barycenters[index] = sum / parents.length;
      }
      entries.sort((a, b) => barycenters[a] - barycenters[b] || a - b);
    }
    for (let row = 0; row < entries.length; row += 1) {
      rowOrder[entries[row]] = row;
    }
  }

  const maxRows = Math.max(...rawColumns.map((col) => col.length));
  const maxColumnHeight = maxRows * NODE_HEIGHT + Math.max(0, maxRows - 1) * ROW_GAP;
  const height = maxColumnHeight + PADDING_Y * 2;
  const width =
    rawColumns.length * NODE_WIDTH +
    Math.max(0, rawColumns.length - 1) * COLUMN_GAP +
    PADDING_X * 2;

  const nodeByJobIndex: DagNode[] = [];
  const columns: DagNode[][] = [];
  const nodes: DagNode[] = [];

  for (let col = 0; col < rawColumns.length; col += 1) {
    const entries = rawColumns[col];
    const colHeight = entries.length * NODE_HEIGHT + Math.max(0, entries.length - 1) * ROW_GAP;
    const offsetY = PADDING_Y + Math.floor((maxColumnHeight - colHeight) / 2);
    const colX = PADDING_X + col * (NODE_WIDTH + COLUMN_GAP);
    const colNodes: DagNode[] = [];

    for (let row = 0; row < entries.length; row += 1) {
      const jobIndex = entries[row];
      const job = jobs[jobIndex];
      const node: DagNode = {
        job,
        column: col,
        row,
        index: nodes.length,
        x: colX,
        y: offsetY + row * (NODE_HEIGHT + ROW_GAP),
        width: NODE_WIDTH,
        height: NODE_HEIGHT,
        tone: stateTone(job.state),
        appearance: isFailingJobState(job.state)
          ? "error"
          : job.state === "skipped"
            ? "skipped"
            : "normal",
        dependencies: validDepsByIndex[jobIndex].map((depIndex) => jobs[depIndex].name),
      };
      nodeByJobIndex[jobIndex] = node;
      colNodes.push(node);
      nodes.push(node);
    }
    columns.push(colNodes);
  }

  const edges: DagEdge[] = [];
  let longEdgeCount = 0;
  for (let jobIndex = 0; jobIndex < jobs.length; jobIndex += 1) {
    const toNode = nodeByJobIndex[jobIndex];
    for (const depIndex of validDepsByIndex[jobIndex]) {
      const fromNode = nodeByJobIndex[depIndex];
      edges.push({
        id: `${fromNode.job.id}->${toNode.job.id}`,
        fromJobId: fromNode.job.id,
        toJobId: toNode.job.id,
        fromName: fromNode.job.name,
        toName: toNode.job.name,
        path: buildEdgePath(fromNode, toNode, longEdgeCount),
        kind: classifyEdge(fromNode.job, toNode.job),
      });
      if (toNode.column > fromNode.column + 1) longEdgeCount += 1;
    }
  }

  return { columns, nodes, edges, width, height };
}

export function nextDagNodeIndex(
  dag: PipelineDag,
  currentIndex: number,
  key: string,
): number | null {
  const count = dag.nodes.length;
  if (count === 0) {
    return null;
  }
  if (!Number.isInteger(currentIndex) || currentIndex < 0 || currentIndex >= count) {
    return null;
  }
  const current = dag.nodes[currentIndex];
  const currentColumn = dag.columns[current.column];
  switch (key) {
    case "ArrowDown": {
      const nextRow = Math.min(currentColumn.length - 1, current.row + 1);
      return currentColumn[nextRow].index;
    }
    case "ArrowUp": {
      const nextRow = Math.max(0, current.row - 1);
      return currentColumn[nextRow].index;
    }
    case "ArrowRight": {
      if (current.column >= dag.columns.length - 1) {
        return currentIndex;
      }
      return nearestNodeInColumn(dag.columns[current.column + 1], current.y);
    }
    case "ArrowLeft": {
      if (current.column <= 0) {
        return currentIndex;
      }
      return nearestNodeInColumn(dag.columns[current.column - 1], current.y);
    }
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}

function nearestNodeInColumn(column: readonly DagNode[], targetY: number): number {
  if (column.length === 0) {
    throw new Error("Invariant violation: cannot navigate to an empty column");
  }
  let best = column[0];
  let bestDistance = Math.abs(best.y - targetY);
  for (let i = 1; i < column.length; i += 1) {
    const distance = Math.abs(column[i].y - targetY);
    if (distance < bestDistance) {
      best = column[i];
      bestDistance = distance;
    }
  }
  return best.index;
}

export function formatDagNodeAnnouncement(node: DagNode): string {
  const state = jobStateLabel(node.job.state);
  const deps =
    node.dependencies.length > 0
      ? `depends on ${node.dependencies.join(", ")}`
      : "no upstream dependencies";
  return `${node.job.name}, ${state}, ${deps}.`;
}
