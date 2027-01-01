import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";
import { assertInvariant } from "$lib/invariant";
import { jobStateLabel } from "$lib/labels";
import { isFailingJobState, isRunningJobState } from "$lib/run-job-selection";
import { stateTone, type JobView } from "$lib/runs";

export interface SplitMatrixName {
  readonly family: string;
  readonly label: string;
}

export interface MatrixJobItem {
  readonly job: JobView;
  readonly displayName: string;
}

export interface MatrixGroupRollup {
  readonly totalCount: number;
  readonly failedCount: number;
  readonly runningCount: number;
  readonly succeededCount: number;
  readonly tone: StatusTone;
  readonly label: string;
  readonly shortLabel: string;
}

export type GroupedJobEntry =
  | { readonly kind: "single"; readonly job: JobView }
  | {
      readonly kind: "group";
      readonly family: string;
      readonly items: readonly [MatrixJobItem, ...MatrixJobItem[]];
      readonly rollup: MatrixGroupRollup;
    };

export function splitMatrixJobName(name: string): SplitMatrixName | null {
  const slashIndex = name.indexOf("/");
  if (slashIndex <= 0 || slashIndex === name.length - 1) {
    return null;
  }
  const family = name.slice(0, slashIndex);
  const label = name.slice(slashIndex + 1);
  if (family.trim().length === 0 || label.trim().length === 0) {
    return null;
  }
  return { family, label };
}

export function inferMatrixFamilies(jobs: readonly JobView[]): Set<string> {
  const counts = new Map<string, number>();
  for (const job of jobs) {
    const split = splitMatrixJobName(job.name);
    if (split === null) {
      continue;
    }
    counts.set(split.family, (counts.get(split.family) ?? 0) + 1);
  }
  const families = new Set<string>();
  for (const [family, count] of counts) {
    if (count >= 2) {
      families.add(family);
    }
  }
  return families;
}

export function getJobMatrixFamily(
  jobName: string,
  knownFamilies: ReadonlySet<string>,
): string | null {
  const split = splitMatrixJobName(jobName);
  if (split === null || !knownFamilies.has(split.family)) {
    return null;
  }
  return split.family;
}

export function summarizeMatrixGroup(jobs: readonly JobView[]): MatrixGroupRollup {
  const totalCount = jobs.length;
  let failedCount = 0;
  let runningCount = 0;
  let succeededCount = 0;
  let queuedCount = 0;
  let neutralCount = 0;

  for (const job of jobs) {
    if (isFailingJobState(job.state)) {
      failedCount += 1;
    } else if (isRunningJobState(job.state)) {
      runningCount += 1;
    } else if (job.state === "succeeded") {
      succeededCount += 1;
    } else if (job.state === "queued") {
      queuedCount += 1;
    } else if (stateTone(job.state) === "neutral") {
      neutralCount += 1;
    }
  }

  if (failedCount > 0) {
    return {
      totalCount,
      failedCount,
      runningCount,
      succeededCount,
      tone: "error",
      label: `${failedCount}/${totalCount} failed`,
      shortLabel: `${failedCount} failed`,
    };
  }
  if (runningCount > 0) {
    return {
      totalCount,
      failedCount,
      runningCount,
      succeededCount,
      tone: "info",
      label: `${runningCount}/${totalCount} running`,
      shortLabel: `${runningCount} running`,
    };
  }
  if (totalCount > 0 && succeededCount === totalCount) {
    return {
      totalCount,
      failedCount,
      runningCount,
      succeededCount,
      tone: "ok",
      label: `${totalCount} passed`,
      shortLabel: `${totalCount} passed`,
    };
  }
  if (totalCount > 0 && neutralCount === totalCount) {
    const firstState = jobs[0].state;
    const allSame = jobs.every((job) => job.state === firstState);
    const stateWord = allSame ? jobStateLabel(firstState).toLowerCase() : "stopped";
    return {
      totalCount,
      failedCount,
      runningCount,
      succeededCount,
      tone: "neutral",
      label: `${totalCount} ${stateWord}`,
      shortLabel: `${totalCount} ${stateWord}`,
    };
  }
  if (succeededCount > 0) {
    return {
      totalCount,
      failedCount,
      runningCount,
      succeededCount,
      tone: "warning",
      label: `${succeededCount}/${totalCount} passed`,
      shortLabel: `${succeededCount}/${totalCount} passed`,
    };
  }
  const label =
    queuedCount === 0
      ? "Unknown"
      : queuedCount === totalCount
        ? `${queuedCount} queued`
        : `${queuedCount}/${totalCount} queued`;
  return {
    totalCount,
    failedCount,
    runningCount,
    succeededCount,
    tone: "warning",
    label,
    shortLabel: label,
  };
}

export function groupJobsByMatrixPrefix(
  jobs: readonly JobView[],
  knownFamilies?: ReadonlySet<string>,
): GroupedJobEntry[] {
  const families = knownFamilies ?? inferMatrixFamilies(jobs);
  if (families.size === 0) {
    return jobs.map((job) => ({ kind: "single", job }));
  }

  type Bucket = { kind: "group"; family: string; items: [MatrixJobItem, ...MatrixJobItem[]] };
  const buckets = new Map<string, Bucket>();
  const order: Array<{ kind: "single"; job: JobView } | Bucket> = [];

  for (const job of jobs) {
    const split = splitMatrixJobName(job.name);
    if (split !== null && families.has(split.family)) {
      const item = { job, displayName: split.label };
      const bucket = buckets.get(split.family);
      if (bucket === undefined) {
        const group: Bucket = { kind: "group", family: split.family, items: [item] };
        buckets.set(split.family, group);
        order.push(group);
      } else {
        bucket.items.push(item);
      }
    } else {
      order.push({ kind: "single", job });
    }
  }

  return order.map((entry) => {
    if (entry.kind === "single") {
      return entry;
    }
    const { items } = entry;
    return {
      kind: "group",
      family: entry.family,
      items,
      rollup: summarizeMatrixGroup(items.map((item) => item.job)),
    };
  });
}

export function flattenGroupedJobs(entries: readonly GroupedJobEntry[]): JobView[] {
  const result: JobView[] = [];
  for (const entry of entries) {
    if (entry.kind === "single") {
      result.push(entry.job);
    } else {
      for (const item of entry.items) {
        result.push(item.job);
      }
    }
  }
  return result;
}

export function isMatrixGroupExpanded(
  overrides: Readonly<Record<string, boolean>>,
  groupKey: string,
  failedCount: number,
  hasSelectedJob: () => boolean,
): boolean {
  assertInvariant(Number.isSafeInteger(failedCount), "failedCount must be a safe integer");
  assertInvariant(failedCount >= 0, "failedCount must be non-negative");
  if (Object.hasOwn(overrides, groupKey)) {
    return overrides[groupKey];
  }
  return failedCount > 0 || hasSelectedJob();
}

export function formatMatrixGroupToggleAnnouncement(
  family: string,
  expanded: boolean,
  jobCount: number,
): string {
  assertInvariant(Number.isSafeInteger(jobCount), "jobCount must be a safe integer");
  assertInvariant(jobCount > 0, "jobCount must be positive");
  return `${family} group ${expanded ? "expanded" : "collapsed"}, ${jobCount} jobs.`;
}
