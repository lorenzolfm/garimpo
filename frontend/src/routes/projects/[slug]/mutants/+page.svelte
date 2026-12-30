<script lang="ts">
  import { afterNavigate } from "$app/navigation";
  import MutationReport from "$lib/components/MutationReport.svelte";
  import CreateInsightDrawer from "$lib/components/performance/CreateInsightDrawer.svelte";
  import ScheduledRunsSection from "$lib/components/schedule/ScheduledRunsSection.svelte";
  import type { InternalPath } from "$lib/components/schedule/scheduled-runs-section";
  import ShardCoverageBar from "$lib/components/ShardCoverageBar.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import { itemHref, kindHref } from "$lib/inbox";
  import {
    buildClusterInsightDraft,
    type MutantClusterView,
    type MutationClusterInsightDraft,
  } from "$lib/mutants";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();

  let insightDraft = $state<MutationClusterInsightDraft | null>(null);

  const manageMutationScheduleHref = $derived<InternalPath>(
    `/schedule?project=${encodeURIComponent(data.project.slug)}&kind=mutation&book=0`,
  );
  const bookMutationSlotHref = $derived(
    `/schedule?project=${encodeURIComponent(data.project.slug)}&kind=mutation`,
  );

  const createdInsight = $derived(form && "created" in form && form.created ? form.created : null);

  afterNavigate(() => {
    insightDraft = null;
  });

  function openInsightDrawer(cluster: MutantClusterView, target: string): void {
    insightDraft = buildClusterInsightDraft(cluster, target);
  }
</script>

<div class="space-y-6">
  <ScheduledRunsSection
    schedules={data.schedules}
    heading="Mutation shard rotation & cycle coverage"
    headingId="shard-coverage-heading"
    manageHref={manageMutationScheduleHref}
  >
    {#snippet cardBody(schedule)}
      {#if schedule.shardCoverage}
        <ShardCoverageBar coverage={schedule.shardCoverage} />
      {/if}
    {/snippet}
  </ScheduledRunsSection>

  <div class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <h2 class="text-lg font-semibold">Latest mutation results by target</h2>
      <div class="flex flex-wrap items-center gap-3">
        <a
          href={kindHref("insight", data.project.slug)}
          class="font-mono text-xs text-fg-primary underline underline-offset-2 hover:decoration-2"
        >
          CI insights in the inbox →
        </a>
        <Button href={bookMutationSlotHref} variant="primary" size="sm" class="min-h-9 gap-1.5">
          <span aria-hidden="true">+</span>
          <span>Book a mutation slot</span>
        </Button>
      </div>
    </div>

    {#if createdInsight}
      <AlertBanner tone="ok" title="Insight added">
        {#snippet action()}
          <Button
            href={itemHref({ kind: "insight", id: createdInsight.id })}
            variant="secondary"
            size="sm"
          >
            Open the insight →
          </Button>
        {/snippet}
        <p class="text-xs text-fg-secondary">
          Created <span class="font-mono text-fg-primary">{createdInsight.title}</span> for
          <span class="font-mono text-fg-primary">{data.project.slug}</span>.
        </p>
      </AlertBanner>
    {/if}

    {#each data.reports as report (report.jobId)}
      <MutationReport
        {report}
        projectPage
        projectVisibility={data.project.visibility}
        projectRepository={data.project.repository}
        onCreateInsight={openInsightDrawer}
      />
    {:else}
      <p class="text-sm text-fg-secondary">
        No mutation results yet.
        <a
          href={bookMutationSlotHref}
          class="text-fg-primary underline underline-offset-2 hover:decoration-2"
          >Book a mutation slot</a
        >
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
