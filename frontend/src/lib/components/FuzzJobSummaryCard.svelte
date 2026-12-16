<script lang="ts">
  import {
    crashKindTone,
    deltaToneClass,
    formatBytes,
    formatCompactCount,
    formatCount,
    formatMetricDelta,
    shortSignature,
    type FuzzJobSummaryView,
  } from "$lib/fuzz";

  interface Props {
    summary: FuzzJobSummaryView;
    projectSlug: string | null;
  }

  let { summary, projectSlug }: Props = $props();

  const prev = $derived(summary.previous);
  const crashesDelta = $derived(
    formatMetricDelta(summary.metrics.crashesFound, prev?.metrics.crashesFound ?? null, "crashes"),
  );
  const execsDelta = $derived(
    formatMetricDelta(summary.metrics.executions, prev?.metrics.executions ?? null, "count"),
  );
  const coverageDelta = $derived(
    formatMetricDelta(summary.metrics.coverageEdges, prev?.metrics.coverageEdges ?? null, "count"),
  );
  const corpusFilesDelta = $derived(
    formatMetricDelta(summary.metrics.corpusFiles, prev?.metrics.corpusFiles ?? null, "count"),
  );
  const corpusBytesDelta = $derived(
    formatMetricDelta(
      summary.metrics.corpusTotalBytes,
      prev?.metrics.corpusTotalBytes ?? null,
      "bytes",
    ),
  );
</script>

<section
  aria-label={`Fuzzing summary for ${summary.targetName}`}
  class="space-y-4 border-b border-zinc-800 bg-zinc-950/60 px-4 py-4"
>
  <div class="flex flex-wrap items-center justify-between gap-2">
    <div class="flex flex-wrap items-center gap-2 text-xs">
      <span class="font-mono font-semibold text-zinc-200">Fuzzing target: {summary.targetName}</span
      >
      {#if projectSlug}
        <a
          href={`/projects/${projectSlug}/fuzzing`}
          class="font-mono text-amber-300 underline decoration-amber-400/40 underline-offset-2
                 hover:text-amber-200"
        >
          View project fuzzing
        </a>
      {/if}
    </div>
    <p class="font-mono text-xs text-fg-muted">
      {#if prev}
        Compared with
        <a
          href={`/runs/${prev.runId}#job-${prev.jobId}`}
          class="text-fg-secondary underline underline-offset-2 hover:text-fg-primary"
        >
          last run #{prev.runId}
        </a>
      {:else}
        First completed run for this target
      {/if}
    </p>
  </div>

  <dl class="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
    <div class="rounded border border-zinc-800 bg-zinc-900/60 px-3 py-2.5">
      <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Crashes found</dt>
      <dd class="mt-1 flex items-baseline gap-2">
        <span
          class={`font-mono text-lg font-semibold ${
            summary.metrics.crashesFound > 0 ? "text-rose-300" : "text-emerald-300"
          }`}
        >
          {formatCount(summary.metrics.crashesFound)}
        </span>
        {#if crashesDelta}
          <span class={`font-mono text-xs ${deltaToneClass(crashesDelta.tone)}`}>
            {crashesDelta.text}
          </span>
        {/if}
      </dd>
      {#if prev}
        <p class="mt-0.5 font-mono text-[11px] text-fg-muted">
          prev: {formatCount(prev.metrics.crashesFound)}
        </p>
      {/if}
    </div>

    <div class="rounded border border-zinc-800 bg-zinc-900/60 px-3 py-2.5">
      <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Executions</dt>
      <dd class="mt-1 flex items-baseline gap-2">
        <span class="font-mono text-lg font-semibold text-zinc-100">
          {formatCompactCount(summary.metrics.executions)}
        </span>
        {#if execsDelta}
          <span class={`font-mono text-xs ${deltaToneClass(execsDelta.tone)}`}>
            {execsDelta.text}
          </span>
        {/if}
      </dd>
      <p class="mt-0.5 font-mono text-[11px] text-fg-muted">
        {#if summary.metrics.execsPerSec !== null}
          {formatCompactCount(summary.metrics.execsPerSec)} exec/s
        {:else if prev}
          prev: {formatCompactCount(prev.metrics.executions)}
        {:else}
          —
        {/if}
      </p>
    </div>

    <div class="rounded border border-zinc-800 bg-zinc-900/60 px-3 py-2.5">
      <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Coverage</dt>
      <dd class="mt-1 flex items-baseline gap-2">
        <span class="font-mono text-lg font-semibold text-zinc-100">
          {formatCount(summary.metrics.coverageEdges)}
          {#if summary.metrics.coverageEdges !== null}
            <span class="text-xs font-normal text-fg-secondary">edges</span>
          {/if}
        </span>
        {#if coverageDelta}
          <span class={`font-mono text-xs ${deltaToneClass(coverageDelta.tone)}`}>
            {coverageDelta.text}
          </span>
        {/if}
      </dd>
      <p class="mt-0.5 font-mono text-[11px] text-fg-muted">
        {#if summary.metrics.features !== null}
          {formatCount(summary.metrics.features)} features
          {#if prev && prev.metrics.coverageEdges !== null}
            · prev {formatCount(prev.metrics.coverageEdges)}
          {/if}
        {:else if prev}
          prev: {formatCount(prev.metrics.coverageEdges)} edges
        {:else}
          —
        {/if}
      </p>
    </div>

    <div class="rounded border border-zinc-800 bg-zinc-900/60 px-3 py-2.5">
      <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Corpus size</dt>
      <dd class="mt-1 flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
        <span class="font-mono text-lg font-semibold text-zinc-100">
          {formatCount(summary.metrics.corpusFiles)}
          {#if summary.metrics.corpusFiles !== null}
            <span class="text-xs font-normal text-fg-secondary">
              {summary.metrics.corpusFiles === 1 ? "file" : "files"}
            </span>
          {/if}
        </span>
        {#if corpusFilesDelta}
          <span class={`font-mono text-xs ${deltaToneClass(corpusFilesDelta.tone)}`}>
            {corpusFilesDelta.text}
          </span>
        {/if}
      </dd>
      <p class="mt-0.5 font-mono text-[11px] text-fg-muted">
        {formatBytes(summary.metrics.corpusTotalBytes)}
        {#if corpusBytesDelta}
          <span class={`ml-1 ${deltaToneClass(corpusBytesDelta.tone)}`}>
            ({corpusBytesDelta.text})
          </span>
        {/if}
      </p>
    </div>
  </dl>

  {#if summary.crashes.length > 0}
    <div class="space-y-2">
      <h3 class="font-mono text-xs font-semibold uppercase tracking-wider text-rose-300">
        Captured crashes ({summary.crashes.length})
      </h3>
      <ul class="divide-y divide-zinc-800 rounded border border-rose-500/30 bg-zinc-900/50">
        {#each summary.crashes as crash (crash.artifactPublicId)}
          <li class="flex flex-wrap items-center justify-between gap-3 px-3 py-2.5 text-xs">
            <div class="min-w-0 space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <span
                  class={[
                    "rounded border px-1.5 py-0.5 font-mono text-[11px]",
                    crashKindTone(crash.kind),
                  ]}
                >
                  {crash.kind}
                </span>
                <span class="font-mono text-zinc-200">{shortSignature(crash.signature)}</span>
                <span class="font-mono text-fg-muted">{formatBytes(crash.sizeBytes)}</span>
                {#if crash.acknowledgedAt !== null}
                  <span
                    class="rounded border border-zinc-700 bg-zinc-900 px-1.5 py-0.5 font-mono
                           text-[11px] text-fg-secondary"
                  >
                    acknowledged
                  </span>
                {/if}
              </div>
              {#if crash.errorSummary}
                <p class="truncate font-mono text-[11px] text-fg-secondary">{crash.errorSummary}</p>
              {/if}
            </div>
            {#if projectSlug}
              <a
                href={`/projects/${projectSlug}/crashes/${crash.artifactPublicId}`}
                class="inline-flex min-h-8 shrink-0 items-center rounded border border-amber-400/50
                       bg-amber-400/10 px-3 font-medium text-amber-200 transition-colors
                       hover:bg-amber-400/20"
              >
                Inspect &amp; reproduce
              </a>
            {/if}
          </li>
        {/each}
      </ul>
    </div>
  {/if}
</section>
