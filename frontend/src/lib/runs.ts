import type { ActionResult } from "$app/forms";
import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";
import type { FailureCauseName } from "$lib/failures";
import { formatDuration as formatDurationSeconds } from "$lib/format";
import { assertInvariant, assertNever } from "$lib/invariant";
import { jobStateLabel } from "$lib/labels";
import {
  captureDeleteFocusNeighbors,
  deleteFocusCandidateIds,
  type DeleteFocusNeighbors,
  type DeleteFocusOutcome,
} from "$lib/list-focus";

export type RunPriority = "high" | "normal" | "low";

export type RunPriorityReason =
  | "push"
  | "project_setting"
  | "human_sender"
  | "earlier_human_push"
  | "bot_sender"
  | "started_by_person"
  | "sender_type_unavailable"
  | "bot_actor"
  | "default";

export type RunView = {
  id: string;
  publicId?: string | null;
  projectId: string;
  trigger: string;
  prSenderIsBot?: boolean;
  priority: RunPriority | null;
  priorityReason: RunPriorityReason | null;
  ciSchedule?: { name: string | null; cronExpression: string } | null;
  refName: string;
  headSha: string;
  actor: string;
  state: string;
  cancelReason: string | null;
  failureCause?: FailureCauseName | null;
  supersededByRunId: string | null;
  createdAt: string | null;
  startedAt: string | null;
  finishedAt: string | null;
  activity?: RunActivityView | null;
  inputs?: Record<string, string>;
};

export type RunActivityView = {
  heldSeconds: number;
  waitingSeconds: number;
  runningSeconds: number;
  stateSince: string | null;
  releasedAt: string | null;
};

export type HeldRunCount = { readonly count: number; readonly hasMore: boolean };

export function heldRunCountLabel(held: HeldRunCount): string {
  return `${held.count}${held.hasMore ? "+" : ""}`;
}

export type RunTimes = { held: number; waiting: number; running: number };

export const DISPATCH_INPUTS_MAX = 32;
export const DISPATCH_INPUT_FIELD_PREFIX = "input:";

export type DispatchInputTypeName = "string" | "boolean" | "choice" | "number";

export type DispatchInputSpecView = {
  name: string;
  inputType: DispatchInputTypeName;
  description: string | null;
  defaultValue: string | null;
  required: boolean;
  options: string[];
};

export function formatDispatchInputLabel(name: string): string {
  const words = name
    .split("_")
    .map((part) => part.trim())
    .filter((part) => part.length > 0);
  if (words.length === 0) {
    return name;
  }
  const first = words[0];
  const capitalized = first.charAt(0).toUpperCase() + first.slice(1);
  return [capitalized, ...words.slice(1)].join(" ");
}

export function defaultDispatchInputValues(
  specs: readonly DispatchInputSpecView[],
): Record<string, string> {
  const values: Record<string, string> = {};
  for (const spec of specs) {
    if (spec.defaultValue !== null) {
      values[spec.name] = spec.defaultValue;
    } else if (spec.inputType === "boolean") {
      values[spec.name] = "false";
    } else if (spec.inputType === "choice" && spec.required && spec.options.length > 0) {
      values[spec.name] = spec.options[0];
    } else {
      values[spec.name] = "";
    }
  }
  return values;
}

function isCompatibleDispatchValue(spec: DispatchInputSpecView, value: string): boolean {
  switch (spec.inputType) {
    case "boolean":
      return value === "true" || value === "false";
    case "choice":
      if (value === "") {
        return !spec.required && spec.defaultValue === null;
      }
      return spec.options.includes(value);
    case "number":
      return value === "" || (value.trim() === value && Number.isFinite(Number(value)));
    case "string":
      return true;
  }
}

export function mergeDispatchInputValues(
  previousSpecs: readonly DispatchInputSpecView[],
  previousValues: Readonly<Record<string, string>>,
  nextSpecs: readonly DispatchInputSpecView[],
  overrideValues?: Readonly<Record<string, string>> | null,
): Record<string, string> {
  const previousByName = new Map(previousSpecs.map((spec) => [spec.name, spec]));
  const defaults = defaultDispatchInputValues(nextSpecs);
  const merged: Record<string, string> = {};
  for (const spec of nextSpecs) {
    const override = overrideValues?.[spec.name];
    if (override !== undefined && isCompatibleDispatchValue(spec, override)) {
      merged[spec.name] = override;
      continue;
    }
    const priorSpec = previousByName.get(spec.name);
    const priorValue = previousValues[spec.name];
    if (
      priorSpec !== undefined &&
      priorSpec.inputType === spec.inputType &&
      priorValue !== undefined &&
      isCompatibleDispatchValue(spec, priorValue)
    ) {
      merged[spec.name] = priorValue;
    } else {
      merged[spec.name] = defaults[spec.name];
    }
  }
  return merged;
}

export function pruneUnsetDispatchInputFormData(
  formData: FormData,
  specs: readonly DispatchInputSpecView[],
): void {
  for (const spec of specs) {
    const fieldName = `${DISPATCH_INPUT_FIELD_PREFIX}${spec.name}`;
    const raw = formData.get(fieldName);
    if (typeof raw !== "string" || raw.length > 0) {
      continue;
    }
    if (
      spec.inputType === "number" ||
      spec.inputType === "choice" ||
      (spec.inputType === "string" && !spec.required && spec.defaultValue === null)
    ) {
      formData.delete(fieldName);
    }
  }
}

const DISPATCH_FAILURE_FALLBACK = "The run could not be started. Please try again.";
export const DISPATCH_INPUTS_LOAD_FALLBACK = "Could not load dispatch inputs for this branch.";

function nonEmptyTrimmedString(value: unknown): string | null {
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function dispatchInputsLoadErrorMessage(body: unknown): string {
  assertInvariant(
    DISPATCH_INPUTS_LOAD_FALLBACK.trim().length > 0,
    "dispatch inputs load fallback message must be non-empty",
  );
  if (typeof body === "object" && body !== null) {
    const record = body as Record<string, unknown>;
    const problem = nonEmptyTrimmedString(record.problem);
    if (problem !== null) {
      return problem;
    }
    const error = nonEmptyTrimmedString(record.error);
    if (error !== null) {
      return error;
    }
  }
  return DISPATCH_INPUTS_LOAD_FALLBACK;
}

export type DispatchInputsFetchResult =
  | { readonly ok: true; readonly inputs: DispatchInputSpecView[] }
  | { readonly ok: false; readonly message: string };

export function parseDispatchInputsResponse(ok: boolean, body: unknown): DispatchInputsFetchResult {
  assertInvariant(typeof ok === "boolean", "dispatch inputs response ok flag must be boolean");
  assertInvariant(
    DISPATCH_INPUTS_LOAD_FALLBACK.trim().length > 0,
    "dispatch inputs load fallback message must be non-empty",
  );
  if (!ok) {
    return { ok: false, message: dispatchInputsLoadErrorMessage(body) };
  }
  if (
    typeof body === "object" &&
    body !== null &&
    "inputs" in body &&
    Array.isArray((body as { inputs?: unknown }).inputs)
  ) {
    return {
      ok: true,
      inputs: (body as { inputs: DispatchInputSpecView[] }).inputs,
    };
  }
  return { ok: false, message: DISPATCH_INPUTS_LOAD_FALLBACK };
}

export function dispatchFailureMessage(
  result: Extract<ActionResult, { type: "failure" | "error" }>,
): string {
  if (result.type === "failure") {
    const problem: unknown = result.data?.problem;
    return typeof problem === "string" && problem.trim().length > 0
      ? problem
      : DISPATCH_FAILURE_FALLBACK;
  }
  const { message, errorId } = result.error;
  const problem = message.trim().length > 0 ? message : DISPATCH_FAILURE_FALLBACK;
  return errorId === undefined ? problem : `${problem} Error reference: ${errorId}`;
}

export function isDispatchBranchSynced(branch: string, loadedBranch: string | null): boolean {
  const trimmed = branch.trim();
  return trimmed.length > 0 && loadedBranch !== null && trimmed === loadedBranch;
}

export function branchFromRefName(refName: string): string | null {
  const prefix = "refs/heads/";
  if (!refName.startsWith(prefix) || refName.length === prefix.length) {
    return null;
  }
  return refName.slice(prefix.length);
}

export type RunPriorityContext = Pick<RunView, "priority" | "priorityReason" | "prSenderIsBot">;

const RUN_PRIORITY_REASON_LABELS: Readonly<Record<RunPriorityReason, string | null>> = {
  push: "push",
  project_setting: "project setting",
  human_sender: "human sender",
  earlier_human_push: "earlier push by a person",
  bot_sender: "bot sender",
  started_by_person: "started by a person",
  sender_type_unavailable: "sender type unavailable",
  bot_actor: null,
  default: null,
};

export function runPriorityLabel(run: RunPriorityContext): string {
  const label = `${run.priority} priority`;
  const reason =
    run.priorityReason === null ? null : RUN_PRIORITY_REASON_LABELS[run.priorityReason];
  return reason === null ? label : `${label} (${reason})`;
}

export type RunPriorityBadge = {
  readonly tone: StatusTone;
  readonly label: string;
  readonly title: string;
};

export function runPriorityBadge(run: RunPriorityContext): RunPriorityBadge | null {
  switch (run.priority) {
    case "high":
      return { tone: "warning", label: "High", title: runPriorityLabel(run) };
    case "normal":
      return { tone: "neutral", label: "Normal", title: runPriorityLabel(run) };
    case "low":
      return { tone: "neutral", label: "Low", title: runPriorityLabel(run) };
    case null:
      return null;
  }
}

export function runPriorityRank(priority: RunPriority | null): number {
  switch (priority) {
    case "high":
      return 3;
    case "normal":
      return 2;
    case "low":
      return 1;
    case null:
      return 0;
  }
}

export type JobStatusBadge = {
  readonly tone: StatusTone;
  readonly label: string;
};

export function jobStatusBadge(
  job: Pick<JobView, "state" | "replacedByRunId" | "reusedFromRunId" | "waitsForDeployWorker">,
): JobStatusBadge {
  if (job.replacedByRunId !== undefined) {
    return { tone: "neutral", label: "Replaced" };
  }
  if (job.reusedFromRunId !== undefined) {
    return { tone: stateTone(job.state), label: "Reused" };
  }
  if (job.waitsForDeployWorker === true) {
    return { tone: stateTone(job.state), label: "Waiting for a deploy worker" };
  }
  return { tone: stateTone(job.state), label: jobStateLabel(job.state) };
}

export const RUN_JOBS_MAX = 512;

assertInvariant(Number.isInteger(RUN_JOBS_MAX), "RUN_JOBS_MAX must be an integer");
assertInvariant(RUN_JOBS_MAX > 0, "RUN_JOBS_MAX must be positive");

const FAILING_JOB_STATES = new Set(["failed", "crashed", "timed_out", "worker_lost", "incomplete"]);

export function isFailingJobState(state: string): boolean {
  return FAILING_JOB_STATES.has(state);
}

export type NetworkFailureSummary =
  | { readonly kind: "none" }
  | {
      readonly kind: "partial";
      readonly networkOnlyCount: number;
      readonly failingCount: number;
    }
  | {
      readonly kind: "all";
      readonly networkOnlyCount: number;
    };

export function isNetworkOnlyFailure(
  job: Pick<JobView, "state" | "networkFailure" | "lostLeaseTerminal">,
): boolean {
  assertInvariant(typeof job.state === "string", "job state must be a string");
  assertInvariant(job.state.trim().length > 0, "job state must be non-empty");
  return (
    isFailingJobState(job.state) && job.networkFailure === true && job.lostLeaseTerminal !== true
  );
}

export function summarizeNetworkFailures(
  failingJobs: readonly Pick<JobView, "state" | "networkFailure" | "lostLeaseTerminal">[],
): NetworkFailureSummary {
  assertInvariant(
    failingJobs.length <= RUN_JOBS_MAX,
    `failing job count ${failingJobs.length} exceeds RUN_JOBS_MAX (${RUN_JOBS_MAX})`,
  );
  const failingCount = failingJobs.length;
  let networkOnlyCount = 0;
  for (const job of failingJobs) {
    assertInvariant(
      isFailingJobState(job.state),
      `summarizeNetworkFailures expects failing jobs, got state ${job.state}`,
    );
    if (isNetworkOnlyFailure(job)) {
      networkOnlyCount += 1;
    }
  }
  assertInvariant(networkOnlyCount >= 0, "networkOnlyCount must be non-negative");
  assertInvariant(
    networkOnlyCount <= failingCount,
    "networkOnlyCount must not exceed failingCount",
  );
  if (networkOnlyCount === 0) {
    return { kind: "none" };
  }
  if (networkOnlyCount === failingCount) {
    assertInvariant(networkOnlyCount > 0, "all-network summary requires at least one failing job");
    return { kind: "all", networkOnlyCount };
  }
  assertInvariant(
    networkOnlyCount < failingCount,
    "partial-network summary requires non-network failing jobs",
  );
  return { kind: "partial", networkOnlyCount, failingCount };
}

export function networkFailureBannerGuidance(
  summary: NetworkFailureSummary,
  runState: string,
): string | null {
  assertInvariant(typeof runState === "string", "runState must be a string");
  assertInvariant(runState.trim().length > 0, "runState must be non-empty");
  switch (summary.kind) {
    case "none":
    case "partial":
      return null;
    case "all": {
      assertInvariant(
        Number.isInteger(summary.networkOnlyCount),
        "networkOnlyCount must be an integer",
      );
      assertInvariant(summary.networkOnlyCount > 0, "all-network summary must be non-empty");
      const canRerunFailedRun = runState === "failed" || runState === "cancelled";
      if (canRerunFailedRun) {
        return summary.networkOnlyCount === 1
          ? "This failing job hit a transient network fetch — safe to rerun failed jobs"
          : "All failing jobs hit transient network fetches — safe to rerun failed jobs";
      }
      return summary.networkOnlyCount === 1
        ? "This failing job hit a transient network fetch"
        : "All failing jobs so far hit transient network fetches";
    }
    default:
      return assertNever(summary, "NetworkFailureSummary");
  }
}

export type JobResourceUsageView = {
  peakMemoryMib: number | null;
  cpuTimeMs: string | null;
  cpuCoresMillicores: number | null;
  wallTimeMs: string | null;
};

export type JobExpectedSizeSourceName = "default" | "measured" | "unknown";

export type JobExpectedSizeView = {
  memoryMib: number;
  coresMillicores: number;
  memorySampleCount: number;
  coresSampleCount: number;
  memorySource: JobExpectedSizeSourceName;
  coresSource: JobExpectedSizeSourceName;
};

export type JobRetryName = "automatic" | "setting" | "manual" | "given_back";

export type JobEarlierAttemptView = {
  attempt: number;
  cause: FailureCauseName;
  line: string | null;
  workerName: string;
  retry: JobRetryName;
  retriedAt: string | null;
};

export type JobView = {
  id: string;
  publicId?: string | null;
  name: string;
  kind: string;
  state: string;
  attempt: number;
  maxAttempts: number;
  workerId: string | null;
  waitReason?: string | null;
  placement?: string | null;
  measuredSize?: JobResourceUsageView | null;
  expectedSize?: JobExpectedSizeView | null;
  exitCode: number | null;
  summary: string | null;
  networkFailure?: boolean;
  failureCause?: FailureCauseName | null;
  failureLine?: string | null;
  earlierAttempts?: JobEarlierAttemptView[];
  retryAt?: string | null;
  lostOnWorkers?: string[];
  lostLeaseTerminal?: boolean;
  replacedByRunId?: string;
  reusedFromRunId?: string;
  leaseExpiresAt: string | null;
  createdAt: string | null;
  updatedAt: string | null;
  startedAt: string | null;
  finishedAt: string | null;
  dependsOn: string[];
  waitsForDeployWorker?: boolean;
};

export const LOST_LEASE_REQUEUES_MAX = 2;

export function formatRetryCountdown(
  retryAt: string | null | undefined,
  now: Date = new Date(),
): string | null {
  if (!retryAt) {
    return null;
  }
  const deadlineMs = Date.parse(retryAt);
  if (!Number.isFinite(deadlineMs)) {
    return null;
  }
  const remainingMs = deadlineMs - now.getTime();
  if (remainingMs <= 0) {
    return null;
  }
  const totalSeconds = Math.ceil(remainingMs / 1_000);
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return `${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
}

export function jobLostWorkers(job: JobView): string[] {
  return job.lostOnWorkers ?? [];
}

export function lostLeaseRequeues(job: JobView): number {
  const lost = jobLostWorkers(job).length;
  return job.lostLeaseTerminal === true ? Math.max(0, lost - 1) : lost;
}

export type JobWait =
  | { readonly kind: "backoff"; readonly countdown: string }
  | { readonly kind: "worker"; readonly reason: string }
  | { readonly kind: "lost_lease" };

const RECOVERY_REASON_PREFIXES = ["retry backoff", "lost lease on "];
const ROUTINE_REASON_PREFIXES = [
  "run is held",
  "waiting behind ",
  "waiting for job ",
  "waiting for jobs ",
  "waiting for next worker poll",
  "waiting for upstream dependencies",
  "waiting with ",
];
const NO_WORKER_WAIT_PREFIXES = [...RECOVERY_REASON_PREFIXES, ...ROUTINE_REASON_PREFIXES];
const GATED_REASON = /^waiting for \S+: /;

export function jobWait(job: JobView, now: Date = new Date()): JobWait | null {
  if (job.state !== "queued") {
    return null;
  }
  const countdown = formatRetryCountdown(job.retryAt, now);
  if (countdown !== null) {
    return { kind: "backoff", countdown };
  }
  const reason = (job.waitReason ?? "").trim();
  if (reason.length > 0 && !NO_WORKER_WAIT_PREFIXES.some((prefix) => reason.startsWith(prefix))) {
    return { kind: "worker", reason };
  }
  if (jobLostWorkers(job).length > 0 && job.waitsForDeployWorker !== true) {
    return { kind: "lost_lease" };
  }
  return null;
}

export function isRecovering(job: JobView, now: Date = new Date()): boolean {
  const kind = jobWait(job, now)?.kind;
  return kind === "backoff" || kind === "lost_lease";
}

function jobWaitLine(job: JobView, wait: JobWait): string {
  const names = jobLostWorkers(job).join(", ");
  const requeued = `requeued ${lostLeaseRequeues(job)}/${LOST_LEASE_REQUEUES_MAX}`;
  switch (wait.kind) {
    case "backoff": {
      const next =
        `retry backoff — next attempt in ${wait.countdown} ` +
        `(attempt ${job.attempt + 1}/${job.maxAttempts})`;
      return names === "" ? next : `${next}; lost lease on ${names} (${requeued})`;
    }
    case "worker":
      return wait.reason;
    case "lost_lease":
      return `lost lease on ${names} — ${requeued}, preferring fallback worker`;
  }
}

export function deployWaitText(jobs: readonly JobView[]): string | null {
  const names = jobs.filter((job) => job.waitsForDeployWorker === true).map((job) => job.name);
  if (names.length === 0) {
    return null;
  }
  return names.length === 1
    ? `Step ${names[0]} waits for a deploy worker.`
    : `Steps ${names.join(", ")} wait for a deploy worker.`;
}

export function queuedWaitJobs(jobs: readonly JobView[], now: Date = new Date()): JobView[] {
  return jobs.filter((job) => jobWait(job, now) !== null);
}

export type WaitGroup = { reason: string; names: string[] };

const CODE_RULE_WAIT_MARKER = "does not accept this commit:";

export function hasCodeRuleWaitReason(jobs: readonly JobView[]): boolean {
  return queuedWaitJobs(jobs).some(
    (job) => job.waitReason?.includes(CODE_RULE_WAIT_MARKER) === true,
  );
}

export function groupWaitReasons(jobs: readonly JobView[], now: Date = new Date()): WaitGroup[] {
  const groups = new Map<string, string[]>();
  for (const job of jobs) {
    const wait = jobWait(job, now);
    if (wait === null) {
      continue;
    }
    const reason = jobWaitLine(job, wait);
    const names = groups.get(reason);
    if (names === undefined) {
      groups.set(reason, [job.name]);
    } else {
      names.push(job.name);
    }
  }
  return [...groups].map(([reason, names]) => ({ reason, names }));
}

export type WaitReasonKind = "held" | "released" | "gated" | "waiting";

export function classifyWaitReason(reason: string | null | undefined): WaitReasonKind {
  const normalized = (reason ?? "").trim().toLowerCase();
  if (normalized.startsWith("held from ")) {
    return "held";
  }
  if (normalized.startsWith("released by ")) {
    return "released";
  }
  if (GATED_REASON.test(normalized)) {
    return "gated";
  }
  return "waiting";
}

function recoveryBannerTitle(jobs: readonly JobView[], now: Date): string {
  if (jobs.length > 1) {
    return jobs.every((job) => isRecovering(job, now))
      ? `${jobs.length} queued jobs waiting on recovery`
      : `${jobs.length} queued jobs waiting on recovery or workers`;
  }
  return jobLostWorkers(jobs[0]).length === 0
    ? `Job ${jobs[0].name} is waiting on retry backoff`
    : `Job ${jobs[0].name} is waiting on recovery`;
}

export function waitBannerTitle(jobs: readonly JobView[], now: Date = new Date()): string {
  assertInvariant(jobs.length > 0, "a wait banner needs at least one waiting job");
  if (jobs.some((job) => isRecovering(job, now))) {
    return recoveryBannerTitle(jobs, now);
  }
  const kinds = new Set(jobs.map((job) => classifyWaitReason(job.waitReason)));
  const singleKind = kinds.size === 1 ? [...kinds][0] : "waiting";
  if (jobs.length === 1) {
    const name = jobs[0].name;
    switch (singleKind) {
      case "held":
        return `Job ${name} is held from a worker`;
      case "released":
        return `Job ${name} was released back to the queue`;
      case "gated":
        return `Job ${name} is waiting for a gated worker`;
      case "waiting":
        return `Job ${name} is waiting for a worker`;
    }
  }
  switch (singleKind) {
    case "held":
      return `${jobs.length} queued jobs are held from workers`;
    case "released":
      return `${jobs.length} queued jobs were released back to the queue`;
    case "gated":
      return `${jobs.length} queued jobs are waiting for gated workers`;
    case "waiting":
      return `${jobs.length} queued jobs are waiting for a worker`;
  }
}

export function jobWaitLabel(reason: string | null | undefined): string {
  switch (classifyWaitReason(reason)) {
    case "held":
      return "Held from worker";
    case "released":
      return "Released back to queue";
    case "gated":
      return "Waiting for gated worker";
    case "waiting":
      return "Waiting for worker";
  }
}

export function jobPlaceholderText(job: JobView, now: Date = new Date()): string {
  if (job.state !== "queued") {
    return "No output yet.";
  }
  const wait = jobWait(job, now);
  const names = jobLostWorkers(job).join(", ");
  if (wait?.kind === "backoff") {
    const next =
      `Waiting for retry backoff — eligible for lease in ${wait.countdown} ` +
      `(attempt ${job.attempt + 1} of ${job.maxAttempts}).`;
    return names === ""
      ? next
      : `${next} Previous lease lost on ${names}; preferring online fallback workers.`;
  }
  if (wait?.kind === "lost_lease") {
    return (
      `Waiting for worker after lost lease on ${names} ` +
      `(requeued ${lostLeaseRequeues(job)} of ${LOST_LEASE_REQUEUES_MAX}); ` +
      "preferring online fallback workers."
    );
  }
  return job.waitsForDeployWorker ? "Waiting for a deploy worker…" : "Waiting for a worker…";
}

function formatSizeMib(mib: number | null | undefined): string | null {
  if (mib === null || mib === undefined || !Number.isFinite(mib) || mib <= 0) {
    return null;
  }
  return mib >= 1024 ? `${(mib / 1024).toFixed(1)} GiB` : `${mib} MiB`;
}

function formatSizeCores(millicores: number | null | undefined): string | null {
  if (
    millicores === null ||
    millicores === undefined ||
    !Number.isFinite(millicores) ||
    millicores <= 0
  ) {
    return null;
  }
  const value = (millicores / 1000).toFixed(1);
  return `${value} ${value === "1.0" ? "core" : "cores"}`;
}

function formatSizeMillis(rawMs: string | null | undefined): string | null {
  if (rawMs === null || rawMs === undefined) {
    return null;
  }
  const ms = Number(rawMs);
  if (!Number.isFinite(ms) || ms <= 0) {
    return null;
  }
  if (ms < 1000) {
    return `${Math.round(ms)}ms`;
  }
  if (ms < 59_950) {
    return `${(ms / 1000).toFixed(1)}s`;
  }
  const totalSeconds = Math.round(ms / 1000);
  const minutes = Math.floor(totalSeconds / 60);
  const remSeconds = totalSeconds % 60;
  return `${minutes}m ${remSeconds}s`;
}

function formatExpectedSource(
  source: JobExpectedSizeSourceName,
  sampleCount: number,
): string | null {
  if (source === "measured") {
    return sampleCount === 1
      ? "90th percentile from 1 run"
      : `90th percentile from ${sampleCount} runs`;
  }
  if (source === "default") {
    return "default estimate";
  }
  return null;
}

function measuredPeakParts(usage: JobResourceUsageView): string[] {
  const parts: string[] = [];
  const mem = formatSizeMib(usage.peakMemoryMib);
  if (mem !== null) {
    parts.push(`${mem} peak memory`);
  }
  const cores = formatSizeCores(usage.cpuCoresMillicores);
  if (cores !== null) {
    parts.push(cores);
  }
  return parts;
}

export function formatJobMeasuredSize(
  usage: JobResourceUsageView | null | undefined,
): string | null {
  if (usage === null || usage === undefined) {
    return null;
  }
  const parts = measuredPeakParts(usage);
  const cpu = formatSizeMillis(usage.cpuTimeMs);
  if (cpu !== null) {
    parts.push(`${cpu} CPU time`);
  }
  const wall = formatSizeMillis(usage.wallTimeMs);
  if (wall !== null) {
    parts.push(`${wall} wall time`);
  }
  return parts.length > 0 ? parts.join(", ") : null;
}

export function formatJobMeasuredSummary(
  usage: JobResourceUsageView | null | undefined,
): string | null {
  if (usage === null || usage === undefined) {
    return null;
  }
  const parts = measuredPeakParts(usage);
  return parts.length > 0 ? parts.join(", ") : formatJobMeasuredSize(usage);
}

function withOrigin(size: string, origin: string | null): string {
  return origin === null ? size : `${size} (${origin})`;
}

export function formatJobExpectedSize(
  expected: JobExpectedSizeView | null | undefined,
): string | null {
  if (expected === null || expected === undefined) {
    return null;
  }
  const mem = formatSizeMib(expected.memoryMib);
  const cores = formatSizeCores(expected.coresMillicores);
  const memOrigin = formatExpectedSource(expected.memorySource, expected.memorySampleCount);
  const coresOrigin = formatExpectedSource(expected.coresSource, expected.coresSampleCount);
  if (mem !== null && cores !== null && memOrigin === coresOrigin) {
    return withOrigin(`${mem} memory, ${cores}`, memOrigin);
  }
  const parts: string[] = [];
  if (mem !== null) {
    parts.push(withOrigin(`${mem} memory`, memOrigin));
  }
  if (cores !== null) {
    parts.push(withOrigin(cores, coresOrigin));
  }
  return parts.length > 0 ? parts.join(", ") : null;
}

export function formatJobExpectedSummary(
  expected: JobExpectedSizeView | null | undefined,
): string | null {
  if (expected === null || expected === undefined) {
    return null;
  }
  const parts: string[] = [];
  const mem = formatSizeMib(expected.memoryMib);
  if (mem !== null) {
    parts.push(`${mem} memory`);
  }
  const cores = formatSizeCores(expected.coresMillicores);
  if (cores !== null) {
    parts.push(cores);
  }
  return parts.length > 0 ? parts.join(", ") : null;
}

export type LogStreamName = "stdout" | "stderr" | "system";
export type BadgedLogStreamName = Exclude<LogStreamName, "stdout">;

export type LogStreamBadge =
  | { readonly stream: "stderr"; readonly label: "[stderr]" }
  | { readonly stream: "system"; readonly label: "[system]" };

const STREAM_BADGE_BASE_CLASS =
  "inline-block whitespace-nowrap rounded border px-1.5 py-px text-[11px] font-medium " +
  "leading-tight";

function assertNeverLogStream(stream: never): never {
  throw new Error(`Invariant violation: unexpected LogStreamName ${String(stream)}`);
}

export function streamBadge(stream: LogStreamName): LogStreamBadge | null {
  switch (stream) {
    case "stdout":
      return null;
    case "stderr":
      return { stream: "stderr", label: "[stderr]" };
    case "system":
      return { stream: "system", label: "[system]" };
    default:
      return assertNeverLogStream(stream);
  }
}

export function streamBadgeClass(stream: BadgedLogStreamName): string {
  switch (stream) {
    case "stderr":
      return (
        `${STREAM_BADGE_BASE_CLASS} border-status-neutral-border bg-status-neutral-bg ` +
        "text-status-neutral-text"
      );
    case "system":
      return (
        `${STREAM_BADGE_BASE_CLASS} border-status-warning-border bg-status-warning-bg ` +
        "text-status-warning-text"
      );
    default:
      return assertNeverLogStream(stream);
  }
}

export type LogChunkView = {
  receivedAt?: string;
  jobId: string;
  seq: string;
  stream: LogStreamName;
  data: string;
};

export const ANNOTATION_STYLES_BY_PRIORITY = ["error", "warning", "success", "info"] as const;

export type AnnotationStyle = (typeof ANNOTATION_STYLES_BY_PRIORITY)[number];

export type RunAnnotationView = {
  id: string;
  runId: string;
  jobId: string;
  context: string;
  style: AnnotationStyle;
  markdown: string;
  createdAt: string | null;
  updatedAt: string | null;
};

export type RunSnapshot = {
  run: RunView;
  jobs: JobView[];
};

const TERMINAL_RUN_STATES = new Set(["succeeded", "failed", "cancelled"]);
const RERUNNABLE_JOB_STATES = new Set(["failed", "cancelled", "timed_out", "worker_lost"]);

export const RUN_STATES = [
  "held",
  "pending",
  "waiting",
  "running",
  "succeeded",
  "failed",
  "cancelled",
] as const;
export type RunStateFilter = (typeof RUN_STATES)[number];

export const RUN_TRIGGERS = ["push", "pull_request", "manual", "schedule", "idle"] as const;
export type RunTriggerFilter = (typeof RUN_TRIGGERS)[number];

export type RunsFilters = {
  projectId: string | null;
  state: RunStateFilter | null;
  branch: string | null;
  trigger: RunTriggerFilter | null;
  actor: string | null;
  sha: string | null;
};

export type RunsTextFilters = Pick<RunsFilters, "branch" | "actor" | "sha">;
export type RunsTextDrafts = Record<keyof RunsTextFilters, string>;
export type PendingTextFilterFields = Record<keyof RunsTextFilters | "any", boolean>;

export function pendingTextFilterFields(
  drafts: RunsTextDrafts,
  applied: RunsTextFilters,
): PendingTextFilterFields {
  const branch = normalizeBranchFilter(drafts.branch) !== applied.branch;
  const actor = normalizeActorFilter(drafts.actor) !== applied.actor;
  const sha = normalizeShaFilter(drafts.sha) !== applied.sha;
  return { branch, actor, sha, any: branch || actor || sha };
}

const GIT_REF_REST_PATTERN = /^[A-Za-z0-9._/-]+$/;
const GITHUB_LOGIN_PATTERN = /^[A-Za-z0-9]([A-Za-z0-9-]{0,37}[A-Za-z0-9])?$/;
const COMMIT_PREFIX_PATTERN = /^[0-9a-f]{4,40}$/;
const GIT_REF_MAX_LEN = 255;

export type RunsPaging =
  { state: "more"; nextShow: number } | { state: "capped" } | { state: "complete" };

export const RUNS_SHOW_STEP = 100;
export const RUNS_SHOW_MAX = 100_000;

const RUNS_SHOW_RAW_CHARS_MAX = 18;
const RUNS_SHOW_MAX_DIGITS = String(RUNS_SHOW_MAX).length;

export function parseRunsShow(raw: string | null): number {
  if (
    raw === null ||
    raw.length === 0 ||
    raw.length > RUNS_SHOW_RAW_CHARS_MAX ||
    !/^[1-9][0-9]*$/.test(raw)
  ) {
    return RUNS_SHOW_STEP;
  }
  if (raw.length > RUNS_SHOW_MAX_DIGITS) {
    return RUNS_SHOW_MAX;
  }
  return Math.min(Number(raw), RUNS_SHOW_MAX);
}

export function runsPaging(show: number, hasOlder: boolean): RunsPaging {
  if (!hasOlder) {
    return { state: "complete" };
  }
  if (show >= RUNS_SHOW_MAX) {
    return { state: "capped" };
  }
  return { state: "more", nextShow: Math.min(show + RUNS_SHOW_STEP, RUNS_SHOW_MAX) };
}

export function isTerminalRun(state: string): boolean {
  return TERMINAL_RUN_STATES.has(state);
}

export function runTimes(run: RunView, now: Date): RunTimes | null {
  const activity = run.activity;
  if (activity === undefined || activity === null) {
    return null;
  }
  const sinceMs = activity.stateSince === null ? Number.NaN : Date.parse(activity.stateSince);
  const elapsed = Number.isNaN(sinceMs) ? 0 : Math.max(0, (now.getTime() - sinceMs) / 1000);
  return {
    held: activity.heldSeconds + (run.state === "held" ? elapsed : 0),
    waiting:
      activity.waitingSeconds + (run.state === "pending" || run.state === "waiting" ? elapsed : 0),
    running: activity.runningSeconds + (run.state === "running" ? elapsed : 0),
  };
}

export function formatRunSeconds(seconds: number | null | undefined): string {
  return seconds === null || seconds === undefined
    ? "—"
    : formatDurationSeconds(Math.floor(seconds));
}

export function isRerunnableJob(state: string): boolean {
  return RERUNNABLE_JOB_STATES.has(state);
}

export function parseRunStateFilter(raw: string | null | undefined): RunStateFilter | null {
  if (raw === null || raw === undefined) {
    return null;
  }
  const normalized = raw.trim().toLowerCase();
  return RUN_STATES.find((state) => state === normalized) ?? null;
}

export function parseRunTriggerFilter(raw: string | null | undefined): RunTriggerFilter | null {
  if (raw === null || raw === undefined) {
    return null;
  }
  const normalized = raw.trim().toLowerCase().replace(/-/g, "_");
  return RUN_TRIGGERS.find((trigger) => trigger === normalized) ?? null;
}

export function triggerFilterParam(trigger: RunTriggerFilter): string {
  return trigger.replace(/_/g, "-");
}

export function normalizeBranchFilter(raw: string | null | undefined): string | null {
  if (raw === null || raw === undefined) {
    return null;
  }
  const trimmed = raw.trim();
  return trimmed.length === 0 ? null : trimmed;
}

export function runFilterRef(value: string): string {
  return value.startsWith("refs/") ? value : `refs/heads/${value}`;
}

export function isValidBranchFilter(value: string): boolean {
  const normalized = runFilterRef(value);
  const rest = normalized.slice("refs/".length);
  if (
    rest.length === 0 ||
    normalized.length > GIT_REF_MAX_LEN ||
    normalized.includes("..") ||
    normalized.includes("//") ||
    normalized.endsWith("/")
  ) {
    return false;
  }
  return GIT_REF_REST_PATTERN.test(rest);
}

export function normalizeActorFilter(raw: string | null | undefined): string | null {
  if (raw === null || raw === undefined) {
    return null;
  }
  const trimmed = raw.trim();
  return trimmed.length === 0 ? null : trimmed;
}

export function isValidActorFilter(value: string): boolean {
  const base = value.endsWith("[bot]") ? value.slice(0, -"[bot]".length) : value;
  return GITHUB_LOGIN_PATTERN.test(base) && !base.includes("--");
}

export function normalizeShaFilter(raw: string | null | undefined): string | null {
  if (raw === null || raw === undefined) {
    return null;
  }
  const trimmed = raw.trim().toLowerCase();
  return trimmed.length === 0 ? null : trimmed;
}

export function isValidShaFilter(value: string): boolean {
  return COMMIT_PREFIX_PATTERN.test(value);
}

function resolveValidTextFilterDraft(
  rawDraft: string,
  currentValue: string | null | undefined,
  normalize: (raw: string | null | undefined) => string | null,
  isValid: (value: string) => boolean,
): string | null {
  assertInvariant(typeof rawDraft === "string", "text filter draft must be a string");
  assertInvariant(
    currentValue === null || currentValue === undefined || typeof currentValue === "string",
    "current text filter must be a string, null, or undefined",
  );
  const normalized = normalize(rawDraft);
  if (normalized === null) {
    return null;
  }
  if (isValid(normalized)) {
    return normalized;
  }
  return currentValue ?? null;
}

export function mergeValidTextFilterDrafts(
  current: RunsFilters,
  drafts: RunsTextDrafts,
): RunsFilters {
  assertInvariant(
    current !== null && typeof current === "object",
    "current filters must be an object",
  );
  assertInvariant(drafts !== null && typeof drafts === "object", "text drafts must be an object");
  return {
    ...current,
    branch: resolveValidTextFilterDraft(
      drafts.branch,
      current.branch,
      normalizeBranchFilter,
      isValidBranchFilter,
    ),
    actor: resolveValidTextFilterDraft(
      drafts.actor,
      current.actor,
      normalizeActorFilter,
      isValidActorFilter,
    ),
    sha: resolveValidTextFilterDraft(drafts.sha, current.sha, normalizeShaFilter, isValidShaFilter),
  };
}

export function buildRunsFilterLinkUrl(
  current: RunsFilters,
  drafts: RunsTextDrafts,
  overrides: Partial<RunsFilters>,
): string {
  assertInvariant(
    overrides !== null && typeof overrides === "object",
    "filter overrides must be an object",
  );
  const url = buildRunsUrl({ ...mergeValidTextFilterDrafts(current, drafts), ...overrides });
  assertInvariant(url === "/runs" || url.startsWith("/runs?"), `unexpected runs url: ${url}`);
  return url;
}

export function buildRunsUrl(filters: Partial<RunsFilters>, show?: number): string {
  const params = new URLSearchParams();
  if (filters.projectId !== undefined && filters.projectId !== null) {
    params.set("project", filters.projectId);
  }
  if (filters.state !== undefined && filters.state !== null) {
    params.set("state", filters.state);
  }
  if (filters.branch !== undefined && filters.branch !== null) {
    params.set("branch", filters.branch);
  }
  if (filters.trigger !== undefined && filters.trigger !== null) {
    params.set("trigger", triggerFilterParam(filters.trigger));
  }
  if (filters.actor !== undefined && filters.actor !== null) {
    params.set("actor", filters.actor);
  }
  if (filters.sha !== undefined && filters.sha !== null) {
    params.set("sha", filters.sha);
  }
  if (show !== undefined) {
    params.set("show", String(show));
  }
  const query = params.toString();
  return query === "" ? "/runs" : `/runs?${query}`;
}

export const RUNS_FILTER_FALLBACK_ID = "runs-filter-project";
export const RUNS_RELEASE_BANNER_LINK_ID = "runs-release-banner-link";

export function releaseRunButtonId(runId: string): string {
  assertInvariant(runId.trim().length > 0, "runId must be non-empty");
  return `release-run-${runId}`;
}

export function runRowLinkId(runId: string): string {
  assertInvariant(runId.trim().length > 0, "runId must be non-empty");
  return `run-link-${runId}`;
}

export const RUN_HINT_KINDS = Object.freeze(["failure-cause", "shadow", "bot-prs-held"] as const);

export type RunHintKind = (typeof RUN_HINT_KINDS)[number];

export type RunHintState =
  | { readonly kind: "closed" }
  | { readonly kind: "open"; readonly runId: string; readonly hintKind: RunHintKind };

export const CLOSED_RUN_HINT_STATE: RunHintState = Object.freeze({ kind: "closed" });

export interface RunHintEscapeKeyEvent {
  readonly key: string;
  readonly altKey: boolean;
  readonly ctrlKey: boolean;
  readonly metaKey: boolean;
  readonly shiftKey: boolean;
  readonly isComposing: boolean;
  readonly defaultPrevented: boolean;
}

export type RunHintRowContext = Pick<RunView, "id" | "projectId" | "state" | "failureCause">;

export type RunHintProjectContext = {
  readonly mode?: string | null;
  readonly holdBotPullRequests?: boolean;
};

export function isRunHintKind(value: unknown): value is RunHintKind {
  return value === "failure-cause" || value === "shadow" || value === "bot-prs-held";
}

function assertValidRunHintId(runId: string): void {
  assertInvariant(
    typeof runId === "string" && runId.length > 0 && !/\s/.test(runId),
    `runId must be a non-empty string without whitespace, got ${JSON.stringify(runId)}`,
  );
}

function assertValidRunHintKind(hintKind: RunHintKind): void {
  assertInvariant(isRunHintKind(hintKind), `unknown RunHintKind: ${String(hintKind)}`);
}

function assertValidRunHintState(state: RunHintState): void {
  assertInvariant(state !== null && typeof state === "object", "RunHintState must be an object");
  if (state.kind === "closed") {
    return;
  }
  assertInvariant(
    state.kind === "open",
    `unknown RunHintState kind: ${String((state as { kind?: unknown }).kind)}`,
  );
  assertValidRunHintId(state.runId);
  assertValidRunHintKind(state.hintKind);
}

export function runHintNoteId(runId: string, hintKind: RunHintKind): string {
  assertValidRunHintId(runId);
  assertValidRunHintKind(hintKind);
  const noteId = `run-${hintKind}-hint-${runId}`;
  assertInvariant(!/\s/.test(noteId), `run hint note id must not contain whitespace: ${noteId}`);
  return noteId;
}

export function isRunHintOpen(state: RunHintState, runId: string, hintKind: RunHintKind): boolean {
  assertValidRunHintState(state);
  assertValidRunHintId(runId);
  assertValidRunHintKind(hintKind);
  return state.kind === "open" && state.runId === runId && state.hintKind === hintKind;
}

export function toggleRunHintState(
  state: RunHintState,
  runId: string,
  hintKind: RunHintKind,
): RunHintState {
  assertValidRunHintState(state);
  assertValidRunHintId(runId);
  assertValidRunHintKind(hintKind);
  const next: RunHintState = isRunHintOpen(state, runId, hintKind)
    ? CLOSED_RUN_HINT_STATE
    : { kind: "open", runId, hintKind };
  assertValidRunHintState(next);
  return next;
}

function runHasHint(
  run: RunHintRowContext,
  project: RunHintProjectContext | undefined,
  hintKind: RunHintKind,
): boolean {
  assertValidRunHintId(run.id);
  assertValidRunHintKind(hintKind);
  switch (hintKind) {
    case "failure-cause":
      return run.failureCause !== null && run.failureCause !== undefined;
    case "shadow":
      return project?.mode === "shadow";
    case "bot-prs-held":
      return run.state === "held" && project?.holdBotPullRequests === true;
    default:
      return assertNever(hintKind, "RunHintKind");
  }
}

export function resolveRunHintState(
  state: RunHintState,
  runs: readonly RunHintRowContext[],
  projectSummaries: Readonly<Record<string, RunHintProjectContext>>,
): RunHintState {
  assertValidRunHintState(state);
  assertInvariant(Array.isArray(runs), "runs must be an array");
  assertInvariant(
    runs.length <= RUNS_SHOW_MAX,
    `runs length ${runs.length} exceeds RUNS_SHOW_MAX (${RUNS_SHOW_MAX})`,
  );
  assertInvariant(
    projectSummaries !== null && typeof projectSummaries === "object",
    "projectSummaries must be an object",
  );
  if (state.kind === "closed") {
    return CLOSED_RUN_HINT_STATE;
  }
  for (let index = 0; index < runs.length; index += 1) {
    const run = runs[index];
    if (run.id !== state.runId) {
      continue;
    }
    const project = Object.hasOwn(projectSummaries, run.projectId)
      ? projectSummaries[run.projectId]
      : undefined;
    return runHasHint(run, project, state.hintKind) ? state : CLOSED_RUN_HINT_STATE;
  }
  return CLOSED_RUN_HINT_STATE;
}

export function shouldDismissRunHintOnKeydown(
  event: RunHintEscapeKeyEvent,
  state: RunHintState,
  hasExternalOpenDialog: boolean,
): boolean {
  assertValidRunHintState(state);
  assertInvariant(typeof event.key === "string", "keydown event.key must be a string");
  assertInvariant(
    typeof hasExternalOpenDialog === "boolean",
    "hasExternalOpenDialog must be a boolean",
  );
  if (state.kind === "closed" || hasExternalOpenDialog) {
    return false;
  }
  if (event.key !== "Escape") {
    return false;
  }
  if (event.defaultPrevented || event.isComposing) {
    return false;
  }
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) {
    return false;
  }
  return true;
}

export function captureHeldRunFocusNeighbors(
  heldRunIds: readonly string[],
  releasingRunId: string,
): DeleteFocusNeighbors {
  const index = heldRunIds.indexOf(releasingRunId);
  const nearbyRunIds = index === -1 ? [] : heldRunIds.slice(Math.max(0, index - 1), index + 2);
  return captureDeleteFocusNeighbors(nearbyRunIds, releasingRunId);
}

export function releaseRunFocusCandidateIds(
  neighbors: DeleteFocusNeighbors,
  outcome: DeleteFocusOutcome,
  firstHeldRunId: string | null,
): string[] {
  return [
    ...deleteFocusCandidateIds(neighbors, outcome, firstHeldRunId).map(releaseRunButtonId),
    runRowLinkId(neighbors.deletingId),
    RUNS_RELEASE_BANNER_LINK_ID,
    RUNS_FILTER_FALLBACK_ID,
  ];
}

export type HeldRunRelease =
  | { kind: "released"; runId: string }
  | { kind: "started_another"; runId: string; startedRunId: string };

export function dismissReleaseBannerFocusCandidateIds(
  release: HeldRunRelease | null,
  firstVisibleRunId: string | null,
): string[] {
  const runIds: string[] = [];
  if (release !== null) {
    runIds.push(release.runId);
    if (release.kind === "started_another") {
      runIds.push(release.startedRunId);
    }
  }
  if (firstVisibleRunId !== null) {
    runIds.push(firstVisibleRunId);
  }
  return [...new Set(runIds.map(runRowLinkId)), RUNS_FILTER_FALLBACK_ID];
}

export function formatWorkerLabel(
  workerId: string | null,
  workerNames: Record<string, string>,
): string | null {
  if (workerId === null) {
    return null;
  }
  if (workerId.trim().length === 0) {
    throw new Error("Invariant violation: workerId must be non-empty");
  }
  if (Object.hasOwn(workerNames, workerId)) {
    const name = workerNames[workerId].trim();
    if (name.length > 0) {
      return name;
    }
  }
  return `worker #${workerId}`;
}

export function stateTone(state: string): StatusTone {
  switch (state) {
    case "succeeded":
      return "ok";
    case "failed":
    case "crashed":
    case "timed_out":
    case "worker_lost":
      return "error";
    case "cancelled":
    case "preempted":
    case "skipped":
    case "held":
      return "neutral";
    case "running":
    case "leased":
      return "info";
    default:
      return "warning";
  }
}

export function shortSha(sha: string): string {
  return sha.slice(0, 12);
}

export function formatDuration(startIso: string | null, endIso: string | null, now: Date): string {
  if (startIso === null) {
    return "—";
  }
  const startMs = new Date(startIso).getTime();
  const endMs = endIso === null ? now.getTime() : new Date(endIso).getTime();
  if (Number.isNaN(startMs) || Number.isNaN(endMs)) {
    return "—";
  }
  const totalSeconds = Math.max(0, Math.floor((endMs - startMs) / 1000));
  return formatDurationSeconds(totalSeconds);
}

export type StepArtifactView = {
  publicId: string;
  jobId: string | null;
  jobPublicId: string;
  jobName: string;
  attempt: number;
  displayPath: string;
  artifactName: string | null;
  sizeBytes: number;
  createdAt: string | null;
};

export type StepArtifactJobGroup = {
  jobId: string | null;
  jobPublicId: string;
  jobName: string;
  artifacts: StepArtifactView[];
};

export type StepArtifactLocation = { attempt: number; storedPath: string };

export function parseStepArtifactPath(relativePath: string): StepArtifactLocation | null {
  const match = /^step-artifacts\/attempt-(\d+)\/(?:files|named\/[^/]+)\/(.+)$/.exec(relativePath);
  if (match === null) {
    return null;
  }
  return { attempt: Number(match[1]), storedPath: match[2] };
}

export function groupStepArtifactsByJob(
  artifacts: readonly StepArtifactView[],
): StepArtifactJobGroup[] {
  const groups = new Map<string, StepArtifactJobGroup>();
  for (const artifact of artifacts) {
    const key = artifact.jobPublicId || artifact.jobName;
    const existing = groups.get(key);
    if (existing !== undefined) {
      existing.artifacts.push(artifact);
    } else {
      groups.set(key, {
        jobId: artifact.jobId,
        jobPublicId: artifact.jobPublicId,
        jobName: artifact.jobName,
        artifacts: [artifact],
      });
    }
  }
  return Array.from(groups.values());
}
