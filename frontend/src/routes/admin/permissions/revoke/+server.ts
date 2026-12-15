import {
  formatPermissionActionError,
  isPermissionedAdminMethod,
  parseAdminPublicId,
} from "$lib/permissions";
import { isPlainObject, parseStepUpProof, revokePermission } from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { json } from "@sveltejs/kit";
import type { RequestHandler } from "./$types";

export const POST: RequestHandler = async ({ request, locals }) => {
  if (!locals.session) {
    return json({ error: "Authentication required." }, { status: 401 });
  }
  if (locals.session.status !== "authenticated") {
    return json({ error: "Password change required." }, { status: 403 });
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

  const publicId = parseAdminPublicId(body.publicId);
  if (publicId === null) {
    return json({ error: "Enter a valid target admin public ID (UUIDv7)." }, { status: 400 });
  }

  if (!isPermissionedAdminMethod(body.method)) {
    return json({ error: "Select a valid permissioned RPC method." }, { status: 400 });
  }

  const parsedProof = parseStepUpProof(body.stepUp);
  if (!parsedProof.ok) {
    return json({ error: parsedProof.error }, { status: 400 });
  }

  try {
    await revokePermission(locals.session.token, publicId, body.method, parsedProof.proof);
    return json({ ok: true });
  } catch (caught) {
    const info = describeGrpcError(caught);
    const formatted = formatPermissionActionError("revoke", info.message, info.isPermissionDenied);
    return json(
      {
        error: formatted.message,
        requiredPermission: formatted.requiredPermission,
      },
      { status: grpcStatusToHttp(info.code) },
    );
  }
};
