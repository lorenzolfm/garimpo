<script lang="ts">
  import { Button, StatusBadge } from "$lib/components/ui";
  import {
    buildVisibleDagFocusColumns,
    nextDagFocusId,
    resolveStaticDagEdges,
    type DagLiveOverlay,
    type DagTopology,
    type StaticDagColumnEntry,
    type StaticDagFocusItem,
    type StaticDagGroupEntry,
    type StaticDagNode,
    type StaticResolvedDagEdge,
  } from "$lib/run-dag";
  import { jobStatusBadge, type JobView } from "$lib/runs";
  import { horizontalScrollFades, NO_SCROLL_FADES, verticalScrollFades } from "$lib/scroll-fades";
  import { STATUS_DOT_CLASSES, STATUS_TEXT_CLASSES } from "$lib/status-tone-classes";

  interface Props {
    topology: DagTopology;
    overlay: DagLiveOverlay;
    selectedJobId: string | null;
    relatedJobIds: ReadonlySet<string> | null;
    criticalPathActive: boolean;
    onSelectJob: (job: JobView) => void;
    onHoverJob: (jobId: string | null) => void;
    onAnnounce?: (message: string) => void;
  }

  let {
    topology,
    overlay,
    selectedJobId,
    relatedJobIds,
    criticalPathActive,
    onSelectJob,
    onHoverJob,
    onAnnounce,
  }: Props = $props();

  let scrollContainerEl = $state<HTMLDivElement | undefined>(undefined);
  let graphContainerEl = $state<HTMLDivElement | undefined>(undefined);
  let focusedItemId = $state<string | null>(null);
  let groupOverrides = $state<Record<string, boolean>>({});
  let lastSelectedJobId = $state<string | null>(null);
  let horizontalFades = $state.raw(NO_SCROLL_FADES);
  let verticalFades = $state.raw(NO_SCROLL_FADES);
  let measuredSize = $state({ width: 580, height: 240 });
  let measuredPorts = $state<Record<string, { leftX: number; rightX: number; centerY: number }>>(
    {},
  );
  const instanceId = $props.id();

  const columnCount = $derived(Math.max(1, topology.columns.length));

  function entryKey(entry: StaticDagColumnEntry): string {
    return entry.kind === "single" ? entry.node.job.id : entry.id;
  }

  function isGroupExpanded(entry: StaticDagGroupEntry): boolean {
    if (Object.hasOwn(groupOverrides, entry.id)) {
      return groupOverrides[entry.id];
    }
    return (
      entry.rollup.failedCount > 0 ||
      entry.nodes.some((child) => child.node.job.id === selectedJobId)
    );
  }

  function toggleGroup(entry: StaticDagGroupEntry) {
    const next = !isGroupExpanded(entry);
    groupOverrides = { ...groupOverrides, [entry.id]: next };
    onAnnounce?.(
      `${entry.family} group ${next ? "expanded" : "collapsed"}, ${entry.nodes.length} jobs.`,
    );
  }

  $effect(() => {
    if (selectedJobId === lastSelectedJobId) {
      return;
    }
    lastSelectedJobId = selectedJobId;
    if (selectedJobId === null) {
      return;
    }
    for (const column of topology.columns) {
      for (const entry of column.entries) {
        if (
          entry.kind === "group" &&
          groupOverrides[entry.id] === false &&
          entry.nodes.some((child) => child.node.job.id === selectedJobId)
        ) {
          groupOverrides = { ...groupOverrides, [entry.id]: true };
        }
      }
    }
  });

  const collapsedGroupIds = $derived.by(() => {
    const collapsed = new Set<string>();
    for (const column of topology.columns) {
      for (const entry of column.entries) {
        if (entry.kind === "group" && !isGroupExpanded(entry)) {
          collapsed.add(entry.id);
        }
      }
    }
    return collapsed;
  });

  const resolvedEdges = $derived(resolveStaticDagEdges(topology, collapsedGroupIds));
  const focusColumns = $derived(buildVisibleDagFocusColumns(topology, collapsedGroupIds));
  const focusItemById = $derived.by(() => {
    const map = new Map<string, StaticDagFocusItem>();
    for (const col of focusColumns) {
      for (const item of col) {
        map.set(item.id, item);
      }
    }
    return map;
  });
  const activeFocusId = $derived(
    (focusedItemId !== null && focusItemById.has(focusedItemId) ? focusedItemId : null) ??
      (selectedJobId !== null && focusItemById.has(selectedJobId) ? selectedJobId : null) ??
      focusColumns[0]?.[0]?.id ??
      null,
  );

  const layoutKey = $derived(
    focusColumns
      .map((column) =>
        column
          .map((item) =>
            item.kind === "group" ? `${item.id}=${item.entry.rollup.shortLabel}` : item.id,
          )
          .join(","),
      )
      .join("|"),
  );

  function updateScrollFades() {
    if (!scrollContainerEl) {
      return;
    }
    horizontalFades = horizontalScrollFades(scrollContainerEl);
    verticalFades = verticalScrollFades(scrollContainerEl);
  }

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
    updateScrollFades();
  }

  $effect(() => {
    const container = graphContainerEl;
    const scrollContainer = scrollContainerEl;
    if (!container || !scrollContainer || typeof ResizeObserver === "undefined") {
      return;
    }
    measureGraph();
    const observer = new ResizeObserver(() => {
      measureGraph();
    });
    observer.observe(container);
    observer.observe(scrollContainer);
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

  function edgePath(edge: StaticResolvedDagEdge): string {
    const fromPort =
      measuredPorts[edge.fromAnchorId] ?? fallbackPort(edge.fromColumn, edge.fromRow);
    const toPort = measuredPorts[edge.toAnchorId] ?? fallbackPort(edge.toColumn, edge.toRow);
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

  function isEdgeOnCriticalPath(edge: StaticResolvedDagEdge): boolean {
    return edge.edges.some((item) => overlay.criticalPathEdgeIds.has(item.id));
  }

  function edgeVisuals(edge: StaticResolvedDagEdge): {
    stroke: string;
    strokeWidth: number;
    dasharray: string | undefined;
    opacity: number;
    className: string;
  } {
    const isCritical = criticalPathActive && isEdgeOnCriticalPath(edge);
    const isRelated =
      relatedJobIds === null ||
      edge.edges.some(
        (item) => relatedJobIds.has(item.fromJobId) && relatedJobIds.has(item.toJobId),
      );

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

  function announceFocusItem(item: StaticDagFocusItem) {
    if (item.kind === "group") {
      const expanded = isGroupExpanded(item.entry);
      onHoverJob(null);
      onAnnounce?.(
        `${item.entry.family} matrix group, ${item.entry.nodes.length} jobs, ` +
          `${item.entry.rollup.label}, ${expanded ? "expanded" : "collapsed"}.`,
      );
      return;
    }
    onHoverJob(item.node.job.id);
    const upstreamCount = item.node.upstreamIds.size;
    const downstreamCount = item.node.downstreamIds.size;
    onAnnounce?.(
      `${item.node.job.name}, ${jobStatusBadge(item.node.job).label}, ` +
        `${upstreamCount} upstream, ${downstreamCount} downstream.`,
    );
  }

  function handleFocusKeydown(event: KeyboardEvent, currentId: string) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing) {
      return;
    }
    const nextId = nextDagFocusId(focusColumns, currentId, event.key);
    if (nextId === null) {
      return;
    }
    event.preventDefault();
    if (nextId === currentId) {
      return;
    }
    const buttons = graphContainerEl?.querySelectorAll<HTMLButtonElement>(
      "button[data-dag-focus-id]",
    );
    const targetButton = buttons
      ? Array.from(buttons).find((button) => button.dataset.dagFocusId === nextId)
      : undefined;
    focusedItemId = nextId;
    targetButton?.focus();
    const nextItem = focusItemById.get(nextId);
    if (nextItem !== undefined) {
      announceFocusItem(nextItem);
    }
  }
</script>

{#snippet jobCard(node: StaticDagNode, matrixLabel: string | null, groupDimmed: boolean)}
  {@const compact = matrixLabel !== null}
  {@const { tone, label } = jobStatusBadge(node.job)}
  {@const durationLabel = overlay.nodeDurations[node.index]?.durationLabel ?? "—"}
  {@const isSelected = selectedJobId === node.job.id}
  {@const isDimmed = !groupDimmed && relatedJobIds !== null && !relatedJobIds.has(node.job.id)}
  {@const isCritical = criticalPathActive && overlay.criticalPathJobSet.has(node.job.id)}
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
        data-dag-focus-id={node.job.id}
        data-critical-node={isCritical ? "true" : undefined}
        aria-current={isSelected ? "true" : undefined}
        tabindex={activeFocusId === node.job.id ? 0 : -1}
        aria-label={`${node.job.name}, ${label}, ${durationLabel}, ` +
          `${node.upstreamIds.size} upstream, ${node.downstreamIds.size} downstream`}
        onmouseenter={() => onHoverJob(node.job.id)}
        onmouseleave={() => onHoverJob(null)}
        onfocus={() => {
          focusedItemId = node.job.id;
          onHoverJob(node.job.id);
        }}
        onblur={() => onHoverJob(null)}
        onkeydown={(event: KeyboardEvent) => handleFocusKeydown(event, node.job.id)}
        onclick={() => onSelectJob(node.job)}
        class={[
          "block rounded-control border text-left transition-colors",
          compact ? "px-2 py-1.5" : "p-2.5",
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
              class={[
                "shrink-0 rounded-full",
                compact ? "h-1.5 w-1.5" : "h-2 w-2",
                STATUS_DOT_CLASSES[tone],
              ]}
            ></span>
            <span
              title={node.job.name}
              class={[
                "truncate font-mono text-fg-primary",
                compact ? "text-[11px]" : "text-xs",
                isSelected ? "font-semibold" : "font-medium",
              ]}
            >
              {matrixLabel ?? node.job.name}
            </span>
          </span>
          {#if node.job.state !== "skipped"}
            <span class="shrink-0 font-mono text-[11px] text-fg-muted">
              {durationLabel}
            </span>
          {/if}
        </span>
        <span class={["mt-1 block truncate font-mono text-[11px]", STATUS_TEXT_CLASSES[tone]]}>
          {label}{#if node.job.exitCode !== null && node.job.state === "failed"}
            {" "}· exit {node.job.exitCode}{/if}
        </span>
      </Button>
    </div>
  </div>
{/snippet}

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

  <div class="relative">
    <div
      bind:this={scrollContainerEl}
      onscroll={updateScrollFades}
      data-dag-scroll-container
      class="max-h-[50vh] scroll-px-8 scroll-py-6 overflow-auto pb-1"
    >
      <div
        bind:this={graphContainerEl}
        role="group"
        aria-label="Job dependency graph"
        class="relative flex min-h-[15.5rem] items-start"
        style={`min-width: ${columnCount * 12.5}rem;`}
      >
        <svg
          aria-hidden="true"
          class="pointer-events-none absolute inset-0 h-full w-full overflow-visible"
          viewBox={`0 0 ${measuredSize.width} ${measuredSize.height}`}
          preserveAspectRatio="none"
        >
          {#each resolvedEdges as edge (edge.id)}
            {@const style = edgeVisuals(edge)}
            {@const edgeCritical = criticalPathActive && isEdgeOnCriticalPath(edge)}
            <path
              d={edgePath(edge)}
              fill="none"
              stroke={style.stroke}
              stroke-width={style.strokeWidth}
              stroke-dasharray={style.dasharray}
              opacity={style.opacity}
              class={style.className}
              data-dag-edge={edge.id}
              data-dag-edge-from={edge.fromAnchorId}
              data-dag-edge-to={edge.toAnchorId}
              data-critical-path={edgeCritical ? "true" : undefined}
              data-failure-edge={edge.isFailurePropagation ? "true" : undefined}
            />
          {/each}
        </svg>

        <div
          class="relative z-10 grid w-full items-start gap-6"
          style={`grid-template-columns: repeat(${columnCount}, minmax(0, 1fr));`}
        >
          {#each topology.columns as column (column.index)}
            <div class="flex flex-col gap-2.5 py-1" data-dag-column={column.index}>
              <span class="px-1 font-mono text-[10px] tracking-wider text-fg-muted uppercase">
                Stage {column.index + 1}
              </span>
              {#each column.entries as entry (entryKey(entry))}
                {#if entry.kind === "single"}
                  {@render jobCard(entry.node, null, false)}
                {:else}
                  {@const expanded = isGroupExpanded(entry)}
                  {@const groupPanelId = `${instanceId}-dag-${entry.id}`}
                  {@const groupDimmed =
                    relatedJobIds !== null &&
                    !entry.nodes.some((child) => relatedJobIds.has(child.node.job.id))}
                  {@const groupCritical =
                    criticalPathActive &&
                    entry.nodes.some((child) => overlay.criticalPathJobSet.has(child.node.job.id))}
                  <div
                    data-dag-group={entry.family}
                    data-dag-node-card={!expanded ? entry.id : undefined}
                    data-dag-dimmed={groupDimmed ? "true" : undefined}
                    class={[
                      "rounded-control border transition-opacity duration-150",
                      groupDimmed ? "opacity-45" : "opacity-100",
                      groupCritical
                        ? "border-accent/60 bg-surface"
                        : "border-border-default bg-surface",
                    ]}
                  >
                    <Button
                      type="button"
                      variant="plain"
                      fullWidth
                      data-dag-group-toggle={entry.id}
                      data-dag-focus-id={entry.id}
                      aria-expanded={expanded}
                      aria-controls={expanded ? groupPanelId : undefined}
                      tabindex={activeFocusId === entry.id ? 0 : -1}
                      aria-label={`${entry.family} matrix group, ${entry.nodes.length} jobs, ` +
                        `${entry.rollup.label}`}
                      onmouseenter={() => onHoverJob(null)}
                      onfocus={() => {
                        focusedItemId = entry.id;
                        onHoverJob(null);
                      }}
                      onkeydown={(event: KeyboardEvent) => handleFocusKeydown(event, entry.id)}
                      onclick={() => toggleGroup(entry)}
                      class={[
                        "flex min-h-9 flex-wrap items-center justify-between gap-x-2 gap-y-1 " +
                          "px-2.5 py-2 text-left transition-colors hover:bg-surface-elevated",
                        expanded
                          ? "rounded-t-control border-b border-border-subtle bg-surface-header/60"
                          : "rounded-control",
                      ]}
                    >
                      <span class="flex min-w-0 items-center gap-1.5">
                        <svg
                          aria-hidden="true"
                          viewBox="0 0 16 16"
                          fill="none"
                          stroke="currentColor"
                          stroke-width="1.75"
                          class={[
                            "h-3.5 w-3.5 shrink-0 text-fg-secondary transition-transform",
                            expanded && "rotate-90",
                          ]}
                        >
                          <path
                            d="M6 3.5L10.5 8L6 12.5"
                            stroke-linecap="round"
                            stroke-linejoin="round"
                          />
                        </svg>
                        <span class="truncate font-mono text-xs font-semibold text-fg-primary">
                          {entry.family} ({entry.nodes.length})
                        </span>
                      </span>
                      <StatusBadge
                        tone={entry.rollup.tone}
                        label={entry.rollup.shortLabel}
                        size="sm"
                        live={false}
                      />
                    </Button>

                    {#if expanded}
                      <div
                        id={groupPanelId}
                        role="group"
                        class="space-y-1.5 p-1.5"
                        aria-label={`${entry.family} matrix jobs`}
                      >
                        {#each entry.nodes as child (child.node.job.id)}
                          {@render jobCard(child.node, child.displayName, groupDimmed)}
                        {/each}
                      </div>
                    {/if}
                  </div>
                {/if}
              {/each}
            </div>
          {/each}
        </div>
      </div>
    </div>
    {#if horizontalFades.showStartFade}
      <div
        aria-hidden="true"
        data-dag-overflow-left="true"
        class="pointer-events-none absolute inset-y-0 left-0 z-20 w-8 bg-linear-to-r from-surface
               to-transparent"
      ></div>
    {/if}
    {#if horizontalFades.showEndFade}
      <div
        aria-hidden="true"
        data-dag-overflow-right="true"
        class="pointer-events-none absolute inset-y-0 right-0 z-20 w-8 bg-linear-to-l from-surface
               to-transparent"
      ></div>
    {/if}
    {#if verticalFades.showStartFade}
      <div
        aria-hidden="true"
        data-dag-overflow-top="true"
        class="pointer-events-none absolute inset-x-0 top-0 z-20 h-6 bg-linear-to-b from-surface
               to-transparent"
      ></div>
    {/if}
    {#if verticalFades.showEndFade}
      <div
        aria-hidden="true"
        data-dag-overflow-bottom="true"
        class="pointer-events-none absolute inset-x-0 bottom-0 z-20 h-6 bg-linear-to-t
               from-surface to-transparent"
      ></div>
    {/if}
  </div>
</div>
