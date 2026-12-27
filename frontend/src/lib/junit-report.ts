import type {
  JunitFailureKind,
  JunitTestFailure,
  JunitTestReport,
} from "$lib/proto/garimpo/v1/control";
import { assertInvariant } from "./invariant.ts";

export const JUNIT_FAILURES_PER_JOB_MAX = 200;

export function formatTestDuration(ms: number | undefined): string | null {
  if (ms === undefined || !Number.isFinite(ms) || ms < 0) {
    return null;
  }
  if (ms < 1000) {
    return `${Math.round(ms)}ms`;
  }
  if (ms < 60_000) {
    return `${(ms / 1000).toFixed(2)}s`;
  }
  const minutes = Math.floor(ms / 60_000);
  const seconds = (ms % 60_000) / 1000;
  return `${minutes}m ${seconds.toFixed(1)}s`;
}

export function formatFailureDisplayName(failure: JunitTestFailure): string {
  const classname = failure.classname?.trim();
  const name = failure.name.trim();
  if (!classname || name === classname) {
    return name;
  }
  if (name.startsWith(`${classname}::`) || name.startsWith(`${classname}.`)) {
    return name;
  }
  return `${classname}::${name}`;
}

const FAILURE_KIND_LABELS: Record<JunitFailureKind, "Error" | "Failure"> = {
  0: "Failure",
  1: "Failure",
  2: "Error",
};

export function failureKindLabel(kind: JunitFailureKind): "Error" | "Failure" {
  return Object.hasOwn(FAILURE_KIND_LABELS, kind) ? FAILURE_KIND_LABELS[kind] : "Failure";
}

export type FilteredJunitFailure = {
  readonly failure: JunitTestFailure;
  readonly index: number;
};

export function filterJunitFailures(
  failures: readonly JunitTestFailure[],
  query: string,
): FilteredJunitFailure[] {
  assertInvariant(
    failures.length <= JUNIT_FAILURES_PER_JOB_MAX,
    `JUnit failures count ${failures.length} exceeds ` +
      `JUNIT_FAILURES_PER_JOB_MAX (${JUNIT_FAILURES_PER_JOB_MAX})`,
  );
  const needle = query.trim().toLowerCase();
  const indexed: FilteredJunitFailure[] = [];
  if (needle.length === 0) {
    for (let index = 0; index < failures.length; index += 1) {
      indexed.push({ failure: failures[index], index });
    }
    assertInvariant(
      indexed.length === failures.length,
      "unfiltered JUnit failures must preserve input length",
    );
    return indexed;
  }
  for (let index = 0; index < failures.length; index += 1) {
    const failure = failures[index];
    const displayName = formatFailureDisplayName(failure).toLowerCase();
    const suite = failure.suite.toLowerCase();
    const message = (failure.message ?? "").toLowerCase();
    if (displayName.includes(needle) || suite.includes(needle) || message.includes(needle)) {
      indexed.push({ failure, index });
    }
  }
  assertInvariant(
    indexed.length <= failures.length,
    "filtered JUnit failures cannot exceed input length",
  );
  return indexed;
}

export function formatFailureCountSummary(
  shownCount: number,
  loadedCount: number,
  truncatedCount: number,
  isFiltered: boolean,
): string {
  assertInvariant(
    Number.isInteger(shownCount) && shownCount >= 0,
    `shownCount must be a non-negative integer, got ${shownCount}`,
  );
  assertInvariant(
    Number.isInteger(loadedCount) && loadedCount >= 0,
    `loadedCount must be a non-negative integer, got ${loadedCount}`,
  );
  assertInvariant(
    Number.isInteger(truncatedCount) && truncatedCount >= 0,
    `truncatedCount must be a non-negative integer, got ${truncatedCount}`,
  );
  assertInvariant(
    shownCount <= loadedCount,
    `shownCount (${shownCount}) cannot exceed loadedCount (${loadedCount})`,
  );
  const totalKnown = loadedCount + truncatedCount;
  if (isFiltered) {
    if (truncatedCount > 0) {
      return `${shownCount} of ${loadedCount} shown; ${totalKnown} total`;
    }
    return `${shownCount} of ${loadedCount}`;
  }
  if (truncatedCount > 0) {
    return `${loadedCount} of ${totalKnown}`;
  }
  return `${loadedCount}`;
}

export function totalTestCount(report: JunitTestReport): number {
  return report.passed + report.failed + report.errored + report.skipped;
}

export function reportHasContent(report: JunitTestReport | undefined): report is JunitTestReport {
  if (report === undefined) {
    return false;
  }
  return totalTestCount(report) > 0 || report.failures.length > 0 || report.warnings.length > 0;
}
