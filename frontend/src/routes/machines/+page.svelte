<script lang="ts">
  import { invalidate } from "$app/navigation";
  import {
    AlertBanner,
    DataTable,
    LiveRefreshControl,
    PageHeader,
    StatusBadge,
    SurfaceCard,
    type DataTableColumns,
  } from "$lib/components/ui";
  import { formatMib, workerStatusTone } from "$lib/machines";
  import { formatTime } from "$lib/runs";
  import type { PageData } from "./$types";

  const REFRESH_MS = 5_000;

  const machineColumns: DataTableColumns = [
    { label: "machine" },
    { label: "status" },
    { label: "platform" },
    { label: "hardware" },
    { label: "slots" },
    { label: "labels" },
    { label: "capabilities" },
    { label: "last heartbeat" },
  ];

  let { data }: { data: PageData } = $props();
  let paused = $state(false);
  let refreshing = false;

  async function refresh() {
    if (refreshing) {
      return;
    }
    refreshing = true;
    try {
      await invalidate("garimpo:machines");
    } catch (caught) {
      console.error("Refreshing machines failed:", caught);
    } finally {
      refreshing = false;
    }
  }

  function togglePause() {
    paused = !paused;
    if (!paused) {
      void refresh();
    }
  }

  $effect(() => {
    if (paused) {
      return;
    }
    const timer = setInterval(() => {
      void refresh();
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
    {#snippet status()}
      <LiveRefreshControl {paused} onToggle={togglePause} onRefresh={() => void refresh()} />
    {/snippet}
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
    <DataTable caption="Machines" columns={machineColumns} density="compact">
      {#each data.workers as worker (worker.id)}
        <tr class="transition-colors hover:bg-surface-subtle">
          <td class="px-4 py-2.5 font-mono font-semibold text-fg-primary">{worker.name}</td>
          <td class="px-4 py-2.5">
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
          <td class="px-4 py-2.5 font-mono text-xs text-fg-primary">
            {worker.os}/{worker.arch}
          </td>
          <td class="px-4 py-2.5 font-mono text-xs text-fg-secondary">
            {worker.cpuCores}c · {formatMib(worker.memoryMib)} · {formatMib(worker.diskFreeMib)}
            free
          </td>
          <td class="px-4 py-2.5 font-mono text-xs text-fg-primary">{worker.maxConcurrency}</td>
          <td class="px-4 py-2.5 font-mono text-xs text-fg-secondary">
            {worker.labels.length > 0 ? worker.labels.join(", ") : "—"}
          </td>
          <td class="px-4 py-2.5 font-mono text-xs text-fg-secondary">
            {worker.capabilities.length > 0 ? worker.capabilities.join(", ") : "—"}
          </td>
          <td class="px-4 py-2.5 text-xs text-fg-secondary">
            {formatTime(worker.lastHeartbeatAt)}
          </td>
        </tr>
      {/each}
    </DataTable>
  {/if}
</div>
