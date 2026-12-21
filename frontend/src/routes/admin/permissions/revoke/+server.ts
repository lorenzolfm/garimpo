import { createPermissionMutationHandler } from "$lib/server/admin-permissions";
import { revokePermission } from "$lib/server/auth";
import type { RequestHandler } from "./$types";

export const POST: RequestHandler = createPermissionMutationHandler({
  action: "revoke",
  execute: ({ token, publicId, method, proof }) => revokePermission(token, publicId, method, proof),
});
