export interface VisibilityPollDocument {
  readonly visibilityState: DocumentVisibilityState;
  addEventListener(type: "visibilitychange", listener: () => void): void;
  removeEventListener(type: "visibilitychange", listener: () => void): void;
}

export interface VisibilityPollOptions<TTimer = ReturnType<typeof setTimeout>> {
  intervalMs: number;
  tick: () => Promise<void> | void;
  shouldRun?: () => boolean;
  maxTicks?: number;
  onExhausted?: () => void;
  doc?: VisibilityPollDocument;
  setTimer?: (callback: () => void, ms: number) => TTimer;
  clearTimer?: (handle: TTimer) => void;
}

export function startVisibilityPoll<TTimer = ReturnType<typeof setTimeout>>(
  options: VisibilityPollOptions<TTimer>,
): () => void {
  const { intervalMs, tick, shouldRun, maxTicks, onExhausted } = options;
  const maybeDoc = options.doc ?? (typeof document !== "undefined" ? document : undefined);
  if (maybeDoc === undefined) {
    return () => {};
  }
  const doc: VisibilityPollDocument = maybeDoc;

  if (maxTicks !== undefined && maxTicks <= 0) {
    onExhausted?.();
    return () => {};
  }

  const scheduleTimer =
    options.setTimer ?? ((callback: () => void, ms: number) => setTimeout(callback, ms) as TTimer);
  const cancelTimer =
    options.clearTimer ??
    ((handle: TTimer) => clearTimeout(handle as ReturnType<typeof setTimeout>));

  let active = true;
  let exhausted = false;
  let inFlight = false;
  let wasHidden = doc.visibilityState !== "visible";
  let remaining = maxTicks;
  let pendingTimer: TTimer | undefined;

  function clearPendingTimer() {
    if (pendingTimer !== undefined) {
      cancelTimer(pendingTimer);
      pendingTimer = undefined;
    }
  }

  function stop() {
    if (!active) {
      return;
    }
    active = false;
    clearPendingTimer();
    doc.removeEventListener("visibilitychange", handleVisibilityChange);
  }

  function scheduleNext() {
    if (!active || exhausted || inFlight) {
      return;
    }
    if (doc.visibilityState !== "visible") {
      wasHidden = true;
      return;
    }
    clearPendingTimer();
    pendingTimer = scheduleTimer(() => {
      pendingTimer = undefined;
      void runTick();
    }, intervalMs);
  }

  async function runTick() {
    if (!active || exhausted || inFlight) {
      return;
    }
    if (doc.visibilityState !== "visible") {
      wasHidden = true;
      return;
    }
    if (shouldRun !== undefined && !shouldRun()) {
      scheduleNext();
      return;
    }

    inFlight = true;
    if (remaining !== undefined) {
      remaining -= 1;
    }

    try {
      await tick();
    } catch {
      if (remaining !== undefined) {
        remaining = 0;
      }
    } finally {
      inFlight = false;
    }

    if (!active) {
      return;
    }
    if (remaining !== undefined && remaining <= 0) {
      exhausted = true;
      stop();
      onExhausted?.();
      return;
    }
    if (doc.visibilityState === "visible") {
      scheduleNext();
    } else {
      wasHidden = true;
    }
  }

  function handleVisibilityChange() {
    if (!active || exhausted) {
      return;
    }
    if (doc.visibilityState !== "visible") {
      wasHidden = true;
      clearPendingTimer();
      return;
    }
    if (!wasHidden) {
      return;
    }
    wasHidden = false;
    if (inFlight) {
      return;
    }
    clearPendingTimer();
    void runTick();
  }

  doc.addEventListener("visibilitychange", handleVisibilityChange);
  if (!wasHidden) {
    scheduleNext();
  }

  return stop;
}
