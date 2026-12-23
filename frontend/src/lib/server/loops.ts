import type { AnalysisStateName } from "$lib/analyses";
import type {
  DesignCheckName,
  DesignCommentView,
  DesignGoalName,
  DesignRegionView,
  DesignScreenView,
  DesignVersionView,
  DesignView,
  DesignViewportName,
} from "$lib/design-canvas";
import {
  EVIDENCE_READS,
  LOOP_CADENCES,
  LOOP_READS,
  RUNS_PER_WEEK_MAX,
  TOKENS_PER_WEEK_MAX,
  TOKENS_PER_WEEK_MIN,
  WRITABLE_CONTEXT_KINDS,
  readTour,
  type ContextItemView,
  type ContextKindName,
  type InboxItemView,
  type InboxTrayName,
  type LoopCadenceName,
  type LoopReadName,
  type LoopRunView,
  type LoopSettingsView,
  type LoopTemplateAreaName,
  type LoopTemplatePagesName,
  type LoopTemplateView,
  type LoopView,
  type SuggestionDetailView,
  type SuggestionLevelName,
  type SuggestionOutcomeName,
  type SuggestionStateName,
  type SuggestionView,
} from "$lib/loops";
import { AnalysisFailure, DesignViewport } from "$lib/proto/garimpo/v1/analyses";
import {
  ContextKind,
  DesignCheck,
  DesignGoal,
  InboxTray,
  LoopCadence,
  LoopRead,
  LoopSpentBudget,
  LoopTemplateArea,
  LoopTemplatePages,
  SuggestionLevel,
  SuggestionOutcome,
  SuggestionState,
  type Design,
  type DesignComment,
  type DesignScreen,
  type DesignVersion,
  type InboxItem,
  type Loop,
  type LoopRun,
  type LoopSettings,
  type LoopTemplate,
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

const TEMPLATE_AREAS: Partial<Record<LoopTemplateArea, LoopTemplateAreaName>> = {
  [LoopTemplateArea.PRODUCT]: "product",
  [LoopTemplateArea.GROWTH]: "growth",
  [LoopTemplateArea.ENGINEERING]: "engineering",
};

const TEMPLATE_PAGES: Partial<Record<LoopTemplatePages, LoopTemplatePagesName>> = {
  [LoopTemplatePages.UNUSED]: "unused",
  [LoopTemplatePages.OPTIONAL]: "optional",
  [LoopTemplatePages.NEEDED]: "needed",
  [LoopTemplatePages.NEEDED_WITH_COMPETITORS]: "needed_with_competitors",
  [LoopTemplatePages.REDESIGNED]: "redesigned",
};

const KINDS: Partial<Record<ContextKind, ContextKindName>> = {
  [ContextKind.LINK]: "link",
  [ContextKind.NOTE]: "note",
  [ContextKind.INSTRUCTION]: "instruction",
  [ContextKind.DESIGN_SYSTEM]: "design_system",
};

const VIEWPORTS: Partial<Record<DesignViewport, DesignViewportName>> = {
  [DesignViewport.DESKTOP]: "desktop",
  [DesignViewport.MOBILE]: "mobile",
};

const GOALS: Partial<Record<DesignGoal, DesignGoalName>> = {
  [DesignGoal.CLARITY]: "clarity",
  [DesignGoal.CONVERSION]: "conversion",
  [DesignGoal.ACCESSIBILITY]: "accessibility",
  [DesignGoal.CONSISTENCY]: "consistency",
};

const CHECKS: Partial<Record<DesignCheck, DesignCheckName>> = {
  [DesignCheck.CONTRAST]: "contrast",
  [DesignCheck.LABELS]: "labels",
  [DesignCheck.FOCUS_ORDER]: "focus_order",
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
    pageUrl: webUrl(raw.pageUrl),
    template: raw.template ?? null,
    tour: raw.tour.map((page) => ({
      url: knownUrl(page.url),
      label: page.label,
      isCompetitor: page.isCompetitor,
    })),
  };
}

function templateView(raw: LoopTemplate): LoopTemplateView {
  const settings = settingsView(present(raw.settings, "settings of a loop template"));
  return {
    slug: present(settings.template ?? undefined, "name of a loop template"),
    area: named(TEMPLATE_AREAS, raw.area, "LoopTemplateArea"),
    purpose: raw.purpose,
    evidence: raw.evidence,
    pages: named(TEMPLATE_PAGES, raw.pages, "LoopTemplatePages"),
    settings,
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

function knownUrl(raw: string): string {
  return present(webUrl(raw) ?? undefined, "address of a page");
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
    templates: response.templates.map(templateView),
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

function screenView(raw: DesignScreen): DesignScreenView {
  if (raw.width === 0 || raw.height === 0) {
    throw new InvalidResponseError("A screen in the response has no size");
  }
  return {
    publicId: raw.publicId,
    viewport: named(VIEWPORTS, raw.viewport, "DesignViewport"),
    width: raw.width,
    height: raw.height,
  };
}

function commentView(raw: DesignComment): DesignCommentView {
  return {
    publicId: raw.publicId,
    viewport: named(VIEWPORTS, raw.viewport, "DesignViewport"),
    region: raw.region ?? null,
    body: raw.body,
    createdAt: iso(raw.createdAt),
  };
}

function versionView(raw: DesignVersion): DesignVersionView {
  return {
    publicId: raw.publicId,
    option: raw.option,
    number: raw.number,
    revisesNumber: raw.revisesNumber ?? null,
    rationale: raw.rationale,
    improves: raw.improves.map((goal) => named(GOALS, goal, "DesignGoal")),
    html: raw.html,
    css: raw.css,
    accessible: raw.accessible,
    findings: raw.findings.map((finding) => ({
      check: named(CHECKS, finding.check, "DesignCheck"),
      blocks: finding.blocks,
      viewport: named(VIEWPORTS, finding.viewport, "DesignViewport"),
      element: finding.element,
      detail: finding.detail,
    })),
    screens: raw.screens.map(screenView),
    comments: raw.comments.map(commentView),
    issueTitle: raw.issueTitle,
    issueBody: raw.issueBody,
    createdAt: iso(raw.createdAt),
  };
}

function designView(raw: Design): DesignView {
  const system = present(raw.system, "design system");
  return {
    pageUrl: knownUrl(raw.pageUrl),
    capturedAt: iso(raw.capturedAt),
    system: {
      colors: system.colors,
      fonts: system.fonts,
      typeSizes: system.typeSizes,
      spacing: system.spacing,
      radii: system.radii,
      components: system.components,
      inconsistencies: system.inconsistencies,
    },
    screens: raw.screens.map(screenView),
    comments: raw.comments.map(commentView),
    versions: raw.versions.map(versionView),
    revision: raw.revision ? runView(raw.revision) : null,
    revisedVersion: raw.revisedVersionPublicId ?? null,
    chosenVersion: raw.chosenVersionPublicId ?? null,
    versionsPerOptionMax: raw.versionsPerOptionMax,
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
      points: signal.points.map((point) => ({
        at: new Date(Number(point.unixSeconds) * 1_000).toISOString(),
        value: point.value,
      })),
    })),
    pages: response.pages.map((page) => ({
      url: knownUrl(page.url),
      label: page.label,
      isCompetitor: page.isCompetitor,
      note: page.note,
      screen: screenView(present(page.screen, "screenshot of a page")),
      capturedAt: iso(page.capturedAt),
      item: page.item ?? null,
      measure: page.measure ?? null,
    })),
    comparison: response.comparison,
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
    design: response.design ? designView(response.design) : null,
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
    pageUrl: settings.pageUrl ?? undefined,
    template: settings.template ?? undefined,
    tour: settings.tour,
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
    designVersionPublicId?: string;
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

export async function getDesignScreen(
  token: string,
  suggestionPublicId: string,
  screenPublicId: string,
): Promise<Uint8Array> {
  const client = loops();
  const { imageWebp } = await unary(
    client,
    client.getDesignScreen,
    { suggestionPublicId, screenPublicId },
    { metadata: authMetadata(token) },
  );
  return imageWebp;
}

export interface NewDesignComment {
  version: string | null;
  viewport: DesignViewportName;
  region: DesignRegionView | null;
  body: string;
}

export async function commentOnDesign(
  token: string,
  suggestionPublicId: string,
  comment: NewDesignComment,
) {
  const client = loops();
  await unary(
    client,
    client.commentOnDesign,
    {
      suggestionPublicId,
      versionPublicId: comment.version ?? undefined,
      viewport: valueOf(VIEWPORTS, comment.viewport),
      region: comment.region ?? undefined,
      body: comment.body,
    },
    { metadata: authMetadata(token) },
  );
}

export async function removeDesignComment(
  token: string,
  suggestionPublicId: string,
  commentPublicId: string,
) {
  const client = loops();
  await unary(
    client,
    client.removeDesignComment,
    { suggestionPublicId, commentPublicId },
    { metadata: authMetadata(token) },
  );
}

export async function reviseDesign(
  token: string,
  suggestionPublicId: string,
  versionPublicId: string,
) {
  const client = loops();
  await unary(
    client,
    client.reviseDesign,
    { suggestionPublicId, versionPublicId },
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
  const pageUrl = readFormString(form, "page_url").trim();
  const template = readFormString(form, "template").trim();
  const tour = readTour(
    readFormString(form, "own_pages"),
    readFormString(form, "competitor_pages"),
  );
  if (name === "" || objective === "") {
    return "Give the loop a name and an objective.";
  }
  if (cadence === undefined) {
    return "Choose how often the loop runs.";
  }
  if (pageUrl !== "" && !pageUrl.startsWith("https://")) {
    return "The page needs an https:// address.";
  }
  if (typeof tour === "string") {
    return tour;
  }
  if (pageUrl !== "" && tour.length > 0) {
    return "A loop redesigns one page or visits a list of pages. Choose one of the two.";
  }
  const hasPages = pageUrl !== "" || tour.length > 0;
  if (!hasPages && !reads.some((read) => EVIDENCE_READS.includes(read))) {
    return (
      "Let the loop read runs, fuzzing and mutants, or signals, or give it pages to visit. " +
      "A suggestion cites them."
    );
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
  return {
    name,
    objective,
    cadence: cadence.id,
    reads,
    runsPerWeekMax,
    tokensPerWeekMax,
    pageUrl: pageUrl === "" ? null : pageUrl,
    template: template === "" ? null : template,
    tour,
  };
}

export function readContext(form: FormData) {
  const kind = WRITABLE_CONTEXT_KINDS.find(({ id }) => id === readFormString(form, "kind"));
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
