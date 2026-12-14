import { RUNS_FETCH_MAX, grpcProblem, projectSlugs, runView } from "$lib/server/ci";
import { control, invariant, unary } from "$lib/server/grpc";
import { RUNS_SHOW_MAX, parseRunsShow } from "$lib/runs";
import type { ListRunsResponse } from "$lib/proto/garimpo/v1/control";
import type { Run } from "$lib/proto/garimpo/v1/types";
import type { PageServerLoad } from "./$types";

const PAGES_MAX = Math.ceil(RUNS_SHOW_MAX / RUNS_FETCH_MAX) + 1;

export const load: PageServerLoad = async ({ depends, url }) => {
  depends("garimpo:runs");
  const show = parseRunsShow(url.searchParams.get("show"));
  try {
    const client = control();
    const slugsPromise = projectSlugs();
    const runs: Run[] = [];
    let beforeId: bigint | undefined = undefined;
    let hasOlder = true;
    for (let page = 0; hasOlder && runs.length < show; page += 1) {
      invariant(page < PAGES_MAX, "ListRuns paging did not end");
      const response: ListRunsResponse = await unary(client, client.listRuns, {
        limit: Math.min(RUNS_FETCH_MAX, show - runs.length),
        beforeId,
      });
      runs.push(...response.runs);
      beforeId = response.nextBeforeId;
      hasOlder = beforeId !== undefined && response.runs.length > 0;
    }
    return {
      pageTitle: "Runs",
      runs: runs.map(runView),
      slugs: await slugsPromise,
      show,
      hasOlder,
      problem: null,
    };
  } catch (caught) {
    console.error("ListRuns failed:", caught);
    const slugs: Record<string, string> = {};
    return {
      pageTitle: "Runs",
      runs: [],
      slugs,
      show,
      hasOlder: false,
      problem: grpcProblem(caught),
    };
  }
};
