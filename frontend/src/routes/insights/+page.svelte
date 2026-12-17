<script lang="ts">
  import { enhance } from "$app/forms";
  import InsightCard from "$lib/components/insights/InsightCard.svelte";
  import { AlertBanner, Button, PageHeader, SurfaceCard } from "$lib/components/ui";
  import {
    safeEvidenceHref,
    SIGNAL_FILTER_TABS,
    type InsightsProjectOption,
    type SignalFilterId,
  } from "$lib/insights";
  import type { PageProps } from "./$types";

  let { data, form }: PageProps = $props();
  let sweeping = $state(false);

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
    dismissed?: boolean;
  }): string {
    const params = new URLSearchParams();
    const project = overrides.project !== undefined ? overrides.project : data.selectedProjectSlug;
    const signal = overrides.signal !== undefined ? overrides.signal : data.selectedSignal;
    const dismissed = overrides.dismissed !== undefined ? overrides.dismissed : data.showDismissed;
    if (project) params.set("project", project);
    if (signal && signal !== "all") params.set("signal", signal);
    if (dismissed) params.set("dismissed", "1");
    return params.toString();
  }

  function hrefWith(overrides: {
    project?: string | null;
    signal?: SignalFilterId;
    dismissed?: boolean;
  }): string {
    const query = buildQuery(overrides);
    return query.length > 0 ? `/insights?${query}` : "/insights";
  }

  const currentQuery = $derived(buildQuery({}));
  const activeTabLabel = $derived(
    SIGNAL_FILTER_TABS.find((t) => t.id === data.selectedSignal)?.label ?? data.selectedSignal,
  );
  const handoffBanner = $derived(
    form && form.action === "handoff" && "githubIssueNumber" in form && form.githubIssueNumber
      ? { number: form.githubIssueNumber, url: safeEvidenceHref(form.issueUrl) }
      : null,
  );
</script>

<div class="space-y-6">
  <PageHeader title="Insights">
    {#snippet eyebrow()}
      <span class="font-mono text-xs font-medium uppercase tracking-widest text-accent">
        Stitch Loop · Suggest → Options → Hand-off → Reflect
      </span>
    {/snippet}
    Ranked recommendations from fuzzing, mutation, metrics, logs, and traces.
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
          <form method="GET" action="/insights" class="flex flex-wrap items-center gap-2">
            {#if data.selectedSignal !== "all"}
              <input type="hidden" name="signal" value={data.selectedSignal} />
            {/if}
            {#if data.showDismissed}
              <input type="hidden" name="dismissed" value="1" />
            {/if}
            <label for="insights-project" class="text-xs font-medium text-fg-secondary">
              Project
            </label>
            <select
              id="insights-project"
              name="project"
              value={data.selectedProjectSlug ?? ""}
              class="rounded-control border border-border-default bg-surface-elevated px-3 py-1.5
                     text-xs font-medium text-fg-primary"
            >
              <option value="">All projects</option>
              {#each data.projects as project (project.id)}
                <option value={project.slug}>{project.slug}</option>
              {/each}
            </select>
            <Button type="submit" variant="secondary" size="sm">Apply</Button>
          </form>
        {/if}

        <a
          href={hrefWith({ dismissed: !data.showDismissed })}
          class="text-xs font-medium text-fg-secondary underline underline-offset-2
                 hover:text-fg-primary"
        >
          {data.showDismissed ? "Hide dismissed" : "Show dismissed"}
        </a>
      </div>
    </div>
  </SurfaceCard>

  {#if data.insights.length > 0}
    <section aria-label="Ranked insights" class="space-y-4">
      {#each data.insights as insight (insight.id)}
        <InsightCard
          {insight}
          project={projectById.get(insight.projectId) ?? null}
          actionQuery={currentQuery}
        />
      {/each}
    </section>
  {:else}
    <SurfaceCard as="section" padding="lg" class="space-y-2 text-center">
      <p class="text-sm font-medium text-fg-primary">
        {data.selectedSignal === "all"
          ? "No insights available yet."
          : `No ${activeTabLabel} insights found.`}
      </p>
      <p class="text-xs text-fg-secondary">
        Run a signal sweep to synthesize recommendations from fuzzing, mutation testing, CI metrics,
        logs, and traces.
      </p>
    </SurfaceCard>
  {/if}
</div>
