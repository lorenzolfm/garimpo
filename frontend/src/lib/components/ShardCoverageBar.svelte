<script lang="ts">
  import {
    formatShardCoverageSummary,
    shardCoveragePercent,
    type ShardCycleCoverageView,
  } from "$lib/schedule";

  let {
    coverage,
    compact = false,
  }: {
    coverage: ShardCycleCoverageView;
    compact?: boolean;
  } = $props();

  const coveredSet = $derived(new Set(coverage.coveredShards));
  const percent = $derived(shardCoveragePercent(coverage));
  const summary = $derived(formatShardCoverageSummary(coverage));
  const shardIndices = $derived(Array.from({ length: coverage.shardCount }, (_, index) => index));
  const groupLabel = $derived(
    `Shard cycle coverage: ${summary} (${percent}%), ` +
      `next shard ${coverage.nextShard}/${coverage.shardCount}`,
  );

  function shardTitle(index: number, covered: boolean, isNext: boolean): string {
    const coveredPart = covered ? " (covered)" : "";
    const nextPart = isNext ? " (next)" : "";
    return `shard ${index}/${coverage.shardCount}${coveredPart}${nextPart}`;
  }
</script>

{#if compact}
  <div class="space-y-1">
    <div class="flex flex-wrap items-center gap-1.5 font-mono text-xs text-fg-primary">
      <span>next {coverage.nextShard}/{coverage.shardCount}</span>
      <span class="text-fg-secondary">· {summary}</span>
    </div>
    <div role="img" aria-label={groupLabel} class="flex flex-wrap items-center gap-1">
      {#each shardIndices as index (index)}
        {@const covered = coveredSet.has(index)}
        {@const isNext = index === coverage.nextShard}
        <span
          title={shardTitle(index, covered, isNext)}
          class={[
            "h-2 w-3 rounded-[2px] border",
            covered
              ? "border-status-ok-dot/60 bg-status-ok-bg"
              : "border-border-default bg-surface-subtle",
            isNext && "ring-1 ring-fg-primary ring-offset-1 ring-offset-surface",
          ]}
        ></span>
      {/each}
    </div>
  </div>
{:else}
  <div class="space-y-2">
    <div class="flex flex-wrap items-baseline justify-between gap-2 font-mono text-xs">
      <span class="text-fg-primary">
        {summary}
        {#if coverage.recentSlotsCount > 0}
          <span class="text-status-ok-text">({percent}%)</span>
        {/if}
      </span>
      <span class="text-fg-secondary">
        next shard {coverage.nextShard}/{coverage.shardCount}
      </span>
    </div>
    <div role="img" aria-label={groupLabel} class="flex flex-wrap items-center gap-1.5">
      {#each shardIndices as index (index)}
        {@const covered = coveredSet.has(index)}
        {@const isNext = index === coverage.nextShard}
        <span
          title={shardTitle(index, covered, isNext)}
          class={[
            "inline-flex min-w-7 items-center justify-center rounded border px-1.5 py-0.5 ",
            "font-mono text-[11px]",
            covered
              ? "border-status-ok-border bg-status-ok-bg text-status-ok-text"
              : "border-border-default bg-surface-subtle text-fg-muted",
            isNext && "ring-1 ring-fg-primary ring-offset-1 ring-offset-surface",
          ]}
        >
          {index}
        </span>
      {/each}
    </div>
  </div>
{/if}
