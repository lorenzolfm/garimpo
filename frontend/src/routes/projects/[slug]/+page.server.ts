import * as env from "$app/env/private";
import { projectBadge } from "$lib/badges";
import { RunState } from "$lib/proto/garimpo/v1/types";
import type { RunView } from "$lib/runs";
import type { CiScheduleView } from "$lib/schedule";
import { grpcProblem, parseId, runView } from "$lib/server/ci";
import { handleManualRunAction } from "$lib/server/dispatch";
import { control, unary } from "$lib/server/grpc";
import { listCiSchedules, scheduleProblem } from "$lib/server/schedule";
import type { Actions, PageServerLoad } from "./$types";

const RECENT_RUNS_LIMIT = 15;

export const load: PageServerLoad = async ({ parent, url }) => {
  const { project } = await parent();
  const projectId = parseId(project.id);
  let recentRuns: RunView[] = [];
  let heldRunCount = 0;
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
        const [recentResponse, heldResponse] = await Promise.all([
          unary(client, client.listRuns, {
            projectId,
            limit: RECENT_RUNS_LIMIT,
          }),
          unary(client, client.listRuns, {
            projectId,
            state: RunState.HELD,
            limit: RECENT_RUNS_LIMIT,
          }).catch(() => null),
        ]);
        recentRuns = recentResponse.runs.map(runView);
        heldRunCount =
          heldResponse !== null
            ? heldResponse.runs.filter((run) => run.state === RunState.HELD).length
            : recentRuns.filter((run) => run.state === "held").length;
      } catch (caught) {
        console.error("ListRuns for project overview failed:", caught);
        runsProblem = grpcProblem(caught);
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
    heldRunCount,
    runsProblem,
    ciSchedules,
    ciSchedulesProblem,
    badge: projectBadge(project, url.origin, env.GARIMPO_PUBLIC_BADGE_URL, env.GARIMPO_REST_URL),
  };
};

export const actions: Actions = {
  run: async ({ request }) => handleManualRunAction(request),
};
