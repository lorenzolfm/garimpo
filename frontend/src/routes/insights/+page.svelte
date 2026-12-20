<script lang="ts">
  import { untrack } from "svelte";
  import { enhance } from "$app/forms";
  import { goto } from "$app/navigation";
  import InsightCard from "$lib/components/insights/InsightCard.svelte";
  import { AlertBanner, Button, PageHeader, SelectField, SurfaceCard } from "$lib/components/ui";
  import {
    armCardDismiss,
    cancelCardDismiss,
    canDismissStage,
    canHandoffStage,
    initialCardSelection,
    reconcileCardSelection,
    recurrenceHref,
    safeEvidenceHref,
    SIGNAL_FILTER_TABS,
    STAGE_FILTER_PILLS,
    stepCardSelection,
    stitchStage,
    type CardSelection,
    type InsightsProjectOption,
    type SignalFilterId,
    type StageFilterId,
  } from "$lib/insights";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();
  let sweeping = $state(false);
  const requestedSelection = $derived(initialCardSelection(data.focusId, data.insights));
  let selection = $state<CardSelection>(untrack(() => requestedSelection));
  const effectiveSelection = $derived(reconcileCardSelection(selection, data.insights));

  const projectById = $derived(
    new Map<string, InsightsProjectOption>(data.projects.map((project) => [project.id, project])),
  );
  const selectedProject = $derived(
    data.selectedProjectSlug !== null
      ? (data.projects.find((project) => project.slug === data.selectedProjectSlug) ?? null)
      : null,
  );

  function buildQuery(overrides: {
    project?: string | null;
    signal?: SignalFilterId;
    stage?: StageFilterId;
    dismissed?: boolean;
  }): string {
    const params = new URLSearchParams();
    const project = overrides.project !== undefined ? overrides.project : data.selectedProjectSlug;
    const signal = overrides.signal !== undefined ? overrides.signal : data.selectedSignal;
    const stage = overrides.stage !== undefined ? overrides.stage : data.selectedStage;
    const dismissed = overrides.dismissed !== undefined ? overrides.dismissed : data.showDismissed;
    if (project) params.set("project", project);
    if (signal && signal !== "all") params.set("signal", signal);
    if (stage && stage !== "all") params.set("stage", stage);
    if (dismissed) params.set("dismissed", "1");
    return params.toString();
  }

  function hrefWith(overrides: {
    project?: string | null;
    signal?: SignalFilterId;
    stage?: StageFilterId;
    dismissed?: boolean;
  }): string {
    const query = buildQuery(overrides);
    return query.length > 0 ? `/insights?${query}` : "/insights";
  }

  const currentQuery = $derived(buildQuery({}));
  const activeTabLabel = $derived(
    SIGNAL_FILTER_TABS.find((t) => t.id === data.selectedSignal)?.label ?? data.selectedSignal,
  );
  const activeStageLabel = $derived(
    STAGE_FILTER_PILLS.find((p) => p.id === data.selectedStage)?.label ?? data.selectedStage,
  );
  const handoffBanner = $derived(
    form && form.action === "handoff" && "githubIssueNumber" in form && form.githubIssueNumber
      ? { number: form.githubIssueNumber, url: safeEvidenceHref(form.issueUrl) }
      : null,
  );

  let lastFilterKey: string | null = null;

  $effect(() => {
    const filterKey = JSON.stringify([
      data.selectedProjectSlug,
      data.selectedSignal,
      data.selectedStage,
      data.showDismissed,
      data.focusId ?? null,
    ]);
    const requested = requestedSelection;
    const insights = data.insights;
    untrack(() => {
      const focusAvailable = selection.kind === "none" && requested.kind === "focused";
      if (filterKey !== lastFilterKey || focusAvailable) {
        selection = requested;
        if (requested.kind === "focused") {
          scrollCardIntoView(requested.insightId);
        }
      } else {
        const reconciled = reconcileCardSelection(selection, insights);
        if (reconciled !== selection) {
          selection = reconciled;
        }
      }
    });
    lastFilterKey = filterKey;
  });

  function isEditableTarget(target: EventTarget | null): boolean {
    if (!(target instanceof Element)) return false;
    const tag = target.tagName;
    if (tag === "INPUT" || tag === "SELECT" || tag === "TEXTAREA") return true;
    if (target instanceof HTMLElement && target.isContentEditable) return true;
    return (
      target.closest(
        '[contenteditable=""], [contenteditable="true"], [contenteditable="plaintext-only"]',
      ) !== null
    );
  }

  function scrollCardIntoView(insightId: string) {
    document.getElementById(`insight-card-${insightId}`)?.scrollIntoView({
      block: "nearest",
    });
  }

  function submitCardAction(insightId: string, action: "handoff" | "dismiss") {
    const card = document.getElementById(`insight-card-${insightId}`);
    const actionForm = card?.querySelector(`form[data-action="${action}"]`);
    if (!(actionForm instanceof HTMLFormElement)) return;
    const submitButton = actionForm.querySelector('button[type="submit"]:not(:disabled)');
    if (submitButton instanceof HTMLButtonElement) {
      actionForm.requestSubmit(submitButton);
    }
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented || event.isComposing) return;
    if (event.metaKey || event.ctrlKey || event.altKey) return;

    if (event.key === "Escape" && effectiveSelection.kind === "dismiss_armed") {
      event.preventDefault();
      selection = cancelCardDismiss(effectiveSelection);
      return;
    }

    if (isEditableTarget(event.target)) return;
    if (data.insights.length === 0) return;

    if (event.key === "j" || event.key === "k") {
      event.preventDefault();
      const next = stepCardSelection(
        effectiveSelection,
        data.insights,
        event.key === "j" ? "next" : "prev",
      );
      if (next !== selection) {
        selection = next;
      }
      if (next.kind !== "none") {
        scrollCardIntoView(next.insightId);
      }
      return;
    }

    if (event.repeat || effectiveSelection.kind === "none") return;
    const focusedInsight = data.insights.find((item) => item.id === effectiveSelection.insightId);
    if (!focusedInsight) return;

    const stage = stitchStage(focusedInsight);

    if (event.key === "f") {
      if (canHandoffStage(stage)) {
        event.preventDefault();
        selection = cancelCardDismiss(effectiveSelection);
        submitCardAction(focusedInsight.id, "handoff");
      }
      return;
    }

    if (event.key === "d") {
      if (canDismissStage(stage)) {
        event.preventDefault();
        if (effectiveSelection.kind === "dismiss_armed") {
          submitCardAction(focusedInsight.id, "dismiss");
        } else {
          selection = armCardDismiss(focusedInsight);
        }
      }
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="space-y-6">
  <PageHeader title="Insights">
    {#snippet eyebrow()}
      <span class="font-mono text-xs font-medium uppercase tracking-widest text-accent">
        Stitch Loop · Suggest → Options → Hand-off → Reflect
      </span>
    {/snippet}
    CI suggestions are ranked by estimated minutes lost per week.
    <span>Estimates can overlap across cards.</span>
    {#snippet status()}
      <form
        method="POST"
        action={`?/sweep${currentQuery ? `&${currentQuery}` : ""}`}
        use:enhance={() => {
          sweeping = true;
          return async ({ update }) => {
            try {
              await update();
            } finally {
              sweeping = false;
            }
          };
        }}
      >
        {#if selectedProject}
          <input type="hidden" name="projectId" value={selectedProject.id} />
        {/if}
        <Button type="submit" variant="primary" disabled={sweeping}>
          {sweeping ? "Sweeping signals…" : "Sweep signals"}
        </Button>
      </form>
    {/snippet}
  </PageHeader>

  {#if data.problem}
    <AlertBanner>{data.problem}</AlertBanner>
  {:else if data.focusId && data.selectedProjectSlug && requestedSelection.kind === "none"}
    <AlertBanner tone="status">
      Insight #{data.focusId} is outside the current results.
      <a class="underline" href={recurrenceHref(data.focusId, buildQuery({ project: null }))}>
        Look for it across all projects
      </a>
    </AlertBanner>
  {/if}

  {#if form && "problem" in form && form.problem}
    <AlertBanner>{form.problem}</AlertBanner>
  {:else if form && form.action === "sweep" && "summary" in form && form.summary}
    <AlertBanner tone="ok">
      Swept {form.summary.projectsScanned}
      {form.summary.projectsScanned === 1 ? "project" : "projects"}:
      {form.summary.created} new, {form.summary.updated} updated, {form.summary.skipped} skipped.
    </AlertBanner>
  {:else if handoffBanner}
    <AlertBanner tone="ok">
      Filed GitHub issue
      {#if handoffBanner.url}
        <a
          href={handoffBanner.url}
          target="_blank"
          rel="noopener noreferrer"
          class="font-mono underline underline-offset-2"
        >
          #{handoffBanner.number}
        </a>
      {:else}
        <span class="font-mono">#{handoffBanner.number}</span>
      {/if}
      and linked it for automatic Reflect tracking.
    </AlertBanner>
  {:else if form && form.action === "dismiss" && "insightId" in form && form.insightId}
    <AlertBanner tone="ok">
      Dismissed insight <code class="font-mono">#{form.insightId}</code>.
    </AlertBanner>
  {/if}

  <SurfaceCard as="section" padding="sm" class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <nav aria-label="Signal sources" class="flex flex-wrap items-center gap-1.5">
        {#each SIGNAL_FILTER_TABS as tab (tab.id)}
          {@const active = data.selectedSignal === tab.id}
          {@const count = data.tabCounts[tab.id]}
          <a
            href={hrefWith({ signal: tab.id })}
            aria-current={active ? "page" : undefined}
            class={[
              "inline-flex items-center gap-2 rounded-control border px-3 py-1.5 text-sm",
              "font-medium transition-colors",
              active
                ? "border-accent bg-accent/15 text-fg-primary"
                : [
                    "border-border-subtle bg-surface-subtle text-fg-secondary",
                    "hover:border-border-strong hover:text-fg-primary",
                  ],
            ]}
          >
            <span>{tab.label}</span>
            <span
              class={[
                "rounded-full px-1.5 py-0.5 font-mono text-xs",
                active ? "bg-accent/20 text-accent-hover" : "bg-surface-elevated text-fg-secondary",
              ]}
            >
              {count}
            </span>
          </a>
        {/each}
      </nav>

      <div class="flex flex-wrap items-center gap-3">
        {#if data.projects.length > 0}
          <div class="flex flex-wrap items-center gap-2">
            <label for="insights-project" class="text-xs font-medium text-fg-secondary">
              Project
            </label>
            <div class="min-w-36">
              <SelectField
                id="insights-project"
                name="project"
                size="sm"
                value={data.selectedProjectSlug ?? ""}
                class="bg-surface-elevated font-medium"
                onchange={(event) => {
                  const value = event.currentTarget.value;
                  void goto(hrefWith({ project: value || null })).catch((caught) => {
                    console.error("Insights navigation failed:", caught);
                  });
                }}
              >
                <option value="">All projects</option>
                {#each data.projects as project (project.id)}
                  <option value={project.slug}>{project.slug}</option>
                {/each}
              </SelectField>
            </div>
          </div>
        {/if}

        <a
          href={hrefWith({ dismissed: !data.showDismissed })}
          class="text-xs font-medium text-fg-secondary underline underline-offset-2
                 hover:text-fg-primary"
        >
          {data.showDismissed ? "Hide past insights" : "Show resolved, expired and dismissed"}
        </a>
      </div>
    </div>

    <div
      class="flex flex-wrap items-center justify-between gap-3 border-t border-border-subtle pt-3"
    >
      <nav aria-label="Stitch stages" class="flex flex-wrap items-center gap-1.5">
        {#each STAGE_FILTER_PILLS as pill (pill.id)}
          {@const active = data.selectedStage === pill.id}
          {@const count = data.stageCounts[pill.id]}
          <a
            href={hrefWith({ stage: pill.id })}
            aria-current={active ? "page" : undefined}
            class={[
              "inline-flex items-center gap-1.5 rounded-control border px-2.5 py-1 text-xs",
              "font-medium transition-colors",
              active
                ? "border-accent bg-accent/15 text-fg-primary"
                : [
                    "border-border-subtle bg-surface-subtle text-fg-secondary",
                    "hover:border-border-strong hover:text-fg-primary",
                  ],
            ]}
          >
            <span>{pill.label}</span>
            <span
              class={[
                "rounded-full px-1.5 py-0.5 font-mono text-[11px]",
                active ? "bg-accent/20 text-accent-hover" : "bg-surface-elevated text-fg-secondary",
              ]}
            >
              {count}
            </span>
          </a>
        {/each}
      </nav>

      <p class="hidden font-mono text-[11px] text-fg-muted sm:block">
        <kbd class="rounded border border-border-subtle bg-surface-subtle px-1 text-fg-secondary">
          j
        </kbd>/<kbd
          class="rounded border border-border-subtle bg-surface-subtle px-1 text-fg-secondary"
        >
          k
        </kbd>
        focus ·
        <kbd class="rounded border border-border-subtle bg-surface-subtle px-1 text-fg-secondary">
          f
        </kbd>
        file ·
        <kbd class="rounded border border-border-subtle bg-surface-subtle px-1 text-fg-secondary">
          d
        </kbd> dismiss
      </p>
    </div>
  </SurfaceCard>

  {#if data.insights.length > 0}
    <section aria-label="Ranked insights" class="space-y-4">
      {#each data.insights as insight (insight.id)}
        <InsightCard
          {insight}
          project={projectById.get(insight.projectId) ?? null}
          actionQuery={currentQuery}
          focused={effectiveSelection.kind !== "none" &&
            effectiveSelection.insightId === insight.id}
          dismissArmed={effectiveSelection.kind === "dismiss_armed" &&
            effectiveSelection.insightId === insight.id}
          onArmDismiss={() => {
            selection = armCardDismiss(insight);
          }}
          onCancelDismiss={() => {
            selection = cancelCardDismiss(effectiveSelection, insight.id);
          }}
        />
      {/each}
    </section>
  {:else}
    <SurfaceCard as="section" padding="lg" class="space-y-2 text-center">
      <p class="text-sm font-medium text-fg-primary">
        {#if data.selectedStage !== "all"}
          No {data.selectedSignal === "all" ? "" : `${activeTabLabel} `}insights in
          {activeStageLabel} stage.
        {:else if data.selectedSignal === "all"}
          No insights available yet.
        {:else}
          No {activeTabLabel} insights found.
        {/if}
      </p>
      <p class="text-xs text-fg-secondary">
        Run a signal sweep to synthesize recommendations from fuzzing, mutation testing, CI metrics,
        logs, and traces.
      </p>
    </SurfaceCard>
  {/if}
</div>
