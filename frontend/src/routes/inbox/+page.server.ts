import { parseTray } from "$lib/loops";
import { requireAuthenticatedSession } from "$lib/server/auth";
import { listInbox, loopsProblem } from "$lib/server/loops";
import { error } from "@sveltejs/kit";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ locals, url }) => {
  const { token } = requireAuthenticatedSession(locals);
  const tray = parseTray(url.searchParams.get("tray"));
  try {
    return { tray, ...(await listInbox(token, tray)) };
  } catch (caught) {
    const { status, message } = loopsProblem(caught);
    error(status, message);
  }
};
