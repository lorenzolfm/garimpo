import type { AnalysisStateName } from "$lib/analyses";
import {
  CONTEXT_KINDS,
  EVIDENCE_READS,
  LOOP_CADENCES,
  LOOP_READS,
  RUNS_PER_WEEK_MAX,
  TOKENS_PER_WEEK_MAX,
  TOKENS_PER_WEEK_MIN,
  type ContextItemView,
  type ContextKindName,
  type InboxItemView,
  type InboxTrayName,
  type LoopCadenceName,
  type LoopReadName,
  type LoopRunView,
  type LoopSettingsView,
  type LoopView,
  type SuggestionDetailView,
  type SuggestionLevelName,
  type SuggestionOutcomeName,
  type SuggestionStateName,
  type SuggestionView,
} from "$lib/loops";
import { AnalysisFailure } from "$lib/proto/garimpo/v1/analyses";
import {
  ContextKind,
  InboxTray,
  LoopCadence,
  LoopRead,
  LoopSpentBudget,
  SuggestionLevel,
  SuggestionOutcome,
  SuggestionState,
  type InboxItem,
  type Loop,
  type LoopRun,
  type LoopSettings,
  type Suggestion,
} from "$lib/proto/garimpo/v1/loops";
import { RunState } from "$lib/proto/garimpo/v1/types";
import { FAILURES, REJECTIONS, STATES, TRIGGERS, iso, named } from "$lib/server/analyses";
import { readFormString } from "$lib/server/auth";
import {
  InvalidResponseError,
  authMetadata,
  describeGrpcError,
  grpcStatusToHttp,
  loops,
  unary,
} from "$lib/server/grpc";

const START_TIMEOUT_MS = 20_000;

const CADENCES: Partial<Record<LoopCadence, LoopCadenceName>> = {
  [LoopCadence.MANUAL]: "manual",
  [LoopCadence.DAILY]: "daily",
  [LoopCadence.WEEKLY]: "weekly",
};

const READS: Partial<Record<LoopRead, LoopReadName>> = {
  [LoopRead.RUNS]: "runs",
  [LoopRead.JOB_LOGS]: "job_logs",
  [LoopRead.TESTS]: "tests",
  [LoopRead.SIGNALS]: "signals",
  [LoopRead.INSIGHTS]: "insights",
};

const KINDS: Partial<Record<ContextKind, ContextKindName>> = {
  [ContextKind.LINK]: "link",
  [ContextKind.NOTE]: "note",
  [ContextKind.INSTRUCTION]: "instruction",
};

const SUGGESTION_STATES: Partial<Record<SuggestionState, SuggestionStateName>> = {
  [SuggestionState.NEW]: "new",
  [SuggestionState.STARTED]: "started",
  [SuggestionState.IN_PROGRESS]: "in_progress",
  [SuggestionState.READY_FOR_REVIEW]: "ready_for_review",
  [SuggestionState.MERGED]: "merged",
  [SuggestionState.CLOSED]: "closed",
  [SuggestionState.REFLECTED]: "reflected",
  [SuggestionState.DISMISSED]: "dismissed",
};

const LEVELS: Partial<Record<SuggestionLevel, SuggestionLevelName>> = {
  [SuggestionLevel.LOW]: "low",
  [SuggestionLevel.MEDIUM]: "medium",
  [SuggestionLevel.HIGH]: "high",
};

const OUTCOMES: Partial<Record<SuggestionOutcome, SuggestionOutcomeName>> = {
  [SuggestionOutcome.WORKED]: "worked",
  [SuggestionOutcome.DID_NOT_WORK]: "did_not_work",
  [SuggestionOutcome.UNCLEAR]: "unclear",
};

const RUN_STATES: Partial<Record<RunState, string>> = {
  [RunState.PENDING]: "pending",
  [RunState.RUNNING]: "running",
  [RunState.SUCCEEDED]: "succeeded",
  [RunState.FAILED]: "failed",
  [RunState.CANCELLED]: "cancelled",
  [RunState.HELD]: "held",
  [RunState.WAITING]: "waiting",
};

const TRAYS: Record<InboxTrayName, InboxTray> = {
  "needs-you": InboxTray.NEEDS_YOU,
  "in-flight": InboxTray.IN_FLIGHT,
  done: InboxTray.DONE,
};

function valueOf<Value extends number, Name extends string>(
  names: Partial<Record<Value, Name>>,
  name: Name,
): Value {
  const found = Object.entries(names).find(([, candidate]) => candidate === name);
  if (found === undefined) {
    throw new Error(`Invariant violation: no enum value for ${name}`);
  }
  return Number(found[0]) as Value;
}

function present<T>(value: T | undefined, what: string): T {
  if (value === undefined) {
    throw new InvalidResponseError(`The response has no ${what}`);
  }
  return value;
}

function settingsView(raw: LoopSettings): LoopSettingsView {
  return {
    name: raw.name,
    objective: raw.objective,
    cadence: named(CADENCES, raw.cadence, "LoopCadence"),
    reads: raw.reads.map((read) => named(READS, read, "LoopRead")),
    runsPerWeekMax: raw.runsPerWeekMax,
    tokensPerWeekMax: Number(raw.tokensPerWeekMax),
  };
}

function runView(raw: LoopRun): LoopRunView {
  const state: AnalysisStateName = named(STATES, raw.state, "AnalysisState");
  return {
    publicId: raw.publicId,
    trigger: named(TRIGGERS, raw.trigger, "AnalysisTrigger"),
    state,
    attempts: raw.attempts,
    model: raw.model ?? null,
    tokens: Number(raw.inputTokens + raw.outputTokens),
    costMicrousd: raw.costMicrousd === undefined ? null : Number(raw.costMicrousd),
    lastFailure:
      raw.lastFailure === AnalysisFailure.UNSPECIFIED
        ? null
        : named(FAILURES, raw.lastFailure, "AnalysisFailure"),
    summary: raw.summary ?? null,
    requestedAt: iso(raw.requestedAt),
    finishedAt: iso(raw.finishedAt),
    rejections: raw.rejections.map((rejection) => ({
      title: rejection.title,
      reason: named(REJECTIONS, rejection.reason, "AnalysisRejectionReason"),
    })),
  };
}

function spentView(spent: LoopSpentBudget): LoopView["spent"] {
  switch (spent) {
    case LoopSpentBudget.UNSPECIFIED:
      return null;
    case LoopSpentBudget.RUNS:
      return "runs";
    case LoopSpentBudget.TOKENS:
      return "tokens";
    default:
      throw new InvalidResponseError(`Unexpected LoopSpentBudget value: ${String(spent)}`);
  }
}

export function loopView(raw: Loop): LoopView {
  const use = present(raw.use, "budget of a loop");
  return {
    publicId: raw.publicId,
    settings: settingsView(present(raw.settings, "settings of a loop")),
    paused: raw.paused,
    runsUsed: use.runs,
    tokensUsed: Number(use.tokens),
    costMicrousd: use.costMicrousd === undefined ? null : Number(use.costMicrousd),
    spent: spentView(use.spent),
    lastRun: raw.lastRun ? runView(raw.lastRun) : null,
    newSuggestions: raw.newSuggestions,
  };
}

function webUrl(raw: string | undefined): string | null {
  if (raw === undefined) {
    return null;
  }
  if (!/^https?:\/\//.test(raw)) {
    throw new InvalidResponseError("An address in the response isn't http(s)");
  }
  return raw;
}

export function suggestionView(raw: Suggestion): SuggestionView {
  return {
    publicId: raw.publicId,
    title: raw.title,
    problem: raw.problem,
    impact: named(LEVELS, raw.impact, "SuggestionLevel"),
    state: named(SUGGESTION_STATES, raw.state, "SuggestionState"),
    issueNumber: raw.issueNumber ?? null,
    issueUrl: webUrl(raw.issueUrl),
    pullRequestNumber: raw.pullRequestNumber ?? null,
    pullRequestUrl: webUrl(raw.pullRequestUrl),
    dismissReason: raw.dismissReason ?? null,
    outcome:
      raw.outcome === SuggestionOutcome.UNSPECIFIED
        ? null
        : named(OUTCOMES, raw.outcome, "SuggestionOutcome"),
    outcomeNote: raw.outcomeNote ?? null,
    createdAt: iso(raw.createdAt),
    stateChangedAt: iso(raw.stateChangedAt),
  };
}

function itemView(raw: InboxItem): InboxItemView {
  return {
    suggestion: suggestionView(present(raw.suggestion, "suggestion")),
    loopPublicId: raw.loopPublicId,
    loopName: raw.loopName,
    projectSlug: raw.projectSlug,
  };
}

export async function listInbox(token: string, tray: InboxTrayName) {
  const client = loops();
  const response = await unary(
    client,
    client.listInbox,
    { tray: TRAYS[tray] },
    { metadata: authMetadata(token) },
  );
  return {
    items: response.items.map(itemView),
    hasMore: response.hasMore,
    counts: {
      "needs-you": response.needsYou,
      "in-flight": response.inFlight,
      done: response.done,
    } satisfies Record<InboxTrayName, number>,
  };
}

export async function getProjectLoops(token: string, projectSlug: string) {
  const client = loops();
  const response = await unary(
    client,
    client.getProjectLoops,
    { projectSlug },
    { metadata: authMetadata(token) },
  );
  return {
    projectPublicId: response.projectPublicId,
    loops: response.loops.map(loopView),
    context: response.context.map((item): ContextItemView => ({
      publicId: item.publicId,
      kind: named(KINDS, item.kind, "ContextKind"),
      title: item.title,
      url: webUrl(item.url),
      body: item.body ?? null,
    })),
  };
}

export async function getLoop(token: string, loopPublicId: string) {
  const client = loops();
  const response = await unary(
    client,
    client.getLoop,
    { loopPublicId },
    { metadata: authMetadata(token) },
  );
  return {
    projectSlug: response.projectSlug,
    loop: loopView(present(response.loop, "loop")),
    runs: response.runs.map(runView),
    suggestions: response.suggestions.map(suggestionView),
  };
}

export async function getSuggestion(
  token: string,
  suggestionPublicId: string,
): Promise<SuggestionDetailView> {
  const client = loops();
  const response = await unary(
    client,
    client.getSuggestion,
    { suggestionPublicId },
    { metadata: authMetadata(token) },
  );
  if (response.recommendedOption >= response.options.length) {
    throw new InvalidResponseError("The recommended option isn't one of the options");
  }
  return {
    item: itemView(present(response.item, "suggestion")),
    options: response.options.map((option) => ({
      title: option.title,
      summary: option.summary,
      impact: option.impact,
      scope: option.scope,
      risk: option.risk,
      riskLevel: named(LEVELS, option.riskLevel, "SuggestionLevel"),
      issueTitle: option.issueTitle,
      issueBody: option.issueBody,
    })),
    recommended: response.recommendedOption,
    chosen: response.chosenOption ?? null,
    signals: response.signals.map((signal) => ({
      note: signal.note,
      query: signal.query,
      measure: signal.measure,
      series: signal.series ?? null,
      citedValue: signal.citedValue,
      observedValue: signal.observedValue,
      windowStart: iso(signal.windowStart),
      windowEnd: iso(signal.windowEnd),
    })),
    runs: response.runs.map((run) => ({
      note: run.note,
      runId: String(run.runId),
      state: named(RUN_STATES, run.state, "RunState"),
      refName: run.refName,
      headSha: run.headSha,
      createdAt: iso(run.createdAt),
    })),
    events: response.events.map((event) => ({
      state: named(SUGGESTION_STATES, event.state, "SuggestionState"),
      at: iso(event.at),
    })),
    issueFooter: response.issueFooter,
    repository: response.repository,
    canFile: response.canFile,
    beingStarted: response.beingStarted,
    startWasInterrupted: response.startWasInterrupted,
  };
}

function settingsMessage(settings: LoopSettingsView): LoopSettings {
  return {
    name: settings.name,
    objective: settings.objective,
    cadence: valueOf(CADENCES, settings.cadence),
    reads: settings.reads.map((read) => valueOf(READS, read)),
    runsPerWeekMax: settings.runsPerWeekMax,
    tokensPerWeekMax: BigInt(settings.tokensPerWeekMax),
  };
}

export async function createLoop(
  token: string,
  projectPublicId: string,
  settings: LoopSettingsView,
): Promise<string> {
  const client = loops();
  const { loopPublicId } = await unary(
    client,
    client.createLoop,
    { projectPublicId, settings: settingsMessage(settings) },
    { metadata: authMetadata(token) },
  );
  return loopPublicId;
}

export async function updateLoop(token: string, loopPublicId: string, settings: LoopSettingsView) {
  const client = loops();
  await unary(
    client,
    client.updateLoop,
    { loopPublicId, settings: settingsMessage(settings) },
    { metadata: authMetadata(token) },
  );
}

export async function setLoopPaused(token: string, loopPublicId: string, paused: boolean) {
  const client = loops();
  await unary(
    client,
    client.setLoopPaused,
    { loopPublicId, paused },
    { metadata: authMetadata(token) },
  );
}

export async function runLoop(token: string, loopPublicId: string) {
  const client = loops();
  await unary(client, client.runLoop, { loopPublicId }, { metadata: authMetadata(token) });
}

export async function addContextItem(
  token: string,
  projectPublicId: string,
  item: { kind: ContextKindName; title: string; url: string; body: string },
) {
  const client = loops();
  await unary(
    client,
    client.addContextItem,
    {
      projectPublicId,
      kind: valueOf(KINDS, item.kind),
      title: item.title,
      url: item.kind === "link" ? item.url : undefined,
      body: item.body.trim() === "" ? undefined : item.body,
    },
    { metadata: authMetadata(token) },
  );
}

export async function removeContextItem(token: string, itemPublicId: string) {
  const client = loops();
  await unary(
    client,
    client.removeContextItem,
    { itemPublicId },
    { metadata: authMetadata(token) },
  );
}

export async function startSuggestion(
  token: string,
  start: {
    suggestionPublicId: string;
    option: number;
    issueTitle: string;
    issueBody: string;
  },
) {
  const client = loops();
  await unary(client, client.startSuggestion, start, {
    metadata: authMetadata(token),
    timeoutMs: START_TIMEOUT_MS,
  });
}

export async function dismissSuggestion(token: string, suggestionPublicId: string, reason: string) {
  const client = loops();
  await unary(
    client,
    client.dismissSuggestion,
    { suggestionPublicId, reason },
    { metadata: authMetadata(token) },
  );
}

export async function reflectSuggestion(
  token: string,
  suggestionPublicId: string,
  outcome: SuggestionOutcomeName,
  note: string,
) {
  const client = loops();
  await unary(
    client,
    client.reflectSuggestion,
    {
      suggestionPublicId,
      outcome: valueOf(OUTCOMES, outcome),
      note: note.trim() === "" ? undefined : note,
    },
    { metadata: authMetadata(token) },
  );
}

export function loopsProblem(caught: unknown): { status: number; message: string } {
  const info = describeGrpcError(caught, { service: "control" });
  return { status: grpcStatusToHttp(info.code), message: info.message };
}

export function readSettings(form: FormData): LoopSettingsView | string {
  const name = readFormString(form, "name").trim();
  const objective = readFormString(form, "objective").trim();
  const cadence = LOOP_CADENCES.find(({ id }) => id === readFormString(form, "cadence"));
  const asked = form.getAll("reads");
  const reads = LOOP_READS.map(({ id }) => id).filter((id) => asked.includes(id));
  const runsPerWeekMax = Number(readFormString(form, "runs_per_week_max"));
  const tokensPerWeekMax = Number(readFormString(form, "tokens_per_week_max"));
  if (name === "" || objective === "") {
    return "Give the loop a name and an objective.";
  }
  if (cadence === undefined) {
    return "Choose how often the loop runs.";
  }
  if (!reads.some((read) => EVIDENCE_READS.includes(read))) {
    return "Let the loop read runs, fuzzing and mutants, or signals. A suggestion cites them.";
  }
  if (
    !Number.isInteger(runsPerWeekMax) ||
    runsPerWeekMax < 1 ||
    runsPerWeekMax > RUNS_PER_WEEK_MAX
  ) {
    return `Allow 1 to ${RUNS_PER_WEEK_MAX} runs a week.`;
  }
  if (
    !Number.isInteger(tokensPerWeekMax) ||
    tokensPerWeekMax < TOKENS_PER_WEEK_MIN ||
    tokensPerWeekMax > TOKENS_PER_WEEK_MAX
  ) {
    return "Allow 100,000 to 100,000,000 tokens a week.";
  }
  return { name, objective, cadence: cadence.id, reads, runsPerWeekMax, tokensPerWeekMax };
}

export function readContext(form: FormData) {
  const kind = CONTEXT_KINDS.find(({ id }) => id === readFormString(form, "kind"));
  const title = readFormString(form, "title").trim();
  const url = readFormString(form, "url").trim();
  const body = readFormString(form, "body").trim();
  if (kind === undefined || title === "") {
    return "Give the context a kind and a title.";
  }
  if (kind.id === "link" && !url.startsWith("https://")) {
    return "A link needs an https:// address.";
  }
  if (kind.id !== "link" && body === "") {
    return `Write the text of the ${kind.label.toLowerCase()}.`;
  }
  return { kind: kind.id, title, url, body };
}
