import type {
  AnalysisFailureName,
  AnalysisRejectionName,
  AnalysisStateName,
  AnalysisTriggerName,
} from "$lib/analyses";
import type { DesignView } from "$lib/design-canvas";

export const LOOP_NAME_MAX_LENGTH = 80;
export const PROSE_MAX_LENGTH = 2000;
export const CONTEXT_BODY_MAX_LENGTH = 8192;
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
  { id: "design_system", label: "Design system" },
] as const;
export type ContextKindName = (typeof CONTEXT_KINDS)[number]["id"];
export type WritableContextKindName = Exclude<ContextKindName, "design_system">;
export const WRITABLE_CONTEXT_KINDS = CONTEXT_KINDS.filter(
  (kind): kind is Extract<typeof kind, { id: WritableContextKindName }> =>
    kind.id !== "design_system",
);

export const INBOX_TRAYS = [
  { id: "needs-you", label: "Needs you" },
  { id: "in-flight", label: "In flight" },
  { id: "done", label: "Done" },
] as const;
export type InboxTrayName = (typeof INBOX_TRAYS)[number]["id"];

export const SUGGESTION_OUTCOMES = [
  { id: "worked", label: "It worked" },
  { id: "did_not_work", label: "It didn't work" },
  { id: "unclear", label: "Can't tell" },
] as const;
export type SuggestionOutcomeName = (typeof SUGGESTION_OUTCOMES)[number]["id"];

export const SUGGESTION_SHORTCUTS = [
  { keys: "j", label: "Next suggestion in the inbox" },
  { keys: "k", label: "Previous suggestion in the inbox" },
  { keys: "Enter", label: "Open the focused suggestion" },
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
};

export const TRUSTWORTHY_TESTS: Readonly<LoopSettingsView> = {
  ...NEW_LOOP,
  name: "Trustworthy tests",
  objective:
    "Keep the test suite trustworthy. Look for tests that fail and then pass without a change, " +
    "failures that nobody could act on, and slow tests that prove little. Suggest the change " +
    "that lets people believe a red run again.",
  reads: ["runs", "job_logs", "tests", "insights"],
};

export const BETTER_PAGE: Readonly<LoopSettingsView> = {
  ...NEW_LOOP,
  name: "A better page",
  objective:
    "Make this page clearer and easier to use for the people who open it. Keep the brand, reuse " +
    "the components that the page already has, and fix what is hard to read or to reach with a " +
    "keyboard.",
  cadence: "manual",
  reads: [],
  runsPerWeekMax: 20,
  tokensPerWeekMax: 10_000_000,
};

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

export const BOARD_COLUMNS: readonly {
  id: string;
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

export function parseTray(raw: string | null): InboxTrayName {
  return INBOX_TRAYS.find((tray) => tray.id === raw)?.id ?? "needs-you";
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

export function nextRowIndex(key: string, current: number, count: number): number | null {
  if (count === 0 || (key !== "j" && key !== "k")) {
    return null;
  }
  if (current < 0) {
    return key === "j" ? 0 : count - 1;
  }
  return Math.min(count - 1, Math.max(0, current + (key === "j" ? 1 : -1)));
}

export function optionOfKey(key: string, count: number): number | null {
  const index = ["1", "2", "3"].indexOf(key);
  return index >= 0 && index < count ? index : null;
}
