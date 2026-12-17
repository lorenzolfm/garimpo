import { requireAuthenticatedSession } from "$lib/server/auth";
import { mutationReports } from "$lib/server/mutants";
import { listProjectMutationSchedules } from "$lib/server/schedule";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ locals, parent, url }) => {
  const session = requireAuthenticatedSession(locals);
  const { project } = await parent();
  const [reports, schedules] = await Promise.all([
    mutationReports({ oneofKind: "projectId", projectId: BigInt(project.id) }, url, session.token),
    listProjectMutationSchedules(project.publicId).catch((caught) => {
      console.error("ListSchedules failed on project mutants page:", caught);
      return [];
    }),
  ]);
  return { pageTitle: `${project.slug} · Mutants`, reports, schedules };
};
