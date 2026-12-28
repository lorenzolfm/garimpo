<script lang="ts">
  import { SKELETON_DELAY_MS } from "$lib/visual-system";
  import type { ClassValue } from "svelte/elements";

  export type SkeletonVariant = "line" | "row" | "card" | "inbox" | "briefing";

  interface Props {
    active?: boolean;
    delayMs?: number;
    variant?: SkeletonVariant;
    count?: number;
    label?: string;
    class?: ClassValue;
  }

  let {
    active = true,
    delayMs = SKELETON_DELAY_MS,
    variant = "line",
    count = 3,
    label,
    class: className = "",
  }: Props = $props();

  let elapsed = $state(false);
  const visible = $derived(active && (delayMs <= 0 || elapsed));

  $effect(() => {
    if (!active || delayMs <= 0) {
      elapsed = false;
      return;
    }
    const timer = setTimeout(() => {
      elapsed = true;
    }, delayMs);
    return () => {
      clearTimeout(timer);
    };
  });

  const bar = "rounded-control bg-border-subtle motion-safe:animate-pulse";
  const items = $derived(Array.from({ length: Math.max(1, count) }, (_, index) => index));
</script>

{#if active && label}
  <span role="status" class="sr-only">{label}</span>
{/if}

{#if active && visible}
  <div
    data-skeleton={variant}
    aria-hidden="true"
    class={["pointer-events-none select-none", className]}
  >
    {#if variant === "line"}
      <div class="space-y-2">
        {#each items as item (item)}
          <div class={[bar, "h-3.5", item === items.length - 1 ? "w-2/3" : "w-full"]}></div>
        {/each}
      </div>
    {:else if variant === "row"}
      <div class="divide-y divide-border-subtle">
        {#each items as item (item)}
          <div class="flex h-10 items-center justify-between gap-3 px-3.5">
            <div class="flex min-w-0 flex-1 items-center gap-2.5">
              <div class={[bar, "h-4 w-4 shrink-0 rounded-full"]}></div>
              <div class={[bar, "h-3.5", item % 2 === 0 ? "w-3/5" : "w-2/5"]}></div>
            </div>
            <div class="flex shrink-0 items-center gap-2">
              <div class={[bar, "h-5 w-16"]}></div>
              <div class={[bar, "h-5 w-14"]}></div>
              <div class={[bar, "h-3.5 w-8"]}></div>
            </div>
          </div>
        {/each}
      </div>
    {:else if variant === "card"}
      <div class="space-y-3 pt-4">
        <div class="flex items-center gap-2">
          <div class={[bar, "h-5 w-20 rounded-full"]}></div>
          <div class={[bar, "h-5 w-24 rounded-full"]}></div>
        </div>
        <div class="space-y-2">
          {#each items as item (item)}
            <div
              class={[
                "flex h-10 items-center justify-between gap-3 rounded-control",
                "border border-border-subtle bg-surface-subtle px-3",
              ]}
            >
              <div class={[bar, "h-3.5", item % 2 === 0 ? "w-2/3" : "w-1/2"]}></div>
              <div class={[bar, "h-4 w-14"]}></div>
            </div>
          {/each}
        </div>
      </div>
    {:else if variant === "inbox"}
      <div class="space-y-4">
        {#each [0, 1] as panel (panel)}
          <div class="surface-card overflow-hidden rounded-card border border-border-subtle">
            <div
              class={[
                "flex h-10 items-center justify-between border-b border-border-subtle",
                "bg-surface-subtle px-3.5",
              ]}
            >
              <div class="flex items-center gap-2.5">
                <div class={[bar, "h-4 w-4"]}></div>
                <div class={[bar, "h-4 w-28"]}></div>
                <div class={[bar, "h-3.5 w-24"]}></div>
              </div>
              <div class={[bar, "h-3.5 w-16"]}></div>
            </div>
            <div class="divide-y divide-border-subtle">
              {#each items as item (item)}
                <div class="flex h-10 items-center justify-between gap-3 px-3.5">
                  <div class="flex min-w-0 flex-1 items-center gap-2.5">
                    <div class={[bar, "h-4 w-4 shrink-0 rounded-full"]}></div>
                    <div class={[bar, "h-3.5", item % 2 === 0 ? "w-3/5" : "w-1/2"]}></div>
                  </div>
                  <div class="flex shrink-0 items-center gap-2">
                    <div class={[bar, "h-5 w-20"]}></div>
                    <div class={[bar, "h-5 w-14"]}></div>
                    <div class={[bar, "h-3.5 w-8"]}></div>
                  </div>
                </div>
              {/each}
            </div>
          </div>
        {/each}
      </div>
    {:else if variant === "briefing"}
      <div class="space-y-3 pt-4">
        <div class="flex items-center gap-2">
          <div class={[bar, "h-5 w-20 rounded-full"]}></div>
          <div class={[bar, "h-5 w-24 rounded-full"]}></div>
        </div>
        <div class="space-y-2">
          {#each items as item (item)}
            <div
              class={[
                "flex h-10 items-center justify-between gap-3 rounded-control",
                "border border-border-subtle bg-surface-subtle px-3",
              ]}
            >
              <div class={[bar, "h-3.5", item % 2 === 0 ? "w-3/5" : "w-1/2"]}></div>
              <div class={[bar, "h-4 w-16"]}></div>
            </div>
          {/each}
        </div>
      </div>
    {/if}
  </div>
{/if}
