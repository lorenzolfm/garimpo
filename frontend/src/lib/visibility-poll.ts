import { assertInvariant, assertNever } from "./invariant.ts";

export const POLL_INTERVAL_MS_MAX = 86_400_000;
export const POLL_TICKS_MAX = 1_000_000;

assertInvariant(
  Number.isSafeInteger(POLL_INTERVAL_MS_MAX),
  "POLL_INTERVAL_MS_MAX must be a safe integer",
);
assertInvariant(POLL_INTERVAL_MS_MAX > 0, "POLL_INTERVAL_MS_MAX must be positive");
assertInvariant(
  POLL_INTERVAL_MS_MAX <= 2_147_483_647,
  "POLL_INTERVAL_MS_MAX must fit in signed 32-bit timer delay",
);
assertInvariant(Number.isSafeInteger(POLL_TICKS_MAX), "POLL_TICKS_MAX must be a safe integer");
assertInvariant(POLL_TICKS_MAX > 0, "POLL_TICKS_MAX must be positive");

export interface VisibilityPollDocument {
  readonly visibilityState: DocumentVisibilityState;
  addEventListener(type: "visibilitychange", listener: () => void): void;
  removeEventListener(type: "visibilitychange", listener: () => void): void;
}

type VisibilityPollBoundsOptions =
  | {
      maxTicks: number;
      onExhausted?: () => void;
    }
  | {
      maxTicks?: undefined;
      onExhausted?: undefined;
    };

type VisibilityPollTimerOptions<TTimer> =
  | {
      setTimer: (callback: () => void, ms: number) => TTimer;
      clearTimer: (handle: TTimer) => void;
    }
  | {
      setTimer?: undefined;
      clearTimer?: undefined;
    };

export type VisibilityPollOptions<TTimer = ReturnType<typeof setTimeout>> = {
  intervalMs: number;
  tick: () => Promise<void> | void;
  shouldRun?: () => boolean;
  onError?: (error: unknown) => void;
  doc?: VisibilityPollDocument;
} & VisibilityPollBoundsOptions &
  VisibilityPollTimerOptions<TTimer>;

interface TimerDriver<TTimer> {
  readonly setTimer: (callback: () => void, ms: number) => TTimer;
  readonly clearTimer: (handle: TTimer) => void;
}

type PollState<TTimer> =
  | { readonly kind: "hidden" }
  | { readonly kind: "scheduled"; readonly generation: number; readonly timer: TTimer }
  | { readonly kind: "in_flight" }
  | { readonly kind: "stopped" };

type TickBudget =
  | { readonly kind: "unbounded" }
  | { readonly kind: "bounded"; remaining: number; readonly onExhausted?: () => void };

function parseTickBudget<TTimer>(options: VisibilityPollOptions<TTimer>): TickBudget {
  assertInvariant(typeof options.tick === "function", "tick must be a function");
  assertInvariant(
    Number.isFinite(options.intervalMs),
    `intervalMs must be finite: ${options.intervalMs}`,
  );
  assertInvariant(options.intervalMs > 0, `intervalMs must be positive: ${options.intervalMs}`);
  assertInvariant(
    options.intervalMs <= POLL_INTERVAL_MS_MAX,
    `intervalMs ${options.intervalMs} exceeds ${POLL_INTERVAL_MS_MAX}`,
  );
  assertInvariant(
    (options.setTimer === undefined) === (options.clearTimer === undefined),
    "setTimer and clearTimer must both be provided or both omitted",
  );
  if (options.setTimer !== undefined) {
    assertInvariant(typeof options.setTimer === "function", "setTimer must be a function");
    assertInvariant(typeof options.clearTimer === "function", "clearTimer must be a function");
  }
  if (options.shouldRun !== undefined) {
    assertInvariant(typeof options.shouldRun === "function", "shouldRun must be a function");
  }
  if (options.onError !== undefined) {
    assertInvariant(typeof options.onError === "function", "onError must be a function");
  }
  if (options.maxTicks === undefined) {
    assertInvariant(options.onExhausted === undefined, "onExhausted requires maxTicks");
    return { kind: "unbounded" };
  }
  assertInvariant(
    Number.isSafeInteger(options.maxTicks),
    `maxTicks must be a safe integer: ${options.maxTicks}`,
  );
  assertInvariant(options.maxTicks >= 1, `maxTicks must be at least 1: ${options.maxTicks}`);
  assertInvariant(
    options.maxTicks <= POLL_TICKS_MAX,
    `maxTicks ${options.maxTicks} exceeds ${POLL_TICKS_MAX}`,
  );
  if (options.onExhausted !== undefined) {
    assertInvariant(typeof options.onExhausted === "function", "onExhausted must be a function");
  }
  return {
    kind: "bounded",
    remaining: options.maxTicks,
    onExhausted: options.onExhausted,
  };
}

function runVisibilityPoll<TTimer>(
  doc: VisibilityPollDocument,
  timers: TimerDriver<TTimer>,
  intervalMs: number,
  tick: () => Promise<void> | void,
  budget: TickBudget,
  shouldRun: (() => boolean) | undefined,
  onError: ((error: unknown) => void) | undefined,
): () => void {
  let state: PollState<TTimer> = { kind: "hidden" };
  let nextGeneration = 1;

  function currentState(): PollState<TTimer> {
    return state;
  }

  function reportError(caught: unknown) {
    if (onError !== undefined) {
      onError(caught);
      return;
    }
    console.error("Visibility poll tick failed:", caught);
  }

  function stop() {
    switch (state.kind) {
      case "stopped":
        return;
      case "scheduled": {
        const timer = state.timer;
        state = { kind: "stopped" };
        timers.clearTimer(timer);
        break;
      }
      case "hidden":
      case "in_flight":
        state = { kind: "stopped" };
        break;
      default:
        assertNever(state, "visibility poll state");
    }
    doc.removeEventListener("visibilitychange", handleVisibilityChange);
    assertInvariant(currentState().kind === "stopped", "stop must leave poll in stopped state");
  }

  function exhaustBudget(failed: boolean, failure: unknown) {
    assertInvariant(budget.kind === "bounded", "exhaustBudget requires bounded tick budget");
    budget.remaining = 0;
    const onExhausted = budget.onExhausted;
    stop();
    if (failed) {
      reportError(failure);
    }
    onExhausted?.();
  }

  function scheduleNext() {
    assertInvariant(
      state.kind === "hidden" || state.kind === "in_flight",
      `cannot schedule next tick from state ${state.kind}`,
    );
    if (budget.kind === "bounded") {
      assertInvariant(budget.remaining > 0, "cannot schedule next tick with exhausted budget");
    }
    if (doc.visibilityState !== "visible") {
      state = { kind: "hidden" };
      return;
    }

    const generation = nextGeneration;
    nextGeneration += 1;
    let returned = false;
    const timer = timers.setTimer(() => {
      assertInvariant(returned, "setTimer must not invoke callback synchronously");
      const now = currentState();
      if (now.kind !== "scheduled" || now.generation !== generation) {
        return;
      }
      if (doc.visibilityState !== "visible") {
        state = { kind: "hidden" };
        return;
      }
      state = { kind: "in_flight" };
      void runTick();
    }, intervalMs);
    returned = true;
    state = { kind: "scheduled", generation, timer };
  }

  async function runTick() {
    assertInvariant(currentState().kind === "in_flight", "runTick requires in_flight state");
    if (budget.kind === "bounded") {
      assertInvariant(budget.remaining > 0, "runTick requires remaining tick budget");
    }

    if (shouldRun !== undefined) {
      let allowed = false;
      try {
        allowed = shouldRun();
      } catch (caught) {
        if (currentState().kind === "stopped") {
          return;
        }
        if (budget.kind === "bounded") {
          exhaustBudget(true, caught);
          return;
        }
        reportError(caught);
        if (currentState().kind === "stopped") {
          return;
        }
        scheduleNext();
        return;
      }
      if (currentState().kind === "stopped") {
        return;
      }
      if (!allowed) {
        scheduleNext();
        return;
      }
      if (doc.visibilityState !== "visible") {
        state = { kind: "hidden" };
        return;
      }
    }

    if (budget.kind === "bounded") {
      budget.remaining -= 1;
      assertInvariant(budget.remaining >= 0, "remaining tick budget must not go negative");
    }

    let failed = false;
    let failure: unknown;
    try {
      await tick();
    } catch (caught) {
      failed = true;
      failure = caught;
    }

    const afterTick = currentState();
    if (afterTick.kind === "stopped") {
      return;
    }
    assertInvariant(afterTick.kind === "in_flight", "state must stay in_flight until tick settles");

    if (budget.kind === "bounded") {
      if (failed || budget.remaining === 0) {
        exhaustBudget(failed, failure);
        return;
      }
    } else if (failed) {
      reportError(failure);
      if (currentState().kind === "stopped") {
        return;
      }
    }

    scheduleNext();
  }

  function handleVisibilityChange() {
    switch (state.kind) {
      case "stopped":
      case "in_flight":
        return;
      case "scheduled":
        if (doc.visibilityState !== "visible") {
          const timer = state.timer;
          state = { kind: "hidden" };
          timers.clearTimer(timer);
        }
        return;
      case "hidden":
        if (doc.visibilityState === "visible") {
          state = { kind: "in_flight" };
          void runTick();
        }
        return;
      default:
        assertNever(state, "visibility poll state");
    }
  }

  doc.addEventListener("visibilitychange", handleVisibilityChange);
  if (doc.visibilityState === "visible") {
    scheduleNext();
  }

  return stop;
}

export function startVisibilityPoll<TTimer = ReturnType<typeof setTimeout>>(
  options: VisibilityPollOptions<TTimer>,
): () => void {
  const budget = parseTickBudget(options);
  const maybeDoc = options.doc ?? (typeof document !== "undefined" ? document : undefined);
  if (maybeDoc === undefined) {
    return () => {};
  }
  assertInvariant(
    typeof maybeDoc.addEventListener === "function",
    "doc.addEventListener must be a function",
  );
  assertInvariant(
    typeof maybeDoc.removeEventListener === "function",
    "doc.removeEventListener must be a function",
  );

  if (options.setTimer !== undefined && options.clearTimer !== undefined) {
    return runVisibilityPoll(
      maybeDoc,
      { setTimer: options.setTimer, clearTimer: options.clearTimer },
      options.intervalMs,
      options.tick,
      budget,
      options.shouldRun,
      options.onError,
    );
  }
  return runVisibilityPoll<ReturnType<typeof setTimeout>>(
    maybeDoc,
    {
      setTimer: (callback, ms) => setTimeout(callback, ms),
      clearTimer: (handle) => clearTimeout(handle),
    },
    options.intervalMs,
    options.tick,
    budget,
    options.shouldRun,
    options.onError,
  );
}
