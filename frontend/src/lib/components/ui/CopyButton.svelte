<script lang="ts">
  import { tick } from "svelte";
  import {
    COPY_FEEDBACK_DURATION_MS,
    createCopyButtonController,
    resolveCopyButtonView,
    type CopyButtonState,
  } from "$lib/copy-button";

  interface Props {
    value: string;
    label: string;
    copiedLabel?: string;
    failedLabel?: string;
    statusMessage?: string;
    errorMessage?: string;
    class?: string;
  }

  let {
    value,
    label,
    copiedLabel = "Copied",
    failedLabel = "Copy failed",
    statusMessage = "Copied to clipboard",
    errorMessage = "Could not copy to clipboard",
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

  $effect(() => {
    void value;
    return () => {
      controller.reset();
    };
  });
</script>

<span class="inline-flex">
  <button type="button" onclick={() => void controller.copy(value)} class={className}>
    {view.buttonText}
  </button>
  <span role="status" aria-live="polite" aria-atomic="true" class="sr-only">
    {view.statusText}
  </span>
</span>
