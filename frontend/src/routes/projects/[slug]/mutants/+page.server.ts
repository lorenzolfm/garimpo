import { requireAuthenticatedSession } from "$lib/server/auth";
import { mutationReports } from "$lib/server/mutants";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ locals, parent, url }) => {
  const session = requireAuthenticatedSession(locals);
  const { project } = await parent();
  const reports = await mutationReports(
    { oneofKind: "projectId", projectId: BigInt(project.id) },
    url,
    session.token,
  );
  return { pageTitle: `${project.slug} · Mutants`, reports };
};
