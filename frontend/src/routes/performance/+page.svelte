<script lang="ts">
  import { afterNavigate, goto, invalidate, replaceState } from "$app/navigation";
  import { navigating, page } from "$app/state";
  import PerformanceDashboard from "$lib/components/performance/PerformanceDashboard.svelte";
  import { resolveActiveCheck, windowOptions, type WindowDays } from "$lib/performance";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  const projectControls = $derived(
    data.state.kind === "ready" || data.state.kind === "performance_error" ? data.state : null,
  );
  const readyPerformance = $derived(data.state.kind === "ready" ? data.state.performance : null);

  let localCheckSelection = $state.raw<{ data: PageData; checkName: string } | null>(null);
  let retryFailure = $state.raw<{ data: PageData; message: string } | null>(null);

  afterNavigate(() => {
    localCheckSelection = null;
    retryFailure = null;
  });

  const serverSelectedCheck = $derived(projectControls?.selectedCheck ?? null);
  const selectedCheckName = $derived(
    localCheckSelection !== null && localCheckSelection.data === data
      ? localCheckSelection.checkName
      : serverSelectedCheck,
  );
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
    localCheckSelection = { data, checkName };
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
          <select
            aria-label="Project"
            class="rounded-control border border-border-default bg-surface px-3 py-1.5 font-mono
                   text-xs text-fg-primary transition-[border-color] focus:border-accent"
            value={projectControls.selectedSlug}
            onchange={(event) => selectProject(event.currentTarget.value)}
          >
            {#each projectControls.projects as proj (proj.id)}
              <option value={proj.slug}>{proj.slug} ({proj.repository})</option>
            {/each}
          </select>
        </label>

        <div
          class="inline-flex rounded-control border border-border-default bg-surface p-0.5
                 font-mono text-xs"
          role="group"
          aria-label="Time window"
        >
          {#each windowOptions() as days (days)}
            <button
              type="button"
              onclick={() => selectWindow(days)}
              aria-pressed={data.windowDays === days}
              class={`rounded px-2.5 py-1 transition-colors ${
                data.windowDays === days
                  ? "bg-accent text-canvas font-semibold"
                  : "text-fg-secondary hover:text-fg-primary"
              }`}
            >
              {days}d
            </button>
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
    <div
      role="status"
      class="flex items-center gap-2.5 rounded-control border border-accent/30 bg-accent/10 px-3.5
             py-2 text-xs text-accent"
    >
      <svg
        class="h-4 w-4 shrink-0"
        viewBox="0 0 16 16"
        fill="none"
        stroke="currentColor"
        stroke-width="1.6"
        aria-hidden="true"
      >
        <circle cx="8" cy="8" r="6.5" />
        <path d="M8 7v4M8 5h.01" stroke-linecap="round" />
      </svg>
      <span>
        Project '{projectControls.unknownRequestedSlug}' not found. Showing
        <span class="font-mono font-semibold">{projectControls.selectedSlug}</span> instead.
      </span>
    </div>
  {/if}

  {#if data.state.kind === "projects_error" || data.state.kind === "performance_error"}
    {@const activeProblem =
      retryFailure !== null && retryFailure.data === data
        ? retryFailure.message
        : data.state.problem}
    <div
      role="alert"
      class="flex flex-col gap-3 rounded-card border border-status-error-border
             bg-status-error-bg px-5 py-3.5 sm:flex-row sm:items-center sm:justify-between"
    >
      <p class="text-sm text-status-error-text">
        Could not load performance data: {activeProblem}
      </p>
      <button
        type="button"
        onclick={retry}
        aria-disabled={isPending}
        class="shrink-0 self-start rounded-control border border-border-default bg-surface-elevated
               px-3 py-1.5 text-xs font-medium text-fg-primary transition-colors
               hover:border-border-strong hover:bg-surface aria-disabled:cursor-wait
               aria-disabled:opacity-70 sm:self-auto"
      >
        {retrying ? "Retrying…" : "Retry"}
      </button>
    </div>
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
