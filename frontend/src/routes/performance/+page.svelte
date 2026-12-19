<script lang="ts">
  import { afterNavigate, goto, invalidate, replaceState } from "$app/navigation";
  import { navigating, page } from "$app/state";
  import PerformanceDashboard from "$lib/components/performance/PerformanceDashboard.svelte";
  import { AlertBanner, Button, SelectField } from "$lib/components/ui";
  import { resolveActiveCheck, windowOptions, type WindowDays } from "$lib/performance";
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

  function navigatePerformance(params: URLSearchParams): void {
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

  function selectWindow(days: WindowDays): void {
    if (projectControls === null) return;
    if (days === data.windowDays && data.state.kind === "ready") return;
    const params = new URLSearchParams();
    params.set("project", projectControls.selectedSlug);
    params.set("days", String(days));
    const check = activeCheck?.checkName ?? selectedCheckName;
    if (check !== null) params.set("check", check);
    navigatePerformance(params);
  }

  function selectCheck(checkName: string): void {
    if (readyPerformance === null) return;
    if (!readyPerformance.checkDurationSeries.some((item) => item.checkName === checkName)) return;
    if (selectedCheckName === checkName) return;
    localCheckSelection = checkName;
    const nextUrl = new URL(page.url.href);
    nextUrl.searchParams.set("check", checkName);
    try {
      replaceState(nextUrl, page.state);
    } catch (caught) {
      console.error("Failed to sync selected check to URL:", caught);
    }
  }

  async function retry(): Promise<void> {
    if (isPending) return;
    retrying = true;
    retryFailure = null;
    try {
      await invalidate("garimpo:performance");
    } catch (caught) {
      console.error("Retry performance load failed:", caught);
      const message =
        caught instanceof Error && caught.message.trim().length > 0
          ? caught.message.trim()
          : "Retry request failed.";
      retryFailure = { data, message };
    } finally {
      retrying = false;
    }
  }
</script>

<section class="space-y-8" aria-busy={isPending}>
  <div class="flex flex-wrap items-end justify-between gap-4">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight text-fg-primary">Performance</h1>
      <p class="mt-1 text-sm text-fg-secondary">
        CI latency, queue wait, machine utilisation, failure split, flaky checks, and tracked
        insights.
      </p>
    </div>

    <div class="flex flex-wrap items-center gap-3">
      <span
        role="status"
        aria-live="polite"
        class={isPending ? "font-mono text-xs text-fg-muted" : "sr-only"}
      >
        {isPending ? "Updating…" : ""}
      </span>

      {#if projectControls !== null}
        <label class="flex items-center gap-2 text-xs text-fg-secondary">
          <span class="font-mono uppercase tracking-wider text-fg-muted">project</span>
          <SelectField
            aria-label="Project"
            size="sm"
            class="w-auto font-mono"
            value={projectControls.selectedSlug}
            onchange={(event) => selectProject(event.currentTarget.value)}
          >
            {#each projectControls.projects as proj (proj.id)}
              <option value={proj.slug}>{proj.slug} ({proj.repository})</option>
            {/each}
          </SelectField>
        </label>

        <div class="inline-flex gap-1" role="group" aria-label="Time window">
          {#each windowOptions() as days (days)}
            <Button
              type="button"
              variant={data.windowDays === days ? "primary" : "secondary"}
              size="sm"
              onclick={() => selectWindow(days)}
              aria-pressed={data.windowDays === days}
              class="font-mono"
            >
              {days}d
            </Button>
          {/each}
        </div>
        {#if selectedProject}
          {@const { slug, id } = selectedProject}
          <a
            href={`/runs?project=${encodeURIComponent(/^\d+$/.test(slug) ? id : slug)}`}
            class="inline-flex items-center gap-1.5 rounded-control border border-border-default
                 bg-surface px-3 py-1.5 text-xs font-medium text-fg-primary transition-colors
                 hover:border-border-strong hover:text-accent"
          >
            <span>View runs</span>
            <span aria-hidden="true">→</span>
          </a>
        {/if}

        <a
          href="/projects"
          class="inline-flex items-center rounded-control border border-border-default bg-surface
                 px-3 py-1.5 text-xs font-medium text-fg-secondary transition-colors
                 hover:border-border-strong hover:text-fg-primary"
        >
          Projects
        </a>
      {/if}
    </div>
  </div>

  {#if projectControls?.unknownRequestedSlug}
    <AlertBanner tone="warning" role="status" class="text-xs">
      Project '{projectControls.unknownRequestedSlug}' not found. Showing
      <span class="font-mono font-semibold">{projectControls.selectedSlug}</span> instead.
    </AlertBanner>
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
    <p class="text-sm text-fg-secondary">
      No projects registered yet. Once a project has runs, CI performance trends will appear here.
      <a
        href="/projects"
        class="ml-1 text-accent underline underline-offset-4 hover:text-accent-hover"
      >
        Manage projects
      </a>
    </p>
  {:else}
    <PerformanceDashboard
      performance={data.state.performance}
      {activeCheck}
      {isPending}
      onSelectCheck={selectCheck}
    />
  {/if}
</section>
