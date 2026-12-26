import { requireAuthenticatedSession } from "$lib/server/auth";
import { handleCreateInsightAction } from "$lib/server/insights";
import { mutationReports } from "$lib/server/mutants";
import { listProjectSchedulesByKind } from "$lib/server/schedule";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ locals, parent, url }) => {
  const session = requireAuthenticatedSession(locals);
  const { project } = await parent();
  const [reports, schedules] = await Promise.all([
    mutationReports({ oneofKind: "projectId", projectId: BigInt(project.id) }, url, session.token),
    listProjectSchedulesByKind(project.publicId, "mutation").catch((caught) => {
      console.error("ListSchedules failed on project mutants page:", caught);
      return [];
    }),
  ]);
  return { pageTitle: `${project.slug} · Mutants`, reports, schedules };
};

export const actions: Actions = {
  createInsight: async ({ locals, request, params }) => {
    const session = requireAuthenticatedSession(locals);
    return handleCreateInsightAction(session.token, request, { pinnedProjectSlug: params.slug });
  },
};
