<script module lang="ts">
  export interface TabListItem<T extends string = string> {
    readonly id: T;
    readonly label: string;
    readonly tabId?: string;
    readonly panelId?: string;
    readonly warning?: boolean;
    readonly warningLabel?: string;
  }

  export function nextTabIndex(index: number, count: number, key: string): number | null {
    if (!Number.isInteger(count) || count < 2) {
      throw new Error("Invariant violation: TabList requires at least two items");
    }
    if (!Number.isInteger(index) || index < 0 || index >= count) {
      throw new Error("Invariant violation: tab index out of bounds");
    }
    switch (key) {
      case "ArrowRight":
        return (index + 1) % count;
      case "ArrowLeft":
        return (index + count - 1) % count;
      case "Home":
        return 0;
      case "End":
        return count - 1;
      default:
        return null;
    }
  }
</script>

<script lang="ts" generics="T extends string = string">
  import { tick } from "svelte";
  import type { ClassValue } from "svelte/elements";

  interface Props {
    label: string;
    items: readonly TabListItem<T>[];
    value: NoInfer<T>;
    onchange?: (value: T) => void;
    tabIdPrefix?: string;
    panelIdPrefix?: string;
    class?: ClassValue;
  }

  let {
    label,
    items,
    value = $bindable(),
    onchange,
    tabIdPrefix,
    panelIdPrefix,
    class: className = "",
  }: Props = $props();

  let tabElements: Array<HTMLButtonElement | undefined> = [];

  const tabs = $derived.by(() => {
    if (label.trim().length === 0) {
      throw new Error("Invariant violation: TabList label must be non-empty");
    }
    if (items.length < 2) {
      throw new Error("Invariant violation: TabList requires at least two items");
    }
    const index = items.findIndex((item) => item.id === value);
    if (index < 0) {
      throw new Error("Invariant violation: TabList value must match a tab");
    }
    return { items, selectedIndex: index };
  });

  function resolveTabId(item: TabListItem<T>): string | undefined {
    return item.tabId ?? (tabIdPrefix ? `${tabIdPrefix}-${item.id}` : undefined);
  }

  function resolvePanelId(item: TabListItem<T>): string | undefined {
    return item.panelId ?? (panelIdPrefix ? `${panelIdPrefix}-${item.id}` : undefined);
  }

  function selectTab(nextValue: T) {
    value = nextValue;
    onchange?.(nextValue);
  }

  async function handleKeydown(event: KeyboardEvent, currentIndex: number) {
    if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) return;
    const nextIndex = nextTabIndex(currentIndex, items.length, event.key);
    if (nextIndex === null) return;
    event.preventDefault();
    const nextItem = items[nextIndex];
    selectTab(nextItem.id);
    await tick();
    tabElements[nextIndex]?.focus();
  }
</script>

<div
  role="tablist"
  aria-label={label}
  class={["flex flex-wrap gap-1.5 border-b border-border-subtle pb-2", className]}
>
  {#each tabs.items as item, index (item.id)}
    {@const selected = index === tabs.selectedIndex}
    <button
      bind:this={tabElements[index]}
      type="button"
      role="tab"
      id={resolveTabId(item)}
      aria-selected={selected}
      aria-controls={resolvePanelId(item)}
      tabindex={selected ? 0 : -1}
      onclick={() => selectTab(item.id)}
      onkeydown={(event) => void handleKeydown(event, index)}
      class={[
        "inline-flex min-h-11 sm:min-h-9 items-center gap-1.5 rounded-control border px-3 py-1.5 " +
          "font-mono text-xs transition-colors",
        selected
          ? "border-fg-primary bg-surface-elevated font-semibold text-fg-primary"
          : "border-border-control bg-surface-subtle text-fg-secondary " +
            "hover:border-fg-secondary hover:text-fg-primary",
      ]}
    >
      {item.label}{#if item.warning}<span
          aria-hidden="true"
          class="inline-block h-1.5 w-1.5 rounded-full bg-status-warning-dot"
        ></span><span class="sr-only"> ({item.warningLabel?.trim() || "warning"})</span>{/if}
    </button>
  {/each}
</div>
