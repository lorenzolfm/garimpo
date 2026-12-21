import type { JobState } from "$lib/proto/garimpo/v1/types";
import { normalizeJobId } from "$lib/run-job-selection";
import type { JobView, StepArtifactJobGroup, StepArtifactView } from "$lib/runs";

export const ARTIFACT_REFRESH_THROTTLE_MS = 2_000;

type JobStateName = Lowercase<keyof typeof JobState & string>;
type JobStatePhase = "unspecified" | "queued" | "active" | "terminal";

const JOB_STATE_PHASE: Record<JobStateName, JobStatePhase> = {
  unspecified: "unspecified",
  queued: "queued",
  leased: "active",
  running: "active",
  stopping: "active",
  succeeded: "terminal",
  failed: "terminal",
  cancelled: "terminal",
  timed_out: "terminal",
  worker_lost: "terminal",
  crashed: "terminal",
  incomplete: "terminal",
  preempted: "terminal",
  skipped: "terminal",
};

function assertNever(value: never): never {
  throw new Error(`Invariant violation: unexpected variant ${String(value)}`);
}

function jobStatePhase(state: string): JobStatePhase {
  return Object.hasOwn(JOB_STATE_PHASE, state)
    ? JOB_STATE_PHASE[state as JobStateName]
    : "unspecified";
}

export function isTerminalJobState(state: string): boolean {
  return jobStatePhase(state) === "terminal";
}

export function shouldCollapseArtifactsByDefault(
  hasFailingJobs: boolean,
  groupCount: number,
): boolean {
  if (!Number.isInteger(groupCount)) {
    throw new Error(`Invariant violation: groupCount must be an integer, got ${groupCount}`);
  }
  if (groupCount < 0) {
    throw new Error(`Invariant violation: groupCount must be non-negative, got ${groupCount}`);
  }
  return hasFailingJobs || groupCount > 1;
}

export function formatArtifactDownloadAriaLabel(displayPath: string, jobName: string): string {
  const path = displayPath.trim();
  const job = jobName.trim();
  if (path.length === 0) {
    throw new Error("Invariant violation: displayPath must be non-empty");
  }
  if (job.length === 0) {
    throw new Error("Invariant violation: jobName must be non-empty");
  }
  return `Download ${path} from ${job}`;
}

function sanitizeGroupIdSlug(raw: string): string {
  return raw
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

export function stepArtifactGroupId(
  group: Pick<StepArtifactJobGroup, "jobId" | "jobPublicId" | "jobName">,
): string {
  const primary = group.jobId !== null ? sanitizeGroupIdSlug(group.jobId) : "";
  const slug =
    primary.length > 0 ? primary : sanitizeGroupIdSlug(group.jobPublicId || group.jobName);
  const id = `artifact-group-${slug.length > 0 ? slug : "unknown"}`;
  if (!id.startsWith("artifact-group-") || /\s/.test(id)) {
    throw new Error(`Invariant violation: invalid artifact group id ${id}`);
  }
  return id;
}

export function findArtifactGroupForJob(
  groups: readonly StepArtifactJobGroup[],
  jobId: string | null | undefined,
): StepArtifactJobGroup | null {
  const normalized = normalizeJobId(jobId);
  if (normalized === null) {
    return null;
  }
  return groups.find((group) => group.jobId === normalized) ?? null;
}

export function countStepArtifactsForJob(
  artifacts: readonly StepArtifactView[],
  jobId: string | null | undefined,
): number {
  const normalized = normalizeJobId(jobId);
  if (normalized === null) {
    return 0;
  }
  let count = 0;
  for (const artifact of artifacts) {
    if (artifact.jobId === normalized) {
      count += 1;
    }
  }
  if (count < 0 || count > artifacts.length) {
    throw new Error(`Invariant violation: artifact count ${count} out of bounds`);
  }
  return count;
}

export type StepJobStateSnapshot = Pick<JobView, "id" | "kind" | "state" | "attempt">;

export interface StepJobTerminalTracker {
  reset(jobs: readonly StepJobStateSnapshot[]): void;
  observe(jobs: readonly StepJobStateSnapshot[]): string[];
}

function completedStepAttempt(job: StepJobStateSnapshot): number {
  if (normalizeJobId(job.id) === null) {
    throw new Error("Invariant violation: step job id must be non-empty");
  }
  if (!Number.isInteger(job.attempt) || job.attempt < 0) {
    throw new Error(
      `Invariant violation: job.attempt must be a non-negative integer, got ${job.attempt}`,
    );
  }
  const phase = jobStatePhase(job.state);
  switch (phase) {
    case "terminal":
    case "queued":
      return job.attempt;
    case "active":
    case "unspecified":
      return Math.max(0, job.attempt - 1);
    default:
      return assertNever(phase);
  }
}

export function createStepJobTerminalTracker(
  initialJobs: readonly StepJobStateSnapshot[] = [],
): StepJobTerminalTracker {
  const completedAttempts = new Map<string, number>();

  function seed(jobs: readonly StepJobStateSnapshot[]) {
    completedAttempts.clear();
    for (const job of jobs) {
      if (job.kind === "step") {
        completedAttempts.set(job.id, completedStepAttempt(job));
      }
    }
  }

  seed(initialJobs);

  return {
    reset(jobs) {
      seed(jobs);
    },
    observe(jobs) {
      const newlyCompleted: string[] = [];
      for (const job of jobs) {
        if (job.kind !== "step") {
          continue;
        }
        const completed = completedStepAttempt(job);
        const previous = completedAttempts.get(job.id) ?? 0;
        if (completed > previous) {
          newlyCompleted.push(job.id);
          completedAttempts.set(job.id, completed);
        } else if (!completedAttempts.has(job.id)) {
          completedAttempts.set(job.id, completed);
        }
      }
      return newlyCompleted;
    },
  };
}

export interface ThrottleScheduler<T extends object | number = ReturnType<typeof setTimeout>> {
  now(): number;
  setTimer(fn: () => void, delayMs: number): T;
  clearTimer(handle: T): void;
}

export interface TrailingThrottle {
  trigger(): void;
  cancel(): void;
  reset(): void;
}

type ThrottleState<T> =
  | { readonly kind: "idle" }
  | { readonly kind: "cooling"; readonly lastRunAt: number }
  | { readonly kind: "scheduled"; readonly lastRunAt: number; readonly timer: T };

const DEFAULT_SCHEDULER: ThrottleScheduler = {
  now: () => (typeof performance !== "undefined" ? performance.now() : Date.now()),
  setTimer: (fn, delayMs) => setTimeout(fn, delayMs),
  clearTimer: (handle) => clearTimeout(handle),
};

function readClock(scheduler: Pick<ThrottleScheduler<never>, "now">): number {
  const now = scheduler.now();
  if (!Number.isFinite(now)) {
    throw new Error(`Invariant violation: throttle clock must return a finite number, got ${now}`);
  }
  return now;
}

export function createTrailingThrottle<T extends object | number = ReturnType<typeof setTimeout>>(
  callback: () => void,
  intervalMs: number = ARTIFACT_REFRESH_THROTTLE_MS,
  scheduler: ThrottleScheduler<T> = DEFAULT_SCHEDULER as unknown as ThrottleScheduler<T>,
): TrailingThrottle {
  if (!Number.isFinite(intervalMs) || intervalMs < 0) {
    throw new Error(`Invariant violation: intervalMs must be finite and >= 0, got ${intervalMs}`);
  }

  let state: ThrottleState<T> = { kind: "idle" };

  function invoke(now: number) {
    state = { kind: "cooling", lastRunAt: now };
    callback();
  }

  return {
    trigger() {
      const now = readClock(scheduler);
      if (state.kind === "idle") {
        invoke(now);
        return;
      }
      const elapsedMs = now - state.lastRunAt;
      if (elapsedMs < 0 || elapsedMs >= intervalMs) {
        if (state.kind === "scheduled") {
          scheduler.clearTimer(state.timer);
        }
        invoke(now);
        return;
      }
      if (state.kind === "scheduled") {
        return;
      }
      const delayMs = Math.min(intervalMs, Math.max(0, intervalMs - elapsedMs));
      if (!Number.isFinite(delayMs) || delayMs < 0 || delayMs > intervalMs) {
        throw new Error(`Invariant violation: delayMs out of bounds: ${delayMs}`);
      }
      const lastRunAt = state.lastRunAt;
      const timer = scheduler.setTimer(() => {
        if (state.kind !== "scheduled" || state.timer !== timer) {
          return;
        }
        invoke(readClock(scheduler));
      }, delayMs);
      state = { kind: "scheduled", lastRunAt, timer };
    },
    cancel() {
      if (state.kind === "scheduled") {
        scheduler.clearTimer(state.timer);
        state = { kind: "cooling", lastRunAt: state.lastRunAt };
      }
    },
    reset() {
      if (state.kind === "scheduled") {
        scheduler.clearTimer(state.timer);
      }
      state = { kind: "idle" };
    },
  };
}
