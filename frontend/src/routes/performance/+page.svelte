<script lang="ts">
  import { goto } from "$app/navigation";
  import FailureCauseChart from "$lib/components/performance/FailureCauseChart.svelte";
  import DashboardHost, {
    type PerformanceDashboardHostState,
  } from "$lib/components/performance/PerformanceDashboardHost.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import PageHeader from "$lib/components/ui/PageHeader.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { writeFailureTrendFilter, type FailureTrendFilter } from "$lib/failures";
  import { assertNever } from "$lib/invariant";
  import {
    PERFORMANCE_DEPENDENCY,
    type PerformancePageState,
    type WindowDays,
  } from "$lib/performance";
  import { formatPerformanceShareSummary } from "$lib/share-summary";
  import type { Snippet } from "svelte";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  const projectControls = $derived(
    data.state.kind === "ready" || data.state.kind === "performance_error" ? data.state : null,
  );

  const selectedProject = $derived(
    projectControls?.projects.find((project) => project.slug === projectControls?.selectedSlug),
  );

  const shareablePerformance = $derived.by(() => {
    if (data.state.kind !== "ready") {
      return null;
    }
    const { project, summary } = data.state.performance;
    const text = formatPerformanceShareSummary({
      project,
      windowDays: data.windowDays,
      totalRuns: summary.totalRuns,
      runP50Seconds: summary.runP50Seconds,
      runP95Seconds: summary.runP95Seconds,
      queueWaitP50Seconds: summary.queueWaitP50Seconds,
    });
    return text === null ? null : { repository: project.repository, summary: text };
  });

  function toHostState(
    pageState: PerformancePageState,
    emptyContent: Snippet,
  ): PerformanceDashboardHostState {
    switch (pageState.kind) {
      case "ready":
        return {
          kind: "ready",
          performance: pageState.performance,
          selectedCheck: pageState.selectedCheck,
        };
      case "performance_error":
        return {
          kind: "error",
          problem: pageState.problem,
          selectedCheck: pageState.selectedCheck,
        };
      case "projects_error":
        return {
          kind: "error",
          problem: pageState.problem,
          selectedCheck: null,
        };
      case "empty":
        return {
          kind: "empty",
          content: emptyContent,
        };
      default:
        return assertNever(pageState, "PerformancePageState");
    }
  }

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

  function currentParams(
    selectedSlug: string,
    days: WindowDays,
    activeCheckName: string | null,
  ): URLSearchParams {
    const params = new URLSearchParams();
    params.set("project", selectedSlug);
    params.set("days", String(days));
    if (activeCheckName !== null) params.set("check", activeCheckName);
    return params;
  }

  function selectWindow(days: WindowDays, activeCheckName: string | null): void {
    if (projectControls === null) return;
    if (days === data.windowDays && data.state.kind === "ready") return;
    navigatePerformance(currentParams(projectControls.selectedSlug, days, activeCheckName));
  }

  function filterFailures(filter: FailureTrendFilter, activeCheckName: string | null): void {
    if (projectControls === null) return;
    navigatePerformance(
      currentParams(projectControls.selectedSlug, data.windowDays, activeCheckName),
      filter,
    );
  }
</script>

{#snippet emptyState()}
  <SurfaceCard as="section" padding="lg" class="flex flex-wrap items-center justify-between gap-4">
    <div class="space-y-1">
      <p class="text-sm font-medium text-fg-primary">No projects registered yet.</p>
      <p class="text-xs text-fg-secondary">
        Once a project has runs, CI performance trends will appear here.
      </p>
    </div>
    <Button href="/projects" variant="secondary" size="sm">Manage projects</Button>
  </SurfaceCard>
{/snippet}

<DashboardHost
  dependency={PERFORMANCE_DEPENDENCY}
  dataToken={data}
  windowDays={data.windowDays}
  state={toHostState(data.state, emptyState)}
  onSelectWindow={selectWindow}
>
  {#snippet header({ statusIndicator, windowButtons })}
    <PageHeader title="Performance">
      CI latency, queue wait, machine utilisation, failure split, flaky checks, and tracked
      insights.
      {#snippet status()}
        <div class="flex flex-wrap items-center gap-3">
          {@render statusIndicator()}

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

            {@render windowButtons()}

            {#if shareablePerformance}
              <CopyButton
                value={shareablePerformance.summary}
                label="Copy shareable summary"
                ariaLabels={{
                  idle: `Copy shareable summary for ${shareablePerformance.repository} performance`,
                  copied:
                    `Copied shareable summary for ${shareablePerformance.repository} ` +
                    "performance",
                  failed:
                    "Copy failed for shareable summary for " +
                    `${shareablePerformance.repository} performance`,
                }}
                statusMessage="Copied shareable summary"
                variant="secondary"
                size="sm"
              />
            {/if}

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
  {/snippet}

  {#snippet beforeDashboard({ activeCheckName })}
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
        onFilter={(filter) => filterFailures(filter, activeCheckName)}
      />
    {/if}
  {/snippet}
</DashboardHost>
