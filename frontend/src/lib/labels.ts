import { isPermissionedAdminMethod, type PermissionedAdminMethod } from "./permissions";
import type { FailureCauseName } from "./failures";
import type { JobRetryName } from "./runs";
import type {
  JobState,
  RunCancelReason,
  RunState,
  RunTriggerEvent,
  WorkerArch,
  WorkerOs,
} from "./proto/garimpo/v1/types";

type EnumLabels<T> = Record<Lowercase<keyof T & string>, string>;

const RUN_STATE_LABELS: EnumLabels<typeof RunState> = {
  unspecified: "Unknown",
  held: "Held",
  pending: "Pending",
  waiting: "Waiting",
  running: "Running",
  succeeded: "Succeeded",
  failed: "Failed",
  cancelled: "Cancelled",
};

const FAILURE_CAUSE_LABELS: Record<FailureCauseName, string> = {
  code: "Code",
  deploy: "Deploy",
  infrastructure: "Infrastructure",
  network: "Network",
  timeout: "Timeout",
  dependency: "Dependency",
  unknown: "Unknown",
};

const JOB_RETRY_LABELS: Record<JobRetryName, string> = {
  automatic: "Retried automatically",
  setting: "Retried by its own setting",
  manual: "Rerun by hand",
  given_back: "Given back by the worker",
};

const JOB_STATE_LABELS: EnumLabels<typeof JobState> = {
  unspecified: "Unknown",
  queued: "Queued",
  leased: "Leased",
  running: "Running",
  succeeded: "Succeeded",
  failed: "Failed",
  cancelled: "Cancelled",
  timed_out: "Timed out",
  worker_lost: "Worker lost",
  stopping: "Stopping",
  crashed: "Crashed",
  incomplete: "Incomplete",
  preempted: "Preempted",
  skipped: "Skipped",
};

const RUN_TRIGGER_LABELS: EnumLabels<typeof RunTriggerEvent> = {
  unspecified: "Unknown",
  push: "Push",
  pull_request: "Pull request",
  manual: "Manual",
  schedule: "Schedule",
  idle: "Idle",
};

const RUN_CANCEL_REASON_LABELS: EnumLabels<typeof RunCancelReason> = {
  unspecified: "Unspecified",
  user_requested: "User requested",
  superseded: "Superseded",
  timeout: "Timed out",
  untrusted: "Untrusted author",
};

const WORKER_OS_LABELS: EnumLabels<typeof WorkerOs> = {
  unspecified: "Unknown",
  linux: "Linux",
  darwin: "macOS",
};

const WORKER_ARCH_LABELS: EnumLabels<typeof WorkerArch> = {
  unspecified: "Unknown",
  x86_64: "x86-64",
  aarch64: "ARM64",
  i686: "x86",
};

const PERMISSION_LABELS: Record<PermissionedAdminMethod, string> = {
  "/garimpo.admin.v1.AdminService/SetCronEnabled": "Toggle background crons",
  "/garimpo.admin.v1.AdminService/ListCrons": "View background crons",
  "/garimpo.admin.v1.AdminService/ListPermissions": "View admin permissions",
  "/garimpo.admin.v1.AdminService/GrantPermission": "Grant admin permissions",
  "/garimpo.admin.v1.AdminService/RevokePermission": "Revoke admin permissions",
};

const UNKNOWN_ENUM_PATTERN = /^unknown\(-?\d+\)$/i;

function sentenceCaseWords(raw: string): string {
  const words = raw
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/([A-Z]+)([A-Z][a-z])/g, "$1 $2")
    .replace(/[_-]+/g, " ")
    .trim()
    .split(/\s+/)
    .filter((word) => word.length > 0);

  if (words.length === 0) {
    return "Unknown";
  }

  return words
    .map((word, index) => {
      const lower = word.toLowerCase();
      return index === 0 ? lower[0].toUpperCase() + lower.slice(1) : lower;
    })
    .join(" ");
}

function lookupEnumLabel(table: Record<string, string>, raw: string): string {
  const key = raw.trim().toLowerCase();
  if (key.length === 0 || UNKNOWN_ENUM_PATTERN.test(key)) {
    return "Unknown";
  }
  return Object.hasOwn(table, key) ? table[key] : sentenceCaseWords(key);
}

export function runStateLabel(state: string): string {
  return lookupEnumLabel(RUN_STATE_LABELS, state);
}

export function failureCauseLabel(cause: FailureCauseName): string {
  return FAILURE_CAUSE_LABELS[cause];
}

export function jobRetryLabel(retry: JobRetryName): string {
  return JOB_RETRY_LABELS[retry];
}

export function jobStateLabel(state: string): string {
  return lookupEnumLabel(JOB_STATE_LABELS, state);
}

export function runTriggerLabel(trigger: string): string {
  return lookupEnumLabel(RUN_TRIGGER_LABELS, trigger);
}

export function runCancelReasonLabel(reason: string): string {
  return lookupEnumLabel(RUN_CANCEL_REASON_LABELS, reason);
}

export function workerOsLabel(os: string): string {
  return lookupEnumLabel(WORKER_OS_LABELS, os);
}

export function workerArchLabel(arch: string): string {
  return lookupEnumLabel(WORKER_ARCH_LABELS, arch);
}

export function permissionLabel(method: string): string {
  const trimmed = method.trim();
  if (trimmed.length === 0) {
    return "Unknown permission";
  }
  if (isPermissionedAdminMethod(trimmed)) {
    return PERMISSION_LABELS[trimmed];
  }
  const segment =
    trimmed
      .split("/")
      .filter((part) => part.length > 0)
      .at(-1) ?? "";
  const formatted = sentenceCaseWords(segment);
  return formatted === "Unknown" ? "Unknown permission" : formatted;
}
