import { assertInvariant } from "$lib/invariant";
import type { LiveRefreshStatus } from "$lib/live-refresh";
import {
  POLL_INTERVAL_MS_MAX,
  startVisibilityPoll,
  type VisibilityPollDocument,
} from "$lib/visibility-poll";

export interface LivePollTimerOptions<TTimer = ReturnType<typeof setTimeout>> {
  readonly doc?: VisibilityPollDocument;
  readonly setTimer?: (callback: () => void, ms: number) => TTimer;
  readonly clearTimer?: (handle: TTimer) => void;
}

export interface LivePollOptions {
  readonly intervalMs: number;
  readonly refresh: () => Promise<void>;
  readonly errorMessage?: string;
  readonly enabled?: () => boolean;
  readonly canRefresh?: () => boolean;
  readonly baseStatus?: () => Exclude<LiveRefreshStatus, "retrying">;
  readonly onError?: (error: unknown) => void;
  readonly doc?: VisibilityPollDocument;
  readonly autoStart?: boolean;
}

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

export function createLivePoll(options: LivePollOptions): LivePollController {
  assertInvariant(typeof options.refresh === "function", "refresh must be a function");
  assertInvariant(
    Number.isFinite(options.intervalMs) &&
      options.intervalMs > 0 &&
      options.intervalMs <= POLL_INTERVAL_MS_MAX,
    `intervalMs must be between 1 and ${POLL_INTERVAL_MS_MAX}: ${options.intervalMs}`,
  );

  let paused = $state(false);
  let refreshing = $state(false);
  let refreshFailed = $state(false);

  const isEnabled = $derived(options.enabled === undefined ? true : options.enabled());
  const effectivePaused = $derived(paused || !isEnabled);
  const status = $derived<LiveRefreshStatus>(
    refreshFailed ? "retrying" : (options.baseStatus?.() ?? "live"),
  );

  async function refresh(): Promise<void> {
    if (refreshing || !isEnabled) {
      return;
    }
    if (options.canRefresh !== undefined && !options.canRefresh()) {
      return;
    }
    refreshing = true;
    try {
      await options.refresh();
      refreshFailed = false;
    } catch (caught) {
      refreshFailed = true;
      if (options.onError !== undefined) {
        options.onError(caught);
      } else {
        console.error(options.errorMessage ?? "Live refresh failed:", caught);
      }
    } finally {
      refreshing = false;
    }
  }

  function togglePause(): void {
    if (!isEnabled) {
      return;
    }
    paused = !paused;
    if (!paused) {
      void refresh();
    }
  }

  function setRefreshFailed(failed: boolean): void {
    refreshFailed = failed;
  }

  function startPolling<TTimer = ReturnType<typeof setTimeout>>(
    timerOptions?: LivePollTimerOptions<TTimer>,
  ): () => void {
    const doc = timerOptions?.doc ?? options.doc;
    if (timerOptions?.setTimer !== undefined && timerOptions?.clearTimer !== undefined) {
      return startVisibilityPoll<TTimer>({
        intervalMs: options.intervalMs,
        tick: refresh,
        doc,
        setTimer: timerOptions.setTimer,
        clearTimer: timerOptions.clearTimer,
      });
    }
    return startVisibilityPoll({
      intervalMs: options.intervalMs,
      tick: refresh,
      doc,
    });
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
