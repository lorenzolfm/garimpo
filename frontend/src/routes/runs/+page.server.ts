import {
  RUNS_LIMIT,
  grpcProblem,
  projectSummaries,
  runView,
  type ProjectSummary,
} from "$lib/server/ci";
import { control, unary } from "$lib/server/grpc";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ depends }) => {
  depends("garimpo:runs");
  try {
    const client = control();
    const [response, projects] = await Promise.all([
      unary(client, client.listRuns, { limit: RUNS_LIMIT }),
      projectSummaries(),
    ]);
    return { pageTitle: "Runs", runs: response.runs.map(runView), projects, problem: null };
  } catch (caught) {
    console.error("ListRuns failed:", caught);
    const projects: Record<string, ProjectSummary> = {};
    return { pageTitle: "Runs", runs: [], projects, problem: grpcProblem(caught) };
  }
};
