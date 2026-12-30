<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import StatusBadge, { type StatusTone } from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import {
    INSIGHT_STATES,
    annotationEncoding,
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
    type InsightStateName,
    type SeriesDashPattern,
    type SeriesMarkerShape,
  } from "$lib/performance";

  export type ChartSeries = {
    key?: string;
    label: string;
    color: string;
    values: (number | null)[];
    markerShape?: SeriesMarkerShape;
  } & (
    { dashPattern?: SeriesDashPattern; dashed?: never } | { dashed?: boolean; dashPattern?: never }
  );

  let {
    title,
    subtitle,
    dates,
    series,
    unit,
    annotations = [],
    maxOverride = null,
    onTrack,
  }: {
    title: string;
    subtitle: string;
    dates: string[];
    series: ChartSeries[];
    unit: "seconds" | "percent";
    annotations?: ChartAnnotation[];
    maxOverride?: number | null;
    onTrack?: () => void;
  } = $props();

  const uid = $props.id();
  const headingId = `${uid}-heading`;
  const tableId = `${uid}-table`;
  const popoverId = `${uid}-popover`;

  const PLOT_W = 560;
  const PLOT_H = 160;
  const PAD_Y = 10;
  const INNER_H = PLOT_H - PAD_Y * 2;

  let activeDate = $state<string | null>(null);
  const activeIndex = $derived.by(() => {
    const index = activeDate === null ? -1 : dates.indexOf(activeDate);
    return index === -1 ? null : index;
  });
  let view = $state.raw<{ kind: "chart"; detailId: string | null } | { kind: "table" }>({
    kind: "chart",
    detailId: null,
  });
  let railWidth = $state(0);

  const yMax = $derived.by(() => {
    if (maxOverride !== null) return maxOverride;
    const raw = maxSeriesValue(
      series.map((s) => s.values),
      unit === "percent" ? 0.25 : 10,
    );
    return unit === "percent" ? Math.min(1, raw) : raw;
  });

  const yTicks = $derived([yMax, yMax / 2, 0]);

  function formatValue(val: number | null): string {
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

  const annotationLayout = $derived(layoutAnnotations(annotations, railWidth));

  const openAnnotation = $derived.by((): AnnotationLayoutItem | null => {
    const detailId = view.kind === "chart" ? view.detailId : null;
    if (detailId === null) return null;
    return (
      annotationLayout.items.find((item) =>
        item.annotations.some((ann) => ann.insightId === detailId),
      ) ?? null
    );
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

  const annotationStates = $derived.by(() => {
    const seen = new Set<InsightStateName>();
    const list: InsightStateName[] = [];
    for (const ann of annotations) {
      if (!seen.has(ann.state)) {
        seen.add(ann.state);
        list.push(ann.state);
        if (seen.size === INSIGHT_STATES.length) {
          break;
        }
      }
    }
    return list;
  });

  const effectiveIndex = $derived(activeIndex ?? dates.length - 1);
  const readoutDate = $derived(dates[effectiveIndex] ?? "");
  const readoutAnnotations = $derived(annotationsByDate.get(readoutDate) ?? []);

  function buildDateSummary(idx: number): string {
    const date = dates[idx];
    if (!date) return "";
    const values = series
      .map((item) => `${item.label} ${formatValue(item.values[idx] ?? null)}`)
      .join(", ");
    const anns = annotationsByDate.get(date) ?? [];
    const annText =
      anns.length > 0
        ? `. Tracked changes: ${anns
            .map((a) => `${a.label} ${insightStateLabel(a.state)} (${a.title})`)
            .join("; ")}`
        : "";
    return `${date}: ${values}${annText}`;
  }

  const sliderValueText = $derived(buildDateSummary(effectiveIndex));

  const liveAnnouncement = $derived(
    view.kind === "chart" && activeIndex !== null ? `${title}, ${sliderValueText}` : "",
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

  const STATUS_TEXT_CLASSES: Readonly<Record<StatusTone, string>> = {
    ok: "text-status-ok-text",
    error: "text-status-error-text",
    warning: "text-status-warning-text",
    info: "text-status-info-text",
    neutral: "text-status-neutral-text",
  };

  const STATUS_PILL_CLASSES: Readonly<Record<StatusTone, string>> = {
    ok: "border-status-ok-border bg-status-ok-bg text-status-ok-text",
    error: "border-status-error-border bg-status-error-bg text-status-error-text",
    warning: "border-status-warning-border bg-status-warning-bg text-status-warning-text",
    info: "border-status-info-border bg-status-info-bg text-status-info-text",
    neutral: "border-status-neutral-border bg-status-neutral-bg text-status-neutral-text",
  };

  const tableColumns: DataTableColumns = $derived([
    { label: "Date" },
    ...series.map((item) => ({ label: item.label, align: "right" as const })),
    { label: "Tracked change" },
  ]);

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
        values: series.map((item) => formatValue(item.values[i] ?? null)),
        annotations: annotationsByDate.get(date) ?? [],
      });
    }
    return rows;
  });

  function staticMarkers(values: (number | null)[]): { index: number; value: number }[] {
    const markers = [];
    const step = values.length <= 14 ? 1 : Math.ceil(values.length / 8);
    for (const [index, value] of values.entries()) {
      if (value === null || !Number.isFinite(value)) continue;
      const isolated = !Number.isFinite(values[index - 1]) && !Number.isFinite(values[index + 1]);
      if (index % step === 0 || index === values.length - 1 || isolated) {
        markers.push({ index, value });
      }
    }
    return markers;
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
    if (!event.isPrimary || event.button !== 0) return;
    const el = event.currentTarget as HTMLElement;
    el.setPointerCapture(event.pointerId);
    activeDate = dates[indexFromPointer(event)];
  }

  function handlePointerMove(event: PointerEvent): void {
    const el = event.currentTarget as HTMLElement;
    if (
      event.isPrimary &&
      (event.pointerType === "mouse" || el.hasPointerCapture(event.pointerId))
    ) {
      activeDate = dates[indexFromPointer(event)];
    }
  }

  function handlePointerLeave(event: PointerEvent): void {
    const el = event.currentTarget as HTMLElement;
    if (
      event.pointerType === "mouse" &&
      !el.hasPointerCapture(event.pointerId) &&
      !openAnnotation
    ) {
      activeDate = null;
    }
  }

  function handleScrubFocus(): void {
    activeDate = dates[effectiveIndex];
  }

  function handleScrubKeydown(event: KeyboardEvent): void {
    if (dates.length === 0) return;
    const current = effectiveIndex;
    switch (event.key) {
      case "ArrowDown":
      case "ArrowLeft":
        event.preventDefault();
        activeDate = dates[Math.max(0, current - 1)];
        break;
      case "ArrowUp":
      case "ArrowRight":
        event.preventDefault();
        activeDate = dates[Math.min(dates.length - 1, current + 1)];
        break;
      case "Home":
        event.preventDefault();
        activeDate = dates[0];
        break;
      case "End":
        event.preventDefault();
        activeDate = dates[dates.length - 1];
        break;
      case "Escape":
        if (openAnnotation === null) {
          event.preventDefault();
          activeDate = null;
        }
        break;
    }
  }

  function closeDetails(): void {
    if (openAnnotation) {
      document
        .getElementById(`${uid}-annotation-${openAnnotation.annotations[0].insightId}`)
        ?.focus();
    }
    view = { kind: "chart", detailId: null };
  }

  function handleCardKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape" && openAnnotation) {
      event.preventDefault();
      closeDetails();
    }
  }

  function toggleAnnotation(item: AnnotationLayoutItem): void {
    if (openAnnotation === item) {
      closeDetails();
    } else {
      const [anchor] = item.annotations;
      view = { kind: "chart", detailId: anchor.insightId };
      activeDate = anchor.date;
    }
  }
</script>

{#snippet markerGlyph(shape: SeriesMarkerShape)}
  {#if shape === "diamond"}
    <polygon points="5,0.8 9.2,5 5,9.2 0.8,5" />
  {:else if shape === "square"}
    <rect x="1.5" y="1.5" width="7" height="7" />
  {:else if shape === "triangle"}
    <polygon points="5,0.8 9.2,8.8 0.8,8.8" />
  {:else}
    <circle cx="5" cy="5" r="3.8" />
  {/if}
{/snippet}

{#snippet plotMarker(item: ChartSeries, index: number, value: number, active: boolean)}
  <svg
    width={active ? 10 : 7}
    height={active ? 10 : 7}
    viewBox="0 0 10 10"
    fill={item.color}
    stroke={active ? "var(--color-canvas)" : "none"}
    stroke-width="1.5"
    class="absolute -translate-x-1/2 -translate-y-1/2"
    style={`left:${indexXPct(index).toFixed(2)}%;top:${tickYPct(value).toFixed(2)}%`}
  >
    {@render markerGlyph(item.markerShape ?? "circle")}
  </svg>
{/snippet}

<SurfaceCard as="section" padding="sm" ariaLabelledby={headingId} class="min-w-0 wrap-anywhere">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="flex min-w-0 flex-col gap-3" onkeydown={handleCardKeydown}>
    <div class="flex flex-wrap items-start justify-between gap-2">
      <div>
        <h3 id={headingId} class="text-sm font-semibold text-fg-primary">{title}</h3>
        <p class="text-xs text-fg-secondary">{subtitle}</p>
      </div>

      <div class="flex flex-wrap items-center gap-3 font-mono text-[11px] text-fg-secondary">
        {#each series as item (item.key ?? item.label)}
          {@const dash = seriesDashArray(item.dashPattern, item.dashed)}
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
              <g
                transform="translate(6 1)"
                fill={item.color}
                stroke="var(--color-surface)"
                stroke-width="1"
              >
                {@render markerGlyph(item.markerShape ?? "circle")}
              </g>
            </svg>
            <span>{item.label}</span>
          </span>
        {/each}

        {#each annotationStates as state (state)}
          {@const encoding = annotationEncoding(state)}
          <span class="inline-flex items-center gap-1.5 text-fg-muted">
            <svg
              aria-hidden="true"
              focusable="false"
              width="22"
              height="10"
              viewBox="0 0 22 10"
              class="shrink-0"
            >
              <line
                x1="1"
                y1="5"
                x2="21"
                y2="5"
                stroke={encoding.stroke}
                stroke-width="1.5"
                stroke-dasharray={encoding.dashArray}
              />
            </svg>
            <span>{encoding.prefix} {encoding.label}</span>
          </span>
        {/each}

        {#if dates.length > 0}
          <Button
            type="button"
            variant="plain"
            onclick={() => {
              view = view.kind === "chart" ? { kind: "table" } : { kind: "chart", detailId: null };
            }}
            aria-expanded={view.kind === "table"}
            aria-controls={view.kind === "table" ? tableId : undefined}
            class={[
              "inline-flex min-h-11 min-w-12 items-center justify-center rounded-control border",
              "px-3 py-1.5 font-mono text-xs sm:min-h-9",
              view.kind === "table"
                ? "border-fg-primary bg-surface-elevated font-semibold text-fg-primary"
                : [
                    "border-border-control bg-surface-elevated",
                    "text-fg-secondary hover:text-fg-primary",
                  ],
            ]}
          >
            Table
          </Button>
        {/if}

        {#if onTrack}
          <Button
            type="button"
            variant="secondary"
            size="sm"
            onclick={onTrack}
            aria-label={`Track insight for ${title}`}
            class="font-mono"
          >
            Track
          </Button>
        {/if}
      </div>
    </div>

    <div class="sr-only" aria-live="polite" aria-atomic="true">{liveAnnouncement}</div>

    {#if view.kind === "table" && dates.length > 0}
      <div id={tableId}>
        <DataTable
          caption={`${title} daily values`}
          variant="embedded"
          density="compact"
          maxHeight="sm"
          stickyHeader
          columns={tableColumns}
          class="rounded-lg border border-border-subtle bg-canvas/60"
        >
          {#each tableRows as row (row.date)}
            <tr class="hover:bg-surface-elevated/60">
              <th
                scope="row"
                class="whitespace-nowrap px-4 py-2 font-mono text-xs font-normal
                     text-fg-secondary tabular-nums"
              >
                {row.date}
              </th>
              {#each row.values as formatted, idx (idx)}
                <td
                  class="whitespace-nowrap px-4 py-2 text-right font-mono text-xs
                       text-fg-primary tabular-nums"
                >
                  {formatted}
                </td>
              {/each}
              <td class="px-4 py-2 font-mono text-xs">
                {#if row.annotations.length === 0}
                  <span class="text-fg-muted">—</span>
                {:else}
                  <div class="flex flex-wrap gap-1.5">
                    {#each row.annotations as ann (ann.insightId)}
                      {@const encoding = annotationEncoding(ann.state)}
                      <StatusBadge
                        tone={insightStateTone(ann.state)}
                        label={`${encoding.prefix} ${ann.label} ${encoding.label}`}
                        size="sm"
                        live={false}
                      />
                    {/each}
                  </div>
                {/if}
              </td>
            </tr>
          {/each}
        </DataTable>
      </div>
    {:else if !hasData || dates.length === 0}
      <div
        class="flex h-36 items-center justify-center rounded-lg border border-dashed
             border-border-subtle text-xs text-fg-muted"
      >
        No samples in this window yet.
      </div>
    {:else}
      <div
        class="flex flex-wrap items-center gap-x-2 gap-y-1 rounded-md border border-border-subtle
             bg-canvas/80 px-3 py-1.5 font-mono text-[11px] tabular-nums"
        data-chart-readout
      >
        <span class={activeIndex !== null ? "font-medium text-fg-primary" : "text-fg-secondary"}>
          {readoutDate}
        </span>
        {#each series as item (item.key ?? item.label)}
          <span class="text-fg-muted" aria-hidden="true">·</span>
          <span class="text-fg-secondary">
            {item.label}
            <span class="font-medium text-fg-primary">
              {formatValue(item.values[effectiveIndex] ?? null)}
            </span>
          </span>
        {/each}
        {#each readoutAnnotations as ann (ann.insightId)}
          {@const encoding = annotationEncoding(ann.state)}
          <span class="text-fg-muted" aria-hidden="true">·</span>
          <span class={STATUS_TEXT_CLASSES[insightStateTone(ann.state)]}>
            {encoding.prefix}
            {ann.label}
            {encoding.label}
          </span>
        {/each}
      </div>

      <div class="flex flex-col gap-1.5">
        {#if annotationLayout.items.length > 0}
          <div
            class="ml-14 grid grid-cols-1 gap-y-1 pb-1"
            bind:clientWidth={railWidth}
            data-annotation-rail
          >
            {#each annotationLayout.items as item (item.annotations[0].insightId)}
              {@const anchor = item.annotations[0]}
              {@const encoding = annotationEncoding(anchor.state)}
              {@const extra = item.annotations.length - 1}
              {@const isOpen = item === openAnnotation}
              <div
                class="relative col-start-1 flex"
                style:left={`${100 * item.leftRatio}%`}
                style:width={`${100 * annotationLayout.widthRatio}%`}
                style:grid-row={item.row + 1}
                style:justify-content={item.leftRatio === 0
                  ? "start"
                  : item.leftRatio === 1 - annotationLayout.widthRatio
                    ? "end"
                    : "center"}
              >
                <Button
                  id={`${uid}-annotation-${anchor.insightId}`}
                  type="button"
                  variant="plain"
                  data-annotation={anchor.insightId}
                  aria-expanded={isOpen}
                  aria-controls={isOpen ? popoverId : undefined}
                  onclick={() => toggleAnnotation(item)}
                  class={[
                    "flex max-w-full min-h-11 min-w-11 items-center gap-1 rounded border",
                    "px-2.5 py-1 font-mono text-[11px] font-medium leading-none",
                    "whitespace-nowrap sm:min-h-9 sm:min-w-9",
                    STATUS_PILL_CLASSES[insightStateTone(anchor.state)],
                    isOpen && "ring-2 ring-fg-primary ring-offset-1 ring-offset-surface",
                  ]}
                >
                  <span class="truncate">{encoding.prefix} {anchor.label}</span>
                  <span class="sr-only">({encoding.label})</span>
                  {#if extra > 0}<span>+{extra}</span>{/if}
                </Button>
              </div>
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
                      <StatusBadge
                        tone={insightStateTone(ann.state)}
                        label={insightStateLabel(ann.state)}
                        size="sm"
                        live={false}
                      />
                      <span class="font-semibold text-fg-primary">{ann.label}</span>
                      <span class="text-fg-muted">{ann.date}</span>
                    </div>
                    <p class="font-medium text-fg-primary">{ann.title}</p>
                    <div
                      class="flex flex-wrap gap-x-3 gap-y-1 font-mono text-[11px] text-fg-secondary
                           tabular-nums"
                    >
                      <span>Before: <strong class="text-fg-primary">{ann.before}</strong></span>
                      {#if ann.evaluation}
                        <span
                          >After: <strong class="text-fg-primary">{ann.evaluation.after}</strong
                          ></span
                        >

                        <span
                          >Delta: <strong class="text-fg-primary">{ann.evaluation.delta}</strong
                          ></span
                        >
                      {/if}
                    </div>
                  </div>
                {/each}
              </div>
              <Button
                type="button"
                variant="plain"
                onclick={closeDetails}
                aria-label="Close insight details"
                class="inline-flex min-h-11 min-w-11 shrink-0 items-center justify-center
                     rounded-control border border-border-control bg-surface px-2 font-mono
                     text-xs text-fg-secondary hover:text-fg-primary sm:min-h-9 sm:min-w-9"
              >
                ×
              </Button>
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
                {formatValue(tick)}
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
                  stroke="var(--color-border-subtle)"
                  stroke-width="1"
                  vector-effect="non-scaling-stroke"
                />
              {/each}

              {#each annotations as ann (ann.insightId)}
                {@const x = ann.xRatio * PLOT_W}
                {@const encoding = annotationEncoding(ann.state)}
                <line
                  data-annotation={ann.insightId}
                  x1={x}
                  x2={x}
                  y1="0"
                  y2={PLOT_H}
                  stroke={encoding.stroke}
                  stroke-width="1.5"
                  stroke-dasharray={encoding.dashArray}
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
                  stroke="var(--color-fg-primary)"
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
                {#each staticMarkers(item.values) as marker (marker.index)}
                  {@render plotMarker(item, marker.index, marker.value, false)}
                {/each}
                {#if activeIndex !== null}
                  {@const value = item.values[activeIndex]}
                  {#if value !== null && Number.isFinite(value)}
                    {@render plotMarker(item, activeIndex, value, true)}
                  {/if}
                {/if}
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
              onpointerleave={handlePointerLeave}
              class="absolute inset-0 cursor-crosshair touch-pan-y rounded-lg"
              data-scrub-layer
            ></div>
          </div>
        </div>

        <div
          class="@container relative ml-14 h-4 font-mono text-[11px] tabular-nums
               text-fg-muted whitespace-nowrap select-none"
          aria-hidden="true"
          data-x-axis
        >
          {#each xAxisTicks as tick (tick.index)}
            <span
              style:left={`${indexXPct(tick.index)}%`}
              class={`absolute ${tick.compactOnly ? "hidden @min-[20rem]:inline" : "inline"} ${
                dates.length === 1
                  ? "-translate-x-1/2"
                  : tick.index === 0
                    ? ""
                    : tick.index === dates.length - 1
                      ? "-translate-x-full"
                      : "-translate-x-1/2"
              } ${activeIndex === tick.index ? "font-medium text-fg-primary" : ""}`}
            >
              {tick.label}
            </span>
          {/each}
        </div>
      </div>
    {/if}
  </div>
</SurfaceCard>
