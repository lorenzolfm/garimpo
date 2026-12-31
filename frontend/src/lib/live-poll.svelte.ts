import { assertInvariant } from "$lib/invariant";
import type { LiveRefreshStatus } from "$lib/live-refresh";
import {
  POLL_INTERVAL_MS_MAX,
  startVisibilityPoll,
  type VisibilityPollDocument,
} from "$lib/visibility-poll";

export type LivePollTimerOptions<TTimer = ReturnType<typeof setTimeout>> =
  | {
      readonly doc?: VisibilityPollDocument;
      readonly setTimer: (callback: () => void, ms: number) => TTimer;
      readonly clearTimer: (handle: TTimer) => void;
    }
  | {
      readonly doc?: VisibilityPollDocument;
      readonly setTimer?: undefined;
      readonly clearTimer?: undefined;
    };

type LivePollErrorOptions =
  | {
      readonly onError: (error: unknown) => void;
      readonly errorMessage?: undefined;
    }
  | {
      readonly onError?: undefined;
      readonly errorMessage?: string;
    };

export type LivePollOptions = {
  readonly intervalMs: number;
  readonly refresh: () => Promise<void>;
  readonly enabled?: () => boolean;
  readonly canRefresh?: () => boolean;
  readonly baseStatus?: () => Exclude<LiveRefreshStatus, "retrying">;
  readonly doc?: VisibilityPollDocument;
  readonly autoStart?: boolean;
} & LivePollErrorOptions;

export interface LivePollController {
  readonly paused: boolean;
  readonly effectivePaused: boolean;
  readonly refreshing: boolean;
  readonly refreshFailed: boolean;
  readonly status: LiveRefreshStatus;
  readonly refresh: () => Promise<void>;
  readonly togglePause: () => void;
  readonly setRefreshFailed: (failed: boolean) => void;
  readonly startPolling: <TTimer = ReturnType<typeof setTimeout>>(
    timerOptions?: LivePollTimerOptions<TTimer>,
  ) => () => void;
}

function validateLivePollOptions(options: LivePollOptions): void {
  assertInvariant(options !== null && typeof options === "object", "options must be an object");
  assertInvariant(typeof options.refresh === "function", "refresh must be a function");
  assertInvariant(
    Number.isFinite(options.intervalMs),
    `intervalMs must be finite: ${options.intervalMs}`,
  );
  assertInvariant(options.intervalMs > 0, `intervalMs must be positive: ${options.intervalMs}`);
  assertInvariant(
    options.intervalMs <= POLL_INTERVAL_MS_MAX,
    `intervalMs ${options.intervalMs} exceeds ${POLL_INTERVAL_MS_MAX}`,
  );
  if (options.enabled !== undefined) {
    assertInvariant(typeof options.enabled === "function", "enabled must be a function");
  }
  if (options.canRefresh !== undefined) {
    assertInvariant(typeof options.canRefresh === "function", "canRefresh must be a function");
  }
  if (options.baseStatus !== undefined) {
    assertInvariant(typeof options.baseStatus === "function", "baseStatus must be a function");
  }
  if (options.onError !== undefined) {
    assertInvariant(typeof options.onError === "function", "onError must be a function");
  }
  if (options.errorMessage !== undefined) {
    assertInvariant(typeof options.errorMessage === "string", "errorMessage must be a string");
    assertInvariant(options.errorMessage.trim().length > 0, "errorMessage must not be empty");
  }
  assertInvariant(
    options.onError === undefined || options.errorMessage === undefined,
    "onError and errorMessage cannot both be provided",
  );
  if (options.autoStart !== undefined) {
    assertInvariant(typeof options.autoStart === "boolean", "autoStart must be a boolean");
  }
}

export function createLivePoll(options: LivePollOptions): LivePollController {
  validateLivePollOptions(options);

  let paused = $state(false);
  let refreshing = $state(false);
  let refreshFailed = $state(false);
  let statusEpoch = 0;
  let pollingActive = false;

  const isEnabled = $derived.by(() => {
    if (options.enabled === undefined) {
      return true;
    }
    const enabled = options.enabled();
    assertInvariant(
      typeof enabled === "boolean",
      `enabled must return a boolean, got ${String(enabled)}`,
    );
    return enabled;
  });
  const effectivePaused = $derived(paused || !isEnabled);
  const status = $derived.by<LiveRefreshStatus>(() => {
    if (refreshFailed) {
      return "retrying";
    }
    const base = options.baseStatus === undefined ? "live" : options.baseStatus();
    assertInvariant(
      base === "live" || base === "connecting",
      `baseStatus must return "live" or "connecting", got ${String(base)}`,
    );
    return base;
  });

  async function refresh(): Promise<void> {
    if (refreshing || !isEnabled) {
      return;
    }
    if (options.canRefresh !== undefined) {
      const allowed = options.canRefresh();
      assertInvariant(
        typeof allowed === "boolean",
        `canRefresh must return a boolean, got ${String(allowed)}`,
      );
      if (!allowed) {
        return;
      }
    }
    assertInvariant(!refreshing, "refresh must not re-enter while already refreshing");
    const epoch = statusEpoch;
    refreshing = true;
    try {
      await options.refresh();
      if (epoch === statusEpoch) {
        refreshFailed = false;
      }
    } catch (caught) {
      if (epoch === statusEpoch) {
        refreshFailed = true;
      }
      if (options.onError !== undefined) {
        options.onError(caught);
      } else {
        console.error(options.errorMessage ?? "Live refresh failed:", caught);
      }
    } finally {
      refreshing = false;
    }
    assertInvariant(!refreshing, "refresh must clear refreshing before returning");
  }

  function togglePause(): void {
    if (!isEnabled) {
      return;
    }
    paused = !paused;
    if (!paused) {
      assertInvariant(!effectivePaused, "resuming while enabled must clear effectivePaused");
      void refresh();
    }
  }

  function setRefreshFailed(failed: boolean): void {
    assertInvariant(typeof failed === "boolean", `failed must be a boolean, got ${String(failed)}`);
    statusEpoch += 1;
    assertInvariant(statusEpoch > 0, "statusEpoch must stay positive");
    refreshFailed = failed;
  }

  function startPolling<TTimer = ReturnType<typeof setTimeout>>(
    timerOptions?: LivePollTimerOptions<TTimer>,
  ): () => void {
    assertInvariant(!pollingActive, "polling is already active");
    const hasSetTimer = timerOptions?.setTimer !== undefined;
    const hasClearTimer = timerOptions?.clearTimer !== undefined;
    assertInvariant(
      hasSetTimer === hasClearTimer,
      "setTimer and clearTimer must both be provided or both omitted",
    );
    const doc = timerOptions?.doc ?? options.doc;
    const shouldRun = () => !effectivePaused;
    let rawStop: () => void;
    if (timerOptions?.setTimer !== undefined && timerOptions?.clearTimer !== undefined) {
      rawStop = startVisibilityPoll<TTimer>({
        intervalMs: options.intervalMs,
        tick: refresh,
        shouldRun,
        doc,
        setTimer: timerOptions.setTimer,
        clearTimer: timerOptions.clearTimer,
      });
    } else {
      rawStop = startVisibilityPoll({
        intervalMs: options.intervalMs,
        tick: refresh,
        shouldRun,
        doc,
      });
    }
    pollingActive = true;
    let stopped = false;
    return () => {
      if (stopped) {
        return;
      }
      stopped = true;
      pollingActive = false;
      rawStop();
    };
  }

  if (options.autoStart !== false) {
    $effect(() => {
      if (effectivePaused) {
        return;
      }
      return startPolling();
    });
  }

  return {
    get paused() {
      return paused;
    },
    get effectivePaused() {
      return effectivePaused;
    },
    get refreshing() {
      return refreshing;
    },
    get refreshFailed() {
      return refreshFailed;
    },
    get status() {
      return status;
    },
    refresh,
    togglePause,
    setRefreshFailed,
    startPolling,
  };
}
