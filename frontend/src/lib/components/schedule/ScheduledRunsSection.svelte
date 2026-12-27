<script lang="ts">
  import type { Snippet } from "svelte";
  import { StatusBadge, SurfaceCard } from "$lib/components/ui";
  import {
    formatDaysOfWeekSummary,
    formatMinuteOfDay,
    formatSliceDuration,
    type ScheduleView,
  } from "$lib/schedule";

  interface Props {
    schedules: readonly ScheduleView[];
    heading: string;
    headingId: string;
    manageHref: string;
    headingClass?: string;
    cardBody?: Snippet<[ScheduleView]>;
  }

  let {
    schedules,
    heading,
    headingId,
    manageHref,
    headingClass = "text-lg font-semibold tracking-tight text-fg-primary",
    cardBody,
  }: Props = $props();
</script>

{#if schedules.length > 0}
  <section aria-labelledby={headingId} class="space-y-3">
    <div class="flex flex-wrap items-baseline justify-between gap-2">
      <h2 id={headingId} class={headingClass}>
        {heading}
      </h2>
      <a
        href={manageHref}
        class="font-mono text-xs text-fg-primary underline underline-offset-2 hover:decoration-2"
      >
        Manage schedule →
      </a>
    </div>
    <div class="grid grid-cols-1 gap-3 lg:grid-cols-2">
      {#each schedules as schedule (schedule.publicId)}
        <SurfaceCard as="div" class="space-y-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex flex-wrap items-center gap-2 text-xs text-fg-secondary">
              <span class="font-mono font-semibold text-fg-primary">
                {schedule.capacityUnit}
              </span>
              <span>· {formatDaysOfWeekSummary(schedule.daysOfWeek)}</span>
              <span class="font-mono">
                at {formatMinuteOfDay(schedule.startMinuteOfDay)} ({schedule.timeZone})
              </span>
              <span class="font-mono">· {formatSliceDuration(schedule.durationSeconds)}</span>
            </div>
            <StatusBadge
              tone={schedule.enabled ? "ok" : "neutral"}
              label={schedule.enabled ? "Active" : "Paused"}
              live={false}
              size="sm"
            />
          </div>
          {#if cardBody}
            {@render cardBody(schedule)}
          {/if}
          {#if schedule.lastRun && schedule.lastRun.state === "failed"}
            <div
              class="rounded-control border border-status-error-border bg-status-error-bg px-3
                     py-2 text-xs text-status-error-text"
            >
              <div class="flex flex-wrap items-center justify-between gap-2 font-mono">
                <span class="font-semibold">Last scheduled run failed</span>
                <a
                  href={`/runs/${schedule.lastRun.runId}`}
                  class="text-fg-primary underline underline-offset-2 hover:decoration-2"
                >
                  Run #{schedule.lastRun.runId} →
                </a>
              </div>
              {#if schedule.lastRun.failureReason}
                <p class="mt-1 wrap-anywhere text-fg-primary">
                  {schedule.lastRun.failureReason}
                </p>
              {/if}
            </div>
          {/if}
        </SurfaceCard>
      {/each}
    </div>
  </section>
{/if}
