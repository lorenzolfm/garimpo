<script lang="ts">
  import { enhance } from "$app/forms";
  import {
    Button,
    HiddenInput,
    SectionHeading,
    SegmentedToggle,
    StatusBadge,
    SurfaceCard,
  } from "$lib/components/ui";
  import RunDag from "$lib/components/RunDag.svelte";
  import RunWaterfall from "$lib/components/RunWaterfall.svelte";
  import { buildRunDag, lineageForJob } from "$lib/run-dag";
  import type { RerunSubmit, RerunTarget } from "$lib/run-rerun";
  import type { WaterfallTimeline } from "$lib/run-waterfall";
  import { isRerunnableJob, jobStatusBadge, type JobView, type RunView } from "$lib/runs";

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
  const selectedNode = $derived(
    selectedJobId !== null ? (dag.nodeById.get(selectedJobId) ?? null) : null,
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

  <div class="grid grid-cols-1 lg:grid-cols-2 lg:divide-x lg:divide-border-subtle">
    <div class={mobileTab === "dag" ? "block" : "hidden lg:block"}>
      {#key run.id}
        <RunDag
          {dag}
          {selectedJobId}
          {relatedJobIds}
          {criticalPathActive}
          {onSelectJob}
          onHoverJob={handleHoverJob}
          {onAnnounce}
        />
      {/key}
    </div>
    <div class={mobileTab === "timeline" ? "block" : "hidden lg:block"}>
      {#key run.id}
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
      {/key}
    </div>
  </div>

  {#if selectedNode !== null}
    {@const selectedJob = selectedNode.job}
    {@const selectedJobBadge = jobStatusBadge(selectedJob)}
    {@const canRerun = run.state !== "succeeded" && isRerunnableJob(selectedJob.state)}
    {@const hasDownstream = selectedNode.downstreamIds.size > 0}
    {@const rerunningJobOnly =
      rerunning?.kind === "job" && rerunning.id === selectedJob.id && !rerunning.includeDownstream}
    {@const rerunningWithDownstream =
      rerunning?.kind === "job" && rerunning.id === selectedJob.id && rerunning.includeDownstream}
    <div
      data-split-view-action-bar
      class="flex flex-wrap items-center justify-between gap-3 border-t border-border-subtle
             bg-surface-header/60 px-4 py-2.5"
    >
      <div class="flex min-w-0 flex-wrap items-center gap-2.5">
        <span class="min-w-0 truncate font-mono text-xs font-medium text-fg-primary">
          {selectedJob.name}
        </span>
        <StatusBadge
          tone={selectedJobBadge.tone}
          label={selectedJobBadge.label}
          size="sm"
          live={false}
        />
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="secondary"
          size="sm"
          class="min-h-9 whitespace-nowrap"
          onclick={() => onJumpToJob(selectedJob, "waterfall")}
        >
          Jump to logs
        </Button>

        {#if canRerun}
          <form
            method="POST"
            action="?/rerun"
            use:enhance={submitRerun(() => ({
              kind: "job",
              id: selectedJob.id,
              name: selectedJob.name,
              includeDownstream: false,
            }))}
          >
            <HiddenInput name="jobId" value={selectedJob.id} />
            <HiddenInput name="includeDownstream" value="false" />
            <Button
              type="submit"
              variant="secondary"
              size="sm"
              disabled={rerunning !== null}
              aria-label={`Rerun job ${selectedJob.name}`}
              class="min-h-9 whitespace-nowrap"
            >
              {rerunningJobOnly ? "Rerunning…" : "Rerun job"}
            </Button>
          </form>

          {#if hasDownstream}
            <form
              method="POST"
              action="?/rerun"
              use:enhance={submitRerun(() => ({
                kind: "job",
                id: selectedJob.id,
                name: selectedJob.name,
                includeDownstream: true,
              }))}
            >
              <HiddenInput name="jobId" value={selectedJob.id} />
              <HiddenInput name="includeDownstream" value="true" />
              <Button
                type="submit"
                variant="warning"
                size="sm"
                disabled={rerunning !== null}
                aria-label={`Rerun ${selectedJob.name} with downstream`}
                class="min-h-9 whitespace-nowrap"
              >
                {rerunningWithDownstream ? "Rerunning…" : "Rerun with downstream"}
              </Button>
            </form>
          {/if}
        {/if}
      </div>
    </div>
  {/if}
</SurfaceCard>
