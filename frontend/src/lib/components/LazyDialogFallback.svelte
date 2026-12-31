<script lang="ts">
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import { trapDialogTabKey } from "$lib/focus-trap";
  import { assertInvariant } from "$lib/invariant";
  import { onMount } from "svelte";

  interface Props {
    label: string;
    mode: "loading" | "failed";
    onClose: () => void;
    onRetry: () => void;
  }

  let { label, mode, onClose, onRetry }: Props = $props();

  const uid = $props.id();
  const titleId = `${uid}-title`;
  let dialogEl = $state<HTMLDivElement | null>(null);

  $effect(() => {
    assertInvariant(label.trim().length > 0, "lazy dialog fallback label must be non-empty");
    assertInvariant(
      mode === "loading" || mode === "failed",
      `unexpected lazy dialog fallback mode: ${String(mode)}`,
    );
  });

  onMount(() => {
    dialogEl?.focus();
  });

  function handleKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented || event.isComposing) {
      return;
    }
    if (
      event.key === "Escape" &&
      !event.altKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.shiftKey
    ) {
      event.preventDefault();
      onClose();
      return;
    }
    trapDialogTabKey(event, dialogEl);
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div
  class="fixed inset-0 z-50 flex items-center justify-center bg-surface-overlay p-4
         backdrop-blur-xs"
  role="presentation"
  onclick={(event) => {
    if (event.target === event.currentTarget) {
      onClose();
    }
  }}
>
  <div
    bind:this={dialogEl}
    role="dialog"
    aria-modal="true"
    aria-labelledby={titleId}
    tabindex="-1"
    class="surface-card w-full max-w-md rounded-card border border-border-default p-5 shadow-2xl"
  >
    <div class="flex items-start justify-between gap-3">
      <h2 id={titleId} class="text-base font-semibold text-fg-primary">
        {mode === "failed" ? `Could not load ${label}` : `Loading ${label}…`}
      </h2>
      <Button
        type="button"
        variant="secondary"
        size="sm"
        aria-label={`Close ${label}`}
        onclick={onClose}
      >
        <span aria-hidden="true" class="text-base leading-none">×</span>
      </Button>
    </div>
    {#if mode === "failed"}
      <div class="mt-3">
        <AlertBanner tone="error">
          <p>The {label} failed to load. Check your connection and try again.</p>
        </AlertBanner>
      </div>
      <div class="mt-4 flex items-center justify-end gap-2">
        <Button type="button" size="sm" variant="secondary" onclick={onClose}>Close</Button>
        <Button type="button" size="sm" variant="primary" onclick={onRetry}>Retry</Button>
      </div>
    {:else}
      <p role="status" class="mt-3 text-xs text-fg-secondary">Loading {label}…</p>
    {/if}
  </div>
</div>
