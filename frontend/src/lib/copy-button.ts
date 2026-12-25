import type { ButtonVariant } from "$lib/components/ui/Button.svelte";
import { assertNever } from "$lib/invariant";

export const COPY_FEEDBACK_DURATION_MS = 2_000;

export type CopyButtonState = "idle" | "copied" | "failed";

export type CopyButtonIdleVariant = Extract<
  ButtonVariant,
  "primary" | "secondary" | "success" | "warning"
>;

export type CopyButtonAriaLabels = Readonly<Record<CopyButtonState, string>>;

export interface CopyButtonLabels {
  readonly label: string;
  readonly copiedLabel: string;
  readonly failedLabel: string;
  readonly statusMessage: string;
  readonly errorMessage: string;
  readonly ariaLabels?: CopyButtonAriaLabels;
}

export interface CopyButtonView {
  readonly buttonText: string;
  readonly statusText: string;
  readonly ariaLabel: string | undefined;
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
  readonly copy: (value: string | (() => string)) => Promise<void>;
  readonly reset: () => void;
  readonly dispose: () => void;
  readonly getState: () => CopyButtonState;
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
  if (labels.ariaLabels !== undefined) {
    assertNonEmptyLabel(labels.ariaLabels.idle, "ariaLabels.idle");
    assertNonEmptyLabel(labels.ariaLabels.copied, "ariaLabels.copied");
    assertNonEmptyLabel(labels.ariaLabels.failed, "ariaLabels.failed");
  }
  return labels;
}

export function resolveCopyButtonView(
  state: CopyButtonState,
  labels: CopyButtonLabels,
): CopyButtonView {
  validateCopyButtonLabels(labels);
  const ariaLabel = labels.ariaLabels?.[state];
  switch (state) {
    case "idle":
      return { buttonText: labels.label, statusText: "", ariaLabel };
    case "copied":
      return { buttonText: labels.copiedLabel, statusText: labels.statusMessage, ariaLabel };
    case "failed":
      return { buttonText: labels.failedLabel, statusText: labels.errorMessage, ariaLabel };
    default:
      return assertNever(state, "CopyButtonState");
  }
}

export function resolveCopyButtonVariant(
  state: CopyButtonState,
  idleVariant: CopyButtonIdleVariant,
): ButtonVariant {
  switch (state) {
    case "idle":
      return idleVariant;
    case "copied":
      return "success";
    case "failed":
      return "destructive";
    default:
      return assertNever(state, "CopyButtonState");
  }
}

function startClipboardWrite(
  writeText: ((text: string) => Promise<void>) | undefined,
  value: string | (() => string),
): Promise<ClipboardWriteOutcome> {
  if (writeText === undefined) {
    return Promise.resolve({
      ok: false,
      error: new Error("Clipboard API is unavailable in this browser context."),
    });
  }
  try {
    const text = typeof value === "function" ? value() : value;
    if (text.length === 0) {
      return Promise.resolve({
        ok: false,
        error: new Error("Cannot copy an empty value."),
      });
    }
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

  async function copy(value: string | (() => string)): Promise<void> {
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
