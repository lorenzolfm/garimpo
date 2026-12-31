import { browser } from "$app/env";
import { createSubscriber } from "svelte/reactivity";
import { assertInvariant, assertNever } from "./invariant.ts";
import {
  POLL_INTERVAL_MS_MAX,
  startVisibilityPoll,
  type VisibilityPollDocument,
} from "./visibility-poll.ts";

export const CLOCK_TICK_MS = 30_000;

assertInvariant(Number.isSafeInteger(CLOCK_TICK_MS), "CLOCK_TICK_MS must be a safe integer");
assertInvariant(CLOCK_TICK_MS > 0, "CLOCK_TICK_MS must be positive");
assertInvariant(
  CLOCK_TICK_MS <= POLL_INTERVAL_MS_MAX,
  `CLOCK_TICK_MS ${CLOCK_TICK_MS} exceeds ${POLL_INTERVAL_MS_MAX}`,
);

type ClockTimerOptions<TTimer> =
  | {
      readonly setTimer: (callback: () => void, ms: number) => TTimer;
      readonly clearTimer: (handle: TTimer) => void;
    }
  | {
      readonly setTimer?: undefined;
      readonly clearTimer?: undefined;
    };

export type ClockOptions<TTimer = ReturnType<typeof setTimeout>> = {
  readonly enabled?: boolean;
  readonly intervalMs?: number;
  readonly now?: () => number;
  readonly doc?: VisibilityPollDocument;
} & ClockTimerOptions<TTimer>;

type ClockTimerDriver<TTimer> =
  | {
      readonly kind: "custom";
      readonly setTimer: (callback: () => void, ms: number) => TTimer;
      readonly clearTimer: (handle: TTimer) => void;
    }
  | { readonly kind: "default" };

function parseClockTimerDriver<TTimer>(options: ClockOptions<TTimer>): ClockTimerDriver<TTimer> {
  assertInvariant(
    (options.setTimer === undefined) === (options.clearTimer === undefined),
    "setTimer and clearTimer must both be provided or both omitted",
  );
  if (options.setTimer === undefined || options.clearTimer === undefined) {
    return { kind: "default" };
  }
  assertInvariant(typeof options.setTimer === "function", "setTimer must be a function");
  assertInvariant(typeof options.clearTimer === "function", "clearTimer must be a function");
  return {
    kind: "custom",
    setTimer: options.setTimer,
    clearTimer: options.clearTimer,
  };
}

export function createClock<TTimer = ReturnType<typeof setTimeout>>(
  options: ClockOptions<TTimer> = {},
): { readonly current: number } {
  const enabled = options.enabled === undefined ? browser : options.enabled;
  const intervalMs = options.intervalMs === undefined ? CLOCK_TICK_MS : options.intervalMs;
  const now = options.now === undefined ? Date.now : options.now;

  assertInvariant(typeof enabled === "boolean", "enabled must be a boolean");
  assertInvariant(Number.isFinite(intervalMs), `intervalMs must be finite: ${intervalMs}`);
  assertInvariant(intervalMs > 0, `intervalMs must be positive: ${intervalMs}`);
  assertInvariant(
    intervalMs <= POLL_INTERVAL_MS_MAX,
    `intervalMs ${intervalMs} exceeds ${POLL_INTERVAL_MS_MAX}`,
  );
  assertInvariant(typeof now === "function", "now must be a function");
  if (options.doc !== undefined) {
    assertInvariant(
      options.doc !== null && typeof options.doc === "object",
      "doc must be an object",
    );
    assertInvariant(
      typeof options.doc.addEventListener === "function",
      "doc.addEventListener must be a function",
    );
    assertInvariant(
      typeof options.doc.removeEventListener === "function",
      "doc.removeEventListener must be a function",
    );
  }
  const timerDriver = parseClockTimerDriver(options);

  const subscribe = createSubscriber((update) => {
    if (!enabled) {
      return;
    }
    switch (timerDriver.kind) {
      case "custom":
        return startVisibilityPoll({
          intervalMs,
          tick: update,
          doc: options.doc,
          setTimer: timerDriver.setTimer,
          clearTimer: timerDriver.clearTimer,
        });
      case "default":
        return startVisibilityPoll({
          intervalMs,
          tick: update,
          doc: options.doc,
        });
      default:
        assertNever(timerDriver, "clock timer driver");
    }
  });

  return {
    get current() {
      subscribe();
      const currentMs = now();
      assertInvariant(
        Number.isFinite(currentMs),
        `clock now() must return a finite number, got ${currentMs}`,
      );
      return currentMs;
    },
  };
}

export const clock = createClock();
