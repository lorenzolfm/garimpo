import type {
  ActNowView,
  InboxGradeName,
  InboxGroupingName,
  InboxKindName,
  InboxMemberView,
  InboxQuery,
  InboxRowView,
  InboxStateName,
  InboxTrayName,
  InboxView,
} from "$lib/inbox";
import type {
  ArchiveReasonName,
  ItemView,
  LevelName,
  OriginName,
  RatingView,
  SourceView,
  StartView,
  VerbName,
} from "$lib/inbox-item";
import { SuggestionLevel } from "$lib/proto/garimpo/v1/analyses";
import {
  InboxArchiveReason,
  InboxGrade,
  InboxGrouping,
  InboxKind,
  InboxOrigin,
  InboxState,
  InboxTray,
  InboxVerb,
  type GetInboxItemResponse,
  type InboxMember,
  type InboxNeighbour,
  type InboxRating,
  type InboxReady,
  type InboxRow,
  type InboxSource,
} from "$lib/proto/garimpo/v1/loops";
import { authMetadata, InvalidResponseError, loops, unary } from "./grpc";
import { timestampToIso } from "./proto";

const ACT_NOW_TIMEOUT_MS = 1_500;
const START_TIMEOUT_MS = 20_000;

const TRAYS: Record<InboxTrayName, InboxTray> = {
  "needs-you": InboxTray.NEEDS_YOU,
  "in-flight": InboxTray.IN_FLIGHT,
  snoozed: InboxTray.SNOOZED,
  done: InboxTray.DONE,
};

const KINDS: Record<InboxKindName, InboxKind> = {
  finding: InboxKind.FINDING,
  insight: InboxKind.INSIGHT,
  suggestion: InboxKind.SUGGESTION,
};

const GRADES: Record<InboxGradeName, InboxGrade> = {
  critical: InboxGrade.CRITICAL,
  high: InboxGrade.HIGH,
  medium: InboxGrade.MEDIUM,
  low: InboxGrade.LOW,
};

const STATES: Record<InboxStateName, InboxState> = {
  "ready-for-review": InboxState.READY_FOR_REVIEW,
  suggested: InboxState.SUGGESTED,
  held: InboxState.HELD,
  reflect: InboxState.REFLECT,
  filing: InboxState.FILING,
  filed: InboxState.FILED,
  "in-progress": InboxState.IN_PROGRESS,
  measuring: InboxState.MEASURING,
  snoozed: InboxState.SNOOZED,
  muted: InboxState.MUTED,
  closed: InboxState.CLOSED,
  stopped: InboxState.STOPPED,
  resolved: InboxState.RESOLVED,
  dismissed: InboxState.DISMISSED,
};

const GROUPINGS: Record<InboxGroupingName, InboxGrouping> = {
  goal: InboxGrouping.GOAL,
  project: InboxGrouping.PROJECT,
};

const ORIGINS: Record<OriginName, InboxOrigin> = {
  investigation: InboxOrigin.INVESTIGATION,
  model: InboxOrigin.MODEL,
  runbook: InboxOrigin.RUNBOOK,
  rules: InboxOrigin.RULES,
  loop: InboxOrigin.LOOP,
};

const VERBS: Record<VerbName, InboxVerb> = {
  open: InboxVerb.OPEN,
  comment: InboxVerb.COMMENT,
  reopen: InboxVerb.REOPEN,
  note: InboxVerb.NOTE,
  "note-and-close": InboxVerb.NOTE_AND_CLOSE,
};

const LEVELS: Record<LevelName, SuggestionLevel> = {
  low: SuggestionLevel.LOW,
  medium: SuggestionLevel.MEDIUM,
  high: SuggestionLevel.HIGH,
};

const REASONS: Record<ArchiveReasonName, InboxArchiveReason> = {
  "not-worth-it": InboxArchiveReason.NOT_WORTH_IT,
  expected: InboxArchiveReason.EXPECTED,
  wrong: InboxArchiveReason.WRONG,
};

function nameOf<Name extends string>(names: Record<Name, number>, value: number): Name {
  const found = (Object.keys(names) as Name[]).find((name) => names[name] === value);
  if (found === undefined) {
    throw new InvalidResponseError(`The inbox has an unknown value ${value}`);
  }
  return found;
}

function webUrl(url: string | undefined): string | null {
  return url !== undefined && /^https?:\/\//.test(url) ? url : null;
}

function memberView(member: InboxMember): InboxMemberView {
  if (!member.item) {
    throw new InvalidResponseError("An inbox item has no reference");
  }
  return {
    kind: nameOf(KINDS, member.item.kind),
    id: member.item.id,
    title: member.title,
    subject: member.subject || null,
    probe: member.probe || null,
    projectSlug: member.projectSlug || null,
    loopName: member.loopName || null,
    state: nameOf(STATES, member.state),
    note: member.note || null,
    grade: nameOf(GRADES, member.grade),
    reason: member.reason,
    ruledGrade: nameOf(GRADES, member.ruledGrade),
    chosenGrade:
      member.chosenGrade === InboxGrade.UNSPECIFIED ? null : nameOf(GRADES, member.chosenGrade),
    startedAt: timestampToIso(member.startedAt),
    changedAt: timestampToIso(member.changedAt),
    issueUrl: webUrl(member.issueUrl),
  };
}

function rowView(row: InboxRow): InboxRowView {
  if (row.members.length === 0) {
    throw new InvalidResponseError("An inbox row has no items");
  }
  return {
    title: row.title,
    sharesCause: row.sharesCause,
    grade: nameOf(GRADES, row.grade),
    reason: row.reason,
    startedAt: timestampToIso(row.startedAt),
    members: row.members.map(memberView),
  };
}

export async function listInbox(
  token: string,
  query: InboxQuery,
  grouping: InboxGroupingName,
): Promise<InboxView> {
  const client = loops();
  const response = await unary(
    client,
    client.listInbox,
    {
      tray: TRAYS[query.tray],
      search: query.search,
      projectSlug: query.project ?? "",
      kind: query.kind === null ? InboxKind.UNSPECIFIED : KINDS[query.kind],
      grade: query.grade === null ? InboxGrade.UNSPECIFIED : GRADES[query.grade],
      state: query.state === null ? InboxState.UNSPECIFIED : STATES[query.state],
      grouping: GROUPINGS[grouping],
      group: query.group ?? "",
      skip: query.skip,
    },
    { metadata: authMetadata(token) },
  );
  return {
    counts: {
      "needs-you": response.needsYou,
      "in-flight": response.inFlight,
      snoozed: response.snoozed,
      done: response.done,
    },
    actNow: response.actNow.map(rowView),
    actNowTotal: response.actNowTotal,
    groups: response.groups.map((group) => ({
      key: group.key,
      name: group.name,
      suggested: group.suggested,
      inProgress: group.inProgress,
      readyForReview: group.readyForReview,
      newByDay: group.newByDay,
      rowsTotal: group.rowsTotal,
      rows: group.rows.map(rowView),
    })),
    projectSlugs: response.projectSlugs,
    missing: response.missing.map((kind) => nameOf(KINDS, kind)),
    isCut: response.isCut,
    sentinelPaused: response.sentinelPaused,
  };
}

export async function countActNow(token: string): Promise<ActNowView | null> {
  try {
    const client = loops();
    const { rows, isPartial } = await unary(
      client,
      client.countActNow,
      {},
      { metadata: authMetadata(token), timeoutMs: ACT_NOW_TIMEOUT_MS },
    );
    return { rows, isPartial };
  } catch (caught) {
    console.error("Counting the Act now rows failed:", caught);
    return null;
  }
}

export async function setInboxGrade(
  token: string,
  item: { kind: InboxKindName; id: string },
  grade: InboxGradeName | null,
): Promise<{ grade: InboxGradeName; reason: string }> {
  const client = loops();
  const response = await unary(
    client,
    client.setInboxGrade,
    {
      item: { kind: KINDS[item.kind], id: item.id },
      grade: grade === null ? InboxGrade.UNSPECIFIED : GRADES[grade],
    },
    { metadata: authMetadata(token) },
  );
  return { grade: nameOf(GRADES, response.grade), reason: response.reason };
}

export interface ItemRef {
  kind: InboxKindName;
  id: string;
}

function toRef({ kind, id }: ItemRef) {
  return { kind: KINDS[kind], id };
}

function linkOf(url: string | undefined): string | null {
  return url !== undefined && /^\/(?![/\\])/.test(url) ? url : webUrl(url);
}

function sourceView({ id, label, text, url, at }: InboxSource): SourceView {
  return { id, label, text, url: linkOf(url), at: timestampToIso(at) };
}

function ratingView(rating: InboxRating | undefined): RatingView {
  const level = rating?.level ?? SuggestionLevel.UNSPECIFIED;
  return {
    level: level === SuggestionLevel.UNSPECIFIED ? null : nameOf(LEVELS, level),
    note: rating?.note ?? "",
  };
}

function readyView(ready: InboxReady) {
  return {
    verb: nameOf(VERBS, ready.verb),
    repository: ready.repository,
    issueNumber: ready.issueNumber === undefined ? null : String(ready.issueNumber),
    labels: ready.labels,
    ending: ready.ending,
    digest: ready.digest ?? null,
    fixedText: ready.fixedText ?? null,
    warning: ready.warning || null,
  };
}

function startView(start: GetInboxItemResponse["start"]): StartView {
  switch (start.oneofKind) {
    case "ready":
      return { kind: "ready", ready: readyView(start.ready) };
    case "queued":
      return { kind: "queued" };
    case "blockedReason":
      return { kind: "blocked", reason: start.blockedReason };
    default:
      throw new InvalidResponseError("An inbox item doesn't say whether it can be started");
  }
}

function neighbourView(neighbour: InboxNeighbour | undefined) {
  if (!neighbour?.item) {
    return null;
  }
  const { kind, id } = neighbour.item;
  return { kind: nameOf(KINDS, kind), id, title: neighbour.title };
}

export async function getInboxItem(token: string, item: ItemRef): Promise<ItemView> {
  const client = loops();
  const found = await unary(
    client,
    client.getInboxItem,
    { item: toRef(item) },
    { metadata: authMetadata(token) },
  );
  if (!found.member || found.solutions.length === 0) {
    throw new InvalidResponseError("An inbox item has no member or no solution");
  }
  return {
    member: memberView(found.member),
    goal: found.goal,
    claims: found.claims.map(({ text, sourceIds }) => ({ text, sourceIds })),
    sources: found.sources.map(sourceView),
    solutions: found.solutions.map((solution) => ({
      option: solution.option,
      title: solution.title,
      summary: solution.summary,
      impact: ratingView(solution.impact),
      scope: ratingView(solution.scope),
      risk: ratingView(solution.risk),
      issueTitle: solution.text?.title ?? "",
      issueBody: solution.text?.body ?? "",
    })),
    recommended: found.recommendedOption,
    chosen: found.chosenOption ?? null,
    origin: nameOf(ORIGINS, found.origin),
    start: startView(found.start),
    chart: found.chart
      ? {
          label: found.chart.label,
          points: found.chart.points.map(({ unixSeconds, value }) => ({
            at: new Date(Number(unixSeconds) * 1000).toISOString(),
            value,
          })),
          line: found.chart.line ?? null,
        }
      : null,
    activity: found.activity,
    events: found.events.map((event) => {
      const at = timestampToIso(event.at);
      if (at === null) {
        throw new InvalidResponseError("An event of an inbox item has no time");
      }
      const { title, text, points, isByPerson } = event;
      const email = event.email || null;
      return { at, title, text, points, url: linkOf(event.url), isByPerson, email };
    }),
    isHearted: found.isHearted,
    previous: neighbourView(found.previous),
    next: neighbourView(found.next),
  };
}

export interface ItemStart {
  option: number;
  solutionTitle: string;
  text: { title: string; body: string } | null;
  digest: string | null;
  designVersion: string | null;
}

export async function startInboxItem(token: string, item: ItemRef, start: ItemStart) {
  const client = loops();
  const { outcome } = await unary(
    client,
    client.startInboxItem,
    {
      item: toRef(item),
      option: start.option,
      solutionTitle: start.solutionTitle,
      text: start.text ?? undefined,
      digest: start.digest ?? undefined,
      designVersionPublicId: start.designVersion ?? undefined,
    },
    { metadata: authMetadata(token), timeoutMs: START_TIMEOUT_MS },
  );
  return {
    actionId: outcome.oneofKind === "queuedActionId" ? String(outcome.queuedActionId) : null,
  };
}

export async function archiveInboxItem(
  token: string,
  item: ItemRef,
  reason: ArchiveReasonName,
  note: string,
) {
  const client = loops();
  await unary(
    client,
    client.archiveInboxItem,
    { item: toRef(item), reason: REASONS[reason], note },
    { metadata: authMetadata(token) },
  );
}

export async function setInboxHeart(token: string, item: ItemRef, isHearted: boolean) {
  const client = loops();
  await unary(
    client,
    client.setInboxHeart,
    { item: toRef(item), isHearted },
    { metadata: authMetadata(token) },
  );
}

export async function snoozeInboxItem(token: string, item: ItemRef, hours: number) {
  const client = loops();
  await unary(
    client,
    client.snoozeInboxItem,
    { item: toRef(item), hours },
    { metadata: authMetadata(token) },
  );
}
