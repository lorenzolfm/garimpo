<script lang="ts">
  import { deserialize } from "$app/forms";
  import { goto, invalidate } from "$app/navigation";
  import StepUpModal, {
    StepUpActionError,
    type StepUpPayload,
  } from "$lib/components/StepUpModal.svelte";
  import {
    AlertBanner,
    Button,
    CopyButton,
    PageHeader,
    StatusBadge,
    SurfaceCard,
  } from "$lib/components/ui";
  import { formatTimestamp } from "$lib/format";
  import { severityBadge, stateBadge } from "$lib/sentinel";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();
  const finding = $derived(data.finding);
  const severityChip = $derived(severityBadge(finding.severity));
  const stateChip = $derived(stateBadge(finding.state));
  const pendingId = $derived(data.filing?.status === "enqueued" ? data.filing.id : null);
  const POLL_INTERVAL_MS = 3000;
  const POLL_ATTEMPTS_MAX = 40;
  const issue = $derived(
    (data.filing?.status === "succeeded" && data.filing.issue) || finding.issue,
  );
  let pollingPaused = $state(false);
  let fileIssueOpen = $state(false);
  const link = "text-accent underline underline-offset-2 hover:text-accent-hover";

  async function handleConfirmStepUp(stepUp: StepUpPayload) {
    const body = new FormData();
    if (stepUp.kind === "passkey") {
      body.set("assertion", JSON.stringify(stepUp.assertion));
    } else {
      body.set("password", stepUp.password);
      body.set("secondFactorKind", stepUp.secondFactorKind);
      if (stepUp.secondFactorKind !== "none") {
        body.set("secondFactorCode", stepUp.secondFactorCode);
      }
    }

    let response: Response;
    try {
      response = await fetch(`/sentinel/${finding.fingerprint}`, {
        method: "POST",
        headers: {
          accept: "application/json",
          "x-sveltekit-action": "true",
        },
        body,
      });
    } catch {
      throw new StepUpActionError("Could not reach the server. Please try again.");
    }

    let result: ReturnType<typeof deserialize>;
    try {
      result = deserialize(await response.text());
    } catch {
      throw new StepUpActionError("Unexpected server response. Please try again.");
    }

    if (result.type === "redirect") {
      fileIssueOpen = false;
      await goto(result.location);
      return;
    }
    if (result.type === "failure") {
      const problem =
        typeof result.data?.problem === "string"
          ? result.data.problem
          : "Could not file GitHub issue.";
      throw new StepUpActionError(problem);
    }
    if (result.type === "error") {
      throw new StepUpActionError(result.error?.message || "Could not file GitHub issue.");
    }

    await invalidate("garimpo:sentinel-finding");
  }

  $effect(() => {
    pollingPaused = false;
    if (pendingId === null) return;
    let remaining = POLL_ATTEMPTS_MAX;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    async function refresh() {
      remaining--;
      try {
        await invalidate("garimpo:sentinel-finding");
      } catch {
        if (active) pollingPaused = true;
        return;
      }
      if (!active) return;
      if (remaining > 0) timer = setTimeout(refresh, POLL_INTERVAL_MS);
      else pollingPaused = true;
    }
    timer = setTimeout(refresh, POLL_INTERVAL_MS);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  });
</script>

<div class="space-y-6">
  <a href="/sentinel" class={link}>← Sentinel inbox</a>
  <PageHeader title={finding.title}>
    {finding.subject} · {finding.probe}
    {#snippet status()}
      <div class="flex flex-wrap items-center gap-2">
        <StatusBadge tone={severityChip.tone} label={severityChip.label} size="sm" live={false} />
        <StatusBadge tone={stateChip.tone} label={stateChip.label} size="sm" live={false} />
      </div>
    {/snippet}
  </PageHeader>
  {#if form?.problem}
    <AlertBanner>{form.problem}</AlertBanner>
  {/if}

  {#if pendingId !== null}
    <AlertBanner tone="status">
      Queued for GitHub. {#if pollingPaused}Automatic updates paused.{/if}
      <a href={`?action=${pendingId}`} class={link} data-sveltekit-reload>Check status</a>
    </AlertBanner>
  {:else if data.filing?.status === "failed"}
    <AlertBanner>GitHub issue filing failed.</AlertBanner>
  {/if}
  {#if issue}
    <AlertBanner tone="ok">
      GitHub issue <a class={link} href={issue.href}>{issue.label}</a>
    </AlertBanner>
  {/if}

  <SurfaceCard as="section" ariaLabelledby="evidence" class="space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <h2 id="evidence" class="text-lg font-semibold">Evidence</h2>
      <CopyButton
        value={finding.evidence}
        label="Copy evidence"
        statusMessage="Evidence copied to clipboard"
        errorMessage="Could not copy evidence to clipboard"
        class="inline-flex min-h-9 items-center rounded-control border border-border-default
               bg-surface-subtle px-3 py-1.5 text-xs font-medium text-fg-primary transition-colors
               hover:border-border-strong hover:bg-surface-elevated"
      />
    </div>
    <p class="text-sm text-fg-secondary">Last seen {formatTimestamp(finding.lastSeen)}</p>
    <pre class="rounded-control bg-canvas p-4 text-sm whitespace-pre-wrap wrap-anywhere">
      {finding.evidence}</pre>
    {#each finding.links as item}
      <a href={item.href} class={[link, "block"]}>{item.label}</a>
    {/each}
    {#if finding.runbook}<p>{finding.runbook}</p>{/if}
    {#if finding.holdReason}<p>Held because {finding.holdReason}</p>{/if}
    {#if finding.muteReason}<p>Muted because {finding.muteReason}</p>{/if}
  </SurfaceCard>

  {#if finding.state === "held" && pendingId === null}
    <SurfaceCard as="section" ariaLabelledby="file-issue" class="space-y-4">
      <h2 id="file-issue" class="scroll-mt-20 text-lg font-semibold">File issue</h2>
      <p class="text-sm text-fg-secondary">
        Verify your admin account to file this finding on GitHub.
      </p>
      <Button variant="primary" onclick={() => (fileIssueOpen = true)}>
        <span aria-hidden="true" class="mr-1.5">▶</span>
        File issue
      </Button>
    </SurfaceCard>
  {/if}
</div>

<StepUpModal
  open={fileIssueOpen}
  title="File GitHub issue"
  description="Verify your identity to authorize filing this issue on GitHub."
  summaryItems={[
    { label: "Subject", value: finding.subject, mono: true },
    { label: "Finding", value: finding.title },
  ]}
  confirmLabel="File issue"
  confirmTone="primary"
  onConfirm={handleConfirmStepUp}
  onClose={() => {
    fileIssueOpen = false;
  }}
/>
