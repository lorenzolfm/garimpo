<script module lang="ts">
  import { assertInvariant, assertNever } from "$lib/invariant";
  import { horizontalScrollFades, SCROLL_FADE_EPSILON_PX } from "$lib/scroll-fades";

  export type TableScrollState =
    | {
        readonly canScroll: false;
        readonly showStartFade: false;
        readonly showEndFade: false;
      }
    | {
        readonly canScroll: true;
        readonly showStartFade: boolean;
        readonly showEndFade: boolean;
      };

  export const NO_TABLE_SCROLL_STATE: TableScrollState = Object.freeze({
    canScroll: false,
    showStartFade: false,
    showEndFade: false,
  });

  export type TableTooltipReason = "hover" | "focus" | "hover-focus" | "pinned";

  export type TableTooltipState =
    | { readonly kind: "closed" }
    | {
        readonly kind: "open";
        readonly columnIndex: number;
        readonly reason: TableTooltipReason;
      };

  export const CLOSED_TABLE_TOOLTIP_STATE: TableTooltipState = Object.freeze({
    kind: "closed",
  });

  export type TableTooltipEvent =
    | { readonly kind: "mouse_enter"; readonly columnIndex: number }
    | { readonly kind: "mouse_leave"; readonly columnIndex: number }
    | { readonly kind: "focus"; readonly columnIndex: number }
    | { readonly kind: "blur"; readonly columnIndex: number }
    | { readonly kind: "toggle"; readonly columnIndex: number }
    | { readonly kind: "dismiss" };

  export type DataTableAlign = "left" | "center" | "right";
  type TableTooltipRect = Pick<DOMRectReadOnly, "top" | "right" | "bottom" | "left">;
  type TableTooltipSize = Pick<DOMRectReadOnly, "width" | "height">;

  interface TableTooltipPosition {
    readonly left: number;
    readonly top: number;
    readonly placement: "bottom" | "top";
  }

  const TOOLTIP_VIEWPORT_MARGIN_PX = 8;

  // The worker utilisation table has a date, up to 256 machines (`WINDOW_WORKERS_MAX` in
  // `database/ci/src/queries/performance.rs`) and a tracked change.
  const COLUMNS_MAX = 258;

  type HorizontalScrollMetrics = Pick<HTMLElement, "scrollLeft" | "clientWidth" | "scrollWidth">;

  function assertValidColumnCount(columnCount: number): void {
    if (!Number.isInteger(columnCount) || columnCount <= 0 || columnCount > COLUMNS_MAX) {
      throw new Error(
        `Invariant violation: DataTable column count ${String(columnCount)} ` +
          `must be in 1..=${COLUMNS_MAX}`,
      );
    }
  }

  function assertValidColumnIndex(columnIndex: number, columnCount: number): void {
    if (!Number.isInteger(columnIndex) || columnIndex < 0 || columnIndex >= columnCount) {
      throw new Error(
        `Invariant violation: DataTable column index ${String(columnIndex)} ` +
          `out of range 0..${columnCount}`,
      );
    }
  }

  function assertNeverTooltipEvent(event: never): never {
    throw new Error(`Invariant violation: unknown TableTooltipEvent ${String(event)}`);
  }

  export function measureTableScroll(metrics: HorizontalScrollMetrics): TableScrollState {
    if (metrics === null || typeof metrics !== "object") {
      throw new Error("Invariant violation: measureTableScroll requires a metrics object");
    }

    const { scrollLeft, clientWidth, scrollWidth } = metrics;
    const finiteMetrics =
      Number.isFinite(scrollLeft) && Number.isFinite(clientWidth) && Number.isFinite(scrollWidth);
    if (!finiteMetrics || clientWidth <= 0 || scrollWidth <= clientWidth + SCROLL_FADE_EPSILON_PX) {
      return NO_TABLE_SCROLL_STATE;
    }

    const fades = horizontalScrollFades(metrics);
    return {
      canScroll: true,
      showStartFade: fades.showStartFade,
      showEndFade: fades.showEndFade,
    };
  }

  export function transitionTableTooltip(
    state: TableTooltipState,
    event: TableTooltipEvent,
    columnCount: number,
  ): TableTooltipState {
    assertValidColumnCount(columnCount);
    if (state.kind === "open") {
      assertValidColumnIndex(state.columnIndex, columnCount);
    }

    let next: TableTooltipState;
    switch (event.kind) {
      case "dismiss":
        next = CLOSED_TABLE_TOOLTIP_STATE;
        break;
      case "mouse_enter": {
        assertValidColumnIndex(event.columnIndex, columnCount);
        if (state.kind === "open" && state.columnIndex === event.columnIndex) {
          next =
            state.reason === "focus"
              ? { kind: "open", columnIndex: event.columnIndex, reason: "hover-focus" }
              : state;
        } else {
          next = { kind: "open", columnIndex: event.columnIndex, reason: "hover" };
        }
        break;
      }
      case "mouse_leave": {
        assertValidColumnIndex(event.columnIndex, columnCount);
        if (state.kind !== "open" || state.columnIndex !== event.columnIndex) {
          next = state;
        } else if (state.reason === "hover") {
          next = CLOSED_TABLE_TOOLTIP_STATE;
        } else if (state.reason === "hover-focus") {
          next = { kind: "open", columnIndex: event.columnIndex, reason: "focus" };
        } else {
          next = state;
        }
        break;
      }
      case "focus": {
        assertValidColumnIndex(event.columnIndex, columnCount);
        if (state.kind === "open" && state.columnIndex === event.columnIndex) {
          next =
            state.reason === "hover"
              ? { kind: "open", columnIndex: event.columnIndex, reason: "hover-focus" }
              : state;
        } else {
          next = { kind: "open", columnIndex: event.columnIndex, reason: "focus" };
        }
        break;
      }
      case "blur": {
        assertValidColumnIndex(event.columnIndex, columnCount);
        if (state.kind !== "open" || state.columnIndex !== event.columnIndex) {
          next = state;
        } else if (state.reason === "hover-focus") {
          next = { kind: "open", columnIndex: event.columnIndex, reason: "hover" };
        } else if (state.reason === "focus" || state.reason === "pinned") {
          next = CLOSED_TABLE_TOOLTIP_STATE;
        } else {
          next = state;
        }
        break;
      }
      case "toggle": {
        assertValidColumnIndex(event.columnIndex, columnCount);
        if (state.kind === "open" && state.columnIndex === event.columnIndex) {
          next =
            state.reason === "hover"
              ? { kind: "open", columnIndex: event.columnIndex, reason: "pinned" }
              : CLOSED_TABLE_TOOLTIP_STATE;
        } else {
          next = { kind: "open", columnIndex: event.columnIndex, reason: "pinned" };
        }
        break;
      }
      default:
        return assertNeverTooltipEvent(event);
    }

    if (next.kind === "open") {
      assertValidColumnIndex(next.columnIndex, columnCount);
    }
    return next;
  }

  export function isRectVisibleInBounds(rect: TableTooltipRect, bounds: TableTooltipRect): boolean {
    return (
      Math.min(rect.right, bounds.right) > Math.max(rect.left, bounds.left) &&
      Math.min(rect.bottom, bounds.bottom) > Math.max(rect.top, bounds.top)
    );
  }

  export function computeTableTooltipPosition(
    trigger: TableTooltipRect,
    size: TableTooltipSize,
    viewport: TableTooltipRect,
    align: DataTableAlign,
  ): TableTooltipPosition {
    assertInvariant(isRectVisibleInBounds(trigger, viewport), "tooltip trigger must be visible");
    assertInvariant(Number.isFinite(size.width) && size.width > 0, "invalid tooltip width");
    assertInvariant(Number.isFinite(size.height) && size.height > 0, "invalid tooltip height");

    const margin = TOOLTIP_VIEWPORT_MARGIN_PX;
    let preferredLeft: number;
    switch (align) {
      case "left":
        preferredLeft = trigger.left;
        break;
      case "center":
        preferredLeft = (trigger.left + trigger.right - size.width) / 2;
        break;
      case "right":
        preferredLeft = trigger.right - size.width;
        break;
      default:
        assertNever(align, "DataTableAlign");
    }
    const left = Math.max(
      viewport.left + margin,
      Math.min(preferredLeft, viewport.right - margin - size.width),
    );

    const below = viewport.bottom - margin - trigger.bottom;
    const above = trigger.top - viewport.top - margin;
    const placeBelow = below >= size.height || below >= above;
    const preferredTop = placeBelow ? trigger.bottom : trigger.top - size.height;
    const top = Math.max(
      viewport.top + margin,
      Math.min(preferredTop, viewport.bottom - margin - size.height),
    );

    return { left, top, placement: placeBelow ? "bottom" : "top" };
  }
</script>

<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import SurfaceCard from "./SurfaceCard.svelte";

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
    preserveHeaderCase?: boolean;
    class?: string;
    header?: Snippet;
    headerCell?: Snippet<[DataTableColumn, number]>;
    children: Snippet;
  }

  type DataTableScrollProps =
    | { maxHeight?: undefined; stickyHeader?: false }
    | { maxHeight: DataTableMaxHeight; stickyHeader?: boolean };

  type Props = BaseProps & DataTableScrollProps;

  let {
    caption,
    captionVisible = false,
    columns,
    density = "default",
    variant = "card",
    maxHeight = undefined,
    stickyHeader = false,
    stickyLastColumn = false,
    preserveHeaderCase = false,
    class: className = "",
    header,
    headerCell,
    children,
  }: Props = $props();

  const uid = $props.id();

  let scrollContainerEl = $state<HTMLDivElement | undefined>(undefined);
  let tableEl = $state<HTMLTableElement | undefined>(undefined);
  let scrollState = $state.raw<TableScrollState>(NO_TABLE_SCROLL_STATE);
  let tooltipState = $state.raw<TableTooltipState>(CLOSED_TABLE_TOOLTIP_STATE);
  const activeIndex = $derived(tooltipState.kind === "open" ? tooltipState.columnIndex : null);

  const densityStyles: Record<DataTableDensity, DataTableDensityStyle> = {
    default: {
      thead:
        "border-b border-border-subtle bg-surface-header/70 font-mono text-[11px] font-medium " +
        "text-fg-muted",
      headerCell: "px-4 py-3",
      tbody: "divide-y divide-border-subtle",
    },
    compact: {
      thead:
        "border-b border-border-subtle bg-surface-header/70 font-mono text-[11px] font-medium " +
        "text-fg-muted",
      headerCell: "px-4 py-2.5",
      tbody: "divide-y divide-border-subtle",
    },
  };

  interface DataTableAlignStyle {
    readonly text: string;
    readonly justify: string;
  }

  const alignStyles: Record<DataTableAlign, DataTableAlignStyle> = {
    left: { text: "", justify: "" },
    center: { text: "text-center", justify: "justify-center" },
    right: { text: "text-right", justify: "justify-end" },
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

  function resolveAlignStyle(align: DataTableAlign | undefined): DataTableAlignStyle {
    const resolved = align ?? "left";
    const style = alignStyles[resolved];
    if (style === undefined) {
      throw new Error(`Invariant violation: unknown DataTableAlign ${String(align)}`);
    }
    return style;
  }

  function resolveAlignClass(align: DataTableAlign | undefined): string {
    return resolveAlignStyle(align).text;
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
    const current = untrack(() => scrollState);
    const next = scrollContainerEl ? measureTableScroll(scrollContainerEl) : NO_TABLE_SCROLL_STATE;
    if (
      next.canScroll !== current.canScroll ||
      next.showStartFade !== current.showStartFade ||
      next.showEndFade !== current.showEndFade
    ) {
      scrollState = next;
    }
  }

  $effect(() => {
    const scroller = scrollContainerEl;
    const table = tableEl;
    if (!scroller) {
      scrollState = NO_TABLE_SCROLL_STATE;
      return;
    }

    updateScrollState();
    scroller.addEventListener("scroll", updateScrollState, { passive: true });

    let observer: ResizeObserver | undefined;
    let listeningWindowResize = false;
    if (typeof ResizeObserver !== "undefined") {
      observer = new ResizeObserver(() => {
        updateScrollState();
      });
      observer.observe(scroller);
      if (table) {
        observer.observe(table);
      }
    } else if (typeof window !== "undefined") {
      window.addEventListener("resize", updateScrollState);
      listeningWindowResize = true;
    }

    return () => {
      scroller.removeEventListener("scroll", updateScrollState);
      if (observer) {
        observer.disconnect();
      }
      if (listeningWindowResize) {
        window.removeEventListener("resize", updateScrollState);
      }
    };
  });

  $effect(() => {
    const currentColumns = columns;
    untrack(() => {
      updateScrollState();
      if (tooltipState.kind === "open") {
        const activeColumn = currentColumns[tooltipState.columnIndex];
        if (!activeColumn || activeColumn.title === undefined) {
          tooltipState = CLOSED_TABLE_TOOLTIP_STATE;
        }
      }
    });
  });

  $effect(() => {
    const index = activeIndex;
    if (index === null) {
      return;
    }

    const scroller = scrollContainerEl;
    const wrapper = tableEl?.tHead?.querySelector(`[data-col-tooltip="${index}"]`);
    const trigger = wrapper?.querySelector("button");
    const tooltip = wrapper?.querySelector<HTMLElement>('[role="tooltip"]');
    if (!scroller || !wrapper || !trigger || !tooltip) {
      tooltipState = CLOSED_TABLE_TOOLTIP_STATE;
      return;
    }

    const align = columns[index].align ?? "left";
    const viewport = window.visualViewport;
    const inset = 2 * TOOLTIP_VIEWPORT_MARGIN_PX;
    const syncTooltipPosition = () => {
      const left = viewport?.offsetLeft ?? 0;
      const top = viewport?.offsetTop ?? 0;
      const width = viewport?.width ?? document.documentElement.clientWidth;
      const height = viewport?.height ?? document.documentElement.clientHeight;
      const bounds = { left, top, right: left + width, bottom: top + height };
      const triggerRect = trigger.getBoundingClientRect();
      if (
        width <= inset ||
        height <= inset ||
        !isRectVisibleInBounds(triggerRect, bounds) ||
        !isRectVisibleInBounds(triggerRect, scroller.getBoundingClientRect())
      ) {
        tooltipState = CLOSED_TABLE_TOOLTIP_STATE;
        return;
      }

      // Pinch zoom can shrink the visible area without changing CSS viewport units.
      tooltip.style.maxWidth = `${width - inset}px`;
      tooltip.style.maxHeight = `${height - inset}px`;
      const size = tooltip.getBoundingClientRect();
      const position = computeTableTooltipPosition(triggerRect, size, bounds, align);
      tooltip.style.left = `${position.left}px`;
      tooltip.style.top = `${position.top}px`;
      if (tooltip.dataset.placement !== position.placement) {
        tooltip.dataset.placement = position.placement;
      }
    };

    function handleWindowKeydown(event: KeyboardEvent) {
      if (event.key === "Escape") {
        dispatchTooltip({ kind: "dismiss" });
      }
    }

    const handleWindowPointerDown = (event: PointerEvent) => {
      const target = event.target;
      if (!(target instanceof Node) || !wrapper.contains(target)) {
        dispatchTooltip({ kind: "dismiss" });
      }
    };

    syncTooltipPosition();
    const observer = new ResizeObserver(syncTooltipPosition);
    observer.observe(document.body);
    observer.observe(scroller);
    observer.observe(wrapper);
    observer.observe(trigger);
    observer.observe(tooltip);

    const listeners = new AbortController();
    const { signal } = listeners;
    window.addEventListener("scroll", syncTooltipPosition, {
      signal,
      passive: true,
      capture: true,
    });
    window.addEventListener("resize", syncTooltipPosition, { signal });
    viewport?.addEventListener("resize", syncTooltipPosition, { signal });
    viewport?.addEventListener("scroll", syncTooltipPosition, { signal });
    window.addEventListener("keydown", handleWindowKeydown, { signal });
    window.addEventListener("pointerdown", handleWindowPointerDown, { signal });
    return () => {
      observer.disconnect();
      listeners.abort();
    };
  });

  function dispatchTooltip(event: TableTooltipEvent) {
    tooltipState = transitionTableTooltip(tooltipState, event, columns.length);
  }

  function handleTooltipFocus(event: FocusEvent, index: number) {
    const target = event.currentTarget;
    if (target instanceof HTMLElement && !target.matches(":focus-visible")) {
      return;
    }
    dispatchTooltip({ kind: "focus", columnIndex: index });
  }

  function handleTooltipKeydown(event: KeyboardEvent, index: number) {
    if (event.key === "Escape" && activeIndex === index) {
      event.stopPropagation();
      dispatchTooltip({ kind: "dismiss" });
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
        "peer overflow-x-auto scroll-p-1 rounded-[inherit] focus-visible:-outline-offset-2",
        resolved.maxHeightClass,
      ]}
    >
      <table bind:this={tableEl} class="w-full border-collapse text-left text-sm tabular-nums">
        <caption
          class={captionVisible
            ? "border-b border-border-subtle bg-surface-header/50 px-4 py-2.5 text-left text-xs " +
              "font-medium text-fg-secondary"
            : "sr-only"}
        >
          {caption}
        </caption>
        <thead class={[resolved.style.thead, !preserveHeaderCase && "uppercase tracking-wider"]}>
          <tr>
            {#each columns as column, index}
              {#if column.title !== undefined}
                {@const tooltipId = `${uid}-col-tip-${index}`}
                {@const open = activeIndex === index}
                <th
                  scope="col"
                  data-tooltip-open={open ? "true" : undefined}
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
                    data-col-tooltip={index}
                    class={[
                      "relative -my-1.5 inline-flex items-center gap-1.5 sm:pointer-fine:-my-1",
                      resolveAlignStyle(column.align).justify,
                    ]}
                    onmouseenter={() =>
                      dispatchTooltip({ kind: "mouse_enter", columnIndex: index })}
                    onmouseleave={() =>
                      dispatchTooltip({ kind: "mouse_leave", columnIndex: index })}
                  >
                    <span
                      >{#if headerCell}{@render headerCell(
                          column,
                          index,
                        )}{:else}{column.label}{/if}</span
                    >
                    <button
                      type="button"
                      aria-label={`${column.label} info`}
                      aria-describedby={tooltipId}
                      aria-expanded={open ? "true" : "false"}
                      onfocus={(event) => handleTooltipFocus(event, index)}
                      onblur={() => dispatchTooltip({ kind: "blur", columnIndex: index })}
                      onclick={() => dispatchTooltip({ kind: "toggle", columnIndex: index })}
                      onkeydown={(event) => handleTooltipKeydown(event, index)}
                      class="-mr-2.5 inline-flex h-11 w-11 shrink-0 scroll-m-1 items-center
                             justify-center rounded-full text-fg-muted transition-colors
                             hover:text-fg-primary focus-visible:text-fg-primary
                             sm:pointer-fine:mr-0 sm:pointer-fine:h-6 sm:pointer-fine:w-6"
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
                        "fixed top-0 left-0 z-50 w-56 overflow-auto text-left font-sans text-xs " +
                          "font-normal tracking-normal normal-case whitespace-normal " +
                          "wrap-anywhere transition-opacity duration-150 pt-1.5 " +
                          "data-[placement=top]:pb-1.5 data-[placement=top]:pt-0",
                        open ? "visible opacity-100" : "pointer-events-none invisible opacity-0",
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
              {:else if headerCell}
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
                  {@render headerCell(column, index)}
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
               to-transparent peer-focus-visible:inset-y-0.5 peer-focus-visible:left-0.5
               peer-focus-visible:rounded-l-sm"
      ></div>
    {/if}
    {#if !stickyLastColumn && scrollState.showEndFade}
      <div
        aria-hidden="true"
        data-table-scroll-fade="end"
        class="pointer-events-none absolute inset-y-0 right-0 z-10 w-8 bg-linear-to-l from-surface
               to-transparent peer-focus-visible:inset-y-0.5 peer-focus-visible:right-0.5
               peer-focus-visible:rounded-r-sm"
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
  .data-table-frame thead th[data-tooltip-open="true"] {
    position: relative;
    z-index: 30;
  }

  .data-table-frame[data-sticky-header="true"] thead th[data-tooltip-open="true"],
  .data-table-frame[data-sticky-last-column="true"] thead th:last-child[data-tooltip-open="true"] {
    position: sticky;
    z-index: 30;
  }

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
