import {
  RUNS_SHOW_STEP,
  parseRunStateFilter,
  parseRunsLimit,
  parseRunsShow,
  runsPaging,
  type RunsPaging,
} from "$lib/runs";
import { collectRunsPages, grpcProblem, listProjects, parseId, runView } from "$lib/server/ci";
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
  const limitParam = url.searchParams.get("limit");
  const showParam = url.searchParams.get("show");
  const limit = parseRunsLimit(limitParam);
  const show =
    showParam !== null ? parseRunsShow(showParam) : limitParam !== null ? limit : RUNS_SHOW_STEP;
  const filters = {
    projectId: projectId === null ? "" : projectId.toString(),
    state,
    limit,
  };

  try {
    const client = control();
    const [{ runs: rawRuns, hasOlder }, rawProjects] = await Promise.all([
      collectRunsPages(show, (request, timeoutMs) =>
        unary(client, client.listRuns, projectId === null ? request : { ...request, projectId }, {
          timeoutMs,
        }),
      ),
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
    const runs = rawRuns.map(runView);
    const paging: RunsPaging = runsPaging(show, hasOlder);
    return {
      pageTitle: "Runs",
      runs,
      slugs,
      projects,
      filters,
      show,
      paging,
      truncated: hasOlder,
      problem: null as null,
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
      show,
      paging: null as null,
      truncated: false,
      problem: grpcProblem(caught),
    };
  }
};
