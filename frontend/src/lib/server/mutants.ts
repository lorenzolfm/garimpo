import type { ListMutationJobsRequest } from "$lib/proto/garimpo/v1/runs";
import { JobState } from "$lib/proto/garimpo/v1/types";
import { isValidMutationShardCount } from "$lib/schedule";
import { authMetadata, InvalidResponseError, runs, unary } from "$lib/server/grpc";

const REPORTS_PER_PAGE = 4;

function validateJobShard(
  jobId: string,
  shardIndex: number | undefined,
  shardCount: number | undefined,
): { shardIndex: number | null; shardCount: number | null } {
  const index = shardIndex ?? null;
  const count = shardCount ?? null;
  if ((index === null) !== (count === null)) {
    throw new InvalidResponseError(`MutationJob ${jobId} shard_index and shard_count disagree`);
  }
  if (count !== null) {
    if (!isValidMutationShardCount(count)) {
      throw new InvalidResponseError(`MutationJob ${jobId} has out-of-range shard_count`);
    }
    if (index === null || !Number.isInteger(index) || index < 0 || index >= count) {
      throw new InvalidResponseError(`MutationJob ${jobId} has out-of-range shard_index`);
    }
  }
  return { shardIndex: index, shardCount: count };
}

export async function mutationReports(
  scope: ListMutationJobsRequest["scope"],
  url: URL,
  sessionToken: string,
) {
  const client = runs();
  const metadata = authMetadata(sessionToken);
  const { jobs } = await unary(client, client.listMutationJobs, { scope }, { metadata });
  const requested = Number(url.searchParams.get("offset"));
  const selected = url.searchParams.get("mutants");
  const index = jobs.findIndex((job) => job.jobId.toString() === selected);
  const start = Math.floor(Math.max(0, index) / REPORTS_PER_PAGE) * REPORTS_PER_PAGE;
  const reports = [];
  for (const [position, job] of jobs.entries()) {
    const jobId = job.jobId.toString();
    const offset =
      selected === jobId && Number.isInteger(requested) && requested > 0 && requested <= 100_000
        ? requested
        : 0;
    const shard = validateJobShard(jobId, job.shardIndex, job.shardCount);
    const summary = {
      jobId,
      runId: job.runId.toString(),
      target: job.target,
      incomplete: job.state === JobState.INCOMPLETE,
      shardIndex: shard.shardIndex,
      shardCount: shard.shardCount,
      offset,
    };
    if (position < start || position >= start + REPORTS_PER_PAGE) {
      reports.push({ ...summary, details: undefined });
      continue;
    }
    const details = await unary(
      client,
      client.getMutationReport,
      {
        jobId: job.jobId,
        offset,
      },
      { metadata },
    ).catch((caught) => {
      console.error("GetMutationReport failed", jobId, caught);
      return null;
    });
    reports.push({ ...summary, details });
  }
  return reports;
}

export type MutationReportView = Awaited<ReturnType<typeof mutationReports>>[number];
