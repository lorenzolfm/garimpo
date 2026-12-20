import { ADMIN_ERROR_FORBIDDEN, parseAdminPublicId, type AdminPublicId } from "$lib/permissions";
import {
  LIST_PERMISSIONS_METHOD,
  MUST_CHANGE_PASSWORD_MESSAGE,
  checkPasskeyEnrollment,
  listPermissions,
  requireAuthenticatedSession,
  type PermissionSummary,
} from "$lib/server/auth";
import { describeGrpcError } from "$lib/server/grpc";
import { redirect } from "@sveltejs/kit";
import type { PageServerLoad } from "./$types";

export type PermissionsLoadResult =
  | { status: "ok"; items: PermissionSummary[]; truncated: boolean }
  | { status: "forbidden"; requiredPermission: string; message: string }
  | { status: "not_found"; message: string }
  | { status: "error"; message: string };

async function loadTargetPermissions(
  token: string,
  targetPublicId: AdminPublicId,
): Promise<PermissionsLoadResult> {
  try {
    const result = await listPermissions(token, targetPublicId);
    return { status: "ok", items: result.items, truncated: result.truncated };
  } catch (caught) {
    const info = describeGrpcError(caught);
    if (info.isUnauthenticated) {
      redirect(303, "/login");
    }
    if (info.isPermissionDenied && info.rawMessage === MUST_CHANGE_PASSWORD_MESSAGE) {
      redirect(303, "/admin/password");
    }
    if (info.isPermissionDenied && info.rawMessage === ADMIN_ERROR_FORBIDDEN) {
      return {
        status: "forbidden",
        requiredPermission: LIST_PERMISSIONS_METHOD,
        message: info.message,
      };
    }
    if (info.isNotFound) {
      return {
        status: "not_found",
        message: "No admin account was found with that public ID.",
      };
    }
    return {
      status: "error",
      message: info.message,
    };
  }
}

export const load: PageServerLoad = async ({ locals, url }) => {
  const { token, publicId: selfPublicId, totpEnabled } = requireAuthenticatedSession(locals);
  const requestedAdmin = url.searchParams.get("admin")?.trim() ?? "";
  const rawTarget = requestedAdmin || selfPublicId;
  const parsedTarget = parseAdminPublicId(rawTarget);

  if (parsedTarget === null) {
    const passkeyEnrollment = await checkPasskeyEnrollment(token);
    return {
      selfPublicId,
      totpEnabled,
      targetPublicId: rawTarget,
      targetValid: false,
      isSelf: false,
      passkeyEnrollment,
      permissions: {
        status: "error",
        message: "Enter a valid admin public ID (UUIDv7).",
      } satisfies PermissionsLoadResult,
    };
  }

  const isSelf = parsedTarget === selfPublicId.toLowerCase();

  const [permissions, passkeyEnrollment] = await Promise.all([
    loadTargetPermissions(token, parsedTarget),
    checkPasskeyEnrollment(token),
  ]);

  return {
    selfPublicId,
    totpEnabled,
    targetPublicId: parsedTarget,
    targetValid: true,
    isSelf,
    passkeyEnrollment,
    permissions,
  };
};
