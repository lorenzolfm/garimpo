<script lang="ts">
  import { goto, invalidate } from "$app/navigation";
  import {
    AlertBanner,
    DataTable,
    LiveRefreshControl,
    type DataTableColumns,
  } from "$lib/components/ui";
  import { formatDuration, formatTime, isTerminalRun, shortSha, stateTone } from "$lib/runs";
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
  let sentinel: HTMLElement | undefined = $state();

  async function loadOlder() {
    if (loadingOlder || data.paging?.state !== "more") {
      return;
    }
    const nextShow = data.paging.nextShow;
    loadingOlder = true;
    loadOlderError = null;
    try {
      await goto(`/runs?show=${nextShow}`, {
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
        Every run, newest first. Older runs load as you scroll.
      </p>
    </div>
    <div class="flex flex-wrap items-center gap-3">
      <LiveRefreshControl {paused} onToggle={togglePause} onRefresh={() => void refresh()} />
      <a
        href="/projects"
        class="inline-flex min-h-9 items-center rounded bg-amber-400 px-3.5 py-1.5 text-xs
               font-semibold text-zinc-950 transition-colors hover:bg-amber-300"
      >
        Run a project
      </a>
    </div>
  </div>

  {#if data.problem !== null}
    <AlertBanner tone="error">Could not list runs: {data.problem}</AlertBanner>
  {:else if data.runs.length === 0}
    <p class="text-sm text-zinc-400">No runs yet.</p>
  {:else}
    <DataTable caption="Runs" columns={runColumns} density="compact">
      {#each data.runs as run (run.id)}
        {@const project = data.projects[run.projectId]}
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
              {run.state}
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
          <td class="px-4 py-2.5 text-xs text-zinc-400">{run.trigger} · {run.actor}</td>
          <td class="px-4 py-2.5 text-xs text-zinc-400">{formatTime(run.createdAt)}</td>
          <td class="px-4 py-2.5 font-mono text-xs text-zinc-400">
            {formatDuration(run.startedAt, run.finishedAt, now)}
          </td>
        </tr>
      {/each}
    </DataTable>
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
