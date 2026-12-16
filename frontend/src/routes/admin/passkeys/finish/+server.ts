import {
  ATTESTATION_OBJECT_BYTES_MAX,
  CHALLENGE_BYTES,
  CLIENT_DATA_BYTES_MAX,
  PASSKEY_NAME_MAX_CHARS,
  finishAddPasskey,
  isPlainObject,
  parseBase64UrlField,
  parseStepUpProof,
} from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { json } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

export const POST: RequestHandler = async ({ request, locals }) => {
  if (locals.session?.status !== "authenticated") {
    return json({ error: "Authentication required." }, { status: 401 });
  }

  let body: unknown;
  try {
    body = await request.json();
  } catch {
    return json({ error: "Invalid request payload." }, { status: 400 });
  }

  if (!isPlainObject(body)) {
    return json({ error: "Invalid request payload." }, { status: 400 });
  }

  const name = typeof body.name === "string" ? body.name.trim() : "";
  if (!name || name.includes("\0") || [...name].length > PASSKEY_NAME_MAX_CHARS) {
    return json(
      { error: `Passkey name must be 1 to ${PASSKEY_NAME_MAX_CHARS} characters.` },
      { status: 400 },
    );
  }

  if (!isPlainObject(body.registration)) {
    return json({ error: "Incomplete passkey registration data." }, { status: 400 });
  }

  const challenge = parseBase64UrlField(
    body.registration.challenge,
    "challenge",
    CHALLENGE_BYTES,
    CHALLENGE_BYTES,
  );
  if (!challenge.ok) {
    return json({ error: challenge.error }, { status: 400 });
  }

  const clientDataJson = parseBase64UrlField(
    body.registration.clientDataJson,
    "clientDataJson",
    CLIENT_DATA_BYTES_MAX,
  );
  if (!clientDataJson.ok) {
    return json({ error: clientDataJson.error }, { status: 400 });
  }

  const attestationObject = parseBase64UrlField(
    body.registration.attestationObject,
    "attestationObject",
    ATTESTATION_OBJECT_BYTES_MAX,
  );
  if (!attestationObject.ok) {
    return json({ error: attestationObject.error }, { status: 400 });
  }

  const parsedProof = parseStepUpProof(body.stepUp);
  if (!parsedProof.ok) {
    return json({ error: parsedProof.error }, { status: 400 });
  }

  try {
    await finishAddPasskey(locals.session.token, {
      name,
      challenge: challenge.bytes,
      clientDataJson: clientDataJson.bytes,
      attestationObject: attestationObject.bytes,
      proof: parsedProof.proof,
    });
    return json({ ok: true });
  } catch (caught) {
    const info = describeGrpcError(caught);
    return json({ error: info.message }, { status: grpcStatusToHttp(info.code) });
  }
};
