<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance } from "$app/forms";
  import { Button, StatusBadge, SurfaceCard } from "$lib/components/ui";
  import {
    canDismissStage,
    insightStatus,
    canHandoffStage,
    defaultOptionIndex,
    effortLabel,
    formatBaselinePeriod,
    formatConfidence,
    formatReflectSummary,
    isExternalHref,
    recurrenceHref,
    safeEvidenceHref,
    signalKindLabel,
    signalKindTone,
    stitchStage,
    type InsightsProjectOption,
    type StitchInsightView,
  } from "$lib/insights";
  import { formatMetricValue, formatScope, metricLabel } from "$lib/performance";

  type DismissControlProps =
    | {
        dismissArmed?: undefined;
        onArmDismiss?: undefined;
        onCancelDismiss?: undefined;
      }
    | {
        dismissArmed: boolean;
        onArmDismiss: () => void;
        onCancelDismiss: () => void;
      };

  type Props = {
    insight: StitchInsightView;
    project?: InsightsProjectOption | null;
    actionQuery?: string;
    focused?: boolean;
  } & DismissControlProps;

  let {
    insight,
    project = null,
    actionQuery = "",
    focused = false,
    dismissArmed,
    onArmDismiss,
    onCancelDismiss,
  }: Props = $props();

  let selectedOptionIndex = $state<number | null>(null);
  let submitting = $state<"handoff" | "dismiss" | null>(null);
  let localDismissArmed = $state(false);

  const chosenIndex = $derived(
    selectedOptionIndex !== null && selectedOptionIndex < insight.options.length
      ? selectedOptionIndex
      : defaultOptionIndex(insight.options),
  );
  const affected = $derived(insight.evidence.affectedProjects ?? []);
  const fleet = $derived(affected.length > 0);
  const stage = $derived(stitchStage(insight));
  const status = $derived(insightStatus(insight));

  const baselinePeriod = $derived(formatBaselinePeriod(insight));
  const reflectSummary = $derived(formatReflectSummary(insight));
  const evidenceLink = $derived(
    fleet && insight.metric === "queue_wait_p95" && insight.evidence.link === "/performance"
      ? { link: "/machines", linkLabel: "View machines" }
      : insight.evidence,
  );
  const evidenceHref = $derived(safeEvidenceHref(evidenceLink.link));
  const evidenceExternal = $derived(evidenceHref !== null && isExternalHref(evidenceHref));
  const canHandoff = $derived(canHandoffStage(stage));
  const canDismiss = $derived(canDismissStage(stage));
  const isDismissArmed = $derived(canDismiss && (dismissArmed ?? localDismissArmed));
  const githubIssueUrl = $derived(
    insight.githubIssueNumber !== null && project !== null
      ? `https://github.com/${project.repository}/issues/${insight.githubIssueNumber}`
      : null,
  );
  const querySuffix = $derived(actionQuery.length > 0 ? `&${actionQuery}` : "");

  function armDismiss() {
    if (!canDismiss) return;
    if (onArmDismiss) {
      onArmDismiss();
    } else {
      localDismissArmed = true;
    }
  }

  function cancelDismiss() {
    if (onCancelDismiss) {
      onCancelDismiss();
    } else {
      localDismissArmed = false;
    }
  }

  function handleConfirmKeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      cancelDismiss();
    }
  }
</script>

<SurfaceCard
  as="article"
  id={`insight-card-${insight.id}`}
  padding="md"
  class={["space-y-4 transition-colors", focused && "border-accent outline-2 outline-accent/80"]
    .filter(Boolean)
    .join(" ")}
>
  <header class="flex flex-wrap items-start justify-between gap-3">
    <div class="min-w-0 flex-1 space-y-1.5">
      <div class="flex flex-wrap items-center gap-2">
        <StatusBadge
          tone={signalKindTone(insight.signalKind)}
          label={signalKindLabel(insight.signalKind)}
          size="sm"
          live={false}
        />
        <StatusBadge tone={status.tone} label={status.label} size="sm" live={false} />
        {#if insight.recheckNote}
          <StatusBadge tone="neutral" label="Not rechecked" size="sm" live={false} />
        {/if}
        {#if fleet}
          <StatusBadge tone="neutral" label="Fleet" size="sm" live={false} />
          {#each affected as slug}
            <a
              href={`/projects/${encodeURIComponent(slug)}`}
              class="inline-flex items-center rounded-control border border-border-subtle
                     bg-surface-subtle px-2 py-0.5 font-mono text-xs text-fg-secondary
                     transition-colors hover:border-border-strong hover:text-fg-primary"
            >
              {slug}
            </a>
          {/each}
        {:else if project}
          <a
            href={`/projects/${encodeURIComponent(project.slug)}`}
            class="inline-flex items-center rounded-control border border-border-subtle
                   bg-surface-subtle px-2 py-0.5 font-mono text-xs text-fg-secondary
                   transition-colors hover:border-border-strong hover:text-fg-primary"
          >
            {project.slug}
          </a>
        {/if}
        <span class="font-mono text-xs text-fg-muted">
          {formatConfidence(insight.confidence)}
        </span>
      </div>

      {#if insight.expiryReason}
        <p class="text-sm text-fg-secondary">{insight.expiryReason}</p>
      {/if}
      {#if insight.resolvedReason}
        <p class="text-sm text-fg-secondary">
          {#if insight.resolvedAt}Resolved <Timestamp iso={insight.resolvedAt} />{". "}
          {/if}{insight.resolvedReason}
        </p>
      {/if}
      {#if insight.recheckNote}
        <p class="text-sm text-fg-secondary">{insight.recheckNote}</p>
      {/if}
      {#if insight.previousInsightId}
        <a
          href={recurrenceHref(insight.previousInsightId, actionQuery)}
          class="text-xs text-accent underline underline-offset-2 hover:text-accent-hover"
        >
          Previous occurrence #{insight.previousInsightId}
        </a>
      {/if}
      <h2 class="text-base font-semibold tracking-tight text-fg-primary sm:text-lg">
        {insight.title}
      </h2>
      <p class="text-sm font-medium text-fg-primary">
        {insight.action}
      </p>
      {#if insight.summary}
        <p class="text-sm text-fg-secondary">
          {insight.summary}
        </p>
      {/if}
    </div>

    <div class="flex flex-wrap items-center gap-2">
      {#if insight.expectedImpact}
        <span
          class="rounded-control border border-accent/35 bg-accent/10 px-2.5 py-1 font-mono
                 text-xs font-medium text-accent-hover"
        >
          {insight.expectedImpact}
        </span>
      {/if}
      {#if insight.githubIssueNumber !== null}
        {#if githubIssueUrl}
          <a
            href={githubIssueUrl}
            target="_blank"
            rel="noopener noreferrer"
            class="inline-flex items-center rounded-control border border-border-default
                   bg-surface-subtle px-2.5 py-1 font-mono text-xs font-medium text-accent
                   hover:border-border-strong hover:text-accent-hover"
          >
            Issue #{insight.githubIssueNumber}
          </a>
        {:else}
          <span
            class="rounded-control border border-border-default bg-surface-subtle px-2.5 py-1
                   font-mono text-xs text-fg-secondary"
          >
            Issue #{insight.githubIssueNumber}
          </span>
        {/if}
      {/if}
    </div>
  </header>

  {#if reflectSummary}
    <div
      class="flex flex-wrap items-center justify-between gap-2 rounded-control border
             border-border-default bg-surface-subtle px-3.5 py-2.5 text-xs"
      data-reflect-pill={insight.state}
    >
      <div class="flex flex-wrap items-center gap-2">
        <span class="font-mono font-semibold uppercase tracking-wide text-fg-secondary">
          Reflect
        </span>
        <span class="font-mono text-fg-primary">{reflectSummary}</span>
      </div>
      {#if insight.chosenOption}
        <span class="text-fg-secondary">
          Option: <strong class="font-medium text-fg-primary">{insight.chosenOption}</strong>
        </span>
      {/if}
    </div>
  {/if}

  <div class="rounded-control border border-border-subtle bg-surface-subtle/70 p-3.5 text-sm">
    <div class="flex flex-wrap items-baseline justify-between gap-2">
      <span class="font-mono text-xs font-semibold uppercase tracking-wider text-fg-secondary">
        Evidence
      </span>
      <div class="flex flex-wrap items-center gap-3 font-mono text-xs text-fg-secondary">
        <span>
          {metricLabel(insight.metric)} ({fleet ? "Fleet" : formatScope(insight.scope)}):
          <strong class="text-fg-primary">
            {formatMetricValue(insight.metric, insight.baselineValue)}
          </strong>
          {#if baselinePeriod}
            ({baselinePeriod})
          {/if}
        </span>
        {#if insight.evidence.sampleCount > 0}
          <span>{insight.evidence.sampleCount} samples</span>
        {/if}
        {#if evidenceHref}
          <a
            href={evidenceHref}
            target={evidenceExternal ? "_blank" : undefined}
            rel={evidenceExternal ? "noopener noreferrer" : undefined}
            class="text-accent underline underline-offset-2 hover:text-accent-hover"
          >
            {evidenceLink.linkLabel ?? "View evidence"}
          </a>
        {/if}
      </div>
    </div>
    {#if insight.evidence.summary}
      <p class="mt-2 text-fg-primary">{insight.evidence.summary}</p>
    {/if}
    {#if insight.evidence.query}
      <pre
        class="mt-2 overflow-x-auto rounded-control border border-border-subtle bg-canvas px-3
               py-2 font-mono text-xs text-fg-secondary"><code>{insight.evidence.query}</code></pre>
    {/if}
    {#if insight.evidence.details.length > 0}
      <ul class="mt-2 flex flex-wrap gap-x-4 gap-y-1 font-mono text-xs text-fg-secondary">
        {#each insight.evidence.details as detail}
          <li>{detail}</li>
        {/each}
      </ul>
    {/if}
  </div>

  {#if insight.options.length > 0}
    <fieldset class="space-y-2.5" disabled={!canHandoff || submitting !== null}>
      <legend class="font-mono text-xs font-semibold uppercase tracking-wider text-fg-secondary">
        Solution options
      </legend>
      <div class="grid gap-2.5 md:grid-cols-3">
        {#each insight.options as option, index (`${insight.id}-${index}`)}
          {@const selected = chosenIndex === index}
          {@const isChosen = insight.chosenOption === option.title}
          <label
            class={[
              "flex cursor-pointer flex-col justify-between gap-2 rounded-control border p-3.5",
              "transition-colors",
              selected && canHandoff
                ? "border-accent bg-accent/10"
                : option.recommended
                  ? "border-border-strong bg-surface-elevated/80"
                  : "border-border-subtle bg-surface-subtle/50",
              !canHandoff && "cursor-default",
            ]}
          >
            <div class="space-y-1.5">
              <div class="flex items-start gap-2">
                <input
                  type="radio"
                  name={`option-${insight.id}`}
                  value={index}
                  checked={selected}
                  disabled={!canHandoff}
                  onchange={() => (selectedOptionIndex = index)}
                  class="mt-1 accent-accent"
                />
                <div class="min-w-0 flex-1 space-y-1">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <span class="text-sm font-semibold text-fg-primary">{option.title}</span>
                  </div>
                  <div class="flex flex-wrap items-center gap-1.5">
                    {#if option.recommended}
                      <span
                        class="rounded-full border border-status-ok-border bg-status-ok-bg px-2
                               py-0.5 font-mono text-[11px] font-medium text-status-ok-text"
                      >
                        Recommended
                      </span>
                    {/if}
                    {#if isChosen}
                      <span
                        class="rounded-full border border-status-info-border bg-status-info-bg
                               px-2 py-0.5 font-mono text-[11px] font-medium text-status-info-text"
                      >
                        Filed
                      </span>
                    {/if}
                    <span class="font-mono text-[11px] text-fg-secondary">
                      {effortLabel(option.effort)}
                    </span>
                  </div>
                </div>
              </div>
              <p class="pl-6 text-xs leading-relaxed text-fg-secondary">{option.tradeoffs}</p>
            </div>
          </label>
        {/each}
      </div>
    </fieldset>
  {/if}

  <footer
    class="flex flex-wrap items-center justify-between gap-3 border-t border-border-subtle pt-3"
  >
    <p class="text-xs text-fg-secondary">
      {#if fleet && project}
        Hand-off opens a tracked GitHub issue in {project.repository}.
      {:else}
        Hand-off opens a tracked GitHub issue with your chosen option. garimpo never edits code or
        opens PRs.
      {/if}
    </p>
    <div class="flex flex-wrap items-center gap-2">
      {#if canHandoff}
        <form
          method="POST"
          action={`?/handoff${querySuffix}`}
          data-action="handoff"
          use:enhance={({ cancel }) => {
            if (submitting !== null || !canHandoff) {
              cancel();
              return;
            }
            submitting = "handoff";
            cancelDismiss();
            return async ({ update }) => {
              try {
                await update();
              } finally {
                submitting = null;
              }
            };
          }}
        >
          <input type="hidden" name="insightId" value={insight.id} />
          {#if insight.options.length > 0}
            <input type="hidden" name="optionIndex" value={chosenIndex} />
          {/if}
          <Button type="submit" variant="primary" size="sm" disabled={submitting !== null}>
            {submitting === "handoff" ? "Filing issue…" : "File Issue"}
          </Button>
        </form>
      {/if}
      {#if canDismiss}
        <form
          method="POST"
          action={`?/dismiss${querySuffix}`}
          data-action="dismiss"
          class="flex flex-wrap items-center gap-2"
          use:enhance={({ cancel }) => {
            if (submitting !== null || !isDismissArmed) {
              cancel();
              return;
            }
            submitting = "dismiss";
            return async ({ update }) => {
              try {
                await update();
              } finally {
                submitting = null;
                cancelDismiss();
              }
            };
          }}
        >
          <input type="hidden" name="insightId" value={insight.id} />
          {#if isDismissArmed}
            <Button
              type="submit"
              variant="danger"
              size="sm"
              disabled={submitting !== null}
              onkeydown={handleConfirmKeydown}
            >
              {submitting === "dismiss" ? "Dismissing…" : "Confirm dismiss"}
            </Button>
            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={submitting !== null}
              onclick={cancelDismiss}
              onkeydown={handleConfirmKeydown}
            >
              Cancel
            </Button>
          {:else}
            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={submitting !== null}
              onclick={armDismiss}
            >
              Dismiss
            </Button>
          {/if}
        </form>
      {/if}
    </div>
  </footer>
</SurfaceCard>
