<script module lang="ts">
  import { assertInvariant } from "$lib/invariant";

  export const TAB_LIST_ITEMS_MAX = 64;

  export type TabListWarning =
    | { readonly warning?: false; readonly warningLabel?: never }
    | { readonly warning: true; readonly warningLabel?: string };

  export type TabListItem<T extends string = string> = {
    readonly id: T;
    readonly label: string;
    readonly tabId?: string;
    readonly panelId?: string;
  } & TabListWarning;

  export function nextTabIndex(index: number, count: number, key: string): number | null {
    assertInvariant(Number.isInteger(count) && count >= 2, "TabList requires at least two items");
    assertInvariant(
      count <= TAB_LIST_ITEMS_MAX,
      `TabList supports at most ${TAB_LIST_ITEMS_MAX} items`,
    );
    assertInvariant(
      Number.isInteger(index) && index >= 0 && index < count,
      "tab index out of bounds",
    );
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
    assertInvariant(label.trim().length > 0, "TabList label must be non-empty");
    assertInvariant(items.length >= 2, "TabList requires at least two items");
    assertInvariant(
      items.length <= TAB_LIST_ITEMS_MAX,
      `TabList supports at most ${TAB_LIST_ITEMS_MAX} items`,
    );
    const resolvedItems = items.map((item) => {
      if (item.warningLabel !== undefined) {
        assertInvariant(item.warning === true, "TabList warningLabel requires warning: true");
        assertInvariant(
          typeof item.warningLabel === "string" && item.warningLabel.trim().length > 0,
          "TabList warningLabel must be non-empty when provided",
        );
      }
      const warningText =
        item.warning === true
          ? item.warningLabel === undefined
            ? "warning"
            : item.warningLabel.trim()
          : null;
      return { item, warningText };
    });
    const index = items.findIndex((item) => item.id === value);
    assertInvariant(index >= 0, "TabList value must match a tab");
    return { items: resolvedItems, selectedIndex: index };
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
  {#each tabs.items as entry, index (entry.item.id)}
    {@const item = entry.item}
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
      {item.label}{#if entry.warningText !== null}<span
          aria-hidden="true"
          class="inline-block h-1.5 w-1.5 rounded-full bg-status-warning-dot"
        ></span><span class="sr-only"> ({entry.warningText})</span>{/if}
    </button>
  {/each}
</div>
