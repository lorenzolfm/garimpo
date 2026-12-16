export const SCROLL_SLACK_PX = 48;
export const COPY_FEEDBACK_DURATION_MS = 2_000;

export type StreamConnection =
  "connecting" | "live" | "retrying" | "paused" | "ended" | "disconnected";

const MAX_STREAM_RETRIES = 3;

export function createStreamRetryBudget() {
  let remaining = MAX_STREAM_RETRIES;
  return (closed: boolean): "retrying" | "disconnected" => {
    if (closed || remaining === 0) {
      remaining = 0;
      return "disconnected";
    }
    remaining -= 1;
    return "retrying";
  };
}

export type CancelFlowState = "idle" | "confirming" | "submitting";

export type CancelFlowEvent =
  | { readonly kind: "request" }
  | { readonly kind: "dismiss" }
  | { readonly kind: "submit" }
  | { readonly kind: "settled" }
  | { readonly kind: "run_terminal" }
  | { readonly kind: "run_changed" };

export type CopyFeedback =
  | { readonly kind: "idle" }
  | { readonly kind: "copied"; readonly jobId: string }
  | { readonly kind: "failed"; readonly jobId: string };

export interface ScrollMetrics {
  readonly scrollHeight: number;
  readonly scrollTop: number;
  readonly clientHeight: number;
}

function assertNever(value: never): never {
  throw new Error(`Invariant violation: unexpected variant ${String(value)}`);
}

function assertNonEmptyId(value: string, name: string): void {
  if (value.trim().length === 0) {
    throw new Error(`Invariant violation: ${name} must be non-empty`);
  }
}

export function transitionCancelFlow(
  state: CancelFlowState,
  event: CancelFlowEvent,
): CancelFlowState {
  switch (event.kind) {
    case "request":
      return state === "idle" ? "confirming" : state;
    case "dismiss":
      return state === "confirming" ? "idle" : state;
    case "submit":
      return state === "confirming" ? "submitting" : state;
    case "settled":
    case "run_terminal":
    case "run_changed":
      return "idle";
    default:
      return assertNever(event);
  }
}

export function copyFeedbackCopied(jobId: string): CopyFeedback {
  assertNonEmptyId(jobId, "jobId");
  return { kind: "copied", jobId };
}

export function copyFeedbackFailed(jobId: string): CopyFeedback {
  assertNonEmptyId(jobId, "jobId");
  return { kind: "failed", jobId };
}

export function clearCopyFeedbackIfMatching(feedback: CopyFeedback, jobId: string): CopyFeedback {
  assertNonEmptyId(jobId, "jobId");
  if (feedback.kind !== "idle" && feedback.jobId === jobId) {
    return { kind: "idle" };
  }
  return feedback;
}

export function copyButtonText(feedback: CopyFeedback, jobId: string): string {
  assertNonEmptyId(jobId, "jobId");
  if (feedback.kind === "copied" && feedback.jobId === jobId) {
    return "Copied";
  }
  if (feedback.kind === "failed" && feedback.jobId === jobId) {
    return "Copy failed";
  }
  return "Copy logs";
}

export function copyButtonAriaLabel(
  feedback: CopyFeedback,
  jobId: string,
  jobName: string,
): string {
  assertNonEmptyId(jobId, "jobId");
  assertNonEmptyId(jobName, "jobName");
  if (feedback.kind === "copied" && feedback.jobId === jobId) {
    return `Copied logs for ${jobName}`;
  }
  if (feedback.kind === "failed" && feedback.jobId === jobId) {
    return `Copy failed for ${jobName}`;
  }
  return `Copy logs for ${jobName}`;
}

export function isAutoScrollPaused(
  connection: StreamConnection,
  metrics: ScrollMetrics,
  slackPx: number = SCROLL_SLACK_PX,
): boolean {
  if (!Number.isFinite(slackPx) || slackPx < 0) {
    throw new Error(`Invariant violation: slackPx must be finite and >= 0, got ${slackPx}`);
  }
  if (
    !Number.isFinite(metrics.scrollHeight) ||
    !Number.isFinite(metrics.scrollTop) ||
    !Number.isFinite(metrics.clientHeight)
  ) {
    throw new Error("Invariant violation: scroll metrics must be finite numbers");
  }
  switch (connection) {
    case "disconnected":
    case "ended":
    case "paused":
      return false;
    case "connecting":
    case "live":
    case "retrying": {
      const distanceFromBottomPx = metrics.scrollHeight - metrics.scrollTop - metrics.clientHeight;
      return distanceFromBottomPx >= slackPx;
    }
    default:
      return assertNever(connection);
  }
}
