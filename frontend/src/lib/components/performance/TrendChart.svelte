<script lang="ts">
  import {
    annotationStroke,
    buildLinePath,
    formatPercent,
    formatSeconds,
    layoutAnnotationPills,
    maxSeriesValue,
    type ChartAnnotation,
  } from "$lib/performance";

  export type ChartSeries = {
    key?: string;
    label: string;
    color: string;
    values: (number | null)[];
    dashed?: boolean;
    dashArray?: string;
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
  const PAD_LEFT = 54;
  const PAD_RIGHT = 24;
  const PAD_BOTTOM = 26;
  const PLOT_W = WIDTH - PAD_LEFT - PAD_RIGHT;
  const PLOT_H = 136;
  const PILL_HEIGHT = 14;
  const PILL_LANE_STEP = 17;
  const PILL_TOP_MARGIN = 2;

  let activeIndex = $state<number | null>(null);

  const pillLayouts = $derived(layoutAnnotationPills(annotations, PAD_LEFT, PLOT_W));
  const laneCount = $derived(pillLayouts.reduce((max, pill) => Math.max(max, pill.lane + 1), 0));
  const padTop = $derived(
    Math.max(38, laneCount > 0 ? PILL_TOP_MARGIN + laneCount * PILL_LANE_STEP + 4 : 38),
  );
  const svgHeight = $derived(padTop + PLOT_H + PAD_BOTTOM);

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

  function formatValue(val: number | null | undefined): string {
    return val !== null && val !== undefined && Number.isFinite(val) ? formatTick(val) : "—";
  }

  function dashFor(item: ChartSeries): string | undefined {
    return item.dashArray ?? (item.dashed ? "5 4" : undefined);
  }

  function tickY(val: number): number {
    if (yMax <= 0) return padTop + PLOT_H;
    return padTop + PLOT_H - (val / yMax) * PLOT_H;
  }

  function xForIndex(index: number): number {
    if (dates.length <= 1) return PAD_LEFT + PLOT_W / 2;
    return PAD_LEFT + (index / Math.max(1, dates.length - 1)) * PLOT_W;
  }

  function indexFromClientX(clientX: number, rect: DOMRect): number {
    if (dates.length <= 1 || rect.width <= 0) return 0;
    const svgX = ((clientX - rect.left) / rect.width) * WIDTH;
    const ratio = Math.max(0, Math.min(1, (svgX - PAD_LEFT) / PLOT_W));
    return Math.round(ratio * (dates.length - 1));
  }

  const hasData = $derived(
    series.some((item) => item.values.some((v) => v !== null && Number.isFinite(v))),
  );

  const firstDate = $derived(dates[0] ?? "");
  const midDate = $derived(dates.length > 2 ? dates[Math.floor(dates.length / 2)] : "");
  const lastDate = $derived(dates.length > 1 ? dates[dates.length - 1] : "");

  const annotationsByDate = $derived.by(() => {
    const map = new Map<string, ChartAnnotation[]>();
    for (const ann of annotations) {
      const list = map.get(ann.date);
      if (list) {
        list.push(ann);
      } else {
        map.set(ann.date, [ann]);
      }
    }
    return map;
  });

  const clampedActiveIndex = $derived(
    activeIndex !== null && activeIndex >= 0 && activeIndex < dates.length ? activeIndex : null,
  );
  const activeDate = $derived(clampedActiveIndex !== null ? (dates[clampedActiveIndex] ?? "") : "");
  const activeX = $derived(clampedActiveIndex !== null ? xForIndex(clampedActiveIndex) : null);
  const activeXPercent = $derived(activeX !== null ? (activeX / WIDTH) * 100 : 0);
  const activeAnnotations = $derived(activeDate ? (annotationsByDate.get(activeDate) ?? []) : []);

  const activeSummary = $derived.by(() => {
    if (clampedActiveIndex === null) return "";
    const parts = series.map(
      (item) => `${item.label} ${formatValue(item.values[clampedActiveIndex])}`,
    );
    const annText =
      activeAnnotations.length > 0
        ? `. Annotations: ${activeAnnotations.map((a) => `${a.label} ${a.tooltip}`).join("; ")}`
        : "";
    return `${activeDate}: ${parts.join(", ")}${annText}`;
  });

  function handlePointer(event: PointerEvent): void {
    if (dates.length === 0) return;
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    activeIndex = indexFromClientX(event.clientX, rect);
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (dates.length === 0) return;
    if (event.key === "ArrowLeft") {
      event.preventDefault();
      activeIndex =
        clampedActiveIndex === null ? dates.length - 1 : Math.max(0, clampedActiveIndex - 1);
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      activeIndex =
        clampedActiveIndex === null ? 0 : Math.min(dates.length - 1, clampedActiveIndex + 1);
    } else if (event.key === "Home") {
      event.preventDefault();
      activeIndex = 0;
    } else if (event.key === "End") {
      event.preventDefault();
      activeIndex = dates.length - 1;
    } else if (event.key === "Escape") {
      event.preventDefault();
      activeIndex = null;
    }
  }
</script>

<div class="surface-card rounded-card border border-border-default p-4">
  <div class="flex flex-wrap items-baseline justify-between gap-2">
    <div>
      <h3 class="text-sm font-semibold text-fg-primary">{title}</h3>
      <p class="text-xs text-fg-secondary">{subtitle}</p>
    </div>
    <div class="flex flex-wrap items-center gap-3 font-mono text-[11px] text-fg-secondary">
      {#each series as item (item.key ?? item.label)}
        {@const dash = dashFor(item)}
        <span class="inline-flex items-center gap-1.5">
          <svg
            width="16"
            height="6"
            viewBox="0 0 16 6"
            aria-hidden="true"
            class="shrink-0 overflow-visible"
          >
            <line
              x1="0"
              y1="3"
              x2="16"
              y2="3"
              stroke={item.color}
              stroke-width="2"
              stroke-linecap="round"
              stroke-dasharray={dash}
            />
          </svg>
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
    <div
      class="relative mt-3 touch-pan-y rounded-lg focus-visible:outline-2"
      role="slider"
      tabindex="0"
      aria-label={`${title} data inspector`}
      aria-valuemin={1}
      aria-valuemax={Math.max(1, dates.length)}
      aria-valuenow={clampedActiveIndex !== null ? clampedActiveIndex + 1 : 1}
      aria-valuetext={activeSummary ||
        `${dates.length} days, use Left and Right arrow keys to inspect`}
      onpointermove={handlePointer}
      onpointerdown={handlePointer}
      onpointerleave={() => {
        activeIndex = null;
      }}
      onfocus={() => {
        if (activeIndex === null && dates.length > 0) {
          activeIndex = dates.length - 1;
        }
      }}
      onblur={() => {
        activeIndex = null;
      }}
      onkeydown={handleKeydown}
    >
      <svg
        viewBox={`0 0 ${WIDTH} ${svgHeight}`}
        class="h-48 w-full overflow-visible select-none"
        aria-hidden="true"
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

        {#each pillLayouts as pill (pill.date)}
          {@const stroke = annotationStroke(pill.state)}
          {@const pillY = PILL_TOP_MARGIN + pill.lane * PILL_LANE_STEP}
          <g data-annotation={pill.primaryInsightId}>
            <title>{pill.tooltip}</title>
            {#each pill.items.slice(1) as extra (extra.insightId)}
              <g data-annotation={extra.insightId}></g>
            {/each}
            <line
              x1={pill.lineX}
              x2={pill.lineX}
              y1={pillY + PILL_HEIGHT}
              y2={padTop + PLOT_H}
              {stroke}
              stroke-width="1.5"
              stroke-dasharray="3 3"
              opacity="0.75"
            />
            <rect
              x={pill.pillX}
              y={pillY}
              width={pill.pillWidth}
              height={PILL_HEIGHT}
              rx="3"
              fill="#111318"
              {stroke}
              stroke-width="1"
            />
            <text
              x={pill.pillX + pill.pillWidth / 2}
              y={pillY + 10}
              text-anchor="middle"
              fill={stroke}
              class="font-mono text-[9px] font-semibold"
            >
              {pill.label}
            </text>
          </g>
        {/each}

        {#each series as item (item.key ?? item.label)}
          {@const d = buildLinePath(item.values, PLOT_W, PLOT_H, yMax, PAD_LEFT, padTop)}
          {#if d}
            <path
              {d}
              fill="none"
              stroke={item.color}
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              stroke-dasharray={dashFor(item)}
            />
          {/if}
          {#each item.values as val, i (i)}
            {#if val !== null && Number.isFinite(val)}
              {@const cx = xForIndex(i)}
              {@const cy = tickY(Math.max(0, Math.min(val, yMax)))}
              <circle
                {cx}
                {cy}
                r={dates.length === 1 ? "3" : "2"}
                fill={item.color}
                opacity={clampedActiveIndex === null || clampedActiveIndex === i ? "0.95" : "0.45"}
              />
            {/if}
          {/each}
        {/each}

        {#if clampedActiveIndex !== null && activeX !== null}
          <line
            x1={activeX}
            x2={activeX}
            y1={padTop}
            y2={padTop + PLOT_H}
            stroke="#f4f5f7"
            stroke-width="1"
            opacity="0.45"
          />
          {#each series as item (item.key ?? item.label)}
            {@const val = item.values[clampedActiveIndex] ?? null}
            {#if val !== null && Number.isFinite(val)}
              {@const cy = tickY(Math.max(0, Math.min(val, yMax)))}
              <circle
                cx={activeX}
                {cy}
                r="5"
                fill="#111318"
                stroke={item.color}
                stroke-width="2.5"
              />
            {/if}
          {/each}
        {/if}

        {#if firstDate}
          <text
            x={PAD_LEFT}
            y={svgHeight - 6}
            text-anchor="start"
            fill={clampedActiveIndex === 0 ? "#f4f5f7" : "#8b909d"}
            class="font-mono text-[10px]"
          >
            {firstDate.slice(5)}
          </text>
        {/if}
        {#if midDate}
          <text
            x={PAD_LEFT + PLOT_W / 2}
            y={svgHeight - 6}
            text-anchor="middle"
            fill={clampedActiveIndex === Math.floor(dates.length / 2) ? "#f4f5f7" : "#8b909d"}
            class="font-mono text-[10px]"
          >
            {midDate.slice(5)}
          </text>
        {/if}
        {#if lastDate}
          <text
            x={PAD_LEFT + PLOT_W}
            y={svgHeight - 6}
            text-anchor="end"
            fill={clampedActiveIndex === dates.length - 1 ? "#f4f5f7" : "#8b909d"}
            class="font-mono text-[10px]"
          >
            {lastDate.slice(5)}
          </text>
        {/if}
      </svg>

      {#if clampedActiveIndex !== null && activeX !== null}
        <div
          class="pointer-events-none absolute top-6 z-20 w-52 max-w-[calc(100%-16px)] rounded-lg
                 border border-border-strong bg-surface-elevated/95 px-3 py-2.5 shadow-xl
                 backdrop-blur-sm"
          style={activeXPercent > 55
            ? `right: calc(${(100 - activeXPercent).toFixed(2)}% + 10px);`
            : `left: calc(${activeXPercent.toFixed(2)}% + 10px);`}
        >
          <div class="mb-1.5 font-mono text-[11px] tabular-nums text-fg-secondary">
            {activeDate}
          </div>
          <div class="space-y-1">
            {#each series as item (item.key ?? item.label)}
              <div
                class="flex items-center justify-between gap-2 font-mono text-[11px] tabular-nums"
              >
                <span class="flex min-w-0 items-center gap-1.5 text-fg-secondary">
                  <span
                    class="inline-block h-2 w-2 shrink-0 rounded-full"
                    style={`background:${item.color}`}
                  ></span>
                  <span class="truncate">{item.label}</span>
                </span>
                <span class="shrink-0 font-medium text-fg-primary">
                  {formatValue(item.values[clampedActiveIndex])}
                </span>
              </div>
            {/each}
          </div>
          {#if activeAnnotations.length > 0}
            <div class="mt-2 space-y-1 border-t border-border-subtle pt-1.5 font-mono text-[11px]">
              {#each activeAnnotations as ann (ann.insightId)}
                <div class="leading-snug" style={`color:${annotationStroke(ann.state)}`}>
                  {ann.label}
                  {ann.tooltip}
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
    </div>

    <div class="sr-only" aria-live="polite" aria-atomic="true">
      {activeSummary}
    </div>

    <table class="sr-only">
      <caption>{title} — {subtitle}</caption>
      <thead>
        <tr>
          <th scope="col">Date</th>
          {#each series as item (item.key ?? item.label)}
            <th scope="col">{item.label}</th>
          {/each}
          {#if annotations.length > 0}
            <th scope="col">Annotations</th>
          {/if}
        </tr>
      </thead>
      <tbody>
        {#each dates as date, idx (date)}
          {@const dayAnnotations = annotationsByDate.get(date) ?? []}
          <tr>
            <th scope="row">{date}</th>
            {#each series as item (item.key ?? item.label)}
              <td>{formatValue(item.values[idx])}</td>
            {/each}
            {#if annotations.length > 0}
              <td>
                {dayAnnotations.length > 0
                  ? dayAnnotations.map((a) => `${a.label} ${a.tooltip}`).join("; ")
                  : "—"}
              </td>
            {/if}
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
</div>
