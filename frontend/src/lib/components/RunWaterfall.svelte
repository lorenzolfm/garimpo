<script lang="ts">
  import { Button, SectionHeading, SurfaceCard, type StatusTone } from "$lib/components/ui";
  import { jobStateLabel } from "$lib/labels";
  import { buildWaterfallTimeline, firstFailedJob, nextWaterfallIndex } from "$lib/run-waterfall";
  import type { JobView, RunView } from "$lib/runs";

  interface Props {
    run: RunView;
    jobs: JobView[];
    now: Date;
    selectedJobId?: string | null;
    anyCollapsed?: boolean;
    onJumpToJob: (job: JobView, reason: "failure" | "waterfall") => void;
    onToggleAll?: () => void;
    onAnnounce?: (message: string) => void;
  }

  let {
    run,
    jobs,
    now,
    selectedJobId = null,
    anyCollapsed = false,
    onJumpToJob,
    onToggleAll,
    onAnnounce,
  }: Props = $props();

  let activeIndex = $state(0);
  let listEl = $state<HTMLDivElement | undefined>(undefined);

  const timeline = $derived(buildWaterfallTimeline(run, jobs, now));
  const failedJob = $derived(firstFailedJob(jobs));

  $effect(() => {
    if (jobs.length === 0) {
      activeIndex = 0;
    } else if (activeIndex >= jobs.length) {
      activeIndex = jobs.length - 1;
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
    if (event.key === " " || event.key === "Enter") {
      event.preventDefault();
      const target = timeline.rows[index];
      if (target) {
        onJumpToJob(target.job, "waterfall");
      }
      return;
    }
    const nextIndex = nextWaterfallIndex(index, event.key, timeline.rows.length);
    if (nextIndex === null || nextIndex === index) {
      return;
    }
    event.preventDefault();
    activeIndex = nextIndex;
    const rows = listEl?.querySelectorAll<HTMLButtonElement>("button[data-waterfall-row]");
    rows?.[nextIndex]?.focus();
    const row = timeline.rows[nextIndex];
    if (row) {
      onAnnounce?.(
        `${row.job.name}, ${jobStateLabel(row.job.state)}, wait ${row.waitLabel}, ` +
          `execution ${row.execLabel}.`,
      );
    }
  }
</script>

<SurfaceCard as="section" padding="sm" ariaLabelledby="run-waterfall-heading">
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="flex flex-wrap items-center gap-3">
      <SectionHeading id="run-waterfall-heading" title={`Job timeline (${jobs.length})`} />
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
      {#if onToggleAll !== undefined}
        <Button type="button" variant="secondary" size="sm" class="min-h-9" onclick={onToggleAll}>
          {anyCollapsed ? "Expand all" : "Collapse all"}
        </Button>
      {/if}
    </div>
  </div>

  <div bind:this={listEl} role="list" aria-label="Job execution timeline" class="mt-3 space-y-1.5">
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
          tabindex={activeIndex === index ? 0 : -1}
          aria-label={`${row.job.name}, ${stateLabel}, wait ${row.waitLabel}, ` +
            `execution ${row.execLabel}`}
          onfocus={() => {
            activeIndex = index;
          }}
          onkeydown={(event: KeyboardEvent) => handleRowKeydown(event, index)}
          onclick={() => onJumpToJob(row.job, "waterfall")}
          class={`grid min-h-9 grid-cols-1 items-center justify-normal gap-2 px-3 py-1.5 text-left
                  sm:grid-cols-[minmax(10rem,14rem)_1fr_auto]${
                    selected ? " ring-1 ring-accent/60" : ""
                  }`}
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
            {#if row.hasWait && row.waitWidthPct > 0}
              <span
                class="absolute inset-y-0 min-w-[2px] bg-status-neutral-border"
                style={`left: ${row.waitLeftPct}%; width: ${row.waitWidthPct}%;`}
              ></span>
            {/if}
            {#if row.hasExec}
              <span
                class={["absolute inset-y-0 min-w-[3px] rounded-xs", barToneClasses[row.tone]]}
                style={`left: ${row.execLeftPct}%; width: ${row.execWidthPct}%;`}
              ></span>
            {/if}
          </span>

          <span class="font-mono text-xs whitespace-nowrap text-fg-muted">
            wait {row.waitLabel} · exec {row.execLabel}
          </span>
        </Button>
      </div>
    {/each}
  </div>
</SurfaceCard>
