<script lang="ts">
  import { enhance } from "$app/forms";
  import { invalidateAll } from "$app/navigation";
  import { formatRelativeAge } from "$lib/format";
  import { onMount } from "svelte";

  let { data, form } = $props();

  let showPairForm = $state(false);
  let copiedCommand = $state(false);

  const onlineCount = $derived(data.machines.filter((m) => m.online).length);

  onMount(() => {
    const timer = setInterval(() => {
      void invalidateAll();
    }, 5000);
    return () => clearInterval(timer);
  });

  async function copyCommand(command: string) {
    try {
      await navigator.clipboard.writeText(command);
      copiedCommand = true;
      setTimeout(() => {
        copiedCommand = false;
      }, 2000);
    } catch {
      copiedCommand = false;
    }
  }
</script>

<svelte:head>
  <title>Machines — garimpo</title>
</svelte:head>

<div class="space-y-6">
  <div
    class="flex flex-col gap-4 border-b border-outline-variant pb-5 sm:flex-row sm:items-end
           sm:justify-between"
  >
    <div>
      <h1 class="text-xl font-semibold tracking-tight text-on-surface">Connected Machines</h1>
      <p class="mt-1 text-xs text-on-surface-variant">
        {onlineCount} online · {data.machines.length} total paired build workers
      </p>
    </div>

    <div class="flex items-center gap-2.5">
      <button
        type="button"
        onclick={() => (showPairForm = !showPairForm)}
        class="rounded border border-outline bg-surface-container-low px-3.5 py-2 font-mono text-xs
               font-medium text-on-surface transition-colors duration-150 hover:border-primary
               hover:bg-surface-container-high"
      >
        + Pair Machine
      </button>
    </div>
  </div>

  {#if !data.backendOk}
    <div
      class="rounded border border-error/40 bg-error-container/20 px-4 py-3 font-mono text-xs
             text-error"
    >
      Unable to reach garimpo gRPC control plane at {data.grpcTarget}.
    </div>
  {/if}

  {#if showPairForm || form?.ok || form?.error}
    <section class="rounded border border-outline-variant bg-surface-container-low p-5 space-y-4">
      <div class="flex items-center justify-between">
        <div>
          <h2 class="text-sm font-semibold text-on-surface">Generate One-Time Pairing Token</h2>
          <p class="mt-0.5 text-xs text-on-surface-variant">
            Tokens expire after 15 minutes and can only be redeemed once by <code
              class="font-mono text-on-surface">garimpo-worker pair</code
            >.
          </p>
        </div>
        <button
          type="button"
          onclick={() => (showPairForm = false)}
          class="font-mono text-xs text-on-surface-variant hover:text-on-surface"
        >
          Close
        </button>
      </div>

      {#if form?.error}
        <div
          class="rounded border border-error/40 bg-error-container/20 px-3 py-2 font-mono text-xs
                 text-error"
        >
          {form.error}
          {#if form.unauthenticated}
            <a href="/" class="ml-2 underline text-primary">Sign in on Overview</a>
          {/if}
        </div>
      {/if}

      <form
        method="POST"
        action="?/pair"
        use:enhance
        class="flex flex-col gap-3 sm:flex-row sm:items-end"
      >
        <div class="flex-1">
          <label
            for="machine-label"
            class="block font-mono text-[11px] uppercase tracking-wider text-on-surface-variant"
          >
            Machine label (optional)
          </label>
          <input
            id="machine-label"
            name="label"
            type="text"
            placeholder="builder-x86-01"
            class="mt-1.5 w-full rounded border border-outline-variant bg-surface-container-lowest
                   px-3 py-2 font-mono text-xs text-on-surface
                   placeholder:text-on-surface-variant/50 focus:border-primary focus:outline-none"
          />
        </div>
        <button
          type="submit"
          class="rounded bg-primary px-4 py-2 font-mono text-xs font-semibold text-on-primary
                 transition-colors duration-150 hover:bg-primary/90"
        >
          Create Pairing Token
        </button>
      </form>

      {#if form?.ok && form.command}
        <div class="space-y-2 rounded border border-secondary/30 bg-surface-container-lowest p-4">
          <div class="flex items-center justify-between">
            <span class="font-mono text-[11px] uppercase tracking-wider text-secondary">
              Run on build machine
            </span>
            <button
              type="button"
              onclick={() => copyCommand(form.command)}
              class="rounded border border-outline-variant bg-surface-container-low px-2.5 py-1
                     font-mono text-[11px] text-on-surface hover:bg-surface-container-high"
            >
              {copiedCommand ? "Copied" : "Copy command"}
            </button>
          </div>
          <pre class="overflow-x-auto font-mono text-xs text-on-surface select-all">
{form.command}</pre>
          <p class="font-mono text-[11px] text-on-surface-variant">
            Expires at {new Date(form.expiresAtMs).toISOString()}
          </p>
        </div>
      {/if}
    </section>
  {/if}

  <section class="overflow-hidden rounded border border-outline-variant bg-surface-container-low">
    {#if data.machines.length === 0}
      <div class="px-6 py-12 text-center space-y-2">
        <p class="text-sm font-medium text-on-surface">No machines paired yet</p>
        <p class="text-xs text-on-surface-variant">
          Click
          <span class="font-mono text-on-surface">+ Pair Machine</span>
          to generate a pairing command for your first Linux or macOS worker.
        </p>
      </div>
    {:else}
      <div class="overflow-x-auto">
        <table class="w-full text-left border-collapse">
          <thead>
            <tr
              class="border-b border-outline-variant bg-surface-container-lowest font-mono
                     text-[11px] uppercase tracking-wider text-on-surface-variant"
            >
              <th class="px-4 py-3 font-medium">Machine</th>
              <th class="px-4 py-3 font-medium">Status</th>
              <th class="px-4 py-3 font-medium">Nix System</th>
              <th class="px-4 py-3 font-medium">Host</th>
              <th class="px-4 py-3 font-medium text-right">Cores</th>
              <th class="px-4 py-3 font-medium text-right">Last Heartbeat</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-outline-variant/60 text-xs">
            {#each data.machines as machine (machine.id)}
              <tr class="hover:bg-surface-container-high/40 transition-colors duration-100">
                <td class="px-4 py-3 font-mono font-medium text-on-surface">{machine.name}</td>
                <td class="px-4 py-3">
                  {#if machine.online}
                    <span
                      class="inline-flex items-center gap-1.5 rounded bg-secondary/15 px-2 py-0.5
                             font-mono text-[11px] text-secondary"
                    >
                      <span class="h-1.5 w-1.5 rounded-full bg-secondary"></span>
                      Online
                    </span>
                  {:else}
                    <span
                      class="inline-flex items-center gap-1.5 rounded bg-surface-container-high
                             px-2 py-0.5 font-mono text-[11px] text-on-surface-variant"
                    >
                      <span class="h-1.5 w-1.5 rounded-full bg-outline"></span>
                      Offline
                    </span>
                  {/if}
                </td>
                <td class="px-4 py-3 font-mono text-on-surface">{machine.nixSystem}</td>
                <td class="px-4 py-3 font-mono text-on-surface-variant"
                  >{machine.os} / {machine.arch}</td
                >
                <td class="px-4 py-3 text-right font-mono tabular-nums text-on-surface"
                  >{machine.cpuCores}</td
                >
                <td class="px-4 py-3 text-right font-mono tabular-nums text-on-surface-variant">
                  {formatRelativeAge(machine.lastHeartbeatAtMs, data.serverTimeMs)}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </section>
</div>
