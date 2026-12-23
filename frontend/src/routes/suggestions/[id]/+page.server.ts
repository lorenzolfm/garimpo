import { SUGGESTION_OUTCOMES } from "$lib/loops";
import { isValidUuid } from "$lib/observability";
import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import {
  dismissSuggestion,
  getSuggestion,
  loopsProblem,
  reflectSuggestion,
  startSuggestion,
} from "$lib/server/loops";
import { error, fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ locals, params }) => {
  const { token } = requireAuthenticatedSession(locals);
  if (!isValidUuid(params.id)) {
    error(404, "No such suggestion.");
  }
  try {
    const detail = await getSuggestion(token, params.id);
    return { detail, pageTitle: detail.item.suggestion.title };
  } catch (caught) {
    const { status, message } = loopsProblem(caught);
    error(status, message);
  }
};

async function act(
  { locals, params }: { locals: App.Locals; params: { id: string } },
  message: string,
  write: (token: string, id: string) => Promise<void>,
) {
  const { token } = requireAuthenticatedSession(locals);
  if (!isValidUuid(params.id)) {
    error(404, "No such suggestion.");
  }
  try {
    await write(token, params.id);
    return { message };
  } catch (caught) {
    const problem = loopsProblem(caught);
    return fail(problem.status, { problem: problem.message });
  }
}

export const actions = {
  start: async (event) => {
    const form = await event.request.formData();
    const option = readFormString(form, "option");
    const issueTitle = readFormString(form, "title");
    const issueBody = readFormString(form, "body");
    if (!/^[0-2]$/.test(option)) {
      return fail(400, { problem: "Choose an option." });
    }
    if (issueTitle.trim() === "" || issueBody.trim() === "") {
      return fail(400, { problem: "The issue needs a title and a text." });
    }
    return act(event, "Started. The issue is filed.", (token, suggestionPublicId) =>
      startSuggestion(token, {
        suggestionPublicId,
        option: Number(option),
        issueTitle,
        issueBody,
      }),
    );
  },
  dismiss: async (event) => {
    const reason = readFormString(await event.request.formData(), "reason");
    if (reason.trim() === "") {
      return fail(400, { problem: "Say why, so the loop learns from it." });
    }
    return act(event, "Dismissed. The loop reads your reason before it runs again.", (token, id) =>
      dismissSuggestion(token, id, reason),
    );
  },
  reflect: async (event) => {
    const form = await event.request.formData();
    const outcome = SUGGESTION_OUTCOMES.find(({ id }) => id === readFormString(form, "outcome"));
    if (outcome === undefined) {
      return fail(400, { problem: "Choose whether it worked." });
    }
    return act(event, "Recorded. The loop reads this before it runs again.", (token, id) =>
      reflectSuggestion(token, id, outcome.id, readFormString(form, "note")),
    );
  },
} satisfies Actions;
