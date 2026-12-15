import {
  collectRunsPages,
  grpcProblem,
  projectSummaries,
  runView,
  type ProjectSummary,
} from "$lib/server/ci";
import { control, unary } from "$lib/server/grpc";
import { parseRunsShow, runsPaging, type RunsPaging } from "$lib/runs";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ depends, url }) => {
  depends("garimpo:runs");
  const show = parseRunsShow(url.searchParams.get("show"));
  try {
    const client = control();
    const [{ runs, hasOlder }, projects] = await Promise.all([
      collectRunsPages(show, (request, timeoutMs) =>
        unary(client, client.listRuns, request, { timeoutMs }),
      ),
      projectSummaries(),
    ]);
    const paging: RunsPaging = runsPaging(show, hasOlder);
    return {
      pageTitle: "Runs",
      runs: runs.map(runView),
      projects,
      show,
      paging,
      problem: null as null,
    };
  } catch (caught) {
    console.error("ListRuns failed:", caught);
    const projects: Record<string, ProjectSummary> = {};
    return {
      pageTitle: "Runs",
      runs: [],
      projects,
      show,
      paging: null as null,
      problem: grpcProblem(caught),
    };
  }
};
