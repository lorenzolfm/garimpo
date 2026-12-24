<script module lang="ts">
  import type { StatusTone } from "$lib/components/ui";
  import {
    CALENDAR_HOURS,
    formatMinuteOfDay,
    type CiCalendarEntry,
    type CiCalendarRun,
    type SlotCalendarSegment,
    type SlotDisplayState,
  } from "$lib/schedule";

  export const HOUR_HEIGHT_PX = 36;
  export const IDLE_BAND_HEIGHT_PX = 36;
  export const MIN_IDLE_COLLAPSE_HOURS = 3;
  export const MAX_VISIBLE_LANES = 2;

  export interface HoursCalendarBand {
    kind: "hours";
    id: string;
    startHour: number;
    endHour: number;
    hours: number[];
  }

  export interface IdleCalendarBand {
    kind: "idle";
    id: string;
    startHour: number;
    endHour: number;
    hours: number[];
    expanded: boolean;
  }

  export type CalendarBand = HoursCalendarBand | IdleCalendarBand;

  export interface CalendarBandLayout {
    bands: CalendarBand[];
    visibleHours: number[];
    totalHeightPx: number;
  }

  export interface VisibleSegment {
    segment: SlotCalendarSegment;
    visibleLane: number;
    visibleLaneCount: number;
  }

  export interface OverflowGroup {
    id: string;
    dateKey: string;
    startMinute: number;
    endMinute: number;
    hiddenCount: number;
    hiddenSegments: SlotCalendarSegment[];
    allSegments: SlotCalendarSegment[];
  }

  export interface PartitionedDaySegments {
    visible: VisibleSegment[];
    overflowGroups: OverflowGroup[];
  }

  export function slotDisplayStateTone(state: SlotDisplayState): StatusTone {
    switch (state) {
      case "booked":
      case "missed":
        return "warning";
      case "running":
        return "info";
      case "done":
        return "ok";
      case "crashed":
        return "error";
      case "cancelled":
        return "neutral";
    }
  }

  export function formatBandRangeLabel(startHour: number, endHour: number): string {
    const startLabel = formatMinuteOfDay(startHour * 60);
    const endLabel = endHour >= 24 ? "24:00" : formatMinuteOfDay(endHour * 60);
    return `${startLabel} – ${endLabel}`;
  }

  export function buildCalendarBands(
    segmentsByDay: Record<string, SlotCalendarSegment[]>,
    days: readonly string[],
    todayDateKey: string,
    nowMinuteOfDay: number,
    expandedBandIds: ReadonlySet<string> = new Set(),
    ciEntriesByDay: Readonly<Record<string, readonly CiCalendarEntry[]>> = {},
  ): CalendarBandLayout {
    const occupied = new Array<boolean>(CALENDAR_HOURS.length).fill(false);

    for (const dateKey of days) {
      const daySegments = segmentsByDay[dateKey] ?? [];
      for (const segment of daySegments) {
        const firstHour = Math.max(0, Math.floor(segment.startMinute / 60));
        const lastHour = Math.min(23, Math.ceil(segment.endMinute / 60) - 1);
        for (let hour = firstHour; hour <= lastHour; hour += 1) {
          occupied[hour] = true;
        }
      }
      for (const entry of ciEntriesByDay[dateKey] ?? []) {
        if (entry.kind === "run") {
          const entryHour = Math.max(0, Math.min(23, Math.floor(entry.minuteOfDay / 60)));
          occupied[entryHour] = true;
        }
      }
    }

    if (days.includes(todayDateKey)) {
      const nowHour = Math.max(0, Math.min(23, Math.floor(nowMinuteOfDay / 60)));
      occupied[nowHour] = true;
    }

    const bands: CalendarBand[] = [];
    let pendingHours: number[] = [];

    function flushPendingHours() {
      if (pendingHours.length === 0) {
        return;
      }
      const startHour = pendingHours[0];
      const endHour = pendingHours[pendingHours.length - 1] + 1;
      bands.push({
        kind: "hours",
        id: `hours-${startHour}-${endHour}`,
        startHour,
        endHour,
        hours: pendingHours,
      });
      pendingHours = [];
    }

    let hour = 0;
    while (hour < CALENDAR_HOURS.length) {
      if (occupied[hour]) {
        pendingHours.push(hour);
        hour += 1;
        continue;
      }
      const idleStart = hour;
      while (hour < CALENDAR_HOURS.length && !occupied[hour]) {
        hour += 1;
      }
      const idleCount = hour - idleStart;
      if (idleCount >= MIN_IDLE_COLLAPSE_HOURS) {
        flushPendingHours();
        const idleHours: number[] = [];
        for (let h = idleStart; h < hour; h += 1) {
          idleHours.push(h);
        }
        const id = `idle-${idleStart}-${hour}`;
        bands.push({
          kind: "idle",
          id,
          startHour: idleStart,
          endHour: hour,
          hours: idleHours,
          expanded: expandedBandIds.has(id),
        });
      } else {
        for (let h = idleStart; h < hour; h += 1) {
          pendingHours.push(h);
        }
      }
    }
    flushPendingHours();

    const visibleHours: number[] = [];
    let totalHeightPx = 0;
    for (const band of bands) {
      if (band.kind === "hours") {
        visibleHours.push(...band.hours);
        totalHeightPx += band.hours.length * HOUR_HEIGHT_PX;
      } else {
        totalHeightPx += IDLE_BAND_HEIGHT_PX;
        if (band.expanded) {
          visibleHours.push(...band.hours);
          totalHeightPx += band.hours.length * HOUR_HEIGHT_PX;
        }
      }
    }

    return { bands, visibleHours, totalHeightPx };
  }

  export function resolveFocusedHour(
    focusedHour: number | null,
    visibleHours: readonly number[],
  ): number | null {
    if (visibleHours.length === 0) {
      return null;
    }
    if (focusedHour !== null && visibleHours.includes(focusedHour)) {
      return focusedHour;
    }
    if (focusedHour !== null) {
      const nextVisible = visibleHours.find((hour) => hour >= focusedHour);
      if (nextVisible !== undefined) {
        return nextVisible;
      }
      return visibleHours[visibleHours.length - 1];
    }
    return visibleHours[0];
  }

  export function partitionDaySegments(
    segments: readonly SlotCalendarSegment[],
    maxVisibleLanes = MAX_VISIBLE_LANES,
  ): PartitionedDaySegments {
    if (segments.length === 0) {
      return { visible: [], overflowGroups: [] };
    }

    const sorted = segments
      .slice()
      .sort(
        (a, b) =>
          a.startMinute - b.startMinute ||
          b.endMinute - a.endMinute ||
          a.slot.publicId.localeCompare(b.slot.publicId),
      );

    const visible: VisibleSegment[] = [];
    const overflowGroups: OverflowGroup[] = [];

    let clusterStart = 0;
    while (clusterStart < sorted.length) {
      let clusterEndMinute = sorted[clusterStart].endMinute;
      let clusterEnd = clusterStart + 1;
      while (clusterEnd < sorted.length && sorted[clusterEnd].startMinute < clusterEndMinute) {
        clusterEndMinute = Math.max(clusterEndMinute, sorted[clusterEnd].endMinute);
        clusterEnd += 1;
      }

      const cluster = sorted.slice(clusterStart, clusterEnd);
      const hiddenSegments = cluster.filter((seg) => seg.lane >= maxVisibleLanes);
      const visibleCluster = cluster.filter((seg) => seg.lane < maxVisibleLanes);
      const maxVisibleLane = visibleCluster.reduce((acc, seg) => Math.max(acc, seg.lane), 0);
      const visibleLaneCount = Math.min(maxVisibleLanes, Math.max(1, maxVisibleLane + 1));

      for (const seg of visibleCluster) {
        visible.push({
          segment: seg,
          visibleLane: seg.lane,
          visibleLaneCount,
        });
      }

      if (hiddenSegments.length > 0) {
        const startMinute = Math.min(...hiddenSegments.map((seg) => seg.startMinute));
        const endMinute = Math.max(...hiddenSegments.map((seg) => seg.endMinute));
        const overlappingAll = cluster.filter(
          (seg) => seg.startMinute < endMinute && seg.endMinute > startMinute,
        );
        const dateKey = hiddenSegments[0].dateKey;
        overflowGroups.push({
          id: `overflow-${dateKey}-${startMinute}-${endMinute}-${hiddenSegments[0].slot.publicId}`,
          dateKey,
          startMinute,
          endMinute,
          hiddenCount: hiddenSegments.length,
          hiddenSegments,
          allSegments: overlappingAll.length > 0 ? overlappingAll : cluster,
        });
      }

      clusterStart = clusterEnd;
    }

    return { visible, overflowGroups };
  }
</script>

<script lang="ts">
  import CiScheduleEntry from "$lib/components/schedule/CiScheduleEntry.svelte";
  import { Button, StatusBadge } from "$lib/components/ui";
  import {
    SLOT_STATE_VISUALS,
    batchKindLabel,
    formatDayHeader,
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

  let expandedByWeekAndBand = $state<Record<string, boolean>>({});
  const expandedBandIds = $derived.by(() => {
    const prefix = `${weekStart}:`;
    const active = new Set<string>();
    for (const [key, isExpanded] of Object.entries(expandedByWeekAndBand)) {
      if (isExpanded && key.startsWith(prefix)) {
        active.add(key.slice(prefix.length));
      }
    }
    return active;
  });

  const layout = $derived(
    buildCalendarBands(
      segmentsByDay,
      days,
      todayDateKey,
      nowMinuteOfDay,
      expandedBandIds,
      ciEntriesByDay,
    ),
  );
  const partitionedByDay = $derived.by(() => {
    const map: Record<string, PartitionedDaySegments> = {};
    for (const dateKey of days) {
      map[dateKey] = partitionDaySegments(segmentsByDay[dateKey] ?? []);
    }
    return map;
  });

  let focusedDayIndex = $state(0);
  let focusedHour = $state<number | null>(null);
  const effectiveFocusedHour = $derived(resolveFocusedHour(focusedHour, layout.visibleHours));
  let gridContainer = $state<HTMLDivElement | undefined>(undefined);

  let openOverflowId = $state<string | null>(null);
  let activeOverflowTrigger = $state<HTMLButtonElement | null>(null);

  function toggleIdleBand(bandId: string) {
    const key = `${weekStart}:${bandId}`;
    expandedByWeekAndBand = {
      ...expandedByWeekAndBand,
      [key]: !expandedByWeekAndBand[key],
    };
  }

  function closeOverflowPopover(restoreFocus = false) {
    const trigger = activeOverflowTrigger;
    openOverflowId = null;
    activeOverflowTrigger = null;
    if (restoreFocus) {
      trigger?.focus();
    }
  }

  function toggleOverflowPopover(groupId: string, trigger: HTMLButtonElement) {
    if (openOverflowId === groupId) {
      closeOverflowPopover(false);
    } else {
      openOverflowId = groupId;
      activeOverflowTrigger = trigger;
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && openOverflowId !== null) {
      event.preventDefault();
      event.stopPropagation();
      closeOverflowPopover(true);
    }
  }

  function handleWindowClick(event: MouseEvent) {
    if (openOverflowId === null) {
      return;
    }
    const target = event.target;
    if (!(target instanceof Element)) {
      closeOverflowPopover(false);
      return;
    }
    if (!target.closest(`[data-overflow-group="${openOverflowId}"]`)) {
      closeOverflowPopover(false);
    }
  }

  function handleCellKeydown(dayIndex: number, hour: number, event: KeyboardEvent) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) {
      return;
    }
    const visibleHourIndex = layout.visibleHours.indexOf(hour);
    if (visibleHourIndex === -1) {
      return;
    }
    const next = nextGridCell(
      dayIndex,
      visibleHourIndex,
      event.key,
      days.length,
      layout.visibleHours.length as typeof CALENDAR_HOURS.length,
    );
    if (!next) {
      return;
    }
    event.preventDefault();
    focusedDayIndex = next.dayIndex;
    const targetHour = layout.visibleHours[next.hourIndex];
    focusedHour = targetHour;
    const targetDate = days[next.dayIndex];
    gridContainer
      ?.querySelector<HTMLButtonElement>(
        `button[data-date="${targetDate}"][data-hour="${targetHour}"]`,
      )
      ?.focus();
  }

  function segmentStyleInBand(
    item: VisibleSegment,
    bandStartHour: number,
    bandHeightPx: number,
  ): string {
    const { segment, visibleLane, visibleLaneCount } = item;
    const bandStartMinute = bandStartHour * 60;
    const rawTopPx = ((segment.startMinute - bandStartMinute) / 60) * HOUR_HEIGHT_PX;
    const rawHeightPx = ((segment.endMinute - segment.startMinute) / 60) * HOUR_HEIGHT_PX;
    const heightPx = Math.min(bandHeightPx, Math.max(MIN_BLOCK_HEIGHT_PX, rawHeightPx));
    const topPx = Math.max(0, Math.min(rawTopPx, bandHeightPx - heightPx));
    const widthPct = 100 / visibleLaneCount;
    const leftPct = visibleLane * widthPct;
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
    return Math.max(2, Math.min(bandHeightPx - 26, rawBottomPx - 26));
  }

  function cellAriaLabel(dayFullLabel: string, startMinute: number): string {
    return `Book slot on ${dayFullLabel} at ${formatMinuteOfDay(startMinute)}`;
  }

  function overflowTriggerAriaLabel(hiddenCount: number, dayFullLabel: string): string {
    return `Show ${hiddenCount} more overlapping slots on ${dayFullLabel}`;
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

<svelte:window onkeydown={handleWindowKeydown} onclick={handleWindowClick} />

<div class="space-y-4">
  <div
    class="hidden rounded-lg border border-border-default bg-surface lg:block"
    data-grid-height={layout.totalHeightPx}
  >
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
              <StatusBadge tone="warning" label="Today" size="sm" live={false} />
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

    <div bind:this={gridContainer}>
      {#each layout.bands as band, bandIndex (band.id)}
        {@const isLastBand = bandIndex === layout.bands.length - 1}
        {#if band.kind === "idle"}
          {@const bandPanelId = `calendar-${band.id}`}
          {@const rangeLabel = formatBandRangeLabel(band.startHour, band.endHour)}
          <div
            data-idle-band={band.id}
            class={[
              "flex items-center justify-between gap-3 bg-surface-subtle px-3 py-1.5",
              (!isLastBand || band.expanded) && "border-b border-border-subtle",
              isLastBand && !band.expanded && "rounded-b-lg",
            ]}
            style={`min-height: ${IDLE_BAND_HEIGHT_PX}px;`}
          >
            <span class="font-mono text-xs text-fg-muted">
              {rangeLabel} · {band.hours.length} quiet hours
            </span>
            <Button
              variant="secondary"
              size="sm"
              aria-expanded={band.expanded}
              aria-controls={bandPanelId}
              onclick={() => toggleIdleBand(band.id)}
              class="px-2.5 py-1 text-[11px]"
            >
              {band.expanded ? "Collapse" : "Expand"}
            </Button>
          </div>

          {#if band.expanded}
            {@const bandHeightPx = band.hours.length * HOUR_HEIGHT_PX}
            <div
              id={bandPanelId}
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
                {#each band.hours as hour, rowIndex (hour)}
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
                {@const isToday = dateKey === todayDateKey}
                <div
                  class={[
                    "relative border-l border-border-subtle",
                    isToday && "bg-accent/[0.03]",
                    isLastBand && dayIndex === days.length - 1 && "rounded-br-lg",
                  ]}
                  style={`height: ${bandHeightPx}px;`}
                >
                  {#each band.hours as hour, rowIndex (hour)}
                    {@const startMinute = gridCellStartMinute(hour)}
                    {@const isFocusedCell =
                      dayIndex === focusedDayIndex && hour === effectiveFocusedHour}
                    <Button
                      variant="plain"
                      tabindex={isFocusedCell ? 0 : -1}
                      data-date={dateKey}
                      data-hour={hour}
                      aria-label={cellAriaLabel(header.fullLabel, startMinute)}
                      onfocus={() => {
                        focusedDayIndex = dayIndex;
                        focusedHour = hour;
                      }}
                      onkeydown={(event: KeyboardEvent) => handleCellKeydown(dayIndex, hour, event)}
                      onclick={(event: MouseEvent & { currentTarget: HTMLButtonElement }) =>
                        onSelectOpenSlot(dateKey, startMinute, event.currentTarget)}
                      class={[
                        "absolute inset-x-0 z-10 cursor-pointer border-t text-left",
                        "hover:bg-accent/10 focus-visible:z-30 focus-visible:bg-accent/12",
                        hour % 2 === 0 ? "border-border-subtle/70" : "border-border-subtle/25",
                      ]}
                      style={`top: ${rowIndex * HOUR_HEIGHT_PX}px; height: ${HOUR_HEIGHT_PX}px;`}
                    />
                  {/each}
                </div>
              {/each}
            </div>
          {/if}
        {:else}
          {@const bandHeightPx = band.hours.length * HOUR_HEIGHT_PX}
          {@const bandStartMinute = band.startHour * 60}
          {@const bandEndMinute = band.endHour * 60}
          <div
            data-hours-band={band.id}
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
              {#each band.hours as hour, rowIndex (hour)}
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
              {@const partitioned = partitionedByDay[dateKey] ?? {
                visible: [],
                overflowGroups: [],
              }}
              {@const bandVisible = partitioned.visible.filter(
                (item) =>
                  item.segment.startMinute >= bandStartMinute &&
                  item.segment.startMinute < bandEndMinute,
              )}
              {@const bandOverflows = partitioned.overflowGroups.filter(
                (group) =>
                  group.startMinute >= bandStartMinute && group.startMinute < bandEndMinute,
              )}
              {@const bandCiRuns = (ciEntriesByDay[dateKey] ?? []).filter(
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
                  isToday && "bg-accent/[0.03]",
                  isLastBand && dayIndex === days.length - 1 && "rounded-br-lg",
                ]}
                style={`height: ${bandHeightPx}px;`}
              >
                {#each band.hours as hour, rowIndex (hour)}
                  {@const startMinute = gridCellStartMinute(hour)}
                  {@const isFocusedCell =
                    dayIndex === focusedDayIndex && hour === effectiveFocusedHour}
                  <Button
                    variant="plain"
                    tabindex={isFocusedCell ? 0 : -1}
                    data-date={dateKey}
                    data-hour={hour}
                    aria-label={cellAriaLabel(header.fullLabel, startMinute)}
                    onfocus={() => {
                      focusedDayIndex = dayIndex;
                      focusedHour = hour;
                    }}
                    onkeydown={(event: KeyboardEvent) => handleCellKeydown(dayIndex, hour, event)}
                    onclick={(event: MouseEvent & { currentTarget: HTMLButtonElement }) =>
                      onSelectOpenSlot(dateKey, startMinute, event.currentTarget)}
                    class={[
                      "absolute inset-x-0 z-10 cursor-pointer border-t text-left",
                      "hover:bg-accent/10 focus-visible:z-30 focus-visible:bg-accent/12",
                      hour % 2 === 0 ? "border-border-subtle/70" : "border-border-subtle/25",
                    ]}
                    style={`top: ${rowIndex * HOUR_HEIGHT_PX}px; height: ${HOUR_HEIGHT_PX}px;`}
                  />
                {/each}

                {#if showNowLine}
                  <div
                    aria-hidden="true"
                    class="pointer-events-none absolute inset-x-0 z-[15] border-t border-accent"
                    style={`top: ${(
                      ((nowMinuteOfDay - bandStartMinute) / 60) *
                      HOUR_HEIGHT_PX
                    ).toFixed(1)}px;`}
                  >
                    <span class="absolute -top-1 -left-1 h-2 w-2 rounded-full bg-accent"></span>
                  </div>
                {/if}

                {#each bandCiRuns as entry (entry.key)}
                  <div
                    aria-hidden="true"
                    data-ci-marker={entry.scheduledAt}
                    class="pointer-events-none absolute inset-x-0 z-[12] border-t border-dashed
                           border-category-dot"
                    style={`top: ${(
                      ((entry.minuteOfDay - bandStartMinute) / 60) *
                      HOUR_HEIGHT_PX
                    ).toFixed(1)}px;`}
                  ></div>
                {/each}

                {#each bandVisible as item (item.segment.slot.publicId)}
                  {@const segment = item.segment}
                  {@const visual = SLOT_STATE_VISUALS[segment.displayState]}
                  {@const selected = selectedSlotId === segment.slot.publicId}
                  {@const durationMinutes = segment.endMinute - segment.startMinute}
                  {@const shardLabel = formatShardLabel(
                    segment.slot.shardIndex,
                    segment.slot.shardCount,
                  )}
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
                    style={segmentStyleInBand(item, band.startHour, bandHeightPx)}
                    class={[
                      "absolute z-20 flex flex-col justify-between overflow-hidden border",
                      "px-2 py-1 text-left transition-colors focus-visible:z-30",
                      !segment.continuesFromPreviousDay && "rounded-t-md",
                      !segment.continuesToNextDay && "rounded-b-md",
                      (segment.continuesFromPreviousDay || segment.continuesToNextDay) &&
                        "border-dashed",
                      visual.blockClass,
                      selected && "ring-2 ring-accent ring-offset-1 ring-offset-surface",
                    ]}
                  >
                    <div class="min-w-0">
                      {#if item.visibleLaneCount > 1}
                        <span class="block truncate text-xs font-semibold leading-tight">
                          {segment.slot.projectSlug}
                        </span>
                        <span
                          class="block truncate font-mono text-[10px] font-medium uppercase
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
                            class="shrink-0 font-mono text-[10px] font-medium uppercase
                                   tracking-wide"
                          >
                            {segment.slot.kind}
                          </span>
                        </div>
                      {/if}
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
                        <span
                          class="inline-flex items-center gap-1 font-mono text-[10px] font-medium"
                        >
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

                {#each bandOverflows as group (group.id)}
                  {@const isOpen = openOverflowId === group.id}
                  {@const popoverId = `${group.id}-popover`}
                  {@const anchorTopPx = overflowAnchorTopPx(group, band.startHour, bandHeightPx)}
                  {@const openUpward = anchorTopPx > bandHeightPx / 2}
                  <div
                    data-overflow-group={group.id}
                    class="absolute right-1 z-30"
                    style={`top: ${anchorTopPx}px;`}
                  >
                    <Button
                      variant="secondary"
                      size="sm"
                      aria-expanded={isOpen}
                      aria-controls={popoverId}
                      aria-haspopup="dialog"
                      aria-label={overflowTriggerAriaLabel(group.hiddenCount, header.fullLabel)}
                      onclick={(event: MouseEvent & { currentTarget: HTMLButtonElement }) => {
                        event.stopPropagation();
                        toggleOverflowPopover(group.id, event.currentTarget);
                      }}
                      class="bg-surface-elevated px-2 py-0.5 font-mono text-[11px] shadow-sm"
                    >
                      +{group.hiddenCount} more
                    </Button>

                    {#if isOpen}
                      <div
                        id={popoverId}
                        role="dialog"
                        aria-label={`Overlapping slots on ${header.fullLabel}`}
                        class={[
                          "absolute z-40 w-72 rounded-lg border border-border-strong",
                          "bg-surface-elevated p-2.5 shadow-lg",
                          openUpward ? "bottom-full mb-1.5" : "top-full mt-1.5",
                          dayIndex >= 3 ? "right-0" : "left-0",
                        ]}
                      >
                        <div
                          class="mb-2 flex items-center justify-between gap-2 border-b
                                 border-border-subtle pb-1.5"
                        >
                          <span class="text-xs font-semibold text-fg-primary">
                            Overlapping slots · {header.weekdayShort}
                            {header.monthDay}
                          </span>
                          <Button
                            variant="plain"
                            size="sm"
                            aria-label="Close overlapping slots"
                            onclick={() => closeOverflowPopover(true)}
                            class="rounded px-1.5 py-0.5 text-xs text-fg-secondary
                                   hover:text-fg-primary"
                          >
                            Close
                          </Button>
                        </div>
                        <ul class="space-y-1.5">
                          {#each group.allSegments as seg (seg.slot.publicId + ":" + seg.dateKey)}
                            {@const segVisual = SLOT_STATE_VISUALS[seg.displayState]}
                            {@const segShard = formatShardLabel(
                              seg.slot.shardIndex,
                              seg.slot.shardCount,
                            )}
                            {@const segSelected = selectedSlotId === seg.slot.publicId}
                            <li>
                              <a
                                href={slotHref(seg.slot.publicId)}
                                data-sveltekit-reset="false"
                                aria-current={segSelected ? "true" : undefined}
                                aria-label={blockAriaLabel(seg)}
                                onclick={(event) => {
                                  closeOverflowPopover(false);
                                  onSelectSlot?.(event.currentTarget);
                                }}
                                class={[
                                  "block rounded-md border border-border-default bg-surface p-2",
                                  "transition-colors hover:border-border-strong",
                                  segSelected && "ring-2 ring-accent",
                                ]}
                              >
                                <div class="flex flex-wrap items-center justify-between gap-1.5">
                                  <span class="truncate text-xs font-semibold text-fg-primary">
                                    {seg.slot.projectSlug}
                                  </span>
                                  <StatusBadge
                                    tone={slotDisplayStateTone(seg.displayState)}
                                    label={segVisual.label}
                                    size="sm"
                                    live={false}
                                  />
                                </div>
                                <div
                                  class="mt-1 flex flex-wrap items-center gap-1.5 font-mono
                                         text-[11px] text-fg-secondary"
                                >
                                  <span>{batchKindLabel(seg.slot.kind)}</span>
                                  <span>·</span>
                                  <span>
                                    {formatSlotTimeRange(
                                      seg.slot.startsAt,
                                      seg.slot.endsAt,
                                      browserTimeZone,
                                    )}
                                  </span>
                                  {#if segShard}
                                    <StatusBadge
                                      tone="neutral"
                                      label={segShard}
                                      size="sm"
                                      live={false}
                                    />
                                  {/if}
                                </div>
                              </a>
                            </li>
                          {/each}
                        </ul>
                      </div>
                    {/if}
                  </div>
                {/each}
              </div>
            {/each}
          </div>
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
          isToday ? "border-accent/45" : "border-border-default",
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
                        <StatusBadge
                          tone="neutral"
                          label={mobileShardLabel}
                          size="sm"
                          live={false}
                        />
                      {/if}
                    </div>
                    <StatusBadge
                      tone={slotDisplayStateTone(segment.displayState)}
                      label={visual.label}
                      size="sm"
                      live={false}
                    />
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
