<script lang="ts">
  import { enhance } from "$app/forms";
  import { untrack } from "svelte";
  import {
    AlertBanner,
    DataTable,
    StatusBadge,
    SurfaceCard,
    type DataTableColumns,
  } from "$lib/components/ui";
  import {
    COMMON_TIME_ZONES,
    DURATION_PRESETS_MINUTES,
    MUTATION_SHARD_COUNT_DEFAULT,
    MUTATION_SHARD_COUNT_MAX,
    MUTATION_SHARD_COUNT_MIN,
    MUTATION_SHARD_PRESETS,
    WEEKDAY_KEYS,
    WEEKDAY_LABELS,
    allocateTargetSlices,
    buildMachineChoices,
    checkBookingConflicts,
    enabledTargetsForKind,
    everyNightDays,
    findWorkerByName,
    formatMinuteOfDay,
    formatSliceDuration,
    formatWorkerOptionLabel,
    getTimeZoneDateParts,
    isEveryNight,
    isValidMutationShardCount,
    localDateKey,
    missingTargetsNotice,
    slotDurationSeconds,
    workerBookingWarning,
    workerMetadataBadges,
    type BatchKindName,
    type DaysOfWeekValue,
    type ProjectScheduleOption,
    type RepeatMode,
    type ScheduleView,
    type SlotView,
    type WorkerOption,
  } from "$lib/schedule";

  export type BookingFormMode =
    | { kind: "new" }
    | { kind: "edit-schedule"; schedule: ScheduleView }
    | { kind: "edit-slot"; slot: SlotView };

  export interface BookingFormValues {
    projectPublicId: string;
    kind: string;
    capacityUnit: string;
    repeat: string;
    startDate: string;
    startTime: string;
    durationMinutes: string;
    timeZone: string;
    daysOfWeek: DaysOfWeekValue;
    schedulePublicId: string;
    slotPublicId: string;
    enabled: boolean;
    shardCount?: string;
  }

  export interface BookingSuccessInfo {
    slotPublicId: string | null;
    slotStartsAt: string | null;
    slotCapacityUnit: string | null;
    summary: string | null;
  }

  interface Props {
    mode: BookingFormMode;
    projects: readonly ProjectScheduleOption[];
    workers: readonly WorkerOption[];
    existingSlots: readonly SlotView[];
    browserTimeZone: string;
    now: Date;
    serverProblem: string | null;
    initialValues?: Partial<BookingFormValues> | null;
    resetKey?: string;
    onClose: () => void;
    onSuccess: (info: BookingSuccessInfo) => void;
  }

  let {
    mode,
    projects,
    workers,
    existingSlots,
    browserTimeZone,
    now,
    serverProblem,
    initialValues = null,
    resetKey = "",
    onClose,
    onSuccess,
  }: Props = $props();

  const targetColumns: DataTableColumns = [
    { label: "Target" },
    { label: "Time slice" },
    { label: "Resources" },
  ];

  function modeKey(currentMode: BookingFormMode, currentResetKey: string): string {
    const base =
      currentMode.kind === "edit-schedule"
        ? `schedule:${currentMode.schedule.publicId}`
        : currentMode.kind === "edit-slot"
          ? `slot:${currentMode.slot.publicId}`
          : "new";
    return currentResetKey ? `${base}:${currentResetKey}` : base;
  }

  function resolveInitialState() {
    const fallbackMachine = workers[0]?.name ?? existingSlots[0]?.capacityUnit ?? "worker-1";

    if (initialValues) {
      const parsedDuration = Number(initialValues.durationMinutes);
      const parsedShards = Number(initialValues.shardCount);
      return {
        projectPublicId: initialValues.projectPublicId ?? projects[0]?.publicId ?? "",
        batchKind: (initialValues.kind === "mutation" ? "mutation" : "fuzz") as BatchKindName,
        capacityUnit: initialValues.capacityUnit ?? fallbackMachine,
        repeat: (initialValues.repeat === "once" ||
        initialValues.repeat === "every_night" ||
        initialValues.repeat === "chosen_days"
          ? initialValues.repeat
          : mode.kind === "edit-slot"
            ? "once"
            : "every_night") as RepeatMode,
        startDate: initialValues.startDate || localDateKey(now, browserTimeZone),
        startTime: initialValues.startTime || "01:00",
        durationMinutes:
          Number.isFinite(parsedDuration) && parsedDuration >= 1 ? parsedDuration : 240,
        timeZone: initialValues.timeZone || browserTimeZone,
        daysOfWeek: initialValues.daysOfWeek ? { ...initialValues.daysOfWeek } : everyNightDays(),
        scheduleEnabled: initialValues.enabled ?? true,
        shardCount: isValidMutationShardCount(parsedShards)
          ? parsedShards
          : MUTATION_SHARD_COUNT_DEFAULT,
        customMachineMode: workers.length === 0,
        userEditedTimeZone: Boolean(initialValues.timeZone),
        userEditedStartDate: Boolean(initialValues.startDate),
      };
    }

    if (mode.kind === "edit-schedule") {
      const s = mode.schedule;
      return {
        projectPublicId: s.projectPublicId,
        batchKind: s.kind,
        capacityUnit: s.capacityUnit,
        repeat: (isEveryNight(s.daysOfWeek) ? "every_night" : "chosen_days") as RepeatMode,
        startDate: localDateKey(now, s.timeZone),
        startTime: formatMinuteOfDay(s.startMinuteOfDay),
        durationMinutes: Math.max(1, Math.round(s.durationSeconds / 60)),
        timeZone: s.timeZone,
        daysOfWeek: { ...s.daysOfWeek },
        scheduleEnabled: s.enabled,
        shardCount: s.shardCount ?? MUTATION_SHARD_COUNT_DEFAULT,
        customMachineMode: workers.length === 0,
        userEditedTimeZone: true,
        userEditedStartDate: true,
      };
    }

    if (mode.kind === "edit-slot") {
      const slot = mode.slot;
      const tz = slot.scheduleTimeZone || browserTimeZone;
      const parts = getTimeZoneDateParts(new Date(slot.startsAt), tz);
      const durSec = slotDurationSeconds(slot.startsAt, slot.endsAt);
      return {
        projectPublicId: slot.projectPublicId,
        batchKind: slot.kind,
        capacityUnit: slot.capacityUnit,
        repeat: "once" as RepeatMode,
        startDate: parts.dateKey,
        startTime: formatMinuteOfDay(parts.minuteOfDay),
        durationMinutes: Math.max(1, Math.round(durSec / 60)),
        timeZone: tz,
        daysOfWeek: everyNightDays(),
        scheduleEnabled: true,
        shardCount: MUTATION_SHARD_COUNT_DEFAULT,
        customMachineMode: workers.length === 0,
        userEditedTimeZone: Boolean(slot.scheduleTimeZone),
        userEditedStartDate: true,
      };
    }

    return {
      projectPublicId: projects[0]?.publicId ?? "",
      batchKind: "fuzz" as BatchKindName,
      capacityUnit: fallbackMachine,
      repeat: "every_night" as RepeatMode,
      startDate: localDateKey(now, browserTimeZone),
      startTime: "01:00",
      durationMinutes: 240,
      timeZone: browserTimeZone,
      daysOfWeek: everyNightDays(),
      scheduleEnabled: true,
      shardCount: MUTATION_SHARD_COUNT_DEFAULT,
      customMachineMode: workers.length === 0,
      userEditedTimeZone: false,
      userEditedStartDate: false,
    };
  }

  const initial = untrack(resolveInitialState);
  let projectPublicId = $state(initial.projectPublicId);
  let batchKind = $state<BatchKindName>(initial.batchKind);
  let capacityUnit = $state(initial.capacityUnit);
  let repeat = $state<RepeatMode>(initial.repeat);
  let startDate = $state(initial.startDate);
  let startTime = $state(initial.startTime);
  let durationMinutes = $state(initial.durationMinutes);
  let timeZone = $state(initial.timeZone);
  let daysOfWeek = $state<DaysOfWeekValue>(initial.daysOfWeek);
  let scheduleEnabled = $state(initial.scheduleEnabled);
  let shardCount = $state(initial.shardCount);
  let submitting = $state(false);
  let customMachineMode = $state(initial.customMachineMode);
  let userEditedTimeZone = $state(initial.userEditedTimeZone);
  let userEditedStartDate = $state(initial.userEditedStartDate);

  const projectOptions = $derived.by(() => {
    if (mode.kind === "new") {
      return projects;
    }
    const existingId =
      mode.kind === "edit-schedule" ? mode.schedule.projectPublicId : mode.slot.projectPublicId;
    const existingSlug =
      mode.kind === "edit-schedule" ? mode.schedule.projectSlug : mode.slot.projectSlug;
    if (projects.some((project) => project.publicId === existingId)) {
      return projects;
    }
    return [{ publicId: existingId, slug: existingSlug, enabled: false, targets: [] }, ...projects];
  });

  const machineChoices = $derived.by(() =>
    buildMachineChoices(workers, [...existingSlots.map((slot) => slot.capacityUnit), capacityUnit]),
  );

  const selectedWorker = $derived(findWorkerByName(workers, capacityUnit));
  const selectedWorkerBadges = $derived(workerMetadataBadges(selectedWorker));
  const selectedWorkerWarning = $derived(workerBookingWarning(selectedWorker, batchKind));

  const timeZoneOptions = $derived.by(() => {
    const zones = new Set<string>([browserTimeZone, ...COMMON_TIME_ZONES]);
    if (timeZone.trim().length > 0) {
      zones.add(timeZone.trim());
    }
    return [...zones];
  });

  let initializedKey = untrack(() => modeKey(mode, resetKey));
  $effect(() => {
    const key = modeKey(mode, resetKey);
    if (key !== initializedKey) {
      initializedKey = key;
      const next = untrack(resolveInitialState);
      projectPublicId = next.projectPublicId;
      batchKind = next.batchKind;
      capacityUnit = next.capacityUnit;
      repeat = next.repeat;
      startDate = next.startDate;
      startTime = next.startTime;
      durationMinutes = next.durationMinutes;
      timeZone = next.timeZone;
      daysOfWeek = next.daysOfWeek;
      scheduleEnabled = next.scheduleEnabled;
      shardCount = next.shardCount;
      customMachineMode = next.customMachineMode;
      userEditedTimeZone = next.userEditedTimeZone;
      userEditedStartDate = next.userEditedStartDate;
    }
  });

  $effect(() => {
    const detectedZone = browserTimeZone;
    if (mode.kind === "new" && !userEditedTimeZone && detectedZone) {
      timeZone = detectedZone;
      if (!userEditedStartDate && !initialValues?.startDate) {
        const snapshotNow = untrack(() => now);
        startDate = localDateKey(snapshotNow, detectedZone);
      }
    }
  });

  const selectedProject = $derived(
    projects.find((candidate) => candidate.publicId === projectPublicId),
  );
  const matchingTargets = $derived(enabledTargetsForKind(selectedProject, batchKind));
  const durationSeconds = $derived(
    Number.isFinite(durationMinutes) && durationMinutes > 0 ? Math.round(durationMinutes) * 60 : 0,
  );
  const targetSlices = $derived(allocateTargetSlices(durationSeconds, matchingTargets));

  const conflictCheck = $derived(
    checkBookingConflicts(
      {
        capacityUnit,
        repeat,
        startDate,
        startTime,
        durationMinutes,
        timeZone,
        daysOfWeek,
        excludeSlotPublicId: mode.kind === "edit-slot" ? mode.slot.publicId : null,
        excludeSchedulePublicId: mode.kind === "edit-schedule" ? mode.schedule.publicId : null,
      },
      existingSlots,
      now.getTime(),
      browserTimeZone,
    ),
  );

  const formAction = $derived(
    mode.kind === "edit-schedule"
      ? "?/updateSchedule"
      : mode.kind === "edit-slot"
        ? "?/updateSlot"
        : "?/book",
  );

  const headingTitle = $derived(
    mode.kind === "edit-schedule"
      ? `Edit schedule: ${mode.schedule.projectSlug}`
      : mode.kind === "edit-slot"
        ? `Edit slot: ${mode.slot.projectSlug}`
        : "Book a slot",
  );

  const submitLabel = $derived(
    mode.kind === "edit-schedule"
      ? "Save schedule"
      : mode.kind === "edit-slot"
        ? "Save slot"
        : repeat === "once"
          ? "Book slot"
          : "Save schedule",
  );

  const showShardConfig = $derived(batchKind === "mutation" && repeat !== "once");

  const canSubmit = $derived(
    !submitting &&
      projectPublicId.trim().length > 0 &&
      conflictCheck.ok &&
      durationSeconds >= 60 &&
      durationSeconds <= 86_400 &&
      (!showShardConfig || isValidMutationShardCount(shardCount)),
  );

  const durationHours = $derived(Math.floor(Math.max(0, durationMinutes) / 60));
  const durationRemMinutes = $derived(Math.max(0, durationMinutes) % 60);

  function setDurationParts(hours: number, minutes: number) {
    const safeHours = Number.isFinite(hours) ? Math.max(0, Math.min(24, Math.floor(hours))) : 0;
    const safeMins =
      safeHours === 24
        ? 0
        : Number.isFinite(minutes)
          ? Math.max(0, Math.min(59, Math.floor(minutes)))
          : 0;
    const total = safeHours * 60 + safeMins;
    durationMinutes = Math.max(0, Math.min(1440, total));
  }

  const inputClass =
    "w-full min-h-10 rounded-control border border-border-strong bg-surface-elevated px-3 " +
    "py-2 text-sm text-fg-primary placeholder:text-fg-muted";
</script>

<SurfaceCard as="section" ariaLabelledby="booking-form-heading" class="space-y-5">
  <div class="flex flex-wrap items-center justify-between gap-3">
    <h2
      id="booking-form-heading"
      tabindex="-1"
      class="text-lg font-semibold tracking-tight text-fg-primary"
    >
      {headingTitle}
    </h2>
    <button
      type="button"
      onclick={onClose}
      class="inline-flex min-h-9 items-center rounded-control border border-border-default
             bg-surface-subtle px-3 text-xs font-medium text-fg-secondary transition-colors
             hover:border-border-strong hover:text-fg-primary"
    >
      Cancel
    </button>
  </div>

  {#if serverProblem}
    <AlertBanner tone="error">{serverProblem}</AlertBanner>
  {/if}

  {#if mode.kind === "new" && projects.length === 0}
    <AlertBanner tone="warning">
      No enabled projects are available to schedule. Enable a project on the Projects page first.
    </AlertBanner>
  {:else}
    <form
      method="POST"
      action={formAction}
      class="space-y-5"
      use:enhance={() => {
        submitting = true;
        return async ({ result, update }) => {
          try {
            await update({ reset: false });
            if (result.type === "success") {
              const data = result.data as
                | {
                    slotPublicId?: string | null;
                    slotStartsAt?: string | null;
                    slotCapacityUnit?: string | null;
                    summary?: string | null;
                  }
                | undefined;
              onSuccess({
                slotPublicId: data?.slotPublicId ?? null,
                slotStartsAt: data?.slotStartsAt ?? null,
                slotCapacityUnit: data?.slotCapacityUnit ?? null,
                summary: data?.summary ?? null,
              });
            }
          } finally {
            submitting = false;
          }
        };
      }}
    >
      {#if mode.kind === "edit-schedule"}
        <input type="hidden" name="schedulePublicId" value={mode.schedule.publicId} />
        <input type="hidden" name="enabled" value={scheduleEnabled ? "true" : "false"} />
      {:else if mode.kind === "edit-slot"}
        <input type="hidden" name="slotPublicId" value={mode.slot.publicId} />
      {/if}
      <input type="hidden" name="durationMinutes" value={String(durationMinutes)} />
      {#if mode.kind !== "new"}
        <input type="hidden" name="projectPublicId" value={projectPublicId} />
      {/if}

      <div class="grid grid-cols-1 items-start gap-4 sm:grid-cols-2">
        <label class="grid gap-1.5 text-xs font-medium text-fg-secondary">
          <span>Project</span>
          <select
            name="projectPublicId"
            bind:value={projectPublicId}
            disabled={mode.kind !== "new"}
            class={inputClass}
          >
            {#each projectOptions as project (project.publicId)}
              <option value={project.publicId}>{project.slug}</option>
            {/each}
          </select>
        </label>

        <fieldset class="space-y-1.5">
          <legend class="text-xs font-medium text-fg-secondary">Kind</legend>
          <div class="grid grid-cols-2 gap-2">
            {#each ["fuzz", "mutation"] as const as kindOption (kindOption)}
              <label
                class={[
                  "flex min-h-10 cursor-pointer items-center justify-center gap-2 rounded-control ",
                  "border px-3 text-sm font-medium transition-colors ",
                  "focus-within:outline-2 focus-within:outline-offset-2",
                  "focus-within:outline-accent",
                  batchKind === kindOption
                    ? "border-accent/60 bg-accent/15 text-accent-hover"
                    : "border-border-default bg-surface-elevated text-fg-secondary " +
                      "hover:border-border-strong hover:text-fg-primary",
                ]}
              >
                <input
                  type="radio"
                  name="kind"
                  value={kindOption}
                  checked={batchKind === kindOption}
                  onchange={() => (batchKind = kindOption)}
                  class="sr-only"
                />
                <span class="capitalize">{kindOption}</span>
              </label>
            {/each}
          </div>
        </fieldset>

        <div class="grid gap-1.5 text-xs font-medium text-fg-secondary sm:col-span-2">
          <div class="flex items-center justify-between gap-2">
            <label for="schedule-machine">Machine</label>
            {#if machineChoices.length > 0}
              <button
                type="button"
                onclick={() => {
                  if (customMachineMode) {
                    capacityUnit = capacityUnit.trim();
                  }
                  customMachineMode = !customMachineMode;
                }}
                class="text-[11px] text-accent underline underline-offset-2 hover:text-accent-hover"
              >
                {customMachineMode ? "Pick paired" : "Type custom"}
              </button>
            {/if}
          </div>
          {#if customMachineMode || machineChoices.length === 0}
            <input
              id="schedule-machine"
              type="text"
              name="capacityUnit"
              bind:value={capacityUnit}
              placeholder="worker-1"
              required
              class={inputClass}
            />
          {:else}
            <select
              id="schedule-machine"
              name="capacityUnit"
              bind:value={capacityUnit}
              class={inputClass}
            >
              {#each machineChoices as choice (choice.name)}
                <option value={choice.name}>{formatWorkerOptionLabel(choice)}</option>
              {/each}
            </select>
          {/if}
          {#if capacityUnit.trim().length > 0}
            <div class="flex flex-wrap items-center gap-1.5 pt-0.5" aria-label="Machine metadata">
              {#each selectedWorkerBadges as chip (chip.label)}
                <StatusBadge tone={chip.tone} label={chip.label} size="sm" live={false} />
              {/each}
            </div>
          {/if}
        </div>
      </div>

      {#if selectedWorkerWarning}
        <AlertBanner tone="warning">{selectedWorkerWarning}</AlertBanner>
      {/if}

      {#if mode.kind !== "edit-slot"}
        <fieldset class="space-y-2.5">
          <legend class="text-xs font-medium text-fg-secondary">Repeat</legend>
          <div class="flex flex-wrap gap-2">
            {#if mode.kind === "new"}
              <label
                class={[
                  "inline-flex min-h-10 cursor-pointer items-center rounded-control border px-3.5 ",
                  "text-xs font-medium transition-colors ",
                  "focus-within:outline-2 focus-within:outline-offset-2",
                  "focus-within:outline-accent",
                  repeat === "once"
                    ? "border-accent/60 bg-accent/15 text-accent-hover"
                    : "border-border-default bg-surface-elevated text-fg-secondary " +
                      "hover:border-border-strong hover:text-fg-primary",
                ]}
              >
                <input
                  type="radio"
                  name="repeat"
                  value="once"
                  checked={repeat === "once"}
                  onchange={() => (repeat = "once")}
                  class="sr-only"
                />
                <span>Once</span>
              </label>
            {/if}
            <label
              class={[
                "inline-flex min-h-10 cursor-pointer items-center rounded-control border px-3.5 ",
                "text-xs font-medium transition-colors ",
                "focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-accent",
                repeat === "every_night"
                  ? "border-accent/60 bg-accent/15 text-accent-hover"
                  : "border-border-default bg-surface-elevated text-fg-secondary " +
                    "hover:border-border-strong hover:text-fg-primary",
              ]}
            >
              <input
                type="radio"
                name="repeat"
                value="every_night"
                checked={repeat === "every_night"}
                onchange={() => {
                  repeat = "every_night";
                  daysOfWeek = everyNightDays();
                }}
                class="sr-only"
              />
              <span>Every night</span>
            </label>
            <label
              class={[
                "inline-flex min-h-10 cursor-pointer items-center rounded-control border px-3.5 ",
                "text-xs font-medium transition-colors ",
                "focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-accent",
                repeat === "chosen_days"
                  ? "border-accent/60 bg-accent/15 text-accent-hover"
                  : "border-border-default bg-surface-elevated text-fg-secondary " +
                    "hover:border-border-strong hover:text-fg-primary",
              ]}
            >
              <input
                type="radio"
                name="repeat"
                value="chosen_days"
                checked={repeat === "chosen_days"}
                onchange={() => (repeat = "chosen_days")}
                class="sr-only"
              />
              <span>Chosen days</span>
            </label>
          </div>

          {#if repeat === "chosen_days"}
            <div class="flex flex-wrap gap-2 pt-1" role="group" aria-label="Days of week">
              {#each WEEKDAY_KEYS as key (key)}
                {@const label = WEEKDAY_LABELS[key]}
                <label
                  class={[
                    "inline-flex min-h-10 min-w-12 cursor-pointer items-center justify-center ",
                    "rounded-control border px-2.5 text-xs font-medium transition-colors ",
                    "focus-within:outline-2 focus-within:outline-offset-2 " +
                      "focus-within:outline-accent",
                    daysOfWeek[key]
                      ? "border-accent/60 bg-accent/15 text-accent-hover"
                      : "border-border-default bg-surface-elevated text-fg-secondary " +
                        "hover:border-border-strong hover:text-fg-primary",
                  ]}
                >
                  <input
                    type="checkbox"
                    name={`day_${key}`}
                    checked={daysOfWeek[key]}
                    onchange={(event) => {
                      daysOfWeek = { ...daysOfWeek, [key]: event.currentTarget.checked };
                    }}
                    class="sr-only"
                    aria-label={label.full}
                  />
                  <span>{label.short}</span>
                </label>
              {/each}
            </div>
          {/if}
        </fieldset>
      {:else}
        <input type="hidden" name="repeat" value="once" />
      {/if}

      <div class="grid grid-cols-1 items-start gap-4 sm:grid-cols-2">
        {#if repeat === "once"}
          <label class="grid gap-1.5 text-xs font-medium text-fg-secondary">
            <span>Start date</span>
            <input
              type="date"
              name="startDate"
              bind:value={startDate}
              oninput={() => (userEditedStartDate = true)}
              onchange={() => (userEditedStartDate = true)}
              required
              class={inputClass}
            />
          </label>
        {/if}

        <label class="grid gap-1.5 text-xs font-medium text-fg-secondary">
          <span>Start time</span>
          <input type="time" name="startTime" bind:value={startTime} required class={inputClass} />
        </label>

        <div class="grid gap-1.5 text-xs font-medium text-fg-secondary">
          <span>Duration</span>
          <div class="flex items-center gap-2">
            <label class="flex flex-1 items-center gap-1.5">
              <span class="sr-only">Duration hours</span>
              <input
                type="number"
                min="0"
                max="24"
                value={durationHours}
                oninput={(event) =>
                  setDurationParts(Number(event.currentTarget.value), durationRemMinutes)}
                class={inputClass}
              />
              <span class="font-mono text-xs text-fg-muted">h</span>
            </label>
            <label class="flex flex-1 items-center gap-1.5">
              <span class="sr-only">Duration minutes</span>
              <input
                type="number"
                min="0"
                max="59"
                step="1"
                value={durationRemMinutes}
                oninput={(event) =>
                  setDurationParts(durationHours, Number(event.currentTarget.value))}
                class={inputClass}
              />
              <span class="font-mono text-xs text-fg-muted">m</span>
            </label>
          </div>
          <div class="flex flex-wrap gap-1.5 pt-0.5">
            {#each DURATION_PRESETS_MINUTES as preset (preset)}
              <button
                type="button"
                onclick={() => (durationMinutes = preset)}
                class={[
                  "rounded border px-2 py-0.5 font-mono text-[11px] transition-colors",
                  durationMinutes === preset
                    ? "border-accent/60 bg-accent/15 text-accent-hover"
                    : "border-border-default bg-surface-subtle text-fg-secondary " +
                      "hover:border-border-strong hover:text-fg-primary",
                ]}
              >
                {formatSliceDuration(preset * 60)}
              </button>
            {/each}
          </div>
        </div>

        <label class="grid gap-1.5 text-xs font-medium text-fg-secondary">
          <span>Time zone</span>
          <select
            name="timeZone"
            bind:value={timeZone}
            onchange={() => (userEditedTimeZone = true)}
            class={inputClass}
          >
            {#each timeZoneOptions as tz (tz)}
              <option value={tz}>
                {tz === browserTimeZone ? `${tz} (browser)` : tz}
              </option>
            {/each}
          </select>
        </label>
      </div>

      {#if showShardConfig}
        <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <div class="grid gap-1.5 text-xs font-medium text-fg-secondary">
            <label for="schedule-shard-count">Mutation shards (1–31)</label>
            <input
              id="schedule-shard-count"
              type="number"
              name="shardCount"
              min={MUTATION_SHARD_COUNT_MIN}
              max={MUTATION_SHARD_COUNT_MAX}
              step="1"
              bind:value={shardCount}
              required
              class={inputClass}
            />
            <div class="flex flex-wrap gap-1.5 pt-0.5">
              {#each MUTATION_SHARD_PRESETS as preset (preset)}
                <button
                  type="button"
                  onclick={() => (shardCount = preset)}
                  class={[
                    "rounded border px-2 py-0.5 font-mono text-[11px] transition-colors",
                    shardCount === preset
                      ? "border-accent/60 bg-accent/15 text-accent-hover"
                      : "border-border-default bg-surface-subtle text-fg-secondary " +
                        "hover:border-border-strong hover:text-fg-primary",
                  ]}
                >
                  {preset}
                  {preset === 1 ? "shard" : "shards"}
                </button>
              {/each}
            </div>
          </div>
          <p class="self-center text-xs text-fg-secondary">
            {#if isValidMutationShardCount(shardCount)}
              Rotates <span class="font-mono text-fg-primary">--shard 0/{shardCount}</span>
              {#if shardCount > 1}
                through
                <span class="font-mono text-fg-primary">
                  {shardCount - 1}/{shardCount}
                </span>
              {/if}
              across consecutive scheduled mutation slots.
            {:else}
              Enter a whole number between {MUTATION_SHARD_COUNT_MIN} and
              {MUTATION_SHARD_COUNT_MAX}.
            {/if}
          </p>
        </div>
      {/if}

      <div class="space-y-3 rounded-lg border border-border-default bg-surface-subtle p-4">
        <div class="flex flex-wrap items-baseline justify-between gap-2">
          <h3 class="text-sm font-semibold text-fg-primary">
            Targets that will run ({targetSlices.length})
          </h3>
          <span class="font-mono text-xs text-fg-secondary">
            Total budget: {formatSliceDuration(durationSeconds)}
          </span>
        </div>

        {#if targetSlices.length > 0}
          <DataTable
            caption="Targets and time slices for this booking"
            columns={targetColumns}
            density="compact"
          >
            {#each targetSlices as slice (slice.target.publicId)}
              <tr>
                <td class="px-4 py-2 font-mono text-xs text-fg-primary">{slice.target.name}</td>
                <td class="px-4 py-2 font-mono text-xs text-accent-hover">
                  {formatSliceDuration(slice.seconds)}
                </td>
                <td class="px-4 py-2 font-mono text-xs text-fg-muted">
                  {(slice.target.cpuMillicores / 1000).toFixed(1)} CPU · {slice.target.memoryMib}
                  MiB
                </td>
              </tr>
            {/each}
          </DataTable>
        {:else}
          <AlertBanner tone="warning">
            {missingTargetsNotice(selectedProject, batchKind, { kind: "booking" })}
          </AlertBanner>
        {/if}
      </div>

      {#if !conflictCheck.ok}
        <AlertBanner tone="error">{conflictCheck.message}</AlertBanner>
      {:else if conflictCheck.occurrenceCount > 0}
        <p class="font-mono text-xs text-emerald-300">
          No conflicts found across
          {conflictCheck.occurrenceCount === 1
            ? "this slot"
            : `the next ${conflictCheck.occurrenceCount} scheduled nights`} on {capacityUnit}.
        </p>
      {/if}

      <div class="flex flex-wrap items-center justify-end gap-3 pt-1">
        <button
          type="button"
          onclick={onClose}
          class="inline-flex min-h-10 items-center rounded-control border border-border-default
                 bg-surface-elevated px-4 text-xs font-medium text-fg-secondary transition-colors
                 hover:border-border-strong hover:text-fg-primary"
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={!canSubmit}
          class="inline-flex min-h-10 items-center rounded-control bg-accent px-4 text-xs
                 font-semibold text-canvas transition-colors hover:bg-accent-hover
                 disabled:cursor-not-allowed disabled:opacity-50"
        >
          {submitting ? "Saving…" : submitLabel}
        </button>
      </div>
    </form>
  {/if}
</SurfaceCard>
