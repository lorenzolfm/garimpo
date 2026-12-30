<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance } from "$app/forms";
  import { afterNavigate } from "$app/navigation";
  import { tick } from "svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import {
    acknowledgeConfirmPrompt,
    crashKindTone,
    formatBytes,
    formatCount,
    sanitizeDownloadFilename,
    shortCommit,
    shouldDismissAcknowledgeConfirmOnEscape,
    type AcknowledgeStateKind,
  } from "$lib/fuzz";
  import { hasExternalOpenDialog } from "$lib/keyboard-shortcuts";
  import { formatCrashShareSummary } from "$lib/shareSummary";
  import type { ActionData, PageData } from "./$types";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let ackState = $state<AcknowledgeStateKind>("idle");
  let activeMutationToken = 0;

  const ackTriggerId = "acknowledge-crash";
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
  const hasPayload = $derived(report.payloadPreview !== null);
  const shareableSummary = $derived(
    data.project.visibility === "public"
      ? formatCrashShareSummary({
          visibility: data.project.visibility,
          repository: data.project.repository,
          targetName: report.targetName,
          kind: report.kind,
          commitSha: shortCommit(report.commitSha),
        })
      : null,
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

  $effect(() => {
    void artifactPublicId;
    void groupAcknowledged;
    if (ackState === "confirming") {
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
      class="-ml-2 inline-flex min-h-9 items-center gap-1.5 rounded-control px-2 text-xs
             font-medium text-fg-secondary transition-colors hover:bg-surface-elevated
             hover:text-fg-primary"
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

  <SurfaceCard as="section" ariaLabelledby="crash-title" class="space-y-4">
    <div class="flex flex-wrap items-start justify-between gap-4">
      <div class="space-y-2">
        <div class="flex flex-wrap items-center gap-2.5">
          <span
            class={[
              "rounded-control border px-2 py-0.5 font-mono text-xs uppercase",
              crashKindTone(report.kind),
            ]}
          >
            {report.kind}
          </span>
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
          <p class="font-mono text-xs text-status-error-text break-words">{report.errorSummary}</p>
        {/if}
      </div>

      <div class="flex flex-wrap items-center gap-2">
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
          <Button
            href={downloadHref}
            download={downloadFilename}
            variant="primary"
            size="sm"
            class="min-h-9"
          >
            Download input ({formatBytes(report.sizeBytes)})
          </Button>
        {/if}

        {#if !groupAcknowledged}
          {#if ackState !== "idle"}
            <span class="text-xs text-fg-secondary">
              {acknowledgeConfirmPrompt(occurrenceCount)}
            </span>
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
                return async ({ result, update }) => {
                  try {
                    if (token !== activeMutationToken || artifactPublicId !== submittedArtifactId) {
                      return;
                    }
                    await update();
                  } finally {
                    if (token === activeMutationToken && artifactPublicId === submittedArtifactId) {
                      ackState = "idle";
                    }
                  }
                  if (
                    result.type === "redirect" ||
                    token !== activeMutationToken ||
                    artifactPublicId !== submittedArtifactId
                  ) {
                    return;
                  }
                  await tick();
                  if (
                    typeof document === "undefined" ||
                    token !== activeMutationToken ||
                    artifactPublicId !== submittedArtifactId
                  ) {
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
              <Button
                type="submit"
                variant="primary"
                size="sm"
                class="min-h-9"
                disabled={ackState === "submitting"}
              >
                {ackState === "submitting" ? "Acknowledging…" : "Confirm acknowledge"}
              </Button>
            </form>
            <Button
              id={ackCancelId}
              type="button"
              variant="secondary"
              size="sm"
              class="min-h-9"
              disabled={ackState === "submitting"}
              onclick={cancelConfirm}
            >
              Cancel
            </Button>
          {:else}
            <Button
              id={ackTriggerId}
              type="button"
              variant="success"
              size="sm"
              class="min-h-9"
              onclick={openConfirm}
            >
              Acknowledge
            </Button>
          {/if}
        {/if}
      </div>
    </div>

    <dl class="grid gap-3 border-t border-border-subtle pt-4 text-xs sm:grid-cols-2 lg:grid-cols-4">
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
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <h2 id="reproduce-heading" class="text-lg font-semibold tracking-tight text-fg-primary">
          Reproduce locally
        </h2>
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
          class="min-h-8 font-mono"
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
      <pre
        class="overflow-x-auto rounded-control border border-border-subtle bg-canvas px-3.5 py-3
               font-mono text-xs text-fg-primary"><code>{report.reproducerCommand}</code></pre>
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
        <pre
          class="overflow-x-auto rounded-control border border-border-subtle bg-canvas px-3.5 py-3
                 font-mono text-xs text-fg-primary whitespace-pre-wrap break-all"><code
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
          variant="secondary"
          size="sm"
          class="font-mono"
        />
      {/if}
    </div>
    {#if stackText.length > 0}
      <pre
        class="overflow-x-auto rounded-control border border-border-subtle bg-canvas px-3.5 py-3
               font-mono text-xs leading-relaxed text-fg-primary"><code>{stackText}</code></pre>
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
        <h2
          id="regression-test-heading"
          class="text-lg font-semibold tracking-tight text-fg-primary"
        >
          Rust regression test
        </h2>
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
    <pre
      class="overflow-x-auto rounded-control border border-border-subtle bg-canvas px-3.5 py-3
             font-mono text-xs leading-relaxed text-fg-primary"><code>{report.regressionTest}</code
      ></pre>
  </SurfaceCard>

  {#if report.payloadPreview && report.payloadPreview.hexDump}
    <details class="rounded-card border border-border-subtle bg-surface px-5 py-4">
      <summary class="cursor-pointer font-mono text-xs font-semibold text-fg-primary">
        Payload preview ({report.payloadPreview.shownBytes} of {report.sizeBytes} bytes)
      </summary>
      <div class="mt-3 space-y-3">
        <pre
          class="overflow-x-auto rounded-control border border-border-subtle bg-canvas px-3.5 py-3
                 font-mono text-xs text-fg-primary"><code>{report.payloadPreview.hexDump}</code
          ></pre>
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
            <pre
              class="overflow-x-auto rounded-control border border-border-subtle bg-canvas px-3.5
                     py-2.5 font-mono text-xs text-fg-secondary break-all"><code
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
              <span class="text-status-ok-text">acknowledged</span>
            {:else}
              <span class="text-status-error-text">unacknowledged</span>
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
