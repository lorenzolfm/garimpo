<script lang="ts">
  import {
    annotationStroke,
    buildLinePath,
    formatPercent,
    formatSeconds,
    maxSeriesValue,
    type ChartAnnotation,
  } from "$lib/performance";

  export type ChartSeries = {
    key?: string;
    label: string;
    color: string;
    values: (number | null)[];
    dashed?: boolean;
  };

  let {
    title,
    subtitle,
    dates,
    series,
    unit,
    annotations = [],
    maxOverride = null,
  }: {
    title: string;
    subtitle: string;
    dates: string[];
    series: ChartSeries[];
    unit: "seconds" | "percent";
    annotations?: ChartAnnotation[];
    maxOverride?: number | null;
  } = $props();

  const WIDTH = 560;
  const HEIGHT = 180;
  const PAD_LEFT = 54;
  const PAD_RIGHT = 14;
  const PAD_TOP = 18;
  const PAD_BOTTOM = 26;
  const PLOT_W = WIDTH - PAD_LEFT - PAD_RIGHT;
  const PLOT_H = HEIGHT - PAD_TOP - PAD_BOTTOM;

  const yMax = $derived.by(() => {
    if (maxOverride !== null) return maxOverride;
    const raw = maxSeriesValue(
      series.map((s) => s.values),
      unit === "percent" ? 0.25 : 10,
    );
    return unit === "percent" ? Math.min(1, raw) : raw;
  });

  const yTicks = $derived([0, yMax / 2, yMax]);

  function formatTick(val: number): string {
    return unit === "percent" ? formatPercent(val) : formatSeconds(val);
  }

  function tickY(val: number): number {
    if (yMax <= 0) return PAD_TOP + PLOT_H;
    return PAD_TOP + PLOT_H - (val / yMax) * PLOT_H;
  }

  const hasData = $derived(
    series.some((item) => item.values.some((v) => v !== null && Number.isFinite(v))),
  );

  const firstDate = $derived(dates[0] ?? "");
  const midDate = $derived(dates.length > 2 ? dates[Math.floor(dates.length / 2)] : "");
  const lastDate = $derived(dates.length > 1 ? dates[dates.length - 1] : "");
</script>

<div class="surface-card rounded-card border border-border-default p-4">
  <div class="flex flex-wrap items-baseline justify-between gap-2">
    <div>
      <h3 class="text-sm font-semibold text-fg-primary">{title}</h3>
      <p class="text-xs text-fg-secondary">{subtitle}</p>
    </div>
    <div class="flex flex-wrap items-center gap-3 font-mono text-[11px] text-fg-secondary">
      {#each series as item (item.key ?? item.label)}
        <span class="inline-flex items-center gap-1.5">
          <span class="inline-block h-2 w-2 rounded-full" style={`background:${item.color}`}></span>
          {item.label}
        </span>
      {/each}
      {#if annotations.length > 0}
        <span class="inline-flex items-center gap-1.5 text-fg-muted">
          <span class="inline-block h-2.5 w-0.5 border-l border-dashed border-accent"></span>
          tracked change
        </span>
      {/if}
    </div>
  </div>

  {#if !hasData}
    <div
      class="mt-4 flex h-36 items-center justify-center rounded-lg border border-dashed
             border-border-subtle text-xs text-fg-muted"
    >
      No samples in this window yet.
    </div>
  {:else}
    <svg
      viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
      class="mt-3 h-44 w-full overflow-visible"
      role="img"
      aria-label={title}
    >
      {#each yTicks as tick, idx (idx)}
        {@const y = tickY(tick)}
        <line
          x1={PAD_LEFT}
          x2={PAD_LEFT + PLOT_W}
          y1={y}
          y2={y}
          stroke="rgba(255,255,255,0.08)"
          stroke-width="1"
        />
        <text
          x={PAD_LEFT - 8}
          y={y + 3}
          text-anchor="end"
          fill="#8b909d"
          class="font-mono text-[10px]"
        >
          {formatTick(tick)}
        </text>
      {/each}

      {#each annotations as ann (ann.insightId)}
        {@const x = PAD_LEFT + ann.xRatio * PLOT_W}
        {@const stroke = annotationStroke(ann.state)}
        <g data-annotation={ann.insightId}>
          <title>{ann.tooltip}</title>
          <line
            x1={x}
            x2={x}
            y1={PAD_TOP}
            y2={PAD_TOP + PLOT_H}
            {stroke}
            stroke-width="1.5"
            stroke-dasharray="3 3"
            opacity="0.85"
          />
          <rect
            x={x - 16}
            y={2}
            width="32"
            height="13"
            rx="3"
            fill="#111318"
            {stroke}
            stroke-width="1"
          />
          <text
            {x}
            y={11.5}
            text-anchor="middle"
            fill={stroke}
            class="font-mono text-[9px] font-semibold"
          >
            {ann.label}
          </text>
        </g>
      {/each}

      {#each series as item (item.key ?? item.label)}
        {@const d = buildLinePath(item.values, PLOT_W, PLOT_H, yMax, PAD_LEFT, PAD_TOP)}
        {#if d}
          <path
            {d}
            fill="none"
            stroke={item.color}
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            stroke-dasharray={item.dashed ? "5 4" : undefined}
          />
        {/if}
        {#each item.values as val, i (i)}
          {#if val !== null && Number.isFinite(val)}
            {@const denom = Math.max(1, item.values.length - 1)}
            {@const cx = PAD_LEFT + (item.values.length === 1 ? PLOT_W / 2 : (i / denom) * PLOT_W)}
            {@const cy = tickY(Math.max(0, Math.min(val, yMax)))}
            <circle {cx} {cy} r="2.2" fill={item.color}>
              <title>{dates[i] ?? ""}: {item.label} = {formatTick(val)}</title>
            </circle>
          {/if}
        {/each}
      {/each}

      {#if firstDate}
        <text
          x={PAD_LEFT}
          y={HEIGHT - 6}
          text-anchor="start"
          fill="#8b909d"
          class="font-mono text-[10px]"
        >
          {firstDate.slice(5)}
        </text>
      {/if}
      {#if midDate}
        <text
          x={PAD_LEFT + PLOT_W / 2}
          y={HEIGHT - 6}
          text-anchor="middle"
          fill="#8b909d"
          class="font-mono text-[10px]"
        >
          {midDate.slice(5)}
        </text>
      {/if}
      {#if lastDate}
        <text
          x={PAD_LEFT + PLOT_W}
          y={HEIGHT - 6}
          text-anchor="end"
          fill="#8b909d"
          class="font-mono text-[10px]"
        >
          {lastDate.slice(5)}
        </text>
      {/if}
    </svg>
  {/if}
</div>
