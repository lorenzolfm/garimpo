<script lang="ts">
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import SegmentedToggle, {
    type SegmentedToggleOption,
  } from "$lib/components/ui/SegmentedToggle.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import {
    DEFAULT_MUTANT_CLUSTER_FILTER,
    PRIORITY_TIER_FILTERS,
    filterMutationClusters,
    firstClusterSampleDiff,
    formatClusterHeading,
    formatMutantLocation,
    formatMutationScrollRegionLabel,
    mutationToolLabel,
    priorityTierFilterLabel,
    priorityTierLabel,
    priorityTierTone,
    resolveMutantDiffLabels,
    resolveMutationClusters,
    resolveMutationTool,
    type ExclusionHelperView,
    type MutantClusterView,
    type PriorityTierFilter,
  } from "$lib/mutants";
  import { formatShardLabel } from "$lib/shard-label";
  import { formatMutationShareSummary, type ShareProject } from "$lib/share-summary";
  import type { MutationReportView } from "$lib/server/mutants";
  import { untrack } from "svelte";

  let {
    report,
    projectPage = false,
    project,
    onCreateInsight,
  }: {
    report: MutationReportView;
    projectPage?: boolean;
    project?: ShareProject;
    onCreateInsight?: (cluster: MutantClusterView, target: string) => void;
  } = $props();

  const metrics = ["caught", "missed", "timeout", "unviable"] as const;
  const priorityTierOptions: readonly SegmentedToggleOption<PriorityTierFilter>[] =
    PRIORITY_TIER_FILTERS.map((tier) => ({
      value: tier,
      label: priorityTierFilterLabel(tier),
    }));
  const details = $derived(report.details);
  const tool = $derived(resolveMutationTool(details?.tool, report.tool));
  const isStryker = $derived(tool === "stryker");
  const shardLabel = $derived(formatShardLabel(report.shardIndex, report.shardCount));
  const shareableSummary = $derived(
    project && details
      ? formatMutationShareSummary({
          project,
          target: report.target,
          tool,
          shardIndex: report.shardIndex,
          shardCount: report.shardCount,
          incomplete: report.incomplete,
          caught: details.caught,
          missed: details.missed,
          timeout: details.timeout,
          unviable: details.unviable,
          total: details.total,
        })
      : null,
  );
  const clustered = $derived(details ? resolveMutationClusters(details, tool) : null);
  const headingLevels = $derived(
    projectPage
      ? ({ report: "h3", clusters: "h4", cosmetic: "h5" } as const)
      : ({ report: "h2", clusters: "h3", cosmetic: "h4" } as const),
  );

  let priorityTierFilter = $state<PriorityTierFilter>(DEFAULT_MUTANT_CLUSTER_FILTER.priorityTier);
  let newlyMissedOnly = $state(DEFAULT_MUTANT_CLUSTER_FILTER.newlyMissedOnly);

  const filtered = $derived(
    clustered
      ? filterMutationClusters(clustered, {
          priorityTier: priorityTierFilter,
          newlyMissedOnly,
        })
      : null,
  );
  const showCosmeticSection = $derived(
    Boolean(
      clustered &&
      filtered &&
      (filtered.cosmetic.length > 0 || (!filtered.hasActiveFilter && clustered.cosmeticCount > 0)),
    ),
  );
  const filteredCosmeticSurvivorCount = $derived(
    filtered ? filtered.cosmetic.reduce((sum, item) => sum + item.survivorCount, 0) : 0,
  );

  let lastReportKey = untrack(() => `${report.jobId}:${report.offset}`);
  $effect(() => {
    const nextKey = `${report.jobId}:${report.offset}`;
    if (nextKey !== lastReportKey) {
      lastReportKey = nextKey;
      priorityTierFilter = DEFAULT_MUTANT_CLUSTER_FILTER.priorityTier;
      newlyMissedOnly = DEFAULT_MUTANT_CLUSTER_FILTER.newlyMissedOnly;
    }
  });

  function resetFilters(): void {
    priorityTierFilter = DEFAULT_MUTANT_CLUSTER_FILTER.priorityTier;
    newlyMissedOnly = DEFAULT_MUTANT_CLUSTER_FILTER.newlyMissedOnly;
  }
</script>

{#snippet disclosureChevron()}
  <svg
    class="h-4 w-4 shrink-0 text-fg-secondary transition-transform
           in-[details[open]>summary]:rotate-180"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.75"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <path d="M6 9l6 6 6-6" />
  </svg>
{/snippet}

{#snippet exclusionSnippetPanel(
  exclusion: ExclusionHelperView,
  emphasize: boolean,
  clusterLabel: string,
)}
  <div
    class={emphasize
      ? "space-y-2 rounded-control border border-status-warning-border bg-surface p-3"
      : "space-y-2 rounded-control border border-border-default bg-surface p-3"}
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <span class="font-mono text-xs font-medium text-fg-secondary">
        .cargo/mutants.toml exclusion preview
      </span>
      <code class="break-all font-mono text-[11px] text-fg-muted">
        {exclusion.excludeRe}
      </code>
    </div>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <pre
      tabindex="0"
      role="region"
      aria-label={formatMutationScrollRegionLabel({
        kind: "exclusion_preview",
        clusterLabel,
        cosmetic: emphasize,
      })}
      class="overflow-x-auto rounded-control border border-border-subtle bg-canvas p-2 font-mono
             text-xs text-fg-secondary focus-visible:-outline-offset-2"><code
        >{exclusion.mutantsTomlSnippet}</code
      ></pre>
  </div>
{/snippet}

{#snippet clusterCard(cluster: MutantClusterView, cosmeticBucket: boolean)}
  {@const previewDiff = firstClusterSampleDiff(cluster)}
  {@const clusterLabel = formatClusterHeading(cluster.file, cluster.functionName)}
  {@const mutantDiffLabels = resolveMutantDiffLabels(cluster.mutants)}
  <article
    class={cosmeticBucket
      ? "min-w-0 space-y-3 rounded-lg border border-status-warning-border bg-surface p-3.5"
      : "min-w-0 space-y-3 rounded-lg border border-border-default bg-surface p-3.5"}
  >
    <div class="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
      <div class="min-w-0 space-y-2">
        <div class="flex flex-wrap items-center gap-2">
          {#if cosmeticBucket}
            <StatusBadge tone="warning" label="Likely cosmetic" live={false} size="sm" />
            {#each cluster.cosmeticReasons as reason}
              <span
                class="rounded-full border border-status-warning-border bg-status-warning-bg px-2
                       py-0.5 font-mono text-xs text-status-warning-text"
              >
                {reason}
              </span>
            {/each}
          {:else}
            <StatusBadge
              tone={priorityTierTone(cluster.priorityTier)}
              label={priorityTierLabel(cluster.priorityTier)}
              live={false}
              size="sm"
            />
          {/if}
          <span
            class="rounded-control border border-border-default bg-surface-elevated px-2 py-0.5
                   font-mono text-xs text-fg-secondary"
          >
            {cluster.packageName}
          </span>
          <span class="font-mono text-xs font-semibold text-fg-primary tabular-nums">
            {cluster.survivorCount}
            {cluster.survivorCount === 1 ? "survivor" : "survivors"}
          </span>
          {#if cluster.newlyMissedCount > 0}
            <span class="font-mono text-xs text-status-warning-text tabular-nums">
              {cluster.newlyMissedCount} new
            </span>
          {/if}
        </div>
        <div class="break-words font-mono text-xs font-semibold text-fg-primary">
          {clusterLabel}
        </div>
        {#if cluster.mutantKinds.length > 0}
          <div class="flex flex-wrap gap-1.5">
            {#each cluster.mutantKinds as kindEntry}
              <span
                class="rounded-control bg-surface-elevated px-2 py-0.5 font-mono text-[11px]
                       text-fg-secondary tabular-nums"
              >
                {kindEntry.kind} ×{kindEntry.count}
              </span>
            {/each}
          </div>
        {/if}
      </div>

      <div class="flex shrink-0 flex-wrap items-center gap-2">
        {#if cluster.exclusion}
          <CopyButton
            value={cluster.exclusion.mutantsTomlSnippet}
            label="Copy .cargo/mutants.toml"
            ariaLabels={{
              idle: `Copy .cargo/mutants.toml exclusion for ${clusterLabel}`,
              copied: `Copied .cargo/mutants.toml exclusion for ${clusterLabel}`,
              failed: `Copy failed for .cargo/mutants.toml exclusion for ${clusterLabel}`,
            }}
            statusMessage="Copied .cargo/mutants.toml exclude_re snippet"
            variant="secondary"
            size="sm"
            class="font-mono"
          />
          <CopyButton
            value={cluster.exclusion.skipAttributeSnippet}
            label="Copy #[mutants::skip]"
            ariaLabels={{
              idle: `Copy #[mutants::skip] attribute for ${clusterLabel}`,
              copied: `Copied #[mutants::skip] attribute for ${clusterLabel}`,
              failed: `Copy failed for #[mutants::skip] attribute for ${clusterLabel}`,
            }}
            statusMessage="Copied #[mutants::skip] attribute"
            variant="secondary"
            size="sm"
            class="font-mono"
          />
        {/if}
        {#if onCreateInsight}
          <Button
            variant="secondary"
            size="sm"
            aria-label={`Create insight for ${clusterLabel}`}
            onclick={() => onCreateInsight(cluster, report.target)}
          >
            Create insight
          </Button>
        {/if}
      </div>
    </div>

    {#if previewDiff}
      <div class="space-y-1">
        <div class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">
          Sample diff preview
        </div>
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <pre
          tabindex="0"
          role="region"
          aria-label={formatMutationScrollRegionLabel({
            kind: "sample_diff",
            clusterLabel,
            cosmetic: cosmeticBucket,
          })}
          class="max-h-40 overflow-auto rounded-control border border-border-subtle bg-canvas p-2.5
                 font-mono text-xs text-fg-secondary focus-visible:-outline-offset-2"><code
            >{previewDiff}</code
          ></pre>
      </div>
    {/if}

    <details class="min-w-0 rounded-control border border-border-subtle bg-canvas/60">
      <summary
        class="flex min-h-11 cursor-pointer list-none items-center justify-between gap-2
               rounded-control px-3 py-2 font-mono text-xs font-medium text-fg-secondary
               transition-colors select-none hover:text-fg-primary focus-visible:-outline-offset-2
               sm:min-h-9 [&::-webkit-details-marker]:hidden"
      >
        <span class="tabular-nums">
          {#if cluster.mutants.length > 0}
            Inspect {cluster.mutants.length}
            {cluster.mutants.length === 1 ? "mutant" : "mutants"}{#if cluster.exclusion}
              {" "}and exclusion snippet{/if}
          {:else if cluster.exclusion}
            Inspect exclusion snippet
          {:else}
            Inspect mutants
          {/if}
        </span>
        {@render disclosureChevron()}
      </summary>

      <div class="space-y-2.5 border-t border-border-subtle p-3">
        {#each cluster.mutants as mutant, mutantIndex}
          {@const mutantLocation = formatMutantLocation(mutant.file, mutant.line, mutant.column)}
          <div
            class="min-w-0 space-y-2 rounded-control border border-border-default bg-surface p-2.5"
          >
            <div class="flex flex-wrap items-center justify-between gap-2 font-mono text-xs">
              <span class="min-w-0 break-words text-fg-primary">
                {#if mutant.newlyMissed}
                  <span class="text-status-warning-text">New · </span>
                {/if}
                {mutantLocation}
                {mutant.functionName ?? ""}{#if mutant.replacement}
                  → {mutant.replacement}{/if}
              </span>
              <span
                class="rounded-control bg-surface-elevated px-1.5 py-0.5 text-[11px]
                       text-fg-secondary"
              >
                {mutant.kind}
              </span>
            </div>
            {#if mutant.diff}
              <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
              <pre
                tabindex="0"
                role="region"
                aria-label={mutantDiffLabels[mutantIndex]}
                class="overflow-x-auto rounded-control border border-border-subtle bg-canvas p-2
                       font-mono text-xs text-fg-secondary focus-visible:-outline-offset-2"><code
                  >{mutant.diff}</code
                ></pre>
            {:else}
              <p class="text-xs text-fg-secondary">Diff unavailable.</p>
            {/if}
            {#if mutant.excludeRe && mutant.mutantsTomlSnippet}
              <div class="flex flex-wrap items-center justify-between gap-2 pt-0.5">
                <code class="break-all font-mono text-[11px] text-fg-muted">
                  {mutant.excludeRe}
                </code>
                <CopyButton
                  value={mutant.mutantsTomlSnippet}
                  label="Copy mutant exclude_re"
                  ariaLabels={{
                    idle: `Copy mutant exclude_re for ${mutantLocation}`,
                    copied: `Copied mutant exclude_re for ${mutantLocation}`,
                    failed: `Copy failed for mutant exclude_re for ${mutantLocation}`,
                  }}
                  statusMessage="Copied mutant exclude_re snippet"
                  variant="secondary"
                  size="sm"
                  class="font-mono"
                />
              </div>
            {/if}
          </div>
        {/each}
        {#if cluster.mutants.length < cluster.survivorCount}
          <p class="font-mono text-xs text-fg-secondary tabular-nums">
            Showing {cluster.mutants.length} of {cluster.survivorCount} survivors in this cluster.
          </p>
        {/if}
        {#if cluster.exclusion}
          {@render exclusionSnippetPanel(cluster.exclusion, cosmeticBucket, clusterLabel)}
        {/if}
      </div>
    </details>
  </article>
{/snippet}

<section
  id={`mutants-${report.jobId}`}
  class="min-w-0 space-y-4 rounded-lg border border-border-default bg-canvas p-4 text-sm"
>
  <header class="flex flex-wrap items-center justify-between gap-3">
    <div class="flex flex-wrap items-center gap-3">
      <svelte:element this={headingLevels.report} class="font-mono font-semibold text-fg-primary">
        {report.target}
      </svelte:element>
      <span
        class="rounded-control border border-border-default bg-surface-elevated px-2 py-0.5
               font-mono text-xs text-fg-secondary"
      >
        {mutationToolLabel(tool)}
      </span>
      {#if shardLabel}
        <span
          class="rounded-full border border-category-border bg-category-bg px-2.5 py-0.5 font-mono
                 text-xs text-category-text"
        >
          {shardLabel}
        </span>
      {/if}
      {#if projectPage}
        <a
          class="inline-flex min-h-11 min-w-11 items-center text-fg-primary underline
                 underline-offset-2 tabular-nums hover:decoration-2 sm:min-h-0 sm:min-w-0"
          href={`/runs/${report.runId}?mutants=${report.jobId}#mutants-${report.jobId}`}
        >
          Run #{report.runId}
        </a>
      {/if}
      {#if report.incomplete}
        <span class="text-status-warning-text">Incomplete</span>
      {/if}
    </div>
    {#if shareableSummary}
      <CopyButton
        value={shareableSummary}
        label="Copy shareable summary"
        ariaLabels={{
          idle: `Copy shareable summary for ${report.target} mutation report`,
          copied: `Copied shareable summary for ${report.target} mutation report`,
          failed: `Copy failed for shareable summary for ${report.target} mutation report`,
        }}
        statusMessage="Copied shareable summary"
        variant="secondary"
        size="sm"
      />
    {/if}
  </header>
  {#if details && clustered && filtered}
    {@const surviving = clustered.actionableCount + clustered.cosmeticCount}
    {@const tested = details.caught + details.missed + details.timeout + details.unviable}
    <p class="font-mono text-fg-primary tabular-nums">{tested} / {details.total ?? "?"} tested</p>
    <dl class="grid grid-cols-2 gap-3 sm:grid-cols-4">
      {#each metrics as metric}
        <div class="rounded-control border border-border-subtle bg-surface p-3">
          <dt class="capitalize text-fg-secondary">{metric}</dt>
          <dd class="font-mono text-lg text-fg-primary tabular-nums">
            {details[metric]}
          </dd>
        </div>
      {/each}
    </dl>
    <div class="flex flex-wrap items-baseline justify-between gap-2">
      <div class="flex flex-wrap items-baseline gap-2">
        <svelte:element this={headingLevels.clusters} class="font-semibold text-fg-primary">
          Surviving mutant clusters
        </svelte:element>
        {#if surviving > 0}
          <span class="font-mono text-xs text-fg-secondary tabular-nums">
            {clustered.actionableCount} actionable · {clustered.cosmeticCount} likely cosmetic
          </span>
        {/if}
      </div>
      {#if details.previousRunId !== undefined}
        <a
          class="inline-flex min-h-11 items-center text-fg-primary underline underline-offset-2
                 tabular-nums hover:decoration-2 sm:min-h-0"
          href={`/runs/${details.previousRunId}`}
        >
          {details.newlyMissed} new since run #{details.previousRunId}
        </a>
      {:else}
        <span class="text-fg-secondary">No previous report</span>
      {/if}
    </div>
    {#if BigInt(surviving) > details.missed}
      <p class="text-fg-secondary">
        The counts above cover this job. The clusters also include survivors from earlier shards.
      </p>
    {/if}
    {#if details.survivorsTruncated}
      <p class="text-status-warning-text">
        Some survivors from earlier shards are missing because the report reached its limit.
      </p>
    {/if}
    {#if surviving === 0}
      <p class="text-fg-secondary">No survivors among the tested mutants.</p>
    {:else}
      {#if filtered.totalClusterCount > 0}
        <div
          class="flex flex-col gap-3 rounded-control border border-border-subtle bg-surface p-3
                 sm:flex-row sm:flex-wrap sm:items-center sm:justify-between"
        >
          <div class="flex flex-wrap items-center gap-2">
            <SegmentedToggle
              label="Filter clusters by priority tier"
              hideLabel
              tone="strong"
              layout="wrap"
              options={priorityTierOptions}
              bind:value={priorityTierFilter}
            />
            <Button
              variant={newlyMissedOnly ? "warning" : "secondary"}
              size="sm"
              aria-pressed={newlyMissedOnly}
              onclick={() => (newlyMissedOnly = !newlyMissedOnly)}
            >
              Newly missed only
            </Button>
          </div>
          <div class="flex flex-wrap items-center gap-2.5">
            <span class="font-mono text-xs text-fg-secondary tabular-nums" aria-live="polite">
              Showing {filtered.visibleClusterCount} of {filtered.totalClusterCount}
              {filtered.totalClusterCount === 1 ? "cluster" : "clusters"}
            </span>
            {#if filtered.hasActiveFilter}
              <Button variant="secondary" size="sm" onclick={resetFilters}>Reset filters</Button>
            {/if}
          </div>
        </div>
      {/if}

      {#if filtered.visibleClusterCount === 0 && filtered.hasActiveFilter}
        <AlertBanner tone="status" title="No mutant clusters match the active filters">
          {#snippet action()}
            <Button variant="secondary" size="sm" onclick={resetFilters}>Clear filters</Button>
          {/snippet}
          <p class="text-xs text-fg-secondary tabular-nums">
            Showing 0 of {filtered.totalClusterCount}
            {filtered.totalClusterCount === 1 ? "cluster" : "clusters"}. Try switching priority tier
            or turning off Newly missed only.
          </p>
        </AlertBanner>
      {:else}
        {#if filtered.actionable.length > 0}
          <div class="space-y-3">
            {#each filtered.actionable as cluster (cluster.id)}
              {@render clusterCard(cluster, false)}
            {/each}
          </div>
        {:else if filtered.cosmetic.length > 0}
          <p class="text-fg-secondary">
            {filtered.hasActiveFilter
              ? "No actionable surviving mutants match the current filter; remaining visible " +
                "survivors are flagged as likely cosmetic."
              : "No actionable surviving mutants; all remaining survivors are flagged as likely " +
                "cosmetic."}
          </p>
        {/if}

        {#if showCosmeticSection}
          <section
            aria-label="Likely cosmetic mutants"
            class="space-y-3 rounded-lg border border-status-warning-border bg-status-warning-bg/30
                   p-4"
          >
            <div class="space-y-1">
              <svelte:element
                this={headingLevels.cosmetic}
                class="font-semibold text-status-warning-text tabular-nums"
              >
                Likely cosmetic / review for exclusion ({filtered.hasActiveFilter
                  ? `${filteredCosmeticSurvivorCount} of ${clustered.cosmeticCount}`
                  : clustered.cosmeticCount})
              </svelte:element>
              <p class="text-xs text-fg-secondary">
                {#if isStryker}
                  Logging, telemetry, and formatting mutations — review and disable in your Stryker
                  config or with a Stryker disable comment.
                {:else}
                  Logging, telemetry, and Display/Debug formatting mutations — review and mute
                  cleanly in <code class="font-mono">.cargo/mutants.toml</code> or with
                  <code class="font-mono">#[mutants::skip]</code>.
                {/if}
              </p>
            </div>
            {#if filtered.cosmetic.length > 0}
              <div class="space-y-3">
                {#each filtered.cosmetic as cluster (cluster.id)}
                  {@render clusterCard(cluster, true)}
                {/each}
              </div>
            {:else}
              <p class="font-mono text-xs text-fg-secondary">
                Cosmetic clusters omitted due to response size budget; page through flat survivors
                below to inspect individual entries.
              </p>
            {/if}
          </section>
        {/if}
      {/if}
    {/if}
    {#if report.offset || details.nextOffset !== undefined}
      <nav
        aria-label="Survivor pages"
        class="flex flex-wrap gap-4 text-fg-primary underline underline-offset-2"
      >
        {#if report.offset}
          <a
            class="inline-flex min-h-11 items-center hover:decoration-2 sm:min-h-0"
            href={`?mutants=${report.jobId}#mutants-${report.jobId}`}>First page</a
          >
        {/if}
        {#if details.nextOffset !== undefined}
          <a
            class="inline-flex min-h-11 items-center hover:decoration-2 sm:min-h-0"
            href={`?mutants=${report.jobId}&offset=${details.nextOffset}#mutants-${report.jobId}`}
          >
            Next survivors →
          </a>
        {/if}
      </nav>
    {/if}
  {:else if details === undefined}
    <a
      class="inline-flex min-h-11 items-center text-fg-primary underline underline-offset-2
             hover:decoration-2 sm:min-h-0"
      href={`?mutants=${report.jobId}#mutants-${report.jobId}`}
    >
      Show report
    </a>
  {:else}
    <p class="text-fg-secondary">Mutation report unavailable.</p>
  {/if}
</section>
