<script lang="ts">
  import { Button, type StatusTone } from "$lib/components/ui";
  import { jobStateLabel } from "$lib/labels";
  import {
    formatDagNodeAnnouncement,
    nextDagNodeIndex,
    type DagEdgeKind,
    type PipelineDag,
    type DagNode,
  } from "$lib/run-dag";
  import { formatDuration, type JobView } from "$lib/runs";

  interface Props {
    dag: PipelineDag;
    selectedJobId?: string | null;
    now: Date;
    onJumpToJob: (job: JobView) => void;
    onAnnounce?: (message: string) => void;
  }

  let { dag, selectedJobId = null, now, onJumpToJob, onAnnounce }: Props = $props();

  let activeJobId = $state<string | null>(null);
  const activeIndex = $derived(dag.nodes.find((node) => node.job.id === activeJobId)?.index ?? 0);
  let graphEl = $state<HTMLDivElement | undefined>(undefined);

  const dotToneClasses: Record<StatusTone, string> = {
    ok: "bg-status-ok-dot",
    error: "bg-status-error-dot",
    warning: "bg-status-warning-dot",
    info: "bg-status-info-dot",
    neutral: "bg-status-neutral-dot",
  };

  const labelToneClasses: Record<StatusTone, string> = {
    ok: "text-status-ok-text",
    error: "text-status-error-text",
    warning: "text-status-warning-text",
    info: "text-status-info-text",
    neutral: "text-status-neutral-text",
  };

  const edgeStrokeClasses: Record<DagEdgeKind, string> = {
    ok: "stroke-status-ok-dot/45",
    blocked: "stroke-status-error-dot/70",
    skipped: "stroke-status-neutral-dot/45",
    neutral: "stroke-border-strong",
  };

  function nodeCardClass(selected: boolean, appearance: DagNode["appearance"]): string {
    if (selected && appearance === "error") {
      return "border-status-error-dot bg-surface-elevated ring-2 ring-accent/40";
    }
    if (selected) {
      return "border-accent bg-surface-elevated ring-2 ring-accent/25";
    }
    if (appearance === "error") {
      return (
        "border-status-error-border bg-surface " +
        "hover:border-status-error-dot/70 hover:bg-surface-elevated"
      );
    }
    if (appearance === "skipped") {
      return (
        "border-border-subtle bg-surface/60 opacity-75 " +
        "hover:border-border-default hover:opacity-100"
      );
    }
    return "border-border-default bg-surface hover:border-border-strong hover:bg-surface-elevated";
  }

  function handleNodeKeydown(event: KeyboardEvent, index: number) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing) {
      return;
    }
    const nextIndex = nextDagNodeIndex(dag, index, event.key);
    if (nextIndex === null) {
      return;
    }
    event.preventDefault();
    if (nextIndex === index) {
      return;
    }
    const nodes = graphEl?.querySelectorAll<HTMLButtonElement>("button[data-dag-node]");
    nodes?.[nextIndex]?.focus();
    const node = dag.nodes[nextIndex];
    onAnnounce?.(formatDagNodeAnnouncement(node));
  }
</script>

<div
  bind:this={graphEl}
  role="region"
  aria-label="Pipeline dependency graph"
  class="mt-3 max-h-[50vh] overflow-auto rounded-control border border-border-subtle
           bg-canvas/70 p-2"
>
  <div
    class="relative"
    style={`width: ${dag.width}px; height: ${dag.height}px; min-width: ${dag.width}px;`}
  >
    <svg
      aria-hidden="true"
      class="pointer-events-none absolute inset-0 h-full w-full"
      viewBox={`0 0 ${dag.width} ${dag.height}`}
    >
      {#each dag.edges as edge (edge.id)}
        <path
          d={edge.path}
          fill="none"
          stroke-width="1.5"
          stroke-dasharray={edge.kind === "blocked"
            ? "5 4"
            : edge.kind === "skipped"
              ? "4 4"
              : undefined}
          data-edge-kind={edge.kind}
          class={edgeStrokeClasses[edge.kind]}
        />
      {/each}
    </svg>

    {#each dag.nodes as node (node.job.id)}
      {@const announcement = formatDagNodeAnnouncement(node)}
      {@const stateLabel = jobStateLabel(node.job.state)}
      {@const selected = selectedJobId === node.job.id}
      {@const duration = formatDuration(node.job.startedAt, node.job.finishedAt, now)}
      <div
        class="absolute"
        style={`left: ${node.x}px; top: ${node.y}px; width: ${node.width}px; ` +
          `height: ${node.height}px;`}
      >
        <Button
          type="button"
          variant="plain"
          data-dag-node
          data-job-id={node.job.id}
          data-job-state={node.job.state}
          title={announcement}
          aria-current={selected ? "true" : undefined}
          tabindex={activeIndex === node.index ? 0 : -1}
          aria-label={announcement}
          onfocus={() => {
            activeJobId = node.job.id;
          }}
          onkeydown={(event: KeyboardEvent) => handleNodeKeydown(event, node.index)}
          onclick={() => onJumpToJob(node.job)}
          class={[
            "flex h-full w-full items-center justify-between gap-2 rounded-control border " +
              "px-3 py-2 text-left",
            nodeCardClass(selected, node.appearance),
          ]}
        >
          <span class="flex min-w-0 items-center gap-2.5">
            <span
              aria-hidden="true"
              class={["h-2 w-2 shrink-0 rounded-full", dotToneClasses[node.tone]]}
            ></span>
            <span class="flex min-w-0 flex-col">
              <span
                class={[
                  "truncate font-mono text-xs font-medium",
                  node.appearance === "skipped" ? "text-fg-secondary" : "text-fg-primary",
                ]}
              >
                {node.job.name}
              </span>
              {#if node.appearance !== "skipped"}
                <span class="flex items-center gap-1.5 font-mono text-[11px]">
                  <span class={labelToneClasses[node.tone]}>{stateLabel}</span>
                  {#if node.job.exitCode !== null && node.appearance === "error"}
                    <span class="text-fg-muted">· exit {node.job.exitCode}</span>
                  {/if}
                </span>
              {/if}
            </span>
          </span>

          {#if node.appearance === "skipped"}
            <span
              class="shrink-0 rounded border border-status-neutral-border bg-status-neutral-bg
                       px-1.5 py-0.5 font-mono text-[11px] text-status-neutral-text"
            >
              {stateLabel}
            </span>
          {:else}
            <span class="shrink-0 font-mono text-xs text-fg-muted">{duration}</span>
          {/if}
        </Button>
      </div>
    {/each}
  </div>
</div>
