import type { ButtonVariant } from "$lib/components/ui/Button.svelte";

export const COPY_FEEDBACK_DURATION_MS = 2_000;

export type CopyButtonState = "idle" | "copied" | "failed";

export interface CopyButtonLabels {
  readonly label: string;
  readonly copiedLabel: string;
  readonly failedLabel: string;
  readonly statusMessage: string;
  readonly errorMessage: string;
  readonly ariaLabel?: string;
  readonly copiedAriaLabel?: string;
  readonly failedAriaLabel?: string;
}

export interface CopyButtonView {
  readonly buttonText: string;
  readonly statusText: string;
  readonly ariaLabel?: string;
}

type ClipboardWriteOutcome =
  { readonly ok: true } | { readonly ok: false; readonly error: unknown };

export interface CopyButtonControllerOptions<TTimer> {
  readonly writeText: ((text: string) => Promise<void>) | undefined;
  readonly flushTick: () => Promise<void>;
  readonly scheduleTimeout: (callback: () => void, delayMs: number) => TTimer;
  readonly clearScheduledTimeout: (timer: TTimer) => void;
  readonly onStateChange: (state: CopyButtonState) => void;
  readonly onError: (error: unknown) => void;
  readonly durationMs?: number;
}

export interface CopyButtonController {
  readonly copy: (value: string) => Promise<void>;
  readonly reset: () => void;
  readonly dispose: () => void;
  readonly getState: () => CopyButtonState;
}

function assertNever(value: never): never {
  throw new Error(`Invariant violation: unexpected CopyButtonState ${String(value)}`);
}

function assertNonEmptyLabel(value: string, fieldName: string): void {
  if (typeof value !== "string" || value.trim().length === 0) {
    throw new Error(`Invariant violation: CopyButton ${fieldName} must be non-empty`);
  }
}

export function validateCopyButtonLabels(labels: CopyButtonLabels): CopyButtonLabels {
  assertNonEmptyLabel(labels.label, "label");
  assertNonEmptyLabel(labels.copiedLabel, "copiedLabel");
  assertNonEmptyLabel(labels.failedLabel, "failedLabel");
  assertNonEmptyLabel(labels.statusMessage, "statusMessage");
  assertNonEmptyLabel(labels.errorMessage, "errorMessage");
  if (labels.ariaLabel !== undefined) {
    assertNonEmptyLabel(labels.ariaLabel, "ariaLabel");
  }
  if (labels.copiedAriaLabel !== undefined) {
    assertNonEmptyLabel(labels.copiedAriaLabel, "copiedAriaLabel");
  }
  if (labels.failedAriaLabel !== undefined) {
    assertNonEmptyLabel(labels.failedAriaLabel, "failedAriaLabel");
  }
  return labels;
}

export function resolveCopyButtonView(
  state: CopyButtonState,
  labels: CopyButtonLabels,
): CopyButtonView {
  validateCopyButtonLabels(labels);
  let buttonText: string;
  let statusText: string;
  let ariaLabel: string | undefined;

  switch (state) {
    case "idle":
      buttonText = labels.label;
      statusText = "";
      ariaLabel = labels.ariaLabel;
      break;
    case "copied":
      buttonText = labels.copiedLabel;
      statusText = labels.statusMessage;
      ariaLabel =
        labels.ariaLabel === undefined ? undefined : (labels.copiedAriaLabel ?? labels.ariaLabel);
      break;
    case "failed":
      buttonText = labels.failedLabel;
      statusText = labels.errorMessage;
      ariaLabel =
        labels.ariaLabel === undefined ? undefined : (labels.failedAriaLabel ?? labels.ariaLabel);
      break;
    default:
      return assertNever(state);
  }

  return ariaLabel === undefined
    ? { buttonText, statusText }
    : { buttonText, statusText, ariaLabel };
}

export function resolveCopyButtonVariant(
  state: CopyButtonState,
  idleVariant: ButtonVariant,
): ButtonVariant {
  switch (state) {
    case "idle":
      return idleVariant;
    case "copied":
      return "success";
    case "failed":
      return "destructive";
    default:
      return assertNever(state);
  }
}

function startClipboardWrite(
  writeText: ((text: string) => Promise<void>) | undefined,
  text: string,
): Promise<ClipboardWriteOutcome> {
  if (writeText === undefined) {
    return Promise.resolve({
      ok: false,
      error: new Error("Clipboard API is unavailable in this browser context."),
    });
  }
  try {
    return Promise.resolve(writeText(text)).then(
      () => ({ ok: true as const }),
      (error: unknown) => ({ ok: false as const, error }),
    );
  } catch (error: unknown) {
    return Promise.resolve({ ok: false, error });
  }
}

export function createCopyButtonController<TTimer>(
  options: CopyButtonControllerOptions<TTimer>,
): CopyButtonController {
  const durationMs = options.durationMs ?? COPY_FEEDBACK_DURATION_MS;
  if (!Number.isFinite(durationMs) || durationMs <= 0) {
    throw new Error(
      `Invariant violation: CopyButton durationMs must be finite and > 0, got ${durationMs}`,
    );
  }

  let state: CopyButtonState = "idle";
  let disposed = false;
  let activeRequestId = 0;
  let timer: TTimer | null = null;

  function clearTimer(): void {
    if (timer !== null) {
      const currentTimer = timer;
      timer = null;
      options.clearScheduledTimeout(currentTimer);
    }
  }

  function transitionState(nextState: CopyButtonState): void {
    if (state !== nextState) {
      state = nextState;
      options.onStateChange(nextState);
    }
  }

  function reset(): void {
    if (disposed) {
      return;
    }
    activeRequestId += 1;
    clearTimer();
    transitionState("idle");
  }

  function dispose(): void {
    if (disposed) {
      return;
    }
    disposed = true;
    activeRequestId += 1;
    clearTimer();
    state = "idle";
  }

  async function copy(value: string): Promise<void> {
    if (disposed) {
      return;
    }

    const requestId = ++activeRequestId;
    clearTimer();

    const hadAnnouncement = state !== "idle";
    if (hadAnnouncement) {
      transitionState("idle");
    }

    const writePromise = startClipboardWrite(options.writeText, value);

    if (hadAnnouncement) {
      await options.flushTick();
    }

    const outcome = await writePromise;

    if (!outcome.ok) {
      options.onError(outcome.error);
    }

    if (disposed || requestId !== activeRequestId) {
      return;
    }

    const nextState: CopyButtonState = outcome.ok ? "copied" : "failed";
    transitionState(nextState);

    clearTimer();
    timer = options.scheduleTimeout(() => {
      if (disposed || requestId !== activeRequestId) {
        return;
      }
      timer = null;
      transitionState("idle");
    }, durationMs);
  }

  return {
    copy,
    reset,
    dispose,
    getState: () => state,
  };
}
