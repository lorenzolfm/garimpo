<script module lang="ts">
  export interface TabListItem<T extends string = string> {
    readonly id: T;
    readonly label: string;
    readonly tabId?: string;
    readonly panelId?: string;
  }
</script>

<script lang="ts" generics="T extends string = string">
  import { tick } from "svelte";
  import type { ClassValue } from "svelte/elements";

  interface Props {
    label: string;
    items: readonly TabListItem<T>[];
    value: T;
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

  $effect.pre(() => {
    if (label.trim().length === 0) {
      throw new Error("Invariant violation: TabList label must be non-empty");
    }
    if (items.length < 2) {
      throw new Error("Invariant violation: TabList requires at least two items");
    }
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
    const count = items.length;
    let nextIndex: number | null = null;
    switch (event.key) {
      case "ArrowRight":
        nextIndex = (currentIndex + 1) % count;
        break;
      case "ArrowLeft":
        nextIndex = (currentIndex - 1 + count) % count;
        break;
      case "Home":
        nextIndex = 0;
        break;
      case "End":
        nextIndex = count - 1;
        break;
      default:
        return;
    }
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
  {#each items as item, index (item.id)}
    {@const selected = value === item.id}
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
        "rounded-control border px-3 py-1.5 font-mono text-xs transition-colors",
        selected
          ? "border-accent/50 bg-accent/10 font-semibold text-accent"
          : "border-border-default bg-surface-subtle text-fg-secondary " +
            "hover:border-border-strong hover:text-fg-primary",
      ]}
    >
      {item.label}
    </button>
  {/each}
</div>
