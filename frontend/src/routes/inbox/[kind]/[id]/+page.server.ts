import { DESIGN_VIEWPORTS, type DesignRegionView } from "$lib/design-canvas";
import { VERDICTS, parsePlanEdit } from "$lib/fix-check";
import { itemHref, parseKind } from "$lib/inbox";
import { ARCHIVE_NOTE_MAX_LENGTH, ARCHIVE_REASONS } from "$lib/inbox-item";
import { SUGGESTION_OUTCOMES } from "$lib/loops";
import { isValidUuid } from "$lib/observability";
import { SNOOZE_LENGTHS } from "$lib/sentinel";
import {
  checkPasskeyEnrollment,
  parseStepUpProof,
  readFormString,
  requireAuthenticatedSession,
  verifyStepUp,
} from "$lib/server/auth";
import {
  answerFixIssue,
  archiveInboxItem,
  checkFixNow,
  getInboxItem,
  overruleFix,
  setInboxHeart,
  snoozeInboxItem,
  startInboxItem,
  unmuteInboxItem,
  type ItemRef,
} from "$lib/server/inbox";
import {
  commentOnDesign,
  getSuggestion,
  loopsProblem,
  reflectSuggestion,
  removeDesignComment,
  reviseDesign,
} from "$lib/server/loops";
import { hasFilingFailed, sentinelProblem } from "$lib/server/sentinel";
import { error, fail, redirect } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

const IDS: Record<ItemRef["kind"], (id: string) => boolean> = {
  finding: (id) => /^[0-9a-f]{16}$/.test(id),
  insight: (id) => /^[1-9]\d{0,18}$/.test(id),
  suggestion: isValidUuid,
};

function readItem(params: { kind: string; id: string }): ItemRef {
  const kind = parseKind(params.kind);
  if (kind === null || !IDS[kind](params.id)) {
    error(404, "No such item.");
  }
  return { kind, id: params.id };
}

async function hasFailedFiling({ kind, id }: ItemRef, action: string | null): Promise<boolean> {
  if (kind !== "finding" || action === null) {
    return false;
  }
  try {
    return await hasFilingFailed(id, action);
  } catch (caught) {
    console.error("Reading the state of a filing failed:", caught);
    return false;
  }
}

async function loadItem(token: string, ref: ItemRef, action: string | null) {
  try {
    const [item, suggestion, hasFailed, passkeyEnrollment] = await Promise.all([
      getInboxItem(token, ref),
      ref.kind === "suggestion" ? getSuggestion(token, ref.id) : null,
      hasFailedFiling(ref, action),
      ref.kind === "finding" ? checkPasskeyEnrollment(token) : null,
    ]);
    return { item, suggestion, hasFailed, passkeyEnrollment };
  } catch (caught) {
    const { status, message } = loopsProblem(caught);
    error(status, message);
  }
}

export const load: PageServerLoad = async ({ depends, locals, params, url }) => {
  const { token, totpEnabled } = requireAuthenticatedSession(locals);
  const ref = readItem(params);
  depends("garimpo:inbox-item", "garimpo:suggestion");
  const loaded = await loadItem(token, ref, url.searchParams.get("action"));
  if (loaded.item.coveringFinding !== null) {
    redirect(307, itemHref({ kind: "finding", id: loaded.item.coveringFinding }));
  }
  return { ...loaded, totpEnabled, pageTitle: loaded.item.member.title, now: Date.now() };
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
    const problem = loopsProblem(caught);
    return fail(problem.status, { problem: problem.message });
  }
}

type SuggestionWrite = (token: string, id: string) => Promise<unknown>;

function onSuggestion(write: SuggestionWrite) {
  return (token: string, { kind, id }: ItemRef) => {
    if (kind !== "suggestion") {
      error(404, "Only a suggestion has this.");
    }
    return write(token, id);
  };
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

function readStart(form: FormData) {
  const option = readFormString(form, "option");
  const version = readFormString(form, "version");
  const digest = readFormString(form, "digest");
  const title = readFormString(form, "title");
  const body = readFormString(form, "body").replaceAll("\r\n", "\n");
  if (!/^\d$/.test(option)) {
    return "Choose a solution.";
  }
  if (version !== "" && !isValidUuid(version)) {
    return "Pick a version of the design.";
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
    digest: digest || null,
    designVersion: version || null,
  };
}

function readStepUp(form: FormData) {
  if (!form.has("assertion")) {
    return parseStepUpProof({
      kind: "password",
      password: readFormString(form, "password"),
      secondFactorKind: readFormString(form, "secondFactorKind"),
      secondFactorCode: readFormString(form, "secondFactorCode"),
    });
  }
  try {
    const assertion: unknown = JSON.parse(readFormString(form, "assertion"));
    return parseStepUpProof({ kind: "passkey", assertion });
  } catch {
    return { ok: false as const, error: "Invalid passkey assertion." };
  }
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
    if (item.kind !== "finding") {
      return act(event, ANSWERED[answer], (token) => answerFixIssue(token, item, answer));
    }
    const { token } = requireAuthenticatedSession(event.locals);
    const stepUp = readStepUp(form);
    if (!stepUp.ok) {
      return fail(400, { problem: stepUp.error });
    }
    try {
      await verifyStepUp(token, stepUp.proof);
      await answerFixIssue(token, item, answer);
    } catch (caught) {
      const { status, message } = sentinelProblem(caught);
      return fail(status, { problem: message });
    }
    redirect(303, itemHref(item));
  },
  start: async (event) => {
    const form = await event.request.formData();
    const start = readStart(form);
    if (typeof start === "string") {
      return fail(400, { problem: start });
    }
    const item = readItem(event.params);
    if (item.kind !== "finding") {
      return act(event, "Started. The issue is filed.", (token) =>
        startInboxItem(token, item, start),
      );
    }
    const { token } = requireAuthenticatedSession(event.locals);
    const stepUp = readStepUp(form);
    if (!stepUp.ok) {
      return fail(400, { problem: stepUp.error });
    }
    let actionId: string | null;
    try {
      await verifyStepUp(token, stepUp.proof);
      ({ actionId } = await startInboxItem(token, item, start));
    } catch (caught) {
      const { status, message } = sentinelProblem(caught);
      return fail(status, { problem: message });
    }
    redirect(303, `/inbox/finding/${item.id}?action=${actionId ?? ""}`);
  },
  archive: async (event) => {
    const form = await event.request.formData();
    const reason = ARCHIVE_REASONS.find(({ id }) => id === readFormString(form, "reason"));
    const note = readFormString(form, "note").trim();
    if (reason === undefined) {
      return fail(400, { problem: "Say why, so garimpo learns from it." });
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
  unmute: (event) =>
    act(event, "Unmuted. It is held until the next sweep decides.", (token, item) =>
      unmuteInboxItem(token, item),
    ),
  reflect: async (event) => {
    const form = await event.request.formData();
    const outcome = SUGGESTION_OUTCOMES.find(({ id }) => id === readFormString(form, "outcome"));
    if (outcome === undefined) {
      return fail(400, { problem: "Choose whether it worked." });
    }
    return act(
      event,
      "Recorded. The loop reads this before it runs again.",
      onSuggestion((token, id) =>
        reflectSuggestion(token, id, outcome.id, readFormString(form, "note")),
      ),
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
    return act(
      event,
      "Commented.",
      onSuggestion((token, id) =>
        commentOnDesign(token, id, {
          version: version === "" ? null : version,
          viewport: viewport.value,
          region,
          body,
        }),
      ),
    );
  },
  uncomment: async (event) => {
    const comment = readFormString(await event.request.formData(), "comment");
    if (!isValidUuid(comment)) {
      return fail(400, { problem: "No such comment." });
    }
    return act(
      event,
      "Comment removed.",
      onSuggestion((token, id) => removeDesignComment(token, id, comment)),
    );
  },
  revise: async (event) => {
    const version = readFormString(await event.request.formData(), "version");
    if (!isValidUuid(version)) {
      return fail(400, { problem: "Choose a version to revise." });
    }
    return act(
      event,
      "The revision is in the queue.",
      onSuggestion((token, id) => reviseDesign(token, id, version)),
    );
  },
} satisfies Actions;
