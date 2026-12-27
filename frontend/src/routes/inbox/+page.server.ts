import {
  GROUPING_COOKIE,
  INBOX_GRADES,
  inboxHref,
  labelIn,
  parseGrade,
  parseGrouping,
  parseInboxQuery,
  parseKind,
} from "$lib/inbox";
import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import { checkSources } from "$lib/server/checks";
import { listInbox, setInboxGrade } from "$lib/server/inbox";
import { loopsProblem } from "$lib/server/loops";
import { error, fail, redirect } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

const YEAR_SECONDS = 31_536_000;

export const load: PageServerLoad = async ({ locals, url, cookies, parent }) => {
  const { token } = requireAuthenticatedSession(locals);
  const query = parseInboxQuery(url.searchParams);
  const grouping = parseGrouping(cookies.get(GROUPING_COOKIE)) ?? "goal";
  try {
    const [inbox, { inboxSummary }] = await Promise.all([
      listInbox(token, query, grouping),
      parent(),
    ]);
    return { query, grouping, now: Date.now(), ...inbox, summary: inboxSummary };
  } catch (caught) {
    const { status, message } = loopsProblem(caught);
    error(status, message);
  }
};

export const actions: Actions = {
  check: async ({ locals }) => {
    const { token } = requireAuthenticatedSession(locals);
    return { checked: await checkSources(token) };
  },
  group: async ({ locals, request, url, cookies }) => {
    requireAuthenticatedSession(locals);
    const grouping = parseGrouping(readFormString(await request.formData(), "by"));
    if (grouping === null) {
      return fail(400, { error: "Group by goal or by project." });
    }
    cookies.set(GROUPING_COOKIE, grouping, {
      path: "/inbox",
      httpOnly: true,
      sameSite: "lax",
      secure: url.protocol === "https:",
      maxAge: YEAR_SECONDS,
    });
    redirect(303, inboxHref(parseInboxQuery(url.searchParams)));
  },
  grade: async ({ locals, request }) => {
    const { token } = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const kind = parseKind(readFormString(form, "kind"));
    const id = readFormString(form, "id");
    const asked = readFormString(form, "grade");
    const chosen = parseGrade(asked);
    if (kind === null || id === "" || (chosen === null && asked !== "rules")) {
      return fail(400, { error: "Choose one of the four grades, or the rules." });
    }
    try {
      const { grade, reason } = await setInboxGrade(token, { kind, id }, chosen);
      return { regraded: `The grade is now ${labelIn(INBOX_GRADES, grade)}. ${reason}` };
    } catch (caught) {
      const { status, message } = loopsProblem(caught);
      return fail(status, { error: message });
    }
  },
};
