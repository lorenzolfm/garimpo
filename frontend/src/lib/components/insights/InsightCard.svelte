<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance, type SubmitFunction } from "$app/forms";
  import { tick } from "svelte";
  import { Button, ChoiceInput, StatusBadge, SurfaceCard } from "$lib/components/ui";
  import {
    canDismissStage,
    insightStatus,
    canHandoffStage,
    canTakeAction,
    chosenOptionIndex,
    effortLabel,
    formatBaselinePeriod,
    formatConfidence,
    formatReflectSummary,
    isExternalHref,
    recurrenceHref,
    safeEvidenceHref,
    signalKindLabel,
    signalKindTone,
    insightStage,
    type CardAction,
    type InsightsProjectOption,
    type InsightCardView,
  } from "$lib/insights";
  import { formatMetricValue, formatScope, metricLabel } from "$lib/performance";

  type ConfirmationControlProps =
    | { armedAction?: undefined; onArm?: undefined; onCancel?: undefined }
    | {
        armedAction: CardAction | null;
        onArm: (action: CardAction) => void;
        onCancel: (action: CardAction, restoreFocus: boolean) => void;
      };

  type Props = {
    insight: InsightCardView;
    project?: InsightsProjectOption | null;
    actionQuery?: string;
    focused?: boolean;
    selectedOptionIndex?: number;
  } & ConfirmationControlProps;

  let {
    insight,
    project = null,
    actionQuery = "",
    focused = false,
    selectedOptionIndex = $bindable(),
    armedAction,
    onArm,
    onCancel,
  }: Props = $props();

  let submitting = $state<CardAction | null>(null);
  let localArmedAction = $state<CardAction | null>(null);
  let cancelButton = $state<HTMLButtonElement>();

  const chosenIndex = $derived(chosenOptionIndex(insight.options, selectedOptionIndex));
  const chosenOption = $derived(insight.options[chosenIndex] ?? null);
  const affected = $derived(insight.evidence.affectedProjects ?? []);
  const fleet = $derived(affected.length > 0);
  const stage = $derived(insightStage(insight));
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
  const confirmingAction = $derived(submitting ?? armedAction ?? localArmedAction);
  const isHandoffArmed = $derived(canHandoff && confirmingAction === "handoff");
  const isDismissArmed = $derived(canDismiss && confirmingAction === "dismiss");
  const githubIssueUrl = $derived(
    insight.githubIssueNumber !== null && project !== null
      ? `https://github.com/${project.repository}/issues/${insight.githubIssueNumber}`
      : null,
  );
  const querySuffix = $derived(actionQuery.length > 0 ? `&${actionQuery}` : "");

  function focusIsLost(): boolean {
    return document.activeElement === null || document.activeElement === document.body;
  }

  async function arm(action: CardAction) {
    if (!canTakeAction(action, stage)) return;
    if (onArm) {
      onArm(action);
    } else {
      localArmedAction = action;
    }
    await tick();
    if (focusIsLost()) cancelButton?.focus();
  }

  function cancel(action: CardAction, restoreFocus: boolean) {
    if (onCancel) {
      onCancel(action, restoreFocus);
    } else if (localArmedAction === action) {
      localArmedAction = null;
    }
  }

  function selectOption(index: number) {
    selectedOptionIndex = index;
    cancel("handoff", false);
  }

  function handleConfirmKeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && confirmingAction !== null) {
      event.preventDefault();
      cancel(confirmingAction, true);
    }
  }

  function submitConfirmed(action: CardAction): SubmitFunction {
    return ({ cancel: cancelSubmission }) => {
      const confirmed = action === "handoff" ? isHandoffArmed : isDismissArmed;
      if (submitting !== null || !confirmed) {
        cancelSubmission();
        return;
      }
      submitting = action;
      return async ({ update }) => {
        try {
          await update();
        } finally {
          submitting = null;
          cancel(action, focusIsLost());
        }
      };
    };
  }
</script>

<SurfaceCard
  as="article"
  id={`insight-card-${insight.id}`}
  tabindex={focused ? 0 : -1}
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
          <StatusBadge tone="neutral" label="Recheck pending" size="sm" live={false} />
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
          Impact tracking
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
          <ChoiceInput
            layout="card"
            name={`option-${insight.id}`}
            value={String(index)}
            checked={selected}
            disabled={!canHandoff}
            onchange={() => selectOption(index)}
            class={[
              "justify-between gap-2",
              !(selected && canHandoff) &&
                (option.recommended
                  ? "!border-border-strong bg-surface-elevated/80"
                  : "bg-surface-subtle/50"),
            ]}
          >
            <div class="space-y-1.5">
              <div class="flex items-start gap-2">
                <span
                  aria-hidden="true"
                  class={[
                    "mt-1 inline-flex h-3.5 w-3.5 shrink-0 items-center justify-center",
                    "rounded-full border transition-colors",
                    selected ? "border-accent bg-accent/20" : "border-border-strong bg-canvas",
                  ]}
                >
                  {#if selected}
                    <span class="h-1.5 w-1.5 rounded-full bg-accent"></span>
                  {/if}
                </span>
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
              {#if option.tradeoffs}
                <p class="hidden pl-5.5 text-xs leading-relaxed text-fg-secondary md:block">
                  {option.tradeoffs}
                </p>
                <details class="pl-5.5 text-xs text-fg-secondary md:hidden">
                  <summary
                    class="cursor-pointer font-medium text-fg-secondary hover:text-fg-primary"
                  >
                    Tradeoffs
                  </summary>
                  <p class="mt-1 leading-relaxed text-fg-secondary">{option.tradeoffs}</p>
                </details>
              {/if}
            </div>
          </ChoiceInput>
        {/each}
      </div>
    </fieldset>
  {/if}

  <footer
    class={[
      "flex flex-wrap items-center justify-between gap-3",
      isHandoffArmed
        ? "rounded-control border border-accent/35 bg-accent/10 px-4 py-3"
        : "border-t border-border-subtle pt-3",
    ]}
  >
    {#if isHandoffArmed}
      <p class="text-xs text-fg-primary" data-handoff-confirm>
        File GitHub issue{#if project}
          {" "}in <span class="font-mono text-accent-hover">{project.repository}</span>
        {/if}{#if chosenOption}
          {" "}using <span class="font-semibold">'{chosenOption.title}'</span>
        {/if}?
      </p>
    {:else}
      <p class="text-xs text-fg-secondary">
        {#if fleet && project}
          Creates a tracked GitHub issue in {project.repository}.
        {:else}
          Creates a tracked GitHub issue with your chosen option.
          <span>garimpo never edits code or opens PRs.</span>
        {/if}
      </p>
    {/if}
    <div class="flex flex-wrap items-center gap-2">
      {#if canHandoff}
        <form
          method="POST"
          action={`?/handoff${querySuffix}`}
          data-action="handoff"
          class="flex flex-wrap items-center gap-2"
          use:enhance={submitConfirmed("handoff")}
        >
          <input type="hidden" name="insightId" value={insight.id} />
          {#if insight.options.length > 0}
            <input type="hidden" name="optionIndex" value={chosenIndex} />
          {/if}
          {#if isHandoffArmed}
            <Button
              type="submit"
              variant="primary"
              size="sm"
              disabled={submitting !== null}
              onkeydown={handleConfirmKeydown}
            >
              {submitting === "handoff" ? "Filing issue…" : "Confirm file issue"}
            </Button>
            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={submitting !== null}
              bind:element={cancelButton}
              onclick={() => cancel("handoff", true)}
              onkeydown={handleConfirmKeydown}
            >
              Cancel
            </Button>
          {:else}
            <Button
              type="button"
              variant="primary"
              size="sm"
              disabled={submitting !== null}
              onclick={() => arm("handoff")}
            >
              File Issue
            </Button>
          {/if}
        </form>
      {/if}
      {#if canDismiss}
        <form
          method="POST"
          action={`?/dismiss${querySuffix}`}
          data-action="dismiss"
          class="flex flex-wrap items-center gap-2"
          use:enhance={submitConfirmed("dismiss")}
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
              bind:element={cancelButton}
              onclick={() => cancel("dismiss", true)}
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
              onclick={() => arm("dismiss")}
            >
              Dismiss
            </Button>
          {/if}
        </form>
      {/if}
    </div>
  </footer>
</SurfaceCard>
