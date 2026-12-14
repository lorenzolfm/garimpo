<script lang="ts">
  import { invalidate } from "$app/navigation";
  import { DataTable, type DataTableColumn } from "$lib/components/ui";
  import { formatDuration, formatTime, isTerminalRun, shortSha, stateTone } from "$lib/runs";
  import type { PageData } from "./$types";

  const REFRESH_MS = 5_000;

  const runColumns: readonly DataTableColumn[] = [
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

  $effect(() => {
    const timer = setInterval(() => {
      now = new Date();
      if (data.runs.some((run) => !isTerminalRun(run.state))) {
        void invalidate("garimpo:runs");
      }
    }, REFRESH_MS);
    return () => clearInterval(timer);
  });
</script>

<section class="space-y-6">
  <div class="flex flex-wrap items-end justify-between gap-4">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight">Runs</h1>
      <p class="mt-1 text-sm text-zinc-400">The latest runs, newest first.</p>
    </div>
    <a
      href="/projects"
      class="rounded bg-amber-400 px-3.5 py-1.5 text-xs font-semibold text-zinc-950
             transition-colors hover:bg-amber-300"
    >
      Run a project
    </a>
  </div>

  {#if data.problem}
    <p class="rounded border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-sm text-rose-300">
      Could not list runs: {data.problem}
    </p>
  {:else if data.runs.length === 0}
    <p class="text-sm text-zinc-400">No runs yet.</p>
  {:else}
    <DataTable caption="Runs" columns={runColumns} density="compact">
      {#each data.runs as run (run.id)}
        <tr class="hover:bg-zinc-900">
          <td class="px-4 py-2.5 font-mono">
            <a href={`/runs/${run.id}`} class="text-amber-300 hover:text-amber-200">#{run.id}</a>
          </td>
          <td class="px-4 py-2.5">
            <span class={`rounded border px-2 py-0.5 font-mono text-xs ${stateTone(run.state)}`}>
              {run.state}
            </span>
          </td>
          <td class="px-4 py-2.5 font-mono text-xs">{data.slugs[run.projectId] ?? run.projectId}</td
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
    </DataTable>
  {/if}
</section>
