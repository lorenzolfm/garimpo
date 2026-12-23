<script lang="ts">
  import { enhance } from "$app/forms";
  import {
    Button,
    HiddenInput,
    SectionHeading,
    SegmentedToggle,
    SurfaceCard,
    type StatusTone,
  } from "$lib/components/ui";
  import RunDag, { type RerunSubmit, type RerunTarget } from "$lib/components/RunDag.svelte";
  import RunWaterfall from "$lib/components/RunWaterfall.svelte";
  import { jobStateLabel } from "$lib/labels";
  import { buildRunDag, lineageForJob } from "$lib/run-dag";
  import type { WaterfallTimeline } from "$lib/run-waterfall";
  import { isRerunnableJob, stateTone, type JobView, type RunView } from "$lib/runs";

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

  const dotToneClasses: Record<StatusTone, string> = {
    ok: "bg-status-ok-dot",
    error: "bg-status-error-dot",
    warning: "bg-status-warning-dot",
    info: "bg-status-info-dot",
    neutral: "bg-status-neutral-dot",
  };

  const statusTextClasses: Record<StatusTone, string> = {
    ok: "text-status-ok-text",
    error: "text-status-error-text",
    warning: "text-status-warning-text",
    info: "text-status-info-text",
    neutral: "text-fg-muted",
  };

  const dag = $derived(buildRunDag(run, jobs, now));
  const selectedNode = $derived(
    selectedJobId !== null ? (dag.nodeById.get(selectedJobId) ?? null) : null,
  );
  const canRerunSelected = $derived(
    selectedNode !== null && run.state !== "succeeded" && isRerunnableJob(selectedNode.job.state),
  );
  const rerunningSelected = $derived(
    selectedNode !== null && rerunning?.kind === "job" && rerunning.id === selectedNode.job.id
      ? rerunning
      : null,
  );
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

  {#if selectedNode !== null && canRerunSelected}
    {@const selectedTone = stateTone(selectedNode.job.state)}
    {@const selectedLabel = jobStateLabel(selectedNode.job.state)}
    <div
      data-docked-rerun-bar
      class="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 border-b
             border-border-subtle bg-surface-header/40 px-4 py-2.5"
    >
      <div class="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 font-mono text-xs">
        <span
          aria-hidden="true"
          class={["h-2 w-2 shrink-0 rounded-full", dotToneClasses[selectedTone]]}
        ></span>
        <span class="text-fg-muted">Selected:</span>
        <span class="truncate font-semibold text-fg-primary">{selectedNode.job.name}</span>
        <span aria-hidden="true" class="text-fg-muted">·</span>
        <span class={statusTextClasses[selectedTone]}>{selectedLabel}</span>
        {#if selectedNode.job.exitCode !== null && selectedNode.job.state === "failed"}
          <span aria-hidden="true" class="text-fg-muted">·</span>
          <span class={statusTextClasses[selectedTone]}>exit {selectedNode.job.exitCode}</span>
        {/if}
        {#if hasMultipleStages}
          <span aria-hidden="true" class="text-fg-muted">·</span>
          <span class="text-fg-muted">
            {selectedNode.upstreamIds.size} upstream, {selectedNode.downstreamIds.size} downstream
          </span>
        {/if}
      </div>

      <div class="flex shrink-0 flex-wrap items-center gap-2">
        <form
          method="POST"
          action="?/rerun"
          use:enhance={submitRerun(() => ({
            kind: "job",
            id: selectedNode.job.id,
            name: selectedNode.job.name,
            includeDownstream: false,
          }))}
        >
          <HiddenInput name="jobId" value={selectedNode.job.id} />
          <HiddenInput name="includeDownstream" value="false" />
          <Button
            type="submit"
            variant="secondary"
            size="sm"
            disabled={rerunning !== null}
            aria-label={`Rerun ${selectedNode.job.name}`}
            class="min-h-8 font-mono text-xs whitespace-nowrap"
          >
            {rerunningSelected !== null && !rerunningSelected.includeDownstream
              ? "Rerunning…"
              : "Rerun"}
          </Button>
        </form>
        {#if selectedNode.downstreamIds.size > 0}
          <form
            method="POST"
            action="?/rerun"
            use:enhance={submitRerun(() => ({
              kind: "job",
              id: selectedNode.job.id,
              name: selectedNode.job.name,
              includeDownstream: true,
            }))}
          >
            <HiddenInput name="jobId" value={selectedNode.job.id} />
            <HiddenInput name="includeDownstream" value="true" />
            <Button
              type="submit"
              variant="primary"
              size="sm"
              disabled={rerunning !== null}
              aria-label={`Rerun ${selectedNode.job.name} with downstream`}
              class="min-h-8 font-mono text-xs whitespace-nowrap"
            >
              {rerunningSelected !== null && rerunningSelected.includeDownstream
                ? "Rerunning…"
                : "Rerun with downstream"}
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
        {dag}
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
</SurfaceCard>
