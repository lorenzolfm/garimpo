import { shortCommit, type CrashKindName, type ProjectHeaderView } from "$lib/fuzz";
import { mutationToolLabel, type MutationToolName } from "$lib/mutants";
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

const ATTRIBUTION_HOST = "garimpo.lorenzo.sh";
const REPOSITORY_PATTERN =
  /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,37}[A-Za-z0-9])?\/(?!\.{1,2}$)[A-Za-z0-9._-]{1,100}$/;
const TARGET_NAME_PATTERN = /^[a-z0-9]+(?:[_-][a-z0-9]+)*$/;
const TARGET_NAME_LENGTH_MAX = 64;
const COMMIT_SHA_PATTERN = /^[0-9a-f]{40}$/;

function isShareable(project: ShareProject, targetName: string): boolean {
  return (
    project.visibility === "public" &&
    REPOSITORY_PATTERN.test(project.repository) &&
    targetName.length <= TARGET_NAME_LENGTH_MAX &&
    TARGET_NAME_PATTERN.test(targetName)
  );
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
