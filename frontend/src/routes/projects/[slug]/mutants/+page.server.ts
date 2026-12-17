import { mutationReports } from "$lib/server/mutants";
import { listProjectMutationSchedules } from "$lib/server/schedule";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ parent, url }) => {
  const { project } = await parent();
  const [reports, schedules] = await Promise.all([
    mutationReports({ oneofKind: "projectId", projectId: BigInt(project.id) }, url),
    listProjectMutationSchedules(project.publicId).catch((caught) => {
      console.error("ListSchedules failed on project mutants page:", caught);
      return [];
    }),
  ]);
  return { pageTitle: `${project.slug} · Mutants`, reports, schedules };
};
