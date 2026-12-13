import { ping } from "$lib/server/grpc";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async () => {
  return {
    pageTitle: "Overview",
    backend: await loadBackendStatus(),
  };
};

async function loadBackendStatus() {
  try {
    const message = await ping();
    return { ok: true as const, message };
  } catch (error) {
    console.error("gRPC ping failed:", error);
    return { ok: false as const };
  }
}
