<script lang="ts">
  import { afterNavigate, goto, invalidate, replaceState } from "$app/navigation";
  import { navigating, page } from "$app/state";
  import FailureCauseChart from "$lib/components/performance/FailureCauseChart.svelte";
  import PerformanceDashboard from "$lib/components/performance/PerformanceDashboard.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import PageHeader from "$lib/components/ui/PageHeader.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { writeFailureTrendFilter, type FailureTrendFilter } from "$lib/failures";
  import {
    PERFORMANCE_DEPENDENCY,
    resolveActiveCheck,
    runRetryInvalidation,
    syncSelectedCheckQuery,
    windowOptions,
    type WindowDays,
  } from "$lib/performance";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  const projectControls = $derived(
    data.state.kind === "ready" || data.state.kind === "performance_error" ? data.state : null,
  );
  const readyPerformance = $derived(data.state.kind === "ready" ? data.state.performance : null);

  let localCheckSelection = $state<string | null>(null);
  let retryFailure = $state.raw<{ data: PageData; message: string } | null>(null);

  afterNavigate(() => {
    localCheckSelection = null;
    retryFailure = null;
  });

  const serverSelectedCheck = $derived(projectControls?.selectedCheck ?? null);
  const selectedCheckName = $derived(localCheckSelection ?? serverSelectedCheck);
  const activeCheck = $derived(
    readyPerformance
      ? resolveActiveCheck(readyPerformance.checkDurationSeries, selectedCheckName)
      : null,
  );

  const selectedProject = $derived(
    projectControls?.projects.find((project) => project.slug === projectControls?.selectedSlug),
  );

  let retrying = $state(false);
  const isPending = $derived(navigating.to?.route.id === "/performance" || retrying);

  function navigatePerformance(params: URLSearchParams, filter?: FailureTrendFilter): void {
    const failures = filter ?? data.failures;
    if (failures !== undefined) writeFailureTrendFilter(params, failures);
    void goto(`/performance?${params.toString()}`).catch((caught) => {
      console.error("Performance navigation failed:", caught);
    });
  }

  function selectProject(slug: string): void {
    if (projectControls === null) return;
    if (!projectControls.projects.some((project) => project.slug === slug)) return;
    const params = new URLSearchParams();
    params.set("project", slug);
    params.set("days", String(data.windowDays));
    navigatePerformance(params);
  }

  function currentParams(selectedSlug: string, days: WindowDays): URLSearchParams {
    const params = new URLSearchParams();
    params.set("project", selectedSlug);
    params.set("days", String(days));
    const check = activeCheck?.checkName ?? selectedCheckName;
    if (check !== null) params.set("check", check);
    return params;
  }

  function selectWindow(days: WindowDays): void {
    if (projectControls === null) return;
    if (days === data.windowDays && data.state.kind === "ready") return;
    navigatePerformance(currentParams(projectControls.selectedSlug, days));
  }

  function filterFailures(filter: FailureTrendFilter): void {
    if (projectControls === null) return;
    navigatePerformance(currentParams(projectControls.selectedSlug, data.windowDays), filter);
  }

  function selectCheck(checkName: string): void {
    if (readyPerformance === null) return;
    syncSelectedCheckQuery({
      checkName,
      checkDurationSeries: readyPerformance.checkDurationSeries,
      selectedCheckName,
      currentUrl: page.url,
      pageState: page.state,
      onSelect: (nextCheck) => {
        localCheckSelection = nextCheck;
      },
      replaceState,
    });
  }

  async function retry(): Promise<void> {
    const attemptData = data;
    await runRetryInvalidation({
      isPending,
      dependency: PERFORMANCE_DEPENDENCY,
      invalidate,
      setRetrying: (value) => {
        retrying = value;
      },
      clearFailure: () => {
        retryFailure = null;
      },
      onFailure: (message) => {
        if (data === attemptData) {
          retryFailure = { data: attemptData, message };
        }
      },
    });
  }
</script>

<section class="space-y-8" aria-busy={isPending}>
  <PageHeader title="Performance">
    CI latency, queue wait, machine utilisation, failure split, flaky checks, and tracked insights.
    {#snippet status()}
      <div class="flex flex-wrap items-center gap-3">
        <span
          role="status"
          aria-live="polite"
          class={isPending ? "font-mono text-xs text-fg-muted" : "sr-only"}
        >
          {isPending ? "Updating…" : ""}
        </span>

        {#if projectControls !== null}
          <label class="flex min-w-0 max-w-full items-center gap-2 text-xs text-fg-secondary">
            <span class="font-mono uppercase tracking-wider text-fg-muted">project</span>
            <SelectInput
              aria-label="Project"
              size="sm"
              class="min-w-0 w-auto"
              value={projectControls.selectedSlug}
              onchange={(event) => selectProject(event.currentTarget.value)}
            >
              {#each projectControls.projects as proj (proj.id)}
                <option value={proj.slug}>{proj.slug} ({proj.repository})</option>
              {/each}
            </SelectInput>
          </label>

          <div class="inline-flex gap-1" role="group" aria-label="Time window">
            {#each windowOptions() as days (days)}
              <Button
                type="button"
                variant="secondary"
                size="sm"
                onclick={() => selectWindow(days)}
                aria-pressed={data.windowDays === days}
                class="font-mono aria-pressed:border-fg-primary aria-pressed:bg-surface-elevated
                       aria-pressed:font-semibold"
              >
                {days}d
              </Button>
            {/each}
          </div>

          {#if selectedProject}
            {@const { slug, id } = selectedProject}
            <Button
              href={`/runs?project=${encodeURIComponent(/^\d+$/.test(slug) ? id : slug)}`}
              variant="secondary"
              size="sm"
              class="gap-1.5"
            >
              <span>View runs</span>
              <span aria-hidden="true">→</span>
            </Button>
          {/if}

          <Button href="/projects" variant="secondary" size="sm">Projects</Button>
        {/if}
      </div>
    {/snippet}
  </PageHeader>

  {#if projectControls?.unknownRequestedSlug}
    <AlertBanner tone="warning" role="status" class="text-xs">
      Project '{projectControls.unknownRequestedSlug}' not found. Showing
      <span class="font-mono font-semibold">{projectControls.selectedSlug}</span> instead.
    </AlertBanner>
  {/if}

  {#if data.failures !== undefined && projectControls !== null}
    <FailureCauseChart
      trend={data.failures}
      projectSlug={projectControls.selectedSlug}
      onFilter={filterFailures}
    />
  {/if}

  {#if data.state.kind === "projects_error" || data.state.kind === "performance_error"}
    {@const activeProblem =
      retryFailure !== null && retryFailure.data === data
        ? retryFailure.message
        : data.state.problem}
    <AlertBanner tone="error">
      Could not load performance data: {activeProblem}
      {#snippet action()}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          onclick={retry}
          aria-disabled={isPending}
          class="aria-disabled:cursor-wait aria-disabled:opacity-70"
        >
          {retrying ? "Retrying…" : "Retry"}
        </Button>
      {/snippet}
    </AlertBanner>
  {:else if data.state.kind === "empty"}
    <SurfaceCard
      as="section"
      padding="lg"
      class="flex flex-wrap items-center justify-between gap-4"
    >
      <div class="space-y-1">
        <p class="text-sm font-medium text-fg-primary">No projects registered yet.</p>
        <p class="text-xs text-fg-secondary">
          Once a project has runs, CI performance trends will appear here.
        </p>
      </div>
      <Button href="/projects" variant="secondary" size="sm">Manage projects</Button>
    </SurfaceCard>
  {:else}
    <PerformanceDashboard
      performance={data.state.performance}
      {activeCheck}
      {isPending}
      onSelectCheck={selectCheck}
    />
  {/if}
</section>
