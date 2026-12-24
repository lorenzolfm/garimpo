import * as env from "$app/env/private";
import { projectBadge } from "$lib/badges";
import type { HeldRunCount, RunView } from "$lib/runs";
import type { CiScheduleView } from "$lib/schedule";
import { requireAuthenticatedSession } from "$lib/server/auth";
import { grpcProblem, listHeldRuns, parseId, runView } from "$lib/server/ci";
import { handleManualRunAction } from "$lib/server/dispatch";
import { authMetadata, control, unary } from "$lib/server/grpc";
import { listCiSchedules, scheduleProblem } from "$lib/server/schedule";
import type { Actions, PageServerLoad } from "./$types";

const RECENT_RUNS_LIMIT = 15;

export const load: PageServerLoad = async ({ locals, parent, url }) => {
  const session = requireAuthenticatedSession(locals);
  const { project } = await parent();
  const projectId = parseId(project.id);
  let recentRuns: RunView[] = [];
  let heldRuns = null as HeldRunCount | null;
  let heldRunsProblem = null as string | null;
  let runsProblem: string | null = null;
  let ciSchedules: CiScheduleView[] = [];
  let ciSchedulesProblem: string | null = null;

  await Promise.all([
    (async () => {
      if (projectId === null) {
        return;
      }
      try {
        const client = control();
        const response = await unary(
          client,
          client.listRuns,
          {
            projectId,
            limit: RECENT_RUNS_LIMIT,
          },
          { metadata: authMetadata(session.token) },
        );
        recentRuns = response.runs.map(runView);
      } catch (caught) {
        console.error("ListRuns for project overview failed:", caught);
        runsProblem = grpcProblem(caught);
      }
    })(),
    (async () => {
      if (projectId === null) {
        return;
      }
      try {
        const { runs, hasMore } = await listHeldRuns(session.token, projectId);
        heldRuns = { count: runs.length, hasMore };
      } catch (caught) {
        console.error("ListRuns for held runs of a project failed:", caught);
        heldRunsProblem = grpcProblem(caught);
      }
    })(),
    (async () => {
      try {
        ciSchedules = await listCiSchedules(project.publicId);
      } catch (caught) {
        console.error("ListCiSchedules for project overview failed:", caught);
        ciSchedulesProblem = scheduleProblem(caught).message;
      }
    })(),
  ]);

  return {
    pageTitle: project.slug,
    recentRuns,
    heldRuns,
    heldRunsProblem,
    runsProblem,
    ciSchedules,
    ciSchedulesProblem,
    badge: projectBadge(project, url.origin, env.GARIMPO_PUBLIC_BADGE_URL, env.GARIMPO_REST_URL),
  };
};

export const actions: Actions = {
  run: async ({ locals, request }) => {
    const session = requireAuthenticatedSession(locals);
    return handleManualRunAction(session.token, request);
  },
};
