<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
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
  import { readFilingOutcome, severityBadge, stateBadge, suggestionLabel } from "$lib/sentinel";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();
  const finding = $derived(data.finding);
  const totpEnabled = $derived(data.totpEnabled);
  const severityChip = $derived(severityBadge(finding.severity));
  const stateChip = $derived(stateBadge(finding.state));
  const pendingId = $derived(data.filing?.status === "enqueued" ? data.filing.id : null);
  const POLL_INTERVAL_MS = 3000;
  const POLL_ATTEMPTS_MAX = 40;
  const issue = $derived(
    (data.filing?.status === "succeeded" && data.filing.issue) || finding.issue,
  );
  const suggestion = $derived(data.suggestion);
  const fileLabel = $derived(suggestion ? suggestionLabel(suggestion) : "File issue");
  const canFile = $derived(pendingId === null && (suggestion !== null || finding.state === "held"));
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

    if (suggestion) body.set("suggestionDigest", suggestion.digest);

    let responseText: string;
    try {
      const response = await fetch(`/sentinel/${finding.fingerprint}`, {
        method: "POST",
        headers: {
          accept: "application/json",
          "x-sveltekit-action": "true",
        },
        body,
      });
      responseText = await response.text();
    } catch {
      throw new StepUpActionError("Could not reach the server. Please try again.");
    }

    let result: unknown;
    try {
      result = deserialize(responseText);
    } catch {
      throw new StepUpActionError("Unexpected server response. Please try again.");
    }

    const outcome = readFilingOutcome(result);
    if (outcome.kind === "failed") {
      throw new StepUpActionError(outcome.problem);
    }
    await goto(outcome.location, { refreshAll: true });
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
    <p class="text-sm text-fg-secondary">Last seen <Timestamp iso={finding.lastSeen} /></p>
    <pre class="rounded-control bg-canvas p-4 text-sm whitespace-pre-wrap wrap-anywhere">
      {finding.evidence}</pre>
    {#each finding.links as item}
      <a href={item.href} class={[link, "block"]}>{item.label}</a>
    {/each}
    {#if finding.runbook}<p>{finding.runbook}</p>{/if}
    {#if finding.holdReason}<p>Held because {finding.holdReason}</p>{/if}
    {#if finding.muteReason}<p>Muted because {finding.muteReason}</p>{/if}
    {#if finding.snoozedUntil}
      <p>Snoozed until <Timestamp iso={finding.snoozedUntil} /></p>
    {/if}
  </SurfaceCard>

  {#if data.investigation}
    {@const found = data.investigation}
    <SurfaceCard as="section" ariaLabelledby="investigation" class="space-y-3">
      <h2 id="investigation" class="text-lg font-semibold">Investigation</h2>
      <p class="text-sm text-fg-secondary">
        An agent with read-only tools looked into this <Timestamp iso={found.finishedAt} />. garimpo
        measured each piece of evidence again. The conclusions are the agent's.
      </p>
      <p class="whitespace-pre-wrap">{found.summary}</p>
      {#each found.causes as cause}
        <div class="space-y-2 border-t border-border-subtle pt-3">
          <h3 class="font-medium">{cause.title}</h3>
          <p class="whitespace-pre-wrap">{cause.summary}</p>
          <p class="whitespace-pre-wrap">What to do: {cause.action}</p>
          <ul class="list-disc space-y-1 pl-5 text-sm text-fg-secondary">
            {#each cause.evidence as evidence}
              <li class="font-mono wrap-anywhere">{evidence}</li>
            {/each}
          </ul>
        </div>
      {/each}
      {#if found.fix}
        <div class="space-y-2 border-t border-border-subtle pt-3">
          <h3 class="font-medium">Small fix: {found.fix.title}</h3>
          <pre
            class="max-h-96 overflow-auto rounded-control bg-canvas p-4 text-sm whitespace-pre-wrap
                   wrap-anywhere">{found.fix.brief}</pre>
        </div>
      {/if}
    </SurfaceCard>
  {/if}

  {#if canFile}
    <SurfaceCard as="section" ariaLabelledby="file-issue" class="space-y-4">
      <h2 id="file-issue" class="scroll-mt-20 text-lg font-semibold">
        {suggestion ? "Suggestion" : "File issue"}
      </h2>
      {#if suggestion}
        <p class="text-sm text-fg-secondary">
          {suggestion.repo}{suggestion.issueNumber ? `#${suggestion.issueNumber}` : ""} · suggested
          <Timestamp iso={suggestion.createdAt} />{suggestion.labels.length
            ? ` · labels: ${suggestion.labels.join(", ")}`
            : ""}
        </p>
        {#if suggestion.title}<p class="font-medium">{suggestion.title}</p>{/if}
        <pre
          class="max-h-96 overflow-auto rounded-control bg-canvas p-4 text-sm whitespace-pre-wrap
                 wrap-anywhere">{suggestion.body}</pre>
      {/if}
      <p class="text-sm text-fg-secondary">
        Nothing is on GitHub yet. Verify your admin account to send
        {suggestion ? "this text" : "this finding"}.
      </p>
      <Button variant="primary" onclick={() => (fileIssueOpen = true)}>
        <span aria-hidden="true" class="mr-1.5">▶</span>
        {fileLabel}
      </Button>
    </SurfaceCard>
  {/if}
</div>

<StepUpModal
  open={fileIssueOpen}
  title={fileLabel}
  description="Verify your identity to authorize this write to GitHub."
  summaryItems={[
    { label: "Subject", value: finding.subject, mono: true },
    { label: "Finding", value: finding.title },
  ]}
  confirmLabel={fileLabel}
  confirmTone="primary"
  passkeyEnrollment={data.passkeyEnrollment}
  {totpEnabled}
  onConfirm={handleConfirmStepUp}
  onClose={() => {
    fileIssueOpen = false;
  }}
/>
