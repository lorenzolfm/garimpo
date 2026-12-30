<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { runStateLabel } from "$lib/labels";
  import { stateTone } from "$lib/runs";
  import {
    formatDaysOfWeekSummary,
    formatMinuteOfDay,
    formatSliceDuration,
    isValidIanaTimeZone,
    type ScheduleView,
  } from "$lib/schedule";
  import {
    formatScheduleWindowInTimeZone,
    resolveScheduledRunsSectionState,
    type InternalPath,
  } from "./scheduled-runs-section";

  interface Props {
    schedules: readonly ScheduleView[];
    heading: string;
    headingId: string;
    manageHref: InternalPath;
    cardBody?: Snippet<[ScheduleView]>;
    browserTimeZone?: string;
    now?: Date;
  }

  let { schedules, heading, headingId, manageHref, cardBody, browserTimeZone, now }: Props =
    $props();

  let detectedTimeZone = $state("UTC");

  onMount(() => {
    try {
      const detected = Intl.DateTimeFormat().resolvedOptions().timeZone;
      if (detected && isValidIanaTimeZone(detected)) {
        detectedTimeZone = detected.trim();
      }
    } catch {
      detectedTimeZone = "UTC";
    }
  });

  const effectiveTimeZone = $derived(
    browserTimeZone && isValidIanaTimeZone(browserTimeZone)
      ? browserTimeZone.trim()
      : detectedTimeZone,
  );
  const referenceDate = $derived(now ?? new Date());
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
      {#each resolved.cards as { schedule, lastRun } (schedule.publicId)}
        {@const browserWindow = formatScheduleWindowInTimeZone(
          schedule,
          effectiveTimeZone,
          referenceDate,
        )}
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
              {#if browserWindow}
                <span class="font-mono text-fg-muted">
                  · {browserWindow} ({effectiveTimeZone})
                </span>
              {/if}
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
          {#if lastRun}
            {#if lastRun.kind === "problem"}
              <div
                class="rounded-control border border-status-error-border bg-status-error-bg px-3
                       py-2 text-xs text-status-error-text"
              >
                <div class="flex flex-wrap items-center justify-between gap-2 font-mono">
                  <span class="font-semibold">
                    {lastRun.state === "cancelled"
                      ? "Last scheduled run cancelled"
                      : "Last scheduled run failed"}
                  </span>
                  <a
                    href={lastRun.href}
                    class="text-fg-primary underline underline-offset-2 hover:decoration-2"
                  >
                    Run #{lastRun.runId} →
                  </a>
                </div>
                {#if lastRun.failureReason}
                  <p class="mt-1 wrap-anywhere text-fg-primary">
                    {lastRun.failureReason}
                  </p>
                {/if}
              </div>
            {:else}
              <div
                class="flex flex-wrap items-center justify-between gap-2 border-t
                       border-border-subtle pt-2.5 text-xs"
              >
                <div class="flex flex-wrap items-center gap-2">
                  <span class="text-fg-secondary">Last run</span>
                  <StatusBadge
                    tone={stateTone(lastRun.state)}
                    label={runStateLabel(lastRun.state)}
                    live={false}
                    size="sm"
                  />
                </div>
                <a
                  href={lastRun.href}
                  class="font-mono text-fg-primary underline underline-offset-2 hover:decoration-2"
                >
                  Run #{lastRun.runId} →
                </a>
              </div>
            {/if}
          {/if}
        </SurfaceCard>
      {/each}
    </div>
  </section>
{/if}
