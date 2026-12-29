import type {
  AnalysisFailureName,
  AnalysisRejectionName,
  AnalysisStateName,
  AnalysisTriggerName,
} from "$lib/analyses";
import type { DesignScreenView, DesignView } from "$lib/design-canvas";
import { formatTimestampParts } from "$lib/format";

export const LOOP_NAME_MAX_LENGTH = 80;
export const PROSE_MAX_LENGTH = 2000;
export const CONTEXT_BODY_MAX_LENGTH = 8192;
export const CONTEXT_FILE_PATH_MAX_LENGTH = 256;
export const CONTEXT_FILE_BYTES_MAX = 32 * 1024;
export const ISSUE_TITLE_MAX_LENGTH = 256;
export const RUNS_PER_WEEK_MAX = 35;
export const TOKENS_PER_WEEK_MIN = 100_000;
export const TOKENS_PER_WEEK_MAX = 100_000_000;

export const LOOP_CADENCES = [
  { id: "manual", label: "Only by hand" },
  { id: "daily", label: "Every day" },
  { id: "weekly", label: "Every week" },
] as const;
export type LoopCadenceName = (typeof LOOP_CADENCES)[number]["id"];

export const LOOP_READS = [
  { id: "runs", label: "Runs", description: "Runs, jobs, commits and branch names" },
  { id: "job_logs", label: "Job logs", description: "The log of each job, secrets masked" },
  { id: "tests", label: "Fuzzing and mutants", description: "Crashes, targets and results" },
  { id: "signals", label: "Signals", description: "Metrics, logs and traces of its services" },
  { id: "insights", label: "Insights", description: "What garimpo already found in CI timings" },
] as const;
export type LoopReadName = (typeof LOOP_READS)[number]["id"];

export const EVIDENCE_READS: readonly LoopReadName[] = ["runs", "tests", "signals"];

export const CONTEXT_KINDS = [
  { id: "link", label: "Link" },
  { id: "note", label: "Note" },
  { id: "instruction", label: "Instruction" },
  { id: "repo_file", label: "Repository file" },
  { id: "design_system", label: "Design system" },
] as const;
export type ContextKindName = (typeof CONTEXT_KINDS)[number]["id"];
export type WritableContextKindName = Exclude<ContextKindName, "design_system">;
export const WRITABLE_CONTEXT_KINDS = CONTEXT_KINDS.filter(
  (kind): kind is Extract<typeof kind, { id: WritableContextKindName }> =>
    kind.id !== "design_system",
);

export const SUGGESTION_OUTCOMES = [
  { id: "worked", label: "It worked" },
  { id: "did_not_work", label: "It didn't work" },
  { id: "unclear", label: "Can't tell" },
] as const;
export type SuggestionOutcomeName = (typeof SUGGESTION_OUTCOMES)[number]["id"];

export const INBOX_SHORTCUTS = [
  { keys: "j", label: "Next row of the inbox" },
  { keys: "k", label: "Previous row of the inbox" },
  { keys: "Enter", label: "Open the focused row" },
  { keys: "/", label: "Search the inbox" },
  { keys: "1 2 3", label: "Choose an option of a suggestion" },
] as const;

export type SuggestionStateName =
  | "new"
  | "started"
  | "in_progress"
  | "ready_for_review"
  | "merged"
  | "closed"
  | "reflected"
  | "dismissed";

export type SuggestionLevelName = "low" | "medium" | "high";

export interface LoopSettingsView {
  name: string;
  objective: string;
  cadence: LoopCadenceName;
  reads: LoopReadName[];
  runsPerWeekMax: number;
  tokensPerWeekMax: number;
  pageUrl: string | null;
  template: string | null;
  tour: TourPageView[];
}

export interface TourPageView {
  url: string;
  label: string;
  isCompetitor: boolean;
}

export type ContextFileStatusName = "loaded" | "missing" | "oversized" | "unreadable";

export interface ContextFileView {
  title: string;
  filePath: string;
  commitSha: string | null;
  byteLen: number | null;
  status: ContextFileStatusName;
}

export interface LoopRunView {
  publicId: string;
  trigger: AnalysisTriggerName;
  state: AnalysisStateName;
  attempts: number;
  model: string | null;
  tokens: number;
  costMicrousd: number | null;
  lastFailure: AnalysisFailureName | null;
  summary: string | null;
  requestedAt: string | null;
  finishedAt: string | null;
  rejections: { title: string; reason: AnalysisRejectionName }[];
  contextFiles: ContextFileView[];
}

export interface LoopView {
  publicId: string;
  settings: LoopSettingsView;
  paused: boolean;
  runsUsed: number;
  tokensUsed: number;
  costMicrousd: number | null;
  spent: "runs" | "tokens" | null;
  lastRun: LoopRunView | null;
  newSuggestions: number;
}

export interface ContextItemView {
  publicId: string;
  kind: ContextKindName;
  title: string;
  url: string | null;
  body: string | null;
  filePath: string | null;
  asInstruction: boolean;
}

export interface SuggestionView {
  publicId: string;
  title: string;
  problem: string;
  impact: SuggestionLevelName;
  state: SuggestionStateName;
  issueNumber: number | null;
  issueUrl: string | null;
  pullRequestNumber: number | null;
  pullRequestUrl: string | null;
  dismissReason: string | null;
  outcome: SuggestionOutcomeName | null;
  outcomeNote: string | null;
  createdAt: string | null;
  stateChangedAt: string | null;
}

export interface InboxItemView {
  suggestion: SuggestionView;
  loopPublicId: string;
  loopName: string;
  projectSlug: string;
}

export interface SuggestionOptionView {
  title: string;
  summary: string;
  impact: string;
  scope: string;
  risk: string;
  riskLevel: SuggestionLevelName;
  issueTitle: string;
  issueBody: string;
}

export interface SuggestionSignalView {
  note: string;
  query: string;
  measure: string;
  series: string | null;
  citedValue: number;
  observedValue: number;
  windowStart: string | null;
  windowEnd: string | null;
  points: ChartPointView[];
}

export interface SuggestionPageView {
  url: string;
  label: string;
  isCompetitor: boolean;
  note: string;
  screen: DesignScreenView;
  capturedAt: string | null;
  item: { area: string; element: string; detail: string } | null;
  measure: { name: string; value: number } | null;
}

export interface ComparedRowView {
  aspect: string;
  ours: string;
  theirs: string;
}

export interface SuggestionRunView {
  note: string;
  runId: string;
  state: string;
  refName: string;
  headSha: string;
  createdAt: string | null;
}

export interface SuggestionDetailView {
  item: InboxItemView;
  options: SuggestionOptionView[];
  recommended: number;
  chosen: number | null;
  signals: SuggestionSignalView[];
  runs: SuggestionRunView[];
  pages: SuggestionPageView[];
  comparison: ComparedRowView[];
  events: { state: SuggestionStateName; at: string | null }[];
  issueFooter: string;
  repository: string;
  canFile: boolean;
  beingStarted: boolean;
  startWasInterrupted: boolean;
  design: DesignView | null;
}

export const NEW_LOOP: Readonly<LoopSettingsView> = {
  name: "",
  objective: "",
  cadence: "weekly",
  reads: ["runs", "job_logs", "insights"],
  runsPerWeekMax: 3,
  tokensPerWeekMax: 5_000_000,
  pageUrl: null,
  template: null,
  tour: [],
};

export const TOUR_PAGES_MAX = 8;
export const OWN_LOOP = "own";
export const ALL_TEMPLATES = "all";
export const REDESIGN_TEMPLATE = "better-page";
const REDESIGN_OBJECTIVE_MAX_LENGTH = 1_000;

export const LOOP_TEMPLATE_AREAS = [
  { id: "product", label: "Product" },
  { id: "growth", label: "Growth" },
  { id: "engineering", label: "Engineering" },
] as const;
export type LoopTemplateAreaName = (typeof LOOP_TEMPLATE_AREAS)[number]["id"];

export type LoopTemplatePagesName =
  "unused" | "optional" | "needed" | "needed_with_competitors" | "redesigned";

export interface LoopTemplateView {
  slug: string;
  area: LoopTemplateAreaName;
  purpose: string;
  evidence: string;
  pages: LoopTemplatePagesName;
  settings: LoopSettingsView;
}

export function templatesByArea(templates: readonly LoopTemplateView[]) {
  return LOOP_TEMPLATE_AREAS.map((area) => ({
    ...area,
    templates: templates.filter((template) => template.area === area.id),
  })).filter((area) => area.templates.length > 0);
}

export function chosenTemplate(
  templates: readonly LoopTemplateView[],
  query: URLSearchParams,
): { slug: string; template: LoopTemplateView | null; settings: LoopSettingsView } | null {
  const slug = query.get("template");
  const template = templates.find((candidate) => candidate.slug === slug) ?? null;
  if (slug === null || (template === null && slug !== OWN_LOOP)) {
    return null;
  }
  const settings = { ...(template?.settings ?? NEW_LOOP) };
  if (template?.pages === "redesigned") {
    const page = query.get("page") ?? "";
    const wish = query.get("objective")?.trim() ?? "";
    settings.pageUrl = page.startsWith("https://") ? page : null;
    settings.objective = [settings.objective, wish]
      .filter((text) => text !== "")
      .join("\n\n")
      .slice(0, PROSE_MAX_LENGTH);
  }
  return { slug, template, settings };
}

export function redesignHref(
  projectSlug: string,
  pageUrl: string,
  suggestion: Pick<SuggestionView, "title" | "problem">,
): string {
  const query = new URLSearchParams({
    template: REDESIGN_TEMPLATE,
    page: pageUrl,
    objective: `Solve this: ${suggestion.title}\n\n${suggestion.problem}`.slice(
      0,
      REDESIGN_OBJECTIVE_MAX_LENGTH,
    ),
  });
  return `/projects/${projectSlug}/loops?${query}#new-loop`;
}

type Asks = "no" | "optional" | "required";

export function pagesAsked(
  pages: LoopTemplatePagesName | null,
  settings: Pick<LoopSettingsView, "pageUrl" | "tour">,
): { redesign: Asks; own: Asks; competitors: Asks } {
  const has = {
    redesign: settings.pageUrl !== null,
    own: settings.tour.length > 0,
    competitors: settings.tour.some((page) => page.isCompetitor),
  };
  const asks: Record<LoopTemplatePagesName | "any", Record<keyof typeof has, Asks>> = {
    any: { redesign: "optional", own: "optional", competitors: "optional" },
    unused: { redesign: "no", own: "no", competitors: "no" },
    optional: { redesign: "no", own: "optional", competitors: "no" },
    needed: { redesign: "no", own: "required", competitors: "no" },
    needed_with_competitors: { redesign: "no", own: "required", competitors: "required" },
    redesigned: { redesign: "required", own: "no", competitors: "no" },
  };
  const asked = asks[pages ?? "any"];
  const shown = (field: keyof typeof has): Asks =>
    asked[field] === "no" && has[field] ? "optional" : asked[field];
  return { redesign: shown("redesign"), own: shown("own"), competitors: shown("competitors") };
}

export function isTourUrl(url: string): boolean {
  return url.startsWith("https://") && !/\s/.test(url) && URL.canParse(url);
}

function labelOfPage(url: URL, isCompetitor: boolean): string {
  const place = url.pathname === "/" ? "" : url.pathname.replace(/\/$/, "");
  const label = isCompetitor ? `${url.hostname}${place}` : place || "Home";
  return label.slice(0, LOOP_NAME_MAX_LENGTH);
}

export function readTour(own: string, competitors: string): TourPageView[] | string {
  const tour: TourPageView[] = [];
  for (const [text, isCompetitor] of [
    [own, false],
    [competitors, true],
  ] as const) {
    for (const line of text.split("\n").map((raw) => raw.trim())) {
      if (line === "") {
        continue;
      }
      const [address, ...rest] = line.split("|");
      const url = address.trim();
      if (!isTourUrl(url)) {
        return `Each page needs an https:// address. Check "${line}".`;
      }
      const label = rest.join("|").trim() || labelOfPage(new URL(url), isCompetitor);
      if (label.length > LOOP_NAME_MAX_LENGTH) {
        return `The name of a page has at most ${LOOP_NAME_MAX_LENGTH} characters.`;
      }
      if (tour.some((page) => page.url === url)) {
        return `The page ${url} is in the list twice.`;
      }
      tour.push({ url, label, isCompetitor });
    }
  }
  if (tour.length > TOUR_PAGES_MAX) {
    return `A loop visits at most ${TOUR_PAGES_MAX} pages, with those of competitors.`;
  }
  if (tour.length > 0 && tour.every((page) => page.isCompetitor)) {
    return "Add a page of this product to compare the competitors with.";
  }
  return tour;
}

const PAGE_MEASURES: Record<string, { label: string; unit: string }> = {
  ttfb_ms: { label: "Time to first byte", unit: " ms" },
  fcp_ms: { label: "First contentful paint", unit: " ms" },
  lcp_ms: { label: "Largest contentful paint", unit: " ms" },
  cls: { label: "Layout shift", unit: "" },
  load_ms: { label: "Load time", unit: " ms" },
  blocking_ms: { label: "Blocking time", unit: " ms" },
  requests: { label: "Requests", unit: "" },
  transfer_kb: { label: "Transferred", unit: " KB" },
  script_kb: { label: "Scripts", unit: " KB" },
  style_kb: { label: "Styles", unit: " KB" },
  image_kb: { label: "Images", unit: " KB" },
  font_kb: { label: "Fonts", unit: " KB" },
  dom_elements: { label: "Elements", unit: "" },
};

export function measureText(measure: { name: string; value: number }): string {
  const { label, unit } = PAGE_MEASURES[measure.name] ?? { label: measure.name, unit: "" };
  return `${label}: ${measure.value.toLocaleString("en-US", { maximumFractionDigits: 3 })}${unit}`;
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

type Tone = "ok" | "error" | "warning" | "info" | "neutral";

const STATES: Record<SuggestionStateName, { tone: Tone; label: string }> = {
  new: { tone: "warning", label: "New" },
  started: { tone: "info", label: "Started" },
  in_progress: { tone: "info", label: "In progress" },
  ready_for_review: { tone: "warning", label: "Ready for review" },
  merged: { tone: "ok", label: "Merged" },
  closed: { tone: "neutral", label: "Closed" },
  reflected: { tone: "ok", label: "Reflected" },
  dismissed: { tone: "neutral", label: "Dismissed" },
};

export function suggestionBadge(state: SuggestionStateName): { tone: Tone; label: string } {
  return STATES[state];
}

const NEXT_STEPS: Record<SuggestionStateName, string> = {
  new: "Pick an option and start it, or dismiss it with a reason.",
  started: "The issue is filed. No pull request closes it yet.",
  in_progress: "A draft pull request will close the issue.",
  ready_for_review: "Review the pull request.",
  merged: "Say whether it worked, so the loop learns from it.",
  closed: "The issue closed without a merge. Say what happened.",
  reflected: "Done. The loop reads this outcome before each run.",
  dismissed: "Done. The loop reads this reason before each run.",
};

export function nextStep(state: SuggestionStateName): string {
  return NEXT_STEPS[state];
}

export type BoardColumnId = "new" | "progress" | "review" | "reflect" | "done";

export const BOARD_COLUMNS: readonly {
  id: BoardColumnId;
  label: string;
  empty: string;
  states: readonly SuggestionStateName[];
}[] = [
  { id: "new", label: "New", empty: "Nothing to decide", states: ["new"] },
  {
    id: "progress",
    label: "In progress",
    empty: "Nothing started",
    states: ["started", "in_progress"],
  },
  {
    id: "review",
    label: "Ready for review",
    empty: "Nothing to review",
    states: ["ready_for_review"],
  },
  { id: "reflect", label: "Reflect", empty: "Nothing shipped yet", states: ["merged", "closed"] },
  { id: "done", label: "Done", empty: "Nothing done yet", states: ["reflected", "dismissed"] },
];

export function boardOf(suggestions: readonly SuggestionView[]) {
  return BOARD_COLUMNS.map((column) => ({
    ...column,
    suggestions: suggestions.filter((suggestion) => column.states.includes(suggestion.state)),
  }));
}

const IMPACTS: Record<SuggestionLevelName, string> = {
  low: "Low impact",
  medium: "Medium impact",
  high: "High impact",
};

export function impactText(impact: SuggestionLevelName): string {
  return IMPACTS[impact];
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

export function formatTokens(tokens: number): string {
  return new Intl.NumberFormat("en-US", {
    notation: "compact",
    maximumFractionDigits: 1,
  }).format(tokens);
}

export function formatCost(microusd: number): string {
  const dollars = microusd / 1_000_000;
  return dollars > 0 && dollars < 0.01 ? "under $0.01" : `$${dollars.toFixed(2)}`;
}

export function usageText(loop: LoopView): string {
  const cost = loop.costMicrousd === null ? "" : ` · ${formatCost(loop.costMicrousd)}`;
  return (
    `${loop.runsUsed} of ${loop.settings.runsPerWeekMax} runs · ` +
    `${formatTokens(loop.tokensUsed)} of ${formatTokens(loop.settings.tokensPerWeekMax)} ` +
    `tokens${cost}`
  );
}

export function isRunOpen(run: LoopRunView | null | undefined): boolean {
  return run?.state === "queued" || run?.state === "leased" || run?.state === "verifying";
}

export function runBlocker(loop: LoopView): string | null {
  if (loop.paused) {
    return "Resume this loop to run it.";
  }
  if (isRunOpen(loop.lastRun)) {
    return "A run is already going.";
  }
  if (loop.spent !== null) {
    return `This loop used its ${loop.spent} of the last 7 days. Raise the budget or wait.`;
  }
  return null;
}

export function shipCommand(issueUrl: string): string {
  if (!/^https?:\/\/[A-Za-z0-9._~:/-]+$/.test(issueUrl)) {
    throw new Error("Invariant violation: an issue address has only plain characters");
  }
  return `lune start --ship ${issueUrl}`;
}

export function optionOfKey(key: string, count: number): number | null {
  const index = ["1", "2", "3"].indexOf(key);
  return index >= 0 && index < count ? index : null;
}

const REPO_FILE_PATH_RE = /^[A-Za-z0-9/._-]+$/;

export function isSafeRepoFilePath(path: string): boolean {
  if (path.length === 0 || path.length > CONTEXT_FILE_PATH_MAX_LENGTH) {
    return false;
  }
  if (!REPO_FILE_PATH_RE.test(path)) {
    return false;
  }
  if (path.startsWith("/") || path.endsWith("/") || path.includes("//")) {
    return false;
  }
  return path.split("/").every((segment) => segment !== "" && segment !== "." && segment !== "..");
}

export function shortSha(sha: string): string {
  return sha.slice(0, 7);
}

export function formatBytesKiB(bytes: number): string {
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  return `${(bytes / 1024).toFixed(1)} KiB`;
}

const CONTEXT_FILE_STATUSES: Record<ContextFileStatusName, { tone: Tone; label: string }> = {
  loaded: { tone: "ok", label: "Loaded" },
  missing: { tone: "warning", label: "Missing" },
  oversized: { tone: "warning", label: "Oversized" },
  unreadable: { tone: "warning", label: "Unreadable" },
};

export function contextFileStatusBadge(status: ContextFileStatusName): {
  tone: Tone;
  label: string;
} {
  return CONTEXT_FILE_STATUSES[status];
}

export function contextFileWarning(file: ContextFileView): string {
  const limitKiB = CONTEXT_FILE_BYTES_MAX / 1024;
  switch (file.status) {
    case "missing":
      return `${file.filePath} was not found on the default branch`;
    case "oversized":
      return file.byteLen !== null
        ? `${file.filePath} exceeded ${limitKiB} KiB (${formatBytesKiB(file.byteLen)})`
        : `${file.filePath} exceeded ${limitKiB} KiB`;
    case "unreadable":
      return `${file.filePath} could not be read`;
    case "loaded":
      return file.commitSha ? `${file.filePath} at ${shortSha(file.commitSha)}` : file.filePath;
  }
}

export function latestRunContextFiles(
  loops: readonly { lastRun: Pick<LoopRunView, "requestedAt" | "contextFiles"> | null }[],
): ContextFileView[] {
  let latest: Pick<LoopRunView, "requestedAt" | "contextFiles"> | null = null;
  let latestTime = Number.NEGATIVE_INFINITY;
  for (const loop of loops) {
    const run = loop.lastRun;
    if (!run || run.contextFiles.length === 0) {
      continue;
    }
    const parsed = run.requestedAt ? Date.parse(run.requestedAt) : 0;
    const at = Number.isFinite(parsed) ? parsed : 0;
    if (latest === null || at > latestTime) {
      latest = run;
      latestTime = at;
    }
  }
  return latest?.contextFiles ?? [];
}
