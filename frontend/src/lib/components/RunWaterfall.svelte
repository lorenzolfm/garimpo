<script lang="ts">
  import { Button, SectionHeading, SurfaceCard, type StatusTone } from "$lib/components/ui";
  import { jobStateLabel } from "$lib/labels";
  import { nextWaterfallIndex, type WaterfallTimeline } from "$lib/run-waterfall";
  import type { JobView } from "$lib/runs";

  interface Props {
    timeline: WaterfallTimeline;
    failedJob: JobView | null;
    selectedJobId?: string | null;
    embedded?: boolean;
    relatedJobIds?: ReadonlySet<string> | null;
    criticalPathJobIds?: ReadonlySet<string> | null;
    criticalPathActive?: boolean;
    onJumpToJob: (job: JobView, reason: "failure" | "waterfall") => void;
    onHoverJob?: (jobId: string | null) => void;
    onAnnounce?: (message: string) => void;
  }

  let {
    timeline,
    failedJob,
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
      onHoverJob?.(row.job.id);
      onAnnounce?.(
        `${row.job.name}, ${jobStateLabel(row.job.state)}, wait ${row.wait?.label ?? "—"}, ` +
          `execution ${row.exec?.label ?? "—"}.`,
      );
    }
  }
</script>

{#snippet waterfallRows()}
  <div
    bind:this={listEl}
    role="list"
    aria-label="Job execution timeline"
    class={embedded
      ? "max-h-[50vh] space-y-1.5 overflow-y-auto pr-0.5"
      : "mt-3 max-h-[50vh] space-y-1.5 overflow-y-auto p-1"}
  >
    {#each timeline.rows as row, index (row.job.id)}
      {@const stateLabel = jobStateLabel(row.job.state)}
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
          tabindex={activeIndex === index ? 0 : -1}
          aria-label={`${row.job.name}, ${stateLabel}, wait ${row.wait?.label ?? "—"}, ` +
            `execution ${row.exec?.label ?? "—"}`}
          onmouseenter={() => onHoverJob?.(row.job.id)}
          onmouseleave={() => onHoverJob?.(null)}
          onfocus={() => {
            activeIndex = index;
            onHoverJob?.(row.job.id);
          }}
          onblur={() => onHoverJob?.(null)}
          onkeydown={(event: KeyboardEvent) => handleRowKeydown(event, index)}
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
              ? "grid min-h-6 w-full min-w-0 grid-cols-12 items-center gap-2 text-left"
              : "grid min-h-6 w-full min-w-0 grid-cols-1 items-center gap-2 text-left " +
                "md:grid-cols-[minmax(0,14rem)_minmax(0,1fr)_14rem]"}
          >
            <span
              class={embedded
                ? "col-span-4 flex min-w-0 items-center gap-1.5"
                : "flex min-w-0 items-center gap-2"}
            >
              <span
                aria-hidden="true"
                class={["h-2 w-2 shrink-0 rounded-full", barToneClasses[row.tone]]}
              ></span>
              <span
                class={[
                  "truncate font-mono text-xs text-fg-primary",
                  selected ? "font-semibold" : "font-medium",
                ]}
              >
                {row.job.name}
              </span>
              {#if !embedded}
                <span class="shrink-0 font-mono text-[11px] text-fg-muted">{stateLabel}</span>
              {/if}
            </span>

            <span
              aria-hidden="true"
              class={[
                "relative block h-3.5 w-full overflow-hidden rounded-xs border " +
                  "border-border-subtle bg-surface-elevated",
                embedded && "col-span-6",
                isCritical && "border-accent/50",
              ]}
            >
              {#if isSkipped}
                <span
                  class="absolute inset-y-0.5 right-3 left-1/2 rounded-xs border border-dashed
                         border-border-strong bg-surface-subtle"
                ></span>
              {:else}
                {#if row.wait && row.wait.widthPct > 0}
                  <span
                    class="absolute inset-y-0 min-w-[2px] bg-status-neutral-border"
                    style={`left: ${row.wait.leftPct}%; width: ${row.wait.widthPct}%;`}
                  ></span>
                {/if}
                {#if row.exec && row.exec.widthPct > 0}
                  <span
                    class={[
                      "absolute inset-y-0 min-w-[3px] rounded-xs",
                      barToneClasses[row.tone],
                      isCritical && "ring-1 ring-accent",
                    ]}
                    style={`left: ${row.exec.leftPct}%; width: ${row.exec.widthPct}%;`}
                  ></span>
                {/if}
              {/if}
            </span>

            {#if embedded}
              <span
                class={[
                  "col-span-2 truncate text-right font-mono text-[11px]",
                  row.isError ? "text-status-error-text" : "text-fg-muted",
                ]}
              >
                {isSkipped ? stateLabel : (row.exec?.label ?? row.wait?.label ?? "—")}
              </span>
            {:else}
              <span class="font-mono text-xs text-fg-muted md:text-right">
                wait {row.wait?.label ?? "—"} · exec {row.exec?.label ?? "—"}
              </span>
            {/if}
          </span>
        </Button>
      </div>
    {/each}
  </div>
{/snippet}

{#if embedded}
  <div class="flex flex-col p-4">
    <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
      <span class="font-mono text-[11px] font-medium tracking-wider text-fg-secondary uppercase">
        Execution timeline
      </span>
      <span class="font-mono text-[11px] text-fg-muted">0s · span {timeline.totalLabel}</span>
    </div>
    {@render waterfallRows()}
  </div>
{:else}
  <SurfaceCard as="section" padding="sm" ariaLabelledby="run-waterfall-heading">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="flex flex-wrap items-center gap-3">
        <SectionHeading
          id="run-waterfall-heading"
          title={`Job timeline (${timeline.rows.length})`}
        />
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
    {@render waterfallRows()}
  </SurfaceCard>
{/if}
