<script module lang="ts">
  import { horizontalScrollFades } from "$lib/scroll-fades";

  export interface TableScrollState {
    readonly canScroll: boolean;
    readonly showStartFade: boolean;
    readonly showEndFade: boolean;
  }

  export const NO_TABLE_SCROLL_STATE: TableScrollState = Object.freeze({
    canScroll: false,
    showStartFade: false,
    showEndFade: false,
  });

  const OVERFLOW_EPSILON_PX = 1;

  type HorizontalScrollMetrics = Pick<HTMLElement, "scrollLeft" | "clientWidth" | "scrollWidth">;

  export function measureTableScroll(metrics: HorizontalScrollMetrics): TableScrollState {
    const { clientWidth, scrollWidth } = metrics;
    if (
      !Number.isFinite(clientWidth) ||
      !Number.isFinite(scrollWidth) ||
      clientWidth <= 0 ||
      scrollWidth <= clientWidth + OVERFLOW_EPSILON_PX
    ) {
      return NO_TABLE_SCROLL_STATE;
    }

    const fades = horizontalScrollFades(metrics);
    return {
      canScroll: true,
      showStartFade: fades.showStartFade,
      showEndFade: fades.showEndFade,
    };
  }
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import SurfaceCard from "./SurfaceCard.svelte";

  export type DataTableAlign = "left" | "right";
  export type DataTableVariant = "card" | "embedded";

  export interface DataTableColumn {
    label: string;
    align?: DataTableAlign;
    class?: string;
    title?: string;
  }

  export type DataTableColumns = readonly [DataTableColumn, ...DataTableColumn[]];

  export type DataTableDensity = "default" | "compact";
  export type DataTableMaxHeight = "sm" | "md" | "lg";

  interface DataTableDensityStyle {
    readonly thead: string;
    readonly headerCell: string;
    readonly tbody: string;
  }

  interface BaseProps {
    caption: string;
    captionVisible?: boolean;
    columns: DataTableColumns;
    density?: DataTableDensity;
    variant?: DataTableVariant;
    stickyLastColumn?: boolean;
    class?: string;
    header?: Snippet;
    children: Snippet;
  }

  type DataTableScrollProps =
    | { maxHeight?: undefined; stickyHeader?: false }
    | { maxHeight: DataTableMaxHeight; stickyHeader?: boolean };

  type Props = BaseProps & DataTableScrollProps;

  const COLUMNS_MAX = 32;

  let {
    caption,
    captionVisible = false,
    columns,
    density = "default",
    variant = "card",
    maxHeight = undefined,
    stickyHeader = false,
    stickyLastColumn = false,
    class: className = "",
    header,
    children,
  }: Props = $props();

  const uid = $props.id();

  let scrollContainerEl = $state<HTMLDivElement | undefined>(undefined);
  let tableEl = $state<HTMLTableElement | undefined>(undefined);
  let scrollState = $state.raw<TableScrollState>(NO_TABLE_SCROLL_STATE);

  let focusedTooltipIndex = $state<number | null>(null);
  let hoveredTooltipIndex = $state<number | null>(null);
  let toggledTooltipIndex = $state<number | null>(null);
  let dismissedTooltipIndex = $state<number | null>(null);
  let pointerFocusedTooltip = false;

  const densityStyles: Record<DataTableDensity, DataTableDensityStyle> = {
    default: {
      thead:
        "border-b border-border-subtle bg-surface-header/70 font-mono text-[11px] font-medium " +
        "uppercase tracking-wider text-fg-muted",
      headerCell: "px-4 py-3",
      tbody: "divide-y divide-border-subtle",
    },
    compact: {
      thead:
        "border-b border-border-subtle bg-surface-header/70 font-mono text-[11px] font-medium " +
        "uppercase tracking-wider text-fg-muted",
      headerCell: "px-4 py-2.5",
      tbody: "divide-y divide-border-subtle",
    },
  };

  const alignClasses: Record<DataTableAlign, string> = {
    left: "",
    right: "text-right",
  };

  const maxHeightClasses: Record<DataTableMaxHeight, string> = {
    sm: "max-h-64 overflow-y-auto",
    md: "max-h-80 overflow-y-auto",
    lg: "max-h-96 overflow-y-auto",
  };

  function resolveMaxHeightClass(value: DataTableMaxHeight | undefined): string {
    if (value === undefined) {
      return "";
    }
    const heightClass = maxHeightClasses[value];
    if (heightClass === undefined) {
      throw new Error(`Invariant violation: unknown DataTableMaxHeight ${String(value)}`);
    }
    return heightClass;
  }

  function resolveDensityStyle(value: DataTableDensity): DataTableDensityStyle {
    const style = densityStyles[value];
    if (style === undefined) {
      throw new Error(`Invariant violation: unknown DataTableDensity ${String(value)}`);
    }
    return style;
  }

  function assertNeverVariant(value: never): never {
    throw new Error(`Invariant violation: unknown DataTableVariant ${String(value)}`);
  }

  function resolveVariant(value: DataTableVariant): DataTableVariant {
    switch (value) {
      case "card":
      case "embedded":
        return value;
      default:
        return assertNeverVariant(value);
    }
  }

  function resolveAlignClass(align: DataTableAlign | undefined): string {
    const resolved = align ?? "left";
    const alignClass = alignClasses[resolved];
    if (alignClass === undefined) {
      throw new Error(`Invariant violation: unknown DataTableAlign ${String(align)}`);
    }
    return alignClass;
  }

  function validateTableProps(
    tableCaption: string,
    tableColumns: readonly DataTableColumn[],
  ): void {
    if (tableCaption.trim().length === 0) {
      throw new Error("Invariant violation: DataTable caption must be non-empty");
    }
    if (tableColumns.length === 0) {
      throw new Error("Invariant violation: DataTable requires at least one column");
    }
    if (tableColumns.length > COLUMNS_MAX) {
      throw new Error(
        `Invariant violation: DataTable column count ${tableColumns.length} exceeds ${COLUMNS_MAX}`,
      );
    }
    for (const column of tableColumns) {
      if (column.label.trim().length === 0) {
        throw new Error("Invariant violation: DataTable column label must be non-empty");
      }
      if (column.title !== undefined && column.title.trim().length === 0) {
        throw new Error(
          "Invariant violation: DataTable column title must be non-empty when provided",
        );
      }
      resolveAlignClass(column.align);
    }
  }

  function updateScrollState() {
    if (!scrollContainerEl) {
      scrollState = NO_TABLE_SCROLL_STATE;
      return;
    }
    const next = measureTableScroll(scrollContainerEl);
    if (
      next.canScroll !== scrollState.canScroll ||
      next.showStartFade !== scrollState.showStartFade ||
      next.showEndFade !== scrollState.showEndFade
    ) {
      scrollState = next;
    }
  }

  $effect(() => {
    const scroller = scrollContainerEl;
    const table = tableEl;
    void columns;
    if (!scroller) {
      scrollState = NO_TABLE_SCROLL_STATE;
      return;
    }

    updateScrollState();
    scroller.addEventListener("scroll", updateScrollState, { passive: true });

    if (typeof ResizeObserver !== "undefined") {
      const observer = new ResizeObserver(() => {
        updateScrollState();
      });
      observer.observe(scroller);
      if (table) {
        observer.observe(table);
      }
      return () => {
        scroller.removeEventListener("scroll", updateScrollState);
        observer.disconnect();
      };
    }

    if (typeof window !== "undefined") {
      window.addEventListener("resize", updateScrollState);
      return () => {
        scroller.removeEventListener("scroll", updateScrollState);
        window.removeEventListener("resize", updateScrollState);
      };
    }

    return () => {
      scroller.removeEventListener("scroll", updateScrollState);
    };
  });

  function isTooltipOpen(index: number): boolean {
    return (
      dismissedTooltipIndex !== index &&
      (focusedTooltipIndex === index ||
        hoveredTooltipIndex === index ||
        toggledTooltipIndex === index)
    );
  }

  function handleTooltipPointerDown() {
    pointerFocusedTooltip = true;
  }

  function handleTooltipFocus(index: number) {
    if (pointerFocusedTooltip) {
      return;
    }
    focusedTooltipIndex = index;
    if (dismissedTooltipIndex === index) {
      dismissedTooltipIndex = null;
    }
  }

  function handleTooltipBlur(index: number) {
    pointerFocusedTooltip = false;
    if (focusedTooltipIndex === index) {
      focusedTooltipIndex = null;
    }
    if (toggledTooltipIndex === index) {
      toggledTooltipIndex = null;
    }
    if (dismissedTooltipIndex === index) {
      dismissedTooltipIndex = null;
    }
  }

  function handleTooltipClick(index: number) {
    pointerFocusedTooltip = false;
    if (toggledTooltipIndex === index) {
      toggledTooltipIndex = null;
      if (focusedTooltipIndex === index) {
        focusedTooltipIndex = null;
      }
      if (hoveredTooltipIndex === index) {
        hoveredTooltipIndex = null;
      }
    } else {
      toggledTooltipIndex = index;
      if (dismissedTooltipIndex === index) {
        dismissedTooltipIndex = null;
      }
    }
  }

  function handleTooltipKeydown(event: KeyboardEvent, index: number) {
    if (event.key === "Escape" && isTooltipOpen(index)) {
      event.stopPropagation();
      dismissedTooltipIndex = index;
      if (focusedTooltipIndex === index) {
        focusedTooltipIndex = null;
      }
      if (hoveredTooltipIndex === index) {
        hoveredTooltipIndex = null;
      }
      if (toggledTooltipIndex === index) {
        toggledTooltipIndex = null;
      }
    }
  }

  function handleTooltipMouseEnter(index: number) {
    hoveredTooltipIndex = index;
    if (dismissedTooltipIndex === index) {
      dismissedTooltipIndex = null;
    }
  }

  function handleTooltipMouseLeave(index: number) {
    if (hoveredTooltipIndex === index) {
      hoveredTooltipIndex = null;
    }
  }

  const containerClass = $derived(className ? `overflow-hidden ${className}` : "overflow-hidden");

  const resolved = $derived.by(() => {
    validateTableProps(caption, columns);
    const maxHeightClass = resolveMaxHeightClass(maxHeight);
    if (stickyHeader && maxHeight === undefined) {
      throw new Error("Invariant violation: DataTable stickyHeader requires maxHeight");
    }
    return {
      style: resolveDensityStyle(density),
      variant: resolveVariant(variant),
      maxHeightClass,
    };
  });
</script>

{#snippet tableContent()}
  {#if header}
    {@render header()}
  {/if}
  <div
    class={["data-table-frame relative", header ? "rounded-b-[inherit]" : "rounded-[inherit]"]}
    data-sticky-header={stickyHeader ? "true" : undefined}
    data-sticky-last-column={stickyLastColumn ? "true" : undefined}
    data-scroll-start={scrollState.showStartFade ? "true" : undefined}
    data-scroll-end={scrollState.showEndFade ? "true" : undefined}
  >
    <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard users scroll the table here.) -->
    <div
      bind:this={scrollContainerEl}
      tabindex={scrollState.canScroll || resolved.maxHeightClass ? 0 : undefined}
      role="region"
      aria-label={caption}
      class={[
        "overflow-x-auto rounded-[inherit] focus-visible:-outline-offset-2",
        resolved.maxHeightClass,
      ]}
    >
      <table bind:this={tableEl} class="w-full border-collapse text-left text-sm">
        <caption
          class={captionVisible
            ? "border-b border-border-subtle bg-surface-header/50 px-4 py-2.5 text-left text-xs " +
              "font-medium text-fg-secondary"
            : "sr-only"}
        >
          {caption}
        </caption>
        <thead class={resolved.style.thead}>
          <tr>
            {#each columns as column, index}
              {#if column.title !== undefined}
                {@const tooltipId = `${uid}-col-tip-${index}`}
                {@const open = isTooltipOpen(index)}
                <th
                  scope="col"
                  title={column.title}
                  class={[
                    resolved.style.headerCell,
                    resolveAlignClass(column.align),
                    stickyHeader &&
                      "sticky top-0 z-10 bg-surface-header " +
                        "shadow-[inset_0_-1px_0_var(--color-border-subtle)]",
                    column.class,
                  ]}
                >
                  <!-- svelte-ignore a11y_no_static_element_interactions -->
                  <span
                    class={[
                      "relative inline-flex items-center gap-1.5",
                      column.align === "right" && "justify-end",
                    ]}
                    onmouseenter={() => handleTooltipMouseEnter(index)}
                    onmouseleave={() => handleTooltipMouseLeave(index)}
                  >
                    <span>{column.label}</span>
                    <button
                      type="button"
                      aria-label={`${column.label} info`}
                      aria-describedby={tooltipId}
                      aria-expanded={open ? "true" : "false"}
                      onpointerdown={handleTooltipPointerDown}
                      onfocus={() => handleTooltipFocus(index)}
                      onblur={() => handleTooltipBlur(index)}
                      onclick={() => handleTooltipClick(index)}
                      onkeydown={(event) => handleTooltipKeydown(event, index)}
                      class="inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-full
                             text-fg-muted transition-colors hover:text-fg-primary
                             focus-visible:text-fg-primary"
                    >
                      <svg
                        aria-hidden="true"
                        viewBox="0 0 16 16"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="1.5"
                        class="h-3.5 w-3.5"
                      >
                        <circle cx="8" cy="8" r="6.25" />
                        <path d="M8 7.25v3.5" stroke-linecap="round" />
                        <circle cx="8" cy="5" r="0.6" fill="currentColor" stroke="none" />
                      </svg>
                    </button>
                    <span
                      id={tooltipId}
                      role="tooltip"
                      data-visible={open ? "true" : "false"}
                      class={[
                        "absolute top-full z-30 w-56 pt-1.5 text-left font-sans text-xs " +
                          "font-normal tracking-normal normal-case whitespace-normal " +
                          "transition-opacity duration-150",
                        column.align === "right" ? "right-0" : "left-0",
                        open ? "opacity-100" : "pointer-events-none opacity-0",
                      ]}
                    >
                      <span
                        class="block rounded-control border border-border-default bg-surface
                               px-2.5 py-1.5 text-fg-primary shadow-sm"
                      >
                        {column.title}
                      </span>
                    </span>
                  </span>
                </th>
              {:else}
                <th
                  scope="col"
                  class={[
                    resolved.style.headerCell,
                    resolveAlignClass(column.align),
                    stickyHeader &&
                      "sticky top-0 z-10 bg-surface-header " +
                        "shadow-[inset_0_-1px_0_var(--color-border-subtle)]",
                    column.class,
                  ]}
                >
                  {column.label}
                </th>
              {/if}
            {/each}
          </tr>
        </thead>
        <tbody class={resolved.style.tbody}>
          {@render children()}
        </tbody>
      </table>
    </div>
    {#if scrollState.showStartFade}
      <div
        aria-hidden="true"
        data-table-scroll-fade="start"
        class="pointer-events-none absolute inset-y-0 left-0 z-10 w-8 bg-linear-to-r from-surface
               to-transparent"
      ></div>
    {/if}
    {#if !stickyLastColumn && scrollState.showEndFade}
      <div
        aria-hidden="true"
        data-table-scroll-fade="end"
        class="pointer-events-none absolute inset-y-0 right-0 z-10 w-8 bg-linear-to-l from-surface
               to-transparent"
      ></div>
    {/if}
  </div>
{/snippet}

{#if resolved.variant === "embedded"}
  <div class={containerClass}>
    {@render tableContent()}
  </div>
{:else}
  <SurfaceCard as="div" padding="none" class={containerClass}>
    {@render tableContent()}
  </SurfaceCard>
{/if}

<style>
  .data-table-frame[data-sticky-last-column="true"] thead th:last-child,
  .data-table-frame[data-sticky-last-column="true"]
    tbody
    :global(tr > td:last-child:not([colspan]):not(:first-child)) {
    position: sticky;
    right: 0;
    border-left: 1px solid var(--color-border-subtle);
  }

  .data-table-frame[data-sticky-last-column="true"] thead th:last-child {
    z-index: 15;
    background-color: var(--color-surface-header);
  }

  .data-table-frame[data-sticky-last-column="true"]
    tbody
    :global(tr > td:last-child:not([colspan]):not(:first-child)) {
    z-index: 10;
    background-color: var(--color-surface);
  }

  .data-table-frame[data-sticky-last-column="true"]
    tbody
    :global(tr:hover > td:last-child:not([colspan]):not(:first-child)) {
    background-color: color-mix(in srgb, var(--color-surface) 95%, var(--color-fg-primary));
  }

  .data-table-frame[data-sticky-last-column="true"]
    tbody
    :global(tr > td:last-child:not([colspan]):not(:first-child):focus-within) {
    z-index: 20;
  }

  .data-table-frame[data-sticky-header="true"] {
    --sticky-header-border: inset 0 -1px 0 var(--color-border-subtle);
  }

  .data-table-frame[data-sticky-last-column="true"][data-scroll-end="true"] thead th:last-child {
    box-shadow:
      -8px 0 14px -8px var(--color-surface-overlay),
      var(--sticky-header-border, 0 0 0 0 transparent);
  }

  .data-table-frame[data-sticky-last-column="true"][data-scroll-end="true"]
    tbody
    :global(tr > td:last-child:not([colspan]):not(:first-child)) {
    box-shadow: -8px 0 14px -8px var(--color-surface-overlay);
  }
</style>
