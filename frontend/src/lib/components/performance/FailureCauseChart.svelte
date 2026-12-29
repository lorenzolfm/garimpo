<script lang="ts">
  import { untrack } from "svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import SegmentedToggle from "$lib/components/ui/SegmentedToggle.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import {
    CLOSED_LEGEND_TOOLTIP_STATE,
    FAILURE_TREND_RUNS,
    causesPresent,
    failedRunsOf,
    failureCauseColor,
    failureCauseDescription,
    failureShare,
    failureShareTop,
    failureTrendRunsLabel,
    failureXAxisTicks,
    sumFailureTrend,
    transitionLegendTooltip,
    type FailureCauseName,
    type FailureChartViewMode,
    type FailureLegendTooltipEvent,
    type FailureLegendTooltipState,
    type FailureTrendDayView,
    type FailureTrendFilter,
    type FailureTrendState,
  } from "$lib/failures";
  import { failureCauseLabel } from "$lib/labels";
  import { formatPercent } from "$lib/performance";

  let {
    trend,
    projectSlug,
    onFilter,
    initialView = "chart",
  }: {
    trend: FailureTrendState;
    projectSlug: string;
    onFilter: (filter: FailureTrendFilter) => void;
    initialView?: FailureChartViewMode;
  } = $props();

  const uid = $props.id();
  const headingId = `${uid}-heading`;

  let viewOverride = $state<FailureChartViewMode | null>(null);
  const viewMode = $derived(viewOverride ?? initialView);
  let hoveredDate = $state<string | null>(null);
  let pinnedDate = $state<string | null>(null);
  let legendTooltip = $state.raw<FailureLegendTooltipState>(CLOSED_LEGEND_TOOLTIP_STATE);
  let legendListEl = $state<HTMLUListElement | undefined>(undefined);

  const days = $derived(trend.kind === "ready" ? trend.days : []);
  const causes = $derived(causesPresent(days));
  const total = $derived(sumFailureTrend(days));
  const top = $derived(failureShareTop(days));
  const ticks = $derived([top, top / 2, 0]);
  const activeDate = $derived(hoveredDate ?? pinnedDate);
  const activeIndex = $derived(days.findIndex((day) => day.date === activeDate));
  const activeDay = $derived(days.at(activeIndex) ?? null);
  const isPinned = $derived(pinnedDate !== null && activeDate === pinnedDate);
  const readout = $derived(activeIndex === -1 ? total : (activeDay ?? total));
  const readoutTitle = $derived(
    activeIndex === -1 ? `Last ${days.length} days` : (activeDay?.date ?? ""),
  );
  const xAxisTicks = $derived(failureXAxisTicks(days));

  const tableColumns = $derived<DataTableColumns>([
    { label: "Date", align: "left" },
    { label: "Finished", align: "right" },
    { label: "Failed", align: "right" },
    { label: "Share", align: "right" },
    ...causes.map((cause) => ({
      label: failureCauseLabel(cause),
      align: "right" as const,
      title: failureCauseDescription(cause),
    })),
  ]);

  $effect(() => {
    void trend;
    hoveredDate = null;
    pinnedDate = null;
    legendTooltip = CLOSED_LEGEND_TOOLTIP_STATE;
  });

  $effect(() => {
    if (legendTooltip.kind !== "open" || typeof window === "undefined") {
      return;
    }
    const activeCause = legendTooltip.cause;

    function handleWindowKeydown(event: KeyboardEvent): void {
      if (event.key === "Escape") {
        dispatchLegendTooltip({ kind: "dismiss" });
      }
    }

    function handleWindowPointerDown(event: PointerEvent): void {
      const target = event.target;
      if (!(target instanceof Element)) {
        dispatchLegendTooltip({ kind: "dismiss" });
        return;
      }
      const wrapper = legendListEl?.querySelector(`[data-legend-tooltip="${activeCause}"]`);
      if (!wrapper || !wrapper.contains(target)) {
        dispatchLegendTooltip({ kind: "dismiss" });
      }
    }

    window.addEventListener("keydown", handleWindowKeydown);
    window.addEventListener("pointerdown", handleWindowPointerDown);
    return () => {
      window.removeEventListener("keydown", handleWindowKeydown);
      window.removeEventListener("pointerdown", handleWindowPointerDown);
    };
  });

  function setViewMode(next: FailureChartViewMode): void {
    if (viewMode === next) return;
    viewOverride = next;
    hoveredDate = null;
    pinnedDate = null;
    legendTooltip = CLOSED_LEGEND_TOOLTIP_STATE;
  }

  function isLegendTooltipOpen(cause: FailureCauseName): boolean {
    return legendTooltip.kind === "open" && legendTooltip.cause === cause;
  }

  function dispatchLegendTooltip(event: FailureLegendTooltipEvent): void {
    const current = untrack(() => legendTooltip);
    const next = transitionLegendTooltip(current, event);
    if (
      next.kind !== current.kind ||
      (next.kind === "open" &&
        current.kind === "open" &&
        (next.cause !== current.cause || next.reason !== current.reason))
    ) {
      legendTooltip = next;
    }
  }

  function handleLegendFocus(event: FocusEvent, cause: FailureCauseName): void {
    const target = event.currentTarget;
    if (target instanceof HTMLElement && !target.matches(":focus-visible")) {
      return;
    }
    dispatchLegendTooltip({ kind: "focus", cause });
  }

  function handleLegendKeydown(event: KeyboardEvent, cause: FailureCauseName): void {
    if (event.key === "Escape" && isLegendTooltipOpen(cause)) {
      event.stopPropagation();
      dispatchLegendTooltip({ kind: "dismiss" });
    }
  }

  function runCount(runs: number): string {
    return runs === 1 ? "1 run" : `${runs} runs`;
  }

  function summary(day: FailureTrendDayView): string {
    if (day.finishedRuns === 0) return "no finished runs";
    const failed = failedRunsOf(day);
    const share = formatPercent(failureShare(failed, day.finishedRuns));
    const split = causes
      .filter((cause) => (day.failedRuns[cause] ?? 0) > 0)
      .map((cause) => `${failureCauseLabel(cause)} ${day.failedRuns[cause]}`)
      .join(", ");
    const text = `${failed} of ${runCount(day.finishedRuns)} failed (${share})`;
    return split === "" ? text : `${text}: ${split}`;
  }

  function heightPercent(day: FailureTrendDayView, cause: FailureCauseName): number {
    return ((failureShare(day.failedRuns[cause] ?? 0, day.finishedRuns) ?? 0) / top) * 100;
  }

  function move(event: KeyboardEvent): void {
    if (days.length === 0) return;
    const last = days.length - 1;
    const current = activeIndex === -1 ? last : activeIndex;
    const next = {
      ArrowLeft: Math.max(0, current - 1),
      ArrowDown: Math.max(0, current - 1),
      ArrowRight: Math.min(last, current + 1),
      ArrowUp: Math.min(last, current + 1),
      Home: 0,
      End: last,
    }[event.key];
    if (next !== undefined) {
      event.preventDefault();
      hoveredDate = days[next].date;
    } else if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      const targetDate = days[current].date;
      if (pinnedDate === targetDate) {
        pinnedDate = null;
        hoveredDate = null;
      } else {
        pinnedDate = targetDate;
        hoveredDate = targetDate;
      }
    } else if (event.key === "Escape") {
      event.preventDefault();
      pinnedDate = null;
      hoveredDate = null;
    }
  }

  function dateFromPointer(event: PointerEvent): string | null {
    const plot = event.currentTarget as HTMLElement;
    const box = plot.getBoundingClientRect();
    if (box.width <= 0 || days.length === 0) return null;
    const ratio = (event.clientX - box.left) / box.width;
    const index = Math.max(0, Math.min(days.length - 1, Math.floor(ratio * days.length)));
    return days[index].date;
  }

  function handlePointerDown(event: PointerEvent): void {
    if (!event.isPrimary || event.button !== 0) return;
    const date = dateFromPointer(event);
    if (date === null) return;
    if (pinnedDate === date) {
      pinnedDate = null;
      hoveredDate = event.pointerType === "mouse" ? date : null;
    } else {
      pinnedDate = date;
      hoveredDate = date;
    }
  }

  function handlePointerMove(event: PointerEvent): void {
    if (!event.isPrimary) return;
    const date = dateFromPointer(event);
    if (date !== null) {
      hoveredDate = date;
    }
  }

  function handlePointerLeave(): void {
    hoveredDate = null;
  }

  function handleBlur(): void {
    hoveredDate = null;
  }
</script>

<SurfaceCard as="section" padding="sm" ariaLabelledby={headingId} class="min-w-0 wrap-anywhere">
  <div class="flex min-w-0 flex-col gap-3">
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div>
        <h3 id={headingId} class="text-sm font-semibold text-fg-primary">Failed runs by cause</h3>
        <p class="text-xs text-fg-secondary">
          Share of each day's finished runs that failed, by root cause
        </p>
      </div>
      <div class="flex flex-wrap items-center gap-3">
        <SegmentedToggle
          label="Projects"
          hideLabel
          layout="wrap"
          options={[
            { value: "project", label: projectSlug },
            { value: "all", label: "All projects" },
          ]}
          value={trend.allProjects ? "all" : "project"}
          onchange={(value) => onFilter({ allProjects: value === "all", runs: trend.runs })}
        />
        <SegmentedToggle
          label="Runs"
          hideLabel
          layout="wrap"
          options={FAILURE_TREND_RUNS.map((value) => ({
            value,
            label: failureTrendRunsLabel(value),
          }))}
          value={trend.runs}
          onchange={(runs) => onFilter({ allProjects: trend.allProjects, runs })}
        />
        {#if total.finishedRuns > 0}
          <SegmentedToggle
            label="View"
            hideLabel
            layout="wrap"
            options={[
              { value: "chart", label: "Chart" },
              { value: "table", label: "Table" },
            ]}
            value={viewMode}
            onchange={setViewMode}
          />
        {/if}
      </div>
    </div>

    {#if trend.kind === "error"}
      <AlertBanner tone="error">Could not load the failure causes: {trend.problem}</AlertBanner>
    {:else if total.finishedRuns === 0}
      <div
        class="flex h-36 items-center justify-center rounded-lg border border-dashed
             border-border-subtle text-xs text-fg-muted"
      >
        No finished runs in this window.
      </div>
    {:else}
      {#if causes.length > 0}
        <ul
          bind:this={legendListEl}
          class="flex flex-wrap gap-x-3 gap-y-1 text-[11px] text-fg-secondary"
        >
          {#each causes as cause (cause)}
            {@const tooltipId = `${uid}-legend-tip-${cause}`}
            {@const open = isLegendTooltipOpen(cause)}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <li
              class="relative inline-flex items-center"
              data-legend-tooltip={cause}
              data-tooltip-open={open ? "true" : undefined}
              onmouseenter={() => dispatchLegendTooltip({ kind: "mouse_enter", cause })}
              onmouseleave={() => dispatchLegendTooltip({ kind: "mouse_leave", cause })}
            >
              <Button
                type="button"
                variant="plain"
                aria-describedby={tooltipId}
                aria-expanded={open ? "true" : "false"}
                onfocus={(event: FocusEvent) => handleLegendFocus(event, cause)}
                onblur={() => dispatchLegendTooltip({ kind: "blur", cause })}
                onclick={() => dispatchLegendTooltip({ kind: "toggle", cause })}
                onkeydown={(event: KeyboardEvent) => handleLegendKeydown(event, cause)}
                class="inline-flex items-center gap-1.5 rounded-sm px-1 py-0.5 text-left
                       text-fg-secondary hover:text-fg-primary focus-visible:text-fg-primary"
              >
                <span
                  class="size-2.5 shrink-0 rounded-sm"
                  style:background-color={failureCauseColor(cause)}
                  aria-hidden="true"
                ></span>
                <span
                  class="underline decoration-dotted decoration-border-strong underline-offset-2"
                >
                  {failureCauseLabel(cause)}
                </span>
                <svg
                  aria-hidden="true"
                  viewBox="0 0 16 16"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.5"
                  class="size-3 shrink-0 text-fg-muted"
                >
                  <circle cx="8" cy="8" r="6.25" />
                  <path d="M8 7.25v3.5" stroke-linecap="round" />
                  <circle cx="8" cy="5" r="0.6" fill="currentColor" stroke="none" />
                </svg>
              </Button>
              <span
                id={tooltipId}
                role="tooltip"
                data-visible={open ? "true" : "false"}
                class={[
                  "absolute top-full left-0 z-30 w-56 max-w-[min(14rem,calc(100vw-3rem))] pt-1.5 " +
                    "text-left font-sans text-xs font-normal tracking-normal normal-case " +
                    "whitespace-normal transition-opacity duration-150",
                  open ? "visible opacity-100" : "invisible pointer-events-none opacity-0",
                ]}
              >
                <span
                  class="block rounded-control border border-border-default bg-surface
                         px-2.5 py-1.5 text-fg-primary shadow-sm"
                >
                  {failureCauseDescription(cause)}
                </span>
              </span>
            </li>
          {/each}
        </ul>
      {/if}

      {#if viewMode === "table"}
        <DataTable
          variant="embedded"
          density="compact"
          maxHeight="sm"
          stickyHeader={true}
          caption="Failed runs by cause for each day"
          columns={tableColumns}
        >
          {#each days.toReversed() as day (day.date)}
            {@const failed = failedRunsOf(day)}
            <tr class="hover:bg-surface-elevated/60">
              <th
                scope="row"
                class="whitespace-nowrap px-4 py-2 text-left font-mono text-xs font-normal
                       text-fg-secondary"
              >
                {day.date}
              </th>
              <td class="px-4 py-2 text-right font-mono text-xs tabular-nums text-fg-primary">
                {day.finishedRuns}
              </td>
              <td class="px-4 py-2 text-right font-mono text-xs tabular-nums text-fg-primary">
                {failed}
              </td>
              <td class="px-4 py-2 text-right font-mono text-xs tabular-nums text-fg-primary">
                {formatPercent(failureShare(failed, day.finishedRuns))}
              </td>
              {#each causes as cause (cause)}
                <td class="px-4 py-2 text-right font-mono text-xs tabular-nums text-fg-primary">
                  {day.failedRuns[cause] ?? 0}
                </td>
              {/each}
            </tr>
          {/each}
        </DataTable>
      {:else}
        <p
          class="rounded-md border border-border-subtle bg-canvas/80 px-3 py-1.5 font-mono
               text-[11px] tabular-nums text-fg-secondary"
          data-chart-readout
          data-pinned={isPinned ? "true" : undefined}
        >
          <span class={activeIndex === -1 ? "" : "font-medium text-fg-primary"}>{readoutTitle}</span
          >
          {#if isPinned}
            <span class="ml-1 text-fg-muted">(pinned)</span>
          {/if}
          <span class="text-fg-muted" aria-hidden="true">·</span>
          {summary(readout)}
        </p>

        <div class="flex h-44 items-stretch gap-2">
          <div
            class="relative w-12 shrink-0 select-none font-mono text-[11px] tabular-nums
                 text-fg-muted"
            aria-hidden="true"
          >
            {#each ticks as tick (tick)}
              <span
                class="absolute right-0 -translate-y-1/2 leading-none"
                style:top={`${(1 - tick / top) * 100}%`}
              >
                {(tick * 100).toFixed(0)}%
              </span>
            {/each}
          </div>
          <div class="relative min-w-0 flex-1 border-b border-border-strong">
            {#each ticks.slice(0, 2) as tick (tick)}
              <div
                class="absolute inset-x-0 border-t border-border-subtle"
                style:top={`${(1 - tick / top) * 100}%`}
                aria-hidden="true"
              ></div>
            {/each}
            <div class="absolute inset-0 flex items-stretch" aria-hidden="true">
              {#each days as day (day.date)}
                <div
                  class={[
                    "flex min-w-0 flex-1 flex-col-reverse items-center gap-0.5",
                    day.date === activeDate && "bg-surface-subtle",
                  ]}
                  data-failure-day={day.date}
                  data-pinned={day.date === pinnedDate ? "true" : undefined}
                >
                  {#each causes as cause (cause)}
                    {@const height = heightPercent(day, cause)}
                    {#if height > 0}
                      <div
                        class="w-3/5 max-w-6 last:rounded-t-sm"
                        style:height={`${height}%`}
                        style:min-height="2px"
                        style:background-color={failureCauseColor(cause)}
                        data-failure-cause={cause}
                      ></div>
                    {/if}
                  {/each}
                </div>
              {/each}
            </div>
            <div
              role="slider"
              tabindex="0"
              aria-label="Failed runs by cause, day by day"
              aria-valuemin={0}
              aria-valuemax={days.length - 1}
              aria-valuenow={activeIndex === -1 ? days.length - 1 : activeIndex}
              aria-valuetext={`${readoutTitle}: ${summary(readout)}`}
              class="absolute inset-0 cursor-crosshair touch-pan-y rounded-sm
                     focus-visible:outline-2 focus-visible:-outline-offset-2
                     focus-visible:outline-fg-primary"
              onkeydown={move}
              onpointerdown={handlePointerDown}
              onpointermove={handlePointerMove}
              onpointerleave={handlePointerLeave}
              onblur={handleBlur}
            ></div>
          </div>
        </div>

        <div
          class="@container relative ml-14 h-4 select-none whitespace-nowrap font-mono text-[11px]
               tabular-nums text-fg-muted"
          aria-hidden="true"
          data-x-axis
        >
          {#each xAxisTicks as tick (tick.index)}
            <span
              style:left={`${tick.leftPercent}%`}
              class={[
                "absolute",
                tick.compactOnly ? "hidden @min-[20rem]:inline" : "inline",
                tick.align === "right"
                  ? "-translate-x-full"
                  : tick.align === "center"
                    ? "-translate-x-1/2"
                    : "",
                activeIndex === tick.index && "font-medium text-fg-primary",
              ]}
            >
              {tick.label}
            </span>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
</SurfaceCard>
