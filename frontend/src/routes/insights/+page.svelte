<script lang="ts">
  import { tick, untrack } from "svelte";
  import { enhance } from "$app/forms";
  import { afterNavigate, goto } from "$app/navigation";
  import InsightCard from "$lib/components/insights/InsightCard.svelte";
  import { AlertBanner, Button, PageHeader, SelectInput, SurfaceCard } from "$lib/components/ui";
  import {
    armCard,
    cancelCardConfirmation,
    canTakeAction,
    formatSelectionAnnouncement,
    initialCardSelection,
    parseStageFilter,
    reconcileCardSelection,
    recurrenceHref,
    safeEvidenceHref,
    selectCard,
    SIGNAL_FILTER_TABS,
    STAGE_FILTER_PILLS,
    stepCardSelection,
    insightStage,
    type CardAction,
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
  let selectedOptionsByInsight = $state<Record<string, number | undefined>>({});
  const effectiveSelection = $derived(reconcileCardSelection(selection, data.insights));

  const projectById = $derived(
    new Map<string, InsightsProjectOption>(data.projects.map((project) => [project.id, project])),
  );
  const selectedProject = $derived(
    data.selectedProjectSlug !== null
      ? (data.projects.find((project) => project.slug === data.selectedProjectSlug) ?? null)
      : null,
  );
  const liveAnnouncement = $derived(
    formatSelectionAnnouncement(
      effectiveSelection,
      data.insights,
      projectById,
      effectiveSelection.kind !== "none"
        ? selectedOptionsByInsight[effectiveSelection.insightId]
        : undefined,
    ),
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

  function navigateTo(href: string) {
    void goto(href).catch((caught) => {
      console.error("Insights navigation failed:", caught);
    });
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
      const navigated = filterKey !== lastFilterKey;
      const focusAvailable = selection.kind === "none" && requested.kind === "focused";
      if (navigated || focusAvailable) {
        selection = requested;
        if (!navigated && requested.kind === "focused") {
          void tick().then(() => focusCardElement(requested.insightId));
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

  afterNavigate(() => {
    if (requestedSelection.kind === "focused") {
      focusCardElement(requestedSelection.insightId);
    }
  });

  function isEditableTarget(target: EventTarget | null): boolean {
    if (!(target instanceof Element)) return false;
    if (
      target instanceof HTMLInputElement &&
      (target.type === "radio" || target.type === "checkbox")
    ) {
      return false;
    }
    const tag = target.tagName;
    if (tag === "INPUT" || tag === "SELECT" || tag === "TEXTAREA") return true;
    if (target instanceof HTMLElement && target.isContentEditable) return true;
    return (
      target.closest(
        '[contenteditable=""], [contenteditable="true"], [contenteditable="plaintext-only"]',
      ) !== null
    );
  }

  function focusCardElement(insightId: string) {
    const card = document.getElementById(`insight-card-${insightId}`);
    if (!(card instanceof HTMLElement)) return;
    card.scrollIntoView({ block: "nearest" });
    card.focus({ preventScroll: true });
  }

  function focusedCardId(target: EventTarget | null): string | null {
    if (!(target instanceof Element)) return null;
    const card = target.closest('[id^="insight-card-"]');
    return card !== null ? card.id.slice("insight-card-".length) : null;
  }

  function submitCardAction(insightId: string, action: CardAction) {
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

    if (event.key === "Escape" && effectiveSelection.kind === "armed") {
      event.preventDefault();
      const insightId = effectiveSelection.insightId;
      selection = cancelCardConfirmation(effectiveSelection);
      void tick().then(() => focusCardElement(insightId));
      return;
    }

    if (isEditableTarget(event.target)) return;
    if (data.insights.length === 0) return;

    const targetId = focusedCardId(event.target);
    const current =
      targetId !== null ? selectCard(effectiveSelection, targetId) : effectiveSelection;

    if (event.key === "j" || event.key === "k") {
      event.preventDefault();
      const next = stepCardSelection(current, data.insights, event.key === "j" ? "next" : "prev");
      if (next !== selection) {
        selection = next;
      }
      if (next.kind !== "none") {
        void tick().then(() => focusCardElement(next.insightId));
      }
      return;
    }

    if (event.repeat || current.kind === "none") return;
    const action = event.key === "f" ? "handoff" : event.key === "d" ? "dismiss" : null;
    if (action === null) return;
    const insight = data.insights.find((item) => item.id === current.insightId);
    if (!insight || !canTakeAction(action, insightStage(insight))) return;

    event.preventDefault();
    if (current.kind === "armed" && current.action === action) {
      submitCardAction(insight.id, action);
      return;
    }
    selection = armCard(insight, action);
    void tick().then(() => focusCardElement(insight.id));
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="space-y-6">
  <div class="sr-only" role="status" aria-live="polite" aria-atomic="true">
    {liveAnnouncement}
  </div>

  <PageHeader title="Insights">
    {#snippet eyebrow()}
      <span class="font-mono text-xs font-medium uppercase tracking-widest text-accent">
        CI Triage · Review, choose a fix, and track impact
      </span>
    {/snippet}
    CI suggestions are ranked by estimated minutes lost per week.
    <span>Estimates can overlap across cards.</span>
    What to do first is in
    <a
      class="text-accent underline underline-offset-2 hover:text-accent-hover"
      href="/inbox?kind=insight">the inbox</a
    >.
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
      Checked {form.summary.projectsScanned}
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
      and linked it for automatic impact tracking.
    </AlertBanner>
  {:else if form && form.action === "dismiss" && "insightId" in form && form.insightId}
    <AlertBanner tone="ok">
      Dismissed insight <code class="font-mono">#{form.insightId}</code>.
    </AlertBanner>
  {/if}

  <SurfaceCard as="section" padding="sm" class="space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <nav
        aria-label="Signal sources"
        class="inline-flex flex-wrap items-center gap-0.5 rounded-control border
               border-border-default bg-canvas p-1"
      >
        {#each SIGNAL_FILTER_TABS as tab (tab.id)}
          {@const active = data.selectedSignal === tab.id}
          {@const count = data.tabCounts[tab.id]}
          <a
            href={hrefWith({ signal: tab.id })}
            aria-current={active ? "page" : undefined}
            class={[
              "inline-flex items-center gap-1.5 rounded-sm border px-2.5 py-1 text-xs",
              "font-medium transition-colors",
              active
                ? "border-accent/40 bg-accent/15 text-accent-hover"
                : [
                    "border-transparent text-fg-secondary",
                    "hover:bg-surface-elevated hover:text-fg-primary",
                  ],
            ]}
          >
            <span>{tab.label}</span>
            <span class={["font-mono text-[11px]", active ? "text-accent-hover" : "text-fg-muted"]}>
              {count}
            </span>
          </a>
        {/each}
      </nav>

      <div class="flex flex-wrap items-center gap-2.5">
        <div class="flex items-center gap-2">
          <label for="insights-stage" class="text-xs font-medium text-fg-secondary">Stage</label>
          <div class="min-w-36">
            <SelectInput
              id="insights-stage"
              name="stage"
              aria-label="Insight stages"
              size="sm"
              value={data.selectedStage}
              class="bg-surface-elevated font-medium"
              onchange={(event) => {
                navigateTo(hrefWith({ stage: parseStageFilter(event.currentTarget.value) }));
              }}
            >
              {#each STAGE_FILTER_PILLS as pill (pill.id)}
                <option value={pill.id}>{pill.label} ({data.stageCounts[pill.id]})</option>
              {/each}
            </SelectInput>
          </div>
        </div>

        {#if data.projects.length > 0}
          <div class="flex items-center gap-2">
            <label for="insights-project" class="text-xs font-medium text-fg-secondary">
              Project
            </label>
            <div class="min-w-36">
              <SelectInput
                id="insights-project"
                name="project"
                size="sm"
                value={data.selectedProjectSlug ?? ""}
                class="bg-surface-elevated font-medium"
                onchange={(event) => {
                  navigateTo(hrefWith({ project: event.currentTarget.value || null }));
                }}
              >
                <option value="">All projects</option>
                {#each data.projects as project (project.id)}
                  <option value={project.slug}>{project.slug}</option>
                {/each}
              </SelectInput>
            </div>
          </div>
        {/if}

        <Button
          type="button"
          variant={data.showDismissed ? "warning" : "secondary"}
          size="sm"
          aria-pressed={data.showDismissed}
          class="gap-2 rounded-full"
          onclick={() => navigateTo(hrefWith({ dismissed: !data.showDismissed }))}
        >
          <span
            aria-hidden="true"
            class={[
              "h-2 w-2 rounded-full border",
              data.showDismissed
                ? "border-accent bg-accent"
                : "border-border-strong bg-surface-elevated",
            ]}
          ></span>
          <span>Include past insights</span>
        </Button>
      </div>
    </div>

    <div
      class="flex flex-wrap items-center justify-between gap-3 border-t border-border-subtle pt-3"
    >
      <p class="font-mono text-[11px] text-fg-muted">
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
        confirm file ·
        <kbd class="rounded border border-border-subtle bg-surface-subtle px-1 text-fg-secondary">
          d
        </kbd>
        confirm dismiss ·
        <kbd class="rounded border border-border-subtle bg-surface-subtle px-1 text-fg-secondary">
          Esc
        </kbd>
        cancel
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
          bind:selectedOptionIndex={selectedOptionsByInsight[insight.id]}
          armedAction={effectiveSelection.kind === "armed" &&
          effectiveSelection.insightId === insight.id
            ? effectiveSelection.action
            : null}
          onArm={(action) => {
            selection = armCard(insight, action);
          }}
          onCancel={(action, restoreFocus) => {
            selection = cancelCardConfirmation(effectiveSelection, {
              insightId: insight.id,
              action,
            });
            if (restoreFocus) {
              void tick().then(() => focusCardElement(insight.id));
            }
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
