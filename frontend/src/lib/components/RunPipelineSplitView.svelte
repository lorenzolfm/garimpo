<script lang="ts">
  import { Button, SectionHeading, SegmentedToggle, SurfaceCard } from "$lib/components/ui";
  import RunDag, { type RerunSubmit, type RerunTarget } from "$lib/components/RunDag.svelte";
  import RunWaterfall from "$lib/components/RunWaterfall.svelte";
  import { buildRunDag, lineageForJob } from "$lib/run-dag";
  import type { WaterfallTimeline } from "$lib/run-waterfall";
  import type { JobView, RunView } from "$lib/runs";

  interface Props {
    run: RunView;
    jobs: readonly JobView[];
    now: Date;
    timeline: WaterfallTimeline;
    failedJob: JobView | null;
    selectedJobId: string | null;
    rerunning: RerunTarget | null;
    submitRerun: (getTarget: () => RerunTarget) => RerunSubmit;
    onSelectJob: (job: JobView) => void;
    onJumpToJob: (job: JobView, reason: "failure" | "waterfall") => void;
    onAnnounce?: (message: string) => void;
  }

  let {
    run,
    jobs,
    now,
    timeline,
    failedJob,
    selectedJobId,
    rerunning,
    submitRerun,
    onSelectJob,
    onJumpToJob,
    onAnnounce,
  }: Props = $props();

  let criticalPathActive = $state(false);
  let hoveredJobId = $state<string | null>(null);
  let mobileTab = $state<"dag" | "timeline">("dag");

  const dag = $derived(buildRunDag(run, jobs, now));
  const activeFocusJobId = $derived(hoveredJobId ?? selectedJobId);
  const lineage = $derived(lineageForJob(dag, activeFocusJobId));
  const focusedNode = $derived(
    activeFocusJobId !== null ? (dag.nodeById.get(activeFocusJobId) ?? null) : null,
  );
  const hasMultipleStages = $derived(dag.columns.length > 1 || dag.edges.length > 0);
  const relatedJobIds = $derived(hasMultipleStages ? (lineage?.relatedIds ?? null) : null);

  function toggleCriticalPath() {
    criticalPathActive = !criticalPathActive;
    onAnnounce?.(
      criticalPathActive
        ? `Critical path highlighted, duration ${dag.criticalPathLabel}.`
        : "Critical path highlight cleared.",
    );
  }

  function handleHoverJob(jobId: string | null) {
    hoveredJobId = jobId;
  }
</script>

<SurfaceCard
  as="section"
  padding="none"
  ariaLabelledby="run-pipeline-heading"
  class="overflow-hidden"
>
  <div
    class="flex flex-wrap items-center justify-between gap-3 border-b border-border-subtle
           bg-surface-header/60 px-4 py-2.5"
  >
    <div class="flex flex-wrap items-center gap-3">
      <SectionHeading id="run-pipeline-heading" title={`Pipeline and timeline (${jobs.length})`} />
      <Button
        type="button"
        variant="plain"
        data-critical-path-toggle
        aria-pressed={criticalPathActive}
        onclick={toggleCriticalPath}
        class={[
          "inline-flex min-h-8 items-center gap-1.5 rounded-full border px-2.5 py-1 font-mono " +
            "text-xs transition-colors",
          criticalPathActive
            ? "border-accent/60 bg-status-warning-bg text-status-warning-text"
            : "border-border-default bg-surface text-fg-secondary hover:border-border-strong " +
              "hover:text-fg-primary",
        ]}
      >
        <span
          aria-hidden="true"
          class={[
            "h-1.5 w-1.5 shrink-0 rounded-full",
            criticalPathActive ? "bg-accent" : "bg-fg-muted",
          ]}
        ></span>
        <span>Critical path · {dag.criticalPathLabel}</span>
      </Button>
      {#if focusedNode !== null && hasMultipleStages}
        <span class="hidden font-mono text-xs text-fg-muted md:inline" data-lineage-indicator>
          Showing lineage for
          <span class="font-medium text-fg-primary">{focusedNode.job.name}</span>
        </span>
      {/if}
    </div>

    <div class="flex flex-wrap items-center gap-2">
      {#if failedJob !== null}
        <Button
          type="button"
          variant="danger"
          size="sm"
          class="min-h-8"
          onclick={() => onJumpToJob(failedJob, "failure")}
        >
          Jump to first failure
        </Button>
      {/if}
    </div>
  </div>

  <div class="border-b border-border-subtle bg-surface-header/40 px-4 py-2 lg:hidden">
    <SegmentedToggle
      label="Pipeline view"
      hideLabel
      bind:value={mobileTab}
      options={[
        { value: "dag", label: "Dependency graph" },
        { value: "timeline", label: "Execution timeline" },
      ]}
      onchange={(next) => {
        onAnnounce?.(
          next === "dag" ? "Switched to dependency graph view." : "Switched to execution timeline.",
        );
      }}
    />
  </div>

  <div class="lg:hidden">
    {#if mobileTab === "dag"}
      <RunDag
        {run}
        {dag}
        {selectedJobId}
        {relatedJobIds}
        {criticalPathActive}
        {rerunning}
        {submitRerun}
        {onSelectJob}
        onHoverJob={handleHoverJob}
        {onAnnounce}
      />
    {:else}
      <RunWaterfall
        embedded
        {timeline}
        {failedJob}
        {selectedJobId}
        {relatedJobIds}
        criticalPathJobIds={dag.criticalPathJobSet}
        {criticalPathActive}
        {onJumpToJob}
        onHoverJob={handleHoverJob}
        {onAnnounce}
      />
    {/if}
  </div>

  <div class="hidden lg:grid lg:grid-cols-2 lg:divide-x lg:divide-border-subtle">
    <RunDag
      {run}
      {dag}
      {selectedJobId}
      {relatedJobIds}
      {criticalPathActive}
      {rerunning}
      {submitRerun}
      {onSelectJob}
      onHoverJob={handleHoverJob}
      {onAnnounce}
    />
    <RunWaterfall
      embedded
      {timeline}
      {failedJob}
      {selectedJobId}
      {relatedJobIds}
      criticalPathJobIds={dag.criticalPathJobSet}
      {criticalPathActive}
      {onJumpToJob}
      onHoverJob={handleHoverJob}
      {onAnnounce}
    />
  </div>
</SurfaceCard>
