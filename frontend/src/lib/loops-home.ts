import type { InboxRowView } from "$lib/inbox";

export type LoopKindName = "builtin-reliability" | "builtin-ci-speed" | "custom";
export type LoopHealthName = "critical" | "attention" | "healthy";
export type BuiltinLoopSlug = "reliability" | "ci-speed";
export type LoopSortName = "health" | "date" | "name";

export interface LoopCountsView {
  needsYou: number;
  inFlight: number;
  snoozed: number;
  done: number;
}

export interface LoopCardView {
  id: string;
  projectSlug: string;
  name: string;
  kind: LoopKindName;
  health: LoopHealthName;
  newByDay: number[];
  counts: LoopCountsView;
  topItems: InboxRowView[];
  paused: boolean;
  lastActivityAt: string | null;
  createdAt: string | null;
  loopPublicId: string | null;
}

export interface LoopsHomeView {
  loops: LoopCardView[];
  projectSlugs: string[];
  missing: string[];
  isCut: boolean;
  sentinelPaused: boolean;
}

export interface LoopsQuery {
  project: string | null;
  health: LoopHealthName | null;
  starred: boolean;
  sort: LoopSortName;
}

export const LOOP_HEALTH_OPTIONS = [
  { id: "critical", label: "Critical" },
  { id: "attention", label: "Attention" },
  { id: "healthy", label: "Healthy" },
] as const;

export const LOOP_SORT_OPTIONS = [
  { id: "health", label: "Health" },
  { id: "date", label: "Recent activity" },
  { id: "name", label: "Name" },
] as const;

export const BUILTIN_LOOPS = {
  reliability: {
    slug: "reliability" as BuiltinLoopSlug,
    name: "Reliability",
    description:
      "Sentinel findings, live sweeps, suggestion budgets, and self-learning proposals across your services.",
    kindFilter: "finding" as const,
  },
  "ci-speed": {
    slug: "ci-speed" as BuiltinLoopSlug,
    name: "CI speed and tests",
    description:
      "CI duration regressions, flaky jobs, and test health insights across your repositories.",
    kindFilter: "insight" as const,
  },
} as const;

export const LOOPS_SHORTCUTS = [
  { keys: "j", label: "Next loop card" },
  { keys: "k", label: "Previous loop card" },
  { keys: "Enter", label: "Open the focused loop" },
  { keys: "s", label: "Star or unstar the focused loop" },
] as const;

export const STARRED_LOOPS_STORAGE_KEY = "garimpo:starred-loops:v1";

const HEALTH_SET = new Set<string>(LOOP_HEALTH_OPTIONS.map((item) => item.id));
const SORT_SET = new Set<string>(LOOP_SORT_OPTIONS.map((item) => item.id));

const HEALTH_RANK: Readonly<Record<LoopHealthName, number>> = {
  critical: 3,
  attention: 2,
  healthy: 1,
};

export function isBuiltinLoopSlug(value: string): value is BuiltinLoopSlug {
  return value === "reliability" || value === "ci-speed";
}

export function isBuiltinLoopKind(kind: LoopKindName): boolean {
  return kind === "builtin-reliability" || kind === "builtin-ci-speed";
}

export function healthLabel(health: LoopHealthName): string {
  switch (health) {
    case "critical":
      return "Critical";
    case "attention":
      return "Attention";
    case "healthy":
      return "Healthy";
  }
}

export function parseLoopsQuery(params: URLSearchParams): LoopsQuery {
  const rawProject = params.get("project")?.trim() || null;
  const rawHealth = params.get("health")?.trim().toLowerCase() ?? "";
  const health = HEALTH_SET.has(rawHealth) ? (rawHealth as LoopHealthName) : null;
  const starred = params.get("starred") === "1" || params.get("starred") === "true";
  const rawSort = params.get("sort")?.trim().toLowerCase() ?? "";
  const sort = SORT_SET.has(rawSort) ? (rawSort as LoopSortName) : "health";
  return { project: rawProject, health, starred, sort };
}

export function loopsHref(current: LoopsQuery, change: Partial<LoopsQuery> = {}): string {
  const next: LoopsQuery = { ...current, ...change };
  const params = new URLSearchParams();
  if (next.project) {
    params.set("project", next.project);
  }
  if (next.health) {
    params.set("health", next.health);
  }
  if (next.starred) {
    params.set("starred", "1");
  }
  if (next.sort !== "health") {
    params.set("sort", next.sort);
  }
  const query = params.toString();
  return query ? `/loops?${query}` : "/loops";
}

export function builtinLoopHref(
  builtin: BuiltinLoopSlug,
  options: {
    project?: string | null;
    tab?: string | null;
    tray?: string | null;
    state?: string | null;
  } = {},
): string {
  const params = new URLSearchParams();
  if (options.project) {
    params.set("project", options.project);
  }
  if (options.tab && options.tab !== "items") {
    params.set("tab", options.tab);
  }
  if (options.tray && options.tray !== "needs-you") {
    params.set("tray", options.tray);
  }
  if (options.state) {
    params.set("state", options.state);
  }
  const query = params.toString();
  return query ? `/loops/${builtin}?${query}` : `/loops/${builtin}`;
}

export function loopCardHref(
  card: Pick<LoopCardView, "kind" | "projectSlug" | "loopPublicId">,
): string {
  if (card.kind === "builtin-reliability") {
    return builtinLoopHref("reliability", { project: card.projectSlug });
  }
  if (card.kind === "builtin-ci-speed") {
    return builtinLoopHref("ci-speed", { project: card.projectSlug });
  }
  return `/projects/${encodeURIComponent(card.projectSlug)}/loops/${encodeURIComponent(card.loopPublicId ?? "")}`;
}

function isoTime(iso: string | null): number {
  if (!iso) {
    return 0;
  }
  const parsed = Date.parse(iso);
  return Number.isNaN(parsed) ? 0 : parsed;
}

export function filterAndSortLoops(
  cards: readonly LoopCardView[],
  query: LoopsQuery,
  starredIds: ReadonlySet<string>,
): LoopCardView[] {
  const filtered = cards.filter((card) => {
    if (query.project && card.projectSlug !== query.project) {
      return false;
    }
    if (query.health && card.health !== query.health) {
      return false;
    }
    if (query.starred && !starredIds.has(card.id)) {
      return false;
    }
    return true;
  });

  return filtered.sort((left, right) => {
    if (query.sort === "name") {
      return (
        left.name.localeCompare(right.name, undefined, { sensitivity: "base" }) ||
        left.projectSlug.localeCompare(right.projectSlug)
      );
    }
    if (query.sort === "date") {
      const leftTime = Math.max(isoTime(left.lastActivityAt), isoTime(left.createdAt));
      const rightTime = Math.max(isoTime(right.lastActivityAt), isoTime(right.createdAt));
      return (
        rightTime - leftTime ||
        HEALTH_RANK[right.health] - HEALTH_RANK[left.health] ||
        left.name.localeCompare(right.name)
      );
    }
    return (
      HEALTH_RANK[right.health] - HEALTH_RANK[left.health] ||
      right.counts.needsYou - left.counts.needsYou ||
      left.projectSlug.localeCompare(right.projectSlug) ||
      left.name.localeCompare(right.name)
    );
  });
}

export interface SparklineGeometry {
  polyline: string;
  area: string;
  max: number;
  total: number;
}

export function sparklineGeometry(
  values: readonly number[],
  width = 88,
  height = 24,
): SparklineGeometry {
  const count = values.length;
  if (count === 0) {
    return { polyline: "", area: "", max: 0, total: 0 };
  }
  const padY = 2;
  const usableHeight = Math.max(1, height - padY * 2);
  let max = 0;
  let total = 0;
  for (const value of values) {
    if (value > max) {
      max = value;
    }
    total += value;
  }
  const stepX = count === 1 ? 0 : width / (count - 1);
  const points: string[] = [];
  for (let index = 0; index < count; index += 1) {
    const x = Number((index * stepX).toFixed(1));
    const ratio = max > 0 ? values[index] / max : 0;
    const y = Number((height - padY - ratio * usableHeight).toFixed(1));
    points.push(`${x},${y}`);
  }
  const polyline = points.join(" ");
  const area = `0,${height} ${polyline} ${width},${height}`;
  return { polyline, area, max, total };
}

export function readStarredLoopIds(
  storage: Pick<Storage, "getItem"> | null | undefined,
): Set<string> {
  if (!storage) {
    return new Set();
  }
  try {
    const raw = storage.getItem(STARRED_LOOPS_STORAGE_KEY);
    if (!raw) {
      return new Set();
    }
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) {
      return new Set();
    }
    return new Set(parsed.filter((item): item is string => typeof item === "string"));
  } catch {
    return new Set();
  }
}

export function writeStarredLoopIds(
  storage: Pick<Storage, "setItem"> | null | undefined,
  ids: ReadonlySet<string>,
): void {
  if (!storage) {
    return;
  }
  try {
    storage.setItem(STARRED_LOOPS_STORAGE_KEY, JSON.stringify([...ids]));
  } catch {
    // Ignore storage quota or private-mode failures.
  }
}
