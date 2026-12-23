import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import { SNOOZE_LENGTHS } from "$lib/sentinel";
import {
  getSentinelStatus,
  listFindings,
  muteFinding,
  sentinelProblem,
  snoozeFinding,
  sweepNow,
} from "$lib/server/sentinel";
import { error, fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ url, locals }) => {
  requireAuthenticatedSession(locals);
  try {
    const [inbox, status] = await Promise.all([
      listFindings(url.searchParams),
      getSentinelStatus(),
    ]);
    return { ...inbox, status };
  } catch (caught) {
    const { status, message } = sentinelProblem(caught);
    error(status, message);
  }
};

export const actions = {
  mute: async ({ request, locals }) => {
    requireAuthenticatedSession(locals);
    const form = await request.formData();
    const fingerprint = readFormString(form, "fingerprint");
    const reason = readFormString(form, "reason").trim();
    if (!/^[0-9a-f]{16}$/.test(fingerprint)) {
      return fail(400, { problem: "Invalid finding fingerprint." });
    }
    if (!reason || [...reason].length > 256 || /\p{Cc}/u.test(reason)) {
      return fail(400, { problem: "Enter a single-line mute reason of 1 to 256 characters." });
    }
    try {
      await muteFinding(fingerprint, reason);
      return { muted: fingerprint };
    } catch (caught) {
      const { status, message } = sentinelProblem(caught);
      return fail(status, { problem: message });
    }
  },
  snooze: async ({ request, locals }) => {
    requireAuthenticatedSession(locals);
    const form = await request.formData();
    const fingerprint = readFormString(form, "fingerprint");
    const hours = Number(readFormString(form, "hours"));
    if (!/^[0-9a-f]{16}$/.test(fingerprint)) {
      return fail(400, { problem: "Invalid finding fingerprint." });
    }
    if (!SNOOZE_LENGTHS.some(([length]) => length === hours)) {
      return fail(400, { problem: "Choose how long to snooze the finding." });
    }
    try {
      await snoozeFinding(fingerprint, hours);
      return { snoozed: fingerprint };
    } catch (caught) {
      const { status, message } = sentinelProblem(caught);
      return fail(status, { problem: message });
    }
  },
  sweep: async ({ locals }) => {
    requireAuthenticatedSession(locals);
    try {
      return { plan: await sweepNow() };
    } catch (caught) {
      const { status, message } = sentinelProblem(caught);
      return fail(status, { problem: message });
    }
  },
} satisfies Actions;
