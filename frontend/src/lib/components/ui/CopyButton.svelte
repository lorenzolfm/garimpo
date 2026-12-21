<script lang="ts">
  import { tick } from "svelte";
  import type { ClassValue } from "svelte/elements";
  import Button from "./Button.svelte";
  import {
    COPY_FEEDBACK_DURATION_MS,
    createCopyButtonController,
    resolveCopyButtonVariant,
    resolveCopyButtonView,
    type CopyButtonAriaLabels,
    type CopyButtonIdleVariant,
    type CopyButtonState,
  } from "$lib/copy-button";

  interface Props {
    id?: string;
    value: string | (() => string);
    label: string;
    copiedLabel?: string;
    failedLabel?: string;
    statusMessage?: string;
    errorMessage?: string;
    variant?: CopyButtonIdleVariant;
    size?: "sm" | "md";
    ariaLabels?: CopyButtonAriaLabels;
    disabled?: boolean;
    canCopy?: () => boolean;
    resetKey?: unknown;
    class?: ClassValue;
  }

  let {
    id,
    value,
    label,
    copiedLabel = "Copied",
    failedLabel = "Copy failed",
    statusMessage = "Copied to clipboard",
    errorMessage = "Could not copy to clipboard",
    variant = "secondary",
    size = "sm",
    ariaLabels,
    disabled = false,
    canCopy,
    resetKey,
    class: className = "",
  }: Props = $props();

  let copyState = $state<CopyButtonState>("idle");

  const view = $derived(
    resolveCopyButtonView(copyState, {
      label,
      copiedLabel,
      failedLabel,
      statusMessage,
      errorMessage,
      ariaLabels,
    }),
  );

  const activeVariant = $derived(resolveCopyButtonVariant(copyState, variant));

  const controller = createCopyButtonController({
    writeText: (text) => {
      if (
        typeof navigator === "undefined" ||
        typeof navigator.clipboard?.writeText !== "function"
      ) {
        return Promise.reject(new Error("Clipboard API is unavailable in this browser context."));
      }
      return navigator.clipboard.writeText(text);
    },
    flushTick: () => tick(),
    scheduleTimeout: (callback, delayMs) => setTimeout(callback, delayMs),
    clearScheduledTimeout: (timer) => clearTimeout(timer),
    onStateChange: (nextState) => {
      copyState = nextState;
    },
    onError: (caught) => {
      console.error("Copying to clipboard failed:", caught);
    },
    durationMs: COPY_FEEDBACK_DURATION_MS,
  });

  $effect(() => {
    return () => {
      controller.dispose();
    };
  });

  const valueSnapshot = $derived(value);
  const resetKeySnapshot = $derived(resetKey);

  $effect(() => {
    void valueSnapshot;
    void resetKeySnapshot;
    return () => {
      controller.reset();
    };
  });

  function handleClick(): void {
    if (!disabled && (canCopy?.() ?? true)) {
      void controller.copy(value);
    }
  }
</script>

<span class="inline-flex">
  <Button
    {id}
    type="button"
    variant={activeVariant}
    {size}
    {disabled}
    aria-label={view.ariaLabel}
    onclick={handleClick}
    class={className}
  >
    {view.buttonText}
  </Button>
  <span role="status" aria-live="polite" aria-atomic="true" class="sr-only">
    {view.statusText}
  </span>
</span>
