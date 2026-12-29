import { browser } from "$app/env";
import { createSubscriber } from "svelte/reactivity";
import { startVisibilityPoll, type VisibilityPollDocument } from "./visibility-poll.ts";

export const CLOCK_TICK_MS = 30_000;

export interface ClockOptions<TTimer = ReturnType<typeof setTimeout>> {
  readonly enabled?: boolean;
  readonly intervalMs?: number;
  readonly now?: () => number;
  readonly doc?: VisibilityPollDocument;
  readonly setTimer?: (callback: () => void, ms: number) => TTimer;
  readonly clearTimer?: (handle: TTimer) => void;
}

export function createClock<TTimer = ReturnType<typeof setTimeout>>(
  options: ClockOptions<TTimer> = {},
): { readonly current: number } {
  const enabled = options.enabled ?? browser;
  const intervalMs = options.intervalMs ?? CLOCK_TICK_MS;
  const now = options.now ?? Date.now;

  const subscribe = createSubscriber((update) => {
    if (!enabled) {
      return;
    }
    if (options.setTimer !== undefined && options.clearTimer !== undefined) {
      return startVisibilityPoll({
        intervalMs,
        tick: update,
        doc: options.doc,
        setTimer: options.setTimer,
        clearTimer: options.clearTimer,
      });
    }
    return startVisibilityPoll({
      intervalMs,
      tick: update,
      doc: options.doc,
    });
  });

  return {
    get current() {
      subscribe();
      return now();
    },
  };
}

export const clock = createClock();
