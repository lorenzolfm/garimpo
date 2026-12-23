<script lang="ts">
  import { enhance } from "$app/forms";
  import {
    Button,
    HiddenInput,
    SectionHeading,
    SegmentedToggle,
    SurfaceCard,
  } from "$lib/components/ui";
  import RunDag from "$lib/components/RunDag.svelte";
  import RunWaterfall from "$lib/components/RunWaterfall.svelte";
  import { buildDagLiveOverlay, buildDagTopology, lineageForJob } from "$lib/run-dag";
  import type { RerunSubmit, RerunTarget } from "$lib/run-rerun";
  import {
    buildWaterfallLiveOverlay,
    buildWaterfallStaticModel,
    evaluateRunTimings,
    type LiveRunTimings,
    type WaterfallLiveOverlay,
    type WaterfallStaticModel,
    type WaterfallTimeline,
  } from "$lib/run-waterfall";
  import { isRerunnableJob, jobStatusBadge, type JobView, type RunView } from "$lib/runs";
  import { STATUS_DOT_CLASSES, STATUS_TEXT_CLASSES } from "$lib/status-tone-classes";

  interface Props {
    run: RunView;
    jobs: readonly JobView[];
    now: Date;
    timeline?: WaterfallTimeline;
    waterfallStatic?: WaterfallStaticModel;
    liveTimings?: LiveRunTimings;
    waterfallOverlay?: WaterfallLiveOverlay;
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
    timeline = undefined,
    waterfallStatic = undefined,
    liveTimings = undefined,
    waterfallOverlay = undefined,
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

  const dagTopology = $derived(buildDagTopology(jobs));
  const resolvedWaterfallStatic = $derived(waterfallStatic ?? buildWaterfallStaticModel(run, jobs));
  const resolvedLiveTimings = $derived(
    liveTimings ?? evaluateRunTimings(resolvedWaterfallStatic, now),
  );
  const resolvedWaterfallOverlay = $derived(
    waterfallOverlay ??
      (timeline === undefined
        ? buildWaterfallLiveOverlay(resolvedWaterfallStatic, resolvedLiveTimings)
        : undefined),
  );
  const dagOverlay = $derived(buildDagLiveOverlay(dagTopology, resolvedLiveTimings));
  const rerunnableNode = $derived.by(() => {
    if (selectedJobId === null || run.state === "succeeded") {
      return null;
    }
    const node = dagTopology.nodeById.get(selectedJobId);
    return node !== undefined && isRerunnableJob(node.job.state) ? node : null;
  });
  const rerunningNode = $derived(
    rerunning?.kind === "job" && rerunning.id === rerunnableNode?.job.id ? rerunning : null,
  );
  const activeFocusJobId = $derived(hoveredJobId ?? selectedJobId);
  const lineage = $derived(lineageForJob(dagTopology, activeFocusJobId));
  const focusedNode = $derived(
    activeFocusJobId !== null ? (dagTopology.nodeById.get(activeFocusJobId) ?? null) : null,
  );
  const hasMultipleStages = $derived(
    dagTopology.columns.length > 1 || dagTopology.edges.length > 0,
  );
  const relatedJobIds = $derived(hasMultipleStages ? (lineage?.relatedIds ?? null) : null);

  function toggleCriticalPath() {
    criticalPathActive = !criticalPathActive;
    onAnnounce?.(
      criticalPathActive
        ? `Critical path highlighted, duration ${dagOverlay.criticalPathLabel}.`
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
        <span>Critical path · {dagOverlay.criticalPathLabel}</span>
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

  {#if rerunnableNode !== null}
    {@const job = rerunnableNode.job}
    {@const { tone: selectedTone, label: selectedLabel } = jobStatusBadge(job)}
    <div
      data-docked-rerun-bar
      class="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 border-b
             border-border-subtle bg-surface-header/40 px-4 py-2.5"
    >
      <div class="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 font-mono text-xs">
        <span
          aria-hidden="true"
          class={["h-2 w-2 shrink-0 rounded-full", STATUS_DOT_CLASSES[selectedTone]]}
        ></span>
        <span class="text-fg-muted">Selected:</span>
        <span title={job.name} class="truncate font-semibold text-fg-primary">{job.name}</span>
        <span aria-hidden="true" class="text-fg-muted">·</span>
        <span class={STATUS_TEXT_CLASSES[selectedTone]}>{selectedLabel}</span>
        {#if job.exitCode !== null && job.state === "failed"}
          <span aria-hidden="true" class="text-fg-muted">·</span>
          <span class={STATUS_TEXT_CLASSES[selectedTone]}>exit {job.exitCode}</span>
        {/if}
        {#if hasMultipleStages}
          <span aria-hidden="true" class="text-fg-muted">·</span>
          <span class="text-fg-muted">
            {rerunnableNode.upstreamIds.size} upstream,
            {rerunnableNode.downstreamIds.size} downstream
          </span>
        {/if}
      </div>

      <div class="flex shrink-0 flex-wrap items-center gap-2">
        <form
          method="POST"
          action="?/rerun"
          use:enhance={submitRerun(() => ({
            kind: "job",
            id: job.id,
            name: job.name,
            includeDownstream: false,
          }))}
        >
          <HiddenInput name="jobId" value={job.id} />
          <HiddenInput name="includeDownstream" value="false" />
          <Button
            type="submit"
            variant="secondary"
            size="sm"
            disabled={rerunning !== null}
            aria-label={`Rerun ${job.name}`}
            class="min-h-8 font-mono text-xs whitespace-nowrap"
          >
            {rerunningNode?.includeDownstream === false ? "Rerunning…" : "Rerun"}
          </Button>
        </form>
        {#if rerunnableNode.downstreamIds.size > 0}
          <form
            method="POST"
            action="?/rerun"
            use:enhance={submitRerun(() => ({
              kind: "job",
              id: job.id,
              name: job.name,
              includeDownstream: true,
            }))}
          >
            <HiddenInput name="jobId" value={job.id} />
            <HiddenInput name="includeDownstream" value="true" />
            <Button
              type="submit"
              variant="warning"
              size="sm"
              disabled={rerunning !== null}
              aria-label={`Rerun ${job.name} with downstream`}
              class="min-h-8 font-mono text-xs whitespace-nowrap"
            >
              {rerunningNode?.includeDownstream === true ? "Rerunning…" : "Rerun with downstream"}
            </Button>
          </form>
        {/if}
      </div>
    </div>
  {/if}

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
      <RunDag
        topology={dagTopology}
        overlay={dagOverlay}
        {selectedJobId}
        {relatedJobIds}
        {criticalPathActive}
        {onSelectJob}
        onHoverJob={handleHoverJob}
        {onAnnounce}
      />
    </div>
    <div class={mobileTab === "timeline" ? "block" : "hidden lg:block"}>
      {#key run.id}
        <RunWaterfall
          embedded
          staticModel={resolvedWaterfallOverlay !== undefined ? resolvedWaterfallStatic : undefined}
          overlay={resolvedWaterfallOverlay}
          {timeline}
          {failedJob}
          {selectedJobId}
          {relatedJobIds}
          criticalPathJobIds={dagOverlay.criticalPathJobSet}
          {criticalPathActive}
          {onJumpToJob}
          onHoverJob={handleHoverJob}
          {onAnnounce}
        />
      {/key}
    </div>
  </div>
</SurfaceCard>
