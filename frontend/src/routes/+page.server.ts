import {
  BRIEFING_FINDINGS_MAX_INPUT,
  BRIEFING_INSIGHTS_LIMIT,
  BRIEFING_PROJECTS_MAX,
  BRIEFING_RUNS_LIMIT,
  BRIEFING_WORKERS_MAX,
  deriveMorningBriefing,
  parseFindingSeverity,
  parseFindingState,
  type BriefingFindingsPayload,
  type BriefingHeldRuns,
  type BriefingProject,
  type BriefingSource,
  type MorningBriefing,
} from "$lib/morning-briefing";
import type { InsightCardView } from "$lib/insights";
import type { WorkerView } from "$lib/machines";
import type { RunView } from "$lib/runs";
import type { SlotView } from "$lib/schedule";
import { requireAuthenticatedSession } from "$lib/server/auth";
import {
  collectRunsPages,
  grpcProblem,
  iso,
  listHeldRuns,
  listInsights,
  listProjects,
  listWorkers,
  runView,
  workerView,
} from "$lib/server/ci";
import {
  InvalidResponseError,
  authMetadata,
  checkBackendStatus,
  control,
  invariant,
  unary,
} from "$lib/server/grpc";
import { listUpcomingSlots, scheduleProblem } from "$lib/server/schedule";
import { listFindings, sentinelProblem } from "$lib/server/sentinel";
import type { PageServerLoad } from "./$types";

export interface MorningBriefingLoaderDeps {
  readonly now: () => Date;
  readonly listWorkers: () => Promise<WorkerView[]>;
  readonly listProjects: () => Promise<BriefingProject[]>;
  readonly listRecentRuns: () => Promise<RunView[]>;
  readonly listHeldRuns: () => Promise<BriefingHeldRuns>;
  readonly listInsights: () => Promise<InsightCardView[]>;
  readonly listSlots: (now: Date) => Promise<SlotView[]>;
  readonly listOpenFindings: () => Promise<BriefingFindingsPayload>;
}

function defaultBriefingDeps(sessionToken: string): MorningBriefingLoaderDeps {
  return {
    now: () => new Date(),
    listWorkers: async () => {
      const workers = await listWorkers(sessionToken);
      if (workers.length > BRIEFING_WORKERS_MAX) {
        throw new InvalidResponseError(
          `ListWorkers returned ${workers.length} workers for limit ${BRIEFING_WORKERS_MAX}`,
        );
      }
      return workers.map(workerView);
    },
    listProjects: async () => {
      const projects = await listProjects(sessionToken);
      if (projects.length > BRIEFING_PROJECTS_MAX) {
        throw new InvalidResponseError(
          `ListProjects returned ${projects.length} projects for limit ${BRIEFING_PROJECTS_MAX}`,
        );
      }
      const seen = new Set<string>();
      return projects.map((project) => {
        const id = project.id.toString();
        if (seen.has(id)) {
          throw new InvalidResponseError(`ListProjects repeated project #${id}`);
        }
        seen.add(id);
        return {
          id,
          slug: project.slug,
          defaultBranch: project.defaultBranch,
          enabled: project.enabled,
          configSyncError: project.configSyncError ?? null,
          configSyncErrorAt: iso(project.configSyncErrorAt),
        };
      });
    },
    listRecentRuns: async () => {
      const client = control();
      const metadata = authMetadata(sessionToken);
      const { runs } = await collectRunsPages(BRIEFING_RUNS_LIMIT, (request, timeoutMs) =>
        unary(client, client.listRuns, request, { timeoutMs, metadata }),
      );
      return runs.map(runView);
    },
    listHeldRuns: async () => {
      const { runs, hasMore } = await listHeldRuns(sessionToken, null);
      return { runs: runs.map(runView), hasMore };
    },
    listInsights: async () => {
      const insights = await listInsights(sessionToken, {
        includeDismissed: false,
        limit: BRIEFING_INSIGHTS_LIMIT,
      });
      if (insights.length > BRIEFING_INSIGHTS_LIMIT) {
        throw new InvalidResponseError(
          `ListInsights returned ${insights.length} insights for limit ${BRIEFING_INSIGHTS_LIMIT}`,
        );
      }
      return insights;
    },
    listSlots: (now) => listUpcomingSlots(now),
    listOpenFindings: async () => {
      const result = await listFindings(new URLSearchParams({ state: "open" }));
      if (result.findings.length > BRIEFING_FINDINGS_MAX_INPUT) {
        throw new InvalidResponseError(
          `ListFindings returned ${result.findings.length} findings for limit ` +
            `${BRIEFING_FINDINGS_MAX_INPUT}`,
        );
      }
      return {
        findings: result.findings.map((finding) => ({
          fingerprint: finding.fingerprint,
          title: finding.title,
          subject: finding.subject,
          severity: parseFindingSeverity(finding.severity),
          state: parseFindingState(finding.state),
          lastSeen: finding.lastSeen,
        })),
        hasMore: Boolean(result.next),
      };
    },
  };
}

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
  deps: MorningBriefingLoaderDeps,
): Promise<MorningBriefing> {
  const now = deps.now();
  invariant(Number.isFinite(now.getTime()), "Morning briefing loader clock returned invalid Date");

  const [workers, projects, runs, heldRuns, insights, slots, findings] = await Promise.allSettled([
    deps.listWorkers(),
    deps.listProjects(),
    deps.listRecentRuns(),
    deps.listHeldRuns(),
    deps.listInsights(),
    deps.listSlots(now),
    deps.listOpenFindings(),
  ]);

  return deriveMorningBriefing(
    {
      workers: settleSource(workers, "workers", grpcProblem),
      projects: settleSource(projects, "projects", grpcProblem),
      runs: settleSource(runs, "runs", grpcProblem),
      heldRuns: settleSource(heldRuns, "held runs", grpcProblem),
      insights: settleSource(insights, "insights", grpcProblem),
      slots: settleSource(slots, "schedule", (caught) => scheduleProblem(caught).message),
      findings: settleSource(findings, "sentinel", (caught) => sentinelProblem(caught).message),
    },
    now.toISOString(),
  );
}

export const load: PageServerLoad = ({ depends, locals }) => {
  const session = requireAuthenticatedSession(locals);
  depends("ci:backend-status");
  depends("garimpo:briefing");
  return {
    backend: checkBackendStatus(),
    briefing: _loadMorningBriefing(defaultBriefingDeps(session.token)),
  };
};
