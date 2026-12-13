<script lang="ts">
  import { invalidate } from "$app/navigation";
  import {
    PageHeader,
    SectionHeading,
    StatusBadge,
    SurfaceCard,
    type StatusTone,
  } from "$lib/components/ui";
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

  const badge: { tone: StatusTone; label: string } = $derived(
    settled === undefined || checking
      ? { tone: "neutral", label: "Checking control plane…" }
      : settled.status.state === "connected"
        ? { tone: "ok", label: "Control plane connected" }
        : { tone: "error", label: settled.status.label },
  );

  const isConnected = $derived(settled?.status.state === "connected");
  const isDisconnected = $derived(settled?.status.state === "error");
  const cardClass = $derived(
    isDisconnected
      ? "flex min-h-[168px] flex-col justify-between opacity-75"
      : "flex min-h-[168px] flex-col justify-between",
  );

  function formatCheckedAt(iso: string): string {
    const parsed = new Date(iso);
    if (Number.isNaN(parsed.getTime())) {
      return iso;
    }
    return parsed.toLocaleTimeString([], {
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
      hour12: false,
    });
  }

  function retry() {
    if (!checking) {
      invalidate("ci:backend-status");
    }
  }
</script>

<PageHeader title="CI & Fleet Control Plane">
  Dispatch Nix builds, tests, fuzzing, and mutation sweeps across your connected machines.
  {#snippet status()}
    <div class="flex flex-wrap items-center gap-3">
      <StatusBadge {...badge} />
      {#if isDisconnected}
        <button
          type="button"
          onclick={retry}
          disabled={checking}
          class="shrink-0 rounded-control border border-border-default bg-surface-elevated
                 px-3 py-1.5 text-xs font-medium text-fg-primary transition-colors
                 hover:border-border-strong hover:bg-surface disabled:cursor-wait
                 disabled:opacity-70"
        >
          {checking ? "Checking..." : "Retry connection"}
        </button>
      {/if}
    </div>
  {/snippet}
</PageHeader>

{#if settled?.status.state === "error"}
  <section
    role="alert"
    aria-label="Control plane status notice"
    data-reason={settled.status.reasonCode}
    class="mt-6 flex flex-col justify-between gap-2 rounded-card border
           border-status-error-border bg-status-error-bg px-5 py-3.5
           sm:flex-row sm:items-center"
  >
    <div class="space-y-0.5">
      <p class="text-sm font-medium text-status-error-text">{settled.status.label}</p>
      <p class="text-xs text-fg-secondary">{settled.status.guidance}</p>
    </div>
    <p class="shrink-0 font-mono text-xs text-fg-secondary">
      Last checked
      <time datetime={settled.status.checkedAt}>{formatCheckedAt(settled.status.checkedAt)}</time>
    </p>
  </section>
{/if}

<section aria-label="Fleet Overview" class="mt-6 grid grid-cols-1 gap-5 md:grid-cols-3">
  <SurfaceCard class={cardClass}>
    <SectionHeading title="Machines">
      {#snippet icon()}
        <svg
          class="h-4 w-4"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="1.75"
          stroke-linecap="round"
          stroke-linejoin="round"
        >
          <rect width="20" height="8" x="2" y="3" rx="2" />
          <rect width="20" height="8" x="2" y="13" rx="2" />
          <line x1="6" x2="6.01" y1="7" y2="7" />
          <line x1="6" x2="6.01" y1="17" y2="17" />
        </svg>
      {/snippet}
    </SectionHeading>
    <p
      class={["mt-6 text-sm leading-relaxed", isConnected ? "text-fg-secondary" : "text-fg-muted"]}
    >
      {#if isConnected}
        No workers paired yet.
      {:else if isDisconnected}
        Status unavailable while disconnected.
      {:else}
        Checking control plane status…
      {/if}
    </p>
  </SurfaceCard>

  <SurfaceCard class={cardClass}>
    <SectionHeading title="Active Runs">
      {#snippet icon()}
        <svg
          class="h-4 w-4"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="1.75"
          stroke-linecap="round"
          stroke-linejoin="round"
        >
          <polyline points="22 12 18 12 15 21 9 3 6 12 2 12" />
        </svg>
      {/snippet}
    </SectionHeading>
    <p
      class={["mt-6 text-sm leading-relaxed", isConnected ? "text-fg-secondary" : "text-fg-muted"]}
    >
      {#if isConnected}
        Idle.
      {:else if isDisconnected}
        Status unavailable while disconnected.
      {:else}
        Checking control plane status…
      {/if}
    </p>
  </SurfaceCard>

  <SurfaceCard class={cardClass}>
    <SectionHeading title="Projects">
      {#snippet icon()}
        <svg
          class="h-4 w-4"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="1.75"
          stroke-linecap="round"
          stroke-linejoin="round"
        >
          <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
        </svg>
      {/snippet}
    </SectionHeading>
    <p
      class={["mt-6 text-sm leading-relaxed", isConnected ? "text-fg-secondary" : "text-fg-muted"]}
    >
      {#if isConnected}
        No projects registered yet.
      {:else if isDisconnected}
        Status unavailable while disconnected.
      {:else}
        Checking control plane status…
      {/if}
    </p>
  </SurfaceCard>
</section>
