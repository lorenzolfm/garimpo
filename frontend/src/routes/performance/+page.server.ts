import {
  parseCheckName,
  parseWindowDays,
  resolveServerSelectedCheck,
  type NonEmptyPerformanceProjects,
  type PerformancePageState,
  type PerformanceProjectOption,
} from "$lib/performance";
import { requireAuthenticatedSession } from "$lib/server/auth";
import { getProjectPerformance, grpcProblem, listProjects } from "$lib/server/ci";
import type { PageServerLoad } from "./$types";

function nonEmptyProblem(caught: unknown): string {
  const message = grpcProblem(caught).trim();
  return message.length > 0 ? message : "unexpected error";
}

export const load: PageServerLoad = async ({ locals, url, depends }) => {
  const session = requireAuthenticatedSession(locals);
  depends("garimpo:performance");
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
      pageTitle: "Performance",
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
      pageTitle: "Performance",
      windowDays,
      state,
    };
  }
  const projects: NonEmptyPerformanceProjects = [firstProject, ...restProjects];

  const chosen =
    (requestedSlug !== null
      ? rawProjects.find((project) => project.slug === requestedSlug)
      : undefined) ??
    rawProjects.find((project) => project.slug === "garimpo") ??
    firstRaw;

  try {
    const performance = await getProjectPerformance(session.token, chosen.id, windowDays);
    const state: PerformancePageState = {
      kind: "ready",
      projects,
      selectedSlug: chosen.slug,
      selectedCheck: resolveServerSelectedCheck(performance.checkDurationSeries, requestedCheck),
      performance,
    };
    return {
      pageTitle: "Performance",
      windowDays,
      state,
    };
  } catch (caught) {
    console.error("GetProjectPerformance failed:", caught);
    const state: PerformancePageState = {
      kind: "performance_error",
      projects,
      selectedSlug: chosen.slug,
      selectedCheck: requestedCheck,
      problem: nonEmptyProblem(caught),
    };
    return {
      pageTitle: "Performance",
      windowDays,
      state,
    };
  }
};
