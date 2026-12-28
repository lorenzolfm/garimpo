<script lang="ts">
  import type { Snippet } from "svelte";
  import { horizontalScrollFades, NO_SCROLL_FADES, type ScrollFades } from "$lib/scroll-fades";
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

  let scrollEl: HTMLDivElement | undefined = $state();
  let fades = $state<ScrollFades>(NO_SCROLL_FADES);

  function syncScrollFades() {
    if (!scrollEl) {
      fades = NO_SCROLL_FADES;
      return;
    }
    fades = horizontalScrollFades(scrollEl);
  }

  $effect(() => {
    const container = scrollEl;
    if (!container) {
      fades = NO_SCROLL_FADES;
      return;
    }
    syncScrollFades();
    if (typeof ResizeObserver === "undefined") {
      return;
    }
    const observer = new ResizeObserver(() => {
      syncScrollFades();
    });
    observer.observe(container);
    if (container.firstElementChild) {
      observer.observe(container.firstElementChild);
    }
    return () => observer.disconnect();
  });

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
    class="data-table-frame relative"
    data-sticky-header={stickyHeader ? "true" : undefined}
    data-sticky-last-column={stickyLastColumn ? "true" : undefined}
    data-scroll-start={fades.showStartFade ? "true" : undefined}
    data-scroll-end={fades.showEndFade ? "true" : undefined}
  >
    <div
      aria-hidden="true"
      class={[
        "pointer-events-none absolute inset-y-0 left-0 z-20 w-6",
        "bg-gradient-to-r from-surface to-transparent transition-opacity duration-150",
        fades.showStartFade ? "opacity-100" : "opacity-0",
      ]}
    ></div>
    {#if !stickyLastColumn}
      <div
        aria-hidden="true"
        class={[
          "pointer-events-none absolute inset-y-0 right-0 z-20 w-6",
          "bg-gradient-to-l from-surface to-transparent transition-opacity duration-150",
          fades.showEndFade ? "opacity-100" : "opacity-0",
        ]}
      ></div>
    {/if}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div
      bind:this={scrollEl}
      onscroll={syncScrollFades}
      tabindex={resolved.maxHeightClass ? 0 : undefined}
      role={resolved.maxHeightClass ? "region" : undefined}
      aria-label={resolved.maxHeightClass ? caption : undefined}
      class={["overflow-x-auto", resolved.maxHeightClass]}
    >
      <table class="w-full border-collapse text-left text-sm">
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
            {#each columns as column}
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
                {column.label}
              </th>
            {/each}
          </tr>
        </thead>
        <tbody class={resolved.style.tbody}>
          {@render children()}
        </tbody>
      </table>
    </div>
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
