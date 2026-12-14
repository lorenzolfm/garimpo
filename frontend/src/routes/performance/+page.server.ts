import {
  parseWindowDays,
  type PerformanceProjectOption,
  type ProjectPerformanceView,
} from "$lib/performance";
import { requireAuthenticatedSession } from "$lib/server/auth";
import { getProjectPerformance, grpcProblem, listProjects } from "$lib/server/ci";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ locals, url, depends }) => {
  const session = requireAuthenticatedSession(locals);
  depends("garimpo:performance");
  const windowDays = parseWindowDays(url.searchParams.get("days"));
  const requestedSlug = url.searchParams.get("project");
  try {
    const rawProjects = await listProjects(session.token);
    const projects: PerformanceProjectOption[] = rawProjects.map((project) => ({
      id: project.id.toString(),
      slug: project.slug,
      repository: `${project.githubOwner}/${project.githubRepo}`,
    }));
    if (rawProjects.length === 0) {
      return {
        pageTitle: "Performance",
        projects,
        selectedSlug: null,
        windowDays,
        performance: null as ProjectPerformanceView | null,
        problem: null,
      };
    }
    const chosen =
      (requestedSlug ? rawProjects.find((p) => p.slug === requestedSlug) : undefined) ??
      rawProjects.find((p) => p.slug === "garimpo") ??
      rawProjects[0];
    const performance = await getProjectPerformance(session.token, chosen.id, windowDays);
    return {
      pageTitle: "Performance",
      projects,
      selectedSlug: chosen.slug,
      windowDays,
      performance,
      problem: null,
    };
  } catch (caught) {
    console.error("GetProjectPerformance failed:", caught);
    return {
      pageTitle: "Performance",
      projects: [] as PerformanceProjectOption[],
      selectedSlug: requestedSlug,
      windowDays,
      performance: null as ProjectPerformanceView | null,
      problem: grpcProblem(caught),
    };
  }
};
