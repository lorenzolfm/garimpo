import { isOpen, type AnalysisStateName } from "$lib/analyses";
import type { LoopRunView } from "$lib/loops";

export type DesignViewportName = "desktop" | "mobile";
export type DesignGoalName = "clarity" | "conversion" | "accessibility" | "consistency";
export type DesignCheckName = "contrast" | "labels" | "focus_order";

export interface DesignTokenView {
  value: string;
  uses: number;
}

export interface DesignSystemView {
  colors: DesignTokenView[];
  fonts: DesignTokenView[];
  typeSizes: DesignTokenView[];
  spacing: DesignTokenView[];
  radii: DesignTokenView[];
  components: DesignTokenView[];
  inconsistencies: string[];
}

export interface DesignScreenView {
  publicId: string;
  viewport: DesignViewportName;
  width: number;
  height: number;
}

export interface DesignRegionView {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface DesignCommentView {
  publicId: string;
  viewport: DesignViewportName;
  region: DesignRegionView | null;
  body: string;
  createdAt: string | null;
}

export interface DesignFindingView {
  check: DesignCheckName;
  blocks: boolean;
  viewport: DesignViewportName;
  element: string;
  detail: string;
}

export interface DesignVersionView {
  publicId: string;
  option: number;
  number: number;
  revisesNumber: number | null;
  rationale: string;
  improves: DesignGoalName[];
  html: string;
  css: string;
  accessible: boolean;
  findings: DesignFindingView[];
  screens: DesignScreenView[];
  comments: DesignCommentView[];
  issueTitle: string;
  issueBody: string;
  createdAt: string | null;
}

export interface DesignView {
  pageUrl: string;
  capturedAt: string | null;
  system: DesignSystemView;
  screens: DesignScreenView[];
  comments: DesignCommentView[];
  versions: DesignVersionView[];
  revision: LoopRunView | null;
  revisedVersion: string | null;
  chosenVersion: string | null;
  versionsPerOptionMax: number;
}

export const DESIGN_VIEWPORTS = [
  { value: "desktop", label: "Desktop" },
  { value: "mobile", label: "Mobile" },
] as const satisfies readonly { value: DesignViewportName; label: string }[];

export const CHECK_LABELS: Record<DesignCheckName, string> = {
  contrast: "Contrast",
  labels: "Labels",
  focus_order: "Focus order",
};

export const PAGE_BOARD = "page";

export interface Point {
  x: number;
  y: number;
}

export interface Size {
  width: number;
  height: number;
}

export interface Camera extends Point {
  scale: number;
}

export interface Board {
  id: string;
  title: string;
  version: DesignVersionView | null;
  screens: DesignScreenView[];
  comments: DesignCommentView[];
}

export interface PlacedBoard extends Board, Point, Size {}

export const SCALE_MIN = 0.05;
export const SCALE_MAX = 2;
export const BOARD_HEADER = 96;
export const SCREEN_GAP = 48;
const BOARD_GAP = 160;
const FIT_MARGIN = 24;
const COORDINATE_MAX = 200_000;
const PERMILLE = 1000;
const REGION_DRAG_MIN = 4;

export function boardsOf(design: DesignView): Board[] {
  const page: Board = {
    id: PAGE_BOARD,
    title: "Now",
    version: null,
    screens: design.screens,
    comments: design.comments,
  };
  const versions = design.versions.map((version) => ({
    id: version.publicId,
    title: versionTitle(version),
    version,
    screens: version.screens,
    comments: version.comments,
  }));
  return [page, ...versions];
}

export function versionTitle(version: Pick<DesignVersionView, "option" | "number">): string {
  return `Option ${version.option + 1}, version ${version.number}`;
}

export function boardSize(board: Pick<Board, "screens">): Size {
  const { screens } = board;
  const widths = screens.reduce((total, screen) => total + screen.width, 0);
  return {
    width: widths + SCREEN_GAP * Math.max(0, screens.length - 1),
    height: BOARD_HEADER + Math.max(0, ...screens.map((screen) => screen.height)),
  };
}

export function arrange(
  boards: readonly Board[],
  moved: Readonly<Record<string, Point>>,
): PlacedBoard[] {
  const columns = new Map<number, Board[]>();
  for (const board of boards) {
    const column = board.version === null ? -1 : board.version.option;
    columns.set(column, [...(columns.get(column) ?? []), board]);
  }
  const placed: PlacedBoard[] = [];
  let x = 0;
  for (const [, column] of [...columns].sort(([left], [right]) => left - right)) {
    let y = 0;
    let widest = 0;
    for (const board of column) {
      const size = boardSize(board);
      placed.push({ ...board, ...size, ...(moved[board.id] ?? { x, y }) });
      y += size.height + BOARD_GAP;
      widest = Math.max(widest, size.width);
    }
    x += widest + BOARD_GAP;
  }
  return placed;
}

export function sideBySide(boards: readonly Board[]): PlacedBoard[] {
  let x = 0;
  return boards.map((board) => {
    const size = boardSize(board);
    const placed = { ...board, ...size, x, y: 0 };
    x += size.width + BOARD_GAP;
    return placed;
  });
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

export function fit(boxes: readonly (Point & Size)[], view: Size): Camera {
  if (boxes.length === 0 || view.width <= 0 || view.height <= 0) {
    return { x: 0, y: 0, scale: 0.25 };
  }
  const left = Math.min(...boxes.map((box) => box.x));
  const top = Math.min(...boxes.map((box) => box.y));
  const width = Math.max(...boxes.map((box) => box.x + box.width)) - left;
  const height = Math.max(...boxes.map((box) => box.y + box.height)) - top;
  const room = {
    width: Math.max(1, view.width - 2 * FIT_MARGIN),
    height: Math.max(1, view.height - 2 * FIT_MARGIN),
  };
  const scale = clamp(
    Math.min(room.width / Math.max(1, width), room.height / Math.max(1, height)),
    SCALE_MIN,
    1,
  );
  return {
    x: (view.width - width * scale) / 2 - left * scale,
    y: (view.height - height * scale) / 2 - top * scale,
    scale,
  };
}

export function zoomAt(camera: Camera, at: Point, factor: number): Camera {
  const scale = clamp(camera.scale * factor, SCALE_MIN, SCALE_MAX);
  const ratio = scale / camera.scale;
  return {
    x: at.x - (at.x - camera.x) * ratio,
    y: at.y - (at.y - camera.y) * ratio,
    scale,
  };
}

export function pinchCamera(
  camera: Camera,
  prev: readonly [Point, Point],
  next: readonly [Point, Point],
  origin: Point,
): Camera {
  const prevMid = { x: (prev[0].x + prev[1].x) / 2, y: (prev[0].y + prev[1].y) / 2 };
  const nextMid = { x: (next[0].x + next[1].x) / 2, y: (next[0].y + next[1].y) / 2 };
  const panned: Camera = {
    ...camera,
    x: camera.x + (nextMid.x - prevMid.x),
    y: camera.y + (nextMid.y - prevMid.y),
  };
  const prevDistance = Math.hypot(prev[1].x - prev[0].x, prev[1].y - prev[0].y);
  const nextDistance = Math.hypot(next[1].x - next[0].x, next[1].y - next[0].y);
  if (prevDistance <= 0 || nextDistance <= 0) {
    return panned;
  }
  const at = { x: nextMid.x - origin.x, y: nextMid.y - origin.y };
  return zoomAt(panned, at, nextDistance / prevDistance);
}

export function moveBy(from: Point, delta: Point, scale: number): Point {
  return {
    x: clamp(Math.round(from.x + delta.x / scale), -COORDINATE_MAX, COORDINATE_MAX),
    y: clamp(Math.round(from.y + delta.y / scale), -COORDINATE_MAX, COORDINATE_MAX),
  };
}

export function regionBetween(from: Point, to: Point, size: Size): DesignRegionView | null {
  if (
    size.width <= 0 ||
    size.height <= 0 ||
    Math.abs(to.x - from.x) < REGION_DRAG_MIN ||
    Math.abs(to.y - from.y) < REGION_DRAG_MIN
  ) {
    return null;
  }
  const permille = (value: number, whole: number) =>
    clamp(Math.round((value / whole) * PERMILLE), 0, PERMILLE);
  const left = Math.min(permille(Math.min(from.x, to.x), size.width), PERMILLE - 1);
  const top = Math.min(permille(Math.min(from.y, to.y), size.height), PERMILLE - 1);
  const right = permille(Math.max(from.x, to.x), size.width);
  const bottom = permille(Math.max(from.y, to.y), size.height);
  return {
    left,
    top,
    width: Math.max(1, right - left),
    height: Math.max(1, bottom - top),
  };
}

export function parseArrangement(raw: string | null): Record<string, Point> {
  if (raw === null) {
    return {};
  }
  let stored: unknown;
  try {
    stored = JSON.parse(raw);
  } catch {
    return {};
  }
  if (typeof stored !== "object" || stored === null) {
    return {};
  }
  const isCoordinate = (value: unknown): value is number =>
    typeof value === "number" && Number.isFinite(value) && Math.abs(value) <= COORDINATE_MAX;
  const moved: Record<string, Point> = {};
  for (const [id, point] of Object.entries(stored)) {
    if (isCoordinate(point?.x) && isCoordinate(point?.y)) {
      moved[id] = { x: point.x, y: point.y };
    }
  }
  return moved;
}

const POLICY = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:";

export function sketchDocument(version: Pick<DesignVersionView, "html" | "css">): string {
  if (version.css.includes("<")) {
    throw new Error("Invariant violation: a style sheet has no markup");
  }
  return (
    `<!doctype html><html lang="en"><head><meta charset="utf-8">` +
    `<meta http-equiv="Content-Security-Policy" content="${POLICY}">` +
    `<meta name="viewport" content="width=device-width, initial-scale=1">` +
    `<style>${version.css}</style></head><body>${version.html}</body></html>`
  );
}

export function pickable(design: DesignView, option: number): DesignVersionView | null {
  const accessible = design.versions.filter(
    (version) => version.option === option && version.accessible,
  );
  return accessible.at(-1) ?? null;
}

export type PickedVersions = Readonly<Record<number, string>>;

export function versionToStart(
  design: DesignView,
  option: number,
  picks: PickedVersions,
): DesignVersionView | null {
  const picked = design.versions.find(
    (version) => version.option === option && version.publicId === picks[option],
  );
  return picked ?? pickable(design, option);
}

export function revisionBlocker(design: DesignView, version: DesignVersionView): string | null {
  if (design.revision !== null && isOpen(design.revision.state)) {
    return "The agent is already working on a revision.";
  }
  const ofOption = design.versions.filter((other) => other.option === version.option);
  if (ofOption.length >= design.versionsPerOptionMax) {
    return `This option has ${design.versionsPerOptionMax} versions, which is the most.`;
  }
  const hasSomethingToChange =
    version.comments.length > 0 || version.findings.length > 0 || design.comments.length > 0;
  return hasSomethingToChange ? null : "Comment on it first, so the agent knows what to change.";
}

export interface RevisionNews {
  state: AnalysisStateName;
  revised: DesignVersionView;
  result: DesignVersionView | null;
}

export function revisionNews(design: DesignView): RevisionNews | null {
  const { revision } = design;
  const revised = design.versions.find((version) => version.publicId === design.revisedVersion);
  if (revision === null || revised === undefined) {
    return null;
  }
  const results = design.versions.filter(
    (version) => version.option === revised.option && version.revisesNumber === revised.number,
  );
  const result = revision.state === "completed" ? (results.at(-1) ?? null) : null;
  return { state: revision.state, revised, result };
}

export function swatch(value: string): string | null {
  return /^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(value) ? value : null;
}
