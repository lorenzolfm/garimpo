import type { JobView, StepArtifactJobGroup, StepArtifactView } from "$lib/runs";

export const ARTIFACT_REFRESH_THROTTLE_MS = 2_000;

const TERMINAL_JOB_STATES = new Set([
  "succeeded",
  "failed",
  "cancelled",
  "timed_out",
  "worker_lost",
  "crashed",
  "incomplete",
  "preempted",
  "skipped",
]);

export function isTerminalJobState(state: string): boolean {
  return TERMINAL_JOB_STATES.has(state);
}

export function shouldCollapseArtifactsByDefault(
  hasFailingJobs: boolean,
  groupCount: number,
): boolean {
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

export function stepArtifactGroupId(
  group: Pick<StepArtifactJobGroup, "jobId" | "jobPublicId" | "jobName">,
): string {
  if (group.jobId !== null && group.jobId.trim().length > 0) {
    return `artifact-group-${group.jobId.trim()}`;
  }
  const fallback = (group.jobPublicId || group.jobName)
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return `artifact-group-${fallback.length > 0 ? fallback : "unknown"}`;
}

export function findArtifactGroupForJob(
  groups: readonly StepArtifactJobGroup[],
  jobId: string | null | undefined,
): StepArtifactJobGroup | null {
  if (jobId === null || jobId === undefined) {
    return null;
  }
  const normalized = jobId.trim();
  if (normalized.length === 0) {
    return null;
  }
  return groups.find((group) => group.jobId === normalized) ?? null;
}

export function countStepArtifactsForJob(
  artifacts: readonly StepArtifactView[],
  jobId: string | null | undefined,
): number {
  if (jobId === null || jobId === undefined) {
    return 0;
  }
  const normalized = jobId.trim();
  if (normalized.length === 0) {
    return 0;
  }
  let count = 0;
  for (const artifact of artifacts) {
    if (artifact.jobId === normalized) {
      count += 1;
    }
  }
  return count;
}

export type StepJobStateSnapshot = Pick<JobView, "id" | "kind" | "state">;

export interface StepJobTerminalTracker {
  reset(jobs: readonly StepJobStateSnapshot[]): void;
  observe(jobs: readonly StepJobStateSnapshot[]): string[];
}

export function createStepJobTerminalTracker(
  initialJobs: readonly StepJobStateSnapshot[] = [],
): StepJobTerminalTracker {
  const seenStates = new Map<string, string>();

  function seed(jobs: readonly StepJobStateSnapshot[]) {
    seenStates.clear();
    for (const job of jobs) {
      if (job.kind === "step") {
        seenStates.set(job.id, job.state);
      }
    }
  }

  seed(initialJobs);

  return {
    reset(jobs) {
      seed(jobs);
    },
    observe(jobs) {
      const newlyTerminal: string[] = [];
      for (const job of jobs) {
        if (job.kind !== "step") {
          continue;
        }
        const previous = seenStates.get(job.id);
        const terminal = isTerminalJobState(job.state);
        if (terminal && (previous === undefined || !isTerminalJobState(previous))) {
          newlyTerminal.push(job.id);
        }
        seenStates.set(job.id, job.state);
      }
      return newlyTerminal;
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
}

const DEFAULT_SCHEDULER: ThrottleScheduler = {
  now: () => Date.now(),
  setTimer: (fn, delayMs) => setTimeout(fn, delayMs),
  clearTimer: (handle) => clearTimeout(handle),
};

export function createTrailingThrottle<T extends object | number = ReturnType<typeof setTimeout>>(
  callback: () => void,
  intervalMs: number = ARTIFACT_REFRESH_THROTTLE_MS,
  scheduler: ThrottleScheduler<T> = DEFAULT_SCHEDULER as unknown as ThrottleScheduler<T>,
): TrailingThrottle {
  if (!Number.isFinite(intervalMs) || intervalMs < 0) {
    throw new Error(`Invariant violation: intervalMs must be finite and >= 0, got ${intervalMs}`);
  }

  let lastRunAt: number | null = null;
  let timer: T | null = null;
  let trailingPending = false;

  function invoke() {
    lastRunAt = scheduler.now();
    callback();
  }

  return {
    trigger() {
      const now = scheduler.now();
      if (lastRunAt === null || now - lastRunAt >= intervalMs) {
        if (timer !== null) {
          scheduler.clearTimer(timer);
          timer = null;
        }
        trailingPending = false;
        invoke();
        return;
      }
      trailingPending = true;
      if (timer === null) {
        const delayMs = Math.max(0, intervalMs - (now - lastRunAt));
        timer = scheduler.setTimer(() => {
          timer = null;
          if (trailingPending) {
            trailingPending = false;
            invoke();
          }
        }, delayMs);
      }
    },
    cancel() {
      trailingPending = false;
      if (timer !== null) {
        scheduler.clearTimer(timer);
        timer = null;
      }
    },
  };
}
