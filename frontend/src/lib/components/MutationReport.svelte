<script lang="ts">
  import { CopyButton, StatusBadge } from "$lib/components/ui";
  import {
    formatClusterHeading,
    priorityTierLabel,
    priorityTierTone,
    resolveMutationClusters,
    type MutantClusterView,
  } from "$lib/mutants";
  import { formatShardLabel } from "$lib/schedule";
  import type { MutationReportView } from "$lib/server/mutants";

  let {
    report,
    projectPage = false,
  }: {
    report: MutationReportView;
    projectPage?: boolean;
  } = $props();
  const metrics = ["caught", "missed", "timeout", "unviable"] as const;
  const details = $derived(report.details);
  const shardLabel = $derived(formatShardLabel(report.shardIndex, report.shardCount));
  const clustered = $derived(details ? resolveMutationClusters(details) : null);
</script>

{#snippet exclusionSnippetPanel(cluster: MutantClusterView, emphasize: boolean)}
  <div
    class={emphasize
      ? "space-y-2 rounded border border-amber-500/30 bg-zinc-900/80 p-3"
      : "space-y-2 rounded border border-zinc-800 bg-zinc-900/60 p-3"}
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <span class="font-mono text-xs font-medium text-fg-secondary">
        .cargo/mutants.toml exclusion helper
      </span>
      <div class="flex flex-wrap items-center gap-2">
        <CopyButton
          value={cluster.exclusion.mutantsTomlSnippet}
          label="Copy .cargo/mutants.toml"
          statusMessage="Copied .cargo/mutants.toml exclude_re snippet"
          class="rounded border border-zinc-700 bg-zinc-900 px-2.5 py-1 font-mono text-xs
                 text-fg-primary hover:border-zinc-500"
        />
        <CopyButton
          value={cluster.exclusion.skipAttributeSnippet}
          label="Copy #[mutants::skip]"
          statusMessage="Copied #[mutants::skip] attribute"
          class="rounded border border-zinc-700 bg-zinc-900 px-2.5 py-1 font-mono text-xs
                 text-fg-primary hover:border-zinc-500"
        />
      </div>
    </div>
    <pre
      class="overflow-x-auto rounded border border-zinc-800 bg-zinc-950 p-2 font-mono text-xs
             text-fg-secondary"><code>{cluster.exclusion.mutantsTomlSnippet}</code></pre>
  </div>
{/snippet}

{#snippet clusterCard(cluster: MutantClusterView, cosmeticBucket: boolean)}
  <article
    class={cosmeticBucket
      ? "min-w-0 space-y-3 rounded-lg border border-amber-500/30 bg-zinc-950/90 p-3.5"
      : "min-w-0 space-y-3 rounded-lg border border-zinc-800 bg-zinc-950 p-3.5"}
  >
    <details class="min-w-0 space-y-3">
      <summary class="cursor-pointer space-y-2">
        <div class="flex flex-wrap items-center gap-2">
          {#if cosmeticBucket}
            <StatusBadge tone="warning" label="Likely cosmetic" live={false} size="sm" />
            {#each cluster.cosmeticReasons as reason}
              <span
                class="rounded-full border border-amber-400/35 bg-amber-500/10 px-2 py-0.5
                       font-mono text-xs text-amber-200"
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
            class="rounded border border-zinc-700 bg-zinc-900 px-2 py-0.5 font-mono text-xs
                   text-fg-secondary"
          >
            {cluster.packageName}
          </span>
          <span class="font-mono text-xs font-semibold text-fg-primary">
            {cluster.survivorCount}
            {cluster.survivorCount === 1 ? "survivor" : "survivors"}
          </span>
          {#if cluster.newlyMissedCount > 0}
            <span class="font-mono text-xs text-amber-300">
              {cluster.newlyMissedCount} new
            </span>
          {/if}
        </div>
        <div class="break-words font-mono text-xs font-semibold text-fg-primary">
          {formatClusterHeading(cluster.file, cluster.functionName)}
        </div>
        {#if cluster.mutantKinds.length > 0}
          <div class="flex flex-wrap gap-1.5">
            {#each cluster.mutantKinds as kindEntry}
              <span class="rounded bg-zinc-900 px-2 py-0.5 font-mono text-[11px] text-fg-secondary">
                {kindEntry.kind} ×{kindEntry.count}
              </span>
            {/each}
          </div>
        {/if}
      </summary>

      <div class="space-y-2 border-t border-zinc-800 pt-3">
        {#each cluster.mutants as mutant}
          <details class="min-w-0 rounded border border-zinc-800 bg-zinc-950">
            <summary
              class="flex cursor-pointer flex-wrap items-center justify-between gap-2 p-2.5
                     font-mono text-xs"
            >
              <span class="min-w-0 break-words">
                {#if mutant.newlyMissed}<span class="text-amber-300">New · </span>{/if}
                {mutant.file}:{mutant.line}:{mutant.column}
                {mutant.functionName ?? ""} → {mutant.replacement}
              </span>
              <span class="rounded bg-zinc-900 px-1.5 py-0.5 text-[11px] text-fg-secondary">
                {mutant.kind}
              </span>
            </summary>
            <div class="space-y-2 border-t border-zinc-800 p-2.5">
              {#if mutant.diff}
                <pre class="overflow-x-auto text-xs">{mutant.diff}</pre>
              {:else}
                <p class="text-xs text-fg-secondary">Diff unavailable.</p>
              {/if}
              <div class="flex flex-wrap items-center justify-between gap-2 pt-1">
                <code class="break-all font-mono text-[11px] text-fg-secondary">
                  {mutant.excludeRe}
                </code>
                <CopyButton
                  value={mutant.mutantsTomlSnippet}
                  label="Copy mutant exclude_re"
                  statusMessage="Copied mutant exclude_re snippet"
                  class="rounded border border-zinc-700 bg-zinc-900 px-2 py-0.5 font-mono
                         text-[11px] text-fg-primary hover:border-zinc-500"
                />
              </div>
            </div>
          </details>
        {/each}
        {#if cluster.mutants.length < cluster.survivorCount}
          <p class="font-mono text-xs text-fg-secondary">
            Showing {cluster.mutants.length} of {cluster.survivorCount} survivors in this cluster.
          </p>
        {/if}
        {#if !cosmeticBucket}
          {@render exclusionSnippetPanel(cluster, false)}
        {/if}
      </div>
    </details>
    {#if cosmeticBucket}
      {@render exclusionSnippetPanel(cluster, true)}
    {/if}
  </article>
{/snippet}

<section
  id={`mutants-${report.jobId}`}
  class="min-w-0 space-y-4 rounded-lg border border-zinc-800 bg-zinc-950 p-4 text-sm"
>
  <header class="flex flex-wrap items-center gap-3">
    <h2 class="font-mono font-semibold text-fg-primary">{report.target}</h2>
    {#if shardLabel}
      <span
        class="rounded-full border border-violet-400/40 bg-violet-500/15 px-2.5 py-0.5 font-mono
               text-xs text-violet-200"
      >
        {shardLabel}
      </span>
    {/if}
    {#if projectPage}
      <a
        class="text-accent hover:underline"
        href={`/runs/${report.runId}?mutants=${report.jobId}#mutants-${report.jobId}`}
      >
        Run #{report.runId}
      </a>
    {/if}
    {#if report.incomplete}
      <span class="text-amber-300">Incomplete</span>
    {/if}
  </header>
  {#if details && clustered}
    {@const tested = details.caught + details.missed + details.timeout + details.unviable}
    <p class="font-mono text-fg-primary">{tested} / {details.total ?? "?"} tested</p>
    <dl class="grid grid-cols-2 gap-3 sm:grid-cols-4">
      {#each metrics as metric}
        <div class="rounded bg-zinc-900 p-3">
          <dt class="capitalize text-fg-secondary">{metric}</dt>
          <dd class="font-mono text-lg">
            {details[metric]}
          </dd>
        </div>
      {/each}
    </dl>
    <div class="flex flex-wrap items-baseline justify-between gap-2">
      <div class="flex flex-wrap items-baseline gap-2">
        <h3 class="font-semibold">Surviving mutant clusters</h3>
        {#if details.missed > 0n}
          <span class="font-mono text-xs text-fg-secondary">
            {clustered.actionableCount} actionable · {clustered.cosmeticCount} likely cosmetic
          </span>
        {/if}
      </div>
      {#if details.previousRunId !== undefined}
        <a class="text-accent hover:underline" href={`/runs/${details.previousRunId}`}>
          {details.newlyMissed} new since run #{details.previousRunId}
        </a>
      {:else}
        <span class="text-fg-secondary">No previous report</span>
      {/if}
    </div>
    {#if details.missed === 0n}
      <p class="text-fg-secondary">No survivors among the tested mutants.</p>
    {:else}
      {#if clustered.actionable.length > 0}
        <div class="space-y-3">
          {#each clustered.actionable as cluster (cluster.id)}
            {@render clusterCard(cluster, false)}
          {/each}
        </div>
      {:else if clustered.cosmetic.length > 0}
        <p class="text-fg-secondary">
          No actionable surviving mutants; all remaining survivors are flagged as likely cosmetic.
        </p>
      {/if}

      {#if clustered.cosmetic.length > 0 || clustered.cosmeticCount > 0}
        <section
          aria-label="Likely cosmetic mutants"
          class="space-y-3 rounded-lg border border-amber-500/30 bg-amber-950/15 p-4"
        >
          <div class="space-y-1">
            <h4 class="font-semibold text-amber-200">
              Likely cosmetic / review for exclusion ({clustered.cosmeticCount})
            </h4>
            <p class="text-xs text-fg-secondary">
              Logging, telemetry, and Display/Debug formatting mutations — review and mute cleanly
              in <code class="font-mono">.cargo/mutants.toml</code> or with
              <code class="font-mono">#[mutants::skip]</code>.
            </p>
          </div>
          {#if clustered.cosmetic.length > 0}
            <div class="space-y-3">
              {#each clustered.cosmetic as cluster (cluster.id)}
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
    {#if report.offset || details.nextOffset !== undefined}
      <nav aria-label="Survivor pages" class="flex flex-wrap gap-4 text-accent">
        {#if report.offset}
          <a href={`?mutants=${report.jobId}#mutants-${report.jobId}`}>First page</a>
        {/if}
        {#if details.nextOffset !== undefined}
          <a href={`?mutants=${report.jobId}&offset=${details.nextOffset}#mutants-${report.jobId}`}>
            Next survivors →
          </a>
        {/if}
      </nav>
    {/if}
  {:else if details === undefined}
    <a
      class="text-accent hover:underline"
      href={`?mutants=${report.jobId}#mutants-${report.jobId}`}
    >
      Show report
    </a>
  {:else}
    <p class="text-fg-secondary">Mutation report unavailable.</p>
  {/if}
</section>
