import { INBOX_STATES, type InboxStateName } from "$lib/inbox";
import {
  BRIEFING_FINDINGS_MAX_INPUT,
  BRIEFING_INSIGHTS_LIMIT,
  BRIEFING_PROJECTS_MAX,
  BRIEFING_RUNS_LIMIT,
  BRIEFING_WORKERS_MAX,
  deriveMorningBriefing,
  type BriefingFinding,
  type BriefingFindingsPayload,
  type BriefingHeldRuns,
  type BriefingProject,
  type BriefingSource,
  type MorningBriefing,
} from "$lib/morning-briefing";
import type { ListedInsightView } from "$lib/insights";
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
import { getInboxSummary, listInbox } from "$lib/server/inbox";
import { listUpcomingSlots, scheduleProblem } from "$lib/server/schedule";
import { sentinelProblem } from "$lib/server/sentinel";
import type { PageServerLoad } from "./$types";

export interface MorningBriefingLoaderDeps {
  readonly now: () => Date;
  readonly listWorkers: () => Promise<WorkerView[]>;
  readonly listProjects: () => Promise<BriefingProject[]>;
  readonly listRecentRuns: () => Promise<RunView[]>;
  readonly listHeldRuns: () => Promise<BriefingHeldRuns>;
  readonly listInsights: () => Promise<ListedInsightView[]>;
  readonly listSlots: (now: Date) => Promise<SlotView[]>;
  readonly listOpenFindings: () => Promise<BriefingFindingsPayload>;
}

const NEEDS_YOU_STATES: ReadonlySet<InboxStateName> = new Set(
  INBOX_STATES.filter((state) => state.tray === "needs-you").map((state) => state.id),
);

function defaultBriefingDeps(token: string): MorningBriefingLoaderDeps {
  return {
    now: () => new Date(),
    listWorkers: async () => {
      const workers = await listWorkers(token);
      if (workers.length > BRIEFING_WORKERS_MAX) {
        throw new InvalidResponseError(
          `ListWorkers returned ${workers.length} workers for limit ${BRIEFING_WORKERS_MAX}`,
        );
      }
      return workers.map(workerView);
    },
    listProjects: async () => {
      const projects = await listProjects(token);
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
      const metadata = authMetadata(token);
      const { runs } = await collectRunsPages(BRIEFING_RUNS_LIMIT, (request, timeoutMs) =>
        unary(client, client.listRuns, request, { timeoutMs, metadata }),
      );
      return runs.map(runView);
    },
    listHeldRuns: async () => {
      const { runs, hasMore } = await listHeldRuns(token, null);
      return { runs: runs.map(runView), hasMore };
    },
    listInsights: async () => {
      const insights = await listInsights(token, BRIEFING_INSIGHTS_LIMIT);
      if (insights.length > BRIEFING_INSIGHTS_LIMIT) {
        throw new InvalidResponseError(
          `ListInsights returned ${insights.length} insights for limit ${BRIEFING_INSIGHTS_LIMIT}`,
        );
      }
      return insights;
    },
    listSlots: (now) => listUpcomingSlots(now),
    listOpenFindings: async () => {
      const [summary, inbox] = await Promise.all([
        getInboxSummary(token),
        listInbox(
          token,
          {
            tray: "needs-you",
            search: "",
            project: null,
            kind: "finding",
            grade: null,
            state: null,
            group: null,
            skip: 0,
          },
          "goal",
        ),
      ]);
      if (summary.missing.includes("finding") || inbox.missing.includes("finding")) {
        throw new Error("Sentinel findings didn't load.");
      }
      const seen = new Set<string>();
      const findings: BriefingFinding[] = [];
      const rows = [...inbox.actNow, ...inbox.groups.flatMap((group) => group.rows)];
      for (const row of rows) {
        for (const member of row.members) {
          if (
            member.kind !== "finding" ||
            !NEEDS_YOU_STATES.has(member.state) ||
            seen.has(member.id)
          ) {
            continue;
          }
          seen.add(member.id);
          findings.push({
            fingerprint: member.id,
            title: member.title,
            subject: member.subject ?? member.projectSlug ?? "sentinel",
            grade: member.grade,
            state: member.state === "held" ? "held" : "open",
            lastSeen: member.changedAt ?? member.startedAt,
          });
          if (findings.length >= BRIEFING_FINDINGS_MAX_INPUT) {
            break;
          }
        }
        if (findings.length >= BRIEFING_FINDINGS_MAX_INPUT) {
          break;
        }
      }
      const pendingCount = summary.pendingByKind.findings;
      return {
        findings,
        pendingCount,
        hasMore: summary.isCut,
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
  const { token } = requireAuthenticatedSession(locals);
  depends("ci:backend-status");
  depends("garimpo:briefing");
  return {
    backend: checkBackendStatus(),
    briefing: _loadMorningBriefing(defaultBriefingDeps(token)),
  };
};
