import { MutationTool, type ListMutationJobsRequest } from "$lib/proto/garimpo/v1/runs";
import { JobKind, JobState } from "$lib/proto/garimpo/v1/types";
import type { MutationTargetView, MutationToolName } from "$lib/mutants";
import { isValidMutationShardCount } from "$lib/schedule";
import { targetAdmissibilityView } from "$lib/server/fuzz";
import { InvalidResponseError, projects, runs, unary } from "$lib/server/grpc";

const REPORTS_PER_PAGE = 4;

function validateJobTool(jobId: string, tool: MutationTool | undefined): MutationToolName {
  if (
    tool === undefined ||
    tool === MutationTool.UNSPECIFIED ||
    tool === MutationTool.CARGO_MUTANTS
  ) {
    return "cargo_mutants";
  }
  if (tool === MutationTool.STRYKER) {
    return "stryker";
  }
  throw new InvalidResponseError(`MutationJob ${jobId} has unknown tool ${String(tool)}`);
}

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

export async function mutationReports(scope: ListMutationJobsRequest["scope"], url: URL) {
  const client = runs();
  const { jobs } = await unary(client, client.listMutationJobs, { scope });
  const requested = Number(url.searchParams.get("offset"));
  const selected = url.searchParams.get("mutants");
  const index = jobs.findIndex((job) => job.jobId.toString() === selected);
  const start = Math.floor(Math.max(0, index) / REPORTS_PER_PAGE) * REPORTS_PER_PAGE;
  const entries = jobs.map((job, position) => {
    const jobId = job.jobId.toString();
    const offset =
      selected === jobId && Number.isInteger(requested) && requested > 0 && requested <= 100_000
        ? requested
        : 0;
    const shard = validateJobShard(jobId, job.shardIndex, job.shardCount);
    return {
      rawJobId: job.jobId,
      jobState: job.state,
      visible: position >= start && position < start + REPORTS_PER_PAGE,
      summary: {
        jobId,
        runId: job.runId.toString(),
        target: job.target,
        tool: validateJobTool(jobId, job.tool),
        incomplete:
          job.state === JobState.INCOMPLETE ||
          job.state === JobState.PREEMPTED ||
          job.state === JobState.CANCELLED,
        shardIndex: shard.shardIndex,
        shardCount: shard.shardCount,
        offset,
      },
    };
  });
  return Promise.all(
    entries.map(async ({ rawJobId, jobState, visible, summary }) => {
      if (!visible) {
        return { ...summary, details: undefined };
      }
      const details = await unary(client, client.getMutationReport, {
        jobId: rawJobId,
        offset: summary.offset,
      }).catch((caught) => {
        console.error("GetMutationReport failed", summary.jobId, caught);
        return null;
      });
      const failedIncomplete =
        jobState === JobState.FAILED &&
        details !== null &&
        (details.total === undefined ||
          details.caught + details.missed + details.timeout + details.unviable < details.total);
      return { ...summary, incomplete: summary.incomplete || failedIncomplete, details };
    }),
  );
}

export type MutationReportView = Awaited<ReturnType<typeof mutationReports>>[number];

export async function projectMutationTargets(slug: string): Promise<MutationTargetView[]> {
  const client = projects();
  const response = await unary(client, client.getProject, {
    lookup: { oneofKind: "slug", slug },
  });
  return response.targets
    .filter((target) => target.kind === JobKind.MUTATION)
    .map((target) => ({
      publicId: target.publicId,
      name: target.name,
      enabled: target.enabled,
      cpuMillicores: target.cpuMillicores,
      memoryMib: target.memoryMib,
      defaultDurationSeconds: target.defaultDurationSeconds,
      admissibility: targetAdmissibilityView(target.admissibility),
    }));
}
