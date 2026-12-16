<script lang="ts">
  import { goto, invalidate } from "$app/navigation";
  import {
    AlertBanner,
    DataTable,
    LiveRefreshControl,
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

<section class="space-y-6">
  <div class="flex flex-wrap items-end justify-between gap-4">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight">Runs</h1>
      <p class="mt-1 text-sm text-zinc-400">
        {#if data.unknownProjectSlug}
          No matching project.
        {:else if activeProjectSlug}
          Every run for
          <span class="font-mono text-zinc-200">{activeProjectSlug}</span>, newest first. Older runs
          load as you scroll.
        {:else}
          Every run, newest first. Older runs load as you scroll.
        {/if}
      </p>
    </div>
    <div class="flex flex-wrap items-center gap-3">
      <LiveRefreshControl {paused} onToggle={togglePause} onRefresh={() => void refresh()} />
      {#if activeProjectSlug}
        <a
          href={`/performance?project=${encodeURIComponent(activeProjectSlug)}`}
          class="inline-flex min-h-9 items-center rounded border border-zinc-700 bg-zinc-900 px-3
                 py-1.5 text-xs font-medium text-zinc-300 transition-colors hover:border-zinc-500
                 hover:text-zinc-100"
        >
          Performance
        </a>
      {/if}
      <a
        href="/projects"
        class="inline-flex min-h-9 items-center rounded bg-amber-400 px-3.5 py-1.5 text-xs
               font-semibold text-zinc-950 transition-colors hover:bg-amber-300"
      >
        Run a project
      </a>
    </div>
  </div>

  <div
    class="flex flex-wrap items-end justify-between gap-3 rounded-lg border border-zinc-800
           bg-zinc-900/50 px-4 py-3"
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
          class="min-h-9 rounded-md border border-zinc-700/80 bg-zinc-950 px-2.5 py-1.5 font-mono
                 text-xs text-zinc-100"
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
          class="min-h-9 rounded-md border border-zinc-700/80 bg-zinc-950 px-2.5 py-1.5 font-mono
                 text-xs text-zinc-100"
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
      <button
        type="button"
        onclick={() => void applyFilters({ projectId: null, state: null })}
        disabled={!hasActiveFilters}
        class="inline-flex min-h-9 items-center rounded border border-zinc-700 bg-zinc-900 px-3
               text-xs font-medium text-zinc-200 transition-colors hover:border-zinc-600
               hover:bg-zinc-800 disabled:cursor-not-allowed disabled:opacity-50"
      >
        Clear filters
      </button>
    </div>
  </div>

  {#if filterError !== null}
    <AlertBanner tone="error">{filterError}</AlertBanner>
  {/if}

  {#if data.unknownProjectSlug}
    <AlertBanner tone="warning">
      Project '{data.unknownProjectSlug}' not found.
      <a href="/runs" class="ml-1 underline underline-offset-4 hover:text-amber-100">
        View all runs
      </a>
    </AlertBanner>
  {/if}

  {#if data.problem !== null}
    <AlertBanner tone="error">Could not list runs: {data.problem}</AlertBanner>
  {:else if data.unknownProjectSlug}
    <p class="text-sm text-zinc-400">Select a registered project above to view its runs.</p>
  {:else if data.runs.length === 0}
    <p class="text-sm text-zinc-400">
      {data.filters.projectId === null ? "No runs yet." : "No runs for this project yet."}
    </p>
  {:else}
    {#if visibleRuns.length === 0}
      <p class="text-sm text-zinc-400">
        {#if data.filters.state === null}
          No runs match the current filters.
        {:else}
          No {runStateLabel(data.filters.state).toLowerCase()} runs among the latest
          {data.runs.length}.
        {/if}
      </p>
    {:else}
      <DataTable caption="Runs" columns={runColumns} density="compact">
        {#each visibleRuns as run (run.id)}
          {@const project = data.projectSummaries[run.projectId]}
          <tr class="hover:bg-zinc-900">
            <td class="px-4 py-2.5 font-mono">
              <a
                href={`/runs/${run.id}`}
                class="inline-flex min-h-7 min-w-7 items-center py-1 text-amber-300
                       hover:text-amber-200">#{run.id}</a
              >
            </td>
            <td class="px-4 py-2.5">
              <span class={`rounded border px-2 py-0.5 font-mono text-xs ${stateTone(run.state)}`}>
                {runStateLabel(run.state)}
              </span>
            </td>
            <td class="px-4 py-2.5 font-mono text-xs">
              <span class="inline-flex items-center gap-1.5">
                <span>{project?.slug ?? run.projectId}</span>
                {#if project?.mode === "shadow"}
                  <span
                    title={SHADOW_MODE_HINT}
                    class="rounded border border-violet-500/40 bg-violet-500/10 px-1.5 py-0.5
                           font-mono text-[10px] uppercase text-violet-300"
                  >
                    shadow
                  </span>
                {/if}
              </span>
            </td>
            <td class="px-4 py-2.5 font-mono text-xs text-zinc-300">
              {run.refName.replace(/^refs\/heads\//, "")}
            </td>
            <td class="px-4 py-2.5 font-mono text-xs text-zinc-400">{shortSha(run.headSha)}</td>
            <td class="px-4 py-2.5 text-xs text-zinc-400">
              {runTriggerLabel(run.trigger)} · {run.actor}
            </td>
            <td class="px-4 py-2.5 text-xs text-zinc-400">{formatTime(run.createdAt)}</td>
            <td class="px-4 py-2.5 font-mono text-xs text-zinc-400">
              {formatDuration(run.startedAt, run.finishedAt, now)}
            </td>
          </tr>
        {/each}
      </DataTable>
    {/if}
    <div bind:this={sentinel} class="flex flex-col items-center gap-2">
      {#if data.paging.state === "more"}
        {#if loadOlderError !== null}
          <p class="text-xs text-rose-300">{loadOlderError}</p>
        {/if}
        <button
          type="button"
          onclick={loadOlder}
          disabled={loadingOlder}
          class="rounded border border-zinc-700 px-3.5 py-1.5 text-xs text-zinc-300
                 transition-colors hover:bg-zinc-900 disabled:opacity-50"
        >
          {loadingOlder ? "Loading older runs…" : "Load older runs"}
        </button>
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
</section>
