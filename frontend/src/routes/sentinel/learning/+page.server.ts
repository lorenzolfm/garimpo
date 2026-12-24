import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import { parseId } from "$lib/server/ci";
import {
  decideChange,
  getLearning,
  sentinelProblem,
  type SentinelDecision,
} from "$lib/server/sentinel";
import { error, fail, type RequestEvent } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ locals }) => {
  requireAuthenticatedSession(locals);
  try {
    return await getLearning();
  } catch (caught) {
    const { status, message } = sentinelProblem(caught);
    error(status, message);
  }
};

async function decide({ request, locals }: RequestEvent, decision: SentinelDecision) {
  requireAuthenticatedSession(locals);
  const form = await request.formData();
  const id = parseId(readFormString(form, "id"));
  const digest = readFormString(form, "digest");
  if (id === null || !/^[0-9a-f]{64}$/.test(digest)) {
    return fail(400, { problem: "Invalid change." });
  }
  try {
    const { title, status } = await decideChange(id, decision, digest);
    return { decided: { title, status } };
  } catch (caught) {
    const { status, message } = sentinelProblem(caught);
    return fail(status, { problem: message });
  }
}

export const actions = {
  accept: (event) => decide(event, "accept"),
  reject: (event) => decide(event, "reject"),
  revert: (event) => decide(event, "revert"),
} satisfies Actions;
