import { grpcProblem, listWorkers, workerView } from "$lib/server/ci";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ depends }) => {
  depends("garimpo:machines");
  try {
    const workers = await listWorkers();
    return {
      pageTitle: "Machines",
      workers: workers.map(workerView),
      problem: null,
    };
  } catch (caught) {
    console.error("ListWorkers failed:", caught);
    return { pageTitle: "Machines", workers: [], problem: grpcProblem(caught) };
  }
};
