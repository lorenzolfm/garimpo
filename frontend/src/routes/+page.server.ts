import { checkBackendStatus } from "$lib/server/grpc";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = ({ depends }) => {
  depends("ci:backend-status");
  return {
    backend: checkBackendStatus(),
  };
};
