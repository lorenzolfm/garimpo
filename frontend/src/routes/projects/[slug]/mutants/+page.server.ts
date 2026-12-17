import { mutationReports } from "$lib/server/mutants";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ parent, url }) => {
  const { project } = await parent();
  const reports = await mutationReports(
    { oneofKind: "projectId", projectId: BigInt(project.id) },
    url,
  );
  return { pageTitle: `${project.slug} · Mutants`, reports };
};
