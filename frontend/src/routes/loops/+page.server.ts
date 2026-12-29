import { parseLoopsQuery } from "$lib/loops-home";
import { requireAuthenticatedSession } from "$lib/server/auth";
import { loopsProblem } from "$lib/server/loops";
import { listLoopsHome } from "$lib/server/loops-home";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ locals, url }) => {
  const { token } = requireAuthenticatedSession(locals);
  const query = parseLoopsQuery(url.searchParams);
  try {
    const home = await listLoopsHome(token);
    return { home, query, problem: null };
  } catch (caught) {
    console.error("Failed to load loops home:", caught);
    return {
      home: null,
      query,
      problem: loopsProblem(caught).message,
    };
  }
};
