import { isValidProjectSlug } from "$lib/fuzz";
import { chosenTemplate } from "$lib/loops";
import { isValidUuid } from "$lib/observability";
import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import {
  addContextItem,
  createLoop,
  getProjectLoops,
  loopsProblem,
  readContext,
  readSettings,
  removeContextItem,
  updateContextItem,
} from "$lib/server/loops";
import { error, fail, redirect } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ locals, params, url }) => {
  const { token } = requireAuthenticatedSession(locals);
  if (!isValidProjectSlug(params.slug)) {
    error(404, "No such project.");
  }
  try {
    const found = await getProjectLoops(token, params.slug);
    return {
      ...found,
      chosen: chosenTemplate(found.templates, url.searchParams),
      isChoosing: url.searchParams.has("template"),
    };
  } catch (caught) {
    const { status, message } = loopsProblem(caught);
    error(status, message);
  }
};

function failed(caught: unknown) {
  const { status, message } = loopsProblem(caught);
  return fail(status, { problem: message });
}

export const actions = {
  create: async ({ locals, params, request }) => {
    const { token } = requireAuthenticatedSession(locals);
    if (!isValidProjectSlug(params.slug)) {
      error(404, "No such project.");
    }
    const settings = readSettings(await request.formData());
    if (typeof settings === "string") {
      return fail(400, { problem: settings });
    }
    let created: string;
    try {
      const { projectPublicId } = await getProjectLoops(token, params.slug);
      created = await createLoop(token, projectPublicId, settings);
    } catch (caught) {
      return failed(caught);
    }
    redirect(303, `/projects/${params.slug}/loops/${created}`);
  },
  add: async ({ locals, params, request }) => {
    const { token } = requireAuthenticatedSession(locals);
    if (!isValidProjectSlug(params.slug)) {
      error(404, "No such project.");
    }
    const item = readContext(await request.formData());
    if (typeof item === "string") {
      return fail(400, { problem: item });
    }
    try {
      const { projectPublicId } = await getProjectLoops(token, params.slug);
      await addContextItem(token, projectPublicId, item);
      return { message: `Added ${item.title}.` };
    } catch (caught) {
      return failed(caught);
    }
  },
  edit: async ({ locals, params, request }) => {
    const { token } = requireAuthenticatedSession(locals);
    if (!isValidProjectSlug(params.slug)) {
      error(404, "No such project.");
    }
    const form = await request.formData();
    const id = readFormString(form, "id");
    if (!isValidUuid(id)) {
      return fail(400, { problem: "No such context." });
    }
    const item = readContext(form);
    if (typeof item === "string") {
      return fail(400, { problem: item });
    }
    try {
      await updateContextItem(token, id, item);
      return { message: `Saved ${item.title}.` };
    } catch (caught) {
      return failed(caught);
    }
  },
  remove: async ({ locals, request }) => {
    const { token } = requireAuthenticatedSession(locals);
    const id = readFormString(await request.formData(), "id");
    if (!isValidUuid(id)) {
      return fail(400, { problem: "No such context." });
    }
    try {
      await removeContextItem(token, id);
      return { message: "Removed." };
    } catch (caught) {
      return failed(caught);
    }
  },
} satisfies Actions;
