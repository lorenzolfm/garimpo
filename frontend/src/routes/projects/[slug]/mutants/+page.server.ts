import { handleCreateInsightAction } from "$lib/server/insights";
import { mutationReports } from "$lib/server/mutants";
import { listProjectSchedulesByKind } from "$lib/server/schedule";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ parent, url }) => {
  const { project } = await parent();
  const [reports, schedules] = await Promise.all([
    mutationReports({ oneofKind: "projectId", projectId: BigInt(project.id) }, url),
    listProjectSchedulesByKind(project.publicId, "mutation").catch((caught) => {
      console.error("ListSchedules failed on project mutants page:", caught);
      return [];
    }),
  ]);
  return { pageTitle: `${project.slug} · Mutants`, reports, schedules };
};

export const actions: Actions = {
  createInsight: async ({ request, params }) =>
    handleCreateInsightAction(request, { pinnedProjectSlug: params.slug }),
};
