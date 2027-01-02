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
import { getFailureTrend, getProjectPerformance, grpcProblem, listProjects } from "$lib/server/ci";
import { handleCreateInsightAction } from "$lib/server/insights";
import { projectVisibility } from "$lib/server/proto";
import type { Actions, PageServerLoad } from "./$types";

export type { CreateInsightFailure };

function nonEmptyProblem(caught: unknown): string {
  const message = grpcProblem(caught).trim();
  return message.length > 0 ? message : "unexpected error";
}

async function loadFailureTrend(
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
      days: await getFailureTrend(scope, filter.runs, windowDays),
    };
  } catch (caught) {
    console.error("GetFailureTrend failed:", caught);
    return { ...filter, kind: "error", problem: nonEmptyProblem(caught) };
  }
}

export const load: PageServerLoad = async ({ url, depends }) => {
  depends(PERFORMANCE_DEPENDENCY);
  const windowDays = parseWindowDays(url.searchParams.get("days"));
  const requestedSlug = url.searchParams.get("project")?.trim() || null;
  const requestedCheck = parseCheckName(url.searchParams.get("check"));

  let rawProjects;
  try {
    rawProjects = await listProjects();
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
    visibility: projectVisibility(project.visibility),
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

  const loadingFailures = loadFailureTrend(url.searchParams, chosen.id, windowDays);
  try {
    const performance = await getProjectPerformance(chosen.id, windowDays);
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
  createInsight: async ({ request }) => handleCreateInsightAction(request),
};
