import { isValidAdminPublicId } from "$lib/permissions";
import {
  LIST_PERMISSIONS_METHOD,
  listPasskeys,
  listPermissions,
  requireAuthenticatedSession,
  type PermissionSummary,
} from "$lib/server/auth";
import { describeGrpcError } from "$lib/server/grpc";
import type { PageServerLoad } from "./$types";

export type PermissionsLoadResult =
  | { status: "ok"; items: PermissionSummary[]; truncated: boolean }
  | { status: "forbidden"; requiredPermission: string; message: string }
  | { status: "not_found"; message: string }
  | { status: "error"; message: string };

async function loadTargetPermissions(
  token: string,
  targetPublicId: string,
): Promise<PermissionsLoadResult> {
  if (!isValidAdminPublicId(targetPublicId)) {
    return {
      status: "error",
      message: "Enter a valid admin public ID (UUID).",
    };
  }
  try {
    const result = await listPermissions(token, targetPublicId);
    return { status: "ok", items: result.items, truncated: result.truncated };
  } catch (caught) {
    const info = describeGrpcError(caught);
    if (info.isPermissionDenied) {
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

async function checkHasPasskeys(token: string): Promise<boolean> {
  try {
    const passkeys = await listPasskeys(token);
    return passkeys.length > 0;
  } catch {
    return false;
  }
}

export const load: PageServerLoad = async ({ locals, url }) => {
  const { token, publicId: selfPublicId } = requireAuthenticatedSession(locals);
  const requestedAdmin = url.searchParams.get("admin")?.trim() ?? "";
  const targetPublicId = requestedAdmin || selfPublicId;
  const isSelf = targetPublicId.toLowerCase() === selfPublicId.toLowerCase();

  const [permissions, hasPasskeys] = await Promise.all([
    loadTargetPermissions(token, targetPublicId),
    checkHasPasskeys(token),
  ]);

  return {
    pageTitle: "Admin Permissions",
    selfPublicId,
    targetPublicId,
    isSelf,
    hasPasskeys,
    permissions,
  };
};
