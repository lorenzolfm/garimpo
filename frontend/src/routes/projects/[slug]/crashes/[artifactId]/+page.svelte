<script lang="ts">
  import { enhance } from "$app/forms";
  import { AlertBanner, CopyButton, DataTable, StatusBadge, SurfaceCard } from "$lib/components/ui";
  import type { DataTableColumns } from "$lib/components/ui";
  import { crashKindTone, formatBytes, sanitizeDownloadFilename, shortCommit } from "$lib/fuzz";
  import { formatTime } from "$lib/runs";
  import type { ActionData, PageData } from "./$types";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let acknowledging = $state(false);

  const report = $derived(data.report);
  const slug = $derived(data.project.slug);
  const stackText = $derived(report.stackLines.join("\n"));
  const downloadHref = $derived(`/projects/${slug}/crashes/${report.artifactPublicId}/download`);
  const downloadFilename = $derived(sanitizeDownloadFilename(report.filename));
  const groupAcknowledged = $derived(report.groupAcknowledgedAt !== null);
  const hasPayload = $derived(report.payloadPreview !== null);

  const copyBtnClass =
    "inline-flex min-h-8 items-center rounded border border-zinc-700 bg-zinc-900 px-3 " +
    "font-mono text-xs font-medium text-zinc-200 transition-colors hover:border-zinc-500 " +
    "hover:bg-zinc-800";

  const occurrenceColumns: DataTableColumns = [
    { label: "Run" },
    { label: "Commit" },
    { label: "Status" },
    { label: "Found", align: "right" },
  ];
</script>

<div class="space-y-6">
  <div class="flex flex-wrap items-center justify-between gap-3">
    <a
      href={groupAcknowledged
        ? `/projects/${slug}/fuzzing?crashes=acknowledged`
        : `/projects/${slug}/fuzzing`}
      class="-ml-2 inline-flex min-h-9 items-center gap-1.5 rounded px-2 text-xs font-medium
             text-fg-secondary transition-colors hover:bg-zinc-900 hover:text-fg-primary"
    >
      ← Back to {slug} fuzzing
    </a>
  </div>

  {#if form?.problem}
    <AlertBanner tone="error">{form.problem}</AlertBanner>
  {:else if form?.acknowledged}
    <AlertBanner tone="ok">
      Crash acknowledged. It is now listed under
      <a
        href={`/projects/${slug}/fuzzing?crashes=acknowledged`}
        class="ml-1 font-mono font-semibold underline underline-offset-2"
      >
        Acknowledged
      </a>.
    </AlertBanner>
  {/if}

  <SurfaceCard as="section" ariaLabelledby="crash-title" class="space-y-4">
    <div class="flex flex-wrap items-start justify-between gap-4">
      <div class="space-y-2">
        <div class="flex flex-wrap items-center gap-2.5">
          <span
            class={[
              "rounded border px-2 py-0.5 font-mono text-xs uppercase",
              crashKindTone(report.kind),
            ]}
          >
            {report.kind}
          </span>
          <h2 id="crash-title" class="font-mono text-xl font-semibold text-zinc-100">
            {report.targetName}
          </h2>
          {#if groupAcknowledged}
            <StatusBadge tone="ok" size="sm" label="Acknowledged" live={false} />
          {:else}
            <StatusBadge tone="error" size="sm" label="Unacknowledged" live={false} />
          {/if}
        </div>
        {#if report.errorSummary}
          <p class="font-mono text-xs text-rose-200 break-words">{report.errorSummary}</p>
        {/if}
      </div>

      <div class="flex flex-wrap items-center gap-2">
        {#if hasPayload}
          <a
            href={downloadHref}
            download={downloadFilename}
            class="inline-flex min-h-9 items-center rounded border border-amber-400/60
                   bg-amber-400 px-3.5 text-xs font-semibold text-zinc-950 transition-colors
                   hover:bg-amber-300"
          >
            Download input ({formatBytes(report.sizeBytes)})
          </a>
        {/if}

        {#if !groupAcknowledged}
          <form
            method="POST"
            action="?/acknowledge"
            use:enhance={() => {
              acknowledging = true;
              return async ({ update }) => {
                try {
                  await update();
                } finally {
                  acknowledging = false;
                }
              };
            }}
          >
            <button
              type="submit"
              disabled={acknowledging}
              class="inline-flex min-h-9 items-center rounded border border-emerald-500/50
                     bg-emerald-500/15 px-3.5 text-xs font-semibold text-emerald-200
                     transition-colors hover:bg-emerald-500/25 disabled:cursor-not-allowed
                     disabled:opacity-50"
            >
              {acknowledging ? "Acknowledging…" : "Acknowledge"}
            </button>
          </form>
        {/if}
      </div>
    </div>

    <dl class="grid gap-3 border-t border-zinc-800 pt-4 text-xs sm:grid-cols-2 lg:grid-cols-4">
      <div>
        <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Target</dt>
        <dd class="mt-1 font-mono text-zinc-100">{report.targetName}</dd>
      </div>
      <div>
        <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Commit</dt>
        <dd class="mt-1 font-mono">
          <a
            href={report.commitUrl}
            rel="noreferrer"
            target="_blank"
            class="text-amber-300 hover:text-amber-200 hover:underline"
          >
            {shortCommit(report.commitSha)}
          </a>
        </dd>
      </div>
      <div>
        <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Run</dt>
        <dd class="mt-1 font-mono">
          <a
            href={`/runs/${report.runId}#job-${report.jobId}`}
            class="text-amber-300 hover:text-amber-200 hover:underline"
          >
            Run #{report.runId} · Job #{report.jobId}
          </a>
        </dd>
      </div>
      <div>
        <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Input size</dt>
        <dd class="mt-1 font-mono text-zinc-100">
          {formatBytes(report.sizeBytes)}
          {#if report.groupAcknowledgedAt}
            <span class="block text-[11px] text-emerald-300">
              ack {formatTime(report.groupAcknowledgedAt)}
            </span>
          {/if}
        </dd>
      </div>
      <div class="sm:col-span-2">
        <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Signature</dt>
        <dd class="mt-1 font-mono text-fg-secondary break-all">{report.signature}</dd>
      </div>
      <div class="sm:col-span-2">
        <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">SHA-256</dt>
        <dd class="mt-1 flex flex-wrap items-center gap-2 font-mono text-fg-secondary break-all">
          <span>{report.sha256Hex}</span>
          <CopyButton
            value={report.sha256Hex}
            label="Copy"
            statusMessage="Copied crash SHA-256"
            class="rounded border border-zinc-700 bg-zinc-900 px-2 py-0.5 text-[11px]
                   text-zinc-200 hover:border-zinc-500"
          />
        </dd>
      </div>
    </dl>
  </SurfaceCard>

  <SurfaceCard as="section" ariaLabelledby="reproduce-heading" class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <h2 id="reproduce-heading" class="text-lg font-semibold tracking-tight text-fg-primary">
          Reproduce locally
        </h2>
        <p class="mt-1 text-xs text-fg-secondary">
          Download
          <code class="font-mono text-zinc-200">{report.filename}</code>
          and run the command below from the repository root.
        </p>
      </div>
      {#if hasPayload}
        <a
          href={downloadHref}
          download={downloadFilename}
          class="inline-flex min-h-8 items-center rounded border border-amber-400/50
                 bg-amber-400/10 px-3 font-mono text-xs font-medium text-amber-200
                 transition-colors hover:bg-amber-400/20"
        >
          Download {report.filename}
        </a>
      {:else}
        <span class="font-mono text-xs text-fg-muted">Payload bytes not stored</span>
      {/if}
    </div>

    <div class="space-y-2">
      <div class="flex items-center justify-between gap-2">
        <span class="font-mono text-xs text-fg-secondary">Command (with downloaded input)</span>
        <CopyButton
          value={report.reproducerCommand}
          label="Copy command"
          statusMessage="Copied reproducer command"
          class={copyBtnClass}
        />
      </div>
      <pre
        class="overflow-x-auto rounded border border-zinc-800 bg-zinc-950 px-3.5 py-3 font-mono
               text-xs text-zinc-100"><code>{report.reproducerCommand}</code></pre>
    </div>

    {#if report.inlineReproducerScript}
      <div class="space-y-2">
        <div class="flex items-center justify-between gap-2">
          <span class="font-mono text-xs text-fg-secondary">Self-contained one-liner</span>
          <CopyButton
            value={report.inlineReproducerScript}
            label="Copy one-liner"
            statusMessage="Copied inline reproducer script"
            class={copyBtnClass}
          />
        </div>
        <pre
          class="overflow-x-auto rounded border border-zinc-800 bg-zinc-950 px-3.5 py-3 font-mono
                 text-xs text-zinc-200 whitespace-pre-wrap break-all"><code
            >{report.inlineReproducerScript}</code
          ></pre>
      </div>
    {/if}
  </SurfaceCard>

  <SurfaceCard as="section" ariaLabelledby="stack-heading" class="space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 id="stack-heading" class="text-lg font-semibold tracking-tight text-fg-primary">
        Stack trace
      </h2>
      {#if stackText.length > 0}
        <CopyButton
          value={stackText}
          label="Copy stack"
          statusMessage="Copied crash stack trace"
          class={copyBtnClass}
        />
      {/if}
    </div>
    {#if stackText.length > 0}
      <pre
        class="overflow-x-auto rounded border border-zinc-800 bg-zinc-950 px-3.5 py-3 font-mono
               text-xs leading-relaxed text-zinc-200"><code>{stackText}</code></pre>
    {:else}
      <p class="text-xs text-fg-muted">
        No stack trace was captured for this crash. Check the
        <a
          href={`/runs/${report.runId}#job-${report.jobId}`}
          class="text-amber-300 underline underline-offset-2 hover:text-amber-200"
        >
          full job log
        </a>.
      </p>
    {/if}
  </SurfaceCard>

  <SurfaceCard as="section" ariaLabelledby="regression-test-heading" class="space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <h2
          id="regression-test-heading"
          class="text-lg font-semibold tracking-tight text-fg-primary"
        >
          Rust regression test
        </h2>
        <p class="mt-0.5 text-xs text-fg-secondary">
          Generated by <code class="font-mono text-zinc-200">artifacts::report</code>.
        </p>
      </div>
      <CopyButton
        value={report.regressionTest}
        label="Copy Rust test"
        statusMessage="Copied Rust regression test"
        class={copyBtnClass}
      />
    </div>
    <pre
      class="overflow-x-auto rounded border border-zinc-800 bg-zinc-950 px-3.5 py-3 font-mono
             text-xs leading-relaxed text-zinc-100"><code>{report.regressionTest}</code></pre>
  </SurfaceCard>

  {#if report.payloadPreview && report.payloadPreview.hexDump}
    <details class="rounded-lg border border-zinc-800 bg-zinc-900/40 px-5 py-4">
      <summary class="cursor-pointer font-mono text-xs font-semibold text-zinc-200">
        Payload preview ({report.payloadPreview.shownBytes} of {report.sizeBytes} bytes)
      </summary>
      <div class="mt-3 space-y-3">
        <pre
          class="overflow-x-auto rounded border border-zinc-800 bg-zinc-950 px-3.5 py-3 font-mono
                 text-xs text-zinc-200"><code>{report.payloadPreview.hexDump}</code></pre>
        {#if report.payloadPreview.base64}
          <div class="space-y-1.5">
            <div class="flex items-center justify-between gap-2">
              <span class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">
                Base64
              </span>
              <CopyButton
                value={report.payloadPreview.base64}
                label="Copy base64"
                statusMessage="Copied base64 payload"
                class={copyBtnClass}
              />
            </div>
            <pre
              class="overflow-x-auto rounded border border-zinc-800 bg-zinc-950 px-3.5 py-2.5
                     font-mono text-xs text-fg-secondary break-all"><code
                >{report.payloadPreview.base64}</code
              ></pre>
          </div>
        {/if}
      </div>
    </details>
  {/if}

  <section aria-labelledby="occurrences-heading" class="space-y-3">
    <div class="flex flex-wrap items-baseline justify-between gap-2">
      <h2 id="occurrences-heading" class="text-lg font-semibold tracking-tight text-fg-primary">
        Occurrences
      </h2>
      <span class="font-mono text-xs text-fg-muted">
        {report.occurrences.length}
        {report.occurrences.length === 1 ? "occurrence" : "occurrences"} with this signature
      </span>
    </div>
    <DataTable
      caption={`Occurrences of ${report.signature}`}
      columns={occurrenceColumns}
      density="compact"
    >
      {#each report.occurrences as occurrence (occurrence.artifactPublicId)}
        <tr class="hover:bg-zinc-900/60">
          <td class="px-4 py-2.5 font-mono text-xs">
            <a
              href={`/runs/${occurrence.runId}#job-${occurrence.jobId}`}
              class="font-medium text-amber-300 hover:text-amber-200 hover:underline"
            >
              Run #{occurrence.runId}
            </a>
            {#if occurrence.artifactPublicId === report.artifactPublicId}
              <span class="ml-1.5 text-[11px] text-fg-muted">(viewing)</span>
            {:else}
              <a
                href={`/projects/${slug}/crashes/${occurrence.artifactPublicId}`}
                class="ml-2 text-[11px] text-fg-secondary underline underline-offset-2
                       hover:text-fg-primary"
              >
                inspect
              </a>
            {/if}
          </td>
          <td class="px-4 py-2.5 font-mono text-xs text-fg-secondary">
            {shortCommit(occurrence.commitSha)}
          </td>
          <td class="px-4 py-2.5 font-mono text-xs">
            {#if occurrence.acknowledgedAt}
              <span class="text-emerald-300">acknowledged</span>
            {:else}
              <span class="text-rose-300">unacknowledged</span>
            {/if}
          </td>
          <td class="px-4 py-2.5 text-right font-mono text-xs text-fg-muted">
            {formatTime(occurrence.createdAt)}
          </td>
        </tr>
      {/each}
    </DataTable>
  </section>
</div>
