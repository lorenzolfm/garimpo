import { parseDismissal } from "$lib/analyses";
import { isValidUuid } from "$lib/observability";
import { dismissAnalystInsight, fileAnalystInsight, getAnalystInsight } from "$lib/server/analyses";
import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import { observabilityProblem } from "$lib/server/observability";
import { error, fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

const NOT_FOUND = "No such insight in this project.";

export const load: PageServerLoad = async ({ depends, locals, params }) => {
  const { token } = requireAuthenticatedSession(locals);
  if (!isValidUuid(params.id)) {
    error(404, NOT_FOUND);
  }
  depends("garimpo:analyst-insight");
  let detail;
  try {
    detail = await getAnalystInsight(token, params.id);
  } catch (caught) {
    const { status, message } = observabilityProblem(caught);
    error(status, message);
  }
  if (detail.projectSlug !== params.slug) {
    error(404, NOT_FOUND);
  }
  return { detail, pageTitle: detail.insight.title };
};

async function act(
  { locals, params }: { locals: App.Locals; params: { id: string } },
  write: (token: string, id: string) => Promise<string>,
) {
  const { token } = requireAuthenticatedSession(locals);
  if (!isValidUuid(params.id)) {
    error(404, NOT_FOUND);
  }
  try {
    return { message: await write(token, params.id) };
  } catch (caught) {
    const problem = observabilityProblem(caught);
    return fail(problem.status, { problem: problem.message });
  }
}

export const actions = {
  file: async (event) => {
    const form = await event.request.formData();
    const option = readFormString(form, "option");
    const title = readFormString(form, "title");
    const body = readFormString(form, "body");
    if (!/^[0-2]?$/.test(option)) {
      return fail(400, { problem: "Choose an option." });
    }
    if (title.trim() === "" || body.trim() === "") {
      return fail(400, { problem: "The issue needs a title and a text." });
    }
    return act(event, async (token, id) => {
      const issue = { option: option === "" ? null : Number(option), title, body };
      const { issueNumber } = await fileAnalystInsight(token, id, issue);
      return `Filed as issue #${issueNumber}.`;
    });
  },
  dismiss: async (event) => {
    const form = await event.request.formData();
    const dismissal = parseDismissal(readFormString(form, "dismissal"));
    if (dismissal === null) {
      return fail(400, { problem: "Say why, so the next analysis learns from it." });
    }
    return act(event, async (token, id) => {
      await dismissAnalystInsight(token, id, dismissal, readFormString(form, "note"));
      return "Dismissed. The next analysis reads why.";
    });
  },
} satisfies Actions;
