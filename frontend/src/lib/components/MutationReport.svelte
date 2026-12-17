<script lang="ts">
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
</script>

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
  {#if details}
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
      <h3 class="font-semibold">Surviving mutants</h3>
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
    {/if}
    {#each details.survivors as mutant}
      <details class="min-w-0 rounded border border-zinc-800">
        <summary class="cursor-pointer break-words p-3 font-mono text-xs">
          {#if mutant.newlyMissed}<span class="text-amber-300">New · </span>{/if}
          {mutant.file}:{mutant.line}:{mutant.column}
          {mutant.functionName ?? ""} → {mutant.replacement}
        </summary>
        {#if mutant.diff}
          <pre class="overflow-x-auto border-t border-zinc-800 p-3 text-xs">{mutant.diff}</pre>
        {:else}
          <p class="p-3 text-fg-secondary">Diff unavailable.</p>
        {/if}
      </details>
    {/each}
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
