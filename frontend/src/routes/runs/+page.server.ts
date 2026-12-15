import {
  parseRunStateFilter,
  parseRunsShow,
  runsPaging,
  type RunStateFilter,
  type RunsPaging,
} from "$lib/runs";
import { requireAuthenticatedSession } from "$lib/server/auth";
import { collectRunsPages, grpcProblem, listProjects, parseId, runView } from "$lib/server/ci";
import { authMetadata, control, invariant, unary } from "$lib/server/grpc";
import type { PageServerLoad } from "./$types";

export type ProjectOption = {
  id: string;
  slug: string;
};

export type RunsFilters = {
  projectId: string | null;
  state: RunStateFilter | null;
};

export const load: PageServerLoad = async ({ depends, locals, url }) => {
  const session = requireAuthenticatedSession(locals);
  depends("garimpo:runs");
  const show = parseRunsShow(url.searchParams.get("show"));
  const projectId = parseId(url.searchParams.get("project"));
  const filters: RunsFilters = {
    projectId: projectId === null ? null : projectId.toString(),
    state: parseRunStateFilter(url.searchParams.get("state")),
  };
  try {
    const client = control();
    const metadata = authMetadata(session.token);
    const [{ runs, hasOlder }, listed] = await Promise.all([
      collectRunsPages(show, (request, timeoutMs) =>
        unary(client, client.listRuns, projectId === null ? request : { ...request, projectId }, {
          metadata,
          timeoutMs,
        }),
      ),
      listProjects(session.token),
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
    const slugs: Record<string, string> = Object.fromEntries(
      projects.map((project) => [project.id, project.slug]),
    );
    const paging: RunsPaging = runsPaging(show, hasOlder);
    return {
      pageTitle: "Runs",
      runs: runs.map(runView),
      slugs,
      projects,
      filters,
      show,
      paging,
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
      problem: grpcProblem(caught),
    };
  }
};
