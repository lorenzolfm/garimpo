<script lang="ts">
  import { enhance } from "$app/forms";
  import { AlertBanner, DataTable, StatusBadge } from "$lib/components/ui";
  import type { DataTableColumns } from "$lib/components/ui";
  import {
    crashKindTone,
    deltaToneClass,
    formatBytes,
    formatCompactCount,
    formatCorpusSummary,
    formatCount,
    formatMetricDelta,
    shortCommit,
    shortSignature,
  } from "$lib/fuzz";
  import { formatTime, stateTone } from "$lib/runs";
  import type { ActionData, PageData } from "./$types";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let acknowledgingId = $state<string | null>(null);

  const slug = $derived(data.project.slug);
  const targets = $derived(data.fuzzing.targets);
  const unacked = $derived(data.fuzzing.unacknowledgedCrashes);
  const acked = $derived(data.fuzzing.acknowledgedCrashes);
  const showingAcked = $derived(data.crashesTab === "acknowledged");
  const visibleCrashes = $derived(showingAcked ? acked : unacked);

  const targetColumns: DataTableColumns = [
    { label: "Target" },
    { label: "Last run" },
    { label: "Crashes", align: "right" },
    { label: "Executions", align: "right" },
    { label: "Coverage", align: "right" },
    { label: "Corpus", align: "right" },
    { label: "Finished", align: "right" },
  ];
</script>

<div class="space-y-8">
  {#if form?.problem}
    <AlertBanner tone="error">{form.problem}</AlertBanner>
  {:else if form?.acknowledged}
    <AlertBanner tone="ok">
      Crash acknowledged and moved to
      <a
        href={`/projects/${slug}/fuzzing?crashes=acknowledged`}
        class="ml-1 font-mono font-semibold underline underline-offset-2"
      >
        Acknowledged
      </a>.
    </AlertBanner>
  {/if}

  <section aria-labelledby="fuzz-targets-heading" class="space-y-3">
    <div class="flex flex-wrap items-baseline justify-between gap-2">
      <h2 id="fuzz-targets-heading" class="text-lg font-semibold tracking-tight text-fg-primary">
        Fuzz targets
      </h2>
      <span class="font-mono text-xs text-fg-muted">
        {targets.length}
        {targets.length === 1 ? "target" : "targets"}
      </span>
    </div>

    {#if targets.length === 0}
      <p
        class="rounded-lg border border-zinc-800 bg-zinc-900/40 px-4 py-4 text-sm text-fg-secondary"
      >
        No fuzz targets are configured for <code class="font-mono text-zinc-200">{slug}</code> yet.
      </p>
    {:else}
      <DataTable caption={`Fuzz targets for ${slug}`} columns={targetColumns}>
        {#each targets as target (target.publicId)}
          {@const last = target.lastRun}
          {@const covDelta = last
            ? formatMetricDelta(
                last.metrics.coverageEdges,
                last.previous?.metrics.coverageEdges ?? null,
                "count",
              )
            : null}
          {@const corpusFilesDelta = last
            ? formatMetricDelta(
                last.metrics.corpusFiles,
                last.previous?.metrics.corpusFiles ?? null,
                "files",
              )
            : null}
          <tr class="hover:bg-zinc-900/60">
            <td class="px-4 py-3 align-top">
              <div class="flex flex-wrap items-center gap-2">
                <span class="font-mono text-sm font-semibold text-zinc-100">{target.name}</span>
                {#if !target.enabled}
                  <span
                    class="rounded border border-zinc-700 bg-zinc-900 px-1.5 py-0.5 font-mono
                           text-[11px] text-fg-muted"
                  >
                    disabled
                  </span>
                {/if}
              </div>
              <p class="mt-0.5 font-mono text-[11px] text-fg-muted">
                {target.cpuMillicores}m CPU · {target.memoryMib} MiB ·
                {target.defaultDurationSeconds}s
              </p>
            </td>

            <td class="px-4 py-3 align-top">
              {#if last}
                <div class="flex flex-wrap items-center gap-2">
                  <StatusBadge
                    tone={stateTone(last.state)}
                    label={last.state}
                    size="sm"
                    live={false}
                  />
                  <a
                    href={`/runs/${last.runId}#job-${last.jobId}`}
                    class="font-mono text-xs font-medium text-amber-300 hover:text-amber-200
                           hover:underline"
                  >
                    Run #{last.runId}
                  </a>
                </div>
                <p class="mt-1 font-mono text-[11px] text-fg-muted">
                  <a
                    href={`https://github.com/${data.project.repository}/commit/${last.headSha}`}
                    rel="noreferrer"
                    target="_blank"
                    class="hover:text-fg-secondary hover:underline"
                  >
                    {shortCommit(last.headSha)}
                  </a>
                </p>
              {:else}
                <span class="font-mono text-xs text-fg-muted">No runs yet</span>
              {/if}
            </td>

            <td class="px-4 py-3 text-right align-top font-mono text-xs">
              {#if last}
                <span
                  class={last.metrics.crashesFound > 0
                    ? "font-semibold text-rose-300"
                    : "text-emerald-300"}
                >
                  {formatCount(last.metrics.crashesFound)}
                </span>
              {:else}
                <span class="text-fg-muted">—</span>
              {/if}
            </td>

            <td class="px-4 py-3 text-right align-top font-mono text-xs text-zinc-200">
              {#if last}
                <div>{formatCompactCount(last.metrics.executions)}</div>
                {#if last.metrics.execsPerSec !== null}
                  <div class="text-[11px] text-fg-muted">
                    {formatCompactCount(last.metrics.execsPerSec)}/s
                  </div>
                {/if}
              {:else}
                <span class="text-fg-muted">—</span>
              {/if}
            </td>

            <td class="px-4 py-3 text-right align-top font-mono text-xs text-zinc-200">
              {#if last}
                <div>
                  {formatCount(last.metrics.coverageEdges)}
                  {#if last.metrics.coverageEdges !== null}
                    <span class="text-fg-muted">edges</span>
                  {/if}
                </div>
                {#if covDelta}
                  <div class={`text-[11px] ${deltaToneClass(covDelta.tone)}`}>{covDelta.text}</div>
                {/if}
              {:else}
                <span class="text-fg-muted">—</span>
              {/if}
            </td>

            <td class="px-4 py-3 text-right align-top font-mono text-xs text-zinc-200">
              {#if last}
                <div>
                  {formatCorpusSummary(last.metrics.corpusFiles, last.metrics.corpusTotalBytes)}
                </div>
                {#if corpusFilesDelta}
                  <div class={`text-[11px] ${deltaToneClass(corpusFilesDelta.tone)}`}>
                    {corpusFilesDelta.text}
                  </div>
                {/if}
              {:else}
                <span class="text-fg-muted">—</span>
              {/if}
            </td>

            <td class="px-4 py-3 text-right align-top font-mono text-xs text-fg-muted">
              {#if last}
                {formatTime(last.finishedAt ?? last.startedAt ?? last.createdAt)}
              {:else}
                —
              {/if}
            </td>
          </tr>
        {/each}
      </DataTable>
    {/if}
  </section>

  <section aria-labelledby="crashes-heading" class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h2 id="crashes-heading" class="text-lg font-semibold tracking-tight text-fg-primary">
          Crashes
        </h2>
        <p class="mt-0.5 text-xs text-fg-secondary">
          Grouped by signature so recurring crashes across nights appear once.
        </p>
      </div>

      <nav
        aria-label="Crash acknowledgement filter"
        class="inline-flex rounded-control border border-zinc-800 bg-zinc-900/70 p-0.5 text-xs"
      >
        <a
          href={`/projects/${slug}/fuzzing?crashes=unacknowledged`}
          aria-current={!showingAcked ? "page" : undefined}
          class="inline-flex min-h-8 items-center gap-1.5 rounded px-3 font-medium
                 text-fg-secondary transition-colors hover:text-fg-primary
                 aria-[current=page]:bg-zinc-800 aria-[current=page]:text-fg-primary"
        >
          <span>Unacknowledged</span>
          <span
            class={`rounded-full px-1.5 py-px font-mono text-[11px] ${
              unacked.length > 0 ? "bg-rose-500/20 text-rose-200" : "bg-zinc-800 text-fg-muted"
            }`}
          >
            {unacked.length}
          </span>
        </a>
        <a
          href={`/projects/${slug}/fuzzing?crashes=acknowledged`}
          aria-current={showingAcked ? "page" : undefined}
          class="inline-flex min-h-8 items-center gap-1.5 rounded px-3 font-medium
                 text-fg-secondary transition-colors hover:text-fg-primary
                 aria-[current=page]:bg-zinc-800 aria-[current=page]:text-fg-primary"
        >
          <span>Acknowledged</span>
          <span class="rounded-full bg-zinc-800 px-1.5 py-px font-mono text-[11px] text-fg-muted">
            {acked.length}
          </span>
        </a>
      </nav>
    </div>

    {#if visibleCrashes.length === 0}
      <div
        class="rounded-lg border border-zinc-800 bg-zinc-900/40 px-5 py-6 text-sm text-fg-secondary"
      >
        {#if showingAcked}
          No acknowledged crashes yet.
        {:else}
          No unacknowledged crashes for <code class="font-mono text-zinc-200">{slug}</code>.
          {#if acked.length > 0}
            <a
              href={`/projects/${slug}/fuzzing?crashes=acknowledged`}
              class="ml-1 font-mono text-amber-300 underline underline-offset-2
                     hover:text-amber-200"
            >
              View {acked.length} acknowledged
            </a>
          {/if}
        {/if}
      </div>
    {:else}
      <ul class="divide-y divide-zinc-800 rounded-lg border border-zinc-800 bg-zinc-900/40">
        {#each visibleCrashes as crash (crash.signature)}
          <li class="flex flex-wrap items-start justify-between gap-4 px-5 py-4">
            <div class="min-w-0 flex-1 space-y-1.5">
              <div class="flex flex-wrap items-center gap-2">
                <span
                  class={[
                    "rounded border px-2 py-0.5 font-mono text-xs",
                    crashKindTone(crash.kind),
                  ]}
                >
                  {crash.kind}
                </span>
                <a
                  href={`/projects/${slug}/crashes/${crash.latestArtifactPublicId}`}
                  class="font-mono text-sm font-semibold text-zinc-100 underline-offset-2
                         hover:text-amber-300 hover:underline"
                >
                  {crash.targetName}
                </a>
                <span class="font-mono text-xs text-fg-muted">
                  {shortSignature(crash.signature)}
                </span>
                {#if crash.occurrenceCount > 1}
                  <span
                    class="rounded border border-amber-500/40 bg-amber-500/10 px-2 py-0.5 font-mono
                           text-[11px] text-amber-200"
                  >
                    Seen {crash.occurrenceCount}×
                  </span>
                {/if}
              </div>

              {#if crash.errorSummary}
                <p class="font-mono text-xs text-zinc-200 break-words">{crash.errorSummary}</p>
              {/if}

              <div
                class="flex flex-wrap items-center gap-x-2 gap-y-1 font-mono text-xs text-fg-muted"
              >
                <span>
                  commit
                  <a
                    href={`https://github.com/${data.project.repository}` +
                      `/commit/${crash.latestCommitSha}`}
                    rel="noreferrer"
                    target="_blank"
                    class="text-fg-secondary hover:text-fg-primary hover:underline"
                  >
                    {shortCommit(crash.latestCommitSha)}
                  </a>
                </span>
                <span aria-hidden="true">·</span>
                <a
                  href={`/runs/${crash.latestRunId}#job-${crash.latestJobId}`}
                  class="text-fg-secondary hover:text-fg-primary hover:underline"
                >
                  Run #{crash.latestRunId}
                </a>
                <span aria-hidden="true">·</span>
                <span>{formatBytes(crash.sizeBytes)}</span>
                <span aria-hidden="true">·</span>
                <span>last seen {formatTime(crash.lastSeenAt)}</span>
                {#if crash.occurrenceCount > 1 && crash.firstSeenAt}
                  <span aria-hidden="true">·</span>
                  <span>first seen {formatTime(crash.firstSeenAt)}</span>
                {/if}
                {#if crash.acknowledgedAt}
                  <span aria-hidden="true">·</span>
                  <span class="text-emerald-300">
                    acknowledged {formatTime(crash.acknowledgedAt)}
                  </span>
                {/if}
              </div>
            </div>

            <div class="flex shrink-0 flex-wrap items-center gap-2">
              <a
                href={`/projects/${slug}/crashes/${crash.latestArtifactPublicId}`}
                class="inline-flex min-h-9 items-center rounded border border-amber-400/50
                       bg-amber-400/10 px-3 text-xs font-medium text-amber-200 transition-colors
                       hover:bg-amber-400/20"
              >
                Inspect &amp; reproduce
              </a>
              {#if !showingAcked}
                <form
                  method="POST"
                  action="?/acknowledge"
                  use:enhance={() => {
                    acknowledgingId = crash.latestArtifactPublicId;
                    return async ({ update }) => {
                      try {
                        await update();
                      } finally {
                        acknowledgingId = null;
                      }
                    };
                  }}
                >
                  <input
                    type="hidden"
                    name="artifactPublicId"
                    value={crash.latestArtifactPublicId}
                  />
                  <button
                    type="submit"
                    disabled={acknowledgingId !== null}
                    aria-label={`Acknowledge ${crash.targetName} ${crash.kind} crash`}
                    class="inline-flex min-h-9 items-center rounded border border-zinc-700
                           bg-zinc-900 px-3 text-xs font-medium text-zinc-200 transition-colors
                           hover:border-zinc-500 hover:bg-zinc-800 disabled:cursor-not-allowed
                           disabled:opacity-50"
                  >
                    {acknowledgingId === crash.latestArtifactPublicId
                      ? "Acknowledging…"
                      : "Acknowledge"}
                  </button>
                </form>
              {/if}
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
</div>
