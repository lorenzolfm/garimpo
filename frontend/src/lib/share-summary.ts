import { shortCommit, type CrashKindName, type ProjectHeaderView } from "$lib/fuzz";
import { mutationToolLabel, type MutationToolName } from "$lib/mutants";
import { formatSeconds } from "$lib/performance";
import { formatShardLabel } from "$lib/shard-label";

export type ShareProject = Pick<ProjectHeaderView, "repository" | "visibility">;
export type ShareSummaryFormat = "markdown" | "text";

export type CrashShareSummaryInput = {
  project: ShareProject;
  targetName: string;
  kind: CrashKindName;
  commitSha: string;
  format?: ShareSummaryFormat;
};

export type MutationShareSummaryInput = {
  project: ShareProject;
  target: string;
  tool: MutationToolName;
  shardIndex: number | null;
  shardCount: number | null;
  incomplete: boolean;
  caught: bigint;
  missed: bigint;
  timeout: bigint;
  unviable: bigint;
  total: bigint | undefined;
  format?: ShareSummaryFormat;
};

export type PerformanceShareSummaryInput = {
  project: ShareProject;
  windowDays: number;
  totalRuns: number;
  runP50Seconds: number | null;
  runP95Seconds: number | null;
  queueWaitP50Seconds: number | null;
  format?: ShareSummaryFormat;
};

const ATTRIBUTION_HOST = "garimpo.lorenzo.sh";
const REPOSITORY_PATTERN =
  /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,37}[A-Za-z0-9])?\/(?!\.{1,2}$)[A-Za-z0-9._-]{1,100}$/;
const TARGET_NAME_PATTERN = /^[a-z0-9]+(?:[_-][a-z0-9]+)*$/;
const TARGET_NAME_LENGTH_MAX = 64;
const COMMIT_SHA_PATTERN = /^[0-9a-f]{40}$/;

function isShareableProject(project: ShareProject): boolean {
  return project.visibility === "public" && REPOSITORY_PATTERN.test(project.repository);
}

function isShareable(project: ShareProject, targetName: string): boolean {
  return (
    isShareableProject(project) &&
    targetName.length <= TARGET_NAME_LENGTH_MAX &&
    TARGET_NAME_PATTERN.test(targetName)
  );
}

function validDuration(seconds: number | null): number | null {
  return seconds !== null && Number.isFinite(seconds) && seconds >= 0 ? seconds : null;
}

function formatName(name: string, format: ShareSummaryFormat): string {
  return format === "markdown" ? `\`${name}\`` : name;
}

function formatCount(count: bigint): string {
  return count.toLocaleString("en-US");
}

export function formatCrashShareSummary({
  project,
  targetName,
  kind,
  commitSha,
  format = "markdown",
}: CrashShareSummaryInput): string | null {
  if (!isShareable(project, targetName) || !COMMIT_SHA_PATTERN.test(commitSha)) {
    return null;
  }
  const repository = formatName(project.repository, format);
  const target = formatName(targetName, format);
  const crashKind = formatName(kind, format);
  const commit = formatName(shortCommit(commitSha), format);
  return (
    `Fuzz crash caught on ${repository}: ${target} (${crashKind}) at commit ${commit}.\n` +
    `— ${ATTRIBUTION_HOST}`
  );
}

export function formatMutationShareSummary({
  project,
  target,
  tool,
  shardIndex,
  shardCount,
  incomplete,
  caught,
  missed,
  timeout,
  unviable,
  total,
  format = "markdown",
}: MutationShareSummaryInput): string | null {
  if (!isShareable(project, target)) {
    return null;
  }
  const repository = formatName(project.repository, format);
  const scope = [
    formatName(target, format),
    mutationToolLabel(tool),
    formatShardLabel(shardIndex, shardCount),
    incomplete ? "incomplete run" : null,
  ]
    .filter((part) => part !== null)
    .join(", ");
  const tested = caught + missed + timeout + unviable;
  const totalText = total === undefined ? "" : ` (${formatCount(total)} total)`;
  return (
    `Mutation testing on ${repository} (${scope}): ` +
    `${formatCount(caught)} killed / ${formatCount(tested)} tested${totalText}.\n` +
    `— ${ATTRIBUTION_HOST}`
  );
}

export function formatPerformanceShareSummary({
  project,
  windowDays,
  totalRuns,
  runP50Seconds,
  runP95Seconds,
  queueWaitP50Seconds,
  format = "markdown",
}: PerformanceShareSummaryInput): string | null {
  if (
    !isShareableProject(project) ||
    !Number.isInteger(windowDays) ||
    windowDays <= 0 ||
    !Number.isInteger(totalRuns) ||
    totalRuns <= 0
  ) {
    return null;
  }
  const runP50 = validDuration(runP50Seconds);
  const runP95 = validDuration(runP95Seconds);
  const queueWaitP50 = validDuration(queueWaitP50Seconds);
  const metrics = [
    runP50 !== null ? `p50 ${formatSeconds(runP50)}` : null,
    runP95 !== null ? `p95 ${formatSeconds(runP95)}` : null,
    queueWaitP50 !== null ? `queue wait p50 ${formatSeconds(queueWaitP50)}` : null,
  ].filter((part) => part !== null);
  if (metrics.length === 0) {
    return null;
  }
  const repository = formatName(project.repository, format);
  const runsLabel = `${totalRuns.toLocaleString("en-US")} ${totalRuns === 1 ? "run" : "runs"}`;
  return (
    `CI performance on ${repository} (${windowDays}d, ${runsLabel}): ` +
    `${metrics.join(", ")}.\n` +
    `— ${ATTRIBUTION_HOST}`
  );
}
