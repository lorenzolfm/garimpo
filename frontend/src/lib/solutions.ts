import { formatTimestampParts } from "$lib/format";
export const PROSE_MAX_LENGTH = 2000;
export const ISSUE_TITLE_MAX_LENGTH = 256;
export const INBOX_SHORTCUTS = [
  { keys: "j", label: "Next row of the inbox" },
  { keys: "k", label: "Previous row of the inbox" },
  { keys: "Enter", label: "Open the focused row" },
  { keys: "/", label: "Search the inbox" },
  { keys: "1 2 3", label: "Choose a solution" },
] as const;

export type SolutionLevelName = "low" | "medium" | "high";
export interface SolutionOptionView {
  title: string;
  summary: string;
  impact: string;
  scope: string;
  risk: string;
  riskLevel: SolutionLevelName;
  issueTitle: string;
  issueBody: string;
}
export function formatPoint(value: number): string {
  const isLarge = Math.abs(value) >= 10_000;
  return new Intl.NumberFormat("en-US", {
    notation: isLarge ? "compact" : "standard",
    maximumSignificantDigits: 4,
  }).format(value);
}

export interface ChartPointView {
  at: string;
  value: number;
}

export function chartOf(
  points: readonly ChartPointView[],
  width: number,
  height: number,
  line: number | null = null,
) {
  if (points.length < 2) {
    return null;
  }
  const times = points.map((point) => Date.parse(point.at));
  const values = points.map((point) => point.value);
  const [first, last] = [times[0], times[times.length - 1]];
  const steps = times.slice(1).map((time, index) => time - times[index]);
  const usual = [...steps].sort((one, other) => one - other)[Math.floor(steps.length / 2)];
  const shown = line === null ? values : [...values, line];
  const low = Math.min(0, ...shown);
  const high = Math.max(0, ...shown);
  const span = high - low || 1;
  const placed = points.map((point, index) => ({
    ...point,
    x: ((times[index] - first) / (last - first || 1)) * width,
    y: height - ((point.value - low) / span) * height,
  }));
  const path = placed
    .map(({ x, y }, index) => {
      const isGap = index === 0 || steps[index - 1] > usual * 1.5;
      return `${isGap ? "M" : "L"}${x.toFixed(1)} ${y.toFixed(1)}`;
    })
    .join("");
  const lineY = line === null ? null : height - ((line - low) / span) * height;
  return { placed, path, low, high, zeroY: height + (low / span) * height, lineY };
}

export function nearestChartPointIndex(
  placed: readonly { x: number }[],
  clientX: number,
  boxLeft: number,
  boxWidth: number,
  chartWidth: number,
): number | null {
  if (
    placed.length === 0 ||
    !Number.isFinite(clientX) ||
    !Number.isFinite(boxLeft) ||
    !Number.isFinite(boxWidth) ||
    boxWidth <= 0 ||
    !Number.isFinite(chartWidth) ||
    chartWidth <= 0
  ) {
    return null;
  }
  const x = ((clientX - boxLeft) / boxWidth) * chartWidth;
  if (!Number.isFinite(x)) {
    return null;
  }
  let closest = -1;
  let best = Number.POSITIVE_INFINITY;
  for (let index = 0; index < placed.length; index += 1) {
    const distance = Math.abs(placed[index].x - x);
    if (Number.isFinite(distance) && distance < best) {
      best = distance;
      closest = index;
    }
  }
  return closest === -1 ? null : closest;
}

export function stepChartPointIndex(key: string, current: number, count: number): number | null {
  if (!Number.isInteger(count) || count <= 0 || !Number.isInteger(current)) {
    return null;
  }
  const last = count - 1;
  const clamped = Math.max(0, Math.min(last, current));
  const largeStep = Math.max(1, Math.round(last / 10));
  switch (key) {
    case "ArrowLeft":
    case "ArrowDown":
      return Math.max(0, clamped - 1);
    case "ArrowRight":
    case "ArrowUp":
      return Math.min(last, clamped + 1);
    case "PageDown":
      return Math.max(0, clamped - largeStep);
    case "PageUp":
      return Math.min(last, clamped + largeStep);
    case "Home":
      return 0;
    case "End":
      return last;
    default:
      return null;
  }
}

export function formatChartAxisBounds(
  firstIso: string,
  lastIso: string,
  zone: string,
): [string, string] {
  const first = formatTimestampParts(firstIso, zone);
  const last = formatTimestampParts(lastIso, zone);
  if (first === null || last === null) {
    const formatFallback = (parts: ReturnType<typeof formatTimestampParts>): string =>
      parts === null
        ? "—"
        : `${parts.year}-${parts.month}-${parts.day} ${parts.hour}:${parts.minute}`;
    return [formatFallback(first), formatFallback(last)];
  }
  const firstDate = `${first.year}-${first.month}-${first.day}`;
  const lastDate = `${last.year}-${last.month}-${last.day}`;
  const firstHm = `${first.hour}:${first.minute}`;
  const lastHm = `${last.hour}:${last.minute}`;
  if (firstDate === lastDate) {
    const showSeconds = firstHm === lastHm || first.second !== "00" || last.second !== "00";
    return showSeconds
      ? [`${firstHm}:${first.second}`, `${lastHm}:${last.second}`]
      : [firstHm, lastHm];
  }
  if (first.year === last.year) {
    return [`${first.month}-${first.day} ${firstHm}`, `${last.month}-${last.day} ${lastHm}`];
  }
  return [`${firstDate} ${firstHm}`, `${lastDate} ${lastHm}`];
}

export function labelOf<Id extends string>(
  choices: readonly { id: Id; label: string }[],
  id: Id,
): string {
  const choice = choices.find((candidate) => candidate.id === id);
  if (choice === undefined) {
    throw new Error(`Invariant violation: no label for ${id}`);
  }
  return choice.label;
}

export function optionOfKey(key: string, count: number): number | null {
  const index = ["1", "2", "3"].indexOf(key);
  return index >= 0 && index < count ? index : null;
}
