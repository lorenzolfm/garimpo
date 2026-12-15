export type ProjectStatusKind =
  "disabled" | "app_access_needed" | "no_linux_checks" | "ready" | "unchecked";

export type ProjectStatus = {
  kind: ProjectStatusKind;
  label: "Disabled" | "App access needed" | "No Linux checks" | "Ready" | "Unchecked";
  tone: string;
};

export type ProjectStatusInput = {
  enabled: boolean;
  appVisible: boolean;
  lastRunHasX8664LinuxChecks: boolean | null;
};

export function projectStatus(project: ProjectStatusInput): ProjectStatus {
  if (!project.enabled) {
    return {
      kind: "disabled",
      label: "Disabled",
      tone: "border-zinc-700 bg-zinc-900/60 text-zinc-400",
    };
  }
  if (!project.appVisible) {
    return {
      kind: "app_access_needed",
      label: "App access needed",
      tone: "border-rose-500/50 bg-rose-500/15 text-rose-200",
    };
  }
  if (project.lastRunHasX8664LinuxChecks === false) {
    return {
      kind: "no_linux_checks",
      label: "No Linux checks",
      tone: "border-amber-500/40 bg-amber-500/10 text-amber-300",
    };
  }
  if (project.lastRunHasX8664LinuxChecks === true) {
    return {
      kind: "ready",
      label: "Ready",
      tone: "border-emerald-500/40 bg-emerald-500/10 text-emerald-300",
    };
  }
  return {
    kind: "unchecked",
    label: "Unchecked",
    tone: "border-zinc-700 bg-zinc-900/60 text-zinc-400",
  };
}

export type CopyStatus = "idle" | "copied" | "failed";

export type CopyFeedback = {
  repository: string | null;
  status: CopyStatus;
  announcement: string;
  attemptSequence: number;
};

export type ClipboardWriter = {
  writeText?: (text: string) => Promise<void>;
};

export type TimerHandle = ReturnType<typeof setTimeout>;

export type CopyControllerOptions = {
  resetDelayMs?: number;
  getClipboard?: () => ClipboardWriter | undefined;
  setTimer?: (callback: () => void, delayMs: number) => TimerHandle;
  clearTimer?: (handle: TimerHandle) => void;
  onChange?: (state: CopyFeedback) => void;
};

export type CopyController = {
  getState: () => CopyFeedback;
  copy: (repository: string, snippet: string) => Promise<CopyStatus>;
  dispose: () => void;
};

export const COPY_RESET_DELAY_MS = 2000;

export const INITIAL_COPY_FEEDBACK: CopyFeedback = {
  repository: null,
  status: "idle",
  announcement: "",
  attemptSequence: 0,
};

function defaultClipboard(): ClipboardWriter | undefined {
  return typeof navigator === "undefined" ? undefined : navigator.clipboard;
}

export function createCopyController(options: CopyControllerOptions = {}): CopyController {
  const resetDelayMs = options.resetDelayMs ?? COPY_RESET_DELAY_MS;
  const getClipboard = options.getClipboard ?? defaultClipboard;
  const setTimer = options.setTimer ?? ((cb, delay) => setTimeout(cb, delay));
  const clearTimer = options.clearTimer ?? ((handle) => clearTimeout(handle));
  const onChange = options.onChange;

  let state: CopyFeedback = { ...INITIAL_COPY_FEEDBACK };
  let timerId: TimerHandle | null = null;

  function cancelTimer() {
    if (timerId !== null) {
      clearTimer(timerId);
      timerId = null;
    }
  }

  function emit(next: CopyFeedback) {
    state = next;
    onChange?.(state);
  }

  function transition(
    attemptId: number,
    repository: string | null,
    status: CopyStatus,
    announcement: string,
  ) {
    cancelTimer();
    emit({
      repository,
      status,
      announcement,
      attemptSequence: state.attemptSequence,
    });
    if (status !== "idle") {
      const handle = setTimer(() => {
        if (timerId === handle) {
          timerId = null;
        }
        if (state.attemptSequence === attemptId) {
          emit({
            repository: null,
            status: "idle",
            announcement: "",
            attemptSequence: state.attemptSequence,
          });
        }
      }, resetDelayMs);
      timerId = handle;
    }
  }

  async function copy(repository: string, snippet: string): Promise<CopyStatus> {
    cancelTimer();
    const attemptId = state.attemptSequence + 1;
    state = {
      ...state,
      attemptSequence: attemptId,
    };

    const fail = () => {
      transition(
        attemptId,
        repository,
        "failed",
        `Unable to copy projects.toml snippet for ${repository}.`,
      );
      return "failed" as const;
    };

    if (snippet.length === 0) {
      return fail();
    }

    const clipboard = getClipboard();
    if (!clipboard || typeof clipboard.writeText !== "function") {
      return fail();
    }

    try {
      await clipboard.writeText(snippet);
      if (attemptId !== state.attemptSequence) {
        return state.status;
      }
      transition(
        attemptId,
        repository,
        "copied",
        `Copied projects.toml snippet for ${repository}.`,
      );
      return "copied";
    } catch {
      if (attemptId !== state.attemptSequence) {
        return state.status;
      }
      return fail();
    }
  }

  function dispose() {
    cancelTimer();
  }

  return {
    getState: () => state,
    copy,
    dispose,
  };
}

export function copyButtonLabel(state: CopyFeedback, repository: string): string {
  if (state.repository === repository) {
    if (state.status === "copied") {
      return "Copied";
    }
    if (state.status === "failed") {
      return "Copy failed";
    }
  }
  return "Copy TOML";
}

export function copyButtonTone(state: CopyFeedback, repository: string): string {
  if (state.repository === repository) {
    if (state.status === "copied") {
      return "border-emerald-500/40 bg-emerald-500/10 text-emerald-300";
    }
    if (state.status === "failed") {
      return "border-rose-500/50 bg-rose-500/15 text-rose-200";
    }
  }
  return "border-zinc-700 bg-zinc-900 text-zinc-300 hover:border-zinc-600 hover:bg-zinc-800";
}
