<script lang="ts">
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import Timestamp from "$lib/components/Timestamp.svelte";
  import DataTable from "$lib/components/ui/DataTable.svelte";
  import { formatTimestamp, utcTitle } from "$lib/format";
  import {
    chartOf,
    formatChartAxisBounds,
    formatPoint,
    nearestChartPointIndex,
    stepChartPointIndex,
    type ChartPointView,
  } from "$lib/solutions";
  import { viewerZone } from "$lib/viewer-zone.svelte";

  interface Props {
    label: string;
    points: ChartPointView[];
    line?: { label: string; value: number } | null;
  }

  let { label, points, line = null }: Props = $props();

  const WIDTH = 600;
  const HEIGHT = 96;

  const lineText = $derived(
    line === null ? "" : `, with a line at ${formatPoint(line.value)} (${line.label})`,
  );
  const chart = $derived(chartOf(points, WIDTH, HEIGHT, line?.value ?? null));
  let active = $state<number | null>(null);
  let plotElement = $state<HTMLDivElement | null>(null);

  const scrubbedIndex = $derived(
    chart !== null && active !== null && active >= 0 && active < chart.placed.length
      ? active
      : null,
  );

  const axisBounds = $derived(
    chart === null
      ? null
      : formatChartAxisBounds(
          chart.placed[0].at,
          chart.placed[chart.placed.length - 1].at,
          viewerZone.current,
        ),
  );

  function safeUtcTitle(iso: string): string | undefined {
    return Number.isFinite(Date.parse(iso)) ? utcTitle(iso) : undefined;
  }

  function updateFromPointer(event: PointerEvent & { currentTarget: HTMLElement }) {
    if (chart === null) {
      return;
    }
    const target = plotElement ?? event.currentTarget;
    const box = target.getBoundingClientRect();
    const index = nearestChartPointIndex(chart.placed, event.clientX, box.left, box.width, WIDTH);
    if (index !== null) {
      active = index;
    }
  }

  function startScrub(event: PointerEvent & { currentTarget: HTMLElement }) {
    if (!event.isPrimary || event.button !== 0) {
      return;
    }
    event.currentTarget.setPointerCapture?.(event.pointerId);
    updateFromPointer(event);
  }

  function moveScrub(event: PointerEvent & { currentTarget: HTMLElement }) {
    if (!event.isPrimary) {
      return;
    }
    const isCaptured =
      event.currentTarget.hasPointerCapture?.(event.pointerId) ?? event.buttons !== 0;
    if (event.pointerType === "mouse" || isCaptured) {
      updateFromPointer(event);
    }
  }

  function leaveScrub(event: PointerEvent & { currentTarget: HTMLElement }) {
    const isCaptured = event.currentTarget.hasPointerCapture?.(event.pointerId) ?? false;
    if (event.pointerType !== "mouse" || isCaptured) {
      return;
    }
    if (typeof document !== "undefined" && document.activeElement === event.currentTarget) {
      return;
    }
    active = null;
  }

  function cancelScrub(event: PointerEvent & { currentTarget: HTMLElement }) {
    if (typeof document !== "undefined" && document.activeElement === event.currentTarget) {
      return;
    }
    active = null;
  }

  function step(event: KeyboardEvent) {
    if (chart === null || event.altKey || event.ctrlKey || event.metaKey) {
      return;
    }
    if (event.key === "Escape") {
      if (scrubbedIndex !== null) {
        event.preventDefault();
        active = null;
      }
      return;
    }
    const current = scrubbedIndex ?? chart.placed.length - 1;
    const next = stepChartPointIndex(event.key, current, chart.placed.length);
    if (next === null) {
      return;
    }
    event.preventDefault();
    active = next;
  }
</script>

{#snippet axisBound(iso: string, labelText: string)}
  {@const title = safeUtcTitle(iso)}
  {#if title !== undefined}
    <time datetime={iso} {title}>{labelText}</time>
  {:else}
    <span>{labelText}</span>
  {/if}
{/snippet}

{#snippet valuesTable()}
  <details class="text-xs text-fg-secondary">
    <summary class="flex min-h-11 cursor-pointer items-center py-1.5 leading-4 sm:min-h-7">
      Values ({points.length})
    </summary>
    <div class="mt-2">
      <DataTable
        caption={`Values of ${label}`}
        columns={[{ label: "Time" }, { label: "Value", align: "right" }]}
        density="compact"
        variant="embedded"
        maxHeight="sm"
        stickyHeader={true}
      >
        {#each points as point}
          <tr>
            <td class="px-4 py-1.5"><Timestamp iso={point.at} /></td>
            <td class="px-4 py-1.5 text-right font-mono tabular-nums">
              {formatPoint(point.value)}
            </td>
          </tr>
        {/each}
      </DataTable>
    </div>
  </details>
{/snippet}

{#if chart}
  {@const pointCount = chart.placed.length}
  {@const first = chart.placed[0]}
  {@const last = chart.placed[pointCount - 1]}
  {@const markedIndex = scrubbedIndex ?? pointCount - 1}
  {@const marked = chart.placed[markedIndex]}
  {@const shown = scrubbedIndex === null ? null : marked}
  {@const pointNumber = markedIndex + 1}
  {@const markedTime = formatTimestamp(marked.at, viewerZone.current)}
  <figure class="space-y-2">
    <figcaption
      class="flex flex-wrap items-baseline justify-between gap-2 text-xs text-fg-secondary"
    >
      <div class="flex flex-wrap items-baseline gap-x-2">
        <span class="text-sm font-semibold tabular-nums text-fg-primary">
          {formatPoint(marked.value)}
        </span>
        <RelativeTime iso={marked.at} />
        {#if shown === null}
          <span>(latest)</span>
        {:else}
          <span class="font-mono text-[11px] tabular-nums">
            Point {pointNumber} of {pointCount}
          </span>
        {/if}
      </div>
      {#if line}
        <span class="inline-flex items-center gap-1.5">
          <span aria-hidden="true" class="w-4 border-t-2 border-dashed border-status-warning-dot"
          ></span>
          {line.label}
        </span>
      {/if}
    </figcaption>
    <div class="grid grid-cols-[auto_1fr] gap-x-2 font-mono text-[11px] text-fg-secondary">
      <div
        class="flex flex-col justify-between py-2 text-right leading-none tabular-nums"
        aria-hidden="true"
      >
        <span>{formatPoint(chart.high)}</span>
        <span>{formatPoint(chart.low)}</span>
      </div>
      <div
        class="relative h-28 cursor-crosshair touch-none rounded-control border border-border-subtle
          bg-surface px-2 py-2"
        role="slider"
        tabindex="0"
        aria-label={`Chart of ${label}: from ${formatPoint(first.value)} to ` +
          `${formatPoint(last.value)}, ${pointCount} points${lineText}. ` +
          "The table below has each value."}
        aria-valuemin={1}
        aria-valuemax={pointCount}
        aria-valuenow={pointNumber}
        aria-valuetext={`${formatPoint(marked.value)} at ${markedTime}, ` +
          `point ${pointNumber} of ${pointCount}`}
        onpointermove={moveScrub}
        onpointerdown={startScrub}
        onpointerleave={leaveScrub}
        onpointercancel={cancelScrub}
        onkeydown={step}
        onblur={() => (active = null)}
      >
        <div bind:this={plotElement} class="relative h-full w-full">
          <svg
            aria-hidden="true"
            viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
            preserveAspectRatio="none"
            class="h-full w-full overflow-visible"
            fill="none"
          >
            {#each [0, chart.zeroY] as y}
              <line
                x1="0"
                x2={WIDTH}
                y1={y}
                y2={y}
                class="stroke-border-subtle"
                vector-effect="non-scaling-stroke"
              />
            {/each}
            {#if chart.lineY !== null}
              <line
                x1="0"
                x2={WIDTH}
                y1={chart.lineY}
                y2={chart.lineY}
                class="stroke-status-warning-dot"
                stroke-width="2"
                stroke-dasharray="6 4"
                vector-effect="non-scaling-stroke"
              />
            {/if}
            {#if shown}
              <line
                x1={shown.x}
                x2={shown.x}
                y1="0"
                y2={HEIGHT}
                class="stroke-border-strong"
                vector-effect="non-scaling-stroke"
              />
            {/if}
            <path
              d={chart.path}
              class="stroke-status-info-dot"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              vector-effect="non-scaling-stroke"
            />
          </svg>
          <span
            aria-hidden="true"
            class="pointer-events-none absolute size-2 -translate-1/2 rounded-full
              bg-status-info-dot ring-2 ring-surface"
            style:left={`${(marked.x / WIDTH) * 100}%`}
            style:top={`${(marked.y / HEIGHT) * 100}%`}
          ></span>
        </div>
      </div>
      {#if axisBounds}
        <div
          class="col-start-2 mt-1 flex items-center justify-between gap-2 tabular-nums"
          aria-hidden="true"
        >
          {@render axisBound(first.at, axisBounds[0])}
          {@render axisBound(last.at, axisBounds[1])}
        </div>
      {/if}
    </div>
    {@render valuesTable()}
  </figure>
{:else if points.length === 1}
  {@const single = points[0]}
  <figure class="space-y-2">
    <figcaption
      class="flex flex-wrap items-baseline justify-between gap-2 rounded-control border
        border-border-subtle bg-surface px-3 py-2 text-xs text-fg-secondary"
    >
      <div class="flex flex-wrap items-baseline gap-x-2">
        <span class="text-sm font-semibold tabular-nums text-fg-primary">
          {formatPoint(single.value)}
        </span>
        <RelativeTime iso={single.at} />
        <span class="font-mono text-[11px] tabular-nums">
          <Timestamp iso={single.at} />
        </span>
      </div>
      {#if line}
        <span class="inline-flex items-center gap-1.5">
          <span aria-hidden="true" class="w-4 border-t-2 border-dashed border-status-warning-dot"
          ></span>
          {line.label} ({formatPoint(line.value)})
        </span>
      {/if}
    </figcaption>
    {@render valuesTable()}
  </figure>
{/if}
