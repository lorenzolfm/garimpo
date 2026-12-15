<script lang="ts">
  import { invalidate } from "$app/navigation";
  import { LiveRefreshControl } from "$lib/components/ui";
  import { formatMib, workerStatusTone } from "$lib/machines";
  import { formatTime } from "$lib/runs";
  import type { PageData } from "./$types";

  const REFRESH_MS = 5_000;

  let { data }: { data: PageData } = $props();
  let paused = $state(false);

  $effect(() => {
    if (paused) {
      return;
    }
    const timer = setInterval(() => {
      void invalidate("garimpo:machines");
    }, REFRESH_MS);
    return () => clearInterval(timer);
  });

  function refresh() {
    void invalidate("garimpo:machines");
  }
</script>

<section class="space-y-6">
  <div class="flex flex-wrap items-end justify-between gap-4">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight">Machines</h1>
      <p class="mt-1 text-sm text-zinc-400">
        Workers enrolled through CLI pairing tokens (
        <code class="font-mono text-zinc-300">garimpo admin pairing-token create</code>
        ).
      </p>
    </div>
    <LiveRefreshControl {paused} onToggle={() => (paused = !paused)} onRefresh={refresh} />
  </div>

  {#if data.problem}
    <p class="rounded border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-sm text-rose-300">
      Could not list machines: {data.problem}
    </p>
  {:else if data.workers.length === 0}
    <p class="text-sm text-zinc-400">
      No machines enrolled yet. Create a pairing token with
      <code class="font-mono text-zinc-300">garimpo admin pairing-token create</code>
      and pass it to <code class="font-mono text-zinc-300">garimpo-worker</code> via
      <code class="font-mono text-zinc-300">--token-file</code>.
    </p>
  {:else}
    <div class="overflow-x-auto rounded-lg border border-zinc-800">
      <table class="w-full text-left text-sm">
        <thead class="bg-zinc-900/80 font-mono text-[11px] uppercase tracking-wider text-fg-muted">
          <tr>
            <th class="px-4 py-2.5">machine</th>
            <th class="px-4 py-2.5">status</th>
            <th class="px-4 py-2.5">platform</th>
            <th class="px-4 py-2.5">hardware</th>
            <th class="px-4 py-2.5">slots</th>
            <th class="px-4 py-2.5">labels</th>
            <th class="px-4 py-2.5">capabilities</th>
            <th class="px-4 py-2.5">last heartbeat</th>
          </tr>
        </thead>
        <tbody class="divide-y divide-zinc-800 bg-zinc-900/40">
          {#each data.workers as worker (worker.id)}
            <tr class="hover:bg-zinc-900">
              <td class="px-4 py-2.5 font-mono font-semibold text-zinc-100">{worker.name}</td>
              <td class="px-4 py-2.5">
                <div class="flex flex-wrap items-center gap-1.5">
                  <span
                    class={`rounded border px-2 py-0.5 font-mono text-xs ${workerStatusTone(
                      worker.status,
                    )}`}
                  >
                    {worker.status}
                  </span>
                  {#if worker.paused}
                    <span
                      class="rounded border border-zinc-700 px-1.5 py-0.5 font-mono text-[10px]
                             uppercase text-zinc-400"
                    >
                      paused
                    </span>
                  {/if}
                </div>
              </td>
              <td class="px-4 py-2.5 font-mono text-xs text-zinc-300">
                {worker.os}/{worker.arch}
              </td>
              <td class="px-4 py-2.5 font-mono text-xs text-zinc-400">
                {worker.cpuCores}c · {formatMib(worker.memoryMib)} · {formatMib(worker.diskFreeMib)}
                free
              </td>
              <td class="px-4 py-2.5 font-mono text-xs text-zinc-300">{worker.maxConcurrency}</td>
              <td class="px-4 py-2.5 font-mono text-xs text-zinc-400">
                {worker.labels.length > 0 ? worker.labels.join(", ") : "—"}
              </td>
              <td class="px-4 py-2.5 font-mono text-xs text-zinc-400">
                {worker.capabilities.length > 0 ? worker.capabilities.join(", ") : "—"}
              </td>
              <td class="px-4 py-2.5 text-xs text-zinc-400">
                {formatTime(worker.lastHeartbeatAt)}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</section>
