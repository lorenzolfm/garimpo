import {
  checkPasskeyEnrollment,
  parseStepUpProof,
  readFormString,
  requireAuthenticatedSession,
} from "$lib/server/auth";
import { fileIssue, getFilingStatus, sentinelProblem } from "$lib/server/sentinel";
import { error, fail, redirect } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

function validFingerprint(value: string) {
  if (!/^[0-9a-f]{16}$/.test(value)) error(404, "Finding not found.");
  return value;
}

export const load: PageServerLoad = async ({ params, url, locals, depends }) => {
  const session = requireAuthenticatedSession(locals);
  const fingerprint = validFingerprint(params.fingerprint);
  depends("garimpo:sentinel-finding");
  const [statusResult, passkeyEnrollment] = await Promise.all([
    getFilingStatus(fingerprint, url.searchParams.get("action")).then(
      (value) => ({ ok: true as const, value }),
      (caught) => ({ ok: false as const, caught }),
    ),
    checkPasskeyEnrollment(session.token),
  ]);
  if (!statusResult.ok) {
    const { status, message } = sentinelProblem(statusResult.caught);
    error(status, message);
  }
  const { finding, filing, suggestion, investigation } = statusResult.value;
  return {
    pageTitle: finding.title,
    finding,
    filing,
    suggestion,
    investigation,
    passkeyEnrollment,
    totpEnabled: session.totpEnabled,
  };
};

export const actions = {
  default: async ({ locals, params, request }) => {
    const session = requireAuthenticatedSession(locals);
    const fingerprint = validFingerprint(params.fingerprint);
    const form = await request.formData();
    let stepUp: unknown = {
      kind: "password",
      password: readFormString(form, "password"),
      secondFactorKind: readFormString(form, "secondFactorKind"),
      secondFactorCode: readFormString(form, "secondFactorCode"),
    };
    if (form.has("assertion")) {
      try {
        stepUp = { kind: "passkey", assertion: JSON.parse(readFormString(form, "assertion")) };
      } catch {
        return fail(400, { problem: "Invalid passkey assertion." });
      }
    }
    const parsed = parseStepUpProof(stepUp);
    if (!parsed.ok) return fail(400, { problem: parsed.error });
    let id;
    try {
      id = await fileIssue(
        session.token,
        parsed.proof,
        fingerprint,
        readFormString(form, "suggestionDigest"),
      );
    } catch (caught) {
      const { status, message } = sentinelProblem(caught);
      return fail(status, { problem: message });
    }
    redirect(303, `/sentinel/${fingerprint}?action=${id}`);
  },
} satisfies Actions;
