<script lang="ts">
  import type { Snippet } from "svelte";
  import { StatusBadge, SurfaceCard } from "$lib/components/ui";
  import {
    formatDaysOfWeekSummary,
    formatMinuteOfDay,
    formatSliceDuration,
    type ScheduleView,
  } from "$lib/schedule";
  import { resolveScheduledRunsSectionState, type InternalPath } from "./scheduled-runs-section";

  interface Props {
    schedules: readonly ScheduleView[];
    heading: string;
    headingId: string;
    manageHref: InternalPath;
    cardBody?: Snippet<[ScheduleView]>;
  }

  let { schedules, heading, headingId, manageHref, cardBody }: Props = $props();

  const resolved = $derived(
    resolveScheduledRunsSectionState({ schedules, heading, headingId, manageHref, cardBody }),
  );
</script>

{#if resolved.cards.length > 0}
  <section aria-labelledby={resolved.headingId} class="space-y-3">
    <div class="flex flex-wrap items-baseline justify-between gap-2">
      <h2 id={resolved.headingId} class="text-lg font-semibold tracking-tight text-fg-primary">
        {resolved.heading}
      </h2>
      <a
        href={resolved.manageHref}
        class="font-mono text-xs text-fg-primary underline underline-offset-2 hover:decoration-2"
      >
        Manage schedule →
      </a>
    </div>
    <div class="grid grid-cols-1 gap-3 lg:grid-cols-2">
      {#each resolved.cards as { schedule, failedLastRun } (schedule.publicId)}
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
          {#if failedLastRun}
            <div
              class="rounded-control border border-status-error-border bg-status-error-bg px-3
                     py-2 text-xs text-status-error-text"
            >
              <div class="flex flex-wrap items-center justify-between gap-2 font-mono">
                <span class="font-semibold">Last scheduled run failed</span>
                <a
                  href={failedLastRun.href}
                  class="text-fg-primary underline underline-offset-2 hover:decoration-2"
                >
                  Run #{failedLastRun.runId} →
                </a>
              </div>
              {#if failedLastRun.failureReason}
                <p class="mt-1 wrap-anywhere text-fg-primary">
                  {failedLastRun.failureReason}
                </p>
              {/if}
            </div>
          {/if}
        </SurfaceCard>
      {/each}
    </div>
  </section>
{/if}
