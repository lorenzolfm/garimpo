import {
  BRIEFING_INSIGHTS_LIMIT,
  BRIEFING_RUNS_LIMIT,
  deriveMorningBriefing,
  type BriefingFindingsPayload,
  type BriefingProject,
  type BriefingSource,
  type MorningBriefing,
} from "$lib/morning-briefing";
import type { StitchInsightView } from "$lib/insights";
import type { WorkerView } from "$lib/machines";
import type { RunView } from "$lib/runs";
import { localDateKey, startOfWeekDateKey, type SlotView } from "$lib/schedule";
import {
  collectRunsPages,
  grpcProblem,
  listInsights,
  listProjects,
  listWorkers,
  runView,
  workerView,
} from "$lib/server/ci";
import { checkBackendStatus, control, unary } from "$lib/server/grpc";
import { listSlotsForWeekAndHorizon, scheduleProblem } from "$lib/server/schedule";
import { listFindings, sentinelProblem } from "$lib/server/sentinel";
import type { PageServerLoad } from "./$types";

export interface MorningBriefingLoaderDeps {
  readonly now: () => Date;
  readonly listWorkers: () => Promise<WorkerView[]>;
  readonly listProjects: () => Promise<BriefingProject[]>;
  readonly listRecentRuns: () => Promise<RunView[]>;
  readonly listInsights: () => Promise<StitchInsightView[]>;
  readonly listSlots: (weekStart: string, now: Date) => Promise<SlotView[]>;
  readonly listOpenFindings: () => Promise<BriefingFindingsPayload>;
}

const DEFAULT_BRIEFING_DEPS: MorningBriefingLoaderDeps = {
  now: () => new Date(),
  listWorkers: async () => (await listWorkers()).map(workerView),
  listProjects: async () =>
    (await listProjects()).map((project) => ({
      id: project.id.toString(),
      slug: project.slug,
      defaultBranch: project.defaultBranch,
      enabled: project.enabled,
    })),
  listRecentRuns: async () => {
    const client = control();
    const { runs } = await collectRunsPages(BRIEFING_RUNS_LIMIT, (request, timeoutMs) =>
      unary(client, client.listRuns, request, { timeoutMs }),
    );
    return runs.map(runView);
  },
  listInsights: () =>
    listInsights({
      includeDismissed: false,
      limit: BRIEFING_INSIGHTS_LIMIT,
    }),
  listSlots: (weekStart, now) => listSlotsForWeekAndHorizon(weekStart, now),
  listOpenFindings: async () => {
    const result = await listFindings(new URLSearchParams({ state: "open" }));
    return {
      findings: result.findings.map((finding) => ({
        fingerprint: finding.fingerprint,
        title: finding.title,
        subject: finding.subject,
        severity: finding.severity,
        state: finding.state,
        lastSeen: finding.lastSeen,
      })),
      hasMore: Boolean(result.next),
    };
  },
};

function settleSource<T>(
  result: PromiseSettledResult<T>,
  label: string,
  formatError: (caught: unknown) => string,
): BriefingSource<T> {
  if (result.status === "fulfilled") {
    return { status: "ok", data: result.value };
  }
  console.error(`Morning briefing ${label} failed:`, result.reason);
  return { status: "error", problem: formatError(result.reason) };
}

export async function _loadMorningBriefing(
  deps: MorningBriefingLoaderDeps = DEFAULT_BRIEFING_DEPS,
): Promise<MorningBriefing> {
  const now = deps.now();
  const weekStart = startOfWeekDateKey(localDateKey(now, "UTC"));

  const [workers, projects, runs, insights, slots, findings] = await Promise.allSettled([
    deps.listWorkers(),
    deps.listProjects(),
    deps.listRecentRuns(),
    deps.listInsights(),
    deps.listSlots(weekStart, now),
    deps.listOpenFindings(),
  ]);

  return deriveMorningBriefing(
    {
      workers: settleSource(workers, "workers", grpcProblem),
      projects: settleSource(projects, "projects", grpcProblem),
      runs: settleSource(runs, "runs", grpcProblem),
      insights: settleSource(insights, "insights", grpcProblem),
      slots: settleSource(slots, "schedule", (caught) => scheduleProblem(caught).message),
      findings: settleSource(findings, "sentinel", (caught) => sentinelProblem(caught).message),
    },
    now.toISOString(),
  );
}

export const load: PageServerLoad = ({ depends }) => {
  depends("ci:backend-status");
  depends("garimpo:briefing");
  return {
    backend: checkBackendStatus(),
    briefing: _loadMorningBriefing(),
  };
};
