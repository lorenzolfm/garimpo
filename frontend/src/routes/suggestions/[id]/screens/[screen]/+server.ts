import { isValidUuid } from "$lib/observability";
import { requireAuthenticatedSession } from "$lib/server/auth";
import { getDesignScreen, loopsProblem } from "$lib/server/loops";
import { error } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

export const GET: RequestHandler = async ({ locals, params }) => {
  const { token } = requireAuthenticatedSession(locals);
  if (!isValidUuid(params.id) || !isValidUuid(params.screen)) {
    error(404, "No such screen.");
  }
  let image: Uint8Array;
  try {
    image = await getDesignScreen(token, params.id, params.screen);
  } catch (caught) {
    const { status, message } = loopsProblem(caught);
    error(status, message);
  }
  return new Response(new Uint8Array(image), {
    headers: {
      "content-type": "image/webp",
      "content-length": String(image.byteLength),
      "x-content-type-options": "nosniff",
      "content-security-policy": "default-src 'none'; sandbox",
    },
  });
};
