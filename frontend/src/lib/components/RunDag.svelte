<script lang="ts">
  import { enhance } from "$app/forms";
  import { Button, HiddenInput, type StatusTone } from "$lib/components/ui";
  import { jobStateLabel } from "$lib/labels";
  import {
    nextDagNodeId,
    type DagLiveOverlay,
    type DagTopology,
    type StaticDagEdge,
  } from "$lib/run-dag";
  import { isRerunnableJob, stateTone, type JobView, type RunView } from "$lib/runs";

  export type RerunSubmit = NonNullable<Parameters<typeof enhance>[1]>;

  export type RerunTarget =
    | { kind: "job"; id: string; name: string; includeDownstream: boolean }
    | { kind: "failed_only" | "all" };

  interface Props {
    run: RunView;
    topology: DagTopology;
    overlay: DagLiveOverlay;
    selectedJobId: string | null;
    relatedJobIds: ReadonlySet<string> | null;
    criticalPathActive: boolean;
    rerunning: RerunTarget | null;
    submitRerun: (getTarget: () => RerunTarget) => RerunSubmit;
    onSelectJob: (job: JobView) => void;
    onHoverJob: (jobId: string | null) => void;
    onAnnounce?: (message: string) => void;
  }

  let {
    run,
    topology,
    overlay,
    selectedJobId,
    relatedJobIds,
    criticalPathActive,
    rerunning,
    submitRerun,
    onSelectJob,
    onHoverJob,
    onAnnounce,
  }: Props = $props();

  let graphContainerEl = $state<HTMLDivElement | undefined>(undefined);
  let focusedJobId = $state<string | null>(null);
  let measuredSize = $state({ width: 580, height: 240 });
  let measuredPorts = $state<Record<string, { leftX: number; rightX: number; centerY: number }>>(
    {},
  );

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

  const columnCount = $derived(Math.max(1, topology.columns.length));
  const activeFocusId = $derived(
    (focusedJobId !== null && topology.nodeById.has(focusedJobId) ? focusedJobId : null) ??
      (selectedJobId !== null && topology.nodeById.has(selectedJobId) ? selectedJobId : null) ??
      topology.nodes[0]?.job.id ??
      null,
  );
  const layoutKey = $derived(
    topology.columns.map((column) => column.nodes.map((node) => node.job.id).join(",")).join("|") +
      `::${selectedJobId ?? ""}::${run.state === "succeeded" ? "s" : "r"}`,
  );

  function measureGraph() {
    if (!graphContainerEl) {
      return;
    }
    const containerRect = graphContainerEl.getBoundingClientRect();
    if (containerRect.width <= 0 || containerRect.height <= 0) {
      return;
    }
    const nextPorts: Record<string, { leftX: number; rightX: number; centerY: number }> = {};
    const cards = graphContainerEl.querySelectorAll<HTMLElement>("[data-dag-node-card]");
    for (const card of cards) {
      const id = card.dataset.dagNodeCard;
      if (!id) {
        continue;
      }
      const rect = card.getBoundingClientRect();
      nextPorts[id] = {
        leftX: rect.left - containerRect.left,
        rightX: rect.right - containerRect.left,
        centerY: rect.top - containerRect.top + rect.height / 2,
      };
    }
    measuredSize = {
      width: Math.max(1, Math.round(containerRect.width)),
      height: Math.max(1, Math.round(containerRect.height)),
    };
    measuredPorts = nextPorts;
  }

  $effect(() => {
    const container = graphContainerEl;
    if (!container || typeof ResizeObserver === "undefined") {
      return;
    }
    measureGraph();
    const observer = new ResizeObserver(() => {
      measureGraph();
    });
    observer.observe(container);
    return () => {
      observer.disconnect();
    };
  });

  $effect(() => {
    void layoutKey;
    if (!graphContainerEl) {
      return;
    }
    measureGraph();
  });

  function fallbackPort(
    column: number,
    row: number,
  ): {
    leftX: number;
    rightX: number;
    centerY: number;
  } {
    const colCount = Math.max(1, topology.columns.length);
    const colNodes = topology.columns[column]?.nodes.length ?? 1;
    const maxGap = colCount > 1 ? Math.floor((measuredSize.width - colCount) / (colCount - 1)) : 0;
    const gap = Math.max(0, Math.min(24, maxGap));
    const colWidth = Math.max(1, (measuredSize.width - gap * Math.max(0, colCount - 1)) / colCount);
    const leftX = column * (colWidth + gap);
    const rightX = leftX + colWidth;
    const stepY = measuredSize.height / (colNodes + 1);
    const centerY = stepY * (row + 1);
    return { leftX, rightX, centerY };
  }

  function edgePath(edge: StaticDagEdge): string {
    const fromPort = measuredPorts[edge.fromJobId] ?? fallbackPort(edge.fromColumn, edge.fromRow);
    const toPort = measuredPorts[edge.toJobId] ?? fallbackPort(edge.toColumn, edge.toRow);
    const x1 = fromPort.rightX;
    const y1 = fromPort.centerY;
    const x2 = toPort.leftX;
    const y2 = toPort.centerY;
    const dx = Math.max(20, Math.abs(x2 - x1) * 0.5);
    const c1x = (x1 + dx).toFixed(1);
    const c2x = (x2 - dx).toFixed(1);
    return (
      `M ${x1.toFixed(1)} ${y1.toFixed(1)} ` +
      `C ${c1x} ${y1.toFixed(1)}, ${c2x} ${y2.toFixed(1)}, ${x2.toFixed(1)} ${y2.toFixed(1)}`
    );
  }

  function edgeVisuals(edge: StaticDagEdge): {
    stroke: string;
    strokeWidth: number;
    dasharray: string | undefined;
    opacity: number;
    className: string;
  } {
    const isCritical = criticalPathActive && overlay.criticalPathEdgeIds.has(edge.id);
    const isRelated =
      relatedJobIds === null ||
      (relatedJobIds.has(edge.fromJobId) && relatedJobIds.has(edge.toJobId));

    if (isCritical) {
      return {
        stroke: "var(--color-accent)",
        strokeWidth: 2,
        dasharray: undefined,
        opacity: isRelated ? 1 : 0.45,
        className: "dag-critical-edge",
      };
    }
    if (edge.isFailurePropagation && isRelated) {
      return {
        stroke: "var(--color-status-error-dot)",
        strokeWidth: 1.75,
        dasharray: "4 3",
        opacity: 0.95,
        className: "dag-failure-edge",
      };
    }
    if (!isRelated) {
      return {
        stroke: "var(--color-border-strong)",
        strokeWidth: 1.25,
        dasharray: undefined,
        opacity: 0.25,
        className: "",
      };
    }
    return {
      stroke: "var(--color-border-strong)",
      strokeWidth: 1.5,
      dasharray: undefined,
      opacity: 0.8,
      className: "",
    };
  }

  function handleNodeKeydown(event: KeyboardEvent, jobId: string) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing) {
      return;
    }
    const nextId = nextDagNodeId(topology, jobId, event.key);
    if (nextId === null) {
      return;
    }
    event.preventDefault();
    if (nextId === jobId) {
      return;
    }
    const buttons = graphContainerEl?.querySelectorAll<HTMLButtonElement>("button[data-dag-node]");
    const targetButton = buttons
      ? Array.from(buttons).find((button) => button.dataset.dagNode === nextId)
      : undefined;
    focusedJobId = nextId;
    targetButton?.focus();
    const nextNode = topology.nodeById.get(nextId);
    if (nextNode) {
      onHoverJob(nextId);
      const upstreamCount = nextNode.upstreamIds.size;
      const downstreamCount = nextNode.downstreamIds.size;
      onAnnounce?.(
        `${nextNode.job.name}, ${jobStateLabel(nextNode.job.state)}, ` +
          `${upstreamCount} upstream, ${downstreamCount} downstream.`,
      );
    }
  }
</script>

<div class="flex flex-col p-4">
  <div class="mb-3 flex items-center justify-between gap-2">
    <span class="font-mono text-[11px] font-medium tracking-wider text-fg-secondary uppercase">
      Dependency graph
    </span>
    <span class="font-mono text-[11px] text-fg-muted">
      {topology.columns.length}
      {topology.columns.length === 1 ? "stage" : "stages"} · {topology.nodes.length}
      {topology.nodes.length === 1 ? "job" : "jobs"}
    </span>
  </div>

  <div class="overflow-x-auto pb-1">
    <div
      bind:this={graphContainerEl}
      role="group"
      aria-label="Job dependency graph"
      class="relative flex min-h-[15.5rem] items-center"
      style={`min-width: ${columnCount * 11}rem;`}
    >
      <svg
        aria-hidden="true"
        class="pointer-events-none absolute inset-0 h-full w-full overflow-visible"
        viewBox={`0 0 ${measuredSize.width} ${measuredSize.height}`}
        preserveAspectRatio="none"
      >
        {#each topology.edges as edge (edge.id)}
          {@const style = edgeVisuals(edge)}
          {@const edgeCritical = criticalPathActive && overlay.criticalPathEdgeIds.has(edge.id)}
          <path
            d={edgePath(edge)}
            fill="none"
            stroke={style.stroke}
            stroke-width={style.strokeWidth}
            stroke-dasharray={style.dasharray}
            opacity={style.opacity}
            class={style.className}
            data-dag-edge={edge.id}
            data-critical-path={edgeCritical ? "true" : undefined}
            data-failure-edge={edge.isFailurePropagation ? "true" : undefined}
          />
        {/each}
      </svg>

      <div
        class="relative z-10 grid w-full items-center gap-6"
        style={`grid-template-columns: repeat(${columnCount}, minmax(0, 1fr));`}
      >
        {#each topology.columns as column (column.index)}
          <div class="flex flex-col justify-center gap-3 py-1" data-dag-column={column.index}>
            {#each column.nodes as node (node.job.id)}
              {@const tone = stateTone(node.job.state)}
              {@const label = jobStateLabel(node.job.state)}
              {@const durationLabel = overlay.nodeDurations[node.index]?.durationLabel ?? "—"}
              {@const isSelected = selectedJobId === node.job.id}
              {@const isDimmed = relatedJobIds !== null && !relatedJobIds.has(node.job.id)}
              {@const isCritical =
                criticalPathActive && overlay.criticalPathJobSet.has(node.job.id)}
              {@const canRerun = run.state !== "succeeded" && isRerunnableJob(node.job.state)}
              {@const hasDownstream = node.downstreamIds.size > 0}
              {@const rerunningThis = rerunning?.kind === "job" && rerunning.id === node.job.id}
              <div
                class={[
                  "flex flex-col transition-opacity duration-150",
                  isDimmed ? "opacity-45" : "opacity-100",
                ]}
                data-dag-dimmed={isDimmed ? "true" : undefined}
              >
                <div data-dag-node-card={node.job.id}>
                  <Button
                    type="button"
                    variant="plain"
                    fullWidth
                    data-dag-node={node.job.id}
                    data-critical-node={isCritical ? "true" : undefined}
                    aria-current={isSelected ? "true" : undefined}
                    tabindex={activeFocusId === node.job.id ? 0 : -1}
                    aria-label={`${node.job.name}, ${label}, ${durationLabel}, ` +
                      `${node.upstreamIds.size} upstream, ${node.downstreamIds.size} downstream`}
                    onmouseenter={() => onHoverJob(node.job.id)}
                    onmouseleave={() => onHoverJob(null)}
                    onfocus={() => {
                      focusedJobId = node.job.id;
                      onHoverJob(node.job.id);
                    }}
                    onblur={() => onHoverJob(null)}
                    onkeydown={(event: KeyboardEvent) => handleNodeKeydown(event, node.job.id)}
                    onclick={() => onSelectJob(node.job)}
                    class={[
                      "block rounded-control border p-2.5 text-left transition-colors",
                      isSelected
                        ? "border-accent bg-surface-elevated ring-2 ring-accent/35"
                        : isCritical
                          ? "border-accent/60 bg-surface hover:bg-surface-elevated"
                          : "border-border-default bg-surface hover:border-border-strong " +
                            "hover:bg-surface-elevated",
                    ]}
                  >
                    <span class="flex items-center justify-between gap-1.5">
                      <span class="flex min-w-0 items-center gap-1.5">
                        <span
                          aria-hidden="true"
                          class={["h-2 w-2 shrink-0 rounded-full", dotToneClasses[tone]]}
                        ></span>
                        <span
                          class={[
                            "truncate font-mono text-xs text-fg-primary",
                            isSelected ? "font-semibold" : "font-medium",
                          ]}
                        >
                          {node.job.name}
                        </span>
                      </span>
                      {#if node.job.state !== "skipped"}
                        <span class="shrink-0 font-mono text-[11px] text-fg-muted">
                          {durationLabel}
                        </span>
                      {/if}
                    </span>
                    <span
                      class={["mt-1 block truncate font-mono text-[11px]", statusTextClasses[tone]]}
                    >
                      {label}{#if node.job.exitCode !== null && node.job.state === "failed"}
                        {" "}· exit {node.job.exitCode}{/if}
                    </span>
                  </Button>
                </div>

                {#if isSelected && canRerun}
                  <div class="mt-1.5 flex flex-wrap items-center gap-1.5" data-dag-rerun-toolbar>
                    <form
                      method="POST"
                      action="?/rerun"
                      class="flex-1"
                      use:enhance={submitRerun(() => ({
                        kind: "job",
                        id: node.job.id,
                        name: node.job.name,
                        includeDownstream: false,
                      }))}
                    >
                      <HiddenInput name="jobId" value={node.job.id} />
                      <HiddenInput name="includeDownstream" value="false" />
                      <Button
                        type="submit"
                        variant="secondary"
                        size="sm"
                        fullWidth
                        disabled={rerunning !== null}
                        aria-label={`Rerun ${node.job.name}`}
                        class="min-h-8 px-2 py-1 font-mono text-[11px]"
                      >
                        {rerunningThis && !rerunning.includeDownstream ? "Rerunning…" : "Rerun"}
                      </Button>
                    </form>
                    {#if hasDownstream}
                      <form
                        method="POST"
                        action="?/rerun"
                        class="flex-[1.5]"
                        use:enhance={submitRerun(() => ({
                          kind: "job",
                          id: node.job.id,
                          name: node.job.name,
                          includeDownstream: true,
                        }))}
                      >
                        <HiddenInput name="jobId" value={node.job.id} />
                        <HiddenInput name="includeDownstream" value="true" />
                        <Button
                          type="submit"
                          variant="warning"
                          size="sm"
                          fullWidth
                          disabled={rerunning !== null}
                          aria-label={`Rerun ${node.job.name} with downstream`}
                          class="min-h-8 px-2 py-1 font-mono text-[11px]"
                        >
                          <span class="truncate">
                            {rerunningThis && rerunning.includeDownstream
                              ? "Rerunning…"
                              : "Rerun with downstream"}
                          </span>
                        </Button>
                      </form>
                    {/if}
                  </div>
                {/if}
              </div>
            {/each}
          </div>
        {/each}
      </div>
    </div>
  </div>
</div>
