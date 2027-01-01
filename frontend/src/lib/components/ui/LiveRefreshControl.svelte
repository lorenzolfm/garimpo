<script module lang="ts">
  export type { LiveRefreshState, LiveRefreshStatus } from "$lib/live-refresh";
</script>

<script lang="ts">
  import { CONTROL_HEIGHT_CLASSES } from "./form-control";
  import { assertInvariant } from "$lib/invariant";
  import {
    resolveLiveRefreshAnnouncement,
    resolveLiveRefreshIndicator,
    resolveLiveRefreshState,
    type LiveRefreshState,
    type LiveRefreshStatus,
  } from "$lib/live-refresh";

  interface Props {
    paused: boolean;
    onToggle: () => void;
    onRefresh?: () => void;
    disabled?: boolean;
    refreshing?: boolean;
    status?: LiveRefreshStatus;
  }

  let {
    paused,
    onToggle,
    onRefresh,
    disabled = false,
    refreshing = false,
    status = "live",
  }: Props = $props();

  const liveState = $derived(resolveLiveRefreshState(paused, status));
  const indicator = $derived(resolveLiveRefreshIndicator(liveState));
  const isDisabled = $derived.by(() => {
    assertInvariant(
      typeof disabled === "boolean",
      `disabled must be a boolean, got ${String(disabled)}`,
    );
    return disabled;
  });
  const isRefreshing = $derived.by(() => {
    assertInvariant(
      typeof refreshing === "boolean",
      `refreshing must be a boolean, got ${String(refreshing)}`,
    );
    return refreshing;
  });

  let announcement = $state("");
  let previousState: LiveRefreshState | undefined;

  $effect(() => {
    const nextAnnouncement = resolveLiveRefreshAnnouncement(previousState, liveState);
    if (nextAnnouncement !== null) {
      announcement = nextAnnouncement;
    }
    previousState = liveState;
  });
</script>

<div
  class="inline-flex flex-wrap items-center gap-1 rounded-lg border border-border-control bg-surface
         p-0.5 sm:gap-0"
>
  <span
    class={[
      "inline-flex items-center gap-2 px-2.5 font-mono text-xs font-medium",
      CONTROL_HEIGHT_CLASSES.sm,
      indicator.text,
    ]}
  >
    <span
      aria-hidden="true"
      class={["h-2 w-2 shrink-0 rounded-full", indicator.dot, indicator.pulse && "animate-pulse"]}
    ></span>
    <span>{indicator.label}</span>
  </span>

  <span aria-hidden="true" class="hidden h-4 w-px bg-border-default sm:block"></span>

  <button
    type="button"
    disabled={isDisabled}
    onclick={onToggle}
    class={[
      "inline-flex items-center gap-1.5 rounded-control px-2.5 py-1.5 text-xs",
      "font-medium text-fg-primary transition-colors hover:bg-surface-elevated",
      "disabled:cursor-not-allowed disabled:opacity-50",
      CONTROL_HEIGHT_CLASSES.sm,
    ]}
  >
    {#if paused}
      <svg aria-hidden="true" viewBox="0 0 16 16" fill="currentColor" class="h-3.5 w-3.5 shrink-0">
        <path d="M4.5 3.25v9.5L12.25 8 4.5 3.25Z" />
      </svg>
      <span>Resume updates</span>
    {:else}
      <svg aria-hidden="true" viewBox="0 0 16 16" fill="currentColor" class="h-3.5 w-3.5 shrink-0">
        <rect x="3.75" y="3" width="3" height="10" rx="0.5" />
        <rect x="9.25" y="3" width="3" height="10" rx="0.5" />
      </svg>
      <span>Pause updates</span>
    {/if}
  </button>

  {#if onRefresh}
    <span aria-hidden="true" class="hidden h-4 w-px bg-border-default sm:block"></span>

    <button
      type="button"
      aria-busy={isRefreshing}
      aria-disabled={isRefreshing}
      onclick={() => {
        if (!isRefreshing) {
          onRefresh();
        }
      }}
      class={[
        "inline-flex items-center gap-1.5 rounded-control px-2.5 py-1.5 text-xs",
        "font-medium text-fg-secondary transition-colors",
        CONTROL_HEIGHT_CLASSES.sm,
        isRefreshing
          ? "cursor-wait bg-surface-elevated/60"
          : "hover:bg-surface-elevated hover:text-fg-primary",
      ]}
    >
      {#if isRefreshing}
        <svg
          aria-hidden="true"
          viewBox="0 0 16 16"
          fill="none"
          class="h-3.5 w-3.5 shrink-0 animate-spin"
        >
          <circle
            cx="8"
            cy="8"
            r="5.5"
            stroke="currentColor"
            stroke-width="1.5"
            class="opacity-25"
          />
          <path
            d="M13.5 8a5.5 5.5 0 0 0-5.5-5.5"
            stroke="currentColor"
            stroke-width="1.5"
            stroke-linecap="round"
          />
        </svg>
        <span>Refreshing...</span>
      {:else}
        Refresh now
      {/if}
    </button>
  {/if}

  <span role="status" aria-live="polite" aria-atomic="true" class="sr-only">
    {announcement}
  </span>
</div>
