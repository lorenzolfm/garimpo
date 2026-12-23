import { isValidProjectSlug } from "$lib/fuzz";
import { isValidUuid } from "$lib/observability";
import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import {
  getLoop,
  getProjectLoops,
  loopsProblem,
  readSettings,
  runLoop,
  setLoopPaused,
  updateLoop,
} from "$lib/server/loops";
import { error, fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ depends, locals, params }) => {
  const { token } = requireAuthenticatedSession(locals);
  if (!isValidUuid(params.loop) || !isValidProjectSlug(params.slug)) {
    error(404, "No such loop.");
  }
  depends("garimpo:loop");
  let found: Awaited<ReturnType<typeof getLoop>>;
  let project: Awaited<ReturnType<typeof getProjectLoops>>;
  try {
    [found, project] = await Promise.all([
      getLoop(token, params.loop),
      getProjectLoops(token, params.slug),
    ]);
  } catch (caught) {
    const { status, message } = loopsProblem(caught);
    error(status, message);
  }
  if (found.projectSlug !== params.slug) {
    error(404, "No such loop.");
  }
  const slug = found.loop.settings.template;
  const template = project.templates.find((candidate) => candidate.slug === slug) ?? null;
  return { ...found, template };
};

async function act(
  { locals, params }: { locals: App.Locals; params: { loop: string } },
  message: string,
  write: (token: string, loop: string) => Promise<void>,
) {
  const { token } = requireAuthenticatedSession(locals);
  if (!isValidUuid(params.loop)) {
    error(404, "No such loop.");
  }
  try {
    await write(token, params.loop);
    return { message };
  } catch (caught) {
    const problem = loopsProblem(caught);
    return fail(problem.status, { problem: problem.message });
  }
}

export const actions = {
  run: (event) => act(event, "The run is in the queue.", runLoop),
  pause: async (event) => {
    const paused = readFormString(await event.request.formData(), "paused") === "true";
    const message = paused ? "Paused. An open run was cancelled." : "Resumed.";
    return act(event, message, (token, loop) => setLoopPaused(token, loop, paused));
  },
  save: async (event) => {
    const settings = readSettings(await event.request.formData());
    if (typeof settings === "string") {
      return fail(400, { problem: settings });
    }
    return act(event, "Saved.", (token, loop) => updateLoop(token, loop, settings));
  },
} satisfies Actions;
