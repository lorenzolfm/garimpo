import {
  parseRunStateFilter,
  parseRunsShow,
  runsPaging,
  type RunStateFilter,
  type RunsPaging,
} from "$lib/runs";
import { requireAuthenticatedSession } from "$lib/server/auth";
import {
  collectRunsPages,
  grpcProblem,
  listProjects,
  mapProjectSummaries,
  parseId,
  runView,
  type ProjectSummary,
} from "$lib/server/ci";
import { authMetadata, control, invariant, unary } from "$lib/server/grpc";
import type { Project } from "$lib/proto/garimpo/v1/types";
import type { PageServerLoad } from "./$types";

export type ProjectOption = {
  id: string;
  slug: string;
};

export type RunsFilters = {
  projectId: string | null;
  state: RunStateFilter | null;
};

function projectMetadata(listed: readonly Project[]): {
  projects: ProjectOption[];
  projectSummaries: Record<string, ProjectSummary>;
} {
  const projects: ProjectOption[] = listed
    .map((project) => ({ id: project.id.toString(), slug: project.slug }))
    .sort((a, b) => a.slug.localeCompare(b.slug));
  const projectSummaries = mapProjectSummaries(listed);
  return { projects, projectSummaries };
}

export const load: PageServerLoad = async ({ depends, locals, url }) => {
  const session = requireAuthenticatedSession(locals);
  depends("garimpo:runs");
  const show = parseRunsShow(url.searchParams.get("show"));
  const rawProject = url.searchParams.get("project")?.trim() ?? "";
  const numericProjectId = parseId(rawProject);
  const requestedProjectSlug =
    rawProject.length > 0 && numericProjectId === null ? rawProject : null;
  const state = parseRunStateFilter(url.searchParams.get("state"));
  const filters: RunsFilters = { projectId: numericProjectId?.toString() ?? null, state };
  try {
    const client = control();
    const metadata = authMetadata(session.token);
    const listing = listProjects(session.token);
    let projectId = numericProjectId;
    if (requestedProjectSlug !== null) {
      const listed = await listing;
      const matched = listed.find((project) => project.slug === requestedProjectSlug);
      if (matched === undefined) {
        return {
          runs: [],
          ...projectMetadata(listed),
          filters,
          show,
          paging: runsPaging(show, false),
          unknownProjectSlug: requestedProjectSlug,
          problem: null,
        };
      }
      projectId = matched.id;
      filters.projectId = projectId.toString();
    }
    const [{ runs, hasOlder }, listed] = await Promise.all([
      collectRunsPages(show, (request, timeoutMs) =>
        unary(client, client.listRuns, projectId === null ? request : { ...request, projectId }, {
          metadata,
          timeoutMs,
        }),
      ),
      listing,
    ]);
    if (projectId !== null) {
      for (const run of runs) {
        invariant(
          run.projectId === projectId,
          `ListRuns returned run #${run.id} for project ${run.projectId}, ` +
            `expected ${projectId}`,
        );
      }
    }
    const { projects, projectSummaries } = projectMetadata(listed);
    const paging: RunsPaging = runsPaging(show, hasOlder);
    return {
      runs: runs.map(runView),
      projectSummaries,
      projects,
      filters,
      show,
      paging,
      unknownProjectSlug: null as string | null,
      problem: null as null,
    };
  } catch (caught) {
    console.error("ListRuns failed:", caught);
    const projectSummaries: Record<string, ProjectSummary> = {};
    const projects: ProjectOption[] = [];
    return {
      runs: [],
      projectSummaries,
      projects,
      filters,
      show,
      paging: null as null,
      unknownProjectSlug: null as string | null,
      problem: grpcProblem(caught),
    };
  }
};
