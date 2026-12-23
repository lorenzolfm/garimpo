<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance, type SubmitFunction } from "$app/forms";
  import {
    AlertBanner,
    Button,
    CopyButton,
    HiddenInput,
    SectionHeading,
    StatusBadge,
    SurfaceCard,
  } from "$lib/components/ui";
  import {
    ANALYSES_SHOWN,
    analysisStateBadge,
    analysisTitle,
    budgetText,
    failureText,
    isOpen,
    rejectionText,
    spentBudgetText,
    type AnalystInsightView,
    type ProjectAnalysesView,
    type ProposedProbeView,
  } from "$lib/analyses";
  import { formatProbeThreshold, formatWindowSeconds, severityTone } from "$lib/observability";
  import { untrack } from "svelte";

  type PendingAnalysisAction = "toggle" | "observe" | "investigate";

  interface Props {
    slug: string;
    analysis: ProjectAnalysesView | null;
    problem: string | null;
    error: string | null;
    message: string | null;
    mapped: boolean;
    loadProbeDisabled?: boolean;
    onLoadProbe?: (probe: ProposedProbeView) => void;
    onTrackInsight?: (insight: AnalystInsightView) => void;
  }

  let {
    slug,
    analysis,
    problem,
    error,
    message,
    mapped,
    loadProbeDisabled = false,
    onLoadProbe,
    onTrackInsight,
  }: Props = $props();

  const spent = $derived(analysis === null ? null : spentBudgetText(analysis.budgets));
  const canAsk = $derived(analysis !== null && analysis.enabled && mapped && spent === null);
  const projectInsightsHref = $derived(`/insights?project=${encodeURIComponent(slug)}`);

  let pendingAction = $state<PendingAnalysisAction | null>(null);
  let activeActionToken = 0;
  let trackedSlug = untrack(() => slug);

  $effect(() => {
    if (slug !== trackedSlug) {
      trackedSlug = slug;
      activeActionToken += 1;
      pendingAction = null;
    }
  });

  function submitInPlace(action: PendingAnalysisAction): SubmitFunction {
    return ({ cancel }) => {
      if (pendingAction !== null) {
        cancel();
        return;
      }
      const token = ++activeActionToken;
      const submittedSlug = slug;
      pendingAction = action;
      return async ({ update }) => {
        try {
          if (token !== activeActionToken || slug !== submittedSlug) {
            return;
          }
          await update({ navigate: false });
        } finally {
          if (token === activeActionToken && pendingAction === action) {
            pendingAction = null;
          }
        }
      };
    };
  }

  const counted = new Intl.NumberFormat("en-US");
  const measured = new Intl.NumberFormat("en-US", { maximumSignificantDigits: 6 });
</script>

<SurfaceCard as="section" class="space-y-5" ariaLabelledby="analysis-heading">
  <div class="flex flex-wrap items-start justify-between gap-3">
    <div class="max-w-2xl space-y-1">
      <SectionHeading id="analysis-heading" level="h2" title="Analysis" />
      <p class="text-xs text-fg-secondary">
        An agent on your own subscription reads the telemetry of
        <span class="font-mono">{slug}</span>, proposes probes and explains findings. garimpo checks
        every value it cites. What it reads, job logs included, goes to the agent's provider. Known
        secret shapes are masked first, and a secret of another shape isn't.
      </p>
    </div>
    {#if analysis}
      <StatusBadge
        tone={analysis.enabled ? "ok" : "neutral"}
        label={analysis.enabled ? "On" : "Off"}
        live={false}
        size="sm"
      />
    {/if}
  </div>

  {#if error}
    <AlertBanner tone="error">{error}</AlertBanner>
  {:else if message}
    <AlertBanner tone="ok">{message}</AlertBanner>
  {/if}

  {#if problem}
    <AlertBanner tone="error" title="The analyses didn't load">{problem}</AlertBanner>
  {:else if analysis}
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="flex flex-wrap items-center gap-2">
        <form method="POST" action="?/setAnalysisEnabled" use:enhance={submitInPlace("toggle")}>
          <HiddenInput name="enabled" value={analysis.enabled ? "false" : "true"} />
          <Button
            type="submit"
            size="sm"
            variant={analysis.enabled ? "secondary" : "primary"}
            disabled={pendingAction !== null || (!analysis.enabled && !mapped)}
          >
            {#if pendingAction === "toggle"}
              {analysis.enabled ? "Turning off..." : "Turning on..."}
            {:else}
              {analysis.enabled ? "Turn analysis off" : "Turn analysis on"}
            {/if}
          </Button>
        </form>
        {#if analysis.enabled}
          <form method="POST" action="?/requestAnalysis" use:enhance={submitInPlace("observe")}>
            <HiddenInput name="kind" value="observe" />
            <Button
              type="submit"
              size="sm"
              variant="secondary"
              disabled={pendingAction !== null || !canAsk}
            >
              {pendingAction === "observe" ? "Queueing..." : "Propose probes"}
            </Button>
          </form>
          <form method="POST" action="?/requestAnalysis" use:enhance={submitInPlace("investigate")}>
            <HiddenInput name="kind" value="investigate" />
            <Button
              type="submit"
              size="sm"
              variant="secondary"
              disabled={pendingAction !== null || !canAsk}
            >
              {pendingAction === "investigate" ? "Queueing..." : "Review project"}
            </Button>
          </form>
        {/if}
      </div>
      <a href={projectInsightsHref} class="font-mono text-xs text-accent hover:underline">
        Project insights →
      </a>
    </div>

    {#if !mapped}
      <p class="text-xs text-fg-secondary">
        Save and enable the scope above first: an agent only reads a mapped project.
      </p>
    {/if}

    <p class="font-mono text-xs text-fg-secondary">
      Today: {budgetText(analysis.budgets)}
    </p>
    {#if spent}
      <AlertBanner tone="warning" title="Budget reached">{spent}</AlertBanner>
    {/if}

    {#if analysis.analyses.length === 0}
      <p
        class="rounded-control border border-border-default bg-canvas px-4 py-6 text-sm
               text-fg-secondary"
      >
        {analysis.enabled
          ? "No analysis yet. A new finding starts one, and so does each new day."
          : "No analysis yet. Nothing is read or sent while analysis is off."}
      </p>
    {:else}
      <ul class="space-y-3" aria-label={`The last ${ANALYSES_SHOWN} analyses of ${slug}`}>
        {#each analysis.analyses as item (item.publicId)}
          {@const badge = analysisStateBadge(item.state)}
          <li class="space-y-3 rounded-control border border-border-default bg-canvas px-4 py-3">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <h3 class="text-sm font-semibold text-fg-primary">{analysisTitle(item)}</h3>
              <StatusBadge tone={badge.tone} label={badge.label} live={false} size="sm" />
            </div>
            <p class="font-mono text-xs text-fg-secondary">
              <Timestamp iso={item.finishedAt ?? item.requestedAt} />
              {#if item.harness}
                · {item.harness}{item.model ? ` ${item.model}` : ""} ·
                {counted.format(item.inputTokens)} in, {counted.format(item.outputTokens)} out
              {/if}
              {#if item.attempts > 0}
                · attempt {item.attempts} of {item.attemptsMax}
              {/if}
            </p>
            {#if item.lastFailure && item.state !== "completed"}
              <p class="text-xs text-status-warning-text">
                {isOpen(item.state) ? "The last attempt failed: " : ""}{failureText(
                  item.lastFailure,
                )}.
              </p>
            {/if}
            {#if item.summary}
              <p class="text-sm break-words whitespace-pre-wrap text-fg-primary">{item.summary}</p>
            {/if}

            {#each item.proposedProbes as probe (probe.publicId)}
              <div class="space-y-2 border-l-2 border-border-strong pl-3 text-xs">
                <div class="flex flex-wrap items-center gap-2">
                  <span class="font-mono font-semibold text-fg-primary">{probe.name}</span>
                  <StatusBadge
                    tone={severityTone(probe.severity)}
                    label={probe.severity}
                    live={false}
                    size="sm"
                  />
                  <span class="text-fg-secondary">Proposed, not running</span>
                </div>
                <p class="break-words text-fg-secondary">{probe.rationale}</p>
                <code
                  class="block rounded-control border border-border-subtle bg-surface-subtle/60
                         px-2.5 py-2 font-mono break-all text-fg-primary"
                >
                  {probe.query}
                </code>
                <p class="font-mono text-fg-secondary">
                  {probe.kind} · {formatProbeThreshold(probe.threshold)} ·
                  {formatWindowSeconds(probe.windowSeconds)} · would have fired at
                  {probe.pointsFired} of {probe.pointsEvaluated} points in 7 days
                </p>
                <div class="flex flex-wrap items-center gap-2 pt-0.5">
                  {#if onLoadProbe}
                    <Button
                      type="button"
                      size="sm"
                      variant="secondary"
                      disabled={loadProbeDisabled}
                      onclick={() => onLoadProbe(probe)}
                    >
                      Load into probe editor
                    </Button>
                  {/if}
                  <CopyButton
                    value={probe.query}
                    label="Copy query"
                    statusMessage={`Copied query for ${probe.name}`}
                    errorMessage="Could not copy query to clipboard"
                    class="inline-flex items-center rounded-control border border-border-default
                           bg-surface-subtle px-3.5 py-1.5 text-xs font-medium text-fg-primary
                           transition-colors hover:border-border-strong hover:bg-surface-elevated"
                  />
                </div>
              </div>
            {/each}

            {#each item.insights as insight (insight.publicId)}
              <div class="space-y-2 border-l-2 border-border-strong pl-3 text-xs">
                <div class="flex flex-wrap items-center gap-2">
                  <span class="text-sm font-semibold break-words text-fg-primary">
                    {insight.title}
                  </span>
                  <StatusBadge
                    tone={severityTone(insight.severity)}
                    label={insight.severity}
                    live={false}
                    size="sm"
                  />
                </div>
                <p class="break-words whitespace-pre-wrap text-fg-primary">{insight.summary}</p>
                <p class="break-words whitespace-pre-wrap text-fg-primary">
                  <span class="font-semibold">Do:</span>
                  {insight.action}
                </p>
                <ul class="space-y-1 text-fg-secondary">
                  {#each insight.evidence as cited, index (index)}
                    <li class="font-mono break-all">
                      {cited.measure}{cited.series && cited.series !== "{}" ? cited.series : ""} =
                      {measured.format(cited.observedValue)}, cited as
                      {measured.format(cited.citedValue)}: {cited.query || "every line"}
                      (<Timestamp iso={cited.windowStart} /> to <Timestamp iso={cited.windowEnd} />)
                    </li>
                  {/each}
                  {#each insight.databaseEvidence as cited, index (index)}
                    <li class="font-mono break-all">
                      {cited.column ?? "rows"} = {measured.format(cited.observedValue)}, cited as
                      {measured.format(cited.citedValue)}:
                      {cited.savedQuery ? `${cited.savedQuery}: ` : ""}{cited.query}
                      (<Timestamp iso={cited.askedAt} />)
                    </li>
                  {/each}
                </ul>
                <div class="flex flex-wrap items-center gap-3 pt-0.5">
                  {#if onTrackInsight}
                    <Button
                      type="button"
                      size="sm"
                      variant="secondary"
                      onclick={() => onTrackInsight(insight)}
                    >
                      Track in Insights
                    </Button>
                  {/if}
                  <a
                    href={projectInsightsHref}
                    class="font-mono text-xs text-accent hover:underline"
                  >
                    View project insights →
                  </a>
                </div>
              </div>
            {/each}

            {#if item.rejections.length > 0}
              <details class="text-xs text-fg-secondary">
                <summary class="cursor-pointer">
                  {item.rejections.length} rejected by garimpo
                </summary>
                <ul class="mt-2 list-disc space-y-1 pl-5">
                  {#each item.rejections as rejection, index (index)}
                    <li class="break-words">
                      {rejection.item} “{rejection.title}”: {rejectionText(rejection.reason)}
                    </li>
                  {/each}
                </ul>
              </details>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</SurfaceCard>
