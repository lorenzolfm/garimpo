import type {
  CheckRoleName,
  CheckSourceName,
  CheckView,
  ComparisonName,
  FixStageName,
  FixView,
  OutcomeView,
  PlanEdit,
  PlanView,
  ProposalView,
  ReadingView,
  VerdictName,
} from "$lib/fix-check";
import type {
  CheckedSourceName,
  InboxGradeName,
  InboxGroupingName,
  InboxKindName,
  InboxMemberView,
  InboxQuery,
  InboxRowView,
  InboxStateName,
  InboxSummaryView,
  InboxTrayName,
  InboxView,
  SourceCheckView,
} from "$lib/inbox";
import type {
  ArchiveReasonName,
  ItemView,
  LevelName,
  OriginName,
  RatingView,
  SameProblemView,
  SourceView,
  StartView,
  VerbName,
} from "$lib/inbox-item";
import { SuggestionLevel } from "$lib/proto/garimpo/v1/analyses";
import {
  FixAnswer,
  FixComparison,
  FixRole,
  FixSource,
  FixStage,
  FixVerdict,
  InboxArchiveReason,
  InboxCheckSource,
  InboxGrade,
  InboxGrouping,
  InboxKind,
  InboxOrigin,
  InboxState,
  InboxTray,
  InboxVerb,
  type FixCheck,
  type FixPlan,
  type FixProposal,
  type FixReading,
  type GetInboxItemResponse,
  type InboxCheck,
  type InboxFix,
  type InboxMember,
  type InboxNeighbour,
  type InboxRating,
  type InboxReady,
  type InboxRow,
  type InboxSameProblem,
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
  verifying: InboxState.VERIFYING,
  fixed: InboxState.FIXED,
  "not-fixed": InboxState.NOT_FIXED,
  "got-worse": InboxState.GOT_WORSE,
  "cant-tell": InboxState.CANT_TELL,
  "check-now": InboxState.CHECK_NOW,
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
  evidence: InboxOrigin.EVIDENCE,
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

const VERDICTS: Record<VerdictName, FixVerdict> = {
  fixed: FixVerdict.FIXED,
  "not-fixed": FixVerdict.NOT_FIXED,
  worse: FixVerdict.WORSE,
  "cant-tell": FixVerdict.CANT_TELL,
};

const STAGES: Record<FixStageName, FixStage> = {
  started: FixStage.STARTED,
  merged: FixStage.MERGED,
  stuck: FixStage.STUCK,
  watching: FixStage.WATCHING,
  judged: FixStage.JUDGED,
};

const ROLES: Record<CheckRoleName, FixRole> = {
  problem: FixRole.PROBLEM,
  guard: FixRole.GUARD,
  traffic: FixRole.TRAFFIC,
};

const COMPARISONS: Record<ComparisonName, FixComparison> = {
  above: FixComparison.ABOVE,
  "at-least": FixComparison.AT_LEAST,
  below: FixComparison.BELOW,
  "at-most": FixComparison.AT_MOST,
};

const CHECK_SOURCES: Record<CheckSourceName, FixSource> = {
  metrics: FixSource.METRICS,
  logs: FixSource.LOGS,
  database: FixSource.DATABASE,
};

const CHECKED: Record<CheckedSourceName, InboxCheckSource> = {
  sentinel: InboxCheckSource.SENTINEL,
  insights: InboxCheckSource.INSIGHTS,
};

const ANSWERS = { comment: FixAnswer.COMMENT, reopen: FixAnswer.REOPEN } as const;
export type FixAnswerName = keyof typeof ANSWERS;

function nameOf<Name extends string>(names: Record<Name, number>, value: number): Name {
  const found = (Object.keys(names) as Name[]).find((name) => names[name] === value);
  if (found === undefined) {
    throw new InvalidResponseError(`The inbox has an unknown value ${value}`);
  }
  return found;
}

export function gradeName(grade: InboxGrade | undefined): InboxGradeName | null {
  return grade === undefined || grade === InboxGrade.UNSPECIFIED ? null : nameOf(GRADES, grade);
}

function webUrl(url: string | undefined): string | null {
  return url !== undefined && /^https?:\/\//.test(url) ? url : null;
}

function textOrNull(text: string): string | null {
  return text.trim() || null;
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
    chosenGrade: gradeName(member.chosenGrade),
    startedAt: timestampToIso(member.startedAt),
    changedAt: timestampToIso(member.changedAt),
    stoppedAt: timestampToIso(member.stoppedAt),
    comebacks: member.comebacks,
    issueUrl: webUrl(member.issueUrl),
    recommendedFix: textOrNull(member.recommendedFix),
  };
}

export function rowView(row: InboxRow): InboxRowView {
  if (row.members.length === 0) {
    throw new InvalidResponseError("An inbox row has no items");
  }
  return {
    title: row.title,
    sharesCause: row.sharesCause,
    grade: nameOf(GRADES, row.grade),
    reason: row.reason,
    startedAt: timestampToIso(row.startedAt),
    problems: row.problems,
    members: row.members.map(memberView),
    recommendedFix: textOrNull(row.recommendedFix),
    note: textOrNull(row.note),
    isEvent: row.isEvent,
  };
}

function sourceCheckView({ source, checkedAt, failure }: InboxCheck): SourceCheckView {
  const checked = timestampToIso(checkedAt);
  let parsedFailure: SourceCheckView["failure"] = null;
  if (failure) {
    const since = timestampToIso(failure.since);
    if (since === null) {
      throw new InvalidResponseError("A failing source check has no time");
    }
    const error = failure.error.trim();
    if (error === "") {
      throw new InvalidResponseError("A failing source check has no error");
    }
    parsedFailure = { since, error };
  }
  if (checked === null && parsedFailure === null) {
    throw new InvalidResponseError("A source check has neither a time nor a failure");
  }
  return {
    source: nameOf(CHECKED, source),
    checkedAt: checked,
    failure: parsedFailure,
  };
}

function sourceCheckViews(checks: readonly InboxCheck[]): SourceCheckView[] {
  const seen = new Set<CheckedSourceName>();
  return checks.map((check) => {
    const view = sourceCheckView(check);
    if (seen.has(view.source)) {
      throw new InvalidResponseError(`Duplicate source check for ${view.source}`);
    }
    seen.add(view.source);
    return view;
  });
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
    checks: sourceCheckViews(response.checks),
    counts: {
      "needs-you": response.needsYou,
      "in-flight": response.inFlight,
      snoozed: response.snoozed,
      done: response.done,
    },
    actNow: response.actNow.map(rowView),
    actNowTotal: response.actNowTotal,
    stopped: response.stopped.map(rowView),
    stoppedTotal: response.stoppedTotal,
    groups: response.groups.map((group) => ({
      key: group.key,
      name: group.name,
      suggested: group.suggested,
      held: group.held,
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

export async function listSourceChecks(token: string): Promise<SourceCheckView[]> {
  const client = loops();
  const response = await unary(
    client,
    client.listSourceChecks,
    {},
    { metadata: authMetadata(token) },
  );
  return sourceCheckViews(response.checks);
}

export async function getInboxSummary(
  token: string,
  options?: { timeoutMs?: number },
): Promise<InboxSummaryView> {
  const client = loops();
  const response = await unary(
    client,
    client.getInboxSummary,
    {},
    { metadata: authMetadata(token), timeoutMs: options?.timeoutMs },
  );
  if (!response.pendingByKind) {
    throw new InvalidResponseError("The inbox summary has no kind counts");
  }
  return {
    actNow: response.actNow,
    counts: {
      "needs-you": response.needsYou,
      "in-flight": response.inFlight,
      snoozed: response.snoozed,
      done: response.done,
    },
    pendingByKind: {
      findings: response.pendingByKind.findings,
      insights: response.pendingByKind.insights,
      suggestions: response.pendingByKind.suggestions,
    },
    isPartial: response.isPartial,
    missing: response.missing.map((kind) => nameOf(KINDS, kind)),
    isCut: response.isCut,
    sentinelPaused: response.sentinelPaused,
  };
}

export async function tryGetInboxSummary(token: string): Promise<InboxSummaryView | null> {
  try {
    return await getInboxSummary(token, { timeoutMs: ACT_NOW_TIMEOUT_MS });
  } catch (caught) {
    console.error("Loading the inbox summary failed:", caught);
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

function sourceView(source: InboxSource): SourceView {
  return {
    id: source.id,
    label: source.label,
    text: source.text,
    technicalDetail: textOrNull(source.technicalDetail),
    url: linkOf(source.url),
    at: timestampToIso(source.at),
  };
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

function proposalView(proposal: FixProposal): ProposalView {
  return {
    title: proposal.title,
    source: nameOf(CHECK_SOURCES, proposal.source),
    query: proposal.query,
    comparison: nameOf(COMPARISONS, proposal.comparison),
    threshold: proposal.threshold,
  };
}

function checkView(check: FixCheck | undefined): CheckView {
  if (!check) {
    throw new InvalidResponseError("A row of a check has no check");
  }
  return {
    title: check.title,
    role: nameOf(ROLES, check.role),
    source: check.source,
    query: check.query,
    comparison: nameOf(COMPARISONS, check.comparison),
    threshold: check.threshold,
    windowMinutes: check.windowMinutes,
    before: check.before ?? null,
  };
}

function planView(plan: FixPlan): PlanView {
  return { ...plan, checks: plan.checks.map(checkView) };
}

function outcomeView({ outcome }: FixReading): OutcomeView {
  switch (outcome.oneofKind) {
    case "value":
      return { kind: "value", value: outcome.value };
    case "quiet":
      return { kind: "quiet" };
    case "unreadable":
      return { kind: "unreadable", why: outcome.unreadable };
    default:
      throw new InvalidResponseError("A reading of a check has no outcome");
  }
}

function readingView(reading: FixReading): ReadingView {
  return { label: reading.label, at: timestampToIso(reading.at), outcome: outcomeView(reading) };
}

function fixView(fix: InboxFix): FixView {
  if (!fix.plan) {
    throw new InvalidResponseError("A fix has no plan");
  }
  const url = webUrl(fix.pullRequestUrl);
  const number = fix.pullRequestNumber;
  const { decision } = fix;
  return {
    stage: nameOf(STAGES, fix.stage),
    plan: planView(fix.plan),
    solution: fix.solution || null,
    startedAt: timestampToIso(fix.startedAt),
    pullRequest: url !== null && number !== undefined ? { url, number } : null,
    mergedAt: timestampToIso(fix.mergedAt),
    deployedAt: timestampToIso(fix.deployedAt),
    version: fix.version ?? null,
    nextLookAt: timestampToIso(fix.nextLookAt),
    isAsked: fix.isAsked,
    stuckReason: fix.stuckReason || null,
    decision: decision
      ? {
          verdict: nameOf(VERDICTS, decision.verdict),
          verdictOfGarimpo: nameOf(VERDICTS, decision.verdictOfGarimpo),
          reason: decision.reason,
          at: timestampToIso(decision.at),
          isOverruled: decision.isOverruled,
        }
      : null,
    rows: fix.rows.map((row) => ({
      check: checkView(row.check),
      atStart: row.atStart ? readingView(row.atStart) : null,
      beforeDeploy: row.beforeDeploy ? readingView(row.beforeDeploy) : null,
      readings: row.readings.map(readingView),
      verdict: row.verdict === FixVerdict.UNSPECIFIED ? null : nameOf(VERDICTS, row.verdict),
    })),
    rollBack: fix.rollBack || null,
    comment: fix.comment || null,
    canReopen: fix.canReopen,
    tried: fix.tried.map((tried) => ({
      solution: tried.solution || null,
      verdict: nameOf(VERDICTS, tried.verdict),
      reason: tried.reason,
      at: timestampToIso(tried.at),
    })),
  };
}

function toPlanEdit({ digest, watchHours, kept, added }: PlanEdit) {
  return {
    digest,
    watchHours,
    checks: [
      ...kept.map(({ position, comparison, threshold }) => ({
        check: {
          oneofKind: "kept" as const,
          kept: { position, comparison: COMPARISONS[comparison], threshold },
        },
      })),
      ...added.map(({ title, source, query, comparison, threshold }) => ({
        check: {
          oneofKind: "added" as const,
          added: {
            title,
            source: CHECK_SOURCES[source],
            query,
            comparison: COMPARISONS[comparison],
            threshold,
          },
        },
      })),
    ],
  };
}

function neighbourView(neighbour: InboxNeighbour | undefined) {
  if (!neighbour?.item) {
    return null;
  }
  const { kind, id } = neighbour.item;
  return { kind: nameOf(KINDS, kind), id, title: neighbour.title };
}

function sameProblemView({ item, title, isUnderWay }: InboxSameProblem): SameProblemView {
  if (!item) {
    throw new InvalidResponseError("An item with the same problem has no reference");
  }
  return { kind: nameOf(KINDS, item.kind), id: item.id, title, isUnderWay };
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
    whatIsWrong: textOrNull(found.whatIsWrong),
    whyItMatters: textOrNull(found.whyItMatters),
    noRecommendation: textOrNull(found.noRecommendation),
    claims: found.claims.map(({ text, sourceIds }) => ({ text, sourceIds })),
    sources: found.sources.map(sourceView),
    solutions: found.solutions.map((solution) => ({
      option: solution.option,
      title: solution.title,
      summary: solution.summary,
      isRunbook: solution.isRunbook,
      impact: ratingView(solution.impact),
      scope: ratingView(solution.scope),
      risk: ratingView(solution.risk),
      issueTitle: solution.text?.title ?? "",
      issueBody: solution.text?.body ?? "",
      checks: solution.checks.map(proposalView),
    })),
    recommended: found.recommendedOption,
    chosen: found.chosenOption ?? null,
    origin: nameOf(ORIGINS, found.origin),
    start: startView(found.start),
    plan: found.plan ? planView(found.plan) : null,
    fix: found.fix ? fixView(found.fix) : null,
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
    canUnmute: found.canUnmute,
    sameProblem: found.sameProblem.map(sameProblemView),
    coveringFinding: found.coveringFingerprint ?? null,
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
  plan: PlanEdit | null;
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
      plan: start.plan === null ? undefined : toPlanEdit(start.plan),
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

export async function unmuteInboxItem(token: string, item: ItemRef) {
  const client = loops();
  await unary(
    client,
    client.unmuteInboxItem,
    { item: toRef(item) },
    { metadata: authMetadata(token) },
  );
}

export async function checkFixNow(token: string, item: ItemRef) {
  const client = loops();
  await unary(client, client.checkFixNow, { item: toRef(item) }, { metadata: authMetadata(token) });
}

export async function overruleFix(token: string, item: ItemRef, verdict: VerdictName) {
  const client = loops();
  await unary(
    client,
    client.overruleFix,
    { item: toRef(item), verdict: VERDICTS[verdict] },
    { metadata: authMetadata(token) },
  );
}

export async function answerFixIssue(token: string, item: ItemRef, answer: FixAnswerName) {
  const client = loops();
  await unary(
    client,
    client.answerFixIssue,
    { item: toRef(item), answer: ANSWERS[answer] },
    { metadata: authMetadata(token), timeoutMs: START_TIMEOUT_MS },
  );
}
