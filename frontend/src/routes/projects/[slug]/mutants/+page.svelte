<script lang="ts">
  import MutationReport from "$lib/components/MutationReport.svelte";
  import ShardCoverageBar from "$lib/components/ShardCoverageBar.svelte";
  import { StatusBadge, SurfaceCard } from "$lib/components/ui";
  import { formatDaysOfWeekSummary, formatMinuteOfDay, formatSliceDuration } from "$lib/schedule";
  import type { PageProps } from "./$types";

  let { data }: PageProps = $props();
</script>

<div class="space-y-6">
  {#if data.schedules.length > 0}
    <section aria-labelledby="shard-coverage-heading" class="space-y-3">
      <div class="flex flex-wrap items-baseline justify-between gap-2">
        <h2 id="shard-coverage-heading" class="text-lg font-semibold">
          Mutation shard rotation &amp; cycle coverage
        </h2>
        <a href="/schedule" class="font-mono text-xs text-accent hover:underline">
          Manage schedule →
        </a>
      </div>
      <div class="grid grid-cols-1 gap-3 lg:grid-cols-2">
        {#each data.schedules as schedule (schedule.publicId)}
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
            {#if schedule.shardCoverage}
              <ShardCoverageBar coverage={schedule.shardCoverage} />
            {/if}
          </SurfaceCard>
        {/each}
      </div>
    </section>
  {/if}

  <div class="space-y-4">
    <h2 class="text-lg font-semibold">Latest mutation results by target</h2>
    {#each data.reports as report (report.jobId)}
      <MutationReport {report} projectPage />
    {:else}
      <p class="text-sm text-fg-secondary">
        No mutation results yet. <a href="/schedule" class="text-accent">Book a mutation slot</a>
      </p>
    {/each}
  </div>
</div>
