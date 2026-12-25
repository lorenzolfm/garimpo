import { parseInboxQuery } from "$lib/inbox";
import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import { parseId } from "$lib/server/ci";
import { listInbox } from "$lib/server/inbox";
import { loopsProblem } from "$lib/server/loops";
import {
  decideChange,
  getLearning,
  getSentinelStatus,
  sentinelProblem,
  type SentinelDecision,
} from "$lib/server/sentinel";
import { fail, type RequestEvent } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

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

async function listChecks(token: string) {
  const everything = parseInboxQuery(new URLSearchParams());
  return (await listInbox(token, everything, "goal")).checks;
}

export const load: PageServerLoad = async ({ locals }) => {
  const { token } = requireAuthenticatedSession(locals);
  const [checks, status, learning] = await Promise.all([
    part(listChecks(token), loopsProblem),
    part(getSentinelStatus(), sentinelProblem),
    part(getLearning(), sentinelProblem),
  ]);
  return { checks, status, learning };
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
