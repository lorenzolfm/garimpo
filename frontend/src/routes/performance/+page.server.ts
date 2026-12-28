import {
  PERFORMANCE_DEPENDENCY,
  parseCheckName,
  parseWindowDays,
  resolveServerSelectedCheck,
  type CreateInsightFailure,
  type NonEmptyPerformanceProjects,
  type PerformancePageState,
  type PerformanceProjectOption,
} from "$lib/performance";
import { parseFailureTrendFilter, type FailureTrendState } from "$lib/failures";
import { requireAuthenticatedSession } from "$lib/server/auth";
import { getFailureTrend, getProjectPerformance, grpcProblem, listProjects } from "$lib/server/ci";
import { handleCreateInsightAction } from "$lib/server/insights";
import type { Actions, PageServerLoad } from "./$types";

export type { CreateInsightFailure };

function nonEmptyProblem(caught: unknown): string {
  const message = grpcProblem(caught).trim();
  return message.length > 0 ? message : "unexpected error";
}

async function loadFailureTrend(
  sessionToken: string,
  params: URLSearchParams,
  projectId: bigint,
  windowDays: number,
): Promise<FailureTrendState> {
  const filter = parseFailureTrendFilter(params);
  try {
    const scope = filter.allProjects ? undefined : projectId;
    return {
      ...filter,
      kind: "ready",
      days: await getFailureTrend(sessionToken, scope, filter.runs, windowDays),
    };
  } catch (caught) {
    console.error("GetFailureTrend failed:", caught);
    return { ...filter, kind: "error", problem: nonEmptyProblem(caught) };
  }
}

export const load: PageServerLoad = async ({ locals, url, depends }) => {
  const session = requireAuthenticatedSession(locals);
  depends(PERFORMANCE_DEPENDENCY);
  const windowDays = parseWindowDays(url.searchParams.get("days"));
  const requestedSlug = url.searchParams.get("project")?.trim() || null;
  const requestedCheck = parseCheckName(url.searchParams.get("check"));

  let rawProjects;
  try {
    rawProjects = await listProjects(session.token);
  } catch (caught) {
    console.error("ListProjects failed:", caught);
    const state: PerformancePageState = {
      kind: "projects_error",
      problem: nonEmptyProblem(caught),
    };
    return {
      windowDays,
      state,
    };
  }

  const mapped: PerformanceProjectOption[] = rawProjects.map((project) => ({
    id: project.id.toString(),
    slug: project.slug,
    repository: `${project.githubOwner}/${project.githubRepo}`,
  }));
  const [firstRaw] = rawProjects;
  const [firstProject, ...restProjects] = mapped;
  if (firstRaw === undefined || firstProject === undefined) {
    const state: PerformancePageState = { kind: "empty" };
    return {
      windowDays,
      state,
    };
  }
  const projects: NonEmptyPerformanceProjects = [firstProject, ...restProjects];

  const matched =
    requestedSlug !== null
      ? rawProjects.find((project) => project.slug === requestedSlug)
      : undefined;
  const unknownRequestedSlug =
    requestedSlug !== null && matched === undefined ? requestedSlug : null;
  const chosen = matched ?? rawProjects.find((project) => project.slug === "garimpo") ?? firstRaw;

  const loadingFailures = loadFailureTrend(session.token, url.searchParams, chosen.id, windowDays);
  try {
    const performance = await getProjectPerformance(session.token, chosen.id, windowDays);
    const failures = await loadingFailures;
    const state: PerformancePageState = {
      kind: "ready",
      projects,
      selectedSlug: chosen.slug,
      unknownRequestedSlug,
      selectedCheck: resolveServerSelectedCheck(performance.checkDurationSeries, requestedCheck),
      performance,
    };
    return {
      windowDays,
      state,
      failures,
    };
  } catch (caught) {
    console.error("GetProjectPerformance failed:", caught);
    const state: PerformancePageState = {
      kind: "performance_error",
      projects,
      selectedSlug: chosen.slug,
      unknownRequestedSlug,
      selectedCheck: requestedCheck,
      problem: nonEmptyProblem(caught),
    };
    return {
      windowDays,
      state,
      failures: await loadingFailures,
    };
  }
};

export const actions: Actions = {
  createInsight: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    return handleCreateInsightAction(session.token, request);
  },
};
