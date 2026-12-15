import { requireAuthenticatedSession } from "$lib/server/auth";
import { collectRunsPages, grpcProblem, projectSlugs, runView } from "$lib/server/ci";
import { authMetadata, control, unary } from "$lib/server/grpc";
import { parseRunsShow, runsPaging, type RunsPaging } from "$lib/runs";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = async ({ depends, locals, url }) => {
  const session = requireAuthenticatedSession(locals);
  depends("garimpo:runs");
  const show = parseRunsShow(url.searchParams.get("show"));
  try {
    const client = control();
    const metadata = authMetadata(session.token);
    const [{ runs, hasOlder }, slugs] = await Promise.all([
      collectRunsPages(show, (request, timeoutMs) =>
        unary(client, client.listRuns, request, { metadata, timeoutMs }),
      ),
      projectSlugs(session.token),
    ]);
    const paging: RunsPaging = runsPaging(show, hasOlder);
    return {
      pageTitle: "Runs",
      runs: runs.map(runView),
      slugs,
      show,
      paging,
      problem: null as null,
    };
  } catch (caught) {
    console.error("ListRuns failed:", caught);
    const slugs: Record<string, string> = {};
    return {
      pageTitle: "Runs",
      runs: [],
      slugs,
      show,
      paging: null as null,
      problem: grpcProblem(caught),
    };
  }
};
