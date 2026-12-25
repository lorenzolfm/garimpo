import { validatePermissionExpiry } from "$lib/permissions";
import { createPermissionMutationHandler } from "$lib/server/admin-permissions";
import { grantPermission } from "$lib/server/auth";
import type { RequestHandler } from "./$types";

export const POST: RequestHandler = createPermissionMutationHandler({
  action: "grant",
  validatePayload: (body) => validatePermissionExpiry(body.expiry),
  execute: ({ token, publicId, method, proof, extra }) =>
    grantPermission(token, publicId, method, extra, proof),
});
