<script lang="ts">
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import SegmentedToggle from "$lib/components/ui/SegmentedToggle.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import {
    FAILURE_TREND_RUNS,
    causesPresent,
    failedRunsOf,
    failureCauseColor,
    failureCauseDescription,
    failureShare,
    failureShareTop,
    failureTrendRunsLabel,
    sumFailureTrend,
    type FailureCauseName,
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
  }: {
    trend: FailureTrendState;
    projectSlug: string;
    onFilter: (filter: FailureTrendFilter) => void;
  } = $props();

  const uid = $props.id();
  const headingId = `${uid}-heading`;
  const tableId = `${uid}-table`;

  let showTable = $state(false);
  let activeDate = $state<string | null>(null);

  const days = $derived(trend.kind === "ready" ? trend.days : []);
  const causes = $derived(causesPresent(days));
  const total = $derived(sumFailureTrend(days));
  const top = $derived(failureShareTop(days));
  const ticks = $derived([top, top / 2, 0]);
  const activeIndex = $derived(days.findIndex((day) => day.date === activeDate));
  const activeDay = $derived(days.at(activeIndex) ?? null);
  const readout = $derived(activeIndex === -1 ? total : (activeDay ?? total));
  const readoutTitle = $derived(
    activeIndex === -1 ? `Last ${days.length} days` : (activeDay?.date ?? ""),
  );
  const labelEvery = $derived(Math.max(1, Math.ceil(days.length / 7)));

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
      activeDate = days[next].date;
    } else if (event.key === "Escape") {
      event.preventDefault();
      activeDate = null;
    }
  }

  function point(event: PointerEvent): void {
    const plot = event.currentTarget as HTMLElement;
    const box = plot.getBoundingClientRect();
    if (box.width <= 0 || days.length === 0) return;
    const ratio = (event.clientX - box.left) / box.width;
    const index = Math.max(0, Math.min(days.length - 1, Math.floor(ratio * days.length)));
    activeDate = days[index].date;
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
          <Button
            type="button"
            variant="secondary"
            size="sm"
            class="min-h-9 font-mono"
            aria-expanded={showTable}
            aria-controls={showTable ? tableId : undefined}
            onclick={() => (showTable = !showTable)}
          >
            Table
          </Button>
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
        <ul class="flex flex-wrap gap-x-4 gap-y-1 text-[11px] text-fg-secondary">
          {#each causes as cause (cause)}
            <li class="inline-flex items-center gap-1.5" title={failureCauseDescription(cause)}>
              <span
                class="size-2.5 shrink-0 rounded-sm"
                style:background-color={failureCauseColor(cause)}
                aria-hidden="true"
              ></span>
              {failureCauseLabel(cause)}
            </li>
          {/each}
        </ul>
      {/if}

      {#if showTable}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard users scroll the table.) -->
        <div
          id={tableId}
          role="region"
          aria-labelledby={headingId}
          tabindex="0"
          class="max-h-64 overflow-auto rounded-lg border border-border-subtle bg-canvas/60"
        >
          <table class="w-full border-collapse text-left font-mono text-[11px] tabular-nums">
            <caption class="sr-only">Failed runs by cause for each day</caption>
            <thead
              class="sticky top-0 border-b border-border-subtle bg-surface-elevated
                   text-fg-secondary"
            >
              <tr>
                <th scope="col" class="px-3 py-2 font-medium">Date</th>
                <th scope="col" class="px-3 py-2 font-medium">Finished</th>
                <th scope="col" class="px-3 py-2 font-medium">Failed</th>
                <th scope="col" class="px-3 py-2 font-medium">Share</th>
                {#each causes as cause (cause)}
                  <th scope="col" class="px-3 py-2 font-medium">{failureCauseLabel(cause)}</th>
                {/each}
              </tr>
            </thead>
            <tbody class="divide-y divide-border-subtle text-fg-primary">
              {#each days.toReversed() as day (day.date)}
                {@const failed = failedRunsOf(day)}
                <tr class="hover:bg-surface-elevated/60">
                  <th scope="row" class="whitespace-nowrap px-3 py-2 font-normal text-fg-secondary">
                    {day.date}
                  </th>
                  <td class="px-3 py-2">{day.finishedRuns}</td>
                  <td class="px-3 py-2">{failed}</td>
                  <td class="px-3 py-2">{formatPercent(failureShare(failed, day.finishedRuns))}</td>
                  {#each causes as cause (cause)}
                    <td class="px-3 py-2">{day.failedRuns[cause] ?? 0}</td>
                  {/each}
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {:else}
        <p
          class="rounded-md border border-border-subtle bg-canvas/80 px-3 py-1.5 font-mono
               text-[11px] tabular-nums text-fg-secondary"
          data-chart-readout
        >
          <span class={activeIndex === -1 ? "" : "font-medium text-fg-primary"}>{readoutTitle}</span
          >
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
              class="absolute inset-0 cursor-crosshair touch-pan-y"
              onkeydown={move}
              onpointerdown={point}
              onpointermove={point}
              onpointerleave={() => (activeDate = null)}
              onblur={() => (activeDate = null)}
            ></div>
          </div>
        </div>

        <div
          class="ml-14 flex select-none font-mono text-[11px] tabular-nums text-fg-muted"
          aria-hidden="true"
        >
          {#each days as day, index (day.date)}
            <span class="relative h-4 min-w-0 flex-1">
              {#if (days.length - 1 - index) % labelEvery === 0}
                <span class="absolute left-1/2 -translate-x-1/2 whitespace-nowrap">
                  {day.date.slice(5)}
                </span>
              {/if}
            </span>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
</SurfaceCard>
