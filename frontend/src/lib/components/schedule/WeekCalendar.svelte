<script lang="ts">
  import CiScheduleEntry from "$lib/components/schedule/CiScheduleEntry.svelte";
  import { Button } from "$lib/components/ui";
  import {
    CALENDAR_HOURS,
    HOUR_MARKS,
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
    localDateKey,
    nextGridCell,
    segmentSlotsForWeek,
    weekDateKeys,
    type CiScheduleRunsView,
    type CiScheduleView,
    type SlotCalendarSegment,
    type SlotView,
  } from "$lib/schedule";

  interface Props {
    slots: readonly SlotView[];
    ciSchedules: readonly CiScheduleView[];
    ciScheduleRuns: readonly CiScheduleRunsView[];
    weekStart: string;
    browserTimeZone: string;
    now: Date;
    selectedSlotId: string | null;
    slotHref: (slotPublicId: string) => string;
    onSelectOpenSlot: (dateKey: string, startMinute: number, trigger: HTMLElement) => void;
    onSelectSlot?: (trigger: HTMLElement) => void;
  }

  const HOUR_HEIGHT_PX = 36;
  const DAY_HEIGHT_PX = 24 * HOUR_HEIGHT_PX;
  const MIN_BLOCK_HEIGHT_PX = 28;
  const DEFAULT_MOBILE_BOOK_MINUTE = 60;

  let {
    slots,
    ciSchedules,
    ciScheduleRuns,
    weekStart,
    browserTimeZone,
    now,
    selectedSlotId,
    slotHref,
    onSelectOpenSlot,
    onSelectSlot,
  }: Props = $props();

  const days = $derived(weekDateKeys(weekStart));
  const todayDateKey = $derived(localDateKey(now, browserTimeZone));
  const nowMinuteOfDay = $derived(getTimeZoneDateParts(now, browserTimeZone).minuteOfDay);
  const segmentsByDay = $derived(segmentSlotsForWeek(slots, weekStart, browserTimeZone));
  const ciReadiness = $derived(
    new Map(ciSchedules.map((schedule) => [schedule.publicId, schedule.readiness])),
  );
  const ciEntriesByDay = $derived(
    groupCiScheduleRunsByDay(ciScheduleRuns, ciReadiness, weekStart, browserTimeZone),
  );
  const hasCiEntries = $derived(days.some((dateKey) => ciEntriesByDay[dateKey].length > 0));

  let focusedDayIndex = $state(0);
  let focusedHourIndex = $state(0);
  let gridContainer = $state<HTMLDivElement | undefined>(undefined);

  function handleCellKeydown(dayIndex: number, hourIndex: number, event: KeyboardEvent) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) {
      return;
    }
    const next = nextGridCell(dayIndex, hourIndex, event.key, days.length, CALENDAR_HOURS.length);
    if (!next) {
      return;
    }
    event.preventDefault();
    focusedDayIndex = next.dayIndex;
    focusedHourIndex = next.hourIndex;
    const targetDate = days[next.dayIndex];
    const targetHour = CALENDAR_HOURS[next.hourIndex];
    gridContainer
      ?.querySelector<HTMLButtonElement>(
        `button[data-date="${targetDate}"][data-hour="${targetHour}"]`,
      )
      ?.focus();
  }

  function segmentStyle(segment: SlotCalendarSegment): string {
    const rawTopPx = (segment.startMinute / 60) * HOUR_HEIGHT_PX;
    const rawHeightPx = ((segment.endMinute - segment.startMinute) / 60) * HOUR_HEIGHT_PX;
    const heightPx = Math.min(DAY_HEIGHT_PX, Math.max(MIN_BLOCK_HEIGHT_PX, rawHeightPx));
    const topPx = Math.max(0, Math.min(rawTopPx, DAY_HEIGHT_PX - heightPx));
    const widthPct = 100 / segment.laneCount;
    const leftPct = segment.lane * widthPct;
    return (
      `top: ${topPx.toFixed(1)}px; height: ${heightPx.toFixed(1)}px; ` +
      `left: calc(${leftPct.toFixed(3)}% + 2px); width: calc(${widthPct.toFixed(3)}% - 4px);`
    );
  }

  function blockAriaLabel(segment: SlotCalendarSegment): string {
    const slot = segment.slot;
    const range = formatSlotTimeRange(slot.startsAt, slot.endsAt, browserTimeZone);
    const state = SLOT_STATE_VISUALS[segment.displayState].label;
    const shard = formatShardLabel(slot.shardIndex, slot.shardCount);
    const shardPart = shard ? `, ${shard}` : "";
    return (
      `${slot.projectSlug} ${slot.kind}${shardPart}, ` +
      `${state}, ${range} on ${slot.capacityUnit}`
    );
  }
</script>

<div class="space-y-4">
  <div class="hidden overflow-hidden rounded-lg border border-border-default bg-surface md:block">
    <div
      class="grid grid-cols-[3.5rem_repeat(7,minmax(0,1fr))] border-b border-border-default
             bg-surface-elevated"
    >
      <div class="px-2 py-2.5 text-right font-mono text-[11px] text-fg-muted">
        <span class="sr-only">Hour</span>
      </div>
      {#each days as dateKey (dateKey)}
        {@const header = formatDayHeader(dateKey)}
        {@const isToday = dateKey === todayDateKey}
        <div class={["border-l border-border-subtle px-2.5 py-2.5", isToday && "bg-accent/8"]}>
          <div class="flex items-center justify-between gap-1">
            <span
              class={[
                "font-mono text-xs font-semibold uppercase tracking-wider",
                isToday ? "text-accent" : "text-fg-secondary",
              ]}
            >
              {header.weekdayShort}
            </span>
            {#if isToday}
              <span
                class="rounded-full border border-accent/40 bg-accent/15 px-1.5 py-px font-mono
                       text-[10px] font-medium text-accent-hover"
              >
                Today
              </span>
            {/if}
          </div>
          <p class="mt-0.5 text-xs font-medium text-fg-primary">{header.monthDay}</p>
        </div>
      {/each}
    </div>

    {#if hasCiEntries}
      <div
        class="grid grid-cols-[3.5rem_repeat(7,minmax(0,1fr))] border-b border-border-default"
        data-ci-schedules="desktop"
      >
        <div
          class="bg-surface-subtle px-2 py-1.5 text-right font-mono text-[11px] text-fg-muted"
          title="CI schedules reserve no machine"
        >
          CI
          <span class="sr-only">schedules</span>
        </div>
        {#each days as dateKey (dateKey)}
          {@const isToday = dateKey === todayDateKey}
          <div class={["min-w-0 border-l border-border-subtle p-1", isToday && "bg-accent/[0.03]"]}>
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
    {/if}

    <div bind:this={gridContainer} class="grid grid-cols-[3.5rem_repeat(7,minmax(0,1fr))]">
      <div class="relative bg-surface-subtle" style={`height: ${DAY_HEIGHT_PX}px;`}>
        {#each HOUR_MARKS as hour (hour)}
          <div
            class="absolute inset-x-0 pr-2 text-right font-mono text-[11px] leading-none
                   text-fg-muted"
            style={`top: ${hour * HOUR_HEIGHT_PX + 4}px;`}
          >
            {formatMinuteOfDay(hour * 60)}
          </div>
        {/each}
      </div>

      {#each days as dateKey, dayIndex (dateKey)}
        {@const header = formatDayHeader(dateKey)}
        {@const daySegments = segmentsByDay[dateKey] ?? []}
        {@const isToday = dateKey === todayDateKey}
        <div
          class={["relative border-l border-border-subtle", isToday && "bg-accent/[0.03]"]}
          style={`height: ${DAY_HEIGHT_PX}px;`}
        >
          {#each CALENDAR_HOURS as hour, hourIndex (hour)}
            {@const startMinute = gridCellStartMinute(hour)}
            {@const isFocusedCell = dayIndex === focusedDayIndex && hourIndex === focusedHourIndex}
            <Button
              variant="plain"
              tabindex={isFocusedCell ? 0 : -1}
              data-date={dateKey}
              data-hour={hour}
              aria-label={`Book slot on ${header.fullLabel} at ${formatMinuteOfDay(startMinute)}`}
              onfocus={() => {
                focusedDayIndex = dayIndex;
                focusedHourIndex = hourIndex;
              }}
              onkeydown={(event: KeyboardEvent) => handleCellKeydown(dayIndex, hourIndex, event)}
              onclick={(event: MouseEvent & { currentTarget: HTMLButtonElement }) =>
                onSelectOpenSlot(dateKey, startMinute, event.currentTarget)}
              class={[
                "absolute inset-x-0 z-10 cursor-pointer border-t text-left ",
                "hover:bg-accent/10 focus-visible:z-30 focus-visible:bg-accent/12",
                hour % 2 === 0 ? "border-border-subtle/70" : "border-border-subtle/25",
              ]}
              style={`top: ${hour * HOUR_HEIGHT_PX}px; height: ${HOUR_HEIGHT_PX}px;`}
            />
          {/each}

          {#if isToday}
            <div
              aria-hidden="true"
              class="pointer-events-none absolute inset-x-0 z-[15] border-t border-accent"
              style={`top: ${((nowMinuteOfDay / 60) * HOUR_HEIGHT_PX).toFixed(1)}px;`}
            >
              <span class="absolute -top-1 -left-1 h-2 w-2 rounded-full bg-accent"></span>
            </div>
          {/if}

          {#each ciEntriesByDay[dateKey] as entry (entry.key)}
            {#if entry.kind === "run"}
              <div
                aria-hidden="true"
                data-ci-marker={entry.scheduledAt}
                class="pointer-events-none absolute inset-x-0 z-[12] border-t border-dashed
                       border-category-dot"
                style={`top: ${((entry.minuteOfDay / 60) * HOUR_HEIGHT_PX).toFixed(1)}px;`}
              ></div>
            {/if}
          {/each}

          {#each daySegments as segment (`${segment.slot.publicId}:${segment.dateKey}`)}
            {@const visual = SLOT_STATE_VISUALS[segment.displayState]}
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
              aria-label={blockAriaLabel(segment)}
              onclick={(event) => onSelectSlot?.(event.currentTarget)}
              style={segmentStyle(segment)}
              class={[
                "absolute z-20 flex flex-col justify-between overflow-hidden border px-2 py-1 ",
                "text-left transition-colors focus-visible:z-30",
                !segment.continuesFromPreviousDay && "rounded-t-md",
                !segment.continuesToNextDay && "rounded-b-md",
                (segment.continuesFromPreviousDay || segment.continuesToNextDay) && "border-dashed",
                visual.blockClass,
                selected && "ring-2 ring-accent ring-offset-1 ring-offset-surface",
              ]}
            >
              <div class="min-w-0">
                <div class="flex items-center justify-between gap-1">
                  <span class="truncate text-xs font-semibold leading-tight">
                    {segment.slot.projectSlug}
                  </span>
                  <span class="shrink-0 font-mono text-[10px] font-medium uppercase tracking-wide">
                    {segment.slot.kind}
                  </span>
                </div>
                {#if durationMinutes < 45}
                  <p class="mt-0.5 flex items-center gap-1 truncate font-mono text-[10px]">
                    <span
                      aria-hidden="true"
                      class={["h-1.5 w-1.5 shrink-0 rounded-full", visual.dotClass]}
                    ></span>
                    <span class="truncate">
                      {shardLabel ? `${shardLabel} · ${visual.label}` : visual.label}
                    </span>
                  </p>
                {:else if durationMinutes >= 75}
                  <p class="mt-0.5 truncate font-mono text-[10px] text-fg-secondary">
                    {formatSlotTimeRange(
                      segment.slot.startsAt,
                      segment.slot.endsAt,
                      browserTimeZone,
                    )}
                    {#if shardLabel}
                      · {shardLabel}
                    {/if}
                  </p>
                  {#if showBlockTz && segment.slot.scheduleTimeZone}
                    <p class="truncate font-mono text-[10px] text-accent-hover">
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
                  <span class="inline-flex items-center gap-1 font-mono text-[10px] font-medium">
                    <span
                      aria-hidden="true"
                      class={["h-1.5 w-1.5 shrink-0 rounded-full", visual.dotClass]}
                    ></span>
                    {durationMinutes < 75 && shardLabel
                      ? `${shardLabel} · ${visual.label}`
                      : visual.label}
                  </span>
                  {#if durationMinutes >= 105}
                    <span class="truncate font-mono text-[10px] text-fg-muted">
                      {segment.slot.capacityUnit}
                    </span>
                  {/if}
                </div>
              {/if}
            </a>
          {/each}
        </div>
      {/each}
    </div>
  </div>

  <div class="space-y-3 md:hidden" aria-label="Weekly schedule by day">
    {#each days as dateKey (dateKey)}
      {@const header = formatDayHeader(dateKey)}
      {@const daySegments = segmentsByDay[dateKey] ?? []}
      {@const isToday = dateKey === todayDateKey}
      <section
        aria-label={header.fullLabel}
        class={[
          "rounded-lg border bg-surface p-3.5",
          isToday ? "border-accent/45" : "border-border-default",
        ]}
      >
        <div class="flex items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <h3 class="text-sm font-semibold text-fg-primary">{header.fullLabel}</h3>
            {#if isToday}
              <span
                class="rounded-full border border-accent/40 bg-accent/15 px-2 py-0.5 font-mono
                       text-[11px] font-medium text-accent-hover"
              >
                Today
              </span>
            {/if}
          </div>
          <Button
            variant="secondary"
            size="sm"
            aria-label={`Book slot on ${header.fullLabel}`}
            onclick={(event: MouseEvent & { currentTarget: HTMLButtonElement }) =>
              onSelectOpenSlot(dateKey, DEFAULT_MOBILE_BOOK_MINUTE, event.currentTarget)}
            class="min-h-9 bg-surface-elevated px-2.5 hover:border-accent/60 hover:text-accent"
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
                  aria-label={blockAriaLabel(segment)}
                  onclick={(event) => onSelectSlot?.(event.currentTarget)}
                  class={[
                    "block min-h-11 rounded-md border px-3 py-2.5 transition-colors",
                    visual.blockClass,
                    selected && "ring-2 ring-accent ring-offset-1 ring-offset-surface",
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
                        <span
                          class="rounded-full border border-category-border bg-category-bg px-2
                                 py-0.5 font-mono text-[11px] text-category-text"
                        >
                          {mobileShardLabel}
                        </span>
                      {/if}
                    </div>
                    <span
                      class={[
                        "inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 ",
                        "font-mono text-[11px] font-medium",
                        visual.badgeClass,
                      ]}
                    >
                      <span aria-hidden="true" class={["h-1.5 w-1.5 rounded-full", visual.dotClass]}
                      ></span>
                      {visual.label}
                    </span>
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
