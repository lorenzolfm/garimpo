<script lang="ts">
  import {
    Button,
    SectionHeading,
    SegmentedToggle,
    SurfaceCard,
    type SegmentedToggleOption,
    type StatusTone,
  } from "$lib/components/ui";
  import { jobStateLabel } from "$lib/labels";
  import type { PipelineViewMode } from "$lib/run-dag";
  import { nextWaterfallIndex, type WaterfallTimeline } from "$lib/run-waterfall";
  import type { JobView } from "$lib/runs";

  interface Props {
    timeline: WaterfallTimeline;
    failedJob: JobView | null;
    selectedJobId?: string | null;
    viewMode?: PipelineViewMode;
    onViewModeChange?: (mode: PipelineViewMode) => void;
    onJumpToJob: (job: JobView, reason: "failure" | "waterfall") => void;
    onAnnounce?: (message: string) => void;
  }

  let {
    timeline,
    failedJob,
    selectedJobId = null,
    viewMode = "timeline",
    onViewModeChange,
    onJumpToJob,
    onAnnounce,
  }: Props = $props();

  const viewOptions: readonly SegmentedToggleOption<PipelineViewMode>[] = [
    { value: "graph", label: "Graph" },
    { value: "timeline", label: "Timeline" },
  ];

  let activeIndex = $state(0);
  let listEl = $state<HTMLDivElement | undefined>(undefined);

  $effect(() => {
    if (timeline.rows.length === 0) {
      activeIndex = 0;
    } else if (activeIndex >= timeline.rows.length) {
      activeIndex = timeline.rows.length - 1;
    }
  });

  const barToneClasses: Record<StatusTone, string> = {
    ok: "bg-status-ok-dot",
    error: "bg-status-error-dot",
    warning: "bg-status-warning-dot",
    info: "bg-status-info-dot",
    neutral: "bg-status-neutral-dot",
  };

  function handleRowKeydown(event: KeyboardEvent, index: number) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing) return;
    const nextIndex = nextWaterfallIndex(index, event.key, timeline.rows.length);
    if (nextIndex === null) return;
    event.preventDefault();
    if (nextIndex === index) return;
    activeIndex = nextIndex;
    const rows = listEl?.querySelectorAll<HTMLButtonElement>("button[data-waterfall-row]");
    rows?.[nextIndex]?.focus();
    const row = timeline.rows[nextIndex];
    if (row) {
      onAnnounce?.(
        `${row.job.name}, ${jobStateLabel(row.job.state)}, wait ${row.wait?.label ?? "—"}, ` +
          `execution ${row.exec?.label ?? "—"}.`,
      );
    }
  }
</script>

<SurfaceCard as="section" padding="sm" ariaLabelledby="run-waterfall-heading">
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="flex flex-wrap items-center gap-3">
      <SectionHeading id="run-waterfall-heading" title={`Job timeline (${timeline.rows.length})`} />
      {#if onViewModeChange !== undefined}
        <SegmentedToggle
          label="Pipeline view"
          hideLabel
          options={viewOptions}
          value={viewMode}
          onchange={onViewModeChange}
          tone="neutral"
        />
      {/if}
      <span class="font-mono text-xs text-fg-muted">span {timeline.totalLabel}</span>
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

  <div
    bind:this={listEl}
    role="list"
    aria-label="Job execution timeline"
    class="mt-3 max-h-[50vh] space-y-1.5 overflow-y-auto p-1"
  >
    {#each timeline.rows as row, index (row.job.id)}
      {@const stateLabel = jobStateLabel(row.job.state)}
      {@const selected = selectedJobId === row.job.id}
      <div role="listitem">
        <Button
          type="button"
          variant={row.isError ? "danger" : "secondary"}
          size="sm"
          fullWidth
          data-waterfall-row
          aria-current={selected ? "true" : undefined}
          tabindex={activeIndex === index ? 0 : -1}
          aria-label={`${row.job.name}, ${stateLabel}, wait ${row.wait?.label ?? "—"}, ` +
            `execution ${row.exec?.label ?? "—"}`}
          onfocus={() => {
            activeIndex = index;
          }}
          onkeydown={(event: KeyboardEvent) => handleRowKeydown(event, index)}
          onclick={() => onJumpToJob(row.job, "waterfall")}
          class={selected ? "ring-1 ring-accent/60" : ""}
        >
          <span
            class="grid min-h-6 w-full min-w-0 grid-cols-1 items-center gap-2 text-left
                   md:grid-cols-[minmax(0,14rem)_minmax(0,1fr)_14rem]"
          >
            <span class="flex min-w-0 items-center gap-2">
              <span
                aria-hidden="true"
                class={["h-2 w-2 shrink-0 rounded-full", barToneClasses[row.tone]]}
              ></span>
              <span class="truncate font-mono text-xs font-medium text-fg-primary">
                {row.job.name}
              </span>
              <span class="shrink-0 font-mono text-[11px] text-fg-muted">{stateLabel}</span>
            </span>

            <span
              aria-hidden="true"
              class="relative block h-3.5 w-full overflow-hidden rounded-xs border
                   border-border-subtle bg-surface-elevated"
            >
              {#if row.wait && row.wait.widthPct > 0}
                <span
                  class="absolute inset-y-0 min-w-[2px] bg-status-neutral-border"
                  style={`left: ${row.wait.leftPct}%; width: ${row.wait.widthPct}%;`}
                ></span>
              {/if}
              {#if row.exec && row.exec.widthPct > 0}
                <span
                  class={["absolute inset-y-0 min-w-[3px] rounded-xs", barToneClasses[row.tone]]}
                  style={`left: ${row.exec.leftPct}%; width: ${row.exec.widthPct}%;`}
                ></span>
              {/if}
            </span>

            <span class="font-mono text-xs text-fg-muted md:text-right">
              wait {row.wait?.label ?? "—"} · exec {row.exec?.label ?? "—"}
            </span>
          </span>
        </Button>
      </div>
    {/each}
  </div>
</SurfaceCard>
