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
import {
  InboxGrade,
  InboxGrouping,
  InboxKind,
  InboxState,
  InboxTray,
  type InboxMember,
  type InboxRow,
} from "$lib/proto/garimpo/v1/loops";
import { authMetadata, InvalidResponseError, loops, unary } from "./grpc";
import { timestampToIso } from "./proto";

const ACT_NOW_TIMEOUT_MS = 1_500;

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

function nameOf<Name extends string>(names: Record<Name, number>, value: number): Name {
  const found = (Object.keys(names) as Name[]).find((name) => names[name] === value);
  if (found === undefined) {
    throw new InvalidResponseError(`The inbox has an unknown value ${value}`);
  }
  return found;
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
    issueUrl: /^https?:\/\//.test(member.issueUrl) ? member.issueUrl : null,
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
