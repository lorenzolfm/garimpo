import type { CheckResultView } from "$lib/inbox";
import { grpcProblem, sweepInsights } from "$lib/server/ci";

export async function checkSources(): Promise<CheckResultView[]> {
  try {
    const { created, updated } = await sweepInsights();
    return [{ source: "insights", outcome: "worked", text: `${created} new, ${updated} updated.` }];
  } catch (caught) {
    return [{ source: "insights", outcome: "failed", text: grpcProblem(caught) }];
  }
}
