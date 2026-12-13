<script lang="ts">
  import { invalidate } from "$app/navigation";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  type BackendStatus = Awaited<PageData["backend"]>;

  let settled: { check: PageData["backend"]; status: BackendStatus } | undefined = $state.raw();
  const checking = $derived(settled?.check !== data.backend);

  $effect(() => {
    const check = data.backend;
    let current = true;
    check.then((status) => {
      if (current) {
        settled = { check, status };
      }
    });
    return () => {
      current = false;
    };
  });

  function retry() {
    if (!checking) {
      invalidate("ci:backend-status");
    }
  }
</script>

<section class="space-y-6">
  <div class="flex flex-wrap items-center justify-between gap-4">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight">CI &amp; Fleet Control Plane</h1>
      <p class="mt-1 text-sm text-zinc-400">
        Dispatch Nix builds, tests, fuzzing, and mutation sweeps across your connected machines.
      </p>
    </div>

    <div
      role="status"
      class="flex items-center gap-2 rounded-full border border-zinc-800 bg-zinc-900 px-3.5 py-1.5
             font-mono text-xs"
    >
      {#if settled === undefined || checking}
        <span aria-hidden="true" class="h-2 w-2 animate-pulse rounded-full bg-zinc-400"></span>
        <span class="text-zinc-300">Checking control plane…</span>
      {:else if settled.status.state === "connected"}
        <span aria-hidden="true" class="h-2 w-2 rounded-full bg-emerald-400"></span>
        <span class="text-emerald-300">Control plane connected</span>
      {:else}
        <span aria-hidden="true" class="h-2 w-2 rounded-full bg-rose-400"></span>
        <span class="text-rose-300">{settled.status.label}</span>
      {/if}
    </div>
  </div>

  {#if settled?.status.state === "error"}
    <div
      class="flex flex-col gap-3 rounded-lg border border-rose-500/30 bg-rose-950/30 px-5 py-3.5
             sm:flex-row sm:items-center sm:justify-between"
    >
      <div class="space-y-0.5">
        <p class="text-sm font-medium text-zinc-100">{settled.status.label}</p>
        <p class="text-xs text-zinc-300">{settled.status.guidance}</p>
      </div>
      <button
        type="button"
        onclick={retry}
        aria-disabled={checking}
        class="shrink-0 self-start rounded-md border border-zinc-700 bg-zinc-900 px-3 py-1.5
               text-xs font-medium text-zinc-100 transition-colors hover:border-zinc-500
               hover:bg-zinc-800 aria-disabled:cursor-wait aria-disabled:opacity-70 sm:self-auto"
      >
        {checking ? "Retrying…" : "Retry"}
      </button>
    </div>
  {/if}

  <div class="grid gap-4 md:grid-cols-3">
    <div class="rounded-lg border border-zinc-800 bg-zinc-900/50 p-5">
      <h2 class="font-mono text-xs uppercase tracking-wider text-zinc-400">Machines</h2>
      <p class="mt-2 text-sm text-zinc-300">No workers paired yet.</p>
    </div>
    <div class="rounded-lg border border-zinc-800 bg-zinc-900/50 p-5">
      <h2 class="font-mono text-xs uppercase tracking-wider text-zinc-400">Active Runs</h2>
      <p class="mt-2 text-sm text-zinc-300">Idle.</p>
    </div>
    <div class="rounded-lg border border-zinc-800 bg-zinc-900/50 p-5">
      <h2 class="font-mono text-xs uppercase tracking-wider text-zinc-400">Projects</h2>
      <p class="mt-2 text-sm text-zinc-300">No projects registered yet.</p>
    </div>
  </div>
</section>
