import {
  countBySignalTab,
  countByStage,
  filterAndRankInsights,
  matchesStageFilter,
  parseSignalFilter,
  parseStageFilter,
  insightStage,
  type InsightsProjectOption,
  type SignalFilterId,
  type StageFilterId,
  type InsightCardView,
  type SweepInsightsResult,
} from "$lib/insights";
import { requireAuthenticatedSession } from "$lib/server/auth";
import {
  dismissInsight,
  grpcCode,
  grpcProblem,
  handoffInsight,
  listInsights,
  listProjects,
  parseId,
  sweepInsights,
} from "$lib/server/ci";
import { status as GrpcStatus } from "@grpc/grpc-js";
import { fail, redirect } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export type InsightsPageData = {
  projects: InsightsProjectOption[];
  selectedProjectSlug: string | null;
  selectedSignal: SignalFilterId;
  selectedStage: StageFilterId;
  showDismissed: boolean;
  focusId: string | null;
  tabCounts: Record<SignalFilterId, number>;
  stageCounts: Record<StageFilterId, number>;
  insights: InsightCardView[];
  problem: string | null;
};

const EMPTY_TAB_COUNTS: Readonly<Record<SignalFilterId, number>> = Object.freeze({
  all: 0,
  fuzz: 0,
  mutation: 0,
  metrics: 0,
  logs: 0,
  traces: 0,
});

const EMPTY_STAGE_COUNTS: Readonly<Record<StageFilterId, number>> = Object.freeze({
  all: 0,
  open: 0,
  issue_filed: 0,
  tracking: 0,
  improved: 0,
  no_change: 0,
  worse: 0,
});

export type InsightsActionResult =
  | { action: "sweep"; summary: SweepInsightsResult }
  | { action: "handoff"; insightId: string; githubIssueNumber: number; issueUrl: string }
  | { action: "dismiss"; insightId: string }
  | { action: "sweep" | "handoff" | "dismiss"; problem: string };

function fieldText(form: FormData, name: string): string {
  const value = form.get(name);
  return typeof value === "string" ? value.trim() : "";
}

function grpcHttpStatus(caught: unknown): number {
  const code = grpcCode(caught);
  if (code === GrpcStatus.INVALID_ARGUMENT) return 400;
  if (code === GrpcStatus.NOT_FOUND) return 404;
  if (code === GrpcStatus.FAILED_PRECONDITION) return 409;
  return 502;
}

export const load: PageServerLoad = async ({ locals, url, depends }): Promise<InsightsPageData> => {
  const session = requireAuthenticatedSession(locals);
  depends("garimpo:insights");
  const onlyFocus = url.searchParams.size === 1 && parseId(url.searchParams.get("focus"));
  if (onlyFocus) {
    redirect(308, `/inbox/insight/${onlyFocus}`);
  }
  const selectedSignal = parseSignalFilter(url.searchParams.get("signal"));
  const selectedStage = parseStageFilter(url.searchParams.get("stage"));
  const requestedSlug = url.searchParams.get("project")?.trim() || null;
  const showDismissed = url.searchParams.get("dismissed") === "1";
  const parsedFocusId = parseId(url.searchParams.get("focus"));
  const focusId = parsedFocusId !== null ? parsedFocusId.toString() : null;

  let rawProjects;
  try {
    rawProjects = await listProjects(session.token);
  } catch (caught) {
    console.error("ListProjects failed on /insights:", caught);
    return {
      projects: [],
      selectedProjectSlug: null,
      selectedSignal,
      selectedStage,
      showDismissed,
      focusId,
      tabCounts: { ...EMPTY_TAB_COUNTS },
      stageCounts: { ...EMPTY_STAGE_COUNTS },
      insights: [],
      problem: grpcProblem(caught),
    };
  }

  const projects: InsightsProjectOption[] = rawProjects.map((project) => ({
    id: project.id.toString(),
    slug: project.slug,
    repository: `${project.githubOwner}/${project.githubRepo}`,
  }));

  const selectedProject =
    requestedSlug !== null
      ? rawProjects.find((project) => project.slug === requestedSlug)
      : undefined;

  if (requestedSlug !== null && selectedProject === undefined) {
    return {
      projects,
      selectedProjectSlug: null,
      selectedSignal,
      selectedStage,
      showDismissed,
      focusId,
      tabCounts: { ...EMPTY_TAB_COUNTS },
      stageCounts: { ...EMPTY_STAGE_COUNTS },
      insights: [],
      problem: `Project "${requestedSlug}" was not found.`,
    };
  }

  try {
    const allInsights = await listInsights(session.token, {
      projectId: selectedProject?.id,
      includeDismissed: showDismissed,
      focusId: parsedFocusId ?? undefined,
    });
    const tabCounts = countBySignalTab(allInsights);
    const signalInsights = filterAndRankInsights(allInsights, selectedSignal);
    const stageCounts = countByStage(signalInsights);
    const insights =
      selectedStage === "all"
        ? signalInsights
        : signalInsights.filter((insight) =>
            matchesStageFilter(insightStage(insight), selectedStage),
          );
    return {
      projects,
      selectedProjectSlug: selectedProject?.slug ?? null,
      selectedSignal,
      selectedStage,
      showDismissed,
      focusId,
      tabCounts,
      stageCounts,
      insights,
      problem: null,
    };
  } catch (caught) {
    console.error("ListInsights failed on /insights:", caught);
    return {
      projects,
      selectedProjectSlug: selectedProject?.slug ?? null,
      selectedSignal,
      selectedStage,
      showDismissed,
      focusId,
      tabCounts: { ...EMPTY_TAB_COUNTS },
      stageCounts: { ...EMPTY_STAGE_COUNTS },
      insights: [],
      problem: grpcProblem(caught),
    };
  }
};

export const actions: Actions = {
  sweep: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const rawProjectId = fieldText(form, "projectId");
    const projectId = rawProjectId.length > 0 ? parseId(rawProjectId) : undefined;
    if (rawProjectId.length > 0 && projectId === null) {
      return fail(400, { action: "sweep" as const, problem: "Invalid project id." });
    }
    try {
      const summary = await sweepInsights(session.token, { projectId: projectId ?? undefined });
      return { action: "sweep" as const, summary };
    } catch (caught) {
      console.error("SweepInsights failed:", caught);
      return fail(grpcHttpStatus(caught), {
        action: "sweep" as const,
        problem: grpcProblem(caught),
      });
    }
  },

  handoff: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const rawInsightId = fieldText(form, "insightId");
    const insightId = parseId(rawInsightId);
    if (insightId === null) {
      return fail(400, { action: "handoff" as const, problem: "Invalid insight id." });
    }
    const rawOptionIndex = fieldText(form, "optionIndex");
    let optionIndex: number | undefined;
    if (rawOptionIndex.length > 0) {
      if (!/^[0-9]+$/.test(rawOptionIndex)) {
        return fail(400, { action: "handoff" as const, problem: "Invalid option index." });
      }
      const parsed = Number.parseInt(rawOptionIndex, 10);
      if (!Number.isSafeInteger(parsed) || parsed < 0 || parsed > 0xffff_ffff) {
        return fail(400, { action: "handoff" as const, problem: "Invalid option index." });
      }
      optionIndex = parsed;
    }
    try {
      const result = await handoffInsight(session.token, { insightId, optionIndex });
      return {
        action: "handoff" as const,
        insightId: rawInsightId,
        githubIssueNumber: result.githubIssueNumber,
        issueUrl: result.issueUrl,
      };
    } catch (caught) {
      console.error("HandoffInsight failed:", caught);
      return fail(grpcHttpStatus(caught), {
        action: "handoff" as const,
        problem: grpcProblem(caught),
      });
    }
  },

  dismiss: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const rawInsightId = fieldText(form, "insightId");
    const insightId = parseId(rawInsightId);
    if (insightId === null) {
      return fail(400, { action: "dismiss" as const, problem: "Invalid insight id." });
    }
    try {
      await dismissInsight(session.token, insightId);
      return { action: "dismiss" as const, insightId: rawInsightId };
    } catch (caught) {
      console.error("DismissInsight failed:", caught);
      return fail(grpcHttpStatus(caught), {
        action: "dismiss" as const,
        problem: grpcProblem(caught),
      });
    }
  },
};
