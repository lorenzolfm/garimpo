<script lang="ts">
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import SeverityLabel from "$lib/components/inbox/SeverityLabel.svelte";
  import { enhance, type SubmitFunction } from "$app/forms";
  import ProbeReview from "$lib/components/analyses/ProbeReview.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import {
    ANALYSES_SHOWN,
    analysisStateBadge,
    analysisTitle,
    authorText,
    budgetText,
    failureText,
    insightBadge,
    insightHref,
    insightsByProgress,
    isOpen,
    rejectionText,
    spentBudgetText,
    type AnalystInsightView,
    type ProbeReviewView,
    type ProjectAnalysesView,
  } from "$lib/analyses";
  import { untrack } from "svelte";

  type PendingAnalysisAction = "toggle" | "observe" | "investigate";

  interface Props {
    slug: string;
    analysis: ProjectAnalysesView | null;
    problem: string | null;
    error: string | null;
    message: string | null;
    mapped: boolean;
    review?: ProbeReviewView | null;
  }

  let { slug, analysis, problem, error, message, mapped, review = null }: Props = $props();

  const spent = $derived(analysis === null ? null : spentBudgetText(analysis.budgets));
  const canAsk = $derived(analysis !== null && analysis.enabled && mapped && spent === null);
  const insights = $derived(insightsByProgress(analysis?.insights ?? []));
  const waits = $derived(analysis?.analyses.some((item) => isOpen(item.state)) ?? false);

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
  const PROPOSAL_LABELS = {
    open: "waits for you",
    accepted: "accepted",
    rejected: "rejected",
  } as const;
</script>

{#snippet insightList(shown: readonly AnalystInsightView[], label: string)}
  <ul class="space-y-3" aria-label={label}>
    {#each shown as insight (insight.publicId)}
      {@const badge = insightBadge(insight.state)}
      <li
        class="space-y-2 rounded-control border border-border-default bg-canvas px-4 py-3 text-xs"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <a
            href={insightHref(slug, insight.publicId)}
            class="text-sm font-semibold wrap-anywhere text-fg-primary underline underline-offset-2
                   hover:decoration-2"
          >
            {insight.title}
          </a>
          <span class="flex flex-wrap items-center gap-2">
            <SeverityLabel severity={insight.severity} />
            {#if insight.state !== "open"}
              <StatusBadge tone={badge.tone} label={badge.label} live={false} size="sm" />
            {/if}
          </span>
        </div>
        <p class="line-clamp-3 text-sm wrap-anywhere text-fg-primary">{insight.summary}</p>
        <p class="text-fg-secondary">
          {authorText(insight)}, <RelativeTime iso={insight.createdAt} />
          {#if insight.confidence}
            <span>· {insight.confidence} confidence</span>
          {/if}
          {#if insight.similarDismissed > 0}
            <span>· ranked lower, similar ones were dismissed</span>
          {/if}
        </p>
      </li>
    {/each}
  </ul>
{/snippet}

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

    {#if analysis.enabled && !analysis.runnerOnline}
      <AlertBanner tone="warning" title="No runner is online">
        {#if analysis.runnerLastSeenAt}
          The last one asked for work <RelativeTime iso={analysis.runnerLastSeenAt} />.
        {:else}
          None has asked for work yet.
        {/if}
        {waits ? "What is queued waits until one runs." : "A new analysis waits until one runs."}
      </AlertBanner>
    {/if}

    {#if analysis.openProbes.length > 0}
      <section aria-labelledby="proposals-heading" class="space-y-3">
        <SectionHeading
          id="proposals-heading"
          level="h3"
          title={`Proposed probes (${analysis.openProbes.length})`}
        />
        {#each analysis.openProbes as probe (probe.publicId)}
          <ProbeReview
            {probe}
            review={review?.proposalPublicId === probe.publicId ? review : null}
          />
        {/each}
      </section>
    {/if}

    {#if analysis.insights.length > 0}
      <section aria-labelledby="insights-heading" class="space-y-3">
        <SectionHeading
          id="insights-heading"
          level="h3"
          title={`Insights (${insights.open.length} open)`}
        />
        {#if insights.open.length > 0}
          {@render insightList(insights.open, "Open insights, the most pressing first")}
        {:else}
          <p class="text-sm text-fg-secondary">None is open.</p>
        {/if}
        {#if insights.followed.length > 0}
          <h4 class="text-sm font-semibold text-fg-primary">Being followed</h4>
          {@render insightList(insights.followed, "Insights with an issue that garimpo follows")}
        {/if}
        {#if insights.done.length > 0}
          <details>
            <summary class="cursor-pointer py-1 text-sm text-fg-secondary">
              Finished ({insights.done.length})
            </summary>
            <div class="mt-3">{@render insightList(insights.done, "Finished insights")}</div>
          </details>
        {/if}
      </section>
    {/if}

    <SectionHeading level="h3" title="Last analyses" />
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
              <h4 class="text-sm font-semibold text-fg-primary">{analysisTitle(item)}</h4>
              <StatusBadge tone={badge.tone} label={badge.label} live={false} size="sm" />
            </div>
            <p class="font-mono text-xs text-fg-secondary">
              <RelativeTime iso={item.finishedAt ?? item.requestedAt} />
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

            {#if item.proposedProbes.length > 0 || item.insights.length > 0}
              <ul class="space-y-1 text-xs">
                {#each item.proposedProbes as probe (probe.publicId)}
                  <li class="wrap-anywhere text-fg-secondary">
                    Probe <span class="font-mono text-fg-primary">{probe.name}</span>:
                    {PROPOSAL_LABELS[probe.state]}{probe.rejectReason
                      ? `, as “${probe.rejectReason}”`
                      : ""}
                  </li>
                {/each}
                {#each item.insights as insight (insight.publicId)}
                  <li class="wrap-anywhere text-fg-secondary">
                    Insight
                    <a
                      href={insightHref(slug, insight.publicId)}
                      class="text-fg-primary underline underline-offset-2 hover:decoration-2"
                      >{insight.title}</a
                    >: {insightBadge(insight.state).label.toLowerCase()}
                  </li>
                {/each}
              </ul>
            {/if}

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
