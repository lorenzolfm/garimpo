import { inboxProblem } from "$lib/server/inbox";
import { VERDICTS, parsePlanEdit } from "$lib/fix-check";
import { parseKind } from "$lib/inbox";
import { ARCHIVE_NOTE_MAX_LENGTH, ARCHIVE_REASONS } from "$lib/inbox-item";
import { SNOOZE_LENGTHS } from "$lib/inbox-item";
import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import {
  answerFixIssue,
  archiveInboxItem,
  checkFixNow,
  getInboxItem,
  overruleFix,
  setInboxHeart,
  snoozeInboxItem,
  startInboxItem,
  type ItemRef,
} from "$lib/server/inbox";
import { error, fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

const IDS: Record<ItemRef["kind"], (id: string) => boolean> = {
  insight: (id) => /^[1-9]\d{0,18}$/.test(id),
};

function readItem(params: { kind: string; id: string }): ItemRef {
  const kind = parseKind(params.kind);
  if (kind === null || !IDS[kind](params.id)) {
    error(404, "No such item.");
  }
  return { kind, id: params.id };
}

async function loadItem(token: string, ref: ItemRef) {
  try {
    return { item: await getInboxItem(token, ref) };
  } catch (caught) {
    const { status, message } = inboxProblem(caught);
    error(status, message);
  }
}

export const load: PageServerLoad = async ({ depends, locals, params }) => {
  const { token } = requireAuthenticatedSession(locals);
  const ref = readItem(params);
  depends("garimpo:inbox-item");
  const loaded = await loadItem(token, ref);
  return { ...loaded, pageTitle: loaded.item.member.title, now: Date.now() };
};

async function act(
  { locals, params }: { locals: App.Locals; params: { kind: string; id: string } },
  message: string,
  write: (token: string, item: ItemRef) => Promise<unknown>,
) {
  const { token } = requireAuthenticatedSession(locals);
  const item = readItem(params);
  try {
    await write(token, item);
    return { message };
  } catch (caught) {
    const problem = inboxProblem(caught);
    return fail(problem.status, { problem: problem.message });
  }
}

function readStart(form: FormData) {
  const option = readFormString(form, "option");
  const title = readFormString(form, "title");
  const body = readFormString(form, "body").replaceAll("\r\n", "\n");
  if (!/^\d$/.test(option)) {
    return "Choose a solution.";
  }
  const hasText = form.has("title") || form.has("body");
  if (hasText && (title.trim() === "" || body.trim() === "")) {
    return "The issue needs a title and a text.";
  }
  const planText = readFormString(form, "plan");
  const plan = planText === "" ? null : parsePlanEdit(planText);
  if (planText !== "" && plan === null) {
    return "The checks can't be read. Each one needs a name, a query and a number.";
  }
  return {
    plan,
    option: Number(option),
    solutionTitle: readFormString(form, "solution"),
    text: hasText ? { title, body } : null,
  };
}

const ANSWERED = { comment: "The result is on the issue.", reopen: "The issue is open again." };

export const actions = {
  checkNow: (event) =>
    act(event, "garimpo checks it in a minute or two.", (token, item) => checkFixNow(token, item)),
  overrule: async (event) => {
    const form = await event.request.formData();
    const verdict = VERDICTS.find(({ id }) => id === readFormString(form, "verdict"));
    if (verdict === undefined) {
      return fail(400, { problem: "Choose a verdict." });
    }
    return act(event, `The verdict is now: ${verdict.label}.`, (token, item) =>
      overruleFix(token, item, verdict.id),
    );
  },
  answerFix: async (event) => {
    const form = await event.request.formData();
    const answer = readFormString(form, "answer");
    if (answer !== "comment" && answer !== "reopen") {
      return fail(400, { problem: "Choose what to do on GitHub." });
    }
    const item = readItem(event.params);
    return act(event, ANSWERED[answer], (token) => answerFixIssue(token, item, answer));
  },
  start: async (event) => {
    const form = await event.request.formData();
    const start = readStart(form);
    if (typeof start === "string") {
      return fail(400, { problem: start });
    }
    const item = readItem(event.params);
    return act(event, "Started. The issue is filed.", (token) =>
      startInboxItem(token, item, start),
    );
  },
  archive: async (event) => {
    const form = await event.request.formData();
    const reason = ARCHIVE_REASONS.find(({ id }) => id === readFormString(form, "reason"));
    const note = readFormString(form, "note").trim();
    if (reason === undefined) {
      return fail(400, { problem: "Choose an archive reason." });
    }
    if (note.length > ARCHIVE_NOTE_MAX_LENGTH) {
      return fail(400, { problem: "The note is too long." });
    }
    return act(event, `Archived: ${reason.label.toLowerCase()}.`, (token, item) =>
      archiveInboxItem(token, item, reason.id, note),
    );
  },
  heart: async (event) => {
    const isHearted = readFormString(await event.request.formData(), "hearted") === "1";
    return act(
      event,
      isHearted ? "Marked as useful." : "No longer marked as useful.",
      (token, item) => setInboxHeart(token, item, isHearted),
    );
  },
  snooze: async (event) => {
    const asked = readFormString(await event.request.formData(), "hours");
    const length = SNOOZE_LENGTHS.find(([hours]) => String(hours) === asked);
    if (length === undefined) {
      return fail(400, { problem: "Choose how long to snooze it." });
    }
    return act(event, `Snoozed for ${length[1]}.`, (token, item) =>
      snoozeInboxItem(token, item, length[0]),
    );
  },
};
