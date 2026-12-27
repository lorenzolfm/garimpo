<script lang="ts">
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { DataTable } from "$lib/components/ui";
  import { chartOf, formatPoint, type ChartPointView } from "$lib/loops";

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
  const shown = $derived(active === null ? null : (chart?.placed[active] ?? null));

  function follow(event: PointerEvent & { currentTarget: HTMLElement }) {
    if (chart === null) {
      return;
    }
    const box = event.currentTarget.getBoundingClientRect();
    const x = ((event.clientX - box.left) / box.width) * WIDTH;
    const distances = chart.placed.map((point) => Math.abs(point.x - x));
    active = distances.indexOf(Math.min(...distances));
  }
</script>

{#if chart}
  {@const last = chart.placed[chart.placed.length - 1]}
  {@const marked = shown ?? last}
  <figure class="space-y-2">
    <figcaption class="flex flex-wrap items-baseline gap-x-2 text-xs text-fg-secondary">
      <span class="text-sm font-semibold text-fg-primary">{formatPoint(marked.value)}</span>
      <RelativeTime iso={marked.at} />
      {#if shown === null}<span>(latest)</span>{/if}
      {#if line}
        <span class="inline-flex items-center gap-1.5">
          <span aria-hidden="true" class="w-4 border-t-2 border-dashed border-status-warning-dot"
          ></span>
          {line.label}
        </span>
      {/if}
    </figcaption>
    <div class="grid grid-cols-[auto_1fr] gap-x-2 font-mono text-[11px] text-fg-secondary">
      <div class="flex flex-col justify-between text-right leading-none" aria-hidden="true">
        <span>{formatPoint(chart.high)}</span>
        <span>{formatPoint(chart.low)}</span>
      </div>
      <div
        class="relative h-24"
        role="img"
        aria-label={`Chart of ${label}: from ${formatPoint(chart.placed[0].value)} to ` +
          `${formatPoint(last.value)}, ${points.length} points${lineText}. ` +
          "The table below has each value."}
        onpointermove={follow}
        onpointerdown={follow}
        onpointerleave={() => (active = null)}
      >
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
          class="absolute size-2 -translate-1/2 rounded-full bg-status-info-dot ring-2 ring-surface"
          style:left={`${(marked.x / WIDTH) * 100}%`}
          style:top={`${(marked.y / HEIGHT) * 100}%`}
        ></span>
      </div>
    </div>
    <details class="text-xs text-fg-secondary">
      <summary class="cursor-pointer py-1">Values</summary>
      <div class="mt-2 max-h-64 overflow-y-auto">
        <DataTable
          caption={`Values of ${label}`}
          columns={[{ label: "Time" }, { label: "Value", align: "right" }]}
          density="compact"
          variant="embedded"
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
  </figure>
{/if}
