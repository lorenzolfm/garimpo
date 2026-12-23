import { DESIGN_VIEWPORTS, type DesignRegionView } from "$lib/design-canvas";
import { SUGGESTION_OUTCOMES } from "$lib/loops";
import { isValidUuid } from "$lib/observability";
import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import {
  commentOnDesign,
  dismissSuggestion,
  getSuggestion,
  loopsProblem,
  reflectSuggestion,
  removeDesignComment,
  reviseDesign,
  startSuggestion,
} from "$lib/server/loops";
import { error, fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ depends, locals, params }) => {
  const { token } = requireAuthenticatedSession(locals);
  if (!isValidUuid(params.id)) {
    error(404, "No such suggestion.");
  }
  depends("garimpo:suggestion");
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

function readRegion(form: FormData): DesignRegionView | null | undefined {
  const raw = readFormString(form, "region");
  if (raw === "") {
    return null;
  }
  if (!/^\d{1,4}(?:,\d{1,4}){3}$/.test(raw)) {
    return undefined;
  }
  const [left, top, width, height] = raw.split(",").map(Number);
  return { left, top, width, height };
}

export const actions = {
  start: async (event) => {
    const form = await event.request.formData();
    const option = readFormString(form, "option");
    const issueTitle = readFormString(form, "title");
    const issueBody = readFormString(form, "body");
    const version = readFormString(form, "version");
    if (!/^[0-2]$/.test(option)) {
      return fail(400, { problem: "Choose an option." });
    }
    if (version !== "" && !isValidUuid(version)) {
      return fail(400, { problem: "Pick a version of the design." });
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
        designVersionPublicId: version === "" ? undefined : version,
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
  comment: async (event) => {
    const form = await event.request.formData();
    const version = readFormString(form, "version");
    const viewport = DESIGN_VIEWPORTS.find(({ value }) => value === form.get("viewport"));
    const region = readRegion(form);
    const body = readFormString(form, "comment").trim();
    if (body === "") {
      return fail(400, { problem: "Write the comment." });
    }
    if (
      viewport === undefined ||
      region === undefined ||
      (version !== "" && !isValidUuid(version))
    ) {
      return fail(400, { problem: "Choose what to comment on." });
    }
    return act(event, "Commented.", (token, id) =>
      commentOnDesign(token, id, {
        version: version === "" ? null : version,
        viewport: viewport.value,
        region,
        body,
      }),
    );
  },
  uncomment: async (event) => {
    const comment = readFormString(await event.request.formData(), "comment");
    if (!isValidUuid(comment)) {
      return fail(400, { problem: "No such comment." });
    }
    return act(event, "Comment removed.", (token, id) => removeDesignComment(token, id, comment));
  },
  revise: async (event) => {
    const version = readFormString(await event.request.formData(), "version");
    if (!isValidUuid(version)) {
      return fail(400, { problem: "Choose a version to revise." });
    }
    return act(event, "The revision is in the queue.", (token, id) =>
      reviseDesign(token, id, version),
    );
  },
} satisfies Actions;
