import {
  formatPermissionActionError,
  isPermissionedAdminMethod,
  parseAdminPublicId,
  type AdminPublicId,
  type PermissionedAdminMethod,
} from "$lib/permissions";
import type { StepUpProof } from "$lib/proto/garimpo/admin/v1/admin";
import { isPlainObject, parseStepUpProof } from "$lib/server/auth";
import { describeGrpcError, grpcStatusToHttp } from "$lib/server/grpc";
import { json } from "@sveltejs/kit";

export interface PermissionMutationContext<TExtra> {
  token: string;
  publicId: AdminPublicId;
  method: PermissionedAdminMethod;
  proof: StepUpProof;
  extra: TExtra;
}

export interface PermissionMutationHandlerOptions<TExtra = undefined> {
  action: "grant" | "revoke";
  validatePayload?: (
    body: Record<string, unknown>,
  ) => { ok: true; value: TExtra } | { ok: false; error: string };
  execute: (context: PermissionMutationContext<TExtra>) => Promise<void>;
}

export function createPermissionMutationHandler<TExtra = undefined>(
  options: PermissionMutationHandlerOptions<TExtra>,
): (event: { request: Request; locals: App.Locals }) => Promise<Response> {
  return async ({ request, locals }) => {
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

    let extra: TExtra;
    if (options.validatePayload) {
      const parsedExtra = options.validatePayload(body);
      if (!parsedExtra.ok) {
        return json({ error: parsedExtra.error }, { status: 400 });
      }
      extra = parsedExtra.value;
    } else {
      extra = undefined as TExtra;
    }

    const parsedProof = parseStepUpProof(body.stepUp);
    if (!parsedProof.ok) {
      return json({ error: parsedProof.error }, { status: 400 });
    }

    try {
      await options.execute({
        token: locals.session.token,
        publicId,
        method: body.method,
        proof: parsedProof.proof,
        extra,
      });
      return json({ ok: true });
    } catch (caught) {
      const info = describeGrpcError(caught);
      const formatted = formatPermissionActionError(options.action, info);
      return json(
        {
          error: formatted.message,
          requiredPermission: formatted.requiredPermission,
        },
        { status: grpcStatusToHttp(info.code) },
      );
    }
  };
}
