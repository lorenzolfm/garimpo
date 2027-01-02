import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";
import type { FixView, PlanView } from "$lib/fix-check";
import type { InboxKindName, InboxMemberView, InboxStateName } from "$lib/inbox";
import { assertInvariant, assertNever } from "$lib/invariant";
import type { ChartPointView } from "$lib/solutions";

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
export const STARTED_POLL_MS = 3_000;
export const STARTED_POLLS_MAX = 40;

export const ITEM_TABS = [
  { id: "solutions", label: "Solutions" },
  { id: "activity", label: "Activity" },
  { id: "evidence", label: "Evidence" },
] as const;
export type ItemTabName = (typeof ITEM_TABS)[number]["id"];

export type LevelName = "low" | "medium" | "high";
export type OriginName = "rules" | "evidence";
export type VerbName = "open" | "reopen";

export interface ClaimView {
  text: string;
  sourceIds: string[];
}

export interface SourceView {
  id: string;
  label: string;
  text: string;
  technicalDetail: string | null;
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
}

export interface ReadyView {
  verb: VerbName;
  repository: string;
  issueNumber: string | null;
  labels: string[];
}

export type StartView = { kind: "ready"; ready: ReadyView } | { kind: "blocked"; reason: string };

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

export interface ItemView {
  member: InboxMemberView;
  goal: string;
  whatIsWrong: string | null;
  whyItMatters: string | null;
  noRecommendation: string | null;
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

export function solutionHeading(index: number, count: number, isRecommended = true): string {
  if (index === 0) {
    return isRecommended ? "Recommended solution" : "Where to start";
  }
  return count > 2 ? `Alternate approach ${index}` : "Alternate approach";
}

export function solutionLetter(index: number): string {
  return ["A", "B", "C"][index] ?? String(index + 1);
}

const ORIGINS: Record<OriginName, string> = {
  rules: "garimpo's rules wrote this from what they measured.",
  evidence: "The evidence shows what garimpo measured.",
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
      return `Start opens an issue in ${issue} with the brief below.`;
    case "reopen":
      return `Start reopens ${issue} and adds the brief below.`;
  }
}

export function hasTitle(ready: ReadyView | null): boolean {
  return ready === null || ready.verb === "open";
}

const CHECKED: readonly InboxStateName[] = ["got-worse", "not-fixed", "cant-tell"];

export function canArchive({ kind, state }: Pick<InboxMemberView, "kind" | "state">): boolean {
  if (CHECKED.includes(state)) {
    return true;
  }
  switch (kind) {
    case "insight":
      return state === "suggested" || state === "filed";
  }
}

export function canSnooze({ state }: Pick<InboxMemberView, "kind" | "state">): boolean {
  return state === "suggested" || state === "snoozed";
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

export function solutionToShow(
  item: Pick<ItemView, "solutions" | "chosen" | "recommended">,
): SolutionView {
  const wanted = item.chosen ?? item.recommended;
  return item.solutions.find(({ option }) => option === wanted) ?? item.solutions[0];
}

export interface HeaderClaims {
  wrongSourceIds: string[];
  others: ClaimView[];
}

export function headerClaims(
  item: Pick<ItemView, "claims" | "whatIsWrong" | "whyItMatters">,
): HeaderClaims {
  const wrong = item.whatIsWrong?.trim();
  const matters = item.whyItMatters?.trim();
  const repeated = item.claims.filter(({ text }) => text.trim() === wrong);
  return {
    wrongSourceIds: [...new Set(repeated.flatMap(({ sourceIds }) => sourceIds))],
    others: item.claims.filter(({ text }) => ![wrong, matters].includes(text.trim())),
  };
}

export interface TextPart {
  isCode: boolean;
  text: string;
}

export function textParts(text: string): TextPart[] {
  return text
    .split(/`([^`\n]+)`/)
    .map((part, index) => ({ isCode: index % 2 === 1, text: part }))
    .filter((part) => part.text !== "");
}

const EVIDENCE_LINE_MAX_LENGTH = 240;

export interface EvidenceView {
  line: string;
  detail: string | null;
  detailLabel: string;
}

function parsedJson(text: string): string | null {
  if (!/^[[{]/.test(text)) {
    return null;
  }
  try {
    return JSON.stringify(JSON.parse(text), null, 2);
  } catch {
    return null;
  }
}

function shortened(text: string): string {
  const [first] = text.split("\n", 1);
  if (first.length <= EVIDENCE_LINE_MAX_LENGTH) {
    return first === text ? text : `${first} …`;
  }
  const cut = first.slice(0, EVIDENCE_LINE_MAX_LENGTH);
  const line = cut.slice(0, cut.lastIndexOf(" ") > 0 ? cut.lastIndexOf(" ") : cut.length);
  const isInCode = (line.match(/`/g) ?? []).length % 2 === 1;
  return `${line}${isInCode ? "`" : ""} …`;
}

export function evidenceView({
  text,
  technicalDetail,
}: Pick<SourceView, "text" | "technicalDetail">): EvidenceView {
  const trimmed = text.trim();
  const json = parsedJson(trimmed);
  if (json !== null) {
    return {
      line: "garimpo has only the raw data of this.",
      detail: technicalDetail === null ? json : `${json}\n\n${technicalDetail}`,
      detailLabel: "Technical detail",
    };
  }
  const line = shortened(trimmed);
  if (line === trimmed) {
    return { line, detail: technicalDetail, detailLabel: "Technical detail" };
  }
  return technicalDetail === null
    ? { line, detail: trimmed, detailLabel: "Show all of it" }
    : { line, detail: `${trimmed}\n\n${technicalDetail}`, detailLabel: "Technical detail" };
}

export function isInternal(url: string): boolean {
  return url.startsWith("/") && !url.startsWith("//");
}

const ARCHIVE_REASON_IDS: ReadonlySet<string> = new Set(ARCHIVE_REASONS.map((choice) => choice.id));
const HEADER_PENDING_ACTIONS: ReadonlySet<string> = new Set(["none", "action", "archive"]);

export interface ArchiveDraft {
  readonly isOpen: boolean;
  readonly reason: ArchiveReasonName | null;
  readonly note: string;
}

export type ArchiveSubmitResult = "success" | "redirect" | "failure" | "error";

export type HeaderPendingAction = "none" | "action" | "archive";

export interface ArchiveKeydownEvent {
  readonly key: string;
  readonly isComposing?: boolean;
  readonly defaultPrevented?: boolean;
  readonly altKey?: boolean;
  readonly ctrlKey?: boolean;
  readonly metaKey?: boolean;
  readonly shiftKey?: boolean;
}

export function archiveAfterSubmit(
  draft: ArchiveDraft,
  resultType: ArchiveSubmitResult,
): ArchiveDraft {
  assertInvariant(draft.isOpen, "archive submission must settle from an open disclosure");
  assertInvariant(
    draft.reason === null || ARCHIVE_REASON_IDS.has(draft.reason),
    `unknown archive reason: ${String(draft.reason)}`,
  );
  switch (resultType) {
    case "success":
    case "redirect":
      return { isOpen: false, reason: null, note: "" };
    case "failure":
    case "error":
      return { isOpen: true, reason: draft.reason, note: draft.note };
    default:
      return assertNever(resultType, "ArchiveSubmitResult");
  }
}

export function shouldDismissArchiveOnKey(
  event: ArchiveKeydownEvent,
  isOpen: boolean,
  pending: HeaderPendingAction,
): boolean {
  assertInvariant(typeof event.key === "string", "keydown event key must be a string");
  assertInvariant(
    HEADER_PENDING_ACTIONS.has(pending),
    `unknown header pending action: ${String(pending)}`,
  );
  if (!isOpen || pending !== "none") {
    return false;
  }
  if (event.defaultPrevented || event.isComposing) {
    return false;
  }
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) {
    return false;
  }
  return event.key === "Escape";
}

export interface FocusableElement {
  readonly isConnected: boolean;
  focus: () => void;
}

export interface DocumentFocusSnapshot {
  readonly activeElement: { readonly isConnected?: boolean } | null;
  readonly body: unknown;
  readonly documentElement?: unknown;
}

export function focusConnectedElement(
  element: FocusableElement | null | undefined,
  label = "element",
): boolean {
  assertInvariant(
    typeof label === "string" && label.trim().length > 0,
    "focus target label must be non-empty",
  );
  if (element === null || element === undefined) {
    return false;
  }
  assertInvariant(
    typeof element.isConnected === "boolean",
    `${label} must expose boolean isConnected`,
  );
  assertInvariant(typeof element.focus === "function", `${label} must expose a focus method`);
  if (!element.isConnected) {
    return false;
  }
  element.focus();
  return true;
}

export function isDocumentFocusLost(doc: DocumentFocusSnapshot | null | undefined): boolean {
  if (doc === null || doc === undefined) {
    return true;
  }
  assertInvariant(typeof doc === "object", "document focus snapshot must be an object");
  const { activeElement } = doc;
  if (activeElement === null) {
    return true;
  }
  assertInvariant(
    typeof activeElement === "object",
    "document activeElement must be an object or null",
  );
  if (activeElement === doc.body || activeElement === doc.documentElement) {
    return true;
  }
  if (activeElement.isConnected !== undefined) {
    assertInvariant(
      typeof activeElement.isConnected === "boolean",
      "activeElement.isConnected must be a boolean when present",
    );
    if (!activeElement.isConnected) {
      return true;
    }
  }
  return false;
}

export function focusSolutionEditor(
  withTitle: boolean,
  titleInput: FocusableElement | null | undefined,
  bodyInput: FocusableElement | null | undefined,
): boolean {
  assertInvariant(typeof withTitle === "boolean", "withTitle must be a boolean");
  if (withTitle && focusConnectedElement(titleInput, "solution title input")) {
    return true;
  }
  return focusConnectedElement(bodyInput, "solution body input");
}

export function restoreArchiveTriggerFocus(button: FocusableElement | null | undefined): boolean {
  return focusConnectedElement(button, "archive trigger");
}
export const SNOOZE_LENGTHS = [
  [24, "1 day"],
  [24 * 7, "1 week"],
  [24 * 30, "30 days"],
] as const;
