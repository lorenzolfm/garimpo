import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";
import { INBOX_GRADES, itemHref, kindHref, type InboxGradeName } from "$lib/inbox";
import { assertInvariant, assertNever } from "$lib/invariant";
import { rankInsights, type InsightSignalKindName, type ListedInsightView } from "$lib/insights";
import { effectiveBlockedCiSlots, type WorkerView } from "$lib/machines";
import { formatConfigSyncErrorPreview, hasConfigSyncError } from "$lib/projects";
import {
  runPriorityRank,
  type HeldRunCount,
  type RunPriorityContext,
  type RunView,
} from "$lib/runs";
import type { BatchKindName, SlotStatusName, SlotView } from "$lib/schedule";

export const BRIEFING_WORKERS_MAX = 200;
export const BRIEFING_PROJECTS_MAX = 200;
export const BRIEFING_RUNS_LIMIT = 50;
export const BRIEFING_INSIGHTS_LIMIT = 200;
export const BRIEFING_FINDINGS_MAX_INPUT = 256;
export const BRIEFING_SLOTS_MAX_INPUT = 500;
export const BRIEFING_ACTIVE_RUNS_MAX = 5;
export const BRIEFING_FAILURES_MAX = 5;
export const BRIEFING_INSIGHTS_MAX = 3;
export const BRIEFING_FINDINGS_MAX = 3;
export const BRIEFING_SLOTS_MAX = 5;

const HEADS_PREFIX = "refs/heads/";
const SENTINEL_FINGERPRINT_PATTERN = /^[0-9a-f]{16}$/;

assertInvariant(BRIEFING_WORKERS_MAX > 0, "BRIEFING_WORKERS_MAX must be positive");
assertInvariant(BRIEFING_PROJECTS_MAX > 0, "BRIEFING_PROJECTS_MAX must be positive");
assertInvariant(
  BRIEFING_ACTIVE_RUNS_MAX > 0 && BRIEFING_ACTIVE_RUNS_MAX <= BRIEFING_RUNS_LIMIT,
  "BRIEFING_ACTIVE_RUNS_MAX must be within BRIEFING_RUNS_LIMIT",
);
assertInvariant(
  BRIEFING_FAILURES_MAX > 0 && BRIEFING_FAILURES_MAX <= BRIEFING_RUNS_LIMIT,
  "BRIEFING_FAILURES_MAX must be within BRIEFING_RUNS_LIMIT",
);
assertInvariant(
  BRIEFING_INSIGHTS_MAX > 0 && BRIEFING_INSIGHTS_MAX <= BRIEFING_INSIGHTS_LIMIT,
  "BRIEFING_INSIGHTS_MAX must be within BRIEFING_INSIGHTS_LIMIT",
);
assertInvariant(
  BRIEFING_FINDINGS_MAX > 0 && BRIEFING_FINDINGS_MAX <= BRIEFING_FINDINGS_MAX_INPUT,
  "BRIEFING_FINDINGS_MAX must be within BRIEFING_FINDINGS_MAX_INPUT",
);
assertInvariant(
  BRIEFING_SLOTS_MAX > 0 && BRIEFING_SLOTS_MAX <= BRIEFING_SLOTS_MAX_INPUT,
  "BRIEFING_SLOTS_MAX must be within BRIEFING_SLOTS_MAX_INPUT",
);

export type BriefingSource<T> =
  | { readonly status: "ok"; readonly data: T }
  | { readonly status: "error"; readonly problem: string };

export type BriefingFindingState =
  "held" | "open" | "quiet" | "closed completed" | "closed not planned" | "muted" | "unknown";

export interface BriefingProject {
  readonly id: string;
  readonly slug: string;
  readonly defaultBranch: string;
  readonly enabled: boolean;
  readonly configSyncError?: string | null;
  readonly configSyncErrorAt?: string | null;
}

export interface BriefingFinding {
  readonly fingerprint: string;
  readonly title: string;
  readonly subject: string;
  readonly grade: InboxGradeName | null;
  readonly state: BriefingFindingState;
  readonly lastSeen: string | null;
}

export interface BriefingFindingsPayload {
  readonly findings: readonly BriefingFinding[];
  readonly hasMore: boolean;
  readonly pendingCount?: number;
}

export interface CapacityBriefing {
  readonly online: number;
  readonly gated: number;
  readonly offline: number;
  readonly draining: number;
  readonly paused: number;
  readonly totalWorkers: number;
  readonly totalSlots: number;
  readonly onlineSlots: number;
  readonly heldSlots: number;
}

export type CapacityStatusBadge =
  | { readonly tone: "ok"; readonly label: `${number} ready` }
  | { readonly tone: "warning"; readonly label: "0 ready" | "0 online" };

export interface ActiveRunItem extends Readonly<RunPriorityContext> {
  readonly id: string;
  readonly projectSlug: string;
  readonly refName: string;
  readonly shortRef: string;
  readonly headSha: string;
  readonly state: "running" | "waiting" | "pending" | "held";
  readonly createdAt: string | null;
  readonly startedAt: string | null;
  readonly href: string;
}

export interface ActiveRunsBriefing {
  readonly runningCount: number;
  readonly waitingCount: number;
  readonly pendingCount: number;
  readonly held: HeldRunCount;
  readonly items: readonly ActiveRunItem[];
}

export interface DefaultBranchFailureItem {
  readonly id: string;
  readonly projectId: string;
  readonly projectSlug: string;
  readonly refName: string;
  readonly branch: string;
  readonly headSha: string;
  readonly actor: string;
  readonly createdAt: string | null;
  readonly finishedAt: string | null;
  readonly href: string;
}

export interface ConfigSyncErrorItem {
  readonly projectId: string;
  readonly projectSlug: string;
  readonly error: string;
  readonly errorAt: string | null;
  readonly href: string;
}

export interface DefaultBranchFailuresBriefing {
  readonly totalProjects: number;
  readonly failureCount: number;
  readonly items: readonly DefaultBranchFailureItem[];
  readonly configSyncErrorCount: number;
  readonly configSyncErrors: readonly ConfigSyncErrorItem[];
}

export interface BriefingInsightItem {
  readonly id: string;
  readonly projectSlug: string;
  readonly title: string;
  readonly signalKind: InsightSignalKindName;
  readonly href: string;
}

export interface InsightsBriefing {
  readonly openCount: number;
  readonly hasMore: boolean;
  readonly items: readonly BriefingInsightItem[];
}

export interface BriefingFindingItem {
  readonly fingerprint: string;
  readonly title: string;
  readonly subject: string;
  readonly grade: InboxGradeName | null;
  readonly lastSeen: string | null;
  readonly href: string;
}

export interface FindingsBriefing {
  readonly openCount: number;
  readonly hasMore: boolean;
  readonly items: readonly BriefingFindingItem[];
}

export interface UpcomingSlotItem {
  readonly publicId: string;
  readonly projectSlug: string;
  readonly kind: BatchKindName;
  readonly capacityUnit: string;
  readonly status: "active" | "scheduled";
  readonly startsAt: string;
  readonly endsAt: string;
  readonly href: string;
}

export interface ScheduleBriefing {
  readonly activeCount: number;
  readonly scheduledCount: number;
  readonly items: readonly UpcomingSlotItem[];
}

export interface MorningBriefing {
  readonly loadedAt: string;
  readonly capacity: BriefingSource<CapacityBriefing>;
  readonly activeRuns: BriefingSource<ActiveRunsBriefing>;
  readonly defaultBranchFailures: BriefingSource<DefaultBranchFailuresBriefing>;
  readonly alerts: {
    readonly insights: BriefingSource<InsightsBriefing>;
    readonly findings: BriefingSource<FindingsBriefing>;
  };
  readonly schedule: BriefingSource<ScheduleBriefing>;
}

export type BriefingViewState =
  | { readonly kind: "checking" }
  | { readonly kind: "loading" }
  | { readonly kind: "ready"; readonly briefing: MorningBriefing }
  | { readonly kind: "disconnected" };

export interface BriefingHeldRuns {
  readonly runs: readonly RunView[];
  readonly hasMore: boolean;
}

export interface MorningBriefingSources {
  readonly workers: BriefingSource<readonly WorkerView[]>;
  readonly projects: BriefingSource<readonly BriefingProject[]>;
  readonly runs: BriefingSource<readonly RunView[]>;
  readonly heldRuns: BriefingSource<BriefingHeldRuns>;
  readonly insights: BriefingSource<readonly ListedInsightView[]>;
  readonly findings: BriefingSource<BriefingFindingsPayload>;
  readonly slots: BriefingSource<readonly SlotView[]>;
}

export function deriveBriefingViewState(
  overviewKind: "checking" | "connected" | "error",
  briefing: MorningBriefing | undefined,
): BriefingViewState {
  switch (overviewKind) {
    case "checking":
      return { kind: "checking" };
    case "error":
      return { kind: "disconnected" };
    case "connected":
      return briefing === undefined ? { kind: "loading" } : { kind: "ready", briefing };
    default:
      return assertNever(overviewKind);
  }
}

export function parseFindingState(raw: string): BriefingFindingState {
  assertInvariant(typeof raw === "string", "finding state must be a string");
  switch (raw.trim().toLowerCase()) {
    case "held":
      return "held";
    case "open":
      return "open";
    case "quiet":
      return "quiet";
    case "closed completed":
      return "closed completed";
    case "closed not planned":
      return "closed not planned";
    case "muted":
      return "muted";
    default:
      return "unknown";
  }
}

export function findingHref(fingerprint: string): string {
  assertInvariant(typeof fingerprint === "string", "finding fingerprint must be a string");
  const normalized = fingerprint.trim();
  if (SENTINEL_FINGERPRINT_PATTERN.test(normalized)) {
    return itemHref({ kind: "finding", id: normalized });
  }
  return kindHref("finding");
}

export function normalizeBranchRef(refName: string): string {
  assertInvariant(typeof refName === "string", "refName must be a string");
  const trimmed = refName.trim();
  if (trimmed.startsWith(HEADS_PREFIX)) {
    return trimmed.slice(HEADS_PREFIX.length);
  }
  return trimmed;
}

export function matchesDefaultBranch(refName: string, defaultBranch: string): boolean {
  assertInvariant(typeof refName === "string", "refName must be a string");
  assertInvariant(typeof defaultBranch === "string", "defaultBranch must be a string");
  const normalizedBranch = normalizeBranchRef(defaultBranch);
  if (normalizedBranch.length === 0) {
    return false;
  }
  const trimmedRef = refName.trim();
  if (trimmedRef.length === 0) {
    return false;
  }
  if (trimmedRef.startsWith("refs/") && !trimmedRef.startsWith(HEADS_PREFIX)) {
    return false;
  }
  return normalizeBranchRef(trimmedRef) === normalizedBranch;
}

function assertNonNegativeSafeInteger(value: number, name: string): void {
  assertInvariant(Number.isSafeInteger(value), `${name} must be a safe integer`);
  assertInvariant(value >= 0, `${name} cannot be negative`);
}

function assertValidCapacityBriefing(capacity: CapacityBriefing): void {
  assertNonNegativeSafeInteger(capacity.online, "online");
  assertNonNegativeSafeInteger(capacity.gated, "gated");
  assertNonNegativeSafeInteger(capacity.offline, "offline");
  assertNonNegativeSafeInteger(capacity.draining, "draining");
  assertNonNegativeSafeInteger(capacity.paused, "paused");
  assertNonNegativeSafeInteger(capacity.totalWorkers, "totalWorkers");
  assertNonNegativeSafeInteger(capacity.totalSlots, "totalSlots");
  assertNonNegativeSafeInteger(capacity.onlineSlots, "onlineSlots");
  assertNonNegativeSafeInteger(capacity.heldSlots, "heldSlots");
  assertInvariant(
    capacity.totalWorkers ===
      capacity.online + capacity.gated + capacity.offline + capacity.draining,
    "totalWorkers must equal online + gated + offline + draining",
  );
  assertInvariant(capacity.paused <= capacity.totalWorkers, "paused cannot exceed totalWorkers");
  assertInvariant(
    capacity.onlineSlots + capacity.heldSlots <= capacity.totalSlots,
    "onlineSlots and heldSlots cannot exceed totalSlots",
  );
  if (capacity.totalWorkers === 0) {
    assertInvariant(capacity.totalSlots === 0, "totalSlots must be 0 when totalWorkers is 0");
  }
  if (capacity.online === 0) {
    assertInvariant(capacity.onlineSlots === 0, "onlineSlots must be 0 when online is 0");
    assertInvariant(capacity.heldSlots === 0, "heldSlots must be 0 when online is 0");
  }
  if (capacity.heldSlots > 0) {
    assertInvariant(capacity.onlineSlots > 0, "heldSlots requires at least one ready slot");
  }
}

export function capacityStatusBadge(capacity: CapacityBriefing): CapacityStatusBadge {
  assertValidCapacityBriefing(capacity);
  if (capacity.onlineSlots > 0) {
    assertInvariant(capacity.online > 0, "ready slots require at least one online worker");
    return { tone: "ok", label: `${capacity.onlineSlots} ready` };
  }
  if (capacity.online > 0) {
    return { tone: "warning", label: "0 ready" };
  }
  return { tone: "warning", label: "0 online" };
}

export function capacityConstraintSummary(capacity: CapacityBriefing): string | null {
  assertValidCapacityBriefing(capacity);
  const parts: string[] = [];
  if (capacity.heldSlots > 0) {
    parts.push(
      `${capacity.heldSlots} ${capacity.heldSlots === 1 ? "slot" : "slots"} held by batch`,
    );
  }
  if (capacity.paused > 0) {
    parts.push(`${capacity.paused} ${capacity.paused === 1 ? "worker" : "workers"} paused`);
  }
  assertInvariant(parts.length <= 2, "capacity constraint summary has at most two clauses");
  return parts.length > 0 ? parts.join(" · ") : null;
}

export function slotStatusTone(status: SlotStatusName): StatusTone {
  switch (status) {
    case "active":
      return "info";
    case "scheduled":
      return "neutral";
    case "completed":
      return "ok";
    case "missed":
      return "warning";
    case "cancelled":
      return "error";
    default:
      return assertNever(status);
  }
}

function urgency(grade: InboxGradeName | null): number {
  const rank = INBOX_GRADES.findIndex((known) => known.id === grade);
  return rank < 0 ? INBOX_GRADES.length : rank;
}

function parseIsoMs(iso: string | null): number {
  if (iso === null) {
    return 0;
  }
  const parsed = Date.parse(iso);
  return Number.isNaN(parsed) ? 0 : parsed;
}

function sanitizeSlots(raw: number): number {
  if (!Number.isFinite(raw) || raw <= 0) {
    return 0;
  }
  return Math.floor(raw);
}

function deriveCapacity(
  source: BriefingSource<readonly WorkerView[]>,
): BriefingSource<CapacityBriefing> {
  if (source.status === "error") {
    return source;
  }
  assertInvariant(
    source.data.length <= BRIEFING_WORKERS_MAX,
    `workers count ${source.data.length} exceeded BRIEFING_WORKERS_MAX (${BRIEFING_WORKERS_MAX})`,
  );

  let online = 0;
  let gated = 0;
  let offline = 0;
  let draining = 0;
  let paused = 0;
  let totalSlots = 0;
  let onlineSlots = 0;
  let heldSlots = 0;

  for (const worker of source.data) {
    const slots = sanitizeSlots(worker.maxConcurrency);
    switch (worker.status) {
      case "revoked":
      case "unknown":
        continue;
      case "online":
        online += 1;
        if (!worker.paused && worker.acceptingWork) {
          const blocked = effectiveBlockedCiSlots({
            status: worker.status,
            maxConcurrency: slots,
            blockedCiSlots: worker.blockedCiSlots,
          });
          assertInvariant(
            Number.isSafeInteger(blocked),
            "effectiveBlockedCiSlots must return a safe integer",
          );
          assertInvariant(blocked >= 0, "effectiveBlockedCiSlots cannot be negative");
          assertInvariant(blocked <= slots, "effectiveBlockedCiSlots cannot exceed worker slots");
          if (blocked > 0) {
            assertInvariant(
              slots - blocked > 0,
              "effectiveBlockedCiSlots must leave at least one ready slot",
            );
          }
          onlineSlots += slots - blocked;
          heldSlots += blocked;
        }
        break;
      case "gated":
        gated += 1;
        break;
      case "draining":
        draining += 1;
        break;
      case "offline":
        offline += 1;
        break;
      default:
        assertNever(worker.status);
    }
    if (worker.paused) {
      paused += 1;
    }
    totalSlots += slots;
  }

  const totalWorkers = online + gated + offline + draining;
  assertInvariant(totalWorkers <= source.data.length, "totalWorkers cannot exceed input count");

  const capacity: CapacityBriefing = {
    online,
    gated,
    offline,
    draining,
    paused,
    totalWorkers,
    totalSlots,
    onlineSlots,
    heldSlots,
  };
  assertValidCapacityBriefing(capacity);

  return {
    status: "ok",
    data: capacity,
  };
}

function parsePendingCreatedMs(iso: string | null): number {
  if (iso === null) {
    return Number.POSITIVE_INFINITY;
  }
  const parsed = Date.parse(iso);
  return Number.isNaN(parsed) ? Number.POSITIVE_INFINITY : parsed;
}

function comparePendingRuns(left: ActiveRunItem, right: ActiveRunItem): number {
  const priorityDiff = runPriorityRank(right.priority) - runPriorityRank(left.priority);
  if (priorityDiff !== 0) {
    return priorityDiff;
  }
  const leftCreated = parsePendingCreatedMs(left.createdAt);
  const rightCreated = parsePendingCreatedMs(right.createdAt);
  if (leftCreated !== rightCreated) {
    return leftCreated - rightCreated;
  }
  return 0;
}

function activeRunItem(
  run: RunView,
  state: ActiveRunItem["state"],
  projectsById: ReadonlyMap<string, BriefingProject>,
): ActiveRunItem {
  return {
    id: run.id,
    projectSlug: projectsById.get(run.projectId)?.slug ?? `project #${run.projectId}`,
    refName: run.refName,
    shortRef: normalizeBranchRef(run.refName),
    headSha: run.headSha,
    state,
    priority: run.priority,
    priorityReason: run.priorityReason,
    prSenderIsBot: run.prSenderIsBot,
    createdAt: run.createdAt,
    startedAt: run.startedAt,
    href: `/runs/${encodeURIComponent(run.id)}`,
  };
}

function deriveActiveRuns(
  runsSource: BriefingSource<readonly RunView[]>,
  heldRunsSource: BriefingSource<BriefingHeldRuns>,
  projectsById: ReadonlyMap<string, BriefingProject>,
): BriefingSource<ActiveRunsBriefing> {
  if (runsSource.status === "error") {
    return runsSource;
  }
  if (heldRunsSource.status === "error") {
    return heldRunsSource;
  }
  assertInvariant(
    runsSource.data.length <= BRIEFING_RUNS_LIMIT,
    `runs count ${runsSource.data.length} exceeded BRIEFING_RUNS_LIMIT (${BRIEFING_RUNS_LIMIT})`,
  );

  const running: ActiveRunItem[] = [];
  const waiting: ActiveRunItem[] = [];
  const pending: ActiveRunItem[] = [];

  for (const run of runsSource.data) {
    switch (run.state) {
      case "running":
        running.push(activeRunItem(run, run.state, projectsById));
        break;
      case "waiting":
        waiting.push(activeRunItem(run, run.state, projectsById));
        break;
      case "pending":
        pending.push(activeRunItem(run, run.state, projectsById));
        break;
    }
  }

  const listedStates = new Map(runsSource.data.map((run) => [run.id, run.state]));
  const held: ActiveRunItem[] = [];
  for (const run of heldRunsSource.data.runs) {
    assertInvariant(run.state === "held", `run #${run.id} in heldRuns is ${run.state}`);
    if ((listedStates.get(run.id) ?? "held") === "held") {
      held.push(activeRunItem(run, run.state, projectsById));
    }
  }

  pending.sort(comparePendingRuns);

  const items = [...running, ...waiting, ...pending, ...held].slice(0, BRIEFING_ACTIVE_RUNS_MAX);
  assertInvariant(
    items.length <= BRIEFING_ACTIVE_RUNS_MAX,
    "active runs items exceeded BRIEFING_ACTIVE_RUNS_MAX",
  );
  assertInvariant(
    items.length <= running.length + waiting.length + pending.length + held.length,
    "active runs items cannot exceed total active count",
  );

  return {
    status: "ok",
    data: {
      runningCount: running.length,
      waitingCount: waiting.length,
      pendingCount: pending.length,
      held: { count: held.length, hasMore: heldRunsSource.data.hasMore },
      items,
    },
  };
}

function deriveDefaultBranchFailures(
  runsSource: BriefingSource<readonly RunView[]>,
  projectsSource: BriefingSource<readonly BriefingProject[]>,
  projectsById: ReadonlyMap<string, BriefingProject>,
): BriefingSource<DefaultBranchFailuresBriefing> {
  if (runsSource.status === "error") {
    return runsSource;
  }
  if (projectsSource.status === "error") {
    return projectsSource;
  }
  assertInvariant(
    runsSource.data.length <= BRIEFING_RUNS_LIMIT,
    `runs count ${runsSource.data.length} exceeded BRIEFING_RUNS_LIMIT (${BRIEFING_RUNS_LIMIT})`,
  );
  assertInvariant(
    projectsById.size === projectsSource.data.length,
    "projectsById size must match projectsSource length",
  );

  const failures: DefaultBranchFailureItem[] = [];
  for (const run of runsSource.data) {
    if (run.state !== "failed") {
      continue;
    }
    const project = projectsById.get(run.projectId);
    if (project === undefined) {
      continue;
    }
    if (!matchesDefaultBranch(run.refName, project.defaultBranch)) {
      continue;
    }
    failures.push({
      id: run.id,
      projectId: run.projectId,
      projectSlug: project.slug,
      refName: run.refName,
      branch: normalizeBranchRef(run.refName),
      headSha: run.headSha,
      actor: run.actor,
      createdAt: run.createdAt,
      finishedAt: run.finishedAt,
      href: `/runs/${encodeURIComponent(run.id)}`,
    });
  }

  let configSyncErrorCount = 0;
  const configSyncErrors: ConfigSyncErrorItem[] = [];
  for (const project of projectsSource.data) {
    if (!project.enabled || !hasConfigSyncError(project.configSyncError)) {
      continue;
    }
    configSyncErrorCount++;
    if (configSyncErrors.length === BRIEFING_FAILURES_MAX) {
      continue;
    }
    const preview = formatConfigSyncErrorPreview(project.configSyncError);
    assertInvariant(preview !== null, "config sync error must have a preview");
    configSyncErrors.push({
      projectId: project.id,
      projectSlug: project.slug,
      error: preview,
      errorAt: project.configSyncErrorAt ?? null,
      href: `/projects/${encodeURIComponent(project.slug)}`,
    });
  }

  const items = failures.slice(0, BRIEFING_FAILURES_MAX);
  assertInvariant(
    items.length <= BRIEFING_FAILURES_MAX,
    "failure items exceeded BRIEFING_FAILURES_MAX",
  );
  assertInvariant(items.length <= failures.length, "failure items cannot exceed failureCount");
  assertInvariant(
    configSyncErrors.length === Math.min(configSyncErrorCount, BRIEFING_FAILURES_MAX),
    "config sync error preview count mismatch",
  );

  return {
    status: "ok",
    data: {
      totalProjects: projectsSource.data.length,
      failureCount: failures.length,
      items,
      configSyncErrorCount,
      configSyncErrors,
    },
  };
}

function deriveInsights(
  insightsSource: BriefingSource<readonly ListedInsightView[]>,
  projectsById: ReadonlyMap<string, BriefingProject>,
): BriefingSource<InsightsBriefing> {
  if (insightsSource.status === "error") {
    return insightsSource;
  }
  assertInvariant(
    insightsSource.data.length <= BRIEFING_INSIGHTS_LIMIT,
    `insights count ${insightsSource.data.length} exceeded BRIEFING_INSIGHTS_LIMIT ` +
      `(${BRIEFING_INSIGHTS_LIMIT})`,
  );

  const openInsights = insightsSource.data.filter((insight) => insight.state === "open");
  const ranked = rankInsights(openInsights);
  const items = ranked.slice(0, BRIEFING_INSIGHTS_MAX).map((insight) => ({
    id: insight.id,
    projectSlug: projectsById.get(insight.projectId)?.slug ?? `project #${insight.projectId}`,
    title: insight.title,
    signalKind: insight.signalKind,
    href: itemHref({ kind: "insight", id: insight.id }),
  }));

  assertInvariant(
    items.length <= BRIEFING_INSIGHTS_MAX,
    "insight items exceeded BRIEFING_INSIGHTS_MAX",
  );
  assertInvariant(items.length <= ranked.length, "insight items cannot exceed openCount");

  return {
    status: "ok",
    data: {
      openCount: ranked.length,
      hasMore: insightsSource.data.length >= BRIEFING_INSIGHTS_LIMIT,
      items,
    },
  };
}

function deriveFindings(
  findingsSource: BriefingSource<BriefingFindingsPayload>,
): BriefingSource<FindingsBriefing> {
  if (findingsSource.status === "error") {
    return findingsSource;
  }
  assertInvariant(
    findingsSource.data.findings.length <= BRIEFING_FINDINGS_MAX_INPUT,
    `findings count ${findingsSource.data.findings.length} exceeded ` +
      `BRIEFING_FINDINGS_MAX_INPUT (${BRIEFING_FINDINGS_MAX_INPUT})`,
  );

  const waitingFindings = findingsSource.data.findings
    .filter((finding) => {
      const state = parseFindingState(finding.state);
      return state === "open" || state === "held";
    })
    .sort((left, right) => {
      const mostUrgentFirst = urgency(left.grade) - urgency(right.grade);
      if (mostUrgentFirst !== 0) {
        return mostUrgentFirst;
      }
      return parseIsoMs(right.lastSeen) - parseIsoMs(left.lastSeen);
    });

  const openCount = findingsSource.data.pendingCount ?? waitingFindings.length;
  assertInvariant(
    Number.isSafeInteger(openCount) && openCount >= 0,
    "finding pendingCount must be a non-negative safe integer",
  );
  const displayLimit = Math.min(BRIEFING_FINDINGS_MAX, openCount);
  const items = waitingFindings.slice(0, displayLimit).map((finding) => ({
    fingerprint: finding.fingerprint,
    title: finding.title,
    subject: finding.subject,
    grade: finding.grade,
    lastSeen: finding.lastSeen,
    href: findingHref(finding.fingerprint),
  }));

  assertInvariant(
    items.length <= BRIEFING_FINDINGS_MAX,
    "finding items exceeded BRIEFING_FINDINGS_MAX",
  );
  assertInvariant(items.length <= openCount, "finding items cannot exceed openCount");

  return {
    status: "ok",
    data: {
      openCount,
      hasMore: findingsSource.data.hasMore,
      items,
    },
  };
}

function deriveSchedule(
  slotsSource: BriefingSource<readonly SlotView[]>,
  nowMs: number,
): BriefingSource<ScheduleBriefing> {
  assertInvariant(Number.isFinite(nowMs), "deriveSchedule requires finite nowMs");
  if (slotsSource.status === "error") {
    return slotsSource;
  }
  assertInvariant(
    slotsSource.data.length <= BRIEFING_SLOTS_MAX_INPUT,
    `slots count ${slotsSource.data.length} exceeded BRIEFING_SLOTS_MAX_INPUT ` +
      `(${BRIEFING_SLOTS_MAX_INPUT})`,
  );

  const active: UpcomingSlotItem[] = [];
  const scheduled: UpcomingSlotItem[] = [];

  for (const slot of slotsSource.data) {
    if (slot.status !== "active" && slot.status !== "scheduled") {
      continue;
    }
    const endsAtMs = parseIsoMs(slot.endsAt);
    if (slot.status === "scheduled" && endsAtMs <= nowMs) {
      continue;
    }
    const item: UpcomingSlotItem = {
      publicId: slot.publicId,
      projectSlug: slot.projectSlug,
      kind: slot.kind,
      capacityUnit: slot.capacityUnit,
      status: slot.status,
      startsAt: slot.startsAt,
      endsAt: slot.endsAt,
      href: `/schedule?slot=${encodeURIComponent(slot.publicId)}`,
    };
    if (slot.status === "active") {
      active.push(item);
    } else {
      scheduled.push(item);
    }
  }

  active.sort((left, right) => parseIsoMs(left.startsAt) - parseIsoMs(right.startsAt));
  scheduled.sort((left, right) => parseIsoMs(left.startsAt) - parseIsoMs(right.startsAt));

  const items = [...active, ...scheduled].slice(0, BRIEFING_SLOTS_MAX);
  assertInvariant(items.length <= BRIEFING_SLOTS_MAX, "slot items exceeded BRIEFING_SLOTS_MAX");
  assertInvariant(
    items.length <= active.length + scheduled.length,
    "slot items cannot exceed activeCount + scheduledCount",
  );

  return {
    status: "ok",
    data: {
      activeCount: active.length,
      scheduledCount: scheduled.length,
      items,
    },
  };
}

export function deriveMorningBriefing(
  sources: MorningBriefingSources,
  nowIso: string,
): MorningBriefing {
  const nowMs = Date.parse(nowIso);
  assertInvariant(
    Number.isFinite(nowMs),
    `deriveMorningBriefing requires valid ISO now: ${nowIso}`,
  );

  const projectsById = new Map<string, BriefingProject>();
  if (sources.projects.status === "ok") {
    assertInvariant(
      sources.projects.data.length <= BRIEFING_PROJECTS_MAX,
      `projects count ${sources.projects.data.length} exceeded BRIEFING_PROJECTS_MAX ` +
        `(${BRIEFING_PROJECTS_MAX})`,
    );
    for (const project of sources.projects.data) {
      assertInvariant(
        !projectsById.has(project.id),
        `duplicate project id in morning briefing sources: #${project.id}`,
      );
      projectsById.set(project.id, project);
    }
  }

  return {
    loadedAt: nowIso,
    capacity: deriveCapacity(sources.workers),
    activeRuns: deriveActiveRuns(sources.runs, sources.heldRuns, projectsById),
    defaultBranchFailures: deriveDefaultBranchFailures(
      sources.runs,
      sources.projects,
      projectsById,
    ),
    alerts: {
      insights: deriveInsights(sources.insights, projectsById),
      findings: deriveFindings(sources.findings),
    },
    schedule: deriveSchedule(sources.slots, nowMs),
  };
}

export function makeBriefingErrorState(problem: string, nowIso: string): MorningBriefing {
  assertInvariant(problem.trim().length > 0, "briefing error problem must be non-empty");
  assertInvariant(
    Number.isFinite(Date.parse(nowIso)),
    `makeBriefingErrorState requires valid ISO now: ${nowIso}`,
  );
  const err: BriefingSource<never> = { status: "error", problem };
  return {
    loadedAt: nowIso,
    capacity: err,
    activeRuns: err,
    defaultBranchFailures: err,
    alerts: {
      insights: err,
      findings: err,
    },
    schedule: err,
  };
}
