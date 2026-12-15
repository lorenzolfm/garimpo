import {
  parseRunStateFilter,
  parseRunsShow,
  runsPaging,
  type RunStateFilter,
  type RunsPaging,
} from "$lib/runs";
import {
  collectRunsPages,
  grpcProblem,
  listProjects,
  mapProjectSummaries,
  parseId,
  runView,
  type ProjectSummary,
} from "$lib/server/ci";
import { control, invariant, unary } from "$lib/server/grpc";
import type { PageServerLoad } from "./$types";

export type ProjectOption = {
  id: string;
  slug: string;
};

export type RunsFilters = {
  projectId: string | null;
  state: RunStateFilter | null;
};

export const load: PageServerLoad = async ({ depends, url }) => {
  depends("garimpo:runs");
  const show = parseRunsShow(url.searchParams.get("show"));
  const projectId = parseId(url.searchParams.get("project"));
  const filters: RunsFilters = {
    projectId: projectId === null ? null : projectId.toString(),
    state: parseRunStateFilter(url.searchParams.get("state")),
  };
  try {
    const client = control();
    const [{ runs, hasOlder }, listed] = await Promise.all([
      collectRunsPages(show, (request, timeoutMs) =>
        unary(client, client.listRuns, projectId === null ? request : { ...request, projectId }, {
          timeoutMs,
        }),
      ),
      listProjects(),
    ]);
    if (projectId !== null) {
      for (const run of runs) {
        invariant(
          run.projectId === projectId,
          `ListRuns returned run #${run.id} for project ${run.projectId}, expected ${projectId}`,
        );
      }
    }
    const projects: ProjectOption[] = listed
      .map((project) => ({ id: project.id.toString(), slug: project.slug }))
      .sort((a, b) => a.slug.localeCompare(b.slug));
    const projectSummaries = mapProjectSummaries(listed);
    const paging: RunsPaging = runsPaging(show, hasOlder);
    return {
      pageTitle: "Runs",
      runs: runs.map(runView),
      projectSummaries,
      projects,
      filters,
      show,
      paging,
      problem: null as null,
    };
  } catch (caught) {
    console.error("ListRuns failed:", caught);
    const projectSummaries: Record<string, ProjectSummary> = {};
    const projects: ProjectOption[] = [];
    return {
      pageTitle: "Runs",
      runs: [],
      projectSummaries,
      projects,
      filters,
      show,
      paging: null as null,
      problem: grpcProblem(caught),
    };
  }
};
