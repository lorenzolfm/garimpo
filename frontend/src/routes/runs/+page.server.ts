import { parseRunStateFilter, parseRunsLimit } from "$lib/runs";
import { grpcProblem, listProjects, parseId, runView } from "$lib/server/ci";
import { control, unary } from "$lib/server/grpc";
import type { PageServerLoad } from "./$types";

export type ProjectOption = {
  id: string;
  slug: string;
};

export const load: PageServerLoad = async ({ depends, url }) => {
  depends("garimpo:runs");
  const projectId = parseId(url.searchParams.get("project") ?? url.searchParams.get("projectId"));
  const state = parseRunStateFilter(url.searchParams.get("state"));
  const limit = parseRunsLimit(url.searchParams.get("limit"));
  const filters = {
    projectId: projectId === null ? "" : projectId.toString(),
    state,
    limit,
  };

  try {
    const client = control();
    const request = projectId === null ? { limit } : { projectId, limit };
    const [response, rawProjects] = await Promise.all([
      unary(client, client.listRuns, request),
      listProjects(),
    ]);
    const slugs: Record<string, string> = {};
    const projects: ProjectOption[] = rawProjects
      .map((project) => {
        const id = project.id.toString();
        slugs[id] = project.slug;
        return { id, slug: project.slug };
      })
      .sort((a, b) => a.slug.localeCompare(b.slug));
    const runs = response.runs.map(runView);
    return {
      pageTitle: "Runs",
      runs,
      slugs,
      projects,
      filters,
      truncated: runs.length >= limit,
      problem: null,
    };
  } catch (caught) {
    console.error("ListRuns failed:", caught);
    const slugs: Record<string, string> = {};
    const projects: ProjectOption[] = [];
    return {
      pageTitle: "Runs",
      runs: [],
      slugs,
      projects,
      filters,
      truncated: false,
      problem: grpcProblem(caught),
    };
  }
};
