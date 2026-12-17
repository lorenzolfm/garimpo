import type { ListMutationJobsRequest } from "$lib/proto/garimpo/v1/runs";
import { JobState } from "$lib/proto/garimpo/v1/types";
import { runs, unary } from "$lib/server/grpc";

export async function mutationReports(scope: ListMutationJobsRequest["scope"], url: URL) {
  const client = runs();
  const { jobs } = await unary(client, client.listMutationJobs, { scope });
  const requested = Number(url.searchParams.get("offset"));
  const reports = [];
  for (const job of jobs) {
    const jobId = job.jobId.toString();
    const offset =
      url.searchParams.get("mutants") === jobId &&
      Number.isInteger(requested) &&
      requested > 0 &&
      requested <= 100_000
        ? requested
        : 0;
    const details = await unary(client, client.getMutationReport, {
      jobId: job.jobId,
      offset,
    }).catch((caught) => {
      console.error("GetMutationReport failed", jobId, caught);
      return null;
    });
    reports.push({
      jobId,
      runId: job.runId.toString(),
      target: job.target,
      incomplete: job.state === JobState.INCOMPLETE,
      offset,
      details,
    });
  }
  return reports;
}

export type MutationReportView = Awaited<ReturnType<typeof mutationReports>>[number];
