<script lang="ts">
  import CiScheduleEntry from "$lib/components/schedule/CiScheduleEntry.svelte";
  import SlotOverflow from "$lib/components/schedule/SlotOverflow.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import {
    SLOT_STATE_VISUALS,
    batchKindLabel,
    formatDayHeader,
    formatMinuteOfDay,
    formatShardLabel,
    formatSlotTimeRange,
    getTimeZoneDateParts,
    gridCellStartMinute,
    groupCiScheduleRunsByDay,
    isDifferentTimeZone,
    nextGridCell,
    segmentSlotsForWeek,
    weekDateKeys,
    type BatchLaneCheckResult,
    type CiCalendarRun,
    type CiScheduleRunsView,
    type CiScheduleView,
    type SlotCalendarSegment,
    type SlotView,
  } from "$lib/schedule";
  import {
    VISIBLE_LANES_MAX,
    bandHours,
    bandRangeLabel,
    buildCalendarBands,
    groupHiddenSegments,
    isSegmentExceedingBatchLane,
    resolveFocusedHour,
    segmentAriaLabel,
    visibleBandHours,
    type CalendarBand,
    type IdleBand,
    type OverflowGroup,
  } from "$lib/week-calendar";

  interface Props {
    slots: readonly SlotView[];
    ciSchedules: readonly CiScheduleView[];
    ciScheduleRuns: readonly CiScheduleRunsView[];
    weekStart: string;
    browserTimeZone: string;
    now: Date;
    selectedSlotId: string | null;
    batchLaneChecks?: ReadonlyMap<string, BatchLaneCheckResult>;
    slotHref: (slotPublicId: string) => string;
    onSelectOpenSlot: (dateKey: string, startMinute: number, trigger: HTMLElement) => void;
    onSelectSlot?: (trigger: HTMLElement) => void;
  }

  const HOUR_HEIGHT_PX = 44;
  const MIN_BLOCK_HEIGHT_PX = 36;
  const OVERFLOW_TRIGGER_HEIGHT_PX = 36;
  const DEFAULT_MOBILE_BOOK_MINUTE = 60;

  let {
    slots,
    ciSchedules,
    ciScheduleRuns,
    weekStart,
    browserTimeZone,
    now,
    selectedSlotId,
    batchLaneChecks,
    slotHref,
    onSelectOpenSlot,
    onSelectSlot,
  }: Props = $props();

  const days = $derived(weekDateKeys(weekStart));
  const nowParts = $derived(getTimeZoneDateParts(now, browserTimeZone));
  const todayDateKey = $derived(nowParts.dateKey);
  const nowHour = $derived(nowParts.hour);
  const nowMinuteOfDay = $derived(nowParts.minuteOfDay);
  const segmentsByDay = $derived(segmentSlotsForWeek(slots, weekStart, browserTimeZone));
  const ciReadiness = $derived(
    new Map(ciSchedules.map((schedule) => [schedule.publicId, schedule.readiness])),
  );
  const ciEntriesByDay = $derived(
    groupCiScheduleRunsByDay(ciScheduleRuns, ciReadiness, weekStart, browserTimeZone),
  );
  const hasCiEntries = $derived(days.some((dateKey) => ciEntriesByDay[dateKey].length > 0));

  let expandedHoursByWeek = $state<Record<string, readonly number[]>>({});
  const expandedHours = $derived(new Set(expandedHoursByWeek[weekStart]));
  const bands = $derived(
    buildCalendarBands({
      days,
      segmentsByDay,
      ciEntriesByDay,
      now: { dateKey: todayDateKey, hour: nowHour },
      expandedHours,
    }),
  );
  const visibleHours = $derived(visibleBandHours(bands));

  let focusedDayIndex = $state(0);
  let focusedHour = $state<number | null>(null);
  const effectiveFocusedHour = $derived(resolveFocusedHour(focusedHour, visibleHours));
  let gridContainer = $state<HTMLDivElement | undefined>(undefined);

  function toggleIdleBand(band: IdleBand) {
    const hours = new Set(expandedHours);
    for (const hour of bandHours(band)) {
      if (band.expanded) {
        hours.delete(hour);
      } else {
        hours.add(hour);
      }
    }
    expandedHoursByWeek[weekStart] = [...hours];
  }

  function handleCellKeydown(dayIndex: number, hour: number, event: KeyboardEvent) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) {
      return;
    }
    const next = nextGridCell(
      dayIndex,
      visibleHours.indexOf(hour),
      event.key,
      days.length,
      visibleHours.length,
    );
    if (!next) {
      return;
    }
    event.preventDefault();
    focusedDayIndex = next.dayIndex;
    const targetHour = visibleHours[next.hourIndex];
    focusedHour = targetHour;
    const targetDate = days[next.dayIndex];
    gridContainer
      ?.querySelector<HTMLButtonElement>(
        `button[data-date="${targetDate}"][data-hour="${targetHour}"]`,
      )
      ?.focus();
  }

  function segmentStyle(
    segment: SlotCalendarSegment,
    bandStartHour: number,
    bandHeightPx: number,
  ): string {
    const bandStartMinute = bandStartHour * 60;
    const rawTopPx = ((segment.startMinute - bandStartMinute) / 60) * HOUR_HEIGHT_PX;
    const rawHeightPx = ((segment.endMinute - segment.startMinute) / 60) * HOUR_HEIGHT_PX;
    const heightPx = Math.min(bandHeightPx, Math.max(MIN_BLOCK_HEIGHT_PX, rawHeightPx));
    const topPx = Math.max(0, Math.min(rawTopPx, bandHeightPx - heightPx));
    const widthPct = 100 / Math.min(segment.laneCount, VISIBLE_LANES_MAX);
    const leftPct = segment.lane * widthPct;
    return (
      `top: ${topPx.toFixed(1)}px; height: ${heightPx.toFixed(1)}px; ` +
      `left: calc(${leftPct.toFixed(3)}% + 2px); width: calc(${widthPct.toFixed(3)}% - 4px);`
    );
  }

  function overflowAnchorTopPx(
    group: OverflowGroup,
    bandStartHour: number,
    bandHeightPx: number,
  ): number {
    const bandStartMinute = bandStartHour * 60;
    const rawBottomPx = ((group.endMinute - bandStartMinute) / 60) * HOUR_HEIGHT_PX;
    return Math.max(2, Math.min(bandHeightPx, rawBottomPx) - OVERFLOW_TRIGGER_HEIGHT_PX);
  }
</script>

{#snippet hourGrid(band: CalendarBand, isLastBand: boolean, id?: string)}
  {@const hours = bandHours(band)}
  {@const bandHeightPx = hours.length * HOUR_HEIGHT_PX}
  {@const bandStartMinute = band.startHour * 60}
  {@const bandEndMinute = band.endHour * 60}
  <div
    {id}
    class={[
      "grid grid-cols-[3.5rem_repeat(7,minmax(0,1fr))]",
      !isLastBand && "border-b border-border-subtle",
      isLastBand && "rounded-b-lg",
    ]}
  >
    <div
      class={["relative bg-surface-subtle", isLastBand && "rounded-bl-lg"]}
      style={`height: ${bandHeightPx}px;`}
    >
      {#each hours as hour, rowIndex (hour)}
        <div
          class="absolute inset-x-0 pr-2 text-right font-mono text-[11px] leading-none
                 text-fg-muted"
          style={`top: ${rowIndex * HOUR_HEIGHT_PX + 4}px;`}
        >
          {formatMinuteOfDay(hour * 60)}
        </div>
      {/each}
    </div>

    {#each days as dateKey, dayIndex (dateKey)}
      {@const header = formatDayHeader(dateKey)}
      {@const bandSegments = segmentsByDay[dateKey].filter(
        ({ startMinute }) => startMinute >= bandStartMinute && startMinute < bandEndMinute,
      )}
      {@const visibleSegments = bandSegments.filter(({ lane }) => lane < VISIBLE_LANES_MAX)}
      {@const bandCiRuns = ciEntriesByDay[dateKey].filter(
        (entry): entry is CiCalendarRun =>
          entry.kind === "run" &&
          entry.minuteOfDay >= bandStartMinute &&
          entry.minuteOfDay < bandEndMinute,
      )}
      {@const isToday = dateKey === todayDateKey}
      {@const showNowLine =
        isToday && nowMinuteOfDay >= bandStartMinute && nowMinuteOfDay < bandEndMinute}
      <div
        class={[
          "relative border-l border-border-subtle",
          isToday && "bg-fg-primary/[0.03]",
          isLastBand && dayIndex === days.length - 1 && "rounded-br-lg",
        ]}
        style={`height: ${bandHeightPx}px;`}
      >
        {#each hours as hour, rowIndex (hour)}
          {@const startMinute = gridCellStartMinute(hour)}
          {@const isFocusedCell = dayIndex === focusedDayIndex && hour === effectiveFocusedHour}
          <Button
            variant="plain"
            tabindex={isFocusedCell ? 0 : -1}
            data-date={dateKey}
            data-hour={hour}
            aria-label={`Book slot on ${header.fullLabel} at ${formatMinuteOfDay(startMinute)}`}
            onfocus={() => {
              focusedDayIndex = dayIndex;
              focusedHour = hour;
            }}
            onkeydown={(event: KeyboardEvent) => handleCellKeydown(dayIndex, hour, event)}
            onclick={(event: MouseEvent & { currentTarget: HTMLButtonElement }) =>
              onSelectOpenSlot(dateKey, startMinute, event.currentTarget)}
            class={[
              "absolute inset-x-0 z-10 cursor-pointer border-t text-left",
              "hover:bg-fg-primary/10 focus-visible:z-30 focus-visible:bg-fg-primary/12",
              hour % 2 === 0 ? "border-border-subtle/70" : "border-border-subtle/25",
            ]}
            style={`top: ${rowIndex * HOUR_HEIGHT_PX}px; height: ${HOUR_HEIGHT_PX}px;`}
          />
        {/each}

        {#if showNowLine}
          <div
            aria-hidden="true"
            class="pointer-events-none absolute inset-x-0 z-[15] border-t border-fg-primary"
            style={`top: ${(((nowMinuteOfDay - bandStartMinute) / 60) * HOUR_HEIGHT_PX).toFixed(
              1,
            )}px;`}
          >
            <span class="absolute -top-1 -left-1 h-2 w-2 rounded-full bg-fg-primary"></span>
          </div>
        {/if}

        {#each bandCiRuns as entry (entry.key)}
          <div
            aria-hidden="true"
            data-ci-marker={entry.scheduledAt}
            class="pointer-events-none absolute inset-x-0 z-[12] border-t border-dashed
                   border-category-dot"
            style={`top: ${(((entry.minuteOfDay - bandStartMinute) / 60) * HOUR_HEIGHT_PX).toFixed(
              1,
            )}px;`}
          ></div>
        {/each}

        {#each visibleSegments as segment (segment.slot.publicId)}
          {@const visual = SLOT_STATE_VISUALS[segment.displayState]}
          {@const exceedsLane = isSegmentExceedingBatchLane(segment, batchLaneChecks)}
          {@const blockClass = exceedsLane
            ? SLOT_STATE_VISUALS.failed.blockClass
            : visual.blockClass}
          {@const statusDotClass = exceedsLane
            ? SLOT_STATE_VISUALS.failed.dotClass
            : visual.dotClass}
          {@const statusLabel = exceedsLane ? "Exceeds lane" : visual.label}
          {@const selected = selectedSlotId === segment.slot.publicId}
          {@const durationMinutes = segment.endMinute - segment.startMinute}
          {@const shardLabel = formatShardLabel(segment.slot.shardIndex, segment.slot.shardCount)}
          {@const showBlockTz =
            durationMinutes >= 120 &&
            isDifferentTimeZone(segment.slot.scheduleTimeZone, browserTimeZone) &&
            segment.slot.scheduleTimeZone !== null}
          <a
            href={slotHref(segment.slot.publicId)}
            data-sveltekit-reset="false"
            aria-current={selected ? "true" : undefined}
            aria-label={segmentAriaLabel(segment, browserTimeZone, {
              exceedsBatchLane: exceedsLane,
            })}
            onclick={(event) => onSelectSlot?.(event.currentTarget)}
            style={segmentStyle(segment, band.startHour, bandHeightPx)}
            class={[
              "absolute z-20 flex flex-col justify-between overflow-hidden border",
              "px-2 py-1 text-left transition-colors focus-visible:z-30",
              !segment.continuesFromPreviousDay && "rounded-t-md",
              !segment.continuesToNextDay && "rounded-b-md",
              (segment.continuesFromPreviousDay || segment.continuesToNextDay) && "border-dashed",
              blockClass,
              selected && "ring-2 ring-fg-primary ring-offset-1 ring-offset-surface",
            ]}
          >
            <div class="min-w-0">
              {#if segment.laneCount > 1}
                <span class="block truncate text-xs font-semibold leading-tight">
                  {segment.slot.projectSlug}
                </span>
                <span
                  class="block truncate font-mono text-xs font-medium uppercase leading-tight
                         tracking-wide opacity-85"
                >
                  {segment.slot.kind}
                </span>
              {:else}
                <div class="flex items-center justify-between gap-1">
                  <span class="truncate text-xs font-semibold leading-tight">
                    {segment.slot.projectSlug}
                  </span>
                  <span
                    class="shrink-0 font-mono text-xs font-medium uppercase leading-tight
                           tracking-wide"
                  >
                    {segment.slot.kind}
                  </span>
                </div>
              {/if}
              {#if durationMinutes < 45}
                <p class="mt-0.5 flex items-center gap-1 truncate font-mono text-xs leading-tight">
                  <span
                    aria-hidden="true"
                    class={["h-1.5 w-1.5 shrink-0 rounded-full", statusDotClass]}
                  ></span>
                  <span class="truncate">
                    {shardLabel ? `${shardLabel} · ${statusLabel}` : statusLabel}
                  </span>
                </p>
              {:else if durationMinutes >= 75}
                <p class="mt-0.5 truncate font-mono text-xs leading-tight text-fg-secondary">
                  {formatSlotTimeRange(segment.slot.startsAt, segment.slot.endsAt, browserTimeZone)}
                  {#if shardLabel}
                    · {shardLabel}
                  {/if}
                </p>
                {#if showBlockTz && segment.slot.scheduleTimeZone}
                  <p class="truncate font-mono text-xs leading-tight">
                    {formatSlotTimeRange(
                      segment.slot.startsAt,
                      segment.slot.endsAt,
                      segment.slot.scheduleTimeZone,
                    )}
                    {segment.slot.scheduleTimeZone}
                  </p>
                {/if}
              {/if}
            </div>

            {#if durationMinutes >= 45}
              <div class="flex items-center justify-between gap-1">
                <span
                  class="inline-flex min-w-0 items-center gap-1 font-mono text-xs font-medium
                         leading-tight"
                >
                  <span
                    aria-hidden="true"
                    class={["h-1.5 w-1.5 shrink-0 rounded-full", statusDotClass]}
                  ></span>
                  <span class="truncate">
                    {durationMinutes < 75 && shardLabel
                      ? `${shardLabel} · ${statusLabel}`
                      : statusLabel}
                  </span>
                </span>
                {#if durationMinutes >= 105}
                  <span class="truncate font-mono text-xs leading-tight text-fg-muted">
                    {segment.slot.capacityUnit}
                  </span>
                {/if}
              </div>
            {/if}
          </a>
        {/each}

        {#each groupHiddenSegments(bandSegments) as group (group.id)}
          {@const topPx = overflowAnchorTopPx(group, band.startHour, bandHeightPx)}
          <SlotOverflow
            {group}
            {dateKey}
            {browserTimeZone}
            {selectedSlotId}
            {batchLaneChecks}
            {slotHref}
            {onSelectSlot}
            {topPx}
            opens={topPx > bandHeightPx / 2 ? "up" : "down"}
            align={dayIndex >= 3 ? "right" : "left"}
          />
        {/each}
      </div>
    {/each}
  </div>
{/snippet}

<div class="space-y-4">
  <div class="relative z-10 hidden rounded-lg border border-border-default bg-surface lg:block">
    <div
      class="grid grid-cols-[3.5rem_repeat(7,minmax(0,1fr))] rounded-t-lg border-b
             border-border-default bg-surface-elevated"
    >
      <div class="px-2 py-2.5 text-right font-mono text-[11px] text-fg-muted">
        <span class="sr-only">Hour</span>
      </div>
      {#each days as dateKey (dateKey)}
        {@const header = formatDayHeader(dateKey)}
        {@const isToday = dateKey === todayDateKey}
        <div class={["border-l border-border-subtle px-2.5 py-2.5", isToday && "bg-fg-primary/8"]}>
          <div class="flex items-center justify-between gap-1">
            <span
              class={[
                "font-mono text-xs font-semibold uppercase tracking-wider",
                isToday ? "text-fg-primary" : "text-fg-secondary",
              ]}
            >
              {header.weekdayShort}
            </span>
            {#if isToday}
              <StatusBadge tone="warning" label="Today" size="sm" live={false} />
            {/if}
          </div>
          <p class="mt-0.5 text-xs font-medium text-fg-primary">{header.monthDay}</p>
        </div>
      {/each}
    </div>

    {#if hasCiEntries}
      <div class="border-b border-border-default" data-ci-schedules="desktop">
        <div
          class="flex items-center justify-between gap-2 border-b border-border-subtle
                 bg-surface-subtle px-3 py-1.5"
        >
          <span class="font-mono text-xs font-medium text-fg-secondary">CI schedules</span>
          <p class="text-xs text-fg-muted">CI schedules reserve no machine</p>
        </div>
        <div class="grid grid-cols-[3.5rem_repeat(7,minmax(0,1fr))]">
          <div class="bg-surface-subtle px-2 py-1.5 text-right font-mono text-xs text-fg-muted">
            <span aria-hidden="true">CI</span>
          </div>
          {#each days as dateKey (dateKey)}
            {@const isToday = dateKey === todayDateKey}
            <div
              class={[
                "min-w-0 border-l border-border-subtle p-1",
                isToday && "bg-fg-primary/[0.03]",
              ]}
            >
              {#if ciEntriesByDay[dateKey].length > 0}
                {@const dayLabel = formatDayHeader(dateKey).fullLabel}
                <ul class="space-y-1" aria-label={`CI schedules on ${dayLabel}`}>
                  {#each ciEntriesByDay[dateKey] as entry (entry.key)}
                    <li><CiScheduleEntry {entry} {dayLabel} {browserTimeZone} compact /></li>
                  {/each}
                </ul>
              {/if}
            </div>
          {/each}
        </div>
      </div>
    {/if}

    <div bind:this={gridContainer}>
      {#each bands as band, bandIndex (band.id)}
        {@const isLastBand = bandIndex === bands.length - 1}
        {#if band.kind === "idle"}
          {@const gridId = `calendar-${band.id}`}
          {@const rangeLabel = bandRangeLabel(band)}
          <div
            class={[
              "flex min-h-9 items-center justify-between gap-3 bg-surface-subtle px-3 py-1.5",
              isLastBand && !band.expanded ? "rounded-b-lg" : "border-b border-border-subtle",
            ]}
          >
            <span class="font-mono text-xs text-fg-muted">
              {rangeLabel} · {bandHours(band).length} quiet hours
            </span>
            <Button
              variant="secondary"
              size="sm"
              aria-expanded={band.expanded}
              aria-controls={gridId}
              aria-label={`${band.expanded ? "Collapse" : "Expand"} ${rangeLabel}`}
              onclick={() => toggleIdleBand(band)}
            >
              {band.expanded ? "Collapse" : "Expand"}
            </Button>
          </div>
          {#if band.expanded}
            {@render hourGrid(band, isLastBand, gridId)}
          {/if}
        {:else}
          {@render hourGrid(band, isLastBand)}
        {/if}
      {/each}
    </div>
  </div>

  <div class="space-y-3 lg:hidden" aria-label="Weekly schedule by day">
    {#each days as dateKey (dateKey)}
      {@const header = formatDayHeader(dateKey)}
      {@const daySegments = segmentsByDay[dateKey] ?? []}
      {@const isToday = dateKey === todayDateKey}
      <section
        aria-label={header.fullLabel}
        class={[
          "rounded-lg border bg-surface p-3.5",
          isToday ? "border-fg-secondary" : "border-border-default",
        ]}
      >
        <div class="flex items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <h3 class="text-sm font-semibold text-fg-primary">{header.fullLabel}</h3>
            {#if isToday}
              <StatusBadge tone="warning" label="Today" size="sm" live={false} />
            {/if}
          </div>
          <Button
            variant="secondary"
            size="sm"
            aria-label={`Book slot on ${header.fullLabel}`}
            onclick={(event: MouseEvent & { currentTarget: HTMLButtonElement }) =>
              onSelectOpenSlot(dateKey, DEFAULT_MOBILE_BOOK_MINUTE, event.currentTarget)}
            class="min-h-11 bg-surface-elevated px-2.5 hover:border-fg-primary"
          >
            + Book
          </Button>
        </div>

        {#if daySegments.length === 0}
          <p class="mt-2 text-xs text-fg-muted">No slots booked.</p>
        {:else}
          <ul class="mt-2.5 space-y-2">
            {#each daySegments as segment (`mobile:${segment.slot.publicId}:${segment.dateKey}`)}
              {@const visual = SLOT_STATE_VISUALS[segment.displayState]}
              {@const exceedsLane = isSegmentExceedingBatchLane(segment, batchLaneChecks)}
              {@const mobileBlockClass = exceedsLane
                ? SLOT_STATE_VISUALS.failed.blockClass
                : visual.blockClass}
              {@const selected = selectedSlotId === segment.slot.publicId}
              {@const mobileShardLabel = formatShardLabel(
                segment.slot.shardIndex,
                segment.slot.shardCount,
              )}
              {@const showScheduleTz = isDifferentTimeZone(
                segment.slot.scheduleTimeZone,
                browserTimeZone,
              )}
              <li>
                <a
                  href={slotHref(segment.slot.publicId)}
                  data-sveltekit-reset="false"
                  aria-current={selected ? "true" : undefined}
                  aria-label={segmentAriaLabel(segment, browserTimeZone, {
                    exceedsBatchLane: exceedsLane,
                  })}
                  onclick={(event) => onSelectSlot?.(event.currentTarget)}
                  class={[
                    "block min-h-11 rounded-md border px-3 py-2.5 transition-colors",
                    mobileBlockClass,
                    selected && "ring-2 ring-fg-primary ring-offset-1 ring-offset-surface",
                  ]}
                >
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <div class="flex min-w-0 items-center gap-2">
                      <span class="truncate text-sm font-semibold">
                        {segment.slot.projectSlug}
                      </span>
                      <span
                        class="rounded border border-border-strong bg-surface/60 px-1.5 py-0.5
                               font-mono text-[11px] uppercase"
                      >
                        {batchKindLabel(segment.slot.kind)}
                      </span>
                      {#if mobileShardLabel}
                        <StatusBadge
                          tone="neutral"
                          label={mobileShardLabel}
                          size="sm"
                          live={false}
                        />
                      {/if}
                    </div>
                    <div class="flex flex-wrap items-center gap-1.5">
                      {#if exceedsLane}
                        <StatusBadge tone="error" label="Exceeds lane" size="sm" live={false} />
                      {/if}
                      <StatusBadge tone={visual.tone} label={visual.label} size="sm" live={false} />
                    </div>
                  </div>

                  <div class="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 font-mono text-xs">
                    <span>
                      {formatSlotTimeRange(
                        segment.slot.startsAt,
                        segment.slot.endsAt,
                        browserTimeZone,
                      )}
                    </span>
                    <span class="text-fg-secondary">{segment.slot.capacityUnit}</span>
                    {#if segment.continuesFromPreviousDay}
                      <span class="text-fg-muted">continued from prev day</span>
                    {/if}
                  </div>
                  {#if showScheduleTz && segment.slot.scheduleTimeZone}
                    <p class="mt-1 font-mono text-[11px] text-fg-secondary">
                      Schedule: {formatSlotTimeRange(
                        segment.slot.startsAt,
                        segment.slot.endsAt,
                        segment.slot.scheduleTimeZone,
                      )} ({segment.slot.scheduleTimeZone})
                    </p>
                  {/if}
                </a>
              </li>
            {/each}
          </ul>
        {/if}

        {#if ciEntriesByDay[dateKey].length > 0}
          <h4 class="mt-3 font-mono text-[11px] text-fg-muted">CI schedules</h4>
          <ul class="mt-1.5 space-y-2">
            {#each ciEntriesByDay[dateKey] as entry (entry.key)}
              <li><CiScheduleEntry {entry} dayLabel={header.fullLabel} {browserTimeZone} /></li>
            {/each}
          </ul>
        {/if}
      </section>
    {/each}
  </div>
</div>
