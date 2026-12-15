<script lang="ts">
  import { invalidate } from "$app/navigation";
  import {
    type BackendStatus,
    deriveOverviewState,
    formatCheckedAt,
    makeBackendErrorStatus,
  } from "$lib/backend-status";
  import { PageHeader, SectionHeading, StatusBadge, SurfaceCard } from "$lib/components/ui";
  import type { PageData } from "./$types";

  let { data }: { data: PageData } = $props();

  let settled: { check: PageData["backend"]; status: BackendStatus } | undefined = $state.raw();
  let retrying = $state(false);
  const checking = $derived(retrying || settled?.check !== data.backend);

  $effect(() => {
    const check = data.backend;
    let current = true;
    check.then(
      (status) => {
        if (current) {
          settled = { check, status };
        }
      },
      (caught) => {
        console.error("Control plane status stream failed:", caught);
        if (current) {
          settled = { check, status: makeBackendErrorStatus("unreachable") };
        }
      },
    );
    return () => {
      current = false;
    };
  });

  const overview = $derived(deriveOverviewState(settled?.status, checking));
  const cardClass = $derived(
    overview.kind === "error"
      ? "flex min-h-[168px] flex-col justify-between opacity-75"
      : "flex min-h-[168px] flex-col justify-between",
  );
  const cardTextTone = $derived(
    overview.kind === "connected" ? "text-fg-secondary" : "text-fg-muted",
  );

  async function retry() {
    if (checking) {
      return;
    }
    retrying = true;
    try {
      await invalidate("ci:backend-status");
    } catch (caught) {
      console.error("Control plane status retry failed:", caught);
      settled = { check: data.backend, status: makeBackendErrorStatus("unreachable") };
    } finally {
      retrying = false;
    }
  }
</script>

<PageHeader title="CI & Fleet Control Plane">
  Dispatch Nix builds, tests, fuzzing, and mutation sweeps across your connected machines.
  {#snippet status()}
    <div class="flex flex-wrap items-center gap-3">
      <StatusBadge {...overview.badge} />
      {#if overview.kind === "error"}
        <button
          type="button"
          onclick={retry}
          aria-disabled={overview.checking}
          class="shrink-0 rounded-control border border-border-default bg-surface-elevated
                 px-3 py-1.5 text-xs font-medium text-fg-primary transition-colors
                 hover:border-border-strong hover:bg-surface aria-disabled:cursor-wait
                 aria-disabled:opacity-70"
        >
          {overview.checking ? "Checking…" : "Retry connection"}
        </button>
      {/if}
    </div>
  {/snippet}
</PageHeader>

{#if overview.kind === "error"}
  <section
    role="alert"
    aria-label="Control plane status notice"
    data-reason={overview.status.reasonCode}
    class="mt-6 flex flex-col justify-between gap-2 rounded-card border
           border-status-error-border bg-status-error-bg px-5 py-3.5
           sm:flex-row sm:items-center"
  >
    <div class="space-y-0.5">
      <p class="text-sm font-medium text-status-error-text">{overview.status.label}</p>
      <p class="text-xs text-fg-secondary">{overview.status.guidance}</p>
    </div>
    <p class="shrink-0 font-mono text-xs text-fg-secondary">
      Last checked
      <time datetime={overview.status.checkedAt}>
        {formatCheckedAt(overview.status.checkedAt)}
      </time>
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
    <p class={["mt-6 text-sm leading-relaxed", cardTextTone]}>
      {#if overview.kind === "connected"}
        No workers paired yet.
      {:else if overview.kind === "error"}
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
    <p class={["mt-6 text-sm leading-relaxed", cardTextTone]}>
      {#if overview.kind === "connected"}
        Idle.
      {:else if overview.kind === "error"}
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
    <p class={["mt-6 text-sm leading-relaxed", cardTextTone]}>
      {#if overview.kind === "connected"}
        No projects registered yet.
      {:else if overview.kind === "error"}
        Status unavailable while disconnected.
      {:else}
        Checking control plane status…
      {/if}
    </p>
  </SurfaceCard>
</section>
