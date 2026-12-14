<script lang="ts">
  import { invalidate } from "$app/navigation";
  import { AlertBanner, PageHeader, StatusBadge, SurfaceCard } from "$lib/components/ui";
  import { formatMib, workerStatusTone } from "$lib/machines";
  import { formatTime } from "$lib/runs";
  import type { PageData } from "./$types";

  const REFRESH_MS = 5_000;

  let { data }: { data: PageData } = $props();

  $effect(() => {
    const timer = setInterval(() => {
      void invalidate("garimpo:machines");
    }, REFRESH_MS);
    return () => clearInterval(timer);
  });
</script>

<div class="space-y-6">
  <PageHeader title="Machines">
    Workers enrolled through CLI pairing tokens (
    <code
      class="rounded-control border border-border-default bg-surface-subtle px-1.5 py-0.5 font-mono
             text-xs text-fg-primary"
    >
      garimpo admin pairing-token create
    </code>
    ).
  </PageHeader>

  {#if data.problem}
    <AlertBanner tone="error">Could not list machines: {data.problem}</AlertBanner>
  {:else if data.workers.length === 0}
    <SurfaceCard>
      <p class="text-sm leading-relaxed text-fg-secondary">
        No machines enrolled yet. Create a pairing token with
        <code class="font-mono text-fg-primary">garimpo admin pairing-token create</code>
        and pass it to <code class="font-mono text-fg-primary">garimpo-worker</code> via
        <code class="font-mono text-fg-primary">--token-file</code>.
      </p>
    </SurfaceCard>
  {:else}
    <SurfaceCard as="section" padding="none" class="overflow-hidden">
      <div class="overflow-x-auto">
        <table class="w-full text-left text-sm">
          <thead
            class="border-b border-border-subtle bg-surface-elevated/60 font-mono text-[11px]
                   uppercase tracking-wider text-fg-muted"
          >
            <tr>
              <th class="px-4 py-3">machine</th>
              <th class="px-4 py-3">status</th>
              <th class="px-4 py-3">platform</th>
              <th class="px-4 py-3">hardware</th>
              <th class="px-4 py-3">slots</th>
              <th class="px-4 py-3">labels</th>
              <th class="px-4 py-3">capabilities</th>
              <th class="px-4 py-3">last heartbeat</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-border-subtle">
            {#each data.workers as worker (worker.id)}
              <tr class="transition-colors hover:bg-surface-subtle">
                <td class="px-4 py-3 font-mono font-semibold text-fg-primary">{worker.name}</td>
                <td class="px-4 py-3">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <StatusBadge
                      tone={workerStatusTone(worker.status)}
                      label={worker.status}
                      size="sm"
                      live={false}
                    />
                    {#if worker.paused}
                      <StatusBadge tone="neutral" label="paused" size="sm" live={false} />
                    {/if}
                  </div>
                </td>
                <td class="px-4 py-3 font-mono text-xs text-fg-primary">
                  {worker.os}/{worker.arch}
                </td>
                <td class="px-4 py-3 font-mono text-xs text-fg-secondary">
                  {worker.cpuCores}c · {formatMib(worker.memoryMib)} · {formatMib(
                    worker.diskFreeMib,
                  )}
                  free
                </td>
                <td class="px-4 py-3 font-mono text-xs text-fg-primary">{worker.maxConcurrency}</td>
                <td class="px-4 py-3 font-mono text-xs text-fg-secondary">
                  {worker.labels.length > 0 ? worker.labels.join(", ") : "—"}
                </td>
                <td class="px-4 py-3 font-mono text-xs text-fg-secondary">
                  {worker.capabilities.length > 0 ? worker.capabilities.join(", ") : "—"}
                </td>
                <td class="px-4 py-3 text-xs text-fg-secondary">
                  {formatTime(worker.lastHeartbeatAt)}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </SurfaceCard>
  {/if}
</div>
