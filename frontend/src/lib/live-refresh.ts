export type LiveRefreshStatus = "live" | "connecting" | "retrying";

export type LiveRefreshState = "paused" | LiveRefreshStatus;

export interface LiveRefreshIndicator {
  readonly dot: string;
  readonly text: string;
  readonly label: string;
  readonly pulse: boolean;
}

const INDICATORS: Readonly<Record<LiveRefreshState, LiveRefreshIndicator>> = {
  paused: {
    dot: "bg-status-neutral-dot",
    text: "text-fg-muted",
    label: "Paused",
    pulse: false,
  },
  live: {
    dot: "bg-status-ok-dot",
    text: "text-status-ok-text",
    label: "Live",
    pulse: true,
  },
  connecting: {
    dot: "bg-status-neutral-dot",
    text: "text-fg-muted",
    label: "Connecting",
    pulse: true,
  },
  retrying: {
    dot: "bg-status-warning-dot",
    text: "text-status-warning-text",
    label: "Reconnecting",
    pulse: true,
  },
};

function assertNever(value: never): never {
  throw new Error(`Invariant violation: unexpected LiveRefreshState ${String(value)}`);
}

function isLiveRefreshState(value: unknown): value is LiveRefreshState {
  return typeof value === "string" && Object.hasOwn(INDICATORS, value);
}

function isLiveRefreshStatus(value: unknown): value is LiveRefreshStatus {
  return value === "live" || value === "connecting" || value === "retrying";
}

export function resolveLiveRefreshState(
  paused: boolean,
  status: LiveRefreshStatus,
): LiveRefreshState {
  if (typeof paused !== "boolean") {
    throw new Error(`Invariant violation: paused must be a boolean, got ${String(paused)}`);
  }
  if (!isLiveRefreshStatus(status)) {
    throw new Error(`Invariant violation: unknown LiveRefreshStatus ${String(status)}`);
  }
  return paused ? "paused" : status;
}

export function resolveLiveRefreshIndicator(state: LiveRefreshState): LiveRefreshIndicator {
  if (!isLiveRefreshState(state)) {
    throw new Error(`Invariant violation: unknown LiveRefreshState ${String(state)}`);
  }
  return INDICATORS[state];
}

export function resolveLiveRefreshAnnouncement(
  previousState: LiveRefreshState | undefined,
  nextState: LiveRefreshState,
): string | null {
  if (previousState !== undefined && !isLiveRefreshState(previousState)) {
    throw new Error(
      `Invariant violation: unknown previous LiveRefreshState ${String(previousState)}`,
    );
  }
  if (!isLiveRefreshState(nextState)) {
    throw new Error(`Invariant violation: unknown next LiveRefreshState ${String(nextState)}`);
  }
  if (previousState === undefined || previousState === nextState) {
    return null;
  }
  switch (nextState) {
    case "paused":
      return "Live updates paused";
    case "retrying":
      return "Reconnecting live updates";
    case "connecting":
      return previousState === "paused" ? "Live updates active" : null;
    case "live":
      return previousState === "paused" || previousState === "retrying"
        ? "Live updates active"
        : null;
    default:
      return assertNever(nextState);
  }
}
