import type { StatusTone } from "$lib/components/ui";
import {
  filterAndRankInsights,
  stitchStage,
  type InsightSignalKindName,
  type StitchInsightView,
  type StitchStage,
} from "$lib/insights";
import type { WorkerView } from "$lib/machines";
import type { RunView } from "$lib/runs";
import type { BatchKindName, SlotStatusName, SlotView } from "$lib/schedule";

export const BRIEFING_RUNS_LIMIT = 50;
export const BRIEFING_INSIGHTS_LIMIT = 20;
export const BRIEFING_ACTIVE_RUNS_MAX = 5;
export const BRIEFING_FAILURES_MAX = 5;
export const BRIEFING_INSIGHTS_MAX = 3;
export const BRIEFING_FINDINGS_MAX = 3;
export const BRIEFING_SLOTS_MAX = 5;

export type BriefingSource<T> =
  | { readonly status: "ok"; readonly data: T }
  | { readonly status: "error"; readonly problem: string };

export interface BriefingProject {
  readonly id: string;
  readonly slug: string;
  readonly defaultBranch: string;
  readonly enabled: boolean;
}

export interface BriefingFinding {
  readonly fingerprint: string;
  readonly title: string;
  readonly subject: string;
  readonly severity: string;
  readonly state: string;
  readonly lastSeen: string | null;
}

export interface BriefingFindingsPayload {
  readonly findings: readonly BriefingFinding[];
  readonly hasMore: boolean;
}

export interface CapacityBriefing {
  readonly online: number;
  readonly offline: number;
  readonly draining: number;
  readonly totalWorkers: number;
  readonly totalSlots: number;
  readonly onlineSlots: number;
}

export interface ActiveRunItem {
  readonly id: string;
  readonly projectSlug: string;
  readonly refName: string;
  readonly shortRef: string;
  readonly headSha: string;
  readonly state: "running" | "pending";
  readonly trigger: string;
  readonly createdAt: string | null;
  readonly startedAt: string | null;
  readonly href: string;
}

export interface ActiveRunsBriefing {
  readonly runningCount: number;
  readonly pendingCount: number;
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

export interface DefaultBranchFailuresBriefing {
  readonly totalProjects: number;
  readonly failureCount: number;
  readonly items: readonly DefaultBranchFailureItem[];
}

export interface BriefingInsightItem {
  readonly id: string;
  readonly projectSlug: string;
  readonly title: string;
  readonly signalKind: InsightSignalKindName;
  readonly stage: StitchStage;
  readonly href: string;
}

export interface InsightsBriefing {
  readonly openCount: number;
  readonly items: readonly BriefingInsightItem[];
}

export interface BriefingFindingItem {
  readonly fingerprint: string;
  readonly title: string;
  readonly subject: string;
  readonly severity: string;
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

export interface MorningBriefingSources {
  readonly workers: BriefingSource<readonly WorkerView[]>;
  readonly projects: BriefingSource<readonly BriefingProject[]>;
  readonly runs: BriefingSource<readonly RunView[]>;
  readonly insights: BriefingSource<readonly StitchInsightView[]>;
  readonly findings: BriefingSource<BriefingFindingsPayload>;
  readonly slots: BriefingSource<readonly SlotView[]>;
}

const HEADS_PREFIX = "refs/heads/";

export function normalizeBranchRef(refName: string): string {
  const trimmed = refName.trim();
  if (trimmed.startsWith(HEADS_PREFIX)) {
    return trimmed.slice(HEADS_PREFIX.length);
  }
  return trimmed;
}

export function matchesDefaultBranch(refName: string, defaultBranch: string): boolean {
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

export function findingSeverityTone(severity: string): StatusTone {
  switch (severity) {
    case "critical":
      return "error";
    case "warning":
      return "warning";
    case "info":
      return "info";
    default:
      return "neutral";
  }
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
      return "neutral";
  }
}

function severityRank(severity: string): number {
  switch (severity) {
    case "critical":
      return 3;
    case "warning":
      return 2;
    case "info":
      return 1;
    default:
      return 0;
  }
}

function parseIsoMs(iso: string | null): number {
  if (iso === null) {
    return 0;
  }
  const parsed = Date.parse(iso);
  return Number.isNaN(parsed) ? 0 : parsed;
}

function deriveCapacity(
  source: BriefingSource<readonly WorkerView[]>,
): BriefingSource<CapacityBriefing> {
  if (source.status === "error") {
    return source;
  }
  let online = 0;
  let offline = 0;
  let draining = 0;
  let totalSlots = 0;
  let onlineSlots = 0;

  for (const worker of source.data) {
    if (worker.status === "revoked") {
      continue;
    }
    const slots = Math.max(0, worker.maxConcurrency);
    totalSlots += slots;
    if (worker.status === "online") {
      online += 1;
      if (!worker.paused && worker.acceptingWork) {
        onlineSlots += slots;
      }
    } else if (worker.status === "offline") {
      offline += 1;
    } else if (worker.status === "draining") {
      draining += 1;
    }
  }

  return {
    status: "ok",
    data: {
      online,
      offline,
      draining,
      totalWorkers: online + offline + draining,
      totalSlots,
      onlineSlots,
    },
  };
}

function deriveActiveRuns(
  runsSource: BriefingSource<readonly RunView[]>,
  projectsById: ReadonlyMap<string, BriefingProject>,
): BriefingSource<ActiveRunsBriefing> {
  if (runsSource.status === "error") {
    return runsSource;
  }
  const running: ActiveRunItem[] = [];
  const pending: ActiveRunItem[] = [];

  for (const run of runsSource.data) {
    if (run.state !== "running" && run.state !== "pending") {
      continue;
    }
    const item: ActiveRunItem = {
      id: run.id,
      projectSlug: projectsById.get(run.projectId)?.slug ?? `project #${run.projectId}`,
      refName: run.refName,
      shortRef: normalizeBranchRef(run.refName),
      headSha: run.headSha,
      state: run.state,
      trigger: run.trigger,
      createdAt: run.createdAt,
      startedAt: run.startedAt,
      href: `/runs/${encodeURIComponent(run.id)}`,
    };
    if (run.state === "running") {
      running.push(item);
    } else {
      pending.push(item);
    }
  }

  return {
    status: "ok",
    data: {
      runningCount: running.length,
      pendingCount: pending.length,
      items: [...running, ...pending].slice(0, BRIEFING_ACTIVE_RUNS_MAX),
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

  return {
    status: "ok",
    data: {
      totalProjects: projectsSource.data.length,
      failureCount: failures.length,
      items: failures.slice(0, BRIEFING_FAILURES_MAX),
    },
  };
}

function deriveInsights(
  insightsSource: BriefingSource<readonly StitchInsightView[]>,
  projectsById: ReadonlyMap<string, BriefingProject>,
): BriefingSource<InsightsBriefing> {
  if (insightsSource.status === "error") {
    return insightsSource;
  }
  const openInsights = insightsSource.data.filter((insight) => insight.state === "open");
  const ranked = filterAndRankInsights(openInsights, "all");
  return {
    status: "ok",
    data: {
      openCount: ranked.length,
      items: ranked.slice(0, BRIEFING_INSIGHTS_MAX).map((insight) => ({
        id: insight.id,
        projectSlug: projectsById.get(insight.projectId)?.slug ?? `project #${insight.projectId}`,
        title: insight.title,
        signalKind: insight.signalKind,
        stage: stitchStage(insight),
        href: "/insights",
      })),
    },
  };
}

function deriveFindings(
  findingsSource: BriefingSource<BriefingFindingsPayload>,
): BriefingSource<FindingsBriefing> {
  if (findingsSource.status === "error") {
    return findingsSource;
  }
  const openFindings = findingsSource.data.findings
    .filter((finding) => finding.state === "open")
    .sort((left, right) => {
      const severityDiff = severityRank(right.severity) - severityRank(left.severity);
      if (severityDiff !== 0) {
        return severityDiff;
      }
      return parseIsoMs(right.lastSeen) - parseIsoMs(left.lastSeen);
    });

  return {
    status: "ok",
    data: {
      openCount: openFindings.length,
      hasMore: findingsSource.data.hasMore,
      items: openFindings.slice(0, BRIEFING_FINDINGS_MAX).map((finding) => ({
        fingerprint: finding.fingerprint,
        title: finding.title,
        subject: finding.subject,
        severity: finding.severity,
        lastSeen: finding.lastSeen,
        href: "/sentinel",
      })),
    },
  };
}

function deriveSchedule(
  slotsSource: BriefingSource<readonly SlotView[]>,
  nowMs: number,
): BriefingSource<ScheduleBriefing> {
  if (slotsSource.status === "error") {
    return slotsSource;
  }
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

  return {
    status: "ok",
    data: {
      activeCount: active.length,
      scheduledCount: scheduled.length,
      items: [...active, ...scheduled].slice(0, BRIEFING_SLOTS_MAX),
    },
  };
}

export function deriveMorningBriefing(
  sources: MorningBriefingSources,
  nowIso: string,
): MorningBriefing {
  const projectsById = new Map<string, BriefingProject>();
  if (sources.projects.status === "ok") {
    for (const project of sources.projects.data) {
      projectsById.set(project.id, project);
    }
  }

  const parsedNow = Date.parse(nowIso);
  const nowMs = Number.isNaN(parsedNow) ? Date.now() : parsedNow;

  return {
    loadedAt: nowIso,
    capacity: deriveCapacity(sources.workers),
    activeRuns: deriveActiveRuns(sources.runs, projectsById),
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
