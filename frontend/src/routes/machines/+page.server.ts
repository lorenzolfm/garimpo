import {
  SESSION_COOKIE,
  createPairingToken,
  getPublicGrpcTarget,
  grpcErrorInfo,
  listMachines,
} from "$lib/server/grpc";
import { fail } from "@sveltejs/kit";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async () => {
  const grpcTarget = getPublicGrpcTarget();
  const data = await loadMachinesData();
  return {
    pageTitle: "Machines",
    grpcTarget,
    serverTimeMs: Date.now(),
    ...data,
  };
};

async function loadMachinesData() {
  try {
    const machines = await listMachines();
    return {
      backendOk: true,
      machines,
    };
  } catch (error) {
    console.error("Failed to load machines:", error);
    return {
      backendOk: false,
      machines: [],
    };
  }
}

export const actions: Actions = {
  pair: async ({ request, cookies }) => {
    const form = await request.formData();
    const label = String(form.get("label") ?? "").trim();
    const sessionToken = cookies.get(SESSION_COOKIE);

    try {
      const created = await createPairingToken(sessionToken, label);
      const target = getPublicGrpcTarget();
      const nameArg = label.length > 0 ? ` --name ${label}` : "";
      const command = `garimpo-worker pair --server ${target} --token ${created.token}${nameArg}`;
      return {
        ok: true,
        token: created.token,
        expiresAtMs: created.expiresAtMs,
        command,
      };
    } catch (error) {
      const info = grpcErrorInfo(error);
      return fail(info.unauthenticated ? 401 : 400, {
        unauthenticated: info.unauthenticated,
        error: info.message,
      });
    }
  },
};
