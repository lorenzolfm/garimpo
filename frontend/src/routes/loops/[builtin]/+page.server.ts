import {
  INBOX_GRADES,
  INBOX_KINDS,
  parseInboxQuery,
  type InboxGradeName,
  type InboxKindName,
} from "$lib/inbox";
import { BUILTIN_LOOPS, isBuiltinLoopSlug, type BuiltinLoopSlug } from "$lib/loops-home";
import { readFormString, requireAuthenticatedSession } from "$lib/server/auth";
import { parseId } from "$lib/server/ci";
import { listInbox, listSourceChecks, setInboxGrade } from "$lib/server/inbox";
import { loopsProblem } from "$lib/server/loops";
import {
  decideChange,
  getLearning,
  getSentinelStatus,
  sentinelProblem,
  type SentinelDecision,
} from "$lib/server/sentinel";
import { error, fail, type RequestEvent } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

type Part<T> = { data: T; problem: null } | { data: null; problem: string };

export type ReliabilityTab = "items" | "sweeps" | "learning";
export type CiSpeedTab = "items" | "checks";
export type BuiltinTab = ReliabilityTab | CiSpeedTab;

const GRADE_SET = new Set<string>(INBOX_GRADES.map((g) => g.id));
const KIND_SET = new Set<string>(INBOX_KINDS.map((k) => k.id));

async function part<T>(
  reading: Promise<T>,
  problemOf: (caught: unknown) => { message: string },
): Promise<Part<T>> {
  try {
    return { data: await reading, problem: null };
  } catch (caught) {
    console.error("Reading a part of the built-in loop page failed:", caught);
    return { data: null, problem: problemOf(caught).message };
  }
}

function parseTab(builtin: BuiltinLoopSlug, raw: string | null): BuiltinTab {
  const value = raw?.trim().toLowerCase() ?? "";
  if (builtin === "reliability") {
    if (value === "sweeps" || value === "learning") {
      return value;
    }
    return "items";
  }
  if (value === "checks") {
    return "checks";
  }
  return "items";
}

export const load: PageServerLoad = async ({ locals, params, url }) => {
  if (!isBuiltinLoopSlug(params.builtin)) {
    error(404, "Unknown built-in loop");
  }
  const { token } = requireAuthenticatedSession(locals);
  const builtin = BUILTIN_LOOPS[params.builtin];
  const tab = parseTab(builtin.slug, url.searchParams.get("tab"));
  const parsed = parseInboxQuery(url.searchParams);
  const query = { ...parsed, kind: builtin.kindFilter };

  const [inbox, checks, status, learning] = await Promise.all([
    part(listInbox(token, query, "project"), loopsProblem),
    part(listSourceChecks(token), loopsProblem),
    builtin.slug === "reliability"
      ? part(getSentinelStatus(), sentinelProblem)
      : Promise.resolve(null),
    builtin.slug === "reliability" ? part(getLearning(), sentinelProblem) : Promise.resolve(null),
  ]);

  const pageTitle = query.project ? `${builtin.name} · ${query.project}` : builtin.name;

  return {
    builtin,
    tab,
    query,
    inbox,
    checks,
    status,
    learning,
    pageTitle,
    now: Date.now(),
  };
};

async function decide({ request, locals }: RequestEvent, decision: SentinelDecision) {
  requireAuthenticatedSession(locals);
  const form = await request.formData();
  const id = parseId(readFormString(form, "id"));
  const digest = readFormString(form, "digest");
  if (id === null || !/^[0-9a-f]{64}$/.test(digest)) {
    return fail(400, { problem: "Invalid change." });
  }
  try {
    const { title, status } = await decideChange(id, decision, digest);
    return { decided: { title, status } };
  } catch (caught) {
    const { status, message } = sentinelProblem(caught);
    return fail(status, { problem: message });
  }
}

export const actions = {
  accept: (event) => decide(event, "accept"),
  reject: (event) => decide(event, "reject"),
  revert: (event) => decide(event, "revert"),
  grade: async ({ request, locals }) => {
    const { token } = requireAuthenticatedSession(locals);
    const form = await request.formData();
    const kind = readFormString(form, "kind");
    const id = readFormString(form, "id").trim();
    const rawGrade = readFormString(form, "grade").trim();
    if (!KIND_SET.has(kind) || !id) {
      return fail(400, { problem: "Invalid item." });
    }
    const grade =
      rawGrade === "" ? null : GRADE_SET.has(rawGrade) ? (rawGrade as InboxGradeName) : null;
    if (rawGrade !== "" && grade === null) {
      return fail(400, { problem: "Invalid grade." });
    }
    try {
      await setInboxGrade(token, { kind: kind as InboxKindName, id }, grade);
      return { graded: true };
    } catch (caught) {
      const { status, message } = loopsProblem(caught);
      return fail(status, { problem: message });
    }
  },
} satisfies Actions;
