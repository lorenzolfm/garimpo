export const SCROLL_SLACK_PX = 48;
export const COPY_FEEDBACK_DURATION_MS = 2_000;

export type StreamConnection =
  "connecting" | "live" | "retrying" | "paused" | "ended" | "disconnected";

const MAX_STREAM_RETRIES = 3;

export type StreamRetryBudget = ((closed: boolean) => "retrying" | "disconnected") & {
  reset(): void;
};

export function createStreamRetryBudget(): StreamRetryBudget {
  let remaining = MAX_STREAM_RETRIES;
  const onError = ((closed: boolean): "retrying" | "disconnected" => {
    if (closed || remaining === 0) {
      remaining = 0;
      return "disconnected";
    }
    remaining -= 1;
    return "retrying";
  }) as StreamRetryBudget;
  onError.reset = () => {
    remaining = MAX_STREAM_RETRIES;
  };
  return onError;
}

export function serializeStreamCursor(lastSeq: ReadonlyMap<string, bigint>): string {
  if (lastSeq.size === 0) {
    return "";
  }
  const keys = Array.from(lastSeq.keys()).sort((a, b) => {
    if (/^\d+$/.test(a) && /^\d+$/.test(b)) {
      const diff = BigInt(a) - BigInt(b);
      return diff < 0n ? -1 : diff > 0n ? 1 : 0;
    }
    return a.localeCompare(b);
  });
  return keys.map((key) => `${key}:${lastSeq.get(key)!.toString()}`).join(",");
}

export function buildRunEventsUrl(runId: string, lastSeq: ReadonlyMap<string, bigint>): string {
  assertNonEmptyId(runId, "runId");
  const cursor = serializeStreamCursor(lastSeq);
  if (cursor.length === 0) {
    return `/runs/${runId}/events`;
  }
  return `/runs/${runId}/events?lastEventId=${encodeURIComponent(cursor)}`;
}

export type RunDetailShortcut =
  "focus_search" | "next_match" | "prev_match" | "next_job" | "prev_job";

export interface ShortcutTargetLike {
  readonly tagName?: string;
  readonly isContentEditable?: boolean;
  getAttribute?(name: string): string | null;
  closest?(selector: string): unknown;
}

export interface ShortcutKeyEventLike {
  readonly key: string;
  readonly ctrlKey?: boolean;
  readonly metaKey?: boolean;
  readonly altKey?: boolean;
  readonly target: EventTarget | ShortcutTargetLike | null;
}

const EDITABLE_TAGS = new Set(["input", "textarea", "select"]);
const EDITABLE_SELECTOR =
  'input, textarea, select, [contenteditable=""], [contenteditable="true"], ' +
  '[contenteditable="plaintext-only"]';

export function isEditableEventTarget(target: EventTarget | ShortcutTargetLike | null): boolean {
  if (target === null || typeof target !== "object") {
    return false;
  }
  const element = target as ShortcutTargetLike;
  if (typeof element.tagName === "string" && EDITABLE_TAGS.has(element.tagName.toLowerCase())) {
    return true;
  }
  if (element.isContentEditable === true) {
    return true;
  }
  if (typeof element.getAttribute === "function") {
    const editable = element.getAttribute("contenteditable");
    if (editable === "" || editable === "true" || editable === "plaintext-only") {
      return true;
    }
  }
  if (typeof element.closest === "function" && element.closest(EDITABLE_SELECTOR) !== null) {
    return true;
  }
  return false;
}

export function matchRunDetailShortcut(event: ShortcutKeyEventLike): RunDetailShortcut | null {
  if (event.ctrlKey || event.metaKey || event.altKey) {
    return null;
  }
  if (isEditableEventTarget(event.target)) {
    return null;
  }
  switch (event.key) {
    case "/":
      return "focus_search";
    case "n":
      return "next_match";
    case "N":
      return "prev_match";
    case "j":
      return "next_job";
    case "k":
      return "prev_job";
    default:
      return null;
  }
}

export function stepJobIndex(currentIndex: number, count: number, step: 1 | -1): number {
  if (!Number.isInteger(count) || count < 0) {
    throw new Error(`Invariant violation: count must be a non-negative integer, got ${count}`);
  }
  if (count === 0) {
    return -1;
  }
  if (!Number.isInteger(currentIndex) || currentIndex < 0 || currentIndex >= count) {
    return step === 1 ? 0 : count - 1;
  }
  return (currentIndex + step + count) % count;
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
