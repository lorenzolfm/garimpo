<script lang="ts">
  import {
    Button,
    SectionHeading,
    StatusBadge,
    SurfaceCard,
    type StatusTone,
  } from "$lib/components/ui";
  import {
    nextWaterfallIndex,
    type WaterfallGroupOverlay,
    type WaterfallLiveOverlay,
    type WaterfallRowOverlay,
    type WaterfallSegment,
    type WaterfallStaticModel,
    type WaterfallTimeline,
  } from "$lib/run-waterfall";
  import type { MatrixGroupRollup } from "$lib/run-matrix-groups";
  import { jobStatusBadge, type JobView } from "$lib/runs";
  import { NO_SCROLL_FADES, verticalScrollFades } from "$lib/scroll-fades";
  import { STATUS_DOT_CLASSES } from "$lib/status-tone-classes";

  interface Props {
    timeline?: WaterfallTimeline;
    staticModel?: WaterfallStaticModel;
    overlay?: WaterfallLiveOverlay;
    failedJob?: JobView | null;
    selectedJobId?: string | null;
    embedded?: boolean;
    relatedJobIds?: ReadonlySet<string> | null;
    criticalPathJobIds?: ReadonlySet<string> | null;
    criticalPathActive?: boolean;
    onJumpToJob: (job: JobView, reason: "failure" | "waterfall") => void;
    onHoverJob?: (jobId: string | null) => void;
    onAnnounce?: (message: string) => void;
  }

  type StaticRowView = {
    readonly job: JobView;
    readonly index: number;
    readonly tone: StatusTone;
    readonly isError: boolean;
  };

  type StaticGroupEntryView = {
    readonly kind: "group";
    readonly key: string;
    readonly family: string;
    readonly children: readonly { readonly row: StaticRowView; readonly displayName: string }[];
    readonly rollup: MatrixGroupRollup;
    readonly tone: StatusTone;
    readonly isError: boolean;
  };

  type StaticEntryView =
    | { readonly kind: "single"; readonly key: string; readonly row: StaticRowView }
    | StaticGroupEntryView;

  type VisibleWaterfallItem =
    | { readonly kind: "single"; readonly key: string; readonly row: StaticRowView }
    | {
        readonly kind: "group";
        readonly key: string;
        readonly entry: StaticGroupEntryView;
        readonly expanded: boolean;
      }
    | {
        readonly kind: "child";
        readonly key: string;
        readonly row: StaticRowView;
        readonly displayName: string;
        readonly family: string;
      };

  const EMPTY_ROW_OVERLAY: WaterfallRowOverlay = { wait: null, exec: null };
  const EMPTY_GROUP_OVERLAY: WaterfallGroupOverlay = { wait: null, exec: null, spanLabel: "—" };

  let {
    timeline = undefined,
    staticModel = undefined,
    overlay = undefined,
    failedJob = null,
    selectedJobId = null,
    embedded = false,
    relatedJobIds = null,
    criticalPathJobIds = null,
    criticalPathActive = false,
    onJumpToJob,
    onHoverJob,
    onAnnounce,
  }: Props = $props();

  let activeIndex = $state(0);
  let listEl = $state<HTMLDivElement | undefined>(undefined);
  let verticalFades = $state.raw(NO_SCROLL_FADES);
  let groupOverrides = $state<Record<string, boolean>>({});
  const instanceId = $props.id();

  const resolvedEntries = $derived.by((): readonly StaticEntryView[] => {
    if (staticModel !== undefined) {
      return staticModel.entries as readonly StaticEntryView[];
    }
    if (timeline === undefined) {
      return [];
    }
    const indexByJobId = new Map<string, number>();
    timeline.rows.forEach((row, index) => {
      indexByJobId.set(row.job.id, index);
    });
    return timeline.entries.map((entry): StaticEntryView => {
      if (entry.kind === "single") {
        const index = indexByJobId.get(entry.row.job.id) ?? 0;
        return {
          kind: "single",
          key: `job:${entry.row.job.id}`,
          row: {
            job: entry.row.job,
            index,
            tone: entry.row.tone,
            isError: entry.row.isError,
          },
        };
      }
      return {
        kind: "group",
        key: `group:${entry.family}`,
        family: entry.family,
        children: entry.children.map((child) => ({
          row: {
            job: child.row.job,
            index: indexByJobId.get(child.row.job.id) ?? 0,
            tone: child.row.tone,
            isError: child.row.isError,
          },
          displayName: child.displayName,
        })),
        rollup: entry.rollup,
        tone: entry.tone,
        isError: entry.isError,
      };
    });
  });

  const totalRowCount = $derived(
    staticModel !== undefined ? staticModel.rows.length : (timeline?.rows.length ?? 0),
  );

  const totalLabel = $derived(
    overlay !== undefined ? overlay.totalLabel : (timeline?.totalLabel ?? "0s"),
  );

  const legacyGroupOverlayByFamily = $derived.by(() => {
    if (overlay !== undefined || timeline === undefined) {
      return null;
    }
    const map = new Map<string, WaterfallGroupOverlay>();
    for (const entry of timeline.entries) {
      if (entry.kind === "group") {
        map.set(entry.family, {
          wait: entry.wait,
          exec: entry.exec,
          spanLabel: entry.spanLabel,
        });
      }
    }
    return map;
  });

  function rowOverlayFor(row: StaticRowView): WaterfallRowOverlay {
    if (overlay !== undefined) {
      return overlay.rowOverlays[row.index] ?? EMPTY_ROW_OVERLAY;
    }
    const legacyRow = timeline?.rows[row.index];
    return legacyRow ? { wait: legacyRow.wait, exec: legacyRow.exec } : EMPTY_ROW_OVERLAY;
  }

  function groupOverlayFor(family: string): WaterfallGroupOverlay {
    if (overlay !== undefined) {
      return overlay.groupOverlaysByFamily.get(family) ?? EMPTY_GROUP_OVERLAY;
    }
    return legacyGroupOverlayByFamily?.get(family) ?? EMPTY_GROUP_OVERLAY;
  }

  function updateScrollFades() {
    if (!embedded || !listEl) {
      return;
    }
    verticalFades = verticalScrollFades(listEl);
  }

  function isGroupExpanded(entry: StaticGroupEntryView): boolean {
    if (Object.hasOwn(groupOverrides, entry.family)) {
      return groupOverrides[entry.family];
    }
    return (
      entry.rollup.failedCount > 0 ||
      entry.children.some((child) => child.row.job.id === selectedJobId)
    );
  }

  function toggleGroup(entry: StaticGroupEntryView) {
    const next = !isGroupExpanded(entry);
    groupOverrides = { ...groupOverrides, [entry.family]: next };
    onAnnounce?.(
      `${entry.family} group ${next ? "expanded" : "collapsed"}, ${entry.children.length} jobs.`,
    );
  }

  const visibleItems = $derived.by((): VisibleWaterfallItem[] => {
    const items: VisibleWaterfallItem[] = [];
    for (const entry of resolvedEntries) {
      if (entry.kind === "single") {
        items.push({ kind: "single", key: entry.key, row: entry.row });
      } else {
        const expanded = isGroupExpanded(entry);
        items.push({ kind: "group", key: entry.key, entry, expanded });
        if (expanded) {
          for (const child of entry.children) {
            items.push({
              kind: "child",
              key: `job:${child.row.job.id}`,
              row: child.row,
              displayName: child.displayName,
              family: entry.family,
            });
          }
        }
      }
    }
    return items;
  });

  const rowIndexByKey = $derived.by(() => {
    const map = new Map<string, number>();
    visibleItems.forEach((item, index) => {
      map.set(item.key, index);
    });
    return map;
  });

  $effect(() => {
    if (visibleItems.length === 0) {
      activeIndex = 0;
    } else if (activeIndex >= visibleItems.length) {
      activeIndex = visibleItems.length - 1;
    }
  });

  $effect(() => {
    void visibleItems;
    updateScrollFades();
  });

  $effect(() => {
    if (!embedded || !listEl || typeof ResizeObserver === "undefined") {
      return;
    }
    const observer = new ResizeObserver(() => {
      updateScrollFades();
    });
    observer.observe(listEl);
    return () => {
      observer.disconnect();
    };
  });

  function announceItem(item: VisibleWaterfallItem) {
    if (item.kind === "group") {
      const groupOverlay = groupOverlayFor(item.entry.family);
      onAnnounce?.(
        `${item.entry.family} group, ${item.entry.children.length} jobs, ` +
          `${item.entry.rollup.label}, span ${groupOverlay.spanLabel}.`,
      );
      return;
    }
    const rowOverlay = rowOverlayFor(item.row);
    onAnnounce?.(
      `${item.row.job.name}, ${jobStatusBadge(item.row.job).label}, ` +
        `wait ${rowOverlay.wait?.label ?? "—"}, execution ${rowOverlay.exec?.label ?? "—"}.`,
    );
  }

  function handleRowKeydown(event: KeyboardEvent, index: number) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing) return;
    const current = visibleItems[index];
    if (current?.kind === "group") {
      if (event.key === "ArrowRight" && !current.expanded) {
        event.preventDefault();
        toggleGroup(current.entry);
        return;
      }
      if (event.key === "ArrowLeft" && current.expanded) {
        event.preventDefault();
        toggleGroup(current.entry);
        return;
      }
    }
    const nextIndex = nextWaterfallIndex(index, event.key, visibleItems.length);
    if (nextIndex === null) return;
    event.preventDefault();
    if (nextIndex === index) return;
    activeIndex = nextIndex;
    const rows = listEl?.querySelectorAll<HTMLButtonElement>("button[data-waterfall-row]");
    rows?.[nextIndex]?.focus();
    const item = visibleItems[nextIndex];
    if (item) {
      onHoverJob?.(item.kind === "group" ? null : item.row.job.id);
      announceItem(item);
    }
  }
</script>

{#snippet spanBar(
  wait: WaterfallSegment | null,
  exec: WaterfallSegment | null,
  tone: StatusTone,
  isCritical: boolean,
  isSkipped: boolean,
)}
  <span
    aria-hidden="true"
    data-waterfall-skipped-track={isSkipped ? "true" : undefined}
    class={[
      "relative block h-3.5 w-full overflow-hidden rounded-xs border",
      isSkipped ? "border-dashed bg-surface-subtle" : "bg-surface-elevated",
      isCritical
        ? "border-accent/50"
        : isSkipped
          ? "border-border-default"
          : "border-border-subtle",
      embedded && "col-span-2 row-start-2 2xl:col-span-1 2xl:col-start-2 2xl:row-start-1",
    ]}
  >
    {#if isSkipped}
      <span class="absolute inset-x-1.5 top-1/2 h-px -translate-y-1/2 bg-border-default"></span>
    {:else}
      {#if wait && wait.widthPct > 0}
        <span
          class="absolute inset-y-0 min-w-[2px] bg-status-neutral-border"
          style={`left: ${wait.leftPct}%; width: ${wait.widthPct}%;`}
        ></span>
      {/if}
      {#if exec && exec.widthPct > 0}
        <span
          class={[
            "absolute inset-y-0 min-w-[3px] rounded-xs",
            STATUS_DOT_CLASSES[tone],
            isCritical && "ring-1 ring-accent",
          ]}
          style={`left: ${exec.leftPct}%; width: ${exec.widthPct}%;`}
        ></span>
      {/if}
    {/if}
  </span>
{/snippet}

{#snippet jobRowButton(row: StaticRowView, rowIndex: number, matrixLabel: string | null)}
  {@const rowOverlay = rowOverlayFor(row)}
  {@const stateLabel = jobStatusBadge(row.job).label}
  {@const selected = selectedJobId === row.job.id}
  {@const isDimmed = relatedJobIds !== null && !relatedJobIds.has(row.job.id)}
  {@const isCritical = criticalPathActive && (criticalPathJobIds?.has(row.job.id) ?? false)}
  {@const isSkipped = row.job.state === "skipped"}
  <div
    role="listitem"
    class={["transition-opacity duration-150", isDimmed ? "opacity-45" : "opacity-100"]}
    data-waterfall-dimmed={isDimmed ? "true" : undefined}
  >
    <Button
      type="button"
      variant={embedded ? "plain" : row.isError ? "danger" : "secondary"}
      size="sm"
      fullWidth
      data-waterfall-row
      data-waterfall-job={row.job.id}
      data-critical-row={isCritical ? "true" : undefined}
      aria-current={selected ? "true" : undefined}
      tabindex={activeIndex === rowIndex ? 0 : -1}
      aria-label={`${row.job.name}, ${stateLabel}, wait ${rowOverlay.wait?.label ?? "—"}, ` +
        `execution ${rowOverlay.exec?.label ?? "—"}`}
      onmouseenter={() => onHoverJob?.(row.job.id)}
      onmouseleave={() => onHoverJob?.(null)}
      onfocus={() => {
        activeIndex = rowIndex;
        onHoverJob?.(row.job.id);
      }}
      onblur={() => onHoverJob?.(null)}
      onkeydown={(event: KeyboardEvent) => handleRowKeydown(event, rowIndex)}
      onclick={() => onJumpToJob(row.job, "waterfall")}
      class={embedded
        ? [
            "block rounded-control border px-2.5 py-1.5 text-left transition-colors",
            selected
              ? "border-accent bg-surface-elevated ring-1 ring-accent/40"
              : isCritical
                ? "border-accent/55 bg-surface hover:bg-surface-elevated"
                : "border-border-subtle bg-surface/60 hover:border-border-default " +
                  "hover:bg-surface-elevated",
          ]
        : [selected && "ring-1 ring-accent/60", isCritical && "border-accent/60"]}
    >
      <span
        class={embedded
          ? "grid min-h-6 w-full min-w-0 grid-cols-[minmax(0,1fr)_auto] items-center gap-x-2 " +
            "gap-y-1.5 text-left " +
            "2xl:grid-cols-[minmax(14rem,1.2fr)_minmax(0,1fr)_4.5rem] 2xl:gap-y-0"
          : "grid min-h-6 w-full min-w-0 grid-cols-1 items-center gap-2 text-left " +
            "md:grid-cols-[minmax(0,16rem)_minmax(0,1fr)_14rem]"}
      >
        <span
          data-waterfall-child-label={matrixLabel !== null ? "true" : undefined}
          class={[
            embedded
              ? "col-start-1 row-start-1 flex min-w-0 items-center gap-1.5"
              : "flex min-w-0 items-center gap-2",
            matrixLabel !== null && "pl-3",
          ]}
        >
          <span
            aria-hidden="true"
            class={["h-2 w-2 shrink-0 rounded-full", STATUS_DOT_CLASSES[row.tone]]}
          ></span>
          <span
            title={row.job.name}
            class={[
              "truncate font-mono text-xs text-fg-primary",
              selected ? "font-semibold" : "font-medium",
            ]}
          >
            {matrixLabel ?? row.job.name}
          </span>
          {#if !embedded}
            <span class="shrink-0 font-mono text-[11px] text-fg-muted">{stateLabel}</span>
          {/if}
        </span>

        {@render spanBar(rowOverlay.wait, rowOverlay.exec, row.tone, isCritical, isSkipped)}

        {#if embedded}
          <span
            class={[
              "col-start-2 row-start-1 shrink-0 text-right font-mono text-[11px] 2xl:col-start-3",
              row.isError ? "text-status-error-text" : "text-fg-muted",
            ]}
          >
            {isSkipped ? stateLabel : (rowOverlay.exec?.label ?? rowOverlay.wait?.label ?? "—")}
          </span>
        {:else}
          <span class="font-mono text-xs text-fg-muted md:text-right">
            wait {rowOverlay.wait?.label ?? "—"} · exec {rowOverlay.exec?.label ?? "—"}
          </span>
        {/if}
      </span>
    </Button>
  </div>
{/snippet}

{#snippet waterfallRows()}
  <div class="relative">
    <div
      bind:this={listEl}
      onscroll={updateScrollFades}
      role="list"
      aria-label="Job execution timeline"
      class={embedded
        ? "max-h-[50vh] scroll-py-6 space-y-1.5 overflow-y-auto pr-0.5"
        : "mt-3 max-h-[50vh] space-y-1.5 overflow-y-auto p-1"}
    >
      {#each resolvedEntries as entry (entry.key)}
        {#if entry.kind === "group"}
          {@const groupOverlay = groupOverlayFor(entry.family)}
          {@const expanded = isGroupExpanded(entry)}
          {@const groupIndex = rowIndexByKey.get(entry.key) ?? 0}
          {@const groupId = `${instanceId}-wf-${entry.family}`}
          {@const groupDimmed =
            relatedJobIds !== null && !entry.children.some((c) => relatedJobIds.has(c.row.job.id))}
          {@const groupCritical =
            criticalPathActive &&
            entry.children.some((c) => criticalPathJobIds?.has(c.row.job.id) ?? false)}
          <div
            role="listitem"
            data-waterfall-group={entry.family}
            class={["transition-opacity duration-150", groupDimmed ? "opacity-45" : "opacity-100"]}
            data-waterfall-dimmed={groupDimmed ? "true" : undefined}
          >
            <Button
              type="button"
              variant={embedded ? "plain" : entry.isError ? "danger" : "secondary"}
              size="sm"
              fullWidth
              data-waterfall-row
              data-critical-row={groupCritical ? "true" : undefined}
              aria-expanded={expanded}
              aria-controls={expanded ? groupId : undefined}
              tabindex={activeIndex === groupIndex ? 0 : -1}
              aria-label={`${entry.family} matrix group, ${entry.children.length} jobs, ` +
                `${entry.rollup.label}, span ${groupOverlay.spanLabel}`}
              onmouseenter={() => onHoverJob?.(null)}
              onfocus={() => {
                activeIndex = groupIndex;
                onHoverJob?.(null);
              }}
              onkeydown={(event: KeyboardEvent) => handleRowKeydown(event, groupIndex)}
              onclick={() => toggleGroup(entry)}
              class={embedded
                ? [
                    "block rounded-control border px-2.5 py-1.5 text-left transition-colors",
                    groupCritical
                      ? "border-accent/55 bg-surface hover:bg-surface-elevated"
                      : "border-border-subtle bg-surface/60 hover:border-border-default " +
                        "hover:bg-surface-elevated",
                  ]
                : [groupCritical && "border-accent/60"]}
            >
              <span
                class={embedded
                  ? "grid min-h-6 w-full min-w-0 grid-cols-[minmax(0,1fr)_auto] items-center " +
                    "gap-x-2 gap-y-1.5 text-left " +
                    "2xl:grid-cols-[minmax(14rem,1.2fr)_minmax(0,1fr)_4.5rem] 2xl:gap-y-0"
                  : "grid min-h-6 w-full min-w-0 grid-cols-1 items-center gap-2 text-left " +
                    "md:grid-cols-[minmax(0,16rem)_minmax(0,1fr)_14rem]"}
              >
                <span
                  class={embedded
                    ? "col-start-1 row-start-1 flex min-w-0 flex-wrap items-center gap-x-1.5 " +
                      "gap-y-1"
                    : "flex min-w-0 items-center gap-2"}
                >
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
                    <path d="M6 3.5L10.5 8L6 12.5" stroke-linecap="round" stroke-linejoin="round" />
                  </svg>
                  <span class="truncate font-mono text-xs font-semibold text-fg-primary">
                    {entry.family} ({entry.children.length})
                  </span>
                  <StatusBadge
                    tone={entry.tone}
                    label={entry.rollup.shortLabel}
                    size="sm"
                    live={false}
                  />
                </span>

                {@render spanBar(
                  groupOverlay.wait,
                  groupOverlay.exec,
                  entry.tone,
                  groupCritical,
                  false,
                )}

                <span
                  class={embedded
                    ? [
                        "col-start-2 row-start-1 shrink-0 text-right font-mono text-[11px] " +
                          "2xl:col-start-3",
                        entry.isError ? "text-status-error-text" : "text-fg-muted",
                      ]
                    : "font-mono text-xs text-fg-muted md:text-right"}
                >
                  {groupOverlay.spanLabel}
                </span>
              </span>
            </Button>
            {#if expanded}
              <div
                id={groupId}
                role="list"
                aria-label={`${entry.family} matrix jobs`}
                class="mt-1.5 space-y-1.5"
              >
                {#each entry.children as child (child.row.job.id)}
                  {@const childIndex = rowIndexByKey.get(`job:${child.row.job.id}`) ?? 0}
                  {@render jobRowButton(child.row, childIndex, child.displayName)}
                {/each}
              </div>
            {/if}
          </div>
        {:else}
          {@const rowIndex = rowIndexByKey.get(entry.key) ?? 0}
          {@render jobRowButton(entry.row, rowIndex, null)}
        {/if}
      {/each}
    </div>
    {#if embedded && verticalFades.showStartFade}
      <div
        aria-hidden="true"
        data-waterfall-overflow-top="true"
        class="pointer-events-none absolute inset-x-0 top-0 z-10 h-6 bg-linear-to-b from-surface
               to-transparent"
      ></div>
    {/if}
    {#if embedded && verticalFades.showEndFade}
      <div
        aria-hidden="true"
        data-waterfall-overflow-bottom="true"
        class="pointer-events-none absolute inset-x-0 bottom-0 z-10 h-6 bg-linear-to-t
               from-surface to-transparent"
      ></div>
    {/if}
  </div>
{/snippet}

{#if embedded}
  <div class="flex flex-col p-4">
    <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
      <span class="font-mono text-[11px] font-medium tracking-wider text-fg-secondary uppercase">
        Execution timeline
      </span>
      <span class="font-mono text-[11px] text-fg-muted">0s · span {totalLabel}</span>
    </div>
    {@render waterfallRows()}
  </div>
{:else}
  <SurfaceCard as="section" padding="sm" ariaLabelledby="run-waterfall-heading">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="flex flex-wrap items-center gap-3">
        <SectionHeading id="run-waterfall-heading" title={`Job timeline (${totalRowCount})`} />
        <span class="font-mono text-xs text-fg-muted">span {totalLabel}</span>
        <div class="flex flex-wrap items-center gap-3 font-mono text-xs text-fg-muted">
          <span class="inline-flex items-center gap-1.5">
            <span
              aria-hidden="true"
              class="inline-block h-2.5 w-4 rounded-xs bg-status-neutral-border"
            ></span>
            Queue wait
          </span>
          <span class="inline-flex items-center gap-1.5">
            <span aria-hidden="true" class="inline-block h-2.5 w-4 rounded-xs bg-status-info-dot"
            ></span>
            Execution
          </span>
        </div>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        {#if failedJob !== null}
          <Button
            type="button"
            variant="danger"
            size="sm"
            class="min-h-9"
            onclick={() => onJumpToJob(failedJob, "failure")}
          >
            Jump to first failure
          </Button>
        {/if}
      </div>
    </div>
    {@render waterfallRows()}
  </SurfaceCard>
{/if}
