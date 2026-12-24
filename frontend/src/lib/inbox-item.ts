import type { StatusTone } from "$lib/components/ui";
import type { FixView, PlanView, ProposalView } from "$lib/fix-check";
import type { InboxKindName, InboxMemberView, InboxStateName } from "$lib/inbox";
import type { ChartPointView } from "$lib/loops";

export const ARCHIVE_REASONS = [
  {
    id: "not-worth-it",
    label: "Not worth it",
    meaning: "It is true, but nobody should spend time.",
  },
  { id: "expected", label: "Expected", meaning: "It is true, and it is meant to be so." },
  { id: "wrong", label: "Wrong", meaning: "It isn't true, or the evidence doesn't show it." },
] as const;
export type ArchiveReasonName = (typeof ARCHIVE_REASONS)[number]["id"];

export const ARCHIVE_NOTE_MAX_LENGTH = 1_000;
export const SOLUTIONS_MAX = 3;
export const STARTED_POLL_MS = 3_000;
export const STARTED_POLLS_MAX = 40;

export const ITEM_TABS = [
  { id: "solutions", label: "Solutions" },
  { id: "activity", label: "Activity" },
  { id: "evidence", label: "Evidence" },
] as const;
export type ItemTabName = (typeof ITEM_TABS)[number]["id"];

export type LevelName = "low" | "medium" | "high";
export type OriginName = "investigation" | "model" | "runbook" | "rules" | "loop";
export type VerbName = "open" | "comment" | "reopen" | "note" | "note-and-close";

export interface ClaimView {
  text: string;
  sourceIds: string[];
}

export interface SourceView {
  id: string;
  label: string;
  text: string;
  url: string | null;
  at: string | null;
}

export interface RatingView {
  level: LevelName | null;
  note: string;
}

export interface SolutionView {
  option: number;
  title: string;
  summary: string;
  impact: RatingView;
  scope: RatingView;
  risk: RatingView;
  issueTitle: string;
  issueBody: string;
  checks: ProposalView[];
}

export interface ReadyView {
  verb: VerbName;
  repository: string;
  issueNumber: string | null;
  labels: string[];
  ending: string;
  digest: string | null;
  fixedText: string | null;
  warning: string | null;
}

export type StartView =
  { kind: "ready"; ready: ReadyView } | { kind: "queued" } | { kind: "blocked"; reason: string };

export interface ItemChartView {
  label: string;
  points: ChartPointView[];
  line: { label: string; value: number } | null;
}

export interface EventView {
  at: string;
  title: string;
  text: string;
  points: string[];
  url: string | null;
  isByPerson: boolean;
  email: string | null;
}

export interface NeighbourView {
  kind: InboxKindName;
  id: string;
  title: string;
}

export interface SameProblemView extends NeighbourView {
  isUnderWay: boolean;
}

export interface ItemView {
  member: InboxMemberView;
  goal: string;
  claims: ClaimView[];
  sources: SourceView[];
  solutions: SolutionView[];
  recommended: number;
  chosen: number | null;
  origin: OriginName;
  start: StartView;
  plan: PlanView | null;
  fix: FixView | null;
  chart: ItemChartView | null;
  activity: string;
  events: EventView[];
  isHearted: boolean;
  canUnmute: boolean;
  sameProblem: SameProblemView[];
  coveringFinding: string | null;
  previous: NeighbourView | null;
  next: NeighbourView | null;
}

export type TagName = "impact" | "scope" | "risk";

export interface TagView {
  tone: StatusTone;
  label: string;
}

const LEVELS: Record<LevelName, string> = { low: "Low", medium: "Medium", high: "High" };

const TONES: Record<TagName, Record<LevelName, StatusTone>> = {
  impact: { high: "ok", medium: "info", low: "neutral" },
  scope: { high: "warning", medium: "neutral", low: "ok" },
  risk: { high: "error", medium: "warning", low: "ok" },
};

const TAGS: Record<TagName, string> = { impact: "Impact", scope: "Scope", risk: "Risk" };

export function tagView(tag: TagName, level: LevelName | null): TagView {
  return level === null
    ? { tone: "neutral", label: `${TAGS[tag]}: not rated` }
    : { tone: TONES[tag][level], label: `${TAGS[tag]}: ${LEVELS[level]}` };
}

export function solutionHeading(index: number, count: number): string {
  if (index === 0) {
    return "Recommended solution";
  }
  return count > 2 ? `Alternate approach ${index}` : "Alternate approach";
}

export function solutionLetter(index: number): string {
  return ["A", "B", "C"][index] ?? String(index + 1);
}

const ORIGINS: Record<OriginName, string> = {
  investigation:
    "The analyst wrote this after it looked into the finding. garimpo measured the evidence again.",
  model: "A model wrote this from the evidence that garimpo gave it. Read it before you start it.",
  runbook:
    "No model wrote this. It is the evidence and the runbook, for you or an agent to work from.",
  rules: "garimpo's rules wrote this from what they measured.",
  loop: "An agent wrote this from data that others can influence, so read it before you start it.",
};

export function originText(origin: OriginName): string {
  return ORIGINS[origin];
}

function issueText({ repository, issueNumber }: ReadyView): string {
  return issueNumber === null ? repository : `${repository}#${issueNumber}`;
}

export function startText(ready: ReadyView): string {
  const issue = issueText(ready);
  switch (ready.verb) {
    case "open":
      return `Start opens an issue in ${issue} with the text you see.`;
    case "comment":
      return `Start adds the text you see to ${issue} as a comment.`;
    case "reopen":
      return `Start reopens ${issue} and adds the text you see.`;
    case "note":
      return `Start tells ${issue} that it stopped, with the text you see.`;
    case "note-and-close":
      return `Start closes ${issue} with the text you see.`;
  }
}

export function hasTitle(ready: ReadyView | null): boolean {
  return ready === null || ready.verb === "open";
}

export function needsStepUp(kind: InboxKindName): boolean {
  return kind === "finding";
}

const CHECKED: readonly InboxStateName[] = ["got-worse", "not-fixed", "cant-tell"];

export function canArchive({ kind, state }: Pick<InboxMemberView, "kind" | "state">): boolean {
  if (CHECKED.includes(state)) {
    return true;
  }
  switch (kind) {
    case "finding":
      return state !== "muted";
    case "insight":
      return state === "suggested" || state === "filed";
    case "suggestion":
      return state === "suggested";
  }
}

export function canSnooze({ kind, state }: Pick<InboxMemberView, "kind" | "state">): boolean {
  return kind === "finding" && state !== "muted";
}

export function promptText(title: string, body: string, withTitle: boolean): string {
  return withTitle ? `# ${title}\n\n${body}` : body;
}

export function neighbourOfKey(
  key: string,
  item: Pick<ItemView, "previous" | "next">,
): NeighbourView | null {
  if (key === "j") {
    return item.next;
  }
  return key === "k" ? item.previous : null;
}

export function isInternal(url: string): boolean {
  return url.startsWith("/") && !url.startsWith("//");
}
