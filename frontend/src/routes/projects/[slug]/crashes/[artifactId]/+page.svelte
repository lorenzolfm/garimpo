<script lang="ts">
  import MarkdownScrollRegion from "$lib/components/MarkdownScrollRegion.svelte";
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance } from "$app/forms";
  import { afterNavigate, refreshAll } from "$app/navigation";
  import { onDestroy, tick, untrack } from "svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import {
    acknowledgeConfirmPrompt,
    applyCrashAcknowledgement,
    crashKindStatusTone,
    formatBytes,
    formatCount,
    sanitizeDownloadFilename,
    shortCommit,
    shouldDismissAcknowledgeConfirmOnEscape,
    type AcknowledgeStateKind,
  } from "$lib/fuzz";
  import { hasExternalOpenDialog } from "$lib/keyboard-shortcuts";
  import { formatCrashShareSummary } from "$lib/share-summary";
  import type { ActionData, PageData } from "./$types";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let ackState = $state<AcknowledgeStateKind>("idle");
  let activeMutationToken = 0;

  const ackTriggerId = "acknowledge-crash";
  const ackConfirmId = "acknowledge-crash-confirm";
  const ackPromptId = "acknowledge-crash-prompt";
  const ackCancelId = "cancel-acknowledge-crash";
  const ackBannerLinkId = "crash-acknowledged-link";
  const backLinkId = "crash-back-to-fuzzing";

  const report = $derived(data.report);
  const artifactPublicId = $derived(report.artifactPublicId);
  const occurrenceCount = $derived(report.totalOccurrenceCount);
  const slug = $derived(data.project.slug);
  const stackText = $derived(report.stackLines.join("\n"));
  const downloadHref = $derived(`/projects/${slug}/crashes/${report.artifactPublicId}/download`);
  const downloadFilename = $derived(sanitizeDownloadFilename(report.filename));
  const groupAcknowledged = $derived(report.groupAcknowledgedAt !== null);
  const isAckOpen = $derived(!groupAcknowledged && ackState !== "idle");
  const hasPayload = $derived(report.payloadPreview !== null);
  const shareableSummary = $derived(
    formatCrashShareSummary({
      project: data.project,
      targetName: report.targetName,
      kind: report.kind,
      commitSha: report.commitSha,
    }),
  );

  const occurrenceColumns: DataTableColumns = [
    { label: "Run" },
    { label: "Commit" },
    { label: "Status" },
    { label: "Found", align: "right" },
  ];

  afterNavigate(() => {
    activeMutationToken += 1;
    ackState = "idle";
  });

  onDestroy(() => {
    activeMutationToken += 1;
  });

  $effect(() => {
    void artifactPublicId;
    void groupAcknowledged;
    if (untrack(() => ackState) === "confirming") {
      ackState = "idle";
    }
  });

  async function openConfirm() {
    if (ackState === "submitting") {
      return;
    }
    const token = activeMutationToken;
    const currentArtifactId = artifactPublicId;
    ackState = "confirming";
    await tick();
    if (
      typeof document === "undefined" ||
      token !== activeMutationToken ||
      artifactPublicId !== currentArtifactId ||
      ackState !== "confirming"
    ) {
      return;
    }
    document.getElementById(ackCancelId)?.focus();
  }

  async function cancelConfirm() {
    if (ackState !== "confirming") {
      return;
    }
    const token = activeMutationToken;
    const currentArtifactId = artifactPublicId;
    ackState = "idle";
    await tick();
    if (
      typeof document === "undefined" ||
      token !== activeMutationToken ||
      artifactPublicId !== currentArtifactId ||
      ackState !== "idle"
    ) {
      return;
    }
    document.getElementById(ackTriggerId)?.focus();
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (typeof document === "undefined") {
      return;
    }
    if (
      !shouldDismissAcknowledgeConfirmOnEscape({
        ackState,
        key: event.key,
        isComposing: event.isComposing,
        defaultPrevented: event.defaultPrevented,
        externalDialogOpen: hasExternalOpenDialog(document, null),
      })
    ) {
      return;
    }
    event.preventDefault();
    void cancelConfirm();
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="space-y-6">
  <div class="flex flex-wrap items-center justify-between gap-3">
    <a
      id={backLinkId}
      href={groupAcknowledged
        ? `/projects/${slug}/fuzzing?crashes=acknowledged`
        : `/projects/${slug}/fuzzing`}
      class="-ml-2 inline-flex min-h-11 items-center gap-1.5 rounded-control px-2 text-xs
             font-medium text-fg-secondary transition-colors hover:bg-surface-elevated
             hover:text-fg-primary sm:min-h-9"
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
        id={ackBannerLinkId}
        href={`/projects/${slug}/fuzzing?crashes=acknowledged`}
        class="ml-1 font-mono font-semibold underline underline-offset-2"
      >
        Acknowledged
      </a>.
    </AlertBanner>
  {/if}

  <SurfaceCard as="section" ariaLabelledby="crash-title" padding="none" class="wrap-anywhere">
    <div class="flex flex-wrap items-start justify-between gap-4 p-6 pb-4 sm:px-7 sm:pt-7 sm:pb-4">
      <div class="space-y-2">
        <div class="flex flex-wrap items-center gap-2.5">
          <StatusBadge
            tone={crashKindStatusTone(report.kind)}
            label={report.kind}
            size="sm"
            live={false}
          />
          <h2 id="crash-title" class="font-mono text-xl font-semibold text-fg-primary">
            {report.targetName}
          </h2>
          {#if groupAcknowledged}
            <StatusBadge tone="ok" size="sm" label="Acknowledged" live={false} />
          {:else}
            <StatusBadge tone="error" size="sm" label="Unacknowledged" live={false} />
          {/if}
        </div>
        {#if report.errorSummary}
          <p class="font-mono text-xs text-status-error-text">{report.errorSummary}</p>
        {/if}
      </div>

      <div class="flex max-w-full flex-wrap items-center gap-2">
        {#if shareableSummary}
          <CopyButton
            value={shareableSummary}
            label="Copy shareable summary"
            ariaLabels={{
              idle: `Copy shareable summary for ${report.targetName} crash`,
              copied: `Copied shareable summary for ${report.targetName} crash`,
              failed: `Copy failed for shareable summary for ${report.targetName} crash`,
            }}
            statusMessage="Copied shareable summary"
            variant="secondary"
            size="sm"
          />
        {/if}
        {#if hasPayload}
          <Button href={downloadHref} download={downloadFilename} variant="primary" size="sm">
            Download input ({formatBytes(report.sizeBytes)})
          </Button>
        {/if}

        {#if !groupAcknowledged}
          <Button
            id={ackTriggerId}
            type="button"
            variant="success"
            size="sm"
            aria-expanded={isAckOpen}
            aria-controls={isAckOpen ? ackConfirmId : undefined}
            disabled={isAckOpen}
            onclick={openConfirm}
          >
            Acknowledge
          </Button>
        {/if}
      </div>
    </div>

    {#if isAckOpen}
      <div
        id={ackConfirmId}
        role="group"
        aria-labelledby={ackPromptId}
        class="flex flex-wrap items-center justify-between gap-3 border-t border-border-subtle
               bg-surface-subtle px-6 py-3 sm:px-7"
      >
        <span id={ackPromptId} class="text-xs font-medium text-fg-primary">
          {acknowledgeConfirmPrompt(occurrenceCount)}
        </span>
        <div class="flex flex-wrap items-center gap-2">
          <form
            method="POST"
            action="?/acknowledge"
            use:enhance={({ cancel }) => {
              if (ackState === "submitting") {
                cancel();
                return;
              }
              const token = ++activeMutationToken;
              const submittedArtifactId = artifactPublicId;
              ackState = "submitting";
              const isCurrent = () =>
                token === activeMutationToken && artifactPublicId === submittedArtifactId;
              return async ({ result, update }) => {
                await applyCrashAcknowledgement({
                  result,
                  isCurrent,
                  refreshAll,
                  update,
                  finish: () => {
                    ackState = "idle";
                  },
                });
                if (result.type === "redirect" || !isCurrent()) {
                  return;
                }
                await tick();
                if (!isCurrent()) {
                  return;
                }
                if (result.type === "success") {
                  const ackLink = document.getElementById(ackBannerLinkId);
                  if (ackLink instanceof HTMLElement) {
                    ackLink.focus();
                    return;
                  }
                  const backLink = document.getElementById(backLinkId);
                  if (backLink instanceof HTMLElement) {
                    backLink.focus();
                  }
                  return;
                }
                const ackTrigger = document.getElementById(ackTriggerId);
                if (ackTrigger instanceof HTMLButtonElement && !ackTrigger.disabled) {
                  ackTrigger.focus();
                }
              };
            }}
          >
            <Button type="submit" variant="primary" size="sm" disabled={ackState === "submitting"}>
              {ackState === "submitting" ? "Acknowledging…" : "Confirm acknowledge"}
            </Button>
          </form>
          <Button
            id={ackCancelId}
            type="button"
            variant="secondary"
            size="sm"
            disabled={ackState === "submitting"}
            onclick={cancelConfirm}
          >
            Cancel
          </Button>
        </div>
      </div>
    {/if}

    <dl
      class="grid gap-3 border-t border-border-subtle p-6 pt-4 text-xs sm:grid-cols-2 sm:px-7
             sm:pb-7 lg:grid-cols-4"
    >
      <div>
        <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Target</dt>
        <dd class="mt-1 font-mono text-fg-primary">{report.targetName}</dd>
      </div>
      <div>
        <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Commit</dt>
        <dd class="mt-1 font-mono">
          <a
            href={report.commitUrl}
            rel="noreferrer"
            target="_blank"
            class="text-fg-primary underline underline-offset-2 hover:decoration-2"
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
            class="text-fg-primary underline underline-offset-2 hover:decoration-2"
          >
            Run #{report.runId} · Job #{report.jobId}
          </a>
        </dd>
      </div>
      <div>
        <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">Input size</dt>
        <dd class="mt-1 font-mono text-fg-primary">
          {formatBytes(report.sizeBytes)}
          {#if report.groupAcknowledgedAt}
            <span class="block text-[11px] text-status-ok-text">
              ack <Timestamp iso={report.groupAcknowledgedAt} />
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
            ariaLabels={{
              idle: "Copy crash SHA-256",
              copied: "Copied crash SHA-256",
              failed: "Copy failed for crash SHA-256",
            }}
            statusMessage="Copied crash SHA-256"
            variant="secondary"
            size="sm"
          />
        </dd>
      </div>
    </dl>
  </SurfaceCard>

  <SurfaceCard as="section" ariaLabelledby="reproduce-heading" class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-2 wrap-anywhere">
      <div>
        <SectionHeading id="reproduce-heading" title="Reproduce locally" />
        <p class="mt-1 text-xs text-fg-secondary">
          Download
          <code class="font-mono text-fg-primary">{report.filename}</code>
          and run the command below from the repository root.
        </p>
      </div>
      {#if hasPayload}
        <Button
          href={downloadHref}
          download={downloadFilename}
          variant="secondary"
          size="sm"
          class="font-mono"
        >
          Download {report.filename}
        </Button>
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
          variant="secondary"
          size="sm"
          class="font-mono"
        />
      </div>
      <MarkdownScrollRegion label="Reproducer command">
        <pre class="bg-canvas px-3.5 py-3 font-mono text-xs text-fg-primary"><code
            >{report.reproducerCommand}</code
          ></pre>
      </MarkdownScrollRegion>
    </div>

    {#if report.inlineReproducerScript}
      <div class="space-y-2">
        <div class="flex items-center justify-between gap-2">
          <span class="font-mono text-xs text-fg-secondary">Self-contained one-liner</span>
          <CopyButton
            value={report.inlineReproducerScript}
            label="Copy one-liner"
            statusMessage="Copied inline reproducer script"
            variant="secondary"
            size="sm"
            class="font-mono"
          />
        </div>
        <MarkdownScrollRegion label="Self-contained inline reproducer script">
          <pre
            class="bg-canvas px-3.5 py-3 font-mono text-xs text-fg-primary whitespace-pre-wrap
                   break-all"><code>{report.inlineReproducerScript}</code></pre>
        </MarkdownScrollRegion>
      </div>
    {/if}
  </SurfaceCard>

  <SurfaceCard as="section" ariaLabelledby="stack-heading" class="space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <SectionHeading id="stack-heading" title="Stack trace" />
      {#if stackText.length > 0}
        <CopyButton
          value={stackText}
          label="Copy stack"
          statusMessage="Copied crash stack trace"
          variant="secondary"
          size="sm"
          class="font-mono"
        />
      {/if}
    </div>
    {#if stackText.length > 0}
      <MarkdownScrollRegion label="Crash stack trace">
        <pre class="bg-canvas px-3.5 py-3 font-mono text-xs leading-relaxed text-fg-primary"><code
            >{stackText}</code
          ></pre>
      </MarkdownScrollRegion>
    {:else}
      <p class="text-xs text-fg-muted">
        No stack trace was captured for this crash. Check the
        <a
          href={`/runs/${report.runId}#job-${report.jobId}`}
          class="text-fg-primary underline underline-offset-2 hover:decoration-2"
        >
          full job log
        </a>.
      </p>
    {/if}
  </SurfaceCard>

  <SurfaceCard as="section" ariaLabelledby="regression-test-heading" class="space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <SectionHeading id="regression-test-heading" title="Rust regression test" />
        <p class="mt-0.5 text-xs text-fg-secondary">
          Ready-to-paste Rust regression test reproducing this crash input.
        </p>
      </div>
      <CopyButton
        value={report.regressionTest}
        label="Copy Rust test"
        statusMessage="Copied Rust regression test"
        variant="secondary"
        size="sm"
        class="font-mono"
      />
    </div>
    <MarkdownScrollRegion label="Rust regression test">
      <pre class="bg-canvas px-3.5 py-3 font-mono text-xs leading-relaxed text-fg-primary"><code
          >{report.regressionTest}</code
        ></pre>
    </MarkdownScrollRegion>
  </SurfaceCard>

  {#if report.payloadPreview && report.payloadPreview.hexDump}
    <details class="group rounded-card border border-border-subtle bg-surface">
      <summary
        class="flex min-h-11 cursor-pointer list-none items-center justify-between gap-3
               rounded-card px-5 py-2 font-mono text-xs font-semibold text-fg-primary
               transition-colors select-none hover:bg-surface-subtle group-open:rounded-b-none
               sm:min-h-9 [&::-webkit-details-marker]:hidden"
      >
        <span class="flex items-center gap-1.5">
          <svg
            aria-hidden="true"
            viewBox="0 0 16 16"
            fill="none"
            stroke="currentColor"
            stroke-width="1.75"
            class="h-3.5 w-3.5 shrink-0 text-fg-muted transition-transform group-open:rotate-90"
          >
            <path d="M6 3.5L10.5 8L6 12.5" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
          <span class="tabular-nums">
            Payload preview ({report.payloadPreview.shownBytes} of {report.sizeBytes} bytes)
          </span>
        </span>
      </summary>
      <div class="space-y-3 border-t border-border-subtle px-5 py-4">
        <MarkdownScrollRegion label="Crash payload hex dump">
          <pre class="bg-canvas px-3.5 py-3 font-mono text-xs text-fg-primary"><code
              >{report.payloadPreview.hexDump}</code
            ></pre>
        </MarkdownScrollRegion>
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
                variant="secondary"
                size="sm"
                class="font-mono"
              />
            </div>
            <MarkdownScrollRegion label="Crash payload base64">
              <pre
                class="bg-canvas px-3.5 py-2.5 font-mono text-xs text-fg-secondary break-all"><code
                  >{report.payloadPreview.base64}</code
                ></pre>
            </MarkdownScrollRegion>
          </div>
        {/if}
      </div>
    </details>
  {/if}

  <section aria-labelledby="occurrences-heading" class="space-y-3">
    <div class="flex flex-wrap items-baseline justify-between gap-2">
      <SectionHeading id="occurrences-heading" title="Occurrences" />
      <span class="font-mono text-xs tabular-nums text-fg-muted">
        {#if report.occurrences.length < occurrenceCount}
          Showing {formatCount(report.occurrences.length)} of {formatCount(occurrenceCount)}
          occurrences with this signature
        {:else}
          {formatCount(occurrenceCount)}
          {occurrenceCount === 1 ? "occurrence" : "occurrences"} with this signature
        {/if}
      </span>
    </div>
    <DataTable
      caption={`Occurrences of ${report.signature}`}
      columns={occurrenceColumns}
      density="compact"
    >
      {#each report.occurrences as occurrence (occurrence.artifactPublicId)}
        <tr class="hover:bg-surface-elevated/60">
          <td class="px-4 py-2.5 font-mono text-xs">
            <a
              href={`/runs/${occurrence.runId}#job-${occurrence.jobId}`}
              class="font-medium text-fg-primary underline underline-offset-2 hover:decoration-2"
            >
              Run #{occurrence.runId}
            </a>
            {#if occurrence.artifactPublicId === report.artifactPublicId}
              <span class="ml-1.5 text-[11px] text-fg-muted">(viewing)</span>
            {:else}
              <a
                href={`/projects/${slug}/crashes/${occurrence.artifactPublicId}`}
                aria-label={`Inspect crash occurrence from run #${occurrence.runId}`}
                class="ml-1 inline-flex min-h-11 items-center rounded-control px-2 text-xs
                       text-fg-secondary underline underline-offset-2 hover:text-fg-primary
                       sm:min-h-7"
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
              <StatusBadge tone="ok" label="acknowledged" size="sm" live={false} />
            {:else}
              <StatusBadge tone="error" label="unacknowledged" size="sm" live={false} />
            {/if}
          </td>
          <td class="px-4 py-2.5 text-right font-mono text-xs text-fg-muted">
            <Timestamp iso={occurrence.createdAt} />
          </td>
        </tr>
      {/each}
    </DataTable>
  </section>
</div>
