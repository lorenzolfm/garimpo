<script lang="ts">
  import { goto, invalidate } from "$app/navigation";
  import {
    AlertBanner,
    Button,
    DataTable,
    LiveRefreshControl,
    PageHeader,
    StatusBadge,
    SurfaceCard,
    type DataTableColumns,
  } from "$lib/components/ui";
  import { runStateLabel, runTriggerLabel } from "$lib/labels";
  import {
    RUNS_SHOW_STEP,
    RUN_STATES,
    formatDuration,
    formatTime,
    isTerminalRun,
    parseRunStateFilter,
    shortSha,
    stateTone,
    type RunStateFilter,
  } from "$lib/runs";
  import type { PageData } from "./$types";

  const REFRESH_MS = 5_000;
  const SHADOW_MODE_HINT =
    "Shadow mode: posts neutral GitHub checks immediately and yields worker priority to gating " +
    "projects.";

  const runColumns: DataTableColumns = [
    { label: "run" },
    { label: "state" },
    { label: "project" },
    { label: "ref" },
    { label: "commit" },
    { label: "trigger" },
    { label: "created" },
    { label: "took" },
  ];

  let { data }: { data: PageData } = $props();

  let now = $state(new Date());
  let paused = $state(false);
  let refreshing = false;
  let loadingOlder = $state(false);
  let loadOlderError = $state<string | null>(null);
  let filterError = $state<string | null>(null);
  let projectSelect = $state<HTMLSelectElement | undefined>(undefined);
  let stateSelect = $state<HTMLSelectElement | undefined>(undefined);
  let sentinel: HTMLElement | undefined = $state();

  const visibleRuns = $derived(
    data.filters.state === null
      ? data.runs
      : data.runs.filter((run) => run.state === data.filters.state),
  );
  const projectFilter = $derived(data.filters.projectId ?? data.unknownProjectSlug ?? null);
  const hasActiveFilters = $derived(projectFilter !== null || data.filters.state !== null);
  const hasUnknownProjectFilter = $derived(
    data.filters.projectId !== null &&
      !data.projects.some((project) => project.id === data.filters.projectId),
  );
  const activeProjectSlug = $derived(
    data.filters.projectId !== null
      ? (data.projectSummaries[data.filters.projectId]?.slug ?? null)
      : null,
  );

  function runsUrl(next: {
    projectId?: string | null;
    state?: RunStateFilter | null;
    show?: number;
  }): string {
    const params = new URLSearchParams();
    const projectId = "projectId" in next ? (next.projectId ?? null) : projectFilter;
    const state = "state" in next ? (next.state ?? null) : data.filters.state;
    if (projectId !== null) {
      params.set("project", projectId);
    }
    if (state !== null) {
      params.set("state", state);
    }
    if (next.show !== undefined) {
      params.set("show", String(next.show));
    }
    const query = params.toString();
    return query === "" ? "/runs" : `/runs?${query}`;
  }

  async function applyFilters(next: { projectId?: string | null; state?: RunStateFilter | null }) {
    loadOlderError = null;
    filterError = null;
    const keepShow = !("projectId" in next) && data.show !== RUNS_SHOW_STEP;
    try {
      await goto(runsUrl({ ...next, show: keepShow ? data.show : undefined }), {
        reset: false,
      });
    } catch (caught) {
      console.error("Filtering runs failed:", caught);
      filterError = "Could not apply filters. Try again.";
      if (projectSelect !== undefined) {
        projectSelect.value = projectFilter ?? "";
      }
      if (stateSelect !== undefined) {
        stateSelect.value = data.filters.state ?? "";
      }
    }
  }

  async function loadOlder() {
    if (loadingOlder || data.paging?.state !== "more") {
      return;
    }
    const nextShow = data.paging.nextShow;
    loadingOlder = true;
    loadOlderError = null;
    filterError = null;
    try {
      await goto(runsUrl({ show: nextShow }), {
        reset: false,
        replace: true,
      });
    } catch (caught) {
      console.error("Loading older runs failed:", caught);
      loadOlderError = "Could not load older runs. Try again.";
    } finally {
      loadingOlder = false;
    }
  }

  $effect(() => {
    void data.show;
    if (
      sentinel === undefined ||
      data.paging?.state !== "more" ||
      data.filters.state !== null ||
      loadOlderError !== null
    ) {
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          void loadOlder();
        }
      },
      { rootMargin: "400px" },
    );
    observer.observe(sentinel);
    return () => observer.disconnect();
  });

  async function refresh() {
    if (refreshing || loadingOlder) {
      return;
    }
    now = new Date();
    refreshing = true;
    try {
      await invalidate("garimpo:runs");
    } catch (caught) {
      console.error("Refreshing runs failed:", caught);
    } finally {
      refreshing = false;
    }
  }

  function togglePause() {
    paused = !paused;
    if (!paused) {
      now = new Date();
      void refresh();
    }
  }

  $effect(() => {
    if (paused) {
      return;
    }
    const timer = setInterval(() => {
      now = new Date();
      if (data.runs.some((run) => !isTerminalRun(run.state))) {
        void refresh();
      }
    }, REFRESH_MS);
    return () => clearInterval(timer);
  });
</script>

<div class="space-y-6">
  <PageHeader title="Runs">
    {#if data.unknownProjectSlug}
      No matching project.
    {:else if activeProjectSlug}
      Every run for
      <span class="font-mono text-fg-primary">{activeProjectSlug}</span>, newest first. Older runs
      load as you scroll.
    {:else}
      Every run, newest first. Older runs load as you scroll.
    {/if}
    {#snippet status()}
      <div class="flex flex-wrap items-center gap-3">
        <LiveRefreshControl {paused} onToggle={togglePause} onRefresh={() => void refresh()} />
        {#if activeProjectSlug}
          <Button
            href={`/performance?project=${encodeURIComponent(activeProjectSlug)}`}
            variant="secondary"
            size="sm"
            class="min-h-9"
          >
            Performance
          </Button>
        {/if}
        <Button href="/projects" variant="primary" size="sm" class="min-h-9">Run a project</Button>
      </div>
    {/snippet}
  </PageHeader>

  <div
    class="flex flex-wrap items-end justify-between gap-3 rounded-card border border-border-subtle
           bg-surface/80 px-4 py-3"
  >
    <div class="flex flex-wrap items-end gap-3">
      <label class="flex flex-col gap-1">
        <span class="font-mono text-[11px] tracking-wider text-fg-muted uppercase">Project</span>
        <select
          bind:this={projectSelect}
          aria-label="Filter by project"
          value={projectFilter ?? ""}
          onchange={(event) => {
            const raw = event.currentTarget.value;
            void applyFilters({ projectId: raw === "" ? null : raw });
          }}
          class="min-h-9 rounded-control border border-border-default bg-canvas px-2.5 py-1.5
                 font-mono text-xs text-fg-primary transition-colors focus:border-accent"
        >
          <option value="">All projects</option>
          {#if data.unknownProjectSlug}
            <option value={data.unknownProjectSlug}>{data.unknownProjectSlug} (unknown)</option>
          {:else if hasUnknownProjectFilter && data.filters.projectId !== null}
            <option value={data.filters.projectId}>project #{data.filters.projectId}</option>
          {/if}
          {#each data.projects as project (project.id)}
            <option value={project.id}>{project.slug}</option>
          {/each}
        </select>
      </label>
      <label class="flex flex-col gap-1">
        <span class="font-mono text-[11px] tracking-wider text-fg-muted uppercase">State</span>
        <select
          bind:this={stateSelect}
          aria-label="Filter by state"
          value={data.filters.state ?? ""}
          onchange={(event) =>
            void applyFilters({ state: parseRunStateFilter(event.currentTarget.value) })}
          class="min-h-9 rounded-control border border-border-default bg-canvas px-2.5 py-1.5
                 font-mono text-xs text-fg-primary transition-colors focus:border-accent"
        >
          <option value="">All states</option>
          {#each RUN_STATES as state (state)}
            <option value={state}>{runStateLabel(state)}</option>
          {/each}
        </select>
      </label>
    </div>
    <div class="flex items-center gap-3">
      {#if data.filters.state !== null}
        <span class="font-mono text-xs text-fg-muted" role="status">
          {visibleRuns.length} of the {data.runs.length} runs loaded
        </span>
      {/if}
      <Button
        type="button"
        variant="secondary"
        size="sm"
        class="min-h-9"
        onclick={() => void applyFilters({ projectId: null, state: null })}
        disabled={!hasActiveFilters}
      >
        Clear filters
      </Button>
    </div>
  </div>

  {#if filterError !== null}
    <AlertBanner tone="error">{filterError}</AlertBanner>
  {/if}

  {#if data.unknownProjectSlug}
    <AlertBanner tone="warning">
      Project '{data.unknownProjectSlug}' not found.
      <a href="/runs" class="ml-1 underline underline-offset-4 hover:text-fg-primary">
        View all runs
      </a>
    </AlertBanner>
  {/if}

  {#if data.problem !== null}
    <AlertBanner tone="error">Could not list runs: {data.problem}</AlertBanner>
  {:else if data.unknownProjectSlug}
    <SurfaceCard as="div" padding="sm">
      <p class="text-sm text-fg-secondary">Select a registered project above to view its runs.</p>
    </SurfaceCard>
  {:else if data.runs.length === 0}
    <SurfaceCard as="div" padding="sm">
      <p class="text-sm text-fg-secondary">
        {data.filters.projectId === null ? "No runs yet." : "No runs for this project yet."}
      </p>
    </SurfaceCard>
  {:else}
    {#if visibleRuns.length === 0}
      <SurfaceCard as="div" padding="sm">
        <p class="text-sm text-fg-secondary">
          {#if data.filters.state === null}
            No runs match the current filters.
          {:else}
            No {runStateLabel(data.filters.state).toLowerCase()} runs among the latest
            {data.runs.length}.
          {/if}
        </p>
      </SurfaceCard>
    {:else}
      <DataTable caption="Runs" columns={runColumns} density="compact">
        {#each visibleRuns as run (run.id)}
          {@const project = data.projectSummaries[run.projectId]}
          <tr class="transition-colors hover:bg-surface-subtle">
            <td class="px-4 py-3 font-mono text-xs">
              <a
                href={`/runs/${run.id}`}
                class="inline-flex min-h-7 min-w-7 items-center rounded-sm py-1 font-medium
                       text-accent transition-colors hover:text-accent-hover"
              >
                #{run.id}
              </a>
            </td>
            <td class="px-4 py-3">
              <StatusBadge
                tone={stateTone(run.state)}
                label={runStateLabel(run.state)}
                size="sm"
                live={false}
              />
            </td>
            <td class="px-4 py-3 font-mono text-xs text-fg-primary">
              <span class="inline-flex items-center gap-1.5">
                <span>{project?.slug ?? run.projectId}</span>
                {#if project?.mode === "shadow"}
                  <span
                    title={SHADOW_MODE_HINT}
                    class="rounded-control border border-status-info-border bg-status-info-bg
                           px-1.5 py-0.5 font-mono text-[10px] uppercase text-status-info-text"
                  >
                    shadow
                  </span>
                {/if}
              </span>
            </td>
            <td class="px-4 py-3 font-mono text-xs text-fg-primary">
              {run.refName.replace(/^refs\/heads\//, "")}
            </td>
            <td class="px-4 py-3 font-mono text-xs text-fg-secondary">{shortSha(run.headSha)}</td>
            <td class="px-4 py-3 text-xs text-fg-secondary">
              {runTriggerLabel(run.trigger)} · {run.actor}
            </td>
            <td class="px-4 py-3 font-mono text-xs text-fg-secondary">
              {formatTime(run.createdAt)}
            </td>
            <td class="px-4 py-3 font-mono text-xs text-fg-secondary">
              {formatDuration(run.startedAt, run.finishedAt, now)}
            </td>
          </tr>
        {/each}
      </DataTable>
    {/if}
    <div bind:this={sentinel} class="flex flex-col items-center gap-2">
      {#if data.paging.state === "more"}
        {#if loadOlderError !== null}
          <p class="text-xs text-status-error-text">{loadOlderError}</p>
        {/if}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          onclick={loadOlder}
          disabled={loadingOlder}
        >
          {loadingOlder ? "Loading older runs…" : "Load older runs"}
        </Button>
      {:else if data.paging.state === "capped"}
        <p class="text-xs text-fg-muted">
          Showing the latest {data.runs.length} runs (display limit reached).
        </p>
      {:else}
        <p class="text-xs text-fg-muted">
          {data.runs.length === 1
            ? "1 run: that's all."
            : `${data.runs.length} runs: that's all of them.`}
        </p>
      {/if}
    </div>
  {/if}
</div>
