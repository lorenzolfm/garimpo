import { assertInvariant, assertNever } from "$lib/invariant";

export const INBOX_TRAYS = [
  { id: "needs-you", label: "Needs you" },
  { id: "in-flight", label: "In flight" },
  { id: "snoozed", label: "Snoozed" },
  { id: "done", label: "Done" },
] as const;
export type InboxTrayName = (typeof INBOX_TRAYS)[number]["id"];

export const INBOX_KINDS = [{ id: "insight", label: "CI insight", plural: "CI insights" }] as const;
export type InboxKindName = (typeof INBOX_KINDS)[number]["id"];

export const INBOX_GRADES = [
  { id: "critical", label: "Critical", meaning: "act now" },
  { id: "high", label: "High", meaning: "a regression, or close to critical" },
  { id: "medium", label: "Medium", meaning: "worth fixing this week" },
  { id: "low", label: "Low", meaning: "an improvement" },
] as const;
export type InboxGradeName = (typeof INBOX_GRADES)[number]["id"];

const SEVERITY_GRADES: Readonly<Record<string, InboxGradeName>> = {
  critical: "critical",
  high: "high",
  warning: "medium",
  info: "low",
};

export function gradeOfSeverity(severity: string): InboxGradeName | null {
  return Object.hasOwn(SEVERITY_GRADES, severity) ? SEVERITY_GRADES[severity] : null;
}

export function checkName(id: string): string {
  const words = id.replace(/[-_]+/g, " ").trim();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

export function severityLabel(severity: string): string {
  const grade = gradeOfSeverity(severity);
  return grade === null ? "Not graded" : labelIn(INBOX_GRADES, grade);
}

export const INBOX_STATES = [
  { id: "got-worse", label: "Got worse", tray: "needs-you" },
  { id: "not-fixed", label: "Not fixed", tray: "needs-you" },
  { id: "check-now", label: "Check now", tray: "needs-you" },
  { id: "cant-tell", label: "Can't tell if it's fixed", tray: "needs-you" },
  { id: "suggested", label: "Suggested", tray: "needs-you" },
  { id: "filed", label: "Issue open", tray: "in-flight" },
  { id: "measuring", label: "Measuring the fix", tray: "in-flight" },
  { id: "verifying", label: "Verifying", tray: "in-flight" },
  { id: "snoozed", label: "Snoozed", tray: "snoozed" },
  { id: "fixed", label: "Fixed", tray: "done" },
  { id: "stopped", label: "Stopped by itself", tray: "done" },
  { id: "resolved", label: "Resolved", tray: "done" },
  { id: "dismissed", label: "Dismissed", tray: "done" },
] as const satisfies readonly { id: string; label: string; tray: InboxTrayName }[];
export type InboxStateName = (typeof INBOX_STATES)[number]["id"];

export const INBOX_GROUPINGS = [
  { id: "goal", label: "Goal" },
  { id: "project", label: "Project" },
] as const;
export type InboxGroupingName = (typeof INBOX_GROUPINGS)[number]["id"];

export type GroupingSubmitState =
  | { readonly kind: "idle" }
  | { readonly kind: "queued"; readonly target: InboxGroupingName }
  | { readonly kind: "submitting"; readonly target: InboxGroupingName };

export const IDLE_GROUPING_SUBMIT: GroupingSubmitState = Object.freeze({ kind: "idle" });

export const CHECKED_SOURCES = [{ id: "insights", label: "CI insights" }] as const;
export type CheckedSourceName = (typeof CHECKED_SOURCES)[number]["id"];

export const CHECKS_HREF = "/inbox/checks";
export const GROUPING_COOKIE = "inbox-grouping";
export const SEARCH_MAX_LENGTH = 200;
export const ROWS_PER_PAGE = 50;
export const ACT_NOW_KEY = "garimpo:act-now";
export const ACT_NOW_REFRESH_MS = 60_000;
export const AWAY_AFTER_MS = 5 * 60_000;

export interface InboxMemberView {
  kind: InboxKindName;
  id: string;
  title: string;
  projectSlug: string | null;
  state: InboxStateName;
  note: string | null;
  grade: InboxGradeName;
  reason: string;
  ruledGrade: InboxGradeName;
  chosenGrade: InboxGradeName | null;
  startedAt: string | null;
  changedAt: string | null;
  stoppedAt: string | null;
  issueUrl: string | null;
  recommendedFix: string | null;
}

export interface InboxRowView {
  title: string;
  grade: InboxGradeName;
  reason: string;
  startedAt: string | null;
  problems: number;
  members: InboxMemberView[];
  recommendedFix: string | null;
}

export interface InboxGroupView {
  key: string;
  name: string;
  suggested: number;
  inProgress: number;
  newByDay: number[];
  rowsTotal: number;
  rows: InboxRowView[];
}

export interface InboxKindCountsView {
  insights: number;
}

export interface InboxSummaryView {
  actNow: number;
  counts: Record<InboxTrayName, number>;
  pendingByKind: InboxKindCountsView;
  isPartial: boolean;
  missing: InboxKindName[];
  isCut: boolean;
}

export interface SourceCheckView {
  source: CheckedSourceName;
  checkedAt: string | null;
  failure: { since: string; error: string } | null;
}

export interface CheckResultView {
  source: CheckedSourceName;
  outcome: "worked" | "failed";
  text: string;
}

export interface InboxView {
  checks: SourceCheckView[];
  counts: Record<InboxTrayName, number>;
  actNow: InboxRowView[];
  actNowTotal: number;
  stopped: InboxRowView[];
  stoppedTotal: number;
  groups: InboxGroupView[];
  projectSlugs: string[];
  missing: InboxKindName[];
  isCut: boolean;
}

export interface InboxQuery {
  tray: InboxTrayName;
  search: string;
  project: string | null;
  kind: InboxKindName | null;
  grade: InboxGradeName | null;
  state: InboxStateName | null;
  group: string | null;
  skip: number;
}

function pick<Id extends string>(choices: readonly { id: Id }[], raw: string | null): Id | null {
  return choices.find(({ id }) => id === raw)?.id ?? null;
}

export function parseInboxQuery(params: URLSearchParams): InboxQuery {
  const tray = pick(INBOX_TRAYS, params.get("tray")) ?? "needs-you";
  const state = INBOX_STATES.find(({ id }) => id === params.get("state"));
  const skip = Number(params.get("skip") ?? "0");
  return {
    tray,
    search: (params.get("q") ?? "").trim().slice(0, SEARCH_MAX_LENGTH),
    project: params.get("project") || null,
    kind: pick(INBOX_KINDS, params.get("kind")),
    grade: pick(INBOX_GRADES, params.get("grade")),
    state: state?.tray === tray ? state.id : null,
    group: params.get("group")?.slice(0, SEARCH_MAX_LENGTH) || null,
    skip: Number.isSafeInteger(skip) && skip > 0 && skip < 1_000_000 ? skip : 0,
  };
}

export function parseGrouping(raw: string | null | undefined): InboxGroupingName | null {
  return pick(INBOX_GROUPINGS, raw ?? null);
}

function assertGroupingName(value: InboxGroupingName, label: string): void {
  assertInvariant(parseGrouping(value) !== null, `${label} must be a valid inbox grouping`);
}

function assertGroupingSubmitState(state: GroupingSubmitState): void {
  switch (state.kind) {
    case "idle":
      return;
    case "queued":
    case "submitting":
      assertGroupingName(state.target, "grouping submit target");
      return;
    default:
      assertNever(state, "GroupingSubmitState");
  }
}

export function activeGrouping(
  committed: InboxGroupingName,
  state: GroupingSubmitState,
): InboxGroupingName {
  assertGroupingName(committed, "committed grouping");
  assertGroupingSubmitState(state);
  switch (state.kind) {
    case "idle":
      return committed;
    case "queued":
    case "submitting":
      return state.target;
    default:
      return assertNever(state, "GroupingSubmitState");
  }
}

export function queueGroupingSubmit(
  state: GroupingSubmitState,
  committed: InboxGroupingName,
  next: InboxGroupingName,
): GroupingSubmitState {
  assertGroupingSubmitState(state);
  assertGroupingName(committed, "committed grouping");
  assertGroupingName(next, "next grouping");
  if (state.kind !== "idle" || next === committed) {
    return state;
  }
  return { kind: "queued", target: next };
}

export function beginGroupingSubmit(
  state: GroupingSubmitState,
  committed: InboxGroupingName,
  requested: InboxGroupingName | null,
): { readonly accept: boolean; readonly state: GroupingSubmitState } {
  assertGroupingSubmitState(state);
  assertGroupingName(committed, "committed grouping");
  if (requested !== null) {
    assertGroupingName(requested, "requested grouping");
  }
  switch (state.kind) {
    case "submitting":
      return { accept: false, state };
    case "queued":
      if (requested === null || requested === committed || requested !== state.target) {
        return { accept: false, state: IDLE_GROUPING_SUBMIT };
      }
      return { accept: true, state: { kind: "submitting", target: requested } };
    case "idle":
      if (requested === null || requested === committed) {
        return { accept: false, state: IDLE_GROUPING_SUBMIT };
      }
      return { accept: true, state: { kind: "submitting", target: requested } };
    default:
      return assertNever(state, "GroupingSubmitState");
  }
}

export function settleGroupingSubmit(state: GroupingSubmitState): GroupingSubmitState {
  assertGroupingSubmitState(state);
  assertInvariant(
    state.kind === "submitting",
    "settleGroupingSubmit requires an in-flight grouping submission",
  );
  return IDLE_GROUPING_SUBMIT;
}

export function parseKind(raw: string): InboxKindName | null {
  return pick(INBOX_KINDS, raw);
}

export function parseGrade(raw: string): InboxGradeName | null {
  return pick(INBOX_GRADES, raw);
}

export function inboxHref(query: InboxQuery, change: Partial<InboxQuery> = {}): string {
  const next = { ...query, group: null, skip: 0, ...change };
  const params = new URLSearchParams();
  const put = (name: string, value: string | null) => {
    if (value) {
      params.set(name, value);
    }
  };
  put("tray", next.tray === "needs-you" ? null : next.tray);
  put("q", next.search);
  put("project", next.project);
  put("kind", next.kind);
  put("grade", next.grade);
  put("state", next.state);
  put("group", next.group);
  put("skip", next.skip > 0 ? String(next.skip) : null);
  const text = params.toString();
  return text === "" ? "/inbox" : `/inbox?${text}`;
}

export function kindHref(kind: InboxKindName | null, project: string | null = null): string {
  return inboxHref({ ...parseInboxQuery(new URLSearchParams()), kind, project });
}

export function isFiltered(query: InboxQuery): boolean {
  return (
    query.search !== "" ||
    query.project !== null ||
    query.kind !== null ||
    query.grade !== null ||
    query.state !== null
  );
}

export function labelIn<Id extends string>(
  choices: readonly { id: Id; label: string }[],
  id: Id,
): string {
  const choice = choices.find((candidate) => candidate.id === id);
  if (choice === undefined) {
    throw new Error(`Invariant violation: no label for ${id}`);
  }
  return choice.label;
}

export function itemHref(item: Pick<InboxMemberView, "kind" | "id">): string {
  return `/inbox/${item.kind}/${encodeURIComponent(item.id)}`;
}

export function startHref(item: Pick<InboxMemberView, "kind" | "id" | "state">): string | null {
  const canStart = item.state === "suggested";
  return canStart ? `${itemHref(item)}#solutions` : null;
}

export function stateText(item: Pick<InboxMemberView, "state" | "note">): string {
  const label = labelIn(INBOX_STATES, item.state);
  return item.note === null ? label : `${label}: ${item.note}`;
}

export function placeText(row: Pick<InboxRowView, "members">): string {
  const places = new Set(
    row.members.map((item) => item.projectSlug).filter((place) => place !== null),
  );
  if (places.size > 1) {
    return `${places.size} places`;
  }
  return [...places][0] ?? "";
}

const AGES = [
  { unit: "d", seconds: 86_400 },
  { unit: "h", seconds: 3_600 },
  { unit: "min", seconds: 60 },
] as const;

export function ageText(iso: string, now: number): string {
  const seconds = Math.max(0, Math.floor((now - Date.parse(iso)) / 1000));
  const found = AGES.find((age) => seconds >= age.seconds);
  return found ? `${Math.floor(seconds / found.seconds)} ${found.unit}` : "now";
}

export function activityText(iso: string, now: number): string {
  const wait = ageText(new Date(now).toISOString(), Date.parse(iso));
  if (wait !== "now") {
    return `in ${wait}`;
  }
  const age = ageText(iso, now);
  return age === "now" ? "just now" : `${age} ago`;
}

export function dueText(iso: string, now: number): string {
  return Date.parse(iso) > now ? activityText(iso, now) : "due now";
}

export function openForText(iso: string, now: number): string {
  const seconds = Math.max(0, Math.floor((now - Date.parse(iso)) / 1000));
  const days = Math.floor(seconds / 86_400);
  const hours = Math.floor((seconds % 86_400) / 3_600);
  const minutes = Math.floor((seconds % 3_600) / 60);
  if (days > 0) {
    return hours > 0 ? `${days} d ${hours} h` : `${days} d`;
  }
  if (hours > 0) {
    return minutes > 0 ? `${hours} h ${minutes} min` : `${hours} h`;
  }
  return minutes > 0 ? `${minutes} min` : "less than a minute";
}

export function momentText(iso: string, now: number, zone: string): string {
  const date = new Date(iso);
  const day = new Intl.DateTimeFormat("en-CA", { timeZone: zone });
  const clock = new Intl.DateTimeFormat("en-GB", {
    timeZone: zone,
    hour: "2-digit",
    minute: "2-digit",
  }).format(date);
  if (day.format(date) === day.format(new Date(now))) {
    return clock;
  }
  const month = new Intl.DateTimeFormat("en-US", {
    timeZone: zone,
    month: "short",
    day: "numeric",
  }).format(date);
  return `${month}, ${clock}`;
}

export interface WeekView {
  thisWeek: number;
  change: string;
}

export function weekOf(newByDay: readonly number[]): WeekView {
  const sum = (days: readonly number[]) => days.reduce((total, count) => total + count, 0);
  const thisWeek = sum(newByDay.slice(-7));
  const difference = thisWeek - sum(newByDay.slice(-14, -7));
  if (difference === 0) {
    return { thisWeek, change: "same as last week" };
  }
  const direction = difference > 0 ? "more" : "fewer";
  return { thisWeek, change: `${Math.abs(difference)} ${direction} than last week` };
}

export function sparkline(values: readonly number[], width: number, height: number) {
  const high = Math.max(1, ...values);
  const step = width / Math.max(1, values.length - 1);
  const points = values.map((value, index) => ({
    x: index * step,
    y: height - (value / high) * height,
  }));
  const path = points
    .map(({ x, y }, index) => `${index === 0 ? "M" : "L"}${x.toFixed(1)} ${y.toFixed(1)}`)
    .join("");
  return { path, last: points.at(-1) ?? { x: 0, y: height } };
}

export function rowKey(row: InboxRowView): string {
  const [head] = row.members;
  return `${head.kind}:${head.id}`;
}

export interface ActNowView {
  problems: number;
  isPartial: boolean;
}

export function actNowText({ problems, isPartial }: ActNowView): string {
  return isPartial ? `at least ${problems} to act on now` : `${problems} to act on now`;
}

export function problemsIn(rows: readonly InboxRowView[]): number {
  return rows.reduce((total, row) => total + row.problems, 0);
}

export function lastCheckedAt(checks: readonly SourceCheckView[]): string | null {
  const times = checks.map(({ checkedAt }) => checkedAt).filter((time) => time !== null);
  return times.sort()[0] ?? null;
}

export function neverChecked(checks: readonly SourceCheckView[]): string[] {
  const checked = checks.filter(({ checkedAt }) => checkedAt !== null);
  return CHECKED_SOURCES.filter(({ id }) => !checked.some(({ source }) => source === id)).map(
    ({ label }) => label,
  );
}

export function isAway(lastActiveAt: number, now: number): boolean {
  return now - lastActiveAt >= AWAY_AFTER_MS;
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
