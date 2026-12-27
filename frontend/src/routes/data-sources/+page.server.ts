import {
  baseUrlProblem,
  isValidDataSourceName,
  isValidDataSourceToken,
  type ConnectFormValues,
  type DataSourceProblemTarget,
} from "$lib/data-sources";
import { isValidUuid } from "$lib/observability";
import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import {
  checkDataSource,
  connectDataSource,
  dataSourcesProblem,
  disconnectDataSource,
  listDataSources,
  updateDataSource,
} from "$lib/server/data-sources";
import { error, fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

const NAME_PROBLEM =
  "Name must be 1..=64 lowercase letters, digits, or '-', starting and ending with a letter or " +
  "digit.";
const TOKEN_PROBLEM = "Paste the token of a Grafana service account.";
const UNKNOWN_SOURCE = "Unknown data source.";

export const load: PageServerLoad = async ({ locals }) => {
  const session = requireAuthenticatedSession(locals);
  try {
    return { sources: await listDataSources(session.token) };
  } catch (caught) {
    const { status, message } = dataSourcesProblem(caught);
    error(status, message);
  }
};

export const actions = {
  connect: async ({ request, locals }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const values: ConnectFormValues = {
      name: readFormString(form, "name").trim(),
      baseUrl: readFormString(form, "baseUrl").trim(),
      transport: readFormString(form, "transport"),
    };
    const token = readFormString(form, "token").trim();
    const allowPlainHttp = values.transport === "private-http";
    const problem =
      (isValidDataSourceName(values.name) ? null : NAME_PROBLEM) ??
      baseUrlProblem(values.baseUrl, allowPlainHttp) ??
      (isValidDataSourceToken(token) ? null : TOKEN_PROBLEM);
    if (problem !== null) {
      return fail(400, { connectProblem: problem, values });
    }
    try {
      const { name, baseUrl } = values;
      const source = await connectDataSource(session.token, {
        name,
        baseUrl,
        token,
        allowPlainHttp,
      });
      return { message: `Connected ${source.name}. It has ${source.feeds.length} usable feeds.` };
    } catch (caught) {
      const { status, message } = dataSourcesProblem(caught);
      return fail(status, { connectProblem: message, values });
    }
  },

  check: async ({ request, locals }) => {
    const session = requireAuthenticatedSession(locals);
    const publicId = readFormString(await request.formData(), "publicId");
    if (!isValidUuid(publicId)) {
      return fail(400, { problem: UNKNOWN_SOURCE, problemTarget: null });
    }
    try {
      const { source, failure } = await checkDataSource(session.token, publicId);
      // A failed check is saved too. Only a successful action reloads the page's data.
      return failure === null
        ? { message: `${source.name} is healthy.` }
        : { problem: `${source.name}: ${failure}.`, problemTarget: null };
    } catch (caught) {
      const { status, message } = dataSourcesProblem(caught);
      return fail(status, { problem: message, problemTarget: null });
    }
  },

  update: async ({ request, locals }) => {
    const session = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const publicId = readFormString(form, "publicId");
    const name = readFormString(form, "name").trim();
    const token = readFormString(form, "token").trim();
    const enabled = readFormString(form, "enabled");
    const intent = readFormString(form, "intent");
    if (
      !isValidUuid(publicId) ||
      (enabled !== "true" && enabled !== "false") ||
      (intent !== "" && intent !== "edit" && intent !== "pause") ||
      (intent === "pause" && token.length > 0)
    ) {
      return fail(400, { problem: UNKNOWN_SOURCE, problemTarget: null });
    }
    const problemTarget: DataSourceProblemTarget | null =
      intent === "pause" ? null : { kind: "edit", publicId };
    if (!isValidDataSourceName(name)) {
      return fail(400, { problem: NAME_PROBLEM, problemTarget });
    }
    if (token.length > 0 && !isValidDataSourceToken(token)) {
      return fail(400, { problem: TOKEN_PROBLEM, problemTarget });
    }
    try {
      const source = await updateDataSource(session.token, {
        publicId,
        name,
        enabled: enabled === "true",
        token: token.length > 0 ? token : undefined,
      });
      const what = token.length > 0 ? "Replaced the token of" : "Saved";
      return { message: `${what} ${source.name}.` };
    } catch (caught) {
      const { status, message } = dataSourcesProblem(caught);
      return fail(status, { problem: message, problemTarget });
    }
  },

  disconnect: async ({ request, locals }) => {
    const session = requireAuthenticatedSession(locals);
    const publicId = readFormString(await request.formData(), "publicId");
    if (!isValidUuid(publicId)) {
      return fail(400, { problem: UNKNOWN_SOURCE, problemTarget: null });
    }
    try {
      await disconnectDataSource(session.token, publicId);
      return { message: "Disconnected. garimpo no longer holds its token." };
    } catch (caught) {
      const { status, message } = dataSourcesProblem(caught);
      const problemTarget: DataSourceProblemTarget = { kind: "disconnect", publicId };
      return fail(status, { problem: message, problemTarget });
    }
  },
} satisfies Actions;
