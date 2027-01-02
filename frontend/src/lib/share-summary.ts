import { shortCommit, type CrashKindName, type ProjectHeaderView } from "$lib/fuzz";
import { assertInvariant } from "$lib/invariant";
import { mutationToolLabel, type MutationToolName } from "$lib/mutants";
import { formatSeconds, windowOptions, type WindowDays } from "$lib/performance";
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
  windowDays: WindowDays;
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
const TOTAL_RUNS_MAX = 0xffff_ffff;
const DURATION_SECONDS_MAX = Number.MAX_SAFE_INTEGER;
const PERFORMANCE_METRIC_COUNT_MAX = 3;

assertInvariant(Number.isSafeInteger(TOTAL_RUNS_MAX), "TOTAL_RUNS_MAX must be a safe integer");
assertInvariant(TOTAL_RUNS_MAX > 0, "TOTAL_RUNS_MAX must be positive");
assertInvariant(
  Number.isSafeInteger(DURATION_SECONDS_MAX),
  "DURATION_SECONDS_MAX must be a safe integer",
);
assertInvariant(DURATION_SECONDS_MAX > 0, "DURATION_SECONDS_MAX must be positive");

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

function isValidWindowDays(windowDays: WindowDays): boolean {
  return windowOptions().includes(windowDays);
}

function isValidTotalRuns(totalRuns: number): boolean {
  return Number.isSafeInteger(totalRuns) && totalRuns >= 1 && totalRuns <= TOTAL_RUNS_MAX;
}

function validDurationSeconds(seconds: number | null): number | null {
  if (seconds === null) {
    return null;
  }
  if (!Number.isFinite(seconds) || seconds < 0 || seconds > DURATION_SECONDS_MAX) {
    return null;
  }
  return seconds;
}

function formatDurationMetric(label: string, seconds: number): string {
  assertInvariant(Number.isFinite(seconds), `duration must be finite: ${String(seconds)}`);
  assertInvariant(seconds >= 0, `duration must be non-negative: ${String(seconds)}`);
  assertInvariant(
    seconds <= DURATION_SECONDS_MAX,
    `duration exceeds DURATION_SECONDS_MAX: ${String(seconds)}`,
  );
  const formatted = formatSeconds(seconds);
  assertInvariant(formatted.length > 0, `formatSeconds returned empty string for ${seconds}`);
  assertInvariant(formatted !== "—", `formatSeconds returned placeholder for ${seconds}`);
  return `${label} ${formatted}`;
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
  if (!isShareableProject(project)) {
    return null;
  }
  if (!isValidWindowDays(windowDays)) {
    return null;
  }
  if (!isValidTotalRuns(totalRuns)) {
    return null;
  }
  const runP50 = validDurationSeconds(runP50Seconds);
  const runP95 = validDurationSeconds(runP95Seconds);
  const queueWaitP50 = validDurationSeconds(queueWaitP50Seconds);
  if (runP50 !== null && runP95 !== null && runP95 < runP50) {
    return null;
  }
  const metrics = [
    runP50 !== null ? formatDurationMetric("p50", runP50) : null,
    runP95 !== null ? formatDurationMetric("p95", runP95) : null,
    queueWaitP50 !== null ? formatDurationMetric("queue wait p50", queueWaitP50) : null,
  ].filter((part) => part !== null);
  if (metrics.length === 0) {
    return null;
  }
  assertInvariant(
    metrics.length <= PERFORMANCE_METRIC_COUNT_MAX,
    "performance summary metrics exceed expected count",
  );
  const repository = formatName(project.repository, format);
  const runsLabel = `${totalRuns.toLocaleString("en-US")} ${totalRuns === 1 ? "run" : "runs"}`;
  const summary =
    `CI performance on ${repository} (${windowDays}d, ${runsLabel}): ` +
    `${metrics.join(", ")}.\n` +
    `— ${ATTRIBUTION_HOST}`;
  assertInvariant(
    summary.endsWith(`\n— ${ATTRIBUTION_HOST}`),
    "performance summary must end with attribution host",
  );
  return summary;
}
