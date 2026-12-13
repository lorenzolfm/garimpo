import { RUNS_LIMIT, grpcProblem, projectSlugs, runView } from "$lib/server/ci";
import { control, unary } from "$lib/server/grpc";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ depends }) => {
  depends("garimpo:runs");
  try {
    const client = control();
    const [response, slugs] = await Promise.all([
      unary(client, client.listRuns, { limit: RUNS_LIMIT }),
      projectSlugs(),
    ]);
    return { pageTitle: "Runs", runs: response.runs.map(runView), slugs, problem: null };
  } catch (caught) {
    console.error("ListRuns failed:", caught);
    const slugs: Record<string, string> = {};
    return { pageTitle: "Runs", runs: [], slugs, problem: grpcProblem(caught) };
  }
};
