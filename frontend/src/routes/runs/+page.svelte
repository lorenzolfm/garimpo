<script lang="ts">
  import { goto, invalidate } from "$app/navigation";
  import { formatDuration, formatTime, isTerminalRun, shortSha, stateTone } from "$lib/runs";
  import type { PageData } from "./$types";

  const REFRESH_MS = 5_000;
  const SHADOW_MODE_HINT =
    "Shadow mode: posts neutral GitHub checks immediately and yields worker priority to gating " +
    "projects.";

  let { data }: { data: PageData } = $props();

  let now = $state(new Date());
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

  {#if data.problem !== null}
    <p class="rounded border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-sm text-rose-300">
      Could not list runs: {data.problem}
    </p>
  {:else if data.runs.length === 0}
    <p class="text-sm text-zinc-400">No runs yet.</p>
  {:else}
    <div class="overflow-x-auto rounded-lg border border-zinc-800">
      <table class="w-full text-left text-sm">
        <thead class="bg-zinc-900/80 font-mono text-[11px] uppercase tracking-wider text-zinc-500">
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
          {#each data.runs as run (run.id)}
            {@const project = data.projects[run.projectId]}
            <tr class="hover:bg-zinc-900">
              <td class="px-4 py-2.5 font-mono">
                <a href={`/runs/${run.id}`} class="text-amber-300 hover:text-amber-200">#{run.id}</a
                >
              </td>
              <td class="px-4 py-2.5">
                <span
                  class={`rounded border px-2 py-0.5 font-mono text-xs ${stateTone(run.state)}`}
                >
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
        </tbody>
      </table>
    </div>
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
</section>
