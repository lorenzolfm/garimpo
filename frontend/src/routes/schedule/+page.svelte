<script lang="ts">
  import { enhance } from "$app/forms";
  import { goto, invalidate } from "$app/navigation";
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import ShardCoverageBar from "$lib/components/ShardCoverageBar.svelte";
  import Timestamp from "$lib/components/Timestamp.svelte";
  import type {
    BookingFormMode,
    BookingFormValues,
    BookingSuccessInfo,
  } from "$lib/components/schedule/SlotBookingForm.svelte";
  import WeekCalendar from "$lib/components/schedule/WeekCalendar.svelte";
  import { assertNever } from "$lib/invariant";
  import { createLazyComponentController, type LazyComponentState } from "$lib/lazy-component";
  import {
    ssrScheduleDrawers,
    type PreloadedScheduleDrawer,
    type SlotBookingFormComponent,
    type SlotDetailPanelComponent,
  } from "$lib/schedule-ssr-drawers";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import LiveRefreshControl from "$lib/components/ui/LiveRefreshControl.svelte";
  import PageHeader from "$lib/components/ui/PageHeader.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import SegmentedToggle from "$lib/components/ui/SegmentedToggle.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { runStateLabel, runTriggerLabel } from "$lib/labels";
  import { createLivePoll } from "$lib/live-poll.svelte";
  import { stateTone } from "$lib/runs";
  import {
    SLOT_STATE_VISUALS,
    addDaysToDateKey,
    batchKindLabel,
    buildGridBookingPrefill,
    buildMachineChoices,
    buildProjectChoices,
    checkScheduleItemFitsBatchLane,
    ciScheduleReadinessLabel,
    ciScheduleReadinessTone,
    filterCiSchedulesByProject,
    filterIdleRuns,
    filterScheduleItems,
    filtersForBooking,
    findWorkerByName,
    formatCountdown,
    formatDateTimeInZone,
    formatDaysOfWeekSummary,
    formatMinuteOfDay,
    formatScheduleWindowInTimeZone,
    formatShardLabel,
    formatSliceDuration,
    formatSlotTimeRange,
    formatWeekRangeLabel,
    formatWorkerOptionLabel,
    hasActiveScheduleFilters,
    hasCiScheduleRunsInWeek,
    isActiveIdleRun,
    isDifferentTimeZone,
    isValidIanaTimeZone,
    localDateKey,
    resolveNextUp,
    scheduleToggleControl,
    shouldShowEmptySlotsBanner,
    startOfWeekDateKey,
    workerMetadataBadges,
    type BatchKindName,
    type ScheduleFilters,
    type GridBookingPrefill,
    type ScheduleView,
    type SlotView,
  } from "$lib/schedule";
  import { buildSlotBatchLaneChecks, hasExceedingScheduledSlotInWeek } from "$lib/week-calendar";
  import type { ActionData, PageData } from "./$types";

  const REFRESH_MS = 5_000;
  const CLOCK_TICK_MS = 1_000;

  const scheduleColumns: DataTableColumns = [
    { label: "Project" },
    { label: "Shards" },
    { label: "Schedule" },
    { label: "Machine" },
    { label: "Last run" },
    { label: "Status" },
    { label: "Actions", align: "right" },
  ];

  const ciScheduleColumns: DataTableColumns = [
    { label: "Project" },
    { label: "Name" },
    { label: "Cron" },
    { label: "Branch" },
    { label: "Time zone" },
    { label: "Next run" },
    { label: "Last fired" },
    { label: "Readiness" },
    { label: "Runs", align: "right" },
  ];

  const idleRunColumns: DataTableColumns = [
    { label: "Run" },
    { label: "Project" },
    { label: "Status" },
    { label: "Started" },
    { label: "Finished", align: "right" },
  ];

  let { data, form = null }: { data: PageData; form?: ActionData } = $props();

  let browserTimeZone = $state("UTC");
  let now = $state(untrack(() => new Date(data.loadedAt)));
  let togglingScheduleId = $state<string | null>(null);
  let expandedFailures = $state<Record<string, boolean>>({});
  let dismissedFeedback = $state(false);
  let bookingNotice = $state<string | null>(null);

  function toggleFailureReason(schedulePublicId: string) {
    expandedFailures[schedulePublicId] = !expandedFailures[schedulePublicId];
  }

  type NewBookingPrefill =
    | { kind: "none" }
    | { kind: "grid"; values: GridBookingPrefill }
    | { kind: "query"; projectPublicId: string | null; batchKind: BatchKindName | null };

  type BookingDrawerState =
    | { kind: "new"; prefill: NewBookingPrefill; resetId: number }
    | { kind: "edit-schedule"; schedule: ScheduleView; resetId: number }
    | { kind: "edit-slot"; slot: SlotView; resetId: number };

  type SlotDetailPanelHandle = ReturnType<SlotDetailPanelComponent>;

  let newSlotButton = $state<HTMLButtonElement | undefined>(undefined);
  let bookingDialog = $state<HTMLDialogElement | undefined>(undefined);
  let detailDialog = $state<HTMLDialogElement | undefined>(undefined);
  let detailPanel = $state<SlotDetailPanelHandle | undefined>(undefined);
  let detailConfirmingCancel = $state(false);
  let lastTriggerElement: HTMLElement | null = null;
  let bookingBackdropDown = false;
  let detailBackdropDown = false;
  let nextBookingResetId = 0;

  function allocateBookingResetId(): number {
    nextBookingResetId += 1;
    return nextBookingResetId;
  }

  function isBookingFormAction(action: string): action is "book" | "updateSchedule" | "updateSlot" {
    return action === "book" || action === "updateSchedule" || action === "updateSlot";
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

  const KIND_FILTER_OPTIONS = [
    { value: "all", label: "All" },
    { value: "fuzz", label: "Fuzz" },
    { value: "mutation", label: "Mutation" },
  ] as const;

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

  const poll = createLivePoll({
    intervalMs: REFRESH_MS,
    refresh: async () => {
      await invalidate("app:schedule");
      now = new Date();
    },
    errorMessage: "Schedule refresh failed:",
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

  function createReactiveLazyComponent<T>(
    label: string,
    load: () => Promise<{ readonly default: T }>,
    initial: T | null = null,
  ) {
    const controller = createLazyComponentController<T>({
      label,
      load,
      initial,
      onStateChange: (next) => {
        state = next;
      },
    });
    let state = $state.raw<LazyComponentState<T>>(controller.getState());

    return {
      get state() {
        return state;
      },
      ensure: controller.ensure,
      retry: controller.retry,
      resetFailed: controller.resetFailed,
      seed: controller.seed,
      dispose: controller.dispose,
    };
  }

  function resolveInitialDrawers(preloaded: PreloadedScheduleDrawer | undefined): {
    readonly bookingForm: SlotBookingFormComponent | null;
    readonly detailPanel: SlotDetailPanelComponent | null;
  } {
    if (preloaded === undefined) {
      return ssrScheduleDrawers;
    }
    switch (preloaded.kind) {
      case "none":
        return { bookingForm: null, detailPanel: null };
      case "booking-form":
        return { bookingForm: preloaded.component, detailPanel: null };
      case "detail-panel":
        return { bookingForm: null, detailPanel: preloaded.component };
      default:
        assertNever(preloaded, "PreloadedScheduleDrawer");
    }
  }

  const initialDrawers = untrack(() => resolveInitialDrawers(data.preloadedDrawer));
  const initialBookingForm = untrack(() => {
    if (initialDrawers.bookingForm !== null) {
      return initialDrawers.bookingForm;
    }
    if (
      import.meta.env.SSR &&
      bookingDrawer !== null &&
      form !== null &&
      !("ok" in form) &&
      isBookingFormAction(form.action)
    ) {
      return ssrScheduleDrawers.bookingForm;
    }
    return null;
  });
  const bookingFormLoader = createReactiveLazyComponent(
    "booking form",
    () => import("$lib/components/schedule/SlotBookingForm.svelte"),
    initialBookingForm,
  );
  const detailPanelLoader = createReactiveLazyComponent(
    "slot detail panel",
    () => import("$lib/components/schedule/SlotDetailPanel.svelte"),
    initialDrawers.detailPanel,
  );

  onDestroy(() => {
    bookingFormLoader.dispose();
    detailPanelLoader.dispose();
  });

  $effect.pre(() => {
    const preloaded = data.preloadedDrawer;
    if (preloaded === undefined) {
      return;
    }
    switch (preloaded.kind) {
      case "none":
        return;
      case "booking-form":
        bookingFormLoader.seed(preloaded.component);
        return;
      case "detail-panel":
        detailPanelLoader.seed(preloaded.component);
        return;
      default:
        assertNever(preloaded, "PreloadedScheduleDrawer");
    }
  });

  $effect(() => {
    if (showBookingDrawer) {
      bookingFormLoader.ensure();
    } else {
      bookingFormLoader.resetFailed();
    }
  });

  $effect(() => {
    if (showDetailDrawer) {
      detailPanelLoader.ensure();
    } else {
      detailPanelLoader.resetFailed();
    }
  });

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
    }
    return () => {
      if (dialog.open) {
        dialog.close();
      }
    };
  });

  $effect(() => {
    const dialog = bookingDialog;
    const resetId = bookingDrawer?.resetId ?? null;
    const loaderKind = bookingFormLoader.state.kind;
    if (!dialog || resetId === null) {
      return;
    }
    if (loaderKind !== "idle") {
      dialog.querySelector<HTMLElement>("#booking-form-heading")?.focus();
    }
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
    const loaderKind = detailPanelLoader.state.kind;
    if (!dialog || currentSlotId === null) {
      return;
    }
    if (loaderKind !== "idle") {
      dialog.querySelector<HTMLElement>("#slot-detail-heading")?.focus();
    }
  });

  const hasActiveSlot = $derived(
    selectedSlotDetail?.slot.status === "active" ||
      data.slots.some((slot) => slot.status === "active") ||
      (data.idleRuns ?? []).some((run) => isActiveIdleRun(run)),
  );

  $effect(() => {
    const intervalMs = hasActiveSlot ? CLOCK_TICK_MS : 30_000;
    const timer = setInterval(() => {
      now = new Date();
    }, intervalMs);
    return () => clearInterval(timer);
  });

  const activeFilters = $derived({
    machine: data.machineFilter ?? null,
    project: data.projectFilter ?? null,
    kind: data.kindFilter ?? null,
  });
  const hasActiveFilters = $derived(hasActiveScheduleFilters(activeFilters));

  const activeFilterSummary = $derived.by(() => {
    const parts: string[] = [];
    if (activeFilters.machine) {
      parts.push(activeFilters.machine);
    }
    if (activeFilters.project) {
      parts.push(activeFilters.project);
    }
    if (activeFilters.kind) {
      parts.push(batchKindLabel(activeFilters.kind));
    }
    return parts.join(" · ");
  });

  const machineChoices = $derived.by(() =>
    buildMachineChoices(
      data.workers,
      [
        ...data.slots.map((slot) => slot.capacityUnit),
        ...data.schedules.map((schedule) => schedule.capacityUnit),
        ...(activeFilters.machine ? [activeFilters.machine] : []),
      ],
      { sort: true },
    ),
  );

  const ciSchedules = $derived(data.ciSchedules);
  const ciSchedulesProblem = $derived(data.ciSchedulesProblem);
  const idleRuns = $derived(data.idleRuns ?? []);
  const idleRunsProblem = $derived(data.idleRunsProblem ?? null);

  const activeIdleFilterSummary = $derived.by(() => {
    const parts: string[] = [];
    if (activeFilters.project) {
      parts.push(activeFilters.project);
    }
    if (activeFilters.kind) {
      parts.push(batchKindLabel(activeFilters.kind));
    }
    return parts.join(" · ");
  });
  const hasActiveIdleFilters = $derived(activeIdleFilterSummary.length > 0);

  const projectChoices = $derived.by(() =>
    buildProjectChoices(data.projects, [
      ...data.slots.map((slot) => slot.projectSlug),
      ...data.schedules.map((schedule) => schedule.projectSlug),
      ...ciSchedules.map((schedule) => schedule.projectSlug),
      ...data.ciScheduleRuns.map((schedule) => schedule.projectSlug),
      ...idleRuns.flatMap((run) => (run.projectSlug === null ? [] : [run.projectSlug])),
      ...(activeFilters.project ? [activeFilters.project] : []),
    ]),
  );

  const selectedFilterWorker = $derived(findWorkerByName(data.workers, activeFilters.machine));
  const selectedFilterBadges = $derived(
    activeFilters.machine ? workerMetadataBadges(selectedFilterWorker) : [],
  );

  const filteredSlots = $derived(filterScheduleItems(data.slots, activeFilters));
  const filteredSchedules = $derived(filterScheduleItems(data.schedules, activeFilters));
  const filteredCiSchedules = $derived(
    filterCiSchedulesByProject(ciSchedules, activeFilters.project),
  );

  const filteredCiScheduleRuns = $derived(
    filterCiSchedulesByProject(data.ciScheduleRuns, activeFilters.project),
  );
  const filteredIdleRuns = $derived(filterIdleRuns(idleRuns, activeFilters));
  const activeIdleRuns = $derived(filteredIdleRuns.filter((run) => isActiveIdleRun(run)));
  const hasVisibleCiScheduleRuns = $derived(
    hasCiScheduleRunsInWeek(filteredCiScheduleRuns, data.weekStart, browserTimeZone),
  );
  const showEmptySlotsBanner = $derived(
    shouldShowEmptySlotsBanner(activeFilters, filteredSlots.length, hasVisibleCiScheduleRuns),
  );

  const nextUp = $derived(resolveNextUp(filteredSlots, now.getTime()));
  const slotBatchLaneChecks = $derived(
    buildSlotBatchLaneChecks(filteredSlots, data.workers, data.projects),
  );
  const hasExceedingScheduledSlot = $derived(
    hasExceedingScheduledSlotInWeek(
      filteredSlots,
      slotBatchLaneChecks,
      data.weekStart,
      browserTimeZone,
    ),
  );
  const todayWeekStart = $derived(startOfWeekDateKey(localDateKey(now, browserTimeZone)));

  function buildScheduleUrl(
    next: ScheduleFilters & {
      week?: string;
      slot?: string | null;
    },
  ): string {
    const params = new URLSearchParams();
    const week = next.week ?? data.weekStart;
    const slot = "slot" in next ? next.slot : data.selectedSlotId;
    const machine = "machine" in next ? next.machine : activeFilters.machine;
    const project = "project" in next ? next.project : activeFilters.project;
    const kind = "kind" in next ? next.kind : activeFilters.kind;
    if (week) {
      params.set("week", week);
    }
    if (slot) {
      params.set("slot", slot);
    }
    if (machine) {
      params.set("machine", machine);
    }
    if (project) {
      params.set("project", project);
    }
    if (kind) {
      params.set("kind", kind);
    }
    if (project || kind) {
      params.set("book", "0");
    }
    const query = params.toString();
    return query.length > 0 ? `/schedule?${query}` : "/schedule";
  }

  function applyFilterNavigation(next: ScheduleFilters) {
    void goto(buildScheduleUrl(next), { reset: false });
  }

  function clearFilters() {
    applyFilterNavigation({ machine: null, project: null, kind: null });
  }

  function slotHref(slotPublicId: string): string {
    return buildScheduleUrl({ slot: slotPublicId });
  }

  function jumpToSlotHref(slot: SlotView): string {
    const slotWeek = startOfWeekDateKey(localDateKey(new Date(slot.startsAt), browserTimeZone));
    return buildScheduleUrl({ week: slotWeek, slot: slot.publicId });
  }

  const formProblem = $derived.by(() => {
    if (!form || "ok" in form || dismissedFeedback) {
      return null;
    }
    if (isBookingFormAction(form.action)) {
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
    if (isBookingFormAction(form.action)) {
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
    bookingFormLoader.resetFailed();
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
    if (detailConfirmingCancel && detailPanel !== undefined) {
      void detailPanel.dismissCancelConfirmation();
      return;
    }
    void closeDetailDrawer();
  }

  async function handleBookingSuccess(info: BookingSuccessInfo) {
    const hadQueryPrefill = data.queryPrefill.openBooking;
    bookingDrawer = null;
    dismissedFeedback = false;
    bookingNotice = info.summary;
    const nextFilters = filtersForBooking(activeFilters, info.booking);
    const filtersChanged =
      nextFilters.machine !== activeFilters.machine ||
      nextFilters.project !== activeFilters.project ||
      nextFilters.kind !== activeFilters.kind;
    if (info.slotPublicId) {
      const targetWeek = info.slotStartsAt
        ? startOfWeekDateKey(localDateKey(new Date(info.slotStartsAt), browserTimeZone))
        : data.weekStart;
      await goto(buildScheduleUrl({ week: targetWeek, slot: info.slotPublicId, ...nextFilters }), {
        reset: false,
      });
    } else if (filtersChanged || hadQueryPrefill) {
      const target = takeLastTrigger();
      await goto(buildScheduleUrl(nextFilters), {
        replaceState: hadQueryPrefill && !filtersChanged,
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
          paused={poll.paused}
          status={poll.status}
          refreshing={poll.refreshing}
          onToggle={poll.togglePause}
          onRefresh={() => void poll.refresh()}
        />
        <Button
          bind:element={newSlotButton}
          variant="primary"
          size="sm"
          aria-expanded={bookingDrawer?.kind === "new"}
          aria-haspopup="dialog"
          onclick={(event: MouseEvent & { currentTarget: HTMLButtonElement }) =>
            bookingDrawer?.kind === "new"
              ? void closeBookingDrawer()
              : openNewBooking(event.currentTarget)}
          class="min-h-10 px-4"
        >
          {bookingDrawer?.kind === "new" ? "Close form" : "New slot"}
        </Button>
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

    {#if nextUp.running.length === 0 && nextUp.next === null && activeIdleRuns.length === 0}
      {#if hasActiveFilters}
        <div class="flex flex-wrap items-center justify-between gap-3">
          <p class="text-sm text-fg-secondary">
            No active or upcoming slots match the current filters ({activeFilterSummary}).
          </p>
          <Button variant="secondary" size="sm" onclick={clearFilters}>Clear filters</Button>
        </div>
      {:else}
        <p class="text-sm text-fg-secondary">
          No active or upcoming slots booked. Use <span class="font-medium text-fg-primary"
            >New slot</span
          > to schedule a fuzzing or mutation window.
        </p>
      {/if}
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
                   border-status-info-dot bg-status-info-bg p-3.5 transition-colors
                   hover:border-status-info-text"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span
                class="inline-flex items-center gap-2 font-mono text-xs font-semibold
                       text-status-info-text"
              >
                <span
                  aria-hidden="true"
                  class="h-2 w-2 shrink-0 animate-pulse rounded-full bg-status-info-dot"
                ></span>
                Running now
              </span>
              <span class="font-mono text-xs text-fg-secondary">on {activeSlot.capacityUnit}</span>
            </div>
            <p class="flex flex-wrap items-center gap-2 text-sm font-semibold text-fg-primary">
              <span>{activeSlot.projectSlug} · {batchKindLabel(activeSlot.kind)}</span>
              {#if activeShardLabel}
                <span
                  class="rounded-full border border-category-border bg-category-bg px-2 py-0.5
                         font-mono text-[11px] font-medium text-category-text"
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
          {@const upcomingLaneCheck = slotBatchLaneChecks.get(upcoming.publicId)}
          {@const upcomingExceedsLane = upcomingLaneCheck !== undefined && !upcomingLaneCheck.ok}
          <a
            href={jumpToSlotHref(upcoming)}
            data-sveltekit-reset="false"
            onclick={(event) => captureTrigger(event.currentTarget)}
            class={[
              "flex min-h-11 flex-col justify-between gap-2 rounded-lg border p-3.5",
              "transition-colors",
              upcomingExceedsLane
                ? "border-status-error-dot bg-status-error-bg hover:border-status-error-text"
                : "border-status-warning-dot bg-status-warning-bg hover:border-status-warning-text",
            ]}
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-2">
                <span
                  class={[
                    "font-mono text-xs font-semibold",
                    upcomingExceedsLane ? "text-status-error-text" : "text-status-warning-text",
                  ]}
                >
                  Next up · {formatCountdown(upcoming.startsAt, now.getTime())}
                </span>
                {#if upcomingExceedsLane}
                  <StatusBadge tone="error" label="Exceeds lane" size="sm" live={false} />
                {/if}
              </div>
              <span class="font-mono text-xs text-fg-secondary">on {upcoming.capacityUnit}</span>
            </div>
            <p class="flex flex-wrap items-center gap-2 text-sm font-semibold text-fg-primary">
              <span>{upcoming.projectSlug} · {batchKindLabel(upcoming.kind)}</span>
              {#if upcomingShardLabel}
                <span
                  class="rounded-full border border-category-border bg-category-bg px-2 py-0.5
                         font-mono text-[11px] font-medium text-category-text"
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
            {#if upcomingLaneCheck && !upcomingLaneCheck.ok}
              <p
                class="truncate border-t border-status-error-border pt-2 font-mono text-xs
                       text-status-error-text"
                title={upcomingLaneCheck.message}
              >
                {upcomingLaneCheck.message}
              </p>
            {/if}
          </a>
        {/if}

        {#each activeIdleRuns as idleRun (idleRun.id)}
          <a
            href={`/runs/${idleRun.id}`}
            class="flex min-h-11 flex-col justify-between gap-2 rounded-lg border border-dashed
                   border-border-control bg-surface-subtle p-3.5 transition-colors
                   hover:border-fg-secondary"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-2">
                <StatusBadge
                  tone="neutral"
                  label={runTriggerLabel(idleRun.trigger)}
                  size="sm"
                  live={false}
                />
                <StatusBadge
                  tone={stateTone(idleRun.state)}
                  label={runStateLabel(idleRun.state)}
                  size="sm"
                  live={idleRun.state === "running"}
                />
              </div>
              <span class="font-mono text-xs text-fg-secondary">#{idleRun.id}</span>
            </div>
            <p class="flex flex-wrap items-center gap-2 text-sm font-semibold text-fg-primary">
              <span>{idleRun.projectSlug ?? `#${idleRun.projectId}`} · Fuzzing</span>
            </p>
            <p class="font-mono text-xs text-fg-secondary">
              Started <Timestamp iso={idleRun.startedAt ?? idleRun.createdAt} /> · preemptible
            </p>
          </a>
        {/each}
      </div>
    {/if}
  </SurfaceCard>

  {#snippet lazyDrawerFallback(options: {
    headingId: string;
    label: string;
    status: "loading" | "failed";
    onRetry: () => void;
    onClose: () => void;
  })}
    <SurfaceCard as="section" ariaLabelledby={options.headingId} class="space-y-4">
      <div class="flex items-start justify-between gap-3">
        <h2 id={options.headingId} tabindex="-1" class="text-base font-semibold text-fg-primary">
          {options.status === "failed"
            ? `Could not load ${options.label}`
            : `Loading ${options.label}…`}
        </h2>
        <Button
          type="button"
          variant="secondary"
          size="sm"
          aria-label={`Close ${options.label}`}
          onclick={options.onClose}
        >
          <span aria-hidden="true" class="text-base leading-none">×</span>
        </Button>
      </div>
      {#if options.status === "failed"}
        <AlertBanner tone="error">
          <p>The {options.label} failed to load. Check your connection and try again.</p>
        </AlertBanner>
        <div class="flex items-center justify-end gap-2">
          <Button type="button" size="sm" variant="secondary" onclick={options.onClose}>
            Close
          </Button>
          <Button type="button" size="sm" variant="primary" onclick={options.onRetry}>Retry</Button>
        </div>
      {:else}
        <p role="status" class="text-sm text-fg-secondary">
          Loading {options.label}…
        </p>
      {/if}
    </SurfaceCard>
  {/snippet}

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
        {#if bookingFormLoader.state.kind === "loaded"}
          {@const SlotBookingFormView = bookingFormLoader.state.component}
          <SlotBookingFormView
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
        {:else}
          {@render lazyDrawerFallback({
            headingId: "booking-form-heading",
            label: "booking form",
            status: bookingFormLoader.state.kind === "failed" ? "failed" : "loading",
            onRetry: bookingFormLoader.retry,
            onClose: () => void closeBookingDrawer(),
          })}
        {/if}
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
        {#if detailPanelLoader.state.kind === "loaded"}
          {@const SlotDetailPanelView = detailPanelLoader.state.component}
          <SlotDetailPanelView
            bind:this={detailPanel}
            bind:confirmingCancel={detailConfirmingCancel}
            detail={selectedSlotDetail}
            projects={data.projects}
            workers={data.workers}
            {browserTimeZone}
            {now}
            closeHref={buildScheduleUrl({ slot: null })}
            onClose={() => void closeDetailDrawer()}
            onEditSchedule={(schedule) => openEditSchedule(schedule)}
            onEditSlot={(slot) => openEditSlot(slot)}
            onActionCompleted={() => void invalidate("app:schedule")}
          />
        {:else}
          {@render lazyDrawerFallback({
            headingId: "slot-detail-heading",
            label: "slot detail panel",
            status: detailPanelLoader.state.kind === "failed" ? "failed" : "loading",
            onRetry: detailPanelLoader.retry,
            onClose: () => void closeDetailDrawer(),
          })}
        {/if}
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
          {#each Object.entries(SLOT_STATE_VISUALS) as [state, visual] (state)}
            <span class="inline-flex items-center gap-1.5 font-mono text-[11px] text-fg-secondary">
              <span aria-hidden="true" class={["h-2 w-2 rounded-full", visual.dotClass]}></span>
              {visual.label}
            </span>
          {/each}
          {#if hasExceedingScheduledSlot}
            <span class="inline-flex items-center gap-1.5 font-mono text-[11px] text-fg-secondary">
              <span aria-hidden="true" class="h-2 w-2 rounded-full bg-status-error-dot"></span>
              Exceeds lane
            </span>
          {/if}
          {#if filteredCiScheduleRuns.length > 0}
            <span class="inline-flex items-center gap-1.5 font-mono text-[11px] text-fg-secondary">
              <span aria-hidden="true" class="w-3.5 border-t border-dashed border-category-dot"
              ></span>
              CI schedule, reserves no machine
            </span>
          {/if}
        </div>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        {#if machineChoices.length > 0 || activeFilters.machine !== null}
          <div class="flex flex-wrap items-center gap-2">
            <label class="inline-flex items-center gap-2 text-xs text-fg-secondary">
              <span class="sr-only">Filter by machine</span>
              <SelectInput
                size="sm"
                aria-label="Filter by machine"
                value={activeFilters.machine ?? ""}
                onchange={(event) => {
                  const value = event.currentTarget.value;
                  applyFilterNavigation({ machine: value || null });
                }}
                class="min-h-9 w-auto bg-surface-elevated"
              >
                <option value="">All machines</option>
                {#each machineChoices as choice (choice.name)}
                  <option value={choice.name}>{formatWorkerOptionLabel(choice)}</option>
                {/each}
              </SelectInput>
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

        {#if projectChoices.length > 0 || activeFilters.project !== null}
          <label class="inline-flex items-center gap-2 text-xs text-fg-secondary">
            <span class="sr-only">Filter by project</span>
            <SelectInput
              size="sm"
              aria-label="Filter by project"
              value={activeFilters.project ?? ""}
              onchange={(event) => {
                const value = event.currentTarget.value;
                applyFilterNavigation({ project: value || null });
              }}
              class="min-h-9 w-auto bg-surface-elevated"
            >
              <option value="">All projects</option>
              {#each projectChoices as slug (slug)}
                <option value={slug}>{slug}</option>
              {/each}
            </SelectInput>
          </label>
        {/if}

        <SegmentedToggle
          label="Filter by kind"
          hideLabel
          options={KIND_FILTER_OPTIONS}
          value={activeFilters.kind ?? "all"}
          onchange={(nextKind) => {
            applyFilterNavigation({ kind: nextKind === "all" ? null : nextKind });
          }}
        />

        {#if hasActiveFilters}
          <Button variant="secondary" size="sm" onclick={clearFilters} class="min-h-9">
            Clear filters
          </Button>
        {/if}

        <nav aria-label="Week navigation" class="inline-flex items-center gap-1.5">
          <a
            href={buildScheduleUrl({ week: addDaysToDateKey(data.weekStart, -7) })}
            data-sveltekit-reset="false"
            aria-label="Previous week"
            class="inline-flex min-h-9 items-center rounded-control border border-border-control
                   bg-surface-elevated px-3 text-xs font-medium text-fg-primary transition-colors
                   hover:border-fg-secondary"
          >
            ← Prev
          </a>
          <a
            href={buildScheduleUrl({ week: todayWeekStart })}
            data-sveltekit-reset="false"
            class="inline-flex min-h-9 items-center rounded-control border border-border-control
                   bg-surface-elevated px-3 text-xs font-medium text-fg-primary transition-colors
                   hover:border-fg-secondary"
          >
            This week
          </a>
          <a
            href={buildScheduleUrl({ week: addDaysToDateKey(data.weekStart, 7) })}
            data-sveltekit-reset="false"
            aria-label="Next week"
            class="inline-flex min-h-9 items-center rounded-control border border-border-control
                   bg-surface-elevated px-3 text-xs font-medium text-fg-primary transition-colors
                   hover:border-fg-secondary"
          >
            Next →
          </a>
        </nav>
      </div>
    </div>

    {#if showEmptySlotsBanner}
      <AlertBanner tone="status">
        No slots match the current filters ({activeFilterSummary}).
        {#snippet action()}
          <Button variant="secondary" size="sm" onclick={clearFilters}>Clear filters</Button>
        {/snippet}
      </AlertBanner>
    {/if}

    {#if data.ciScheduleRunsProblem}
      <AlertBanner tone="error">
        Could not load CI schedules for the calendar: {data.ciScheduleRunsProblem}
      </AlertBanner>
    {/if}

    <WeekCalendar
      slots={filteredSlots}
      ciSchedules={filteredCiSchedules}
      ciScheduleRuns={filteredCiScheduleRuns}
      weekStart={data.weekStart}
      {browserTimeZone}
      {now}
      selectedSlotId={data.selectedSlotId}
      batchLaneChecks={slotBatchLaneChecks}
      {slotHref}
      onSelectOpenSlot={openGridBooking}
      onSelectSlot={captureTrigger}
    />
  </section>

  <section aria-labelledby="recurring-schedules-heading" class="space-y-3">
    <div
      id="recurring-schedules-heading"
      class="flex flex-wrap items-baseline justify-between gap-2"
    >
      <div class="flex flex-wrap items-baseline gap-3">
        <SectionHeading title="Recurring schedules" />
        {#if hasActiveFilters}
          <span class="font-mono text-xs text-fg-secondary">
            Filtered: {activeFilterSummary}
          </span>
        {/if}
      </div>
      {#if data.schedules.length > 0}
        <span class="font-mono text-xs text-fg-muted">
          {filteredSchedules.length} of {data.schedules.length}
        </span>
      {/if}
    </div>

    {#if data.schedules.length === 0}
      <SurfaceCard as="div">
        <p class="text-sm text-fg-secondary">
          No recurring schedules yet. Click <span class="font-medium text-fg-primary">New slot</span
          > to book a nightly or weekly fuzzing or mutation schedule.
        </p>
      </SurfaceCard>
    {:else if filteredSchedules.length === 0}
      <SurfaceCard as="div" class="flex flex-wrap items-center justify-between gap-3">
        <p class="text-sm text-fg-secondary">
          No recurring schedules match the current filters ({activeFilterSummary}).
        </p>
        <Button variant="secondary" size="sm" onclick={clearFilters}>Clear filters</Button>
      </SurfaceCard>
    {:else}
      <DataTable
        caption="Recurring fuzzing and mutation schedules"
        columns={scheduleColumns}
        stickyLastColumn
      >
        {#each filteredSchedules as schedule (schedule.publicId)}
          {@const browserWindow = formatScheduleWindowInTimeZone(schedule, browserTimeZone, now)}
          {@const busy = togglingScheduleId === schedule.publicId}
          {@const isFailureExpanded = Boolean(expandedFailures[schedule.publicId])}
          {@const batchLaneCheck = checkScheduleItemFitsBatchLane(
            schedule,
            data.workers,
            data.projects,
          )}
          {@const scheduleToggle = scheduleToggleControl(schedule, batchLaneCheck)}
          <tr>
            <td class="px-4 py-3 align-top font-medium text-fg-primary">
              <div>
                <a
                  href={`/projects/${encodeURIComponent(schedule.projectSlug)}`}
                  class="font-mono text-fg-primary underline underline-offset-4 hover:decoration-2"
                >
                  {schedule.projectSlug}
                </a>
              </div>
              <div class="mt-0.5 font-mono text-[11px] uppercase text-fg-secondary">
                {schedule.kind}
              </div>
            </td>
            <td class="px-4 py-3 align-top">
              {#if schedule.shardCoverage}
                <ShardCoverageBar coverage={schedule.shardCoverage} compact />
              {:else}
                <span class="font-mono text-xs text-fg-muted">—</span>
              {/if}
            </td>
            <td class="px-4 py-3 align-top">
              <div class="text-xs text-fg-primary">
                {formatDaysOfWeekSummary(schedule.daysOfWeek)} ·
                <span class="font-mono text-fg-secondary">
                  {formatSliceDuration(schedule.durationSeconds)}
                </span>
              </div>
              <div class="mt-0.5 font-mono text-xs text-fg-primary">
                {formatMinuteOfDay(schedule.startMinuteOfDay)}
                {schedule.timeZone}
              </div>
              {#if browserWindow}
                <div class="text-[11px] text-fg-secondary">
                  {browserWindow} ({browserTimeZone})
                </div>
              {/if}
            </td>
            <td class="px-4 py-3 align-top font-mono text-xs text-fg-secondary">
              <a
                href="/machines"
                class="text-fg-primary underline underline-offset-4 hover:decoration-2"
              >
                {schedule.capacityUnit}
              </a>
            </td>
            <td class="px-4 py-3 align-top">
              {#if schedule.lastRun}
                {@const lastRun = schedule.lastRun}
                <div class="space-y-1">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <StatusBadge
                      tone={stateTone(lastRun.state)}
                      label={runStateLabel(lastRun.state)}
                      live={false}
                      size="sm"
                    />
                    <a
                      href={`/runs/${lastRun.runId}`}
                      class="font-mono text-xs text-fg-primary underline underline-offset-4
                             hover:decoration-2"
                    >
                      #{lastRun.runId}
                    </a>
                  </div>
                  {#if lastRun.failureReason}
                    <div class="space-y-1">
                      <p
                        id={`schedule-failure-${schedule.publicId}`}
                        class={[
                          "max-w-md text-xs leading-snug wrap-anywhere text-status-error-text",
                          !isFailureExpanded && "line-clamp-2",
                        ]}
                      >
                        {lastRun.failureReason}
                      </p>
                      <Button
                        type="button"
                        variant="plain"
                        aria-expanded={isFailureExpanded}
                        aria-controls={`schedule-failure-${schedule.publicId}`}
                        aria-label={isFailureExpanded
                          ? `Show less for ${schedule.projectSlug} ${schedule.kind} failure`
                          : `Show full reason for ${schedule.projectSlug} ${schedule.kind} failure`}
                        onclick={() => toggleFailureReason(schedule.publicId)}
                        class="rounded-sm font-mono text-[11px] text-fg-primary underline
                               underline-offset-2 hover:decoration-2"
                      >
                        {isFailureExpanded ? "Show less" : "Show full reason"}
                      </Button>
                    </div>
                  {/if}
                </div>
              {:else}
                <span class="font-mono text-xs text-fg-muted">—</span>
              {/if}
            </td>
            <td class="px-4 py-3 align-top">
              <div class="space-y-1">
                <div class="flex flex-wrap items-center gap-1.5">
                  <StatusBadge
                    tone={schedule.enabled ? "ok" : "neutral"}
                    label={schedule.enabled ? "Active" : "Paused"}
                    live={false}
                    size="sm"
                  />
                  {#if !batchLaneCheck.ok}
                    <StatusBadge
                      tone={schedule.enabled ? "error" : "warning"}
                      label="Exceeds lane"
                      live={false}
                      size="sm"
                    />
                  {/if}
                </div>
                {#if !batchLaneCheck.ok}
                  <p
                    class={[
                      "max-w-xs text-xs leading-snug wrap-anywhere",
                      schedule.enabled ? "text-status-error-text" : "text-status-warning-text",
                    ]}
                  >
                    {batchLaneCheck.message}
                  </p>
                {/if}
              </div>
            </td>
            <td class="px-4 py-3 align-top text-right">
              <div class="inline-flex flex-wrap items-center justify-end gap-2">
                <Button
                  variant="secondary"
                  size="sm"
                  onclick={(event: MouseEvent & { currentTarget: HTMLButtonElement }) =>
                    openEditSchedule(schedule, event.currentTarget)}
                  aria-label={`Edit schedule for ${schedule.projectSlug} ${schedule.kind}`}
                  class="min-h-9 bg-surface-elevated px-2.5"
                >
                  Edit
                </Button>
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
                  <HiddenInput name="schedulePublicId" value={schedule.publicId} />
                  <HiddenInput name="enabled" value={schedule.enabled ? "false" : "true"} />
                  <Button
                    type="submit"
                    variant="secondary"
                    size="sm"
                    disabled={busy || scheduleToggle.blocked}
                    title={scheduleToggle.title}
                    aria-label={scheduleToggle.ariaLabel}
                    class="min-h-9 bg-surface-elevated px-2.5"
                  >
                    {#if busy}
                      {schedule.enabled ? "Pausing…" : "Resuming…"}
                    {:else}
                      {schedule.enabled ? "Pause" : "Resume"}
                    {/if}
                  </Button>
                </form>
              </div>
            </td>
          </tr>
        {/each}
      </DataTable>
    {/if}
  </section>

  <section aria-labelledby="idle-runs-heading" class="space-y-3">
    <div class="flex flex-wrap items-end justify-between gap-2">
      <div class="space-y-1">
        <div class="flex flex-wrap items-baseline gap-3">
          <SectionHeading id="idle-runs-heading" title="Idle fuzzing runs" />
          {#if hasActiveIdleFilters}
            <span class="font-mono text-xs text-fg-secondary">
              Filtered: {activeIdleFilterSummary}
            </span>
          {/if}
        </div>
        <p class="text-xs text-fg-secondary">
          Opportunistic fuzzing on free batch capacity, distinct from booked slots
        </p>
      </div>
      <div class="flex flex-wrap items-center gap-3">
        {#if idleRuns.length > 0}
          <span class="font-mono text-xs tabular-nums text-fg-muted">
            {filteredIdleRuns.length} of {idleRuns.length}
          </span>
        {/if}
        <a
          href="/runs?trigger=idle"
          class="font-mono text-xs font-medium text-fg-primary underline underline-offset-2
                 hover:decoration-2"
        >
          View all idle runs
        </a>
      </div>
    </div>

    {#if idleRunsProblem}
      <AlertBanner tone="error">
        Could not load idle fuzzing runs: {idleRunsProblem}
      </AlertBanner>
    {:else if idleRuns.length === 0}
      <SurfaceCard as="div">
        <p class="text-sm text-fg-secondary">
          No idle fuzzing runs recorded yet. Eligible fuzz targets start automatically when batch
          workers have free capacity between booked slots.
        </p>
      </SurfaceCard>
    {:else if filteredIdleRuns.length === 0}
      <SurfaceCard as="div" class="flex flex-wrap items-center justify-between gap-3">
        <p class="text-sm text-fg-secondary">
          No idle fuzzing runs match the current filters ({activeIdleFilterSummary}).
        </p>
        <Button variant="secondary" size="sm" onclick={clearFilters}>Clear filters</Button>
      </SurfaceCard>
    {:else}
      <DataTable caption="Recent idle fuzzing runs" columns={idleRunColumns}>
        {#each filteredIdleRuns as run (run.id)}
          <tr class="hover:bg-surface-subtle">
            <td class="whitespace-nowrap px-4 py-3 font-mono text-xs">
              <div class="flex flex-wrap items-center gap-2">
                <a
                  href={`/runs/${run.id}`}
                  class="font-medium text-fg-primary underline underline-offset-4
                         hover:decoration-2"
                >
                  #{run.id}
                </a>
                <StatusBadge
                  tone="neutral"
                  label={runTriggerLabel(run.trigger)}
                  live={false}
                  size="sm"
                />
              </div>
            </td>
            <td class="whitespace-nowrap px-4 py-3 font-medium text-fg-primary">
              {#if run.projectSlug !== null}
                <a
                  href={`/projects/${encodeURIComponent(run.projectSlug)}`}
                  class="font-mono text-fg-primary underline underline-offset-4 hover:decoration-2"
                >
                  {run.projectSlug}
                </a>
              {:else}
                <span class="font-mono text-fg-secondary">#{run.projectId}</span>
              {/if}
            </td>
            <td class="whitespace-nowrap px-4 py-3">
              <StatusBadge
                tone={stateTone(run.state)}
                label={runStateLabel(run.state)}
                live={run.state === "running"}
                size="sm"
              />
            </td>
            <td
              class="whitespace-nowrap px-4 py-3 font-mono text-xs tabular-nums text-fg-secondary"
            >
              <Timestamp iso={run.startedAt ?? run.createdAt} />
            </td>
            <td
              class="whitespace-nowrap px-4 py-3 text-right font-mono text-xs tabular-nums
                     text-fg-secondary"
            >
              {#if run.finishedAt}
                <Timestamp iso={run.finishedAt} />
              {:else}
                <span class="text-fg-muted">—</span>
              {/if}
            </td>
          </tr>
        {/each}
      </DataTable>
    {/if}
  </section>

  <section aria-labelledby="declarative-ci-schedules-heading" class="space-y-3">
    <div class="flex flex-wrap items-end justify-between gap-2">
      <div class="space-y-1">
        <div class="flex flex-wrap items-baseline gap-3">
          <SectionHeading id="declarative-ci-schedules-heading" title="Declarative CI schedules" />
          {#if activeFilters.project}
            <span class="font-mono text-xs text-fg-secondary">
              Filtered: {activeFilters.project}
            </span>
          {/if}
        </div>
        <p class="text-xs text-fg-secondary">
          Synced read-only from <code class="font-mono text-fg-primary">garimpo.toml</code>
        </p>
      </div>
      {#if ciSchedules.length > 0}
        <span class="font-mono text-xs tabular-nums text-fg-muted">
          {filteredCiSchedules.length} of {ciSchedules.length}
        </span>
      {/if}
    </div>

    {#if ciSchedulesProblem}
      <AlertBanner tone="error">
        Could not load declarative CI schedules: {ciSchedulesProblem}
      </AlertBanner>
    {:else if ciSchedules.length === 0}
      <SurfaceCard as="div">
        <p class="text-sm text-fg-secondary">
          No declarative CI schedules synced yet. Add
          <code class="font-mono text-fg-primary">[[triggers.schedules]]</code> entries to
          <code class="font-mono text-fg-primary">garimpo.toml</code> to schedule CI runs.
        </p>
      </SurfaceCard>
    {:else if filteredCiSchedules.length === 0}
      <SurfaceCard as="div" class="flex flex-wrap items-center justify-between gap-3">
        <p class="text-sm text-fg-secondary">
          No declarative CI schedules match project {activeFilters.project}.
        </p>
        <Button variant="secondary" size="sm" onclick={clearFilters}>Clear filters</Button>
      </SurfaceCard>
    {:else}
      <DataTable
        caption="Declarative CI schedules from garimpo.toml"
        columns={ciScheduleColumns}
        stickyLastColumn
      >
        {#each filteredCiSchedules as schedule (schedule.publicId)}
          <tr class="hover:bg-surface-subtle">
            <td class="whitespace-nowrap px-3 py-3 font-medium text-fg-primary">
              <a
                href={`/projects/${encodeURIComponent(schedule.projectSlug)}`}
                class="font-mono text-fg-primary underline underline-offset-4 hover:decoration-2"
              >
                {schedule.projectSlug}
              </a>
            </td>
            <td class="px-3 py-3 text-sm text-fg-primary">
              {schedule.name ?? "—"}
            </td>
            <td class="whitespace-nowrap px-3 py-3 font-mono text-xs tabular-nums text-fg-primary">
              {schedule.cronExpression}
            </td>
            <td class="px-3 py-3 font-mono text-xs text-fg-secondary">
              {schedule.branch}
            </td>
            <td class="px-3 py-3 font-mono text-xs text-fg-secondary">
              {schedule.timeZone}
            </td>
            <td class="px-3 py-3 font-mono text-xs tabular-nums text-fg-primary">
              <Timestamp iso={schedule.nextRunAt} />
            </td>
            <td class="px-3 py-3 font-mono text-xs tabular-nums text-fg-secondary">
              {#if schedule.lastRun}
                <a
                  href={`/runs/${schedule.lastRun.runId}`}
                  class="text-fg-primary underline underline-offset-4 hover:decoration-2"
                >
                  <Timestamp iso={schedule.lastRun.scheduledAt} />
                </a>
              {:else if schedule.lastFiredAt}
                <Timestamp iso={schedule.lastFiredAt} />
              {:else}
                <span class="text-fg-muted">Never</span>
              {/if}
            </td>
            <td class="whitespace-nowrap px-3 py-3">
              <StatusBadge
                tone={ciScheduleReadinessTone(schedule.readiness)}
                label={ciScheduleReadinessLabel(schedule.readiness)}
                live={false}
                size="sm"
              />
            </td>
            <td class="whitespace-nowrap px-3 py-3 text-right font-mono text-xs">
              <a
                href={`/runs?project=${encodeURIComponent(schedule.projectSlug)}&trigger=schedule`}
                class="font-medium text-fg-primary underline underline-offset-2 hover:decoration-2"
              >
                View runs
              </a>
            </td>
          </tr>
        {/each}
      </DataTable>
    {/if}
  </section>
</div>
