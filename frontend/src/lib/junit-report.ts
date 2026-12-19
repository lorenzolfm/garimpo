import {
  JunitFailureKind,
  type JunitTestFailure,
  type JunitTestReport,
} from "$lib/proto/garimpo/v1/control";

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

export function failureKindLabel(kind: JunitFailureKind): "Error" | "Failure" {
  return kind === JunitFailureKind.ERROR ? "Error" : "Failure";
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
