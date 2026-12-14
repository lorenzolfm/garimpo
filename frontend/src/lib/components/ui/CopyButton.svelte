<script lang="ts">
  import { tick } from "svelte";

  interface Props {
    value: string;
    label: string;
    copiedLabel?: string;
    statusMessage?: string;
    errorMessage?: string;
    class?: string;
  }

  let {
    value,
    label,
    copiedLabel = "Copied",
    statusMessage = "Copied to clipboard",
    errorMessage = "Could not copy to clipboard",
    class: className = "",
  }: Props = $props();

  let copied = $state(false);
  let statusText = $state("");
  let timer: ReturnType<typeof setTimeout> | null = null;

  $effect(() => {
    return () => {
      if (timer !== null) {
        clearTimeout(timer);
        timer = null;
      }
    };
  });

  async function copy() {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }

    const hadStatus = statusText !== "";
    statusText = "";

    try {
      if (typeof navigator === "undefined" || !navigator.clipboard?.writeText) {
        throw new Error("Clipboard API unavailable");
      }
      const write = navigator.clipboard.writeText(value);
      if (hadStatus) {
        await tick();
      }
      await write;
      copied = true;
      statusText = statusMessage;
    } catch {
      copied = false;
      if (hadStatus) {
        await tick();
      }
      statusText = errorMessage;
    }

    timer = setTimeout(() => {
      copied = false;
      statusText = "";
      timer = null;
    }, 2_000);
  }
</script>

<span class="inline-flex">
  <button type="button" onclick={copy} class={className}>
    {copied ? copiedLabel : label}
  </button>
  <span role="status" aria-live="polite" aria-atomic="true" class="sr-only">
    {statusText}
  </span>
</span>
