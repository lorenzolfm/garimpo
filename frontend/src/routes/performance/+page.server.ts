import {
  parseWindowDays,
  type PerformanceProjectOption,
  type ProjectPerformanceView,
} from "$lib/performance";
import { getProjectPerformance, grpcProblem, listProjects } from "$lib/server/ci";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ url, depends }) => {
  depends("garimpo:performance");
  const windowDays = parseWindowDays(url.searchParams.get("days"));
  const requestedSlug = url.searchParams.get("project");
  const selectedCheck = url.searchParams.get("check") || null;

  let rawProjects;
  try {
    rawProjects = await listProjects();
  } catch (caught) {
    console.error("ListProjects failed:", caught);
    return {
      pageTitle: "Performance",
      projects: [] as PerformanceProjectOption[],
      selectedSlug: requestedSlug,
      selectedCheck,
      windowDays,
      performance: null as ProjectPerformanceView | null,
      problem: grpcProblem(caught),
    };
  }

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
      selectedCheck: null,
      windowDays,
      performance: null as ProjectPerformanceView | null,
      problem: null,
    };
  }

  const chosen =
    (requestedSlug ? rawProjects.find((p) => p.slug === requestedSlug) : undefined) ??
    rawProjects.find((p) => p.slug === "garimpo") ??
    rawProjects[0];

  try {
    const performance = await getProjectPerformance(chosen.id, windowDays);
    return {
      pageTitle: "Performance",
      projects,
      selectedSlug: chosen.slug,
      selectedCheck,
      windowDays,
      performance,
      problem: null,
    };
  } catch (caught) {
    console.error("GetProjectPerformance failed:", caught);
    return {
      pageTitle: "Performance",
      projects,
      selectedSlug: chosen.slug,
      selectedCheck,
      windowDays,
      performance: null as ProjectPerformanceView | null,
      problem: grpcProblem(caught),
    };
  }
};
