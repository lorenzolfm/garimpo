import {
  parseRunStateFilter,
  parseRunsShow,
  runsPaging,
  type RunStateFilter,
  type RunsPaging,
} from "$lib/runs";
import { collectRunsPages, grpcProblem, listProjects, parseId, runView } from "$lib/server/ci";
import { control, invariant, unary } from "$lib/server/grpc";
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
  slugs: Record<string, string>;
} {
  const projects: ProjectOption[] = listed
    .map((project) => ({ id: project.id.toString(), slug: project.slug }))
    .sort((a, b) => a.slug.localeCompare(b.slug));
  const slugs: Record<string, string> = Object.fromEntries(
    projects.map((project) => [project.id, project.slug]),
  );
  return { projects, slugs };
}

export const load: PageServerLoad = async ({ depends, url }) => {
  depends("garimpo:runs");
  const show = parseRunsShow(url.searchParams.get("show"));
  const rawProject = url.searchParams.get("project")?.trim() ?? "";
  const numericProjectId = parseId(rawProject);
  const requestedProjectSlug =
    rawProject.length > 0 && numericProjectId === null ? rawProject : null;
  const state = parseRunStateFilter(url.searchParams.get("state"));
  const baseFilters: RunsFilters = {
    projectId: numericProjectId === null ? null : numericProjectId.toString(),
    state,
  };
  try {
    if (requestedProjectSlug !== null) {
      const listed = await listProjects();
      const { projects, slugs } = projectMetadata(listed);
      const matched = listed.find((project) => project.slug === requestedProjectSlug);
      if (matched === undefined) {
        return {
          pageTitle: "Runs",
          runs: [],
          slugs,
          projects,
          filters: { projectId: null, state },
          show,
          paging: runsPaging(show, false),
          activeProjectSlug: null as string | null,
          unknownProjectSlug: requestedProjectSlug,
          problem: null as null,
        };
      }
      const client = control();
      const { runs, hasOlder } = await collectRunsPages(show, (request, timeoutMs) =>
        unary(client, client.listRuns, { ...request, projectId: matched.id }, { timeoutMs }),
      );
      for (const run of runs) {
        invariant(
          run.projectId === matched.id,
          `ListRuns returned run #${run.id} for project ${run.projectId}, expected ${matched.id}`,
        );
      }
      const paging: RunsPaging = runsPaging(show, hasOlder);
      return {
        pageTitle: "Runs",
        runs: runs.map(runView),
        slugs,
        projects,
        filters: { projectId: matched.id.toString(), state },
        show,
        paging,
        activeProjectSlug: matched.slug,
        unknownProjectSlug: null as string | null,
        problem: null as null,
      };
    }
    const client = control();
    const [{ runs, hasOlder }, listed] = await Promise.all([
      collectRunsPages(show, (request, timeoutMs) =>
        unary(
          client,
          client.listRuns,
          numericProjectId === null ? request : { ...request, projectId: numericProjectId },
          { timeoutMs },
        ),
      ),
      listProjects(),
    ]);
    if (numericProjectId !== null) {
      for (const run of runs) {
        invariant(
          run.projectId === numericProjectId,
          `ListRuns returned run #${run.id} for project ${run.projectId}, ` +
            `expected ${numericProjectId}`,
        );
      }
    }
    const { projects, slugs } = projectMetadata(listed);
    const activeProjectSlug =
      numericProjectId === null ? null : (slugs[numericProjectId.toString()] ?? null);
    const paging: RunsPaging = runsPaging(show, hasOlder);
    return {
      runs: runs.map(runView),
      slugs,
      projects,
      filters: baseFilters,
      show,
      paging,
      activeProjectSlug,
      unknownProjectSlug: null as string | null,
      problem: null as null,
    };
  } catch (caught) {
    console.error("ListRuns failed:", caught);
    const slugs: Record<string, string> = {};
    const projects: ProjectOption[] = [];
    return {
      runs: [],
      slugs,
      projects,
      filters: baseFilters,
      show,
      paging: null as null,
      activeProjectSlug: null as string | null,
      unknownProjectSlug: null as string | null,
      problem: grpcProblem(caught),
    };
  }
};
