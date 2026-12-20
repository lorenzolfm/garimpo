import { buildBadgeMarkdown, buildBadgePath } from "$lib/badges";
import { grpcProblem, parseId, runView } from "$lib/server/ci";
import { control, unary } from "$lib/server/grpc";
import type { RunView } from "$lib/runs";
import type { PageServerLoad } from "./$types";

const RECENT_RUNS_LIMIT = 15;

export const load: PageServerLoad = async ({ parent, url }) => {
  const { project } = await parent();
  const projectId = parseId(project.id);
  let recentRuns: RunView[] = [];
  let runsProblem: string | null = null;

  if (projectId !== null) {
    try {
      const client = control();
      const response = await unary(client, client.listRuns, {
        projectId,
        limit: RECENT_RUNS_LIMIT,
      });
      recentRuns = response.runs.map(runView);
    } catch (caught) {
      console.error("ListRuns for project overview failed:", caught);
      runsProblem = grpcProblem(caught);
    }
  }

  const badgeOptions = {
    branch: project.defaultBranch,
    token: project.visibility === "private" ? project.badgeToken : null,
  };
  const badgePath = buildBadgePath(project.slug, badgeOptions);
  const badgeMarkdown = buildBadgeMarkdown(url.origin, project.slug, badgeOptions);

  return {
    pageTitle: project.slug,
    recentRuns,
    runsProblem,
    badgePath,
    badgeMarkdown,
  };
};
