<script lang="ts">
  import { enhance } from "$app/forms";
  import { goto, invalidate } from "$app/navigation";
  import { onMount, tick, untrack } from "svelte";
  import ShardCoverageBar from "$lib/components/ShardCoverageBar.svelte";
  import SlotBookingForm, {
    type BookingFormMode,
    type BookingFormValues,
    type BookingSuccessInfo,
  } from "$lib/components/schedule/SlotBookingForm.svelte";
  import SlotDetailPanel from "$lib/components/schedule/SlotDetailPanel.svelte";
  import WeekCalendar from "$lib/components/schedule/WeekCalendar.svelte";
  import {
    AlertBanner,
    DataTable,
    LiveRefreshControl,
    PageHeader,
    SectionHeading,
    StatusBadge,
    SurfaceCard,
    type DataTableColumns,
  } from "$lib/components/ui";
  import {
    SLOT_STATE_VISUALS,
    addDaysToDateKey,
    batchKindLabel,
    buildGridBookingPrefill,
    buildMachineChoices,
    findWorkerByName,
    formatCountdown,
    formatDateTimeInZone,
    formatDaysOfWeekSummary,
    formatMinuteOfDay,
    formatShardLabel,
    formatSliceDuration,
    formatSlotTimeRange,
    formatWeekRangeLabel,
    formatWorkerOptionLabel,
    isDifferentTimeZone,
    isValidIanaTimeZone,
    localDateKey,
    localDateTimeToUtcMs,
    resolveNextUp,
    startOfWeekDateKey,
    workerMetadataBadges,
    type BatchKindName,
    type GridBookingPrefill,
    type ScheduleView,
    type SlotDisplayState,
    type SlotView,
  } from "$lib/schedule";
  import type { ActionData, PageData } from "./$types";

  const REFRESH_MS = 5_000;
  const CLOCK_TICK_MS = 1_000;
  const LEGEND_STATES: readonly SlotDisplayState[] = [
    "booked",
    "running",
    "done",
    "crashed",
    "missed",
    "cancelled",
  ];

  const scheduleColumns: DataTableColumns = [
    { label: "Project" },
    { label: "Kind" },
    { label: "Shards" },
    { label: "Cadence" },
    { label: "Start" },
    { label: "Duration" },
    { label: "Machine" },
    { label: "Status" },
    { label: "Actions", align: "right" },
  ];

  let { data, form = null }: { data: PageData; form?: ActionData } = $props();

  let browserTimeZone = $state("UTC");
  let now = $state(untrack(() => new Date(data.loadedAt)));
  let paused = $state(false);
  let refreshing = false;
  let togglingScheduleId = $state<string | null>(null);
  let dismissedFeedback = $state(false);
  let bookingNotice = $state<string | null>(null);

  type NewBookingPrefill =
    | { kind: "none" }
    | { kind: "grid"; values: GridBookingPrefill }
    | { kind: "query"; projectPublicId: string | null; batchKind: BatchKindName | null };

  type BookingDrawerState =
    | { kind: "new"; prefill: NewBookingPrefill; resetId: number }
    | { kind: "edit-schedule"; schedule: ScheduleView; resetId: number }
    | { kind: "edit-slot"; slot: SlotView; resetId: number };

  let newSlotButton = $state<HTMLButtonElement | undefined>(undefined);
  let bookingDialog = $state<HTMLDialogElement | undefined>(undefined);
  let detailDialog = $state<HTMLDialogElement | undefined>(undefined);
  let detailPanel = $state<SlotDetailPanel | undefined>(undefined);
  let detailConfirmingCancel = $state(false);
  let lastTriggerElement: HTMLElement | null = null;
  let bookingBackdropDown = false;
  let detailBackdropDown = false;
  let nextBookingResetId = 0;

  function allocateBookingResetId(): number {
    nextBookingResetId += 1;
    return nextBookingResetId;
  }

  function queryPrefillKey(prefill: PageData["queryPrefill"]): string | null {
    if (!prefill.openBooking) {
      return null;
    }
    return `${prefill.projectPublicId ?? ""}:${prefill.kind ?? ""}`;
  }

  function initialBookingDrawer(): BookingDrawerState | null {
    if (form && !("ok" in form)) {
      if (form.action === "book") {
        return { kind: "new", prefill: { kind: "none" }, resetId: 0 };
      }
      if (form.action === "updateSchedule" && "values" in form && form.values) {
        const target = data.schedules.find(
          (item) => item.publicId === form.values?.schedulePublicId,
        );
        if (target) {
          return { kind: "edit-schedule", schedule: target, resetId: 0 };
        }
      }
      if (form.action === "updateSlot" && "values" in form && form.values) {
        const target = data.slots.find((item) => item.publicId === form.values?.slotPublicId);
        if (target) {
          return { kind: "edit-slot", slot: target, resetId: 0 };
        }
      }
    }
    if (data.queryPrefill.openBooking && !data.selectedSlotId) {
      return {
        kind: "new",
        prefill: {
          kind: "query",
          projectPublicId: data.queryPrefill.projectPublicId,
          batchKind: data.queryPrefill.kind,
        },
        resetId: 0,
      };
    }
    return null;
  }

  let bookingDrawer = $state<BookingDrawerState | null>(untrack(initialBookingDrawer));
  let lastAppliedQueryPrefillKey = untrack(() =>
    data.selectedSlotId === null ? queryPrefillKey(data.queryPrefill) : null,
  );

  onMount(() => {
    try {
      const detected = Intl.DateTimeFormat().resolvedOptions().timeZone;
      if (detected && isValidIanaTimeZone(detected)) {
        browserTimeZone = detected.trim();
      }
    } catch {
      browserTimeZone = "UTC";
    }
    now = new Date();
  });

  $effect(() => {
    const key = data.selectedSlotId === null ? queryPrefillKey(data.queryPrefill) : null;
    if (key === lastAppliedQueryPrefillKey) {
      return;
    }
    lastAppliedQueryPrefillKey = key;
    if (key !== null && data.queryPrefill.openBooking) {
      dismissedFeedback = true;
      bookingNotice = null;
      detailConfirmingCancel = false;
      bookingDrawer = {
        kind: "new",
        prefill: {
          kind: "query",
          projectPublicId: data.queryPrefill.projectPublicId,
          batchKind: data.queryPrefill.kind,
        },
        resetId: allocateBookingResetId(),
      };
    }
  });

  $effect(() => {
    if (form !== null) {
      dismissedFeedback = false;
      bookingNotice = null;
    }
  });

  async function refreshNow() {
    if (refreshing) {
      return;
    }
    refreshing = true;
    try {
      await invalidate("app:schedule");
      now = new Date();
    } catch (caught) {
      console.error("Schedule refresh failed:", caught);
    } finally {
      refreshing = false;
    }
  }

  $effect(() => {
    if (paused) {
      return;
    }
    const timer = setInterval(() => {
      if (document.visibilityState === "visible") {
        void refreshNow();
      }
    }, REFRESH_MS);
    return () => clearInterval(timer);
  });

  const selectedSlotDetail = $derived(
    data.selectedSlotState.kind === "loaded" ? data.selectedSlotState.detail : null,
  );
  const bookingFormMode = $derived.by((): BookingFormMode | null => {
    if (bookingDrawer === null) {
      return null;
    }
    switch (bookingDrawer.kind) {
      case "new":
        return { kind: "new" };
      case "edit-schedule":
        return { kind: "edit-schedule", schedule: bookingDrawer.schedule };
      case "edit-slot":
        return { kind: "edit-slot", slot: bookingDrawer.slot };
    }
  });
  const showBookingDrawer = $derived(bookingDrawer !== null);
  const showDetailDrawer = $derived(bookingDrawer === null && selectedSlotDetail !== null);

  function isInsideDrawer(element: HTMLElement | null): boolean {
    return Boolean(
      element && (bookingDialog?.contains(element) || detailDialog?.contains(element)),
    );
  }

  function captureTrigger(explicit?: HTMLElement | null) {
    const candidate =
      explicit ??
      (typeof document !== "undefined" && document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null);
    if (
      candidate &&
      candidate !== document.body &&
      candidate !== document.documentElement &&
      !isInsideDrawer(candidate)
    ) {
      lastTriggerElement = candidate;
    }
  }

  function takeLastTrigger(): HTMLElement | null {
    const target = lastTriggerElement;
    lastTriggerElement = null;
    return target;
  }

  async function restoreTriggerFocus(explicitTarget?: HTMLElement | null) {
    const target = explicitTarget !== undefined ? explicitTarget : takeLastTrigger();
    await tick();
    if (target && target.isConnected) {
      target.focus();
      return;
    }
    newSlotButton?.focus();
  }

  $effect(() => {
    if (!showBookingDrawer && !showDetailDrawer) {
      lastTriggerElement = null;
      detailConfirmingCancel = false;
      bookingBackdropDown = false;
      detailBackdropDown = false;
    }
  });

  $effect(() => {
    const dialog = bookingDialog;
    if (!dialog) {
      return;
    }
    if (!dialog.open && typeof dialog.showModal === "function") {
      if (lastTriggerElement === null) {
        captureTrigger();
      }
      dialog.showModal();
      dialog.querySelector<HTMLElement>("#booking-form-heading")?.focus();
    }
    return () => {
      if (dialog.open) {
        dialog.close();
      }
    };
  });

  $effect(() => {
    const dialog = detailDialog;
    if (!dialog) {
      return;
    }
    if (!dialog.open && typeof dialog.showModal === "function") {
      if (lastTriggerElement === null) {
        captureTrigger();
      }
      dialog.showModal();
    }
    return () => {
      if (dialog.open) {
        dialog.close();
      }
    };
  });

  $effect(() => {
    const dialog = detailDialog;
    const currentSlotId = selectedSlotDetail?.slot.publicId ?? null;
    if (!dialog || currentSlotId === null) {
      return;
    }
    dialog.querySelector<HTMLElement>("#slot-detail-heading")?.focus();
  });

  const hasActiveSlot = $derived(
    selectedSlotDetail?.slot.status === "active" ||
      data.slots.some((slot) => slot.status === "active"),
  );

  $effect(() => {
    const intervalMs = hasActiveSlot ? CLOCK_TICK_MS : 30_000;
    const timer = setInterval(() => {
      now = new Date();
    }, intervalMs);
    return () => clearInterval(timer);
  });

  const machineChoices = $derived.by(() =>
    buildMachineChoices(
      data.workers,
      [
        ...data.slots.map((slot) => slot.capacityUnit),
        ...data.schedules.map((schedule) => schedule.capacityUnit),
        ...(data.machineFilter ? [data.machineFilter] : []),
      ],
      { sort: true },
    ),
  );

  const selectedFilterWorker = $derived(findWorkerByName(data.workers, data.machineFilter));
  const selectedFilterBadges = $derived(
    data.machineFilter ? workerMetadataBadges(selectedFilterWorker) : [],
  );

  const filteredSlots = $derived(
    data.machineFilter
      ? data.slots.filter((slot) => slot.capacityUnit === data.machineFilter)
      : data.slots,
  );

  const nextUp = $derived(resolveNextUp(filteredSlots, now.getTime()));
  const todayWeekStart = $derived(startOfWeekDateKey(localDateKey(now, browserTimeZone)));

  function buildScheduleUrl(next: {
    week?: string;
    slot?: string | null;
    machine?: string | null;
  }): string {
    const params = new URLSearchParams();
    const week = next.week ?? data.weekStart;
    const slot = "slot" in next ? next.slot : data.selectedSlotId;
    const machine = "machine" in next ? next.machine : data.machineFilter;
    if (week) {
      params.set("week", week);
    }
    if (slot) {
      params.set("slot", slot);
    }
    if (machine) {
      params.set("machine", machine);
    }
    const query = params.toString();
    return query.length > 0 ? `/schedule?${query}` : "/schedule";
  }

  function slotHref(slotPublicId: string): string {
    return buildScheduleUrl({ slot: slotPublicId });
  }

  function jumpToSlotHref(slot: SlotView): string {
    const slotWeek = startOfWeekDateKey(localDateKey(new Date(slot.startsAt), browserTimeZone));
    return buildScheduleUrl({ week: slotWeek, slot: slot.publicId });
  }

  function formatScheduleStartInBrowser(schedule: ScheduleView): string | null {
    if (!isDifferentTimeZone(schedule.timeZone, browserTimeZone)) {
      return null;
    }
    const todayInScheduleTz = localDateKey(now, schedule.timeZone);
    const utcMs = localDateTimeToUtcMs(
      todayInScheduleTz,
      schedule.startMinuteOfDay,
      schedule.timeZone,
    );
    if (utcMs === null) {
      return null;
    }
    return formatSlotTimeRange(
      new Date(utcMs).toISOString(),
      new Date(utcMs + schedule.durationSeconds * 1000).toISOString(),
      browserTimeZone,
    );
  }

  const formProblem = $derived.by(() => {
    if (!form || "ok" in form || dismissedFeedback) {
      return null;
    }
    if (
      form.action === "book" ||
      form.action === "updateSchedule" ||
      form.action === "updateSlot"
    ) {
      return form.problem;
    }
    return null;
  });

  const formInitialValues = $derived.by((): Partial<BookingFormValues> | null => {
    if (bookingDrawer === null) {
      return null;
    }
    if (!dismissedFeedback && form && !("ok" in form) && "values" in form && form.values) {
      if (bookingDrawer.kind === "new" && form.action === "book") {
        return form.values;
      }
      if (
        bookingDrawer.kind === "edit-schedule" &&
        form.action === "updateSchedule" &&
        form.values.schedulePublicId === bookingDrawer.schedule.publicId
      ) {
        return form.values;
      }
      if (
        bookingDrawer.kind === "edit-slot" &&
        form.action === "updateSlot" &&
        form.values.slotPublicId === bookingDrawer.slot.publicId
      ) {
        return form.values;
      }
    }
    if (bookingDrawer.kind === "new") {
      switch (bookingDrawer.prefill.kind) {
        case "grid":
          return bookingDrawer.prefill.values;
        case "query": {
          const prefill: Partial<BookingFormValues> = {};
          if (bookingDrawer.prefill.projectPublicId) {
            prefill.projectPublicId = bookingDrawer.prefill.projectPublicId;
          }
          if (bookingDrawer.prefill.batchKind) {
            prefill.kind = bookingDrawer.prefill.batchKind;
          }
          if (data.machineFilter) {
            prefill.capacityUnit = data.machineFilter;
          }
          return Object.keys(prefill).length > 0 ? prefill : null;
        }
        case "none":
          return data.machineFilter ? { capacityUnit: data.machineFilter } : null;
      }
    }
    return null;
  });

  const pageActionProblem = $derived.by(() => {
    if (!form || "ok" in form || dismissedFeedback) {
      return null;
    }
    if (
      form.action === "book" ||
      form.action === "updateSchedule" ||
      form.action === "updateSlot"
    ) {
      return null;
    }
    return form.problem;
  });

  const pageActionNotice = $derived.by(() => {
    if (dismissedFeedback) {
      return null;
    }
    if (form && "ok" in form && form.ok) {
      return form.summary;
    }
    return bookingNotice;
  });

  function clearSelectedSlotIfOpen() {
    if (data.selectedSlotId !== null) {
      void goto(buildScheduleUrl({ slot: null }), {
        replaceState: true,
        reset: false,
      });
    }
  }

  function openNewBooking(trigger?: HTMLElement | null) {
    captureTrigger(trigger);
    dismissedFeedback = true;
    bookingNotice = null;
    detailConfirmingCancel = false;
    bookingDrawer = {
      kind: "new",
      prefill: { kind: "none" },
      resetId: allocateBookingResetId(),
    };
    clearSelectedSlotIfOpen();
  }

  function openGridBooking(dateKey: string, startMinute: number, trigger: HTMLElement) {
    captureTrigger(trigger);
    dismissedFeedback = true;
    bookingNotice = null;
    detailConfirmingCancel = false;
    bookingDrawer = {
      kind: "new",
      prefill: {
        kind: "grid",
        values: buildGridBookingPrefill(dateKey, startMinute, browserTimeZone, data.machineFilter),
      },
      resetId: allocateBookingResetId(),
    };
    clearSelectedSlotIfOpen();
  }

  function openEditSchedule(schedule: ScheduleView, trigger?: HTMLElement | null) {
    captureTrigger(trigger);
    dismissedFeedback = true;
    bookingNotice = null;
    detailConfirmingCancel = false;
    bookingDrawer = {
      kind: "edit-schedule",
      schedule,
      resetId: allocateBookingResetId(),
    };
    clearSelectedSlotIfOpen();
  }

  function openEditSlot(slot: SlotView, trigger?: HTMLElement | null) {
    captureTrigger(trigger);
    dismissedFeedback = true;
    bookingNotice = null;
    detailConfirmingCancel = false;
    bookingDrawer = {
      kind: "edit-slot",
      slot,
      resetId: allocateBookingResetId(),
    };
    clearSelectedSlotIfOpen();
  }

  async function closeBookingDrawer() {
    const target = takeLastTrigger();
    const hadQueryPrefill = data.queryPrefill.openBooking;
    bookingDrawer = null;
    if (hadQueryPrefill) {
      await goto(buildScheduleUrl({}), {
        replaceState: true,
        reset: false,
      });
    }
    await restoreTriggerFocus(target);
  }

  async function closeDetailDrawer() {
    const target = takeLastTrigger();
    detailConfirmingCancel = false;
    await goto(buildScheduleUrl({ slot: null }), {
      reset: false,
    });
    await restoreTriggerFocus(target);
  }

  function handleDetailDialogCancel(event: Event) {
    event.preventDefault();
    if (detailConfirmingCancel) {
      void detailPanel?.dismissCancelConfirmation();
      return;
    }
    void closeDetailDrawer();
  }

  async function handleBookingSuccess(info: BookingSuccessInfo) {
    const hadQueryPrefill = data.queryPrefill.openBooking;
    bookingDrawer = null;
    dismissedFeedback = false;
    bookingNotice = info.summary;
    const nextMachine =
      data.machineFilter && info.slotCapacityUnit && info.slotCapacityUnit !== data.machineFilter
        ? null
        : data.machineFilter;
    if (info.slotPublicId) {
      const targetWeek = info.slotStartsAt
        ? startOfWeekDateKey(localDateKey(new Date(info.slotStartsAt), browserTimeZone))
        : data.weekStart;
      await goto(
        buildScheduleUrl({ week: targetWeek, slot: info.slotPublicId, machine: nextMachine }),
        {
          reset: false,
        },
      );
    } else if (nextMachine !== data.machineFilter || hadQueryPrefill) {
      const target = takeLastTrigger();
      await goto(buildScheduleUrl({ machine: nextMachine }), {
        replaceState: hadQueryPrefill && nextMachine === data.machineFilter,
        reset: false,
      });
      await restoreTriggerFocus(target);
    } else {
      const target = takeLastTrigger();
      await invalidate("app:schedule");
      await restoreTriggerFocus(target);
    }
  }
</script>

<div class="space-y-6">
  <PageHeader title="Schedule">
    Book, start, and follow fuzzing and mutation windows across your machines.
    {#snippet status()}
      <div class="flex flex-wrap items-center gap-3">
        <LiveRefreshControl
          {paused}
          onToggle={() => (paused = !paused)}
          onRefresh={() => void refreshNow()}
        />
        <button
          bind:this={newSlotButton}
          type="button"
          aria-expanded={bookingDrawer?.kind === "new"}
          aria-haspopup="dialog"
          onclick={(event) =>
            bookingDrawer?.kind === "new"
              ? void closeBookingDrawer()
              : openNewBooking(event.currentTarget)}
          class="inline-flex min-h-10 items-center rounded-control bg-accent px-4 text-xs
                 font-semibold text-canvas transition-colors hover:bg-accent-hover"
        >
          {bookingDrawer?.kind === "new" ? "Close form" : "New slot"}
        </button>
      </div>
    {/snippet}
  </PageHeader>

  {#if data.problem}
    <AlertBanner tone="error">{data.problem}</AlertBanner>
  {/if}
  {#if data.selectedSlotState.kind === "missing"}
    <AlertBanner tone="warning">
      The requested slot was not found. It may have been removed or rescheduled.
    </AlertBanner>
  {:else if data.selectedSlotState.kind === "error"}
    <AlertBanner tone="error">
      Could not load the requested slot: {data.selectedSlotState.message}
    </AlertBanner>
  {/if}
  {#if pageActionProblem}
    <AlertBanner tone="error">{pageActionProblem}</AlertBanner>
  {:else if pageActionNotice}
    <AlertBanner tone="ok">{pageActionNotice}</AlertBanner>
  {/if}

  <SurfaceCard as="section" ariaLabelledby="next-up-heading" class="space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2
        id="next-up-heading"
        class="font-mono text-xs font-semibold uppercase tracking-wider text-fg-secondary"
      >
        Next up
      </h2>
      <span class="font-mono text-xs text-fg-muted">Times shown in {browserTimeZone}</span>
    </div>

    {#if nextUp.running.length === 0 && nextUp.next === null}
      <p class="text-sm text-fg-secondary">
        No active or upcoming slots booked. Use <span class="font-medium text-fg-primary"
          >New slot</span
        > to schedule a fuzzing or mutation window.
      </p>
    {:else}
      <div class="grid grid-cols-1 gap-3 md:grid-cols-2">
        {#each nextUp.running as activeSlot (activeSlot.publicId)}
          {@const diffTz = isDifferentTimeZone(activeSlot.scheduleTimeZone, browserTimeZone)}
          {@const activeShardLabel = formatShardLabel(activeSlot.shardIndex, activeSlot.shardCount)}
          <a
            href={jumpToSlotHref(activeSlot)}
            data-sveltekit-reset="false"
            onclick={(event) => captureTrigger(event.currentTarget)}
            class="flex min-h-11 flex-col justify-between gap-2 rounded-lg border
                   border-sky-400/50 bg-sky-500/12 p-3.5 transition-colors
                   hover:border-sky-300/75 hover:bg-sky-500/18"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span
                class="inline-flex items-center gap-2 font-mono text-xs font-semibold text-sky-200"
              >
                <span
                  aria-hidden="true"
                  class="h-2 w-2 shrink-0 animate-pulse rounded-full bg-sky-400"
                ></span>
                Running now
              </span>
              <span class="font-mono text-xs text-fg-secondary">on {activeSlot.capacityUnit}</span>
            </div>
            <p class="flex flex-wrap items-center gap-2 text-sm font-semibold text-fg-primary">
              <span>{activeSlot.projectSlug} · {batchKindLabel(activeSlot.kind)}</span>
              {#if activeShardLabel}
                <span
                  class="rounded-full border border-violet-400/40 bg-violet-500/15 px-2 py-0.5
                         font-mono text-[11px] font-medium text-violet-200"
                >
                  {activeShardLabel}
                </span>
              {/if}
            </p>
            <p class="font-mono text-xs text-fg-secondary">
              {formatDateTimeInZone(activeSlot.startsAt, browserTimeZone)} ({formatSlotTimeRange(
                activeSlot.startsAt,
                activeSlot.endsAt,
                browserTimeZone,
              )})
              {#if diffTz && activeSlot.scheduleTimeZone}
                · {formatSlotTimeRange(
                  activeSlot.startsAt,
                  activeSlot.endsAt,
                  activeSlot.scheduleTimeZone,
                )}
                {activeSlot.scheduleTimeZone}
              {/if}
            </p>
          </a>
        {/each}

        {#if nextUp.next}
          {@const upcoming = nextUp.next}
          {@const diffTz = isDifferentTimeZone(upcoming.scheduleTimeZone, browserTimeZone)}
          {@const upcomingShardLabel = formatShardLabel(upcoming.shardIndex, upcoming.shardCount)}
          <a
            href={jumpToSlotHref(upcoming)}
            data-sveltekit-reset="false"
            onclick={(event) => captureTrigger(event.currentTarget)}
            class="flex min-h-11 flex-col justify-between gap-2 rounded-lg border
                   border-amber-400/40 bg-amber-500/10 p-3.5 transition-colors
                   hover:border-amber-300/70 hover:bg-amber-500/15"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="font-mono text-xs font-semibold text-accent-hover">
                Next up · {formatCountdown(upcoming.startsAt, now.getTime())}
              </span>
              <span class="font-mono text-xs text-fg-secondary">on {upcoming.capacityUnit}</span>
            </div>
            <p class="flex flex-wrap items-center gap-2 text-sm font-semibold text-fg-primary">
              <span>{upcoming.projectSlug} · {batchKindLabel(upcoming.kind)}</span>
              {#if upcomingShardLabel}
                <span
                  class="rounded-full border border-violet-400/40 bg-violet-500/15 px-2 py-0.5
                         font-mono text-[11px] font-medium text-violet-200"
                >
                  {upcomingShardLabel}
                </span>
              {/if}
            </p>
            <p class="font-mono text-xs text-fg-secondary">
              {formatDateTimeInZone(upcoming.startsAt, browserTimeZone)} ({formatSlotTimeRange(
                upcoming.startsAt,
                upcoming.endsAt,
                browserTimeZone,
              )})
              {#if diffTz && upcoming.scheduleTimeZone}
                · {formatSlotTimeRange(
                  upcoming.startsAt,
                  upcoming.endsAt,
                  upcoming.scheduleTimeZone,
                )}
                {upcoming.scheduleTimeZone}
              {/if}
            </p>
          </a>
        {/if}
      </div>
    {/if}
  </SurfaceCard>

  {#if showBookingDrawer && bookingDrawer !== null && bookingFormMode !== null}
    <dialog
      bind:this={bookingDialog}
      aria-labelledby="booking-form-heading"
      oncancel={(event) => {
        event.preventDefault();
        void closeBookingDrawer();
      }}
      onpointerdown={(event) => {
        bookingBackdropDown = event.target === event.currentTarget;
      }}
      onclick={(event) => {
        const shouldClose = bookingBackdropDown && event.target === event.currentTarget;
        bookingBackdropDown = false;
        if (shouldClose) {
          void closeBookingDrawer();
        }
      }}
      class="fixed inset-y-0 right-0 left-auto m-0 h-dvh max-h-full w-[42rem] max-w-full flex-col
             overflow-hidden border-l border-border-default bg-surface p-0 text-fg-primary
             shadow-2xl open:flex backdrop:bg-canvas/70 backdrop:backdrop-blur-[1px]"
    >
      <div class="h-full w-full overflow-y-auto p-5 sm:p-6">
        <SlotBookingForm
          mode={bookingFormMode}
          projects={data.projects}
          workers={data.workers}
          existingSlots={data.slots}
          {browserTimeZone}
          {now}
          serverProblem={formProblem}
          initialValues={formInitialValues}
          resetKey={String(bookingDrawer.resetId)}
          onClose={() => void closeBookingDrawer()}
          onSuccess={(info) => void handleBookingSuccess(info)}
        />
      </div>
    </dialog>
  {/if}

  {#if showDetailDrawer && selectedSlotDetail}
    <dialog
      bind:this={detailDialog}
      aria-labelledby="slot-detail-heading"
      oncancel={handleDetailDialogCancel}
      onpointerdown={(event) => {
        detailBackdropDown = event.target === event.currentTarget;
      }}
      onclick={(event) => {
        const shouldClose = detailBackdropDown && event.target === event.currentTarget;
        detailBackdropDown = false;
        if (shouldClose) {
          void closeDetailDrawer();
        }
      }}
      class="fixed inset-y-0 right-0 left-auto m-0 h-dvh max-h-full w-[42rem] max-w-full flex-col
             overflow-hidden border-l border-border-default bg-surface p-0 text-fg-primary
             shadow-2xl open:flex backdrop:bg-canvas/70 backdrop:backdrop-blur-[1px]"
    >
      <div class="h-full w-full overflow-y-auto p-5 sm:p-6">
        <SlotDetailPanel
          bind:this={detailPanel}
          bind:confirmingCancel={detailConfirmingCancel}
          detail={selectedSlotDetail}
          projects={data.projects}
          {browserTimeZone}
          {now}
          closeHref={buildScheduleUrl({ slot: null })}
          onClose={() => void closeDetailDrawer()}
          onEditSchedule={(schedule) => openEditSchedule(schedule)}
          onEditSlot={(slot) => openEditSlot(slot)}
          onActionCompleted={() => void invalidate("app:schedule")}
        />
      </div>
    </dialog>
  {/if}

  <section aria-labelledby="week-view-heading" class="space-y-4">
    <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
      <div class="space-y-1">
        <h2 id="week-view-heading" class="text-lg font-semibold tracking-tight text-fg-primary">
          {formatWeekRangeLabel(data.weekStart)}
        </h2>
        <div class="flex flex-wrap items-center gap-x-3 gap-y-1.5">
          {#each LEGEND_STATES as state (state)}
            {@const visual = SLOT_STATE_VISUALS[state]}
            <span class="inline-flex items-center gap-1.5 font-mono text-[11px] text-fg-secondary">
              <span aria-hidden="true" class={["h-2 w-2 rounded-full", visual.dotClass]}></span>
              {visual.label}
            </span>
          {/each}
        </div>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        {#if machineChoices.length > 0 || data.machineFilter !== null}
          <div class="flex flex-wrap items-center gap-2">
            <label class="inline-flex items-center gap-2 text-xs text-fg-secondary">
              <span class="sr-only">Filter by machine</span>
              <select
                aria-label="Filter by machine"
                value={data.machineFilter ?? ""}
                onchange={(event) => {
                  const value = event.currentTarget.value;
                  void goto(buildScheduleUrl({ machine: value || null }), {
                    reset: false,
                  });
                }}
                class="min-h-9 rounded-control border border-border-default bg-surface-elevated
                       px-2.5 text-xs text-fg-primary"
              >
                <option value="">All machines</option>
                {#each machineChoices as choice (choice.name)}
                  <option value={choice.name}>{formatWorkerOptionLabel(choice)}</option>
                {/each}
              </select>
            </label>
            {#if selectedFilterBadges.length > 0}
              <div class="flex flex-wrap items-center gap-1.5" aria-label="Selected machine status">
                {#each selectedFilterBadges as chip (chip.label)}
                  <StatusBadge tone={chip.tone} label={chip.label} size="sm" live={false} />
                {/each}
              </div>
            {/if}
          </div>
        {/if}

        <nav aria-label="Week navigation" class="inline-flex items-center gap-1.5">
          <a
            href={buildScheduleUrl({ week: addDaysToDateKey(data.weekStart, -7) })}
            data-sveltekit-reset="false"
            aria-label="Previous week"
            class="inline-flex min-h-9 items-center rounded-control border border-border-default
                   bg-surface-elevated px-3 text-xs font-medium text-fg-primary transition-colors
                   hover:border-border-strong"
          >
            ← Prev
          </a>
          <a
            href={buildScheduleUrl({ week: todayWeekStart })}
            data-sveltekit-reset="false"
            class="inline-flex min-h-9 items-center rounded-control border border-border-default
                   bg-surface-elevated px-3 text-xs font-medium text-fg-primary transition-colors
                   hover:border-border-strong"
          >
            This week
          </a>
          <a
            href={buildScheduleUrl({ week: addDaysToDateKey(data.weekStart, 7) })}
            data-sveltekit-reset="false"
            aria-label="Next week"
            class="inline-flex min-h-9 items-center rounded-control border border-border-default
                   bg-surface-elevated px-3 text-xs font-medium text-fg-primary transition-colors
                   hover:border-border-strong"
          >
            Next →
          </a>
        </nav>
      </div>
    </div>

    <WeekCalendar
      slots={filteredSlots}
      weekStart={data.weekStart}
      {browserTimeZone}
      {now}
      selectedSlotId={data.selectedSlotId}
      {slotHref}
      onSelectOpenSlot={openGridBooking}
      onSelectSlot={captureTrigger}
    />
  </section>

  <section aria-labelledby="recurring-schedules-heading" class="space-y-3">
    <div id="recurring-schedules-heading">
      <SectionHeading title="Recurring schedules" />
    </div>

    {#if data.schedules.length === 0}
      <SurfaceCard as="div">
        <p class="text-sm text-fg-secondary">
          No recurring schedules yet. Click <span class="font-medium text-fg-primary">New slot</span
          > to book a nightly or weekly fuzzing or mutation schedule.
        </p>
      </SurfaceCard>
    {:else}
      <DataTable caption="Recurring fuzzing and mutation schedules" columns={scheduleColumns}>
        {#each data.schedules as schedule (schedule.publicId)}
          {@const browserWindow = formatScheduleStartInBrowser(schedule)}
          {@const busy = togglingScheduleId === schedule.publicId}
          <tr>
            <td class="px-4 py-3 font-medium text-fg-primary">{schedule.projectSlug}</td>
            <td class="px-4 py-3 font-mono text-xs uppercase text-fg-secondary">
              {schedule.kind}
            </td>
            <td class="px-4 py-3">
              {#if schedule.shardCoverage}
                <ShardCoverageBar coverage={schedule.shardCoverage} compact />
              {:else}
                <span class="font-mono text-xs text-fg-muted">—</span>
              {/if}
            </td>
            <td class="px-4 py-3 text-xs text-fg-primary">
              {formatDaysOfWeekSummary(schedule.daysOfWeek)}
            </td>
            <td class="px-4 py-3 font-mono text-xs text-fg-primary">
              <div>{formatMinuteOfDay(schedule.startMinuteOfDay)} {schedule.timeZone}</div>
              {#if browserWindow}
                <div class="text-[11px] text-fg-secondary">
                  {browserWindow} ({browserTimeZone})
                </div>
              {/if}
            </td>
            <td class="px-4 py-3 font-mono text-xs text-fg-secondary">
              {formatSliceDuration(schedule.durationSeconds)}
            </td>
            <td class="px-4 py-3 font-mono text-xs text-fg-secondary">
              {schedule.capacityUnit}
            </td>
            <td class="px-4 py-3">
              <StatusBadge
                tone={schedule.enabled ? "ok" : "neutral"}
                label={schedule.enabled ? "Active" : "Paused"}
                live={false}
                size="sm"
              />
            </td>
            <td class="px-4 py-3 text-right">
              <div class="inline-flex flex-wrap items-center justify-end gap-2">
                <button
                  type="button"
                  onclick={(event) => openEditSchedule(schedule, event.currentTarget)}
                  aria-label={`Edit schedule for ${schedule.projectSlug} ${schedule.kind}`}
                  class="inline-flex min-h-9 items-center rounded-control border
                         border-border-default bg-surface-elevated px-2.5 text-xs font-medium
                         text-fg-primary transition-colors hover:border-border-strong"
                >
                  Edit
                </button>
                <form
                  method="POST"
                  action="?/setScheduleEnabled"
                  use:enhance={() => {
                    togglingScheduleId = schedule.publicId;
                    return async ({ update }) => {
                      try {
                        await update();
                      } finally {
                        togglingScheduleId = null;
                      }
                    };
                  }}
                >
                  <input type="hidden" name="schedulePublicId" value={schedule.publicId} />
                  <input type="hidden" name="enabled" value={schedule.enabled ? "false" : "true"} />
                  <button
                    type="submit"
                    disabled={busy}
                    aria-label={schedule.enabled
                      ? `Pause schedule for ${schedule.projectSlug} ${schedule.kind}`
                      : `Resume schedule for ${schedule.projectSlug} ${schedule.kind}`}
                    class="inline-flex min-h-9 items-center rounded-control border
                           border-border-default bg-surface-elevated px-2.5 text-xs font-medium
                           text-fg-primary transition-colors hover:border-border-strong
                           disabled:opacity-60"
                  >
                    {#if busy}
                      {schedule.enabled ? "Pausing…" : "Resuming…"}
                    {:else}
                      {schedule.enabled ? "Pause" : "Resume"}
                    {/if}
                  </button>
                </form>
              </div>
            </td>
          </tr>
        {/each}
      </DataTable>
    {/if}
  </section>
</div>
