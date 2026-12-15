<script lang="ts">
  import {
    annotationStroke,
    buildLinePath,
    formatPercent,
    formatSeconds,
    insightStateLabel,
    insightStateTone,
    layoutAnnotations,
    maxSeriesValue,
    seriesDashArray,
    type AnnotationLayoutItem,
    type ChartAnnotation,
    type SeriesDashPattern,
    type SeriesMarkerShape,
  } from "$lib/performance";

  export type ChartSeries = {
    key?: string;
    label: string;
    color: string;
    values: (number | null)[];
    dashed?: boolean;
    dashPattern?: SeriesDashPattern;
    markerShape?: SeriesMarkerShape;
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

  const uid = $props.id();
  const headingId = `${uid}-heading`;
  const tableId = `${uid}-table`;
  const popoverId = `${uid}-popover`;

  const PLOT_W = 560;
  const PLOT_H = 160;
  const PAD_Y = 10;
  const INNER_H = PLOT_H - PAD_Y * 2;

  let activeIndex = $state<number | null>(null);
  let isDragging = $state(false);
  let showTable = $state(false);
  let openAnnotationKey = $state<string | null>(null);

  const yMax = $derived.by(() => {
    if (maxOverride !== null) return maxOverride;
    const raw = maxSeriesValue(
      series.map((s) => s.values),
      unit === "percent" ? 0.25 : 10,
    );
    return unit === "percent" ? Math.min(1, raw) : raw;
  });

  const yTicks = $derived([yMax, yMax / 2, 0]);

  function formatTick(val: number | null): string {
    if (val === null || !Number.isFinite(val)) return "—";
    return unit === "percent" ? formatPercent(val) : formatSeconds(val);
  }

  function tickY(val: number): number {
    if (yMax <= 0) return PAD_Y + INNER_H;
    const clamped = Math.max(0, Math.min(val, yMax));
    return PAD_Y + INNER_H - (clamped / yMax) * INNER_H;
  }

  function tickYPct(val: number): number {
    return (tickY(val) / PLOT_H) * 100;
  }

  function indexXPct(index: number): number {
    if (dates.length <= 1) return 50;
    return (index / (dates.length - 1)) * 100;
  }

  function indexXCoord(index: number): number {
    return (indexXPct(index) / 100) * PLOT_W;
  }

  const hasData = $derived(
    series.some((item) => item.values.some((v) => v !== null && Number.isFinite(v))),
  );

  const annotationLayout = $derived(layoutAnnotations(annotations));

  const openAnnotation = $derived.by((): AnnotationLayoutItem | null => {
    if (openAnnotationKey === null) return null;
    return annotationLayout.items.find((item) => item.key === openAnnotationKey) ?? null;
  });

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

  const effectiveIndex = $derived.by(() => {
    if (dates.length === 0) return 0;
    if (activeIndex !== null) {
      return Math.max(0, Math.min(activeIndex, dates.length - 1));
    }
    return dates.length - 1;
  });

  const readoutDate = $derived(dates[effectiveIndex] ?? "");
  const readoutAnnotations = $derived(annotationsByDate.get(readoutDate) ?? []);

  function buildDateSummary(idx: number): string {
    const date = dates[idx];
    if (!date) return "";
    const values = series
      .map((item) => `${item.label} ${formatTick(item.values[idx] ?? null)}`)
      .join(", ");
    const anns = annotationsByDate.get(date) ?? [];
    const annText =
      anns.length > 0
        ? `. Tracked changes: ${anns
            .map((a) => `${a.label} ${insightStateLabel(a.state)} (${a.title ?? a.tooltip})`)
            .join("; ")}`
        : "";
    return `${date}: ${values}${annText}`;
  }

  const sliderValueText = $derived(buildDateSummary(effectiveIndex));

  const liveAnnouncement = $derived(
    activeIndex !== null && dates[activeIndex] ? `${title}, ${buildDateSummary(activeIndex)}` : "",
  );

  const xAxisTicks = $derived.by(() => {
    const len = dates.length;
    if (len === 0) return [];
    if (len === 1) return [{ index: 0, label: dates[0].slice(5), compactOnly: false }];
    if (len <= 6) {
      const mid = Math.floor((len - 1) / 2);
      const indices = Array.from(new Set([0, mid, len - 1]));
      return indices.map((index) => ({
        index,
        label: dates[index].slice(5),
        compactOnly: false,
      }));
    }
    const q1 = Math.round((len - 1) * 0.25);
    const mid = Math.round((len - 1) * 0.5);
    const q3 = Math.round((len - 1) * 0.75);
    return [
      { index: 0, label: dates[0].slice(5), compactOnly: false },
      { index: q1, label: dates[q1].slice(5), compactOnly: true },
      { index: mid, label: dates[mid].slice(5), compactOnly: false },
      { index: q3, label: dates[q3].slice(5), compactOnly: true },
      { index: len - 1, label: dates[len - 1].slice(5), compactOnly: false },
    ];
  });

  const tableRows = $derived.by(() => {
    const rows: {
      date: string;
      values: string[];
      annotations: ChartAnnotation[];
    }[] = [];
    for (let i = dates.length - 1; i >= 0; i -= 1) {
      const date = dates[i];
      rows.push({
        date,
        values: series.map((item) => formatTick(item.values[i] ?? null)),
        annotations: annotationsByDate.get(date) ?? [],
      });
    }
    return rows;
  });

  function markerShapeOf(item: ChartSeries): SeriesMarkerShape {
    return item.markerShape ?? "circle";
  }

  function shouldShowStaticMarker(index: number): boolean {
    if (dates.length <= 14) return true;
    if (index === 0 || index === dates.length - 1) return true;
    const step = Math.max(1, Math.ceil(dates.length / 8));
    return index % step === 0;
  }

  function shouldRenderPoint(val: number | null, index: number): val is number {
    return (
      val !== null &&
      Number.isFinite(val) &&
      (index === activeIndex || shouldShowStaticMarker(index))
    );
  }

  function pillPositionStyle(item: AnnotationLayoutItem): string {
    const top = item.row * 28;
    if (item.align === "left") {
      return `left:${item.xPct}%;top:${top}px`;
    }
    if (item.align === "right") {
      return `right:${(100 - item.xPct).toFixed(2)}%;top:${top}px`;
    }
    return `left:${item.xPct}%;top:${top}px;transform:translateX(-50%)`;
  }

  function indexFromPointer(event: PointerEvent): number {
    if (dates.length <= 1) return 0;
    const el = event.currentTarget as HTMLElement;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0) return 0;
    const ratio = Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width));
    return Math.round(ratio * (dates.length - 1));
  }

  function handlePointerDown(event: PointerEvent): void {
    if (dates.length === 0) return;
    isDragging = true;
    activeIndex = indexFromPointer(event);
    const el = event.currentTarget as HTMLElement;
    if (typeof el.setPointerCapture === "function") {
      try {
        el.setPointerCapture(event.pointerId);
      } catch {
        // Ignore capture failures on synthetic events.
      }
    }
  }

  function handlePointerMove(event: PointerEvent): void {
    if (dates.length === 0) return;
    if (isDragging || event.pointerType === "mouse") {
      activeIndex = indexFromPointer(event);
    }
  }

  function handlePointerUp(): void {
    isDragging = false;
  }

  function handlePointerLeave(event: PointerEvent): void {
    if (event.pointerType === "mouse" && !isDragging && openAnnotationKey === null) {
      activeIndex = null;
    }
  }

  function handleScrubFocus(): void {
    if (dates.length > 0 && activeIndex === null) {
      activeIndex = dates.length - 1;
    }
  }

  function handleScrubKeydown(event: KeyboardEvent): void {
    if (dates.length === 0) return;
    const current = activeIndex ?? dates.length - 1;
    switch (event.key) {
      case "ArrowLeft":
        event.preventDefault();
        activeIndex = Math.max(0, current - 1);
        break;
      case "ArrowRight":
        event.preventDefault();
        activeIndex = Math.min(dates.length - 1, current + 1);
        break;
      case "Home":
        event.preventDefault();
        activeIndex = 0;
        break;
      case "End":
        event.preventDefault();
        activeIndex = dates.length - 1;
        break;
      case "Escape":
        event.preventDefault();
        if (openAnnotationKey !== null) {
          openAnnotationKey = null;
        } else {
          activeIndex = null;
        }
        break;
    }
  }

  function handleCardKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape" && openAnnotationKey !== null) {
      event.preventDefault();
      openAnnotationKey = null;
    }
  }

  function toggleAnnotation(item: AnnotationLayoutItem): void {
    if (openAnnotationKey === item.key) {
      openAnnotationKey = null;
      return;
    }
    openAnnotationKey = item.key;
    const annDate = item.annotations[0]?.date;
    if (annDate) {
      const idx = dates.indexOf(annDate);
      if (idx !== -1) {
        activeIndex = idx;
      }
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section
  class="surface-card rounded-card border border-border-default p-4 flex flex-col gap-3"
  aria-labelledby={headingId}
  onkeydown={handleCardKeydown}
>
  <div class="flex flex-wrap items-start justify-between gap-2">
    <div>
      <h3 id={headingId} class="text-sm font-semibold text-fg-primary">{title}</h3>
      <p class="text-xs text-fg-secondary">{subtitle}</p>
    </div>

    <div class="flex flex-wrap items-center gap-3 font-mono text-[11px] text-fg-secondary">
      {#each series as item (item.key ?? item.label)}
        {@const dash = seriesDashArray(item.dashPattern, item.dashed)}
        {@const shape = markerShapeOf(item)}
        <span class="inline-flex items-center gap-1.5">
          <svg
            aria-hidden="true"
            focusable="false"
            width="22"
            height="12"
            viewBox="0 0 22 12"
            class="shrink-0"
          >
            <line
              x1="1"
              y1="6"
              x2="21"
              y2="6"
              stroke={item.color}
              stroke-width="2"
              stroke-dasharray={dash}
            />
            {#if shape === "diamond"}
              <polygon
                points="11,2.2 14.8,6 11,9.8 7.2,6"
                fill={item.color}
                stroke="#111318"
                stroke-width="1"
              />
            {:else if shape === "square"}
              <rect
                x="8"
                y="3"
                width="6"
                height="6"
                fill={item.color}
                stroke="#111318"
                stroke-width="1"
              />
            {:else if shape === "triangle"}
              <polygon
                points="11,2 15,9.5 7,9.5"
                fill={item.color}
                stroke="#111318"
                stroke-width="1"
              />
            {:else}
              <circle cx="11" cy="6" r="3.2" fill={item.color} stroke="#111318" stroke-width="1" />
            {/if}
          </svg>
          <span>{item.label}</span>
        </span>
      {/each}

      {#if annotations.length > 0}
        <span class="inline-flex items-center gap-1.5 text-fg-muted">
          <span class="inline-block h-2.5 w-0.5 border-l border-dashed border-accent"></span>
          tracked change
        </span>
      {/if}

      {#if hasData}
        <button
          type="button"
          onclick={() => {
            showTable = !showTable;
            if (showTable) openAnnotationKey = null;
          }}
          aria-expanded={showTable}
          aria-controls={tableId}
          class={`min-h-6 min-w-12 rounded-control border px-2.5 py-1 font-mono text-[11px] ${
            showTable
              ? "border-accent bg-accent/15 text-accent"
              : "border-border-default bg-surface-elevated text-fg-secondary hover:text-fg-primary"
          }`}
        >
          Table
        </button>
      {/if}
    </div>
  </div>

  <div class="sr-only" aria-live="polite" aria-atomic="true">{liveAnnouncement}</div>

  {#if !hasData}
    <div
      class="flex h-36 items-center justify-center rounded-lg border border-dashed
             border-border-subtle text-xs text-fg-muted"
    >
      No samples in this window yet.
    </div>
  {:else if showTable}
    <div
      id={tableId}
      class="max-h-64 overflow-auto rounded-lg border border-border-subtle bg-canvas/60"
    >
      <table class="w-full border-collapse text-left font-mono text-[11px] tabular-nums">
        <caption class="sr-only">{title} daily values</caption>
        <thead
          class="sticky top-0 border-b border-border-subtle bg-surface-elevated text-fg-secondary"
        >
          <tr>
            <th scope="col" class="px-3 py-2 font-medium">Date</th>
            {#each series as item (item.key ?? item.label)}
              <th scope="col" class="px-3 py-2 font-medium">{item.label}</th>
            {/each}
            <th scope="col" class="px-3 py-2 font-medium">Tracked change</th>
          </tr>
        </thead>
        <tbody class="divide-y divide-border-subtle text-fg-primary">
          {#each tableRows as row (row.date)}
            <tr class="hover:bg-surface-elevated/60">
              <td class="whitespace-nowrap px-3 py-2 text-fg-secondary">{row.date}</td>
              {#each row.values as formatted, idx (idx)}
                <td class="whitespace-nowrap px-3 py-2">{formatted}</td>
              {/each}
              <td class="px-3 py-2">
                {#if row.annotations.length === 0}
                  <span class="text-fg-muted">—</span>
                {:else}
                  <div class="flex flex-wrap gap-1.5">
                    {#each row.annotations as ann (ann.insightId)}
                      <span style={`color:${annotationStroke(ann.state)}`}>
                        {ann.label}
                        {insightStateLabel(ann.state)}
                      </span>
                    {/each}
                  </div>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {:else}
    <div
      class="flex flex-wrap items-center gap-x-2 gap-y-1 rounded-md border border-border-subtle
             bg-canvas/80 px-3 py-1.5 font-mono text-[11px] tabular-nums"
      data-chart-readout
    >
      <span class={activeIndex !== null ? "font-medium text-accent" : "text-fg-secondary"}>
        {readoutDate}
      </span>
      {#each series as item (item.key ?? item.label)}
        <span class="text-fg-muted" aria-hidden="true">·</span>
        <span class="text-fg-secondary">
          {item.label}
          <span style={`color:${item.color}`}>
            {formatTick(item.values[effectiveIndex] ?? null)}
          </span>
        </span>
      {/each}
      {#each readoutAnnotations as ann (ann.insightId)}
        <span class="text-fg-muted" aria-hidden="true">·</span>
        <span style={`color:${annotationStroke(ann.state)}`}>
          {ann.label}
          {insightStateLabel(ann.state)}
        </span>
      {/each}
    </div>

    <div class="flex flex-col gap-1.5">
      {#if annotationLayout.items.length > 0}
        <div
          class={`relative ml-14 ${annotationLayout.rowCount > 1 ? "h-14" : "h-7"}`}
          data-annotation-rail
        >
          {#each annotationLayout.items as item (item.key)}
            {@const stroke = annotationStroke(item.state)}
            {@const isOpen = openAnnotationKey === item.key}
            <button
              type="button"
              data-annotation={item.annotations[0].insightId}
              aria-expanded={isOpen}
              aria-controls={popoverId}
              onclick={() => toggleAnnotation(item)}
              style={`${pillPositionStyle(item)};border-color:${stroke};color:${stroke}`}
              class={`absolute min-h-6 min-w-6 rounded border bg-surface-elevated px-2 py-0.5
                      font-mono text-[11px] font-medium leading-none whitespace-nowrap ${
                        isOpen ? "ring-2 ring-accent ring-offset-1 ring-offset-surface" : ""
                      }`}
            >
              {item.label}
            </button>
          {/each}
        </div>
      {/if}

      {#if openAnnotation !== null}
        <div
          id={popoverId}
          role="region"
          aria-label="Tracked insight details"
          class="rounded-lg border border-border-strong bg-surface-elevated p-3 text-xs shadow-lg"
        >
          <div class="flex items-start justify-between gap-2">
            <div class="space-y-2.5 flex-1">
              {#each openAnnotation.annotations as ann (ann.insightId)}
                <div class="space-y-1">
                  <div class="flex flex-wrap items-center gap-2 font-mono text-[11px]">
                    <span
                      class={`rounded border px-1.5 py-0.5 font-medium ${insightStateTone(
                        ann.state,
                      )}`}
                    >
                      {insightStateLabel(ann.state)}
                    </span>
                    <span class="font-semibold text-fg-primary">{ann.label}</span>
                    <span class="text-fg-muted">{ann.date}</span>
                  </div>
                  <p class="font-medium text-fg-primary">{ann.title ?? ann.tooltip}</p>
                  {#if ann.before}
                    <div
                      class="flex flex-wrap gap-x-3 gap-y-1 font-mono text-[11px] text-fg-secondary"
                    >
                      <span>Before: <strong class="text-fg-primary">{ann.before}</strong></span>
                      {#if ann.after}
                        <span>After: <strong class="text-fg-primary">{ann.after}</strong></span>
                      {/if}
                      {#if ann.delta}
                        <span>Delta: <strong class="text-fg-primary">{ann.delta}</strong></span>
                      {/if}
                    </div>
                  {/if}
                </div>
              {/each}
            </div>
            <button
              type="button"
              onclick={() => {
                openAnnotationKey = null;
              }}
              aria-label="Close insight details"
              class="min-h-6 min-w-6 shrink-0 rounded-control border border-border-default
                     bg-surface px-1.5 font-mono text-[11px] text-fg-secondary
                     hover:text-fg-primary"
            >
              ×
            </button>
          </div>
        </div>
      {/if}

      <div class="flex h-44 items-stretch gap-2">
        <div
          class="relative w-12 shrink-0 select-none font-mono text-[11px] tabular-nums
                 text-fg-muted"
          aria-hidden="true"
          data-y-axis
        >
          {#each yTicks as tick, idx (idx)}
            <span
              class="absolute right-0 -translate-y-1/2 whitespace-nowrap leading-none"
              style={`top:${tickYPct(tick).toFixed(2)}%`}
            >
              {formatTick(tick)}
            </span>
          {/each}
        </div>

        <div class="relative flex-1 rounded-lg border border-border-subtle bg-canvas/60">
          <svg
            aria-hidden="true"
            focusable="false"
            viewBox={`0 0 ${PLOT_W} ${PLOT_H}`}
            preserveAspectRatio="none"
            class="block h-full w-full"
          >
            {#each yTicks as tick, idx (idx)}
              {@const y = tickY(tick)}
              <line
                x1="0"
                x2={PLOT_W}
                y1={y}
                y2={y}
                stroke="rgba(255,255,255,0.08)"
                stroke-width="1"
                vector-effect="non-scaling-stroke"
              />
            {/each}

            {#each annotations as ann (ann.insightId)}
              {@const x = ann.xRatio * PLOT_W}
              {@const stroke = annotationStroke(ann.state)}
              <line
                data-annotation={ann.insightId}
                x1={x}
                x2={x}
                y1="0"
                y2={PLOT_H}
                {stroke}
                stroke-width="1.5"
                stroke-dasharray="3 3"
                opacity="0.65"
                vector-effect="non-scaling-stroke"
              />
            {/each}

            {#if activeIndex !== null}
              {@const scrubX = indexXCoord(activeIndex)}
              <line
                x1={scrubX}
                x2={scrubX}
                y1="0"
                y2={PLOT_H}
                stroke="#f59e0b"
                stroke-width="1.5"
                vector-effect="non-scaling-stroke"
              />
            {/if}

            {#each series as item (item.key ?? item.label)}
              {@const d = buildLinePath(item.values, PLOT_W, INNER_H, yMax, 0, PAD_Y)}
              {@const dash = seriesDashArray(item.dashPattern, item.dashed)}
              {#if d}
                <path
                  {d}
                  fill="none"
                  stroke={item.color}
                  stroke-width="2"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  stroke-dasharray={dash}
                  vector-effect="non-scaling-stroke"
                />
              {/if}
            {/each}
          </svg>

          <div class="pointer-events-none absolute inset-0" aria-hidden="true">
            {#each series as item (item.key ?? item.label)}
              {@const shape = markerShapeOf(item)}
              {#each item.values as val, i (i)}
                {#if shouldRenderPoint(val, i)}
                  {@const isActive = i === activeIndex}
                  {@const size = isActive ? 10 : 7}
                  <svg
                    width={size}
                    height={size}
                    viewBox="0 0 10 10"
                    class="absolute -translate-x-1/2 -translate-y-1/2"
                    style={`left:${indexXPct(i).toFixed(2)}%;top:${tickYPct(val).toFixed(2)}%`}
                  >
                    {#if shape === "diamond"}
                      <polygon
                        points="5,0.8 9.2,5 5,9.2 0.8,5"
                        fill={item.color}
                        stroke={isActive ? "#090a0d" : "none"}
                        stroke-width={isActive ? "1.5" : "0"}
                      />
                    {:else if shape === "square"}
                      <rect
                        x="1.5"
                        y="1.5"
                        width="7"
                        height="7"
                        fill={item.color}
                        stroke={isActive ? "#090a0d" : "none"}
                        stroke-width={isActive ? "1.5" : "0"}
                      />
                    {:else if shape === "triangle"}
                      <polygon
                        points="5,0.8 9.2,8.8 0.8,8.8"
                        fill={item.color}
                        stroke={isActive ? "#090a0d" : "none"}
                        stroke-width={isActive ? "1.5" : "0"}
                      />
                    {:else}
                      <circle
                        cx="5"
                        cy="5"
                        r="3.8"
                        fill={item.color}
                        stroke={isActive ? "#090a0d" : "none"}
                        stroke-width={isActive ? "1.5" : "0"}
                      />
                    {/if}
                  </svg>
                {/if}
              {/each}
            {/each}
          </div>

          <div
            role="slider"
            tabindex="0"
            aria-label={`${title} daily values`}
            aria-valuemin={0}
            aria-valuemax={Math.max(0, dates.length - 1)}
            aria-valuenow={effectiveIndex}
            aria-valuetext={sliderValueText}
            onfocus={handleScrubFocus}
            onkeydown={handleScrubKeydown}
            onpointerdown={handlePointerDown}
            onpointermove={handlePointerMove}
            onpointerup={handlePointerUp}
            onpointercancel={handlePointerUp}
            onpointerleave={handlePointerLeave}
            class="absolute inset-0 cursor-crosshair touch-pan-y rounded-lg"
            data-scrub-layer
          ></div>
        </div>
      </div>

      <div
        class="ml-14 flex justify-between px-0.5 font-mono text-[11px] tabular-nums
               text-fg-muted select-none"
        aria-hidden="true"
        data-x-axis
      >
        {#each xAxisTicks as tick (tick.index)}
          <span
            class={`${tick.compactOnly ? "hidden sm:inline" : "inline"} ${
              activeIndex === tick.index ? "font-medium text-accent" : ""
            }`}
          >
            {tick.label}
          </span>
        {/each}
      </div>
    </div>
  {/if}
</section>
