import type { CheckResultView } from "$lib/inbox";
import { grpcProblem, sweepInsights } from "$lib/server/ci";
import { getSentinelStatus, sentinelProblem, sweepNow } from "$lib/server/sentinel";

type Checked = Pick<CheckResultView, "outcome" | "text">;

function counted(count: number, one: string, many: string): string {
  return `${count} ${count === 1 ? one : many}`;
}

async function checkSentinel(): Promise<Checked> {
  const { pause, budget } = await getSentinelStatus();
  if (budget === null) {
    return { outcome: "skipped", text: "It isn't set up, so it was skipped." };
  }
  if (pause !== null) {
    return { outcome: "skipped", text: `It is paused, so it was skipped: ${pause.reason}` };
  }
  const { observed, changed, failures } = await sweepNow();
  const seen = `It saw ${counted(observed, "finding", "findings")}, and ${changed} changed.`;
  const failed = `${counted(failures, "probe", "probes")} failed.`;
  return { outcome: "worked", text: failures > 0 ? `${seen} ${failed}` : seen };
}

async function checkInsights(): Promise<Checked> {
  const { created, updated } = await sweepInsights();
  return { outcome: "worked", text: `${created} new, ${updated} updated.` };
}

function resultOf(
  source: CheckResultView["source"],
  settled: PromiseSettledResult<Checked>,
  problemOf: (caught: unknown) => string,
): CheckResultView {
  if (settled.status === "fulfilled") {
    return { source, ...settled.value };
  }
  console.error(`Checking ${source} failed:`, settled.reason);
  return { source, outcome: "failed", text: problemOf(settled.reason) };
}

export async function checkSources(): Promise<CheckResultView[]> {
  const [sentinel, insights] = await Promise.allSettled([checkSentinel(), checkInsights()]);
  return [
    resultOf("sentinel", sentinel, (caught) => sentinelProblem(caught).message),
    resultOf("insights", insights, grpcProblem),
  ];
}
