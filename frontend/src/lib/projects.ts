export type ProjectStatusKind =
  "disabled" | "app_access_needed" | "no_linux_checks" | "ready" | "unchecked";

export type ProjectStatus =
  | { readonly kind: "disabled"; readonly label: "Disabled"; readonly tone: string }
  | {
      readonly kind: "app_access_needed";
      readonly label: "App access needed";
      readonly tone: string;
    }
  | {
      readonly kind: "no_linux_checks";
      readonly label: "No Linux checks";
      readonly tone: string;
    }
  | { readonly kind: "ready"; readonly label: "Ready"; readonly tone: string }
  | { readonly kind: "unchecked"; readonly label: "Unchecked"; readonly tone: string };

export type ProjectStatusInput = {
  readonly enabled: boolean;
  readonly appVisible: boolean;
  readonly lastRunHasX8664LinuxChecks: boolean | null;
};

const PROJECT_STATUSES = {
  disabled: {
    kind: "disabled",
    label: "Disabled",
    tone: "border-zinc-700 bg-zinc-900/60 text-zinc-400",
  },
  app_access_needed: {
    kind: "app_access_needed",
    label: "App access needed",
    tone: "border-rose-500/50 bg-rose-500/15 text-rose-200",
  },
  no_linux_checks: {
    kind: "no_linux_checks",
    label: "No Linux checks",
    tone: "border-amber-500/40 bg-amber-500/10 text-amber-300",
  },
  ready: {
    kind: "ready",
    label: "Ready",
    tone: "border-emerald-500/40 bg-emerald-500/10 text-emerald-300",
  },
  unchecked: {
    kind: "unchecked",
    label: "Unchecked",
    tone: "border-zinc-700 bg-zinc-900/60 text-zinc-400",
  },
} as const satisfies Record<ProjectStatusKind, ProjectStatus>;

function assertNever(value: never): never {
  throw new Error(`Invariant violation: unexpected variant ${String(value)}`);
}

function assertBoolean(value: boolean, fieldName: string): void {
  if (typeof value !== "boolean") {
    throw new Error(`Invariant violation: ${fieldName} must be a boolean`);
  }
}

function assertString(value: string, fieldName: string): void {
  if (typeof value !== "string") {
    throw new Error(`Invariant violation: ${fieldName} must be a string`);
  }
}

function assertNonEmptyString(value: string, fieldName: string): void {
  assertString(value, fieldName);
  if (value.trim().length === 0) {
    throw new Error(`Invariant violation: ${fieldName} must be non-empty`);
  }
}

export function projectStatus(project: ProjectStatusInput): ProjectStatus {
  assertBoolean(project.enabled, "project.enabled");
  assertBoolean(project.appVisible, "project.appVisible");
  const checks = project.lastRunHasX8664LinuxChecks;
  if (checks !== null && typeof checks !== "boolean") {
    throw new Error("Invariant violation: project.lastRunHasX8664LinuxChecks must be boolean|null");
  }

  if (!project.enabled) {
    return PROJECT_STATUSES.disabled;
  }
  if (!project.appVisible) {
    return PROJECT_STATUSES.app_access_needed;
  }
  if (checks === false) {
    return PROJECT_STATUSES.no_linux_checks;
  }
  if (checks === true) {
    return PROJECT_STATUSES.ready;
  }
  return PROJECT_STATUSES.unchecked;
}

export type CopyFeedback =
  | { readonly kind: "idle" }
  | { readonly kind: "copied"; readonly repository: string }
  | { readonly kind: "failed"; readonly repository: string };

export type CopyAttemptOutcome = "copied" | "failed" | "superseded";

export type ClipboardWriter = {
  readonly writeText?: (text: string) => Promise<void>;
};

export type TimerHandle = ReturnType<typeof setTimeout>;

export type CopyControllerOptions = {
  readonly resetDelayMs?: number;
  readonly getClipboard?: () => ClipboardWriter | undefined;
  readonly flushTick?: () => Promise<void>;
  readonly setTimer?: (callback: () => void, delayMs: number) => TimerHandle;
  readonly clearTimer?: (handle: TimerHandle) => void;
  readonly onChange?: (state: CopyFeedback) => void;
  readonly onError?: (error: unknown) => void;
};

export type CopyController = {
  readonly getState: () => CopyFeedback;
  readonly copy: (repository: string, snippet: string) => Promise<CopyAttemptOutcome>;
  readonly dispose: () => void;
};

type ClipboardWriteOutcome =
  { readonly ok: true } | { readonly ok: false; readonly error: unknown };

export const COPY_RESET_DELAY_MS = 2_000;

export const INITIAL_COPY_FEEDBACK: CopyFeedback = { kind: "idle" };

function defaultClipboard(): ClipboardWriter | undefined {
  return typeof navigator === "undefined" ? undefined : navigator.clipboard;
}

function startClipboardWrite(
  getClipboard: () => ClipboardWriter | undefined,
  snippet: string,
): Promise<ClipboardWriteOutcome> {
  assertString(snippet, "snippet");
  if (snippet.length === 0) {
    return Promise.resolve({
      ok: false,
      error: new Error("Cannot copy an empty projects.toml snippet."),
    });
  }

  let clipboard: ClipboardWriter | undefined;
  try {
    clipboard = getClipboard();
  } catch (error: unknown) {
    return Promise.resolve({ ok: false, error });
  }

  if (clipboard === undefined || typeof clipboard.writeText !== "function") {
    return Promise.resolve({
      ok: false,
      error: new Error("Clipboard API is unavailable in this browser context."),
    });
  }

  try {
    return Promise.resolve(clipboard.writeText(snippet)).then(
      () => ({ ok: true }),
      (error: unknown) => ({ ok: false, error }),
    );
  } catch (error: unknown) {
    return Promise.resolve({ ok: false, error });
  }
}

export function createCopyController(options: CopyControllerOptions = {}): CopyController {
  const resetDelayMs = options.resetDelayMs ?? COPY_RESET_DELAY_MS;
  if (!Number.isFinite(resetDelayMs)) {
    throw new Error(`Invariant violation: resetDelayMs must be finite, got ${resetDelayMs}`);
  }
  if (resetDelayMs <= 0) {
    throw new Error(`Invariant violation: resetDelayMs must be > 0, got ${resetDelayMs}`);
  }

  const getClipboard = options.getClipboard ?? defaultClipboard;
  const flushTick = options.flushTick ?? (() => Promise.resolve());
  const setTimer = options.setTimer ?? ((cb, delay) => setTimeout(cb, delay));
  const clearTimer = options.clearTimer ?? ((handle) => clearTimeout(handle));
  const onChange = options.onChange;
  const onError = options.onError;

  let state: CopyFeedback = INITIAL_COPY_FEEDBACK;
  let disposed = false;
  let attemptSequence = 0;
  let timerId: TimerHandle | null = null;

  function cancelTimer(): void {
    if (timerId !== null) {
      const currentTimer = timerId;
      timerId = null;
      clearTimer(currentTimer);
    }
  }

  function emit(next: CopyFeedback): void {
    state = next;
    onChange?.(state);
  }

  function scheduleReset(attemptId: number): void {
    if (!Number.isSafeInteger(attemptId) || attemptId <= 0) {
      throw new Error(
        `Invariant violation: attemptId must be a positive integer, got ${attemptId}`,
      );
    }
    cancelTimer();
    let fired = false;
    let handle: TimerHandle | undefined;
    handle = setTimer(() => {
      fired = true;
      if (handle !== undefined && timerId === handle) {
        timerId = null;
      }
      if (disposed || attemptId !== attemptSequence) {
        return;
      }
      emit(INITIAL_COPY_FEEDBACK);
    }, resetDelayMs);
    if (!fired) {
      timerId = handle;
    }
  }

  async function copy(repository: string, snippet: string): Promise<CopyAttemptOutcome> {
    assertNonEmptyString(repository, "repository");
    assertString(snippet, "snippet");

    if (disposed) {
      return "superseded";
    }

    attemptSequence += 1;
    const attemptId = attemptSequence;
    cancelTimer();

    const hadFeedback = state.kind !== "idle";
    if (hadFeedback) {
      emit(INITIAL_COPY_FEEDBACK);
    }

    const writePromise = startClipboardWrite(getClipboard, snippet);

    if (hadFeedback) {
      await flushTick();
    }

    const outcome = await writePromise;

    if (!outcome.ok) {
      onError?.(outcome.error);
    }

    if (disposed || attemptId !== attemptSequence) {
      return "superseded";
    }

    const nextState: CopyFeedback = outcome.ok
      ? { kind: "copied", repository }
      : { kind: "failed", repository };
    emit(nextState);
    scheduleReset(attemptId);
    return nextState.kind;
  }

  function dispose(): void {
    if (disposed) {
      return;
    }
    disposed = true;
    attemptSequence += 1;
    cancelTimer();
    state = INITIAL_COPY_FEEDBACK;
  }

  return {
    getState: () => state,
    copy,
    dispose,
  };
}

export function copyButtonLabel(state: CopyFeedback, repository: string): string {
  assertNonEmptyString(repository, "repository");
  switch (state.kind) {
    case "idle":
      return "Copy TOML";
    case "copied":
      assertNonEmptyString(state.repository, "state.repository");
      return state.repository === repository ? "Copied" : "Copy TOML";
    case "failed":
      assertNonEmptyString(state.repository, "state.repository");
      return state.repository === repository ? "Copy failed" : "Copy TOML";
    default:
      return assertNever(state);
  }
}

export function copyButtonAriaLabel(state: CopyFeedback, repository: string): string {
  assertNonEmptyString(repository, "repository");
  switch (state.kind) {
    case "idle":
      return `Copy TOML snippet for ${repository}`;
    case "copied":
      assertNonEmptyString(state.repository, "state.repository");
      return state.repository === repository
        ? `Copied TOML snippet for ${repository}`
        : `Copy TOML snippet for ${repository}`;
    case "failed":
      assertNonEmptyString(state.repository, "state.repository");
      return state.repository === repository
        ? `Copy failed for ${repository}`
        : `Copy TOML snippet for ${repository}`;
    default:
      return assertNever(state);
  }
}

const IDLE_COPY_BUTTON_TONE =
  "border-zinc-700 bg-zinc-900 text-zinc-300 hover:border-zinc-600 hover:bg-zinc-800";
const COPIED_COPY_BUTTON_TONE = "border-emerald-500/40 bg-emerald-500/10 text-emerald-300";
const FAILED_COPY_BUTTON_TONE = "border-rose-500/50 bg-rose-500/15 text-rose-200";

export function copyButtonTone(state: CopyFeedback, repository: string): string {
  assertNonEmptyString(repository, "repository");
  switch (state.kind) {
    case "idle":
      return IDLE_COPY_BUTTON_TONE;
    case "copied":
      assertNonEmptyString(state.repository, "state.repository");
      return state.repository === repository ? COPIED_COPY_BUTTON_TONE : IDLE_COPY_BUTTON_TONE;
    case "failed":
      assertNonEmptyString(state.repository, "state.repository");
      return state.repository === repository ? FAILED_COPY_BUTTON_TONE : IDLE_COPY_BUTTON_TONE;
    default:
      return assertNever(state);
  }
}

export function copyAnnouncement(state: CopyFeedback): string {
  switch (state.kind) {
    case "idle":
      return "";
    case "copied":
      assertNonEmptyString(state.repository, "state.repository");
      return `Copied projects.toml snippet for ${state.repository}.`;
    case "failed":
      assertNonEmptyString(state.repository, "state.repository");
      return `Unable to copy projects.toml snippet for ${state.repository}.`;
    default:
      return assertNever(state);
  }
}
