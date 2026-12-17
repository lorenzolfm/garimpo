<script lang="ts">
  import { enhance } from "$app/forms";
  import { tick } from "svelte";
  import ShardCoverageBar from "$lib/components/ShardCoverageBar.svelte";
  import { AlertBanner, DataTable, SurfaceCard, type DataTableColumns } from "$lib/components/ui";
  import { formatDuration as formatRunDuration } from "$lib/runs";
  import {
    SLOT_STATE_VISUALS,
    allocateTargetSlices,
    batchKindLabel,
    enabledTargetsForKind,
    formatDaysOfWeekSummary,
    formatMinuteOfDay,
    formatShardLabel,
    formatSliceDuration,
    formatSlotDateTimeRange,
    formatSlotTimeRange,
    isDifferentTimeZone,
    jobStateBadgeClass,
    missingTargetsNotice,
    slotDisplayState,
    slotDurationSeconds as computeSlotDurationSeconds,
    type ProjectScheduleOption,
    type ScheduleView,
    type SlotDetailView,
    type SlotView,
  } from "$lib/schedule";

  interface Props {
    detail: SlotDetailView;
    projects: readonly ProjectScheduleOption[];
    browserTimeZone: string;
    now: Date;
    closeHref: string;
    onClose?: () => void;
    confirmingCancel?: boolean;
    onEditSchedule: (schedule: ScheduleView) => void;
    onEditSlot: (slot: SlotView) => void;
    onActionCompleted: () => void;
  }

  let {
    detail,
    projects,
    browserTimeZone,
    now,
    closeHref,
    onClose,
    confirmingCancel = $bindable(false),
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
  const slotDurationSeconds = $derived(computeSlotDurationSeconds(slot.startsAt, slot.endsAt));
  const projectOption = $derived(
    projects.find((candidate) => candidate.publicId === slot.projectPublicId),
  );
  const plannedSlices = $derived(
    allocateTargetSlices(slotDurationSeconds, enabledTargetsForKind(projectOption, slot.kind)),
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

  let pendingAction = $state<"start" | "cancel" | "toggle" | null>(null);
  let cancelTriggerButton = $state<HTMLButtonElement | undefined>(undefined);
  let keepSlotButton = $state<HTMLButtonElement | undefined>(undefined);

  $effect(() => {
    void slot.publicId;
    confirmingCancel = false;
  });

  async function openCancelConfirmation() {
    confirmingCancel = true;
    await tick();
    keepSlotButton?.focus();
  }

  export async function dismissCancelConfirmation() {
    if (!confirmingCancel || pendingAction === "cancel") {
      return;
    }
    confirmingCancel = false;
    await tick();
    cancelTriggerButton?.focus();
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (onClose !== undefined) {
      return;
    }
    if (event.key === "Escape" && confirmingCancel && pendingAction !== "cancel") {
      event.preventDefault();
      event.stopPropagation();
      void dismissCancelConfirmation();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<SurfaceCard as="section" ariaLabelledby="slot-detail-heading" class="space-y-5">
  <div class="flex flex-wrap items-start justify-between gap-4">
    <div class="min-w-0 space-y-1.5">
      <div class="flex flex-wrap items-center gap-2.5">
        <h2
          id="slot-detail-heading"
          tabindex="-1"
          class="text-lg font-semibold tracking-tight text-fg-primary"
        >
          {slot.projectSlug} · {batchKindLabel(slot.kind)}
        </h2>
        <span
          class={[
            "inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 font-mono text-xs",
            visual.badgeClass,
          ]}
        >
          <span aria-hidden="true" class={["h-1.5 w-1.5 rounded-full", visual.dotClass]}></span>
          {visual.label}
        </span>
        {#if slotShardLabel}
          <span
            class="rounded-full border border-violet-400/40 bg-violet-500/15 px-2.5 py-0.5 font-mono
                   text-xs text-violet-200"
          >
            {slotShardLabel}
          </span>
        {/if}
        {#if slot.status === "active" && slot.hasCrashedJob}
          <span
            class="rounded-full border border-rose-500/40 bg-rose-500/15 px-2.5 py-0.5 font-mono
                   text-xs text-rose-200"
          >
            crash found
          </span>
        {/if}
      </div>

      <p class="font-mono text-xs text-fg-secondary">
        {formatSlotDateTimeRange(slot.startsAt, slot.endsAt, browserTimeZone)} ({browserTimeZone}) ·
        {formatSliceDuration(slotDurationSeconds)} · machine
        <span class="text-fg-primary">{slot.capacityUnit}</span>
      </p>

      {#if showScheduleTz && effectiveScheduleTz}
        <p class="font-mono text-xs text-accent-hover">
          Schedule time zone: {formatSlotTimeRange(slot.startsAt, slot.endsAt, effectiveScheduleTz)}
          ({effectiveScheduleTz})
        </p>
      {/if}

      {#if schedule}
        <p class="text-xs text-fg-secondary">
          Recurring: {formatDaysOfWeekSummary(schedule.daysOfWeek)} at
          {formatMinuteOfDay(schedule.startMinuteOfDay)} ({schedule.timeZone}) ·
          {formatSliceDuration(schedule.durationSeconds)} ·
          <span class={schedule.enabled ? "text-emerald-300" : "text-amber-300"}>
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
      class="inline-flex min-h-9 items-center rounded-control border border-border-default
             bg-surface-subtle px-3 text-xs font-medium text-fg-secondary transition-colors
             hover:border-border-strong hover:text-fg-primary"
    >
      Close
    </a>
  </div>

  <div class="flex flex-wrap items-center gap-2.5">
    {#if canStartNow}
      <form
        method="POST"
        action="?/startSlotNow"
        use:enhance={() => {
          pendingAction = "start";
          return async ({ result, update }) => {
            try {
              await update();
              if (result.type !== "success") {
                onActionCompleted();
              }
            } finally {
              pendingAction = null;
            }
          };
        }}
      >
        <input type="hidden" name="slotPublicId" value={slot.publicId} />
        <button
          type="submit"
          disabled={pendingAction !== null}
          class="inline-flex min-h-10 items-center rounded-control bg-accent px-3.5 text-xs
                 font-semibold text-canvas transition-colors hover:bg-accent-hover
                 disabled:cursor-not-allowed disabled:opacity-60"
        >
          {pendingAction === "start" ? "Starting…" : "Start now"}
        </button>
      </form>
    {/if}

    {#if canCancel}
      {#if confirmingCancel}
        <div
          role="group"
          aria-label={`Confirm cancelling ${slot.projectSlug} ${slot.kind} slot`}
          class="flex flex-wrap items-center gap-2"
        >
          <form
            method="POST"
            action="?/cancelSlot"
            use:enhance={() => {
              pendingAction = "cancel";
              return async ({ result, update }) => {
                try {
                  await update();
                  confirmingCancel = false;
                  if (result.type !== "success") {
                    onActionCompleted();
                  }
                } finally {
                  pendingAction = null;
                }
              };
            }}
          >
            <input type="hidden" name="slotPublicId" value={slot.publicId} />
            <button
              type="submit"
              disabled={pendingAction !== null}
              class="inline-flex min-h-10 items-center rounded-control border border-rose-500/50
                     bg-rose-500/15 px-3.5 text-xs font-medium text-rose-200 transition-colors
                     hover:bg-rose-500/25 disabled:cursor-not-allowed disabled:opacity-60"
            >
              {pendingAction === "cancel" ? "Cancelling…" : "Confirm cancel"}
            </button>
          </form>
          <button
            bind:this={keepSlotButton}
            type="button"
            disabled={pendingAction !== null}
            onclick={() => void dismissCancelConfirmation()}
            class="inline-flex min-h-10 items-center rounded-control border border-border-default
                   bg-surface-elevated px-3.5 text-xs font-medium text-fg-primary
                   transition-colors hover:border-border-strong disabled:opacity-60"
          >
            Keep slot
          </button>
        </div>
      {:else}
        <button
          bind:this={cancelTriggerButton}
          type="button"
          disabled={pendingAction !== null}
          onclick={() => void openCancelConfirmation()}
          class="inline-flex min-h-10 items-center rounded-control border border-border-default
                 bg-surface-elevated px-3.5 text-xs font-medium text-fg-primary transition-colors
                 hover:border-rose-500/60 hover:text-rose-200 disabled:opacity-60"
        >
          {cancelLabel}
        </button>
      {/if}
    {/if}

    {#if schedule}
      <button
        type="button"
        disabled={pendingAction !== null}
        onclick={() => onEditSchedule(schedule)}
        class="inline-flex min-h-10 items-center rounded-control border border-border-default
               bg-surface-elevated px-3.5 text-xs font-medium text-fg-primary transition-colors
               hover:border-border-strong disabled:opacity-60"
      >
        Edit schedule
      </button>

      <form
        method="POST"
        action="?/setScheduleEnabled"
        use:enhance={() => {
          pendingAction = "toggle";
          return async ({ result, update }) => {
            try {
              await update();
              if (result.type !== "success") {
                onActionCompleted();
              }
            } finally {
              pendingAction = null;
            }
          };
        }}
      >
        <input type="hidden" name="schedulePublicId" value={schedule.publicId} />
        <input type="hidden" name="enabled" value={schedule.enabled ? "false" : "true"} />
        <button
          type="submit"
          disabled={pendingAction !== null}
          aria-label={schedule.enabled
            ? `Pause schedule for ${schedule.projectSlug} ${schedule.kind}`
            : `Resume schedule for ${schedule.projectSlug} ${schedule.kind}`}
          class="inline-flex min-h-10 items-center rounded-control border border-border-default
                 bg-surface-elevated px-3.5 text-xs font-medium text-fg-primary transition-colors
                 hover:border-border-strong disabled:opacity-60"
        >
          {#if pendingAction === "toggle"}
            {schedule.enabled ? "Pausing…" : "Resuming…"}
          {:else}
            {schedule.enabled ? "Pause schedule" : "Resume schedule"}
          {/if}
        </button>
      </form>
    {:else if canEditSlot}
      <button
        type="button"
        disabled={pendingAction !== null}
        onclick={() => onEditSlot(slot)}
        class="inline-flex min-h-10 items-center rounded-control border border-border-default
               bg-surface-elevated px-3.5 text-xs font-medium text-fg-primary transition-colors
               hover:border-border-strong disabled:opacity-60"
      >
        Edit slot
      </button>
    {/if}

    {#if runIdForLinks}
      <a
        href={`/runs/${runIdForLinks}`}
        class="inline-flex min-h-10 items-center rounded-control border border-border-default
               bg-surface-subtle px-3.5 font-mono text-xs font-medium text-accent
               transition-colors hover:border-border-strong hover:text-accent-hover"
      >
        Open run #{runIdForLinks}
      </a>
    {/if}
  </div>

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
                  <span
                    class="rounded-full border border-violet-400/40 bg-violet-500/15 px-2 py-0.5
                           text-[11px] text-violet-200"
                  >
                    {jobShardLabel}
                  </span>
                {/if}
              </div>
              {#if job.exitCode !== null && job.exitCode !== 0}
                <div class="text-[11px] text-rose-300">exit {job.exitCode}</div>
              {/if}
            </td>
            <td class="px-4 py-2.5">
              <span
                class={[
                  "inline-block rounded border px-2 py-0.5 font-mono text-xs",
                  jobStateBadgeClass(job.state),
                ]}
              >
                {job.state}
              </span>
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
                  aria-label={`Live log for ${job.targetName}`}
                  class="font-mono text-xs font-medium text-accent underline underline-offset-2
                         hover:text-accent-hover"
                >
                  {slot.status === "active" ? "Live log" : "View log"}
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
            <tr>
              <td class="px-4 py-2.5 font-mono text-xs text-fg-primary">{slice.target.name}</td>
              <td class="px-4 py-2.5 font-mono text-xs text-fg-secondary">
                {formatSliceDuration(slice.seconds)}
              </td>
              <td class="px-4 py-2.5 font-mono text-xs text-fg-muted">
                {(slice.target.cpuMillicores / 1000).toFixed(1)} CPU · {slice.target.memoryMib} MiB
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
</SurfaceCard>
