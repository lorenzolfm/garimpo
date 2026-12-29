import { assertNever } from "$lib/invariant";
import { isEditableTarget, type EventTargetLike } from "$lib/keyboard-shortcuts";
import { serializeStreamCursor } from "$lib/stream-cursor";

export { serializeStreamCursor };

export const SCROLL_SLACK_PX = 48;

export type StreamConnection =
  "connecting" | "live" | "retrying" | "paused" | "ended" | "disconnected";

export function canFollowStream(connection: StreamConnection): boolean {
  return connection === "live" || connection === "retrying" || connection === "connecting";
}

const MAX_STREAM_RETRIES = 3;
const STABLE_STREAM_MS = 15_000;

export function createStreamRetryBudget() {
  let remaining = MAX_STREAM_RETRIES;
  let openedAt: number | null = null;
  return {
    open(now: number) {
      openedAt = now;
    },
    error(closed: boolean, now: number): "retrying" | "disconnected" {
      if (openedAt !== null && now - openedAt >= STABLE_STREAM_MS) {
        remaining = MAX_STREAM_RETRIES;
      }
      openedAt = null;
      if (closed || remaining === 0) {
        remaining = 0;
        return "disconnected";
      }
      remaining -= 1;
      return "retrying";
    },
  };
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
  | "focus_search"
  | "next_match"
  | "prev_match"
  | "next_error"
  | "prev_error"
  | "next_job"
  | "prev_job"
  | "first_failure";

export const RUN_DETAIL_SHORTCUTS = [
  { keys: "f", label: "Jump to first failed job" },
  { keys: "j", label: "Next job" },
  { keys: "k", label: "Previous job" },
  { keys: "/", label: "Search selected job logs" },
  { keys: "n", label: "Next search match" },
  { keys: "N", label: "Previous search match" },
  { keys: "e", label: "Next error line in logs" },
  { keys: "E", label: "Previous error line in logs" },
] as const;

export interface ShortcutKeyEventLike {
  readonly key: string;
  readonly ctrlKey?: boolean;
  readonly metaKey?: boolean;
  readonly altKey?: boolean;
  readonly isComposing?: boolean;
  readonly target: EventTarget | EventTargetLike | null;
}

export function matchRunDetailShortcut(event: ShortcutKeyEventLike): RunDetailShortcut | null {
  if (event.isComposing || event.ctrlKey || event.metaKey || event.altKey) {
    return null;
  }
  if (isEditableTarget(event.target)) {
    return null;
  }
  switch (event.key) {
    case "f":
      return "first_failure";
    case "/":
      return "focus_search";
    case "n":
      return "next_match";
    case "N":
      return "prev_match";
    case "e":
      return "next_error";
    case "E":
      return "prev_error";
    case "j":
      return "next_job";
    case "k":
      return "prev_job";
    default:
      return null;
  }
}

export type CancelFlowState = "idle" | "confirming" | "submitting";

export type CancelFlowEvent =
  | { readonly kind: "request" }
  | { readonly kind: "dismiss" }
  | { readonly kind: "submit" }
  | { readonly kind: "settled" }
  | { readonly kind: "run_terminal" }
  | { readonly kind: "run_changed" };

export interface ScrollMetrics {
  readonly scrollHeight: number;
  readonly scrollTop: number;
  readonly clientHeight: number;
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
