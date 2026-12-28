<script lang="ts">
  import { assertInvariant, assertNever } from "$lib/invariant";
  import { SKELETON_COUNT_MAX, SKELETON_DELAY_MS, SKELETON_DELAY_MS_MAX } from "$lib/visual-system";
  import type { Snippet } from "svelte";
  import type { ClassValue } from "svelte/elements";

  export type SkeletonVariant = "line" | "row" | "card" | "inbox" | "briefing";

  interface Props {
    active?: boolean;
    delayMs?: number;
    variant?: SkeletonVariant;
    count?: number;
    label?: string;
    class?: ClassValue;
    children?: Snippet;
  }

  let {
    active = true,
    delayMs = SKELETON_DELAY_MS,
    variant = "line",
    count = 3,
    label,
    class: className = "",
    children,
  }: Props = $props();

  function resolveVariant(value: SkeletonVariant): SkeletonVariant {
    switch (value) {
      case "line":
      case "row":
      case "card":
      case "inbox":
      case "briefing":
        return value;
      default:
        return assertNever(value, "SkeletonVariant");
    }
  }

  const resolved = $derived.by(() => {
    const validVariant = resolveVariant(variant);
    assertInvariant(
      Number.isSafeInteger(count) && count >= 1 && count <= SKELETON_COUNT_MAX,
      `Skeleton count must be an integer in [1, ${SKELETON_COUNT_MAX}]`,
    );
    assertInvariant(
      Number.isFinite(delayMs) && delayMs >= 0 && delayMs <= SKELETON_DELAY_MS_MAX,
      `Skeleton delayMs must be a finite number in [0, ${SKELETON_DELAY_MS_MAX}]`,
    );
    assertInvariant(
      label === undefined || label.trim().length > 0,
      "Skeleton label must be non-empty when provided",
    );
    return {
      variant: validVariant,
      delayMs,
      items: Array.from({ length: count }, (_, index) => index),
    };
  });

  let elapsed = $state(false);
  const visible = $derived(active && (resolved.delayMs === 0 || elapsed));

  $effect(() => {
    elapsed = false;
    if (!active || resolved.delayMs === 0) {
      return;
    }
    const timer = setTimeout(() => {
      elapsed = true;
    }, resolved.delayMs);
    return () => {
      clearTimeout(timer);
    };
  });

  const bar = "rounded-control bg-border-subtle motion-safe:animate-pulse";
</script>

{#if label !== undefined}
  <span role="status" class="sr-only">{active ? label : ""}</span>
{/if}

{#if visible}
  <div
    data-skeleton={resolved.variant}
    aria-hidden="true"
    class={["pointer-events-none select-none", className]}
  >
    {#if resolved.variant === "line"}
      <div class="space-y-2">
        {#each resolved.items as item (item)}
          <div
            class={[bar, "h-3.5", item === resolved.items.length - 1 ? "w-2/3" : "w-full"]}
          ></div>
        {/each}
      </div>
    {:else if resolved.variant === "row"}
      <div class="divide-y divide-border-subtle">
        {#each resolved.items as item (item)}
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
    {:else if resolved.variant === "card"}
      <div class="space-y-3 pt-4">
        <div class="flex items-center gap-2">
          <div class={[bar, "h-5 w-20 rounded-full"]}></div>
          <div class={[bar, "h-5 w-24 rounded-full"]}></div>
        </div>
        <div class="space-y-2">
          {#each resolved.items as item (item)}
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
    {:else if resolved.variant === "inbox"}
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
              {#each resolved.items as item (item)}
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
    {:else if resolved.variant === "briefing"}
      <div class="space-y-3 pt-4">
        <div class="flex items-center gap-2">
          <div class={[bar, "h-5 w-20 rounded-full"]}></div>
          <div class={[bar, "h-5 w-24 rounded-full"]}></div>
        </div>
        <div class="space-y-2">
          {#each resolved.items as item (item)}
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
{:else if children}
  {@render children()}
{/if}
