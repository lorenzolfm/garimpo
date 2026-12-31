import { assertInvariant, assertNever } from "$lib/invariant";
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

export const RUN_DETAIL_SHORTCUTS = [
  { keys: "f", action: "first_failure", label: "Jump to first failed job" },
  { keys: "j", action: "next_job", label: "Next job" },
  { keys: "k", action: "prev_job", label: "Previous job" },
  { keys: "/", action: "focus_search", label: "Search selected job logs" },
  { keys: "n", action: "next_match", label: "Next search match" },
  { keys: "N", action: "prev_match", label: "Previous search match" },
  { keys: "e", action: "next_error", label: "Next error line in logs" },
  { keys: "E", action: "prev_error", label: "Previous error line in logs" },
] as const;

export type RunDetailShortcut = (typeof RUN_DETAIL_SHORTCUTS)[number]["action"];

function buildRunDetailShortcutMap(
  shortcuts: typeof RUN_DETAIL_SHORTCUTS,
): ReadonlyMap<string, RunDetailShortcut> {
  assertInvariant(shortcuts.length > 0, "RUN_DETAIL_SHORTCUTS must not be empty");
  const byKey = new Map<string, RunDetailShortcut>();
  const seenActions = new Set<RunDetailShortcut>();
  for (const entry of shortcuts) {
    assertInvariant(entry.keys.length > 0, `empty shortcut key for ${entry.action}`);
    assertInvariant(entry.label.trim().length > 0, `empty shortcut label for ${entry.action}`);
    assertInvariant(!byKey.has(entry.keys), `duplicate run detail shortcut key: ${entry.keys}`);
    assertInvariant(
      !seenActions.has(entry.action),
      `duplicate run detail shortcut action: ${entry.action}`,
    );
    byKey.set(entry.keys, entry.action);
    seenActions.add(entry.action);
  }
  assertInvariant(
    byKey.size === shortcuts.length,
    "run detail shortcut map size must match RUN_DETAIL_SHORTCUTS",
  );
  return byKey;
}

const RUN_DETAIL_SHORTCUT_BY_KEY = buildRunDetailShortcutMap(RUN_DETAIL_SHORTCUTS);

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
  return RUN_DETAIL_SHORTCUT_BY_KEY.get(event.key) ?? null;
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
