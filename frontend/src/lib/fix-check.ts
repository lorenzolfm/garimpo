import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";
import { assertInvariant } from "$lib/invariant";
import { formatPoint } from "$lib/solutions";

export const VERDICTS = [
  { id: "fixed", label: "Fixed", tone: "ok", meaning: "The problem is gone." },
  { id: "not-fixed", label: "Not fixed", tone: "warning", meaning: "The problem is still there." },
  { id: "worse", label: "Worse", tone: "error", meaning: "Something got worse since the deploy." },
  { id: "cant-tell", label: "Can't tell", tone: "neutral", meaning: "The data doesn't show it." },
] as const satisfies readonly {
  id: string;
  label: string;
  tone: StatusTone;
  meaning: string;
}[];
export type VerdictName = (typeof VERDICTS)[number]["id"];

export const COMPARISONS = [
  { id: "above", label: ">" },
  { id: "at-least", label: "≥" },
  { id: "below", label: "<" },
  { id: "at-most", label: "≤" },
] as const;
export type ComparisonName = (typeof COMPARISONS)[number]["id"];

export const CHECK_SOURCES = [
  { id: "metrics", label: "Metrics (PromQL)" },
  { id: "logs", label: "Logs (LogQL)" },
  { id: "database", label: "Database (SQL)" },
] as const;
export type CheckSourceName = (typeof CHECK_SOURCES)[number]["id"];

export const CHECK_TITLE_MAX_LENGTH = 120;
export const CHECK_QUERY_MAX_LENGTH = 4_096;
export const PLAN_MAX_LENGTH = 65_536;

export type CheckRoleName = "problem" | "guard" | "traffic";
export type FixStageName = "started" | "merged" | "stuck" | "watching" | "judged";

export interface CheckView {
  title: string;
  role: CheckRoleName;
  source: string;
  query: string;
  comparison: ComparisonName;
  threshold: number;
  windowMinutes: number;
  before: number | null;
}

export interface ProposalView {
  title: string;
  source: CheckSourceName;
  query: string;
  comparison: ComparisonName;
  threshold: number;
}

export interface PlanView {
  digest: string;
  checks: CheckView[];
  watchHours: number;
  watchHoursMin: number;
  watchHoursMax: number;
  checksMax: number;
  starts: string;
  notes: string[];
}

export type OutcomeView =
  { kind: "value"; value: number } | { kind: "quiet" } | { kind: "unreadable"; why: string };

export interface ReadingView {
  label: string;
  at: string | null;
  outcome: OutcomeView;
}

export interface CheckedView {
  check: CheckView;
  atStart: ReadingView | null;
  beforeDeploy: ReadingView | null;
  readings: ReadingView[];
  verdict: VerdictName | null;
}

export interface BeforeLine {
  text: string;
  when: string;
}

export interface TriedView {
  solution: string | null;
  verdict: VerdictName;
  reason: string;
  at: string | null;
}

export interface FixView {
  stage: FixStageName;
  plan: PlanView;
  solution: string | null;
  startedAt: string | null;
  pullRequest: { url: string; number: number } | null;
  mergedAt: string | null;
  deployedAt: string | null;
  version: string | null;
  nextLookAt: string | null;
  isAsked: boolean;
  stuckReason: string | null;
  decision: {
    verdict: VerdictName;
    verdictOfGarimpo: VerdictName;
    reason: string;
    at: string | null;
    isOverruled: boolean;
  } | null;
  rows: CheckedView[];
  rollBack: string | null;
  comment: string | null;
  canReopen: boolean;
  tried: TriedView[];
}

export interface KeptCheck {
  position: number;
  comparison: ComparisonName;
  threshold: number;
}

export interface PlanEdit {
  digest: string;
  watchHours: number;
  kept: KeptCheck[];
  added: ProposalView[];
}

export type PlanFocusTarget =
  | { kind: "remove"; index: number }
  | { kind: "draft-name" }
  | { kind: "edit-toggle" }
  | { kind: "none" };

export function verdictOf(id: VerdictName) {
  const found = VERDICTS.find((verdict) => verdict.id === id);
  if (found === undefined) {
    throw new Error(`Invariant violation: no verdict ${id}`);
  }
  return found;
}

export function planEdit(plan: PlanView): PlanEdit {
  return {
    digest: plan.digest,
    watchHours: plan.watchHours,
    kept: plan.checks.map(({ comparison, threshold }, position) => ({
      position,
      comparison,
      threshold,
    })),
    added: [],
  };
}

function assertNonNegativeInteger(value: number, name: string) {
  assertInvariant(Number.isInteger(value), `${name} must be an integer`);
  assertInvariant(value >= 0, `${name} must be non-negative`);
}

export function canAddCustomCheck(draft: ProposalView, count: number, checksMax: number): boolean {
  assertNonNegativeInteger(count, "count");
  assertNonNegativeInteger(checksMax, "checksMax");
  return draft.title.trim() !== "" && draft.query.trim() !== "" && count < checksMax;
}

export function addCustomCheck(
  edit: PlanEdit,
  draft: ProposalView,
  checksMax: number,
): PlanEdit | null {
  assertNonNegativeInteger(checksMax, "checksMax");
  const count = edit.kept.length + edit.added.length;
  if (!canAddCustomCheck(draft, count, checksMax)) {
    return null;
  }
  const title = draft.title.trim();
  assertInvariant(title.length > 0, "added check title must be non-empty");
  const added = [...edit.added, { ...draft, title }];
  assertInvariant(added.length === edit.added.length + 1, "added check count must increase by 1");
  assertInvariant(edit.kept.length + added.length <= checksMax, "total checks must fit checksMax");
  return { ...edit, added };
}

export function dropCustomCheck(edit: PlanEdit, removedIndex: number): PlanEdit | null {
  assertInvariant(Number.isInteger(removedIndex), "removedIndex must be an integer");
  if (removedIndex < 0 || removedIndex >= edit.added.length) {
    return null;
  }
  const added = edit.added.filter((_, index) => index !== removedIndex);
  assertInvariant(added.length === edit.added.length - 1, "added check count must decrease by 1");
  return { ...edit, added };
}

export function focusTargetAfterAdd({
  isEditing,
  count,
  checksMax,
}: {
  isEditing: boolean;
  count: number;
  checksMax: number;
}): PlanFocusTarget {
  assertNonNegativeInteger(count, "count");
  assertNonNegativeInteger(checksMax, "checksMax");
  if (!isEditing) {
    return { kind: "none" };
  }
  return count < checksMax ? { kind: "draft-name" } : { kind: "edit-toggle" };
}

export function focusTargetAfterDrop({
  isEditing,
  removedIndex,
  remainingAddedCount,
  count,
  checksMax,
}: {
  isEditing: boolean;
  removedIndex: number;
  remainingAddedCount: number;
  count: number;
  checksMax: number;
}): PlanFocusTarget {
  assertNonNegativeInteger(removedIndex, "removedIndex");
  assertNonNegativeInteger(remainingAddedCount, "remainingAddedCount");
  assertNonNegativeInteger(count, "count");
  assertNonNegativeInteger(checksMax, "checksMax");
  assertInvariant(
    remainingAddedCount <= count,
    "remainingAddedCount must not exceed total check count",
  );
  if (!isEditing) {
    return { kind: "none" };
  }
  if (remainingAddedCount > 0) {
    const index = Math.min(removedIndex, remainingAddedCount - 1);
    assertInvariant(index >= 0, "focus remove index must be non-negative");
    assertInvariant(index < remainingAddedCount, "focus remove index must be in bounds");
    return { kind: "remove", index };
  }
  return count < checksMax ? { kind: "draft-name" } : { kind: "edit-toggle" };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function idIn<Id extends string>(choices: readonly { id: Id }[], raw: unknown): Id | null {
  return choices.find(({ id }) => id === raw)?.id ?? null;
}

function isCount(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function readKept(raw: unknown): KeptCheck | null {
  if (!isRecord(raw)) {
    return null;
  }
  const { position, threshold } = raw;
  const comparison = idIn(COMPARISONS, raw.comparison);
  if (!isCount(position) || comparison === null || !Number.isFinite(threshold)) {
    return null;
  }
  return { position, comparison, threshold: Number(threshold) };
}

function readAdded(raw: unknown): ProposalView | null {
  if (!isRecord(raw)) {
    return null;
  }
  const { title, query, threshold } = raw;
  const source = idIn(CHECK_SOURCES, raw.source);
  const comparison = idIn(COMPARISONS, raw.comparison);
  if (
    typeof title !== "string" ||
    typeof query !== "string" ||
    source === null ||
    comparison === null ||
    !Number.isFinite(threshold)
  ) {
    return null;
  }
  return { title, source, query, comparison, threshold: Number(threshold) };
}

export function parsePlanEdit(text: string): PlanEdit | null {
  if (text.length > PLAN_MAX_LENGTH) {
    return null;
  }
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return null;
  }
  if (!isRecord(raw) || !Array.isArray(raw.kept) || !Array.isArray(raw.added)) {
    return null;
  }
  const { digest, watchHours } = raw;
  const kept = raw.kept.map(readKept);
  const added = raw.added.map(readAdded);
  if (typeof digest !== "string" || !isCount(watchHours)) {
    return null;
  }
  if (!kept.every((check) => check !== null) || !added.every((check) => check !== null)) {
    return null;
  }
  return { digest, watchHours, kept, added };
}

export function limitText({
  comparison,
  threshold,
}: Pick<CheckView, "comparison" | "threshold">): string {
  const sign = COMPARISONS.find(({ id }) => id === comparison)?.label ?? "";
  return `${sign} ${formatPoint(threshold)}`;
}

export function roleText({ role }: Pick<CheckView, "role">): string {
  switch (role) {
    case "problem":
      return "Still a problem while the value is";
    case "guard":
      return "Worse if the value is";
    case "traffic":
      return "Too little use to prove a fix if the value is";
  }
}

export function durationText(minutes: number): string {
  if (minutes % 1_440 === 0) {
    const days = minutes / 1_440;
    return days === 1 ? "1 day" : `${days} days`;
  }
  if (minutes % 60 === 0) {
    const hours = minutes / 60;
    return hours === 1 ? "1 hour" : `${hours} hours`;
  }
  return minutes === 1 ? "1 minute" : `${minutes} minutes`;
}

export function outcomeText(outcome: OutcomeView): string {
  switch (outcome.kind) {
    case "value":
      return formatPoint(outcome.value);
    case "quiet":
      return "Nothing found";
    case "unreadable":
      return `Not read: ${outcome.why}`;
  }
}

export function beforeLines({ check, atStart, beforeDeploy }: CheckedView): BeforeLine[] {
  const lines: BeforeLine[] = [];
  if (beforeDeploy !== null) {
    lines.push({ text: outcomeText(beforeDeploy.outcome), when: "just before the deploy" });
  }
  if (check.before !== null) {
    lines.push({ text: formatPoint(check.before), when: "at the start" });
  } else if (atStart !== null) {
    lines.push({ text: outcomeText(atStart.outcome), when: "at the start" });
  }
  return lines;
}

export function stageText(fix: FixView): string {
  switch (fix.stage) {
    case "started":
      return "Started. garimpo follows the issue until its pull request is merged.";
    case "merged":
      return "Merged. garimpo waits until the version with the fix runs.";
    case "stuck":
      return "garimpo waits for you: press Check now once the fix runs.";
    case "watching":
      return "The fix runs, and garimpo checks it.";
    case "judged":
      return "garimpo checked it.";
  }
}

export function canCheckNow(fix: FixView | null, hasIssue: boolean): boolean {
  if (fix === null) {
    return hasIssue;
  }
  return fix.stage === "judged" ? fix.decision?.verdict === "cant-tell" : !fix.isAsked;
}
