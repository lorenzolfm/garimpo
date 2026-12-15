<script lang="ts">
  import { goto, invalidate } from "$app/navigation";
  import {
    RUN_LIMIT_DEFAULT,
    RUN_LIMIT_MAX,
    RUN_LIMIT_OPTIONS,
    RUN_STATES,
    formatDuration,
    formatTime,
    isTerminalRun,
    shortSha,
    stateTone,
  } from "$lib/runs";
  import type { PageData } from "./$types";

  const REFRESH_MS = 5_000;

  let { data }: { data: PageData } = $props();

  let now = $state(new Date());
  let loadingOlder = $state(false);
  let loadOlderError = $state<string | null>(null);
  let sentinel: HTMLElement | undefined = $state();

  const filters = $derived(data.filters ?? { projectId: "", state: "", limit: RUN_LIMIT_DEFAULT });
  const projects = $derived(data.projects ?? []);

  const filteredRuns = $derived(
    filters.state.length > 0 ? data.runs.filter((run) => run.state === filters.state) : data.runs,
  );

  const hasActiveFilters = $derived(
    filters.projectId.length > 0 || filters.state.length > 0 || filters.limit !== RUN_LIMIT_DEFAULT,
  );

  function buildFilterUrl(next: {
    projectId?: string;
    state?: string;
    limit?: number;
    show?: number;
  }): string {
    const params = new URLSearchParams();
    const projectId = next.projectId ?? filters.projectId;
    const state = next.state ?? filters.state;
    const limit = next.limit ?? filters.limit;
    if (projectId.length > 0) {
      params.set("project", projectId);
    }
    if (state.length > 0) {
      params.set("state", state);
    }
    if (next.show !== undefined) {
      params.set("show", String(next.show));
    } else if (limit !== RUN_LIMIT_DEFAULT) {
      params.set("limit", String(limit));
    }
    const query = params.toString();
    return query.length > 0 ? `/runs?${query}` : "/runs";
  }

  function applyFilters(next: { projectId?: string; state?: string; limit?: number }) {
    void goto(buildFilterUrl(next), { keepFocus: true, noScroll: true });
  }

  function clearFilters() {
    void goto("/runs", { keepFocus: true, noScroll: true });
  }

  async function loadOlder() {
    if (loadingOlder || data.paging?.state !== "more") {
      return;
    }
    const nextShow = data.paging.nextShow;
    loadingOlder = true;
    loadOlderError = null;
    try {
      await goto(buildFilterUrl({ show: nextShow }), {
        noScroll: true,
        keepFocus: true,
        replaceState: true,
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
    if (sentinel === undefined || data.paging?.state !== "more" || loadOlderError !== null) {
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

  $effect(() => {
    const timer = setInterval(() => {
      now = new Date();
      if (!loadingOlder && data.runs.some((run) => !isTerminalRun(run.state))) {
        invalidate("garimpo:runs").catch((caught) => {
          console.error("Refreshing runs failed:", caught);
        });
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
        Every run, newest first. Older runs load as you scroll.
      </p>
    </div>
    <a
      href="/projects"
      class="rounded bg-amber-400 px-3.5 py-1.5 text-xs font-semibold text-zinc-950
             transition-colors hover:bg-amber-300"
    >
      Run a project
    </a>
  </div>

  <div
    class="flex flex-wrap items-end justify-between gap-3 rounded-lg border border-zinc-800
           bg-zinc-900/50 px-4 py-3"
  >
    <div class="flex flex-wrap items-end gap-3">
      <label class="flex flex-col gap-1">
        <span class="font-mono text-[11px] tracking-wider text-zinc-500 uppercase">Project</span>
        <select
          aria-label="Filter by project"
          value={filters.projectId}
          onchange={(event) => applyFilters({ projectId: event.currentTarget.value })}
          class="rounded-md border border-zinc-700/80 bg-zinc-950 px-2.5 py-1.5 font-mono text-xs
                 text-zinc-100 focus:border-amber-400 focus:outline-none"
        >
          <option value="">All projects</option>
          {#each projects as project (project.id)}
            <option value={project.id}>{project.slug}</option>
          {/each}
        </select>
      </label>

      <label class="flex flex-col gap-1">
        <span class="font-mono text-[11px] tracking-wider text-zinc-500 uppercase">State</span>
        <select
          aria-label="Filter by state"
          value={filters.state}
          onchange={(event) => applyFilters({ state: event.currentTarget.value })}
          class="rounded-md border border-zinc-700/80 bg-zinc-950 px-2.5 py-1.5 font-mono text-xs
                 text-zinc-100 focus:border-amber-400 focus:outline-none"
        >
          <option value="">All states</option>
          {#each RUN_STATES as stateOption (stateOption)}
            <option value={stateOption}>{stateOption}</option>
          {/each}
        </select>
      </label>

      <div class="flex flex-col gap-1">
        <span class="font-mono text-[11px] tracking-wider text-zinc-500 uppercase">Limit</span>
        <div
          role="group"
          aria-label="Result limit"
          class="inline-flex overflow-hidden rounded-md border border-zinc-700/80 bg-zinc-950"
        >
          {#each RUN_LIMIT_OPTIONS as option (option)}
            <button
              type="button"
              aria-pressed={filters.limit === option}
              onclick={() => applyFilters({ limit: option })}
              class={[
                "px-2.5 py-1.5 font-mono text-xs transition-colors",
                filters.limit === option
                  ? "bg-amber-400/15 font-semibold text-amber-300"
                  : "text-zinc-400 hover:bg-zinc-900 hover:text-zinc-200",
              ]}
            >
              {option}
            </button>
          {/each}
        </div>
      </div>
    </div>

    <div class="flex items-center gap-3">
      <span class="font-mono text-xs text-zinc-500">
        {filteredRuns.length}
        {#if filters.state.length > 0}
          of {data.runs.length}
        {/if}
        {filteredRuns.length === 1 ? "run" : "runs"}
      </span>
      <button
        type="button"
        onclick={clearFilters}
        disabled={!hasActiveFilters}
        class="rounded-md border border-zinc-700/80 bg-zinc-900 px-2.5 py-1.5 text-xs font-medium
               text-zinc-300 transition-colors hover:border-zinc-600 hover:bg-zinc-800
               hover:text-zinc-100 disabled:cursor-not-allowed disabled:opacity-40"
      >
        Clear filters
      </button>
    </div>
  </div>

  {#if data.problem !== null}
    <p class="rounded border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-sm text-rose-300">
      Could not list runs: {data.problem}
    </p>
  {:else}
    {#if data.truncated && !data.paging}
      <div
        role="status"
        class="flex flex-wrap items-center justify-between gap-3 rounded-lg border
               border-amber-500/30 bg-amber-500/10 px-4 py-2.5 text-xs text-amber-200"
      >
        <span>
          Showing the latest {filters.limit} runs — older runs may be hidden.
          {#if filters.limit === RUN_LIMIT_MAX}
            Filter by project to narrow further.
          {/if}
        </span>
        {#if filters.limit < RUN_LIMIT_MAX}
          <button
            type="button"
            onclick={() => applyFilters({ limit: RUN_LIMIT_MAX })}
            class="rounded-md border border-amber-400/50 bg-amber-400/10 px-2.5 py-1 font-mono
                   text-xs font-medium text-amber-200 transition-colors hover:border-amber-300
                   hover:bg-amber-400/20"
          >
            Show up to {RUN_LIMIT_MAX} runs
          </button>
        {/if}
      </div>
    {/if}

    {#if filteredRuns.length === 0}
      <div class="rounded-lg border border-zinc-800 bg-zinc-900/30 px-4 py-6 text-sm text-zinc-400">
        {#if data.runs.length === 0 && !hasActiveFilters}
          No runs yet.
        {:else if filters.state.length > 0 && data.runs.length > 0}
          No {filters.state} runs in the latest {data.runs.length} runs.
        {:else}
          No runs match the current filters.
        {/if}
      </div>
    {:else}
      <div class="overflow-x-auto rounded-lg border border-zinc-800">
        <table class="w-full text-left text-sm">
          <thead
            class="bg-zinc-900/80 font-mono text-[11px] tracking-wider text-zinc-500 uppercase"
          >
            <tr>
              <th class="px-4 py-2.5">run</th>
              <th class="px-4 py-2.5">state</th>
              <th class="px-4 py-2.5">project</th>
              <th class="px-4 py-2.5">ref</th>
              <th class="px-4 py-2.5">commit</th>
              <th class="px-4 py-2.5">trigger</th>
              <th class="px-4 py-2.5">created</th>
              <th class="px-4 py-2.5">took</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-zinc-800 bg-zinc-900/40">
            {#each filteredRuns as run (run.id)}
              <tr class="hover:bg-zinc-900">
                <td class="px-4 py-2.5 font-mono">
                  <a href={`/runs/${run.id}`} class="text-amber-300 hover:text-amber-200"
                    >#{run.id}</a
                  >
                </td>
                <td class="px-4 py-2.5">
                  <span
                    class={`rounded border px-2 py-0.5 font-mono text-xs ${stateTone(run.state)}`}
                  >
                    {run.state}
                  </span>
                </td>
                <td class="px-4 py-2.5 font-mono text-xs"
                  >{data.slugs[run.projectId] ?? run.projectId}</td
                >
                <td class="px-4 py-2.5 font-mono text-xs text-zinc-300">
                  {run.refName.replace(/^refs\/heads\//, "")}
                </td>
                <td class="px-4 py-2.5 font-mono text-xs text-zinc-400">{shortSha(run.headSha)}</td>
                <td class="px-4 py-2.5 text-xs text-zinc-400">{run.trigger} · {run.actor}</td>
                <td class="px-4 py-2.5 text-xs text-zinc-400">{formatTime(run.createdAt)}</td>
                <td class="px-4 py-2.5 font-mono text-xs text-zinc-400">
                  {formatDuration(run.startedAt, run.finishedAt, now)}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}

    {#if data.paging}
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
          <p class="text-xs text-zinc-500">
            Showing the latest {data.runs.length} runs (display limit reached).
          </p>
        {:else}
          <p class="text-xs text-zinc-500">
            {data.runs.length === 1
              ? "1 run: that's all."
              : `${data.runs.length} runs: that's all of them.`}
          </p>
        {/if}
      </div>
    {/if}
  {/if}
</section>
