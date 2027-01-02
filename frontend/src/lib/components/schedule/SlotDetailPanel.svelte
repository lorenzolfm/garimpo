<script module lang="ts">
  import { assertInvariant } from "$lib/invariant";
  import type { BatchKindName, SlotStatusName } from "$lib/schedule";

  export type SlotActionKind = "start" | "cancel" | "toggle";

  export type SlotActionState =
    | { readonly kind: "idle" }
    | { readonly kind: "confirming-cancel" }
    | { readonly kind: "submitting"; readonly action: SlotActionKind };

  export interface SlotDetailEscapeEvent {
    readonly key: string;
    readonly defaultPrevented?: boolean;
    readonly isComposing?: boolean;
    readonly altKey?: boolean;
    readonly ctrlKey?: boolean;
    readonly metaKey?: boolean;
    readonly shiftKey?: boolean;
  }

  export function shouldDismissCancelConfirmationOnEscape(input: {
    readonly surface: "card" | "drawer";
    readonly hasCloseHandler: boolean;
    readonly canDismiss: boolean;
    readonly externalDialogOpen: boolean;
    readonly event: SlotDetailEscapeEvent;
  }): boolean {
    assertInvariant(
      input.surface === "card" || input.surface === "drawer",
      `unexpected SlotDetailPanel surface: ${String(input.surface)}`,
    );
    assertInvariant(
      typeof input.hasCloseHandler === "boolean",
      "hasCloseHandler must be a boolean",
    );
    assertInvariant(typeof input.canDismiss === "boolean", "canDismiss must be a boolean");
    assertInvariant(
      typeof input.externalDialogOpen === "boolean",
      "externalDialogOpen must be a boolean",
    );
    assertInvariant(typeof input.event.key === "string", "keydown event key must be a string");
    if (input.surface === "drawer" || input.hasCloseHandler) {
      return false;
    }
    if (!input.canDismiss || input.externalDialogOpen) {
      return false;
    }
    if (input.event.defaultPrevented || input.event.isComposing) {
      return false;
    }
    if (input.event.altKey || input.event.ctrlKey || input.event.metaKey || input.event.shiftKey) {
      return false;
    }
    return input.event.key === "Escape";
  }

  export function cancelConfirmationPrompt(
    slot: {
      readonly status: SlotStatusName;
      readonly projectSlug: string;
      readonly kind: BatchKindName;
    },
    hasSchedule: boolean,
  ): string {
    assertInvariant(
      slot.status === "active" || slot.status === "scheduled",
      `cancelConfirmationPrompt requires cancellable slot status, got ${String(slot.status)}`,
    );
    assertInvariant(slot.projectSlug.trim().length > 0, "slot projectSlug must be non-empty");
    assertInvariant(typeof hasSchedule === "boolean", "hasSchedule must be a boolean");
    if (slot.status === "active") {
      return `Cancel this running ${slot.projectSlug} ${slot.kind} slot?`;
    }
    if (hasSchedule) {
      return `Cancel this scheduled ${slot.projectSlug} ${slot.kind} slot?`;
    }
    return `Cancel this ${slot.projectSlug} ${slot.kind} slot?`;
  }
</script>

<script lang="ts">
  import { enhance } from "$app/forms";
  import { tick, untrack } from "svelte";
  import ShardCoverageBar from "$lib/components/ShardCoverageBar.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import OverlaySurface from "$lib/components/ui/OverlaySurface.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { hasExternalOpenDialog } from "$lib/keyboard-shortcuts";
  import { formatDuration as formatRunDuration } from "$lib/runs";
  import {
    SLOT_STATE_VISUALS,
    allocateTargetSlices,
    batchKindLabel,
    checkScheduleItemFitsBatchLane,
    enabledTargetsForKind,
    formatCpuMemory,
    formatDaysOfWeekSummary,
    formatMinuteOfDay,
    formatShardLabel,
    formatSliceDuration,
    formatSlotDateTimeRange,
    formatSlotTimeRange,
    isDifferentTimeZone,
    jobStateTone,
    missingTargetsNotice,
    scheduleToggleControl,
    slotDisplayState,
    slotDurationSeconds as computeSlotDurationSeconds,
    slotRunProblem,
    type ProjectScheduleOption,
    type ScheduleView,
    type SlotDetailView,
    type SlotView,
    type WorkerOption,
  } from "$lib/schedule";

  interface Props {
    detail: SlotDetailView;
    projects: readonly ProjectScheduleOption[];
    workers: readonly WorkerOption[];
    browserTimeZone: string;
    now: Date;
    closeHref: string;
    surface?: "card" | "drawer";
    panelElement?: HTMLElement | null;
    onClose?: () => void;
    onEditSchedule: (schedule: ScheduleView) => void;
    onEditSlot: (slot: SlotView) => void;
    onActionCompleted: () => void;
  }

  let {
    detail,
    projects,
    workers,
    browserTimeZone,
    now,
    closeHref,
    surface = "card",
    panelElement = $bindable<HTMLElement | null>(null),
    onClose,
    onEditSchedule,
    onEditSlot,
    onActionCompleted,
  }: Props = $props();

  const jobColumns: DataTableColumns = [
    { label: "Target" },
    { label: "State" },
    { label: "Time used" },
    { label: "Budget" },
    { label: "Log", align: "right" },
  ];

  const plannedTargetColumns: DataTableColumns = [
    { label: "Target" },
    { label: "Allocated time" },
    { label: "Resources" },
  ];

  const slot = $derived(detail.slot);
  const schedule = $derived(detail.schedule);
  const run = $derived(detail.run);
  const jobs = $derived(detail.jobs);
  const displayState = $derived(slotDisplayState(slot));
  const visual = $derived(SLOT_STATE_VISUALS[displayState]);
  const problem = $derived(slotRunProblem(detail));
  const slotDurationSeconds = $derived(computeSlotDurationSeconds(slot.startsAt, slot.endsAt));
  const projectOption = $derived(
    projects.find((candidate) => candidate.publicId === slot.projectPublicId),
  );
  const plannedSlices = $derived(
    allocateTargetSlices(slotDurationSeconds, enabledTargetsForKind(projectOption, slot.kind)),
  );
  const batchLaneCheck = $derived(
    slot.status === "scheduled" && jobs.length === 0
      ? checkScheduleItemFitsBatchLane(slot, workers, projects)
      : ({ ok: true } as const),
  );
  const scheduleBatchLaneCheck = $derived(
    schedule
      ? checkScheduleItemFitsBatchLane(schedule, workers, projects)
      : ({ ok: true } as const),
  );
  const scheduleToggle = $derived(
    schedule ? scheduleToggleControl(schedule, scheduleBatchLaneCheck) : null,
  );
  const showScheduleBatchLaneBanner = $derived(
    schedule !== null &&
      !scheduleBatchLaneCheck.ok &&
      (batchLaneCheck.ok || scheduleBatchLaneCheck.message !== batchLaneCheck.message),
  );
  const showScheduleTz = $derived(
    isDifferentTimeZone(slot.scheduleTimeZone ?? schedule?.timeZone, browserTimeZone),
  );
  const effectiveScheduleTz = $derived(slot.scheduleTimeZone ?? schedule?.timeZone ?? null);
  const canStartNow = $derived(
    slot.status === "scheduled" && Date.parse(slot.endsAt) > now.getTime(),
  );
  const canCancel = $derived(slot.status === "scheduled" || slot.status === "active");
  const canEditSlot = $derived(slot.status === "scheduled" && schedule === null);
  const cancelLabel = $derived(schedule !== null ? "Cancel this night" : "Cancel slot");
  const runIdForLinks = $derived(run?.id || slot.runId);
  const slotShardLabel = $derived(formatShardLabel(slot.shardIndex, slot.shardCount));
  const projectHref = $derived(`/projects/${encodeURIComponent(slot.projectSlug)}`);
  const kindHref = $derived(
    slot.kind === "mutation" ? `${projectHref}/mutants` : `${projectHref}/fuzzing`,
  );
  const kindLinkLabel = $derived(slot.kind === "mutation" ? "Mutant queue" : "Fuzzing");
  const logLinkLabel = $derived(slot.status === "active" ? "Live log" : "View log");

  let actionState = $state<SlotActionState>({ kind: "idle" });
  let cancelTriggerButton = $state<HTMLButtonElement | undefined>(undefined);
  let keepSlotButton = $state<HTMLButtonElement | undefined>(undefined);

  const drawerTitle = $derived(`${slot.projectSlug} · ${batchKindLabel(slot.kind)}`);
  const pendingAction = $derived(actionState.kind === "submitting" ? actionState.action : null);
  const isBusy = $derived(actionState.kind === "submitting");
  const confirmingCancel = $derived(
    canCancel &&
      (actionState.kind === "confirming-cancel" ||
        (actionState.kind === "submitting" && actionState.action === "cancel")),
  );
  const canDismissCancelConfirmation = $derived(
    canCancel && actionState.kind === "confirming-cancel",
  );

  let activeSlotId = untrack(() => slot.publicId);
  $effect(() => {
    const slotChanged = slot.publicId !== activeSlotId;
    if (slotChanged) {
      activeSlotId = slot.publicId;
    }
    if ((slotChanged || !canCancel) && actionState.kind === "confirming-cancel") {
      actionState = { kind: "idle" };
    }
  });

  async function openCancelConfirmation() {
    if (!canCancel || actionState.kind !== "idle") {
      return;
    }
    actionState = { kind: "confirming-cancel" };
    await tick();
    if (canCancel && actionState.kind === "confirming-cancel") {
      keepSlotButton?.focus();
    }
  }

  async function dismissCancelConfirmation() {
    if (actionState.kind !== "confirming-cancel") {
      return;
    }
    actionState = { kind: "idle" };
    await tick();
    if (canCancel && actionState.kind === "idle") {
      cancelTriggerButton?.focus();
    }
  }

  function handleDrawerEscape(): boolean {
    if (canDismissCancelConfirmation) {
      void dismissCancelConfirmation();
      return true;
    }
    return false;
  }

  function handleDrawerClose() {
    onClose?.();
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    const externalDialogOpen =
      typeof document !== "undefined" && hasExternalOpenDialog(document, null);
    if (
      shouldDismissCancelConfirmationOnEscape({
        surface,
        hasCloseHandler: onClose !== undefined,
        canDismiss: canDismissCancelConfirmation,
        externalDialogOpen,
        event,
      })
    ) {
      event.preventDefault();
      event.stopPropagation();
      void dismissCancelConfirmation();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

{#snippet panelContent()}
  <div class="flex flex-wrap items-start justify-between gap-4">
    <div class="min-w-0 space-y-1.5">
      <div class="flex flex-wrap items-center gap-2.5">
        {#if surface !== "drawer"}
          <h2
            id="slot-detail-heading"
            tabindex="-1"
            class="text-lg font-semibold tracking-tight text-fg-primary"
          >
            {drawerTitle}
          </h2>
        {/if}
        <StatusBadge tone={visual.tone} label={visual.label} size="sm" live={false} />
        {#if slotShardLabel}
          <StatusBadge tone="neutral" label={slotShardLabel} size="sm" live={false} />
        {/if}
        {#if slot.status === "active" && slot.hasCrashedJob}
          <StatusBadge tone="error" label="crash found" size="sm" live={false} />
        {/if}
      </div>

      <p class="font-mono text-xs text-fg-secondary">
        {formatSlotDateTimeRange(slot.startsAt, slot.endsAt, browserTimeZone)} ({browserTimeZone}) ·
        {formatSliceDuration(slotDurationSeconds)} · machine
        <a
          href="/machines"
          class="text-fg-primary underline decoration-border-strong underline-offset-2
                 hover:decoration-2"
        >
          {slot.capacityUnit}
        </a>
      </p>

      {#if showScheduleTz && effectiveScheduleTz}
        <p class="font-mono text-xs text-fg-secondary">
          Schedule time zone: {formatSlotTimeRange(slot.startsAt, slot.endsAt, effectiveScheduleTz)}
          ({effectiveScheduleTz})
        </p>
      {/if}

      {#if schedule}
        <p class="text-xs text-fg-secondary">
          Recurring: {formatDaysOfWeekSummary(schedule.daysOfWeek)} at
          {formatMinuteOfDay(schedule.startMinuteOfDay)} ({schedule.timeZone}) ·
          {formatSliceDuration(schedule.durationSeconds)} ·
          <span class={schedule.enabled ? "text-status-ok-text" : "text-status-warning-text"}>
            {schedule.enabled ? "Schedule active" : "Schedule paused"}
          </span>
        </p>
        {#if schedule.shardCoverage}
          <div class="pt-1">
            <ShardCoverageBar coverage={schedule.shardCoverage} />
          </div>
        {/if}
      {:else}
        <p class="text-xs text-fg-muted">One-off booking</p>
      {/if}
    </div>

    {#if surface !== "drawer"}
      <a
        href={closeHref}
        data-sveltekit-reset="false"
        aria-label="Close slot details"
        onclick={(event) => {
          if (
            onClose &&
            event.button === 0 &&
            !event.metaKey &&
            !event.ctrlKey &&
            !event.shiftKey &&
            !event.altKey
          ) {
            event.preventDefault();
            onClose();
          }
        }}
        class="inline-flex min-h-11 items-center rounded-control border border-border-control
               bg-surface-subtle px-3 text-xs font-medium text-fg-secondary transition-colors
               hover:border-fg-secondary hover:text-fg-primary sm:min-h-9"
      >
        Close
      </a>
    {/if}
  </div>

  {#if problem}
    <AlertBanner tone="error" title={problem.title}>
      {#if problem.reason}
        <p class="font-mono text-xs wrap-anywhere">{problem.reason}</p>
      {:else}
        <p class="text-xs">
          No reason was recorded.
          {#if runIdForLinks}
            <a
              href={`/runs/${runIdForLinks}`}
              class="ml-1 font-mono font-medium text-fg-primary underline underline-offset-2
                     hover:decoration-2"
            >
              Open run #{runIdForLinks}
            </a>
          {/if}
        </p>
      {/if}
    </AlertBanner>
  {/if}

  {#if !batchLaneCheck.ok}
    <AlertBanner tone="error">
      {batchLaneCheck.message}
      {schedule === null
        ? "Edit the slot to pick a larger machine before starting it."
        : schedule.enabled
          ? "Edit the schedule to pick a larger machine to run this slot."
          : "Edit the schedule to pick a larger machine before starting or resuming it."}
    </AlertBanner>
  {/if}

  {#if showScheduleBatchLaneBanner && schedule !== null && !scheduleBatchLaneCheck.ok}
    <AlertBanner tone={schedule.enabled ? "error" : "warning"}>
      {scheduleBatchLaneCheck.message}
      {schedule.enabled
        ? "Edit the schedule to pick a larger machine for upcoming slots."
        : "Edit the schedule to pick a larger machine before resuming it."}
    </AlertBanner>
  {/if}

  <nav aria-label="Related views" class="flex flex-wrap items-center gap-2">
    <Button href={projectHref} variant="secondary" size="sm" class="min-h-9 bg-surface-elevated">
      Open project
    </Button>
    <Button href={kindHref} variant="secondary" size="sm" class="min-h-9 bg-surface-elevated">
      {kindLinkLabel}
    </Button>
    <Button href="/machines" variant="secondary" size="sm" class="min-h-9 bg-surface-elevated">
      Machines
    </Button>
    {#if runIdForLinks}
      <Button
        href={`/runs/${runIdForLinks}`}
        variant="secondary"
        size="sm"
        class="min-h-9 font-mono"
      >
        Open run #{runIdForLinks}
      </Button>
    {/if}
  </nav>

  <div class="grid grid-cols-2 gap-2 sm:flex sm:flex-wrap sm:items-center sm:gap-2.5">
    {#if canStartNow}
      <form
        method="POST"
        action="?/startSlotNow"
        use:enhance={({ cancel }) => {
          if (actionState.kind === "submitting") {
            cancel();
            return;
          }
          actionState = { kind: "submitting", action: "start" };
          return async ({ result, update }) => {
            try {
              await update();
              if (result.type !== "success") {
                onActionCompleted();
              }
            } finally {
              actionState = { kind: "idle" };
            }
          };
        }}
      >
        <HiddenInput name="slotPublicId" value={slot.publicId} />
        <Button
          type="submit"
          variant="primary"
          size="sm"
          disabled={pendingAction !== null || !batchLaneCheck.ok}
          title={!batchLaneCheck.ok
            ? `${batchLaneCheck.message} ${
                schedule !== null
                  ? "Edit the schedule to pick a larger machine."
                  : "Edit the slot to pick a larger machine."
              }`
            : undefined}
          aria-label={!batchLaneCheck.ok
            ? `Start now unavailable: ${batchLaneCheck.message}`
            : undefined}
          class="min-h-11 w-full sm:min-h-10 sm:w-auto"
        >
          {pendingAction === "start" ? "Starting…" : "Start now"}
        </Button>
      </form>
    {/if}

    {#if canCancel}
      <Button
        bind:element={cancelTriggerButton}
        variant={confirmingCancel ? "destructive" : "secondary"}
        size="sm"
        aria-expanded={confirmingCancel}
        aria-controls="slot-cancel-confirmation"
        disabled={isBusy}
        onclick={() =>
          void (confirmingCancel ? dismissCancelConfirmation() : openCancelConfirmation())}
        class={[
          "min-h-11 w-full sm:min-h-10 sm:w-auto",
          !confirmingCancel &&
            "bg-surface-elevated hover:border-status-error-dot hover:text-status-error-text",
        ]}
      >
        {cancelLabel}
      </Button>
    {/if}

    {#if schedule && scheduleToggle}
      {#if surface !== "drawer"}
        <Button
          variant="secondary"
          size="sm"
          disabled={isBusy}
          onclick={() => onEditSchedule(schedule)}
          class="min-h-11 w-full bg-surface-elevated sm:min-h-10 sm:w-auto"
        >
          Edit schedule
        </Button>
      {/if}

      <form
        method="POST"
        action="?/setScheduleEnabled"
        use:enhance={({ cancel }) => {
          if (actionState.kind === "submitting") {
            cancel();
            return;
          }
          actionState = { kind: "submitting", action: "toggle" };
          return async ({ result, update }) => {
            try {
              await update();
              if (result.type !== "success") {
                onActionCompleted();
              }
            } finally {
              actionState = { kind: "idle" };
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
          disabled={isBusy || scheduleToggle.blocked}
          title={scheduleToggle.title}
          aria-label={scheduleToggle.ariaLabel}
          class="min-h-11 w-full bg-surface-elevated sm:min-h-10 sm:w-auto"
        >
          {#if pendingAction === "toggle"}
            {schedule.enabled ? "Pausing…" : "Resuming…"}
          {:else}
            {schedule.enabled ? "Pause schedule" : "Resume schedule"}
          {/if}
        </Button>
      </form>
    {:else if canEditSlot && surface !== "drawer"}
      <Button
        variant="secondary"
        size="sm"
        disabled={isBusy}
        onclick={() => onEditSlot(slot)}
        class="min-h-11 w-full bg-surface-elevated sm:min-h-10 sm:w-auto"
      >
        Edit slot
      </Button>
    {/if}
  </div>

  {#if canCancel && confirmingCancel}
    <div
      id="slot-cancel-confirmation"
      role="group"
      aria-labelledby="confirm-cancel-title"
      class="space-y-2.5 rounded-lg border border-status-error-dot bg-status-error-bg p-3.5"
    >
      <p id="confirm-cancel-title" class="text-sm font-medium text-status-error-text">
        {cancelConfirmationPrompt(slot, schedule !== null)}
      </p>
      <div class="grid grid-cols-2 gap-2 sm:flex sm:flex-wrap sm:items-center">
        <form
          method="POST"
          action="?/cancelSlot"
          use:enhance={({ cancel }) => {
            if (actionState.kind === "submitting") {
              cancel();
              return;
            }
            actionState = { kind: "submitting", action: "cancel" };
            return async ({ result, update }) => {
              try {
                await update();
                if (result.type !== "success") {
                  onActionCompleted();
                }
              } finally {
                actionState = { kind: "idle" };
              }
            };
          }}
        >
          <HiddenInput name="slotPublicId" value={slot.publicId} />
          <Button
            type="submit"
            variant="destructive"
            size="sm"
            disabled={isBusy}
            class="min-h-11 w-full sm:min-h-9 sm:w-auto"
          >
            {pendingAction === "cancel" ? "Cancelling…" : "Confirm cancel"}
          </Button>
        </form>
        <Button
          bind:element={keepSlotButton}
          variant="secondary"
          size="sm"
          disabled={isBusy}
          onclick={() => void dismissCancelConfirmation()}
          class="min-h-11 w-full bg-surface-elevated sm:min-h-9 sm:w-auto"
        >
          Keep slot
        </Button>
      </div>
    </div>
  {/if}

  {#if jobs.length > 0}
    <div class="space-y-2">
      <h3 class="text-sm font-semibold text-fg-primary">
        Jobs ({jobs.length})
      </h3>
      <DataTable
        caption={`Jobs for ${slot.projectSlug} ${slot.kind} slot`}
        columns={jobColumns}
        density="compact"
      >
        {#each jobs as job (job.publicId)}
          {@const jobShardLabel = formatShardLabel(job.shard?.index, job.shard?.count)}
          <tr>
            <td class="px-4 py-2.5 font-mono text-xs text-fg-primary">
              <div class="flex flex-wrap items-center gap-2">
                <span>{job.targetName}</span>
                {#if jobShardLabel}
                  <StatusBadge tone="neutral" label={jobShardLabel} size="sm" live={false} />
                {/if}
              </div>
              {#if job.exitCode !== null && job.exitCode !== 0}
                <div class="text-[11px] text-status-error-text">exit {job.exitCode}</div>
              {/if}
            </td>
            <td class="px-4 py-2.5">
              <StatusBadge
                tone={jobStateTone(job.state)}
                label={job.state}
                size="sm"
                live={false}
              />
            </td>
            <td class="px-4 py-2.5 font-mono text-xs text-fg-secondary">
              {formatRunDuration(job.startedAt, job.finishedAt, now)}
            </td>
            <td class="px-4 py-2.5 font-mono text-xs text-fg-secondary">
              {formatSliceDuration(job.budgetSeconds)}
            </td>
            <td class="px-4 py-2.5 text-right">
              {#if runIdForLinks}
                <a
                  href={`/runs/${runIdForLinks}#job-${job.id}`}
                  aria-label={`${logLinkLabel} for ${job.targetName}`}
                  class="inline-flex min-h-11 items-center px-2 font-mono text-xs font-medium
                         text-fg-primary underline underline-offset-2 hover:decoration-2
                         sm:min-h-9"
                >
                  {logLinkLabel}
                </a>
              {:else}
                <span class="font-mono text-xs text-fg-muted">—</span>
              {/if}
            </td>
          </tr>
        {/each}
      </DataTable>
    </div>
  {:else if slot.status === "scheduled"}
    <div class="space-y-2">
      <h3 class="text-sm font-semibold text-fg-primary">Planned targets</h3>
      {#if plannedSlices.length > 0}
        <DataTable
          caption={`Planned targets for ${slot.projectSlug} ${slot.kind} slot`}
          columns={plannedTargetColumns}
          density="compact"
        >
          {#each plannedSlices as slice (slice.target.publicId)}
            {@const exceedsLane =
              !batchLaneCheck.ok && batchLaneCheck.exceedingTargetIds.has(slice.target.publicId)}
            <tr class={exceedsLane ? "bg-status-error-bg text-status-error-text" : undefined}>
              <td
                class={[
                  "px-4 py-2.5 font-mono text-xs",
                  exceedsLane ? "font-medium text-status-error-text" : "text-fg-primary",
                ]}
              >
                {slice.target.name}
              </td>
              <td
                class={[
                  "px-4 py-2.5 font-mono text-xs",
                  exceedsLane ? "text-status-error-text" : "text-fg-secondary",
                ]}
              >
                {formatSliceDuration(slice.seconds)}
              </td>
              <td
                class={[
                  "px-4 py-2.5 font-mono text-xs",
                  exceedsLane ? "text-status-error-text" : "text-fg-muted",
                ]}
              >
                <span class="inline-flex flex-wrap items-center gap-2">
                  <span>
                    {formatCpuMemory(slice.target.cpuMillicores, slice.target.memoryMib)}
                  </span>
                  {#if exceedsLane}
                    <StatusBadge tone="error" label="Exceeds lane" size="sm" live={false} />
                  {/if}
                </span>
              </td>
            </tr>
          {/each}
        </DataTable>
      {:else}
        <AlertBanner tone="warning">
          {missingTargetsNotice(projectOption, slot.kind, {
            kind: "slot",
            fallbackSlug: slot.projectSlug,
          })}
        </AlertBanner>
      {/if}
    </div>
  {:else}
    <p class="text-sm text-fg-secondary">No jobs ran for this slot.</p>
  {/if}
{/snippet}

{#if surface === "drawer"}
  <OverlaySurface
    open={true}
    variant="drawer"
    size="wide"
    title={drawerTitle}
    titleId="slot-detail-heading"
    closeLabel="Close slot details"
    submitting={isBusy}
    restoreFocus={false}
    bodyClass="overflow-y-auto p-5 sm:p-6"
    bind:panelElement
    onEscape={handleDrawerEscape}
    onClose={handleDrawerClose}
  >
    <div class="space-y-5">
      {@render panelContent()}
    </div>

    {#snippet footer()}
      <Button
        type="button"
        variant="secondary"
        size="md"
        class="min-h-11"
        disabled={isBusy}
        onclick={handleDrawerClose}
      >
        Close
      </Button>
      {#if schedule && scheduleToggle}
        <Button
          type="button"
          variant="secondary"
          size="md"
          class="min-h-11"
          disabled={isBusy}
          onclick={() => onEditSchedule(schedule)}
        >
          Edit schedule
        </Button>
      {:else if canEditSlot}
        <Button
          type="button"
          variant="secondary"
          size="md"
          class="min-h-11"
          disabled={isBusy}
          onclick={() => onEditSlot(slot)}
        >
          Edit slot
        </Button>
      {/if}
    {/snippet}
  </OverlaySurface>
{:else}
  <SurfaceCard as="section" ariaLabelledby="slot-detail-heading" class="space-y-5">
    {@render panelContent()}
  </SurfaceCard>
{/if}
