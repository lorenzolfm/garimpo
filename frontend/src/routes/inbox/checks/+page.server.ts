import { requireAuthenticatedSession } from "$lib/server/auth";
import { listSourceChecks } from "$lib/server/inbox";
import { inboxProblem } from "$lib/server/inbox";
import type { PageServerLoad } from "./$types";

type Part<T> = { data: T; problem: null } | { data: null; problem: string };

async function part<T>(
  reading: Promise<T>,
  problemOf: (caught: unknown) => { message: string },
): Promise<Part<T>> {
  try {
    return { data: await reading, problem: null };
  } catch (caught) {
    console.error("Reading a part of the checks page failed:", caught);
    return { data: null, problem: problemOf(caught).message };
  }
}

export const load: PageServerLoad = async ({ locals }) => {
  const { token } = requireAuthenticatedSession(locals);
  return { checks: await part(listSourceChecks(token), inboxProblem) };
};
