import { ping } from "$lib/server/grpc";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async () => {
  try {
    const message = await ping();
    return {
      pageTitle: "Overview",
      backend: { ok: true as const, message },
    };
  } catch (error) {
    console.error("gRPC ping failed:", error);
    return {
      pageTitle: "Overview",
      backend: { ok: false as const },
    };
  }
};
