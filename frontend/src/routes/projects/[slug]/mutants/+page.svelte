<script lang="ts">
  import { afterNavigate } from "$app/navigation";
  import MutationReport from "$lib/components/MutationReport.svelte";
  import CreateInsightDrawer from "$lib/components/performance/CreateInsightDrawer.svelte";
  import ShardCoverageBar from "$lib/components/ShardCoverageBar.svelte";
  import { AlertBanner, Button, StatusBadge, SurfaceCard } from "$lib/components/ui";
  import {
    buildClusterInsightDraft,
    type MutantClusterView,
    type MutationClusterInsightDraft,
  } from "$lib/mutants";
  import { formatDaysOfWeekSummary, formatMinuteOfDay, formatSliceDuration } from "$lib/schedule";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();

  let insightDraft = $state<MutationClusterInsightDraft | null>(null);

  const mutationInsightsHref = $derived(
    `/insights?project=${encodeURIComponent(data.project.slug)}&signal=mutation`,
  );
  const manageMutationScheduleHref = $derived(
    `/schedule?project=${encodeURIComponent(data.project.slug)}&kind=mutation&book=0`,
  );
  const bookMutationSlotHref = $derived(
    `/schedule?project=${encodeURIComponent(data.project.slug)}&kind=mutation`,
  );

  const createdInsight = $derived(form && "created" in form && form.created ? form.created : null);
  const createdInsightHref = $derived(
    createdInsight && createdInsight.metric !== "mutation_cluster_survivors"
      ? `/insights?project=${encodeURIComponent(data.project.slug)}`
      : mutationInsightsHref,
  );
  const createdInsightLinkLabel = $derived(
    createdInsight && createdInsight.metric !== "mutation_cluster_survivors"
      ? "Open project insights →"
      : "Open mutation insights →",
  );

  afterNavigate(() => {
    insightDraft = null;
  });

  function openInsightDrawer(cluster: MutantClusterView, target: string): void {
    insightDraft = buildClusterInsightDraft(cluster, target);
  }
</script>

<div class="space-y-6">
  {#if data.schedules.length > 0}
    <section aria-labelledby="shard-coverage-heading" class="space-y-3">
      <div class="flex flex-wrap items-baseline justify-between gap-2">
        <h2 id="shard-coverage-heading" class="text-lg font-semibold">
          Mutation shard rotation &amp; cycle coverage
        </h2>
        <a href={manageMutationScheduleHref} class="font-mono text-xs text-accent hover:underline">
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
            {#if schedule.lastRun && schedule.lastRun.state === "failed"}
              <div
                class="rounded-control border border-status-error-border bg-status-error-bg px-3
                       py-2 text-xs text-status-error-text"
              >
                <div class="flex flex-wrap items-center justify-between gap-2 font-mono">
                  <span class="font-semibold">Last scheduled run failed</span>
                  <a
                    href={`/runs/${schedule.lastRun.runId}`}
                    class="text-accent underline underline-offset-2 hover:text-accent-hover"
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

  <div class="space-y-4">
    <div class="flex flex-wrap items-baseline justify-between gap-2">
      <h2 class="text-lg font-semibold">Latest mutation results by target</h2>
      <a href={mutationInsightsHref} class="font-mono text-xs text-accent hover:underline">
        Mutation insights →
      </a>
    </div>

    {#if createdInsight}
      <AlertBanner tone="ok" title="Insight added to Stitch-Loop">
        {#snippet action()}
          <Button href={createdInsightHref} variant="secondary" size="sm">
            {createdInsightLinkLabel}
          </Button>
        {/snippet}
        <p class="text-xs text-fg-secondary">
          Created <span class="font-mono text-fg-primary">{createdInsight.title}</span> for
          <span class="font-mono text-fg-primary">{data.project.slug}</span>.
        </p>
      </AlertBanner>
    {/if}

    {#each data.reports as report (report.jobId)}
      <MutationReport {report} projectPage onCreateInsight={openInsightDrawer} />
    {:else}
      <p class="text-sm text-fg-secondary">
        No mutation results yet.
        <a href={bookMutationSlotHref} class="text-accent">Book a mutation slot</a>
      </p>
    {/each}
  </div>

  {#if insightDraft}
    <CreateInsightDrawer
      projectSlug={data.project.slug}
      checkNames={[]}
      machineNames={[]}
      allowedMetrics={["mutation_cluster_survivors"]}
      initialMetric={insightDraft.metric}
      initialScope={insightDraft.scope}
      initialTitle={insightDraft.title}
      initialAction={insightDraft.action}
      formAction="?/createInsight"
      onclose={() => (insightDraft = null)}
    />
  {/if}
</div>
