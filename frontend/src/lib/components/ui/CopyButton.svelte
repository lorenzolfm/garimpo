<script lang="ts">
  import { tick } from "svelte";
  import {
    COPY_FEEDBACK_DURATION_MS,
    createCopyButtonController,
    resolveCopyButtonVariant,
    resolveCopyButtonView,
    type CopyButtonAriaLabels,
    type CopyButtonIdleVariant,
    type CopyButtonState,
  } from "$lib/copy-button";
  import Button from "./Button.svelte";

  type Appearance =
    { variant: CopyButtonIdleVariant; size?: "sm" | "md" } | { variant?: undefined; size?: never };

  type Props = Appearance & {
    id?: string;
    value: string;
    label: string;
    copiedLabel?: string;
    failedLabel?: string;
    statusMessage?: string;
    errorMessage?: string;
    ariaLabels?: CopyButtonAriaLabels;
    disabled?: boolean;
    canCopy?: () => boolean;
    class?: string;
  };

  const DEFAULT_BUTTON_CLASS =
    "inline-flex min-h-7 items-center justify-center rounded-control border " +
    "border-border-default bg-surface-subtle px-2.5 py-1 font-sans text-xs font-medium " +
    "text-fg-primary transition-colors hover:border-border-strong hover:bg-surface-elevated";

  let {
    id,
    value,
    label,
    copiedLabel = "Copied",
    failedLabel = "Copy failed",
    statusMessage = "Copied to clipboard",
    errorMessage = "Could not copy to clipboard",
    variant,
    size,
    ariaLabels,
    disabled = false,
    canCopy,
    class: className,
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

  $effect(() => {
    void valueSnapshot;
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
  {#if variant !== undefined}
    <Button
      {id}
      type="button"
      {disabled}
      variant={resolveCopyButtonVariant(copyState, variant)}
      {size}
      class={className}
      aria-label={view.ariaLabel}
      onclick={handleClick}
    >
      {view.buttonText}
    </Button>
  {:else}
    <button
      {id}
      type="button"
      {disabled}
      aria-label={view.ariaLabel}
      onclick={handleClick}
      class={[
        className ?? DEFAULT_BUTTON_CLASS,
        disabled && "disabled:cursor-not-allowed disabled:opacity-50",
      ]}
    >
      {view.buttonText}
    </button>
  {/if}
  <span role="status" aria-live="polite" aria-atomic="true" class="sr-only">
    {view.statusText}
  </span>
</span>
