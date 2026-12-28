<script lang="ts">
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import { invalidate } from "$app/navigation";
  import {
    type BackendStatus,
    deriveOverviewState,
    makeBackendErrorStatus,
  } from "$lib/backend-status";
  import {
    AlertBanner,
    LiveRefreshControl,
    PageHeader,
    StatusBadge,
    type LiveRefreshStatus,
  } from "$lib/components/ui";
  import {
    deriveBriefingViewState,
    makeBriefingErrorState,
    type MorningBriefing,
  } from "$lib/morning-briefing";
  import MorningBriefingCards from "./MorningBriefingCards.svelte";
  import { startVisibilityPoll } from "$lib/visibility-poll";
  import type { PageData } from "./$types";

  const REFRESH_MS = 10_000;

  let { data }: { data: PageData } = $props();

  let settled: { check: PageData["backend"]; status: BackendStatus } | undefined = $state.raw();
  let settledBriefing: { load: PageData["briefing"]; value: MorningBriefing } | undefined =
    $state.raw();
  let retrying = $state(false);
  let paused = $state(false);
  let refreshing = $state(false);
  let refreshFailed = $state(false);

  const checking = $derived(
    retrying || (settled?.status.state !== "connected" && settled?.check !== data.backend),
  );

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

  $effect(() => {
    const load = data.briefing;
    if (load === undefined) {
      return;
    }
    let current = true;
    load.then(
      (value) => {
        if (current) {
          settledBriefing = { load, value };
          refreshFailed = false;
        }
      },
      (caught) => {
        console.error("Morning briefing stream failed:", caught);
        if (current) {
          refreshFailed = true;
          settledBriefing = {
            load,
            value: makeBriefingErrorState(
              "Could not load morning briefing data. Try refreshing.",
              new Date().toISOString(),
            ),
          };
        }
      },
    );
    return () => {
      current = false;
    };
  });

  const overview = $derived(deriveOverviewState(settled?.status, checking));
  const briefingState = $derived(deriveBriefingViewState(overview.kind, settledBriefing?.value));
  const refreshStatus = $derived<LiveRefreshStatus>(
    refreshFailed ? "retrying" : briefingState.kind === "ready" ? "live" : "connecting",
  );

  async function refreshBriefing() {
    if (refreshing || retrying) {
      return;
    }
    refreshing = true;
    try {
      await invalidate("garimpo:briefing");
      refreshFailed = false;
    } catch (caught) {
      console.error("Refreshing morning briefing failed:", caught);
      refreshFailed = true;
    } finally {
      refreshing = false;
    }
  }

  function togglePause() {
    paused = !paused;
    if (!paused) {
      void refreshBriefing();
    }
  }

  $effect(() => {
    if (paused || overview.kind !== "connected") {
      return;
    }
    return startVisibilityPoll({
      intervalMs: REFRESH_MS,
      tick: refreshBriefing,
    });
  });

  async function retry() {
    if (checking || refreshing) {
      return;
    }
    retrying = true;
    try {
      await invalidate("ci:backend-status");
      refreshFailed = false;
    } catch (caught) {
      console.error("Control plane status retry failed:", caught);
      settled = { check: data.backend, status: makeBackendErrorStatus("unreachable") };
    } finally {
      retrying = false;
    }
  }
</script>

<PageHeader title="Morning Briefing">
  Live fleet capacity, active runs, default-branch health, insights, sentinel alerts, and upcoming
  scheduled windows.
  {#snippet status()}
    <div class="flex flex-wrap items-center gap-3">
      <StatusBadge {...overview.badge} />
      {#if overview.kind === "connected"}
        <LiveRefreshControl
          {paused}
          status={refreshStatus}
          onToggle={togglePause}
          onRefresh={() => void refreshBriefing()}
        />
      {:else if overview.kind === "error"}
        <button
          type="button"
          onclick={retry}
          aria-disabled={overview.checking}
          class="shrink-0 rounded-control border border-border-control bg-surface-elevated
                 px-3 py-1.5 text-xs font-medium text-fg-primary transition-colors
                 hover:border-fg-secondary hover:bg-surface aria-disabled:cursor-wait
                 aria-disabled:opacity-70"
        >
          {overview.checking ? "Checking…" : "Retry connection"}
        </button>
      {/if}
    </div>
  {/snippet}
</PageHeader>

{#if overview.kind === "error"}
  <AlertBanner
    tone="error"
    aria-label="Control plane status notice"
    data-reason={overview.status.reasonCode}
    class="mt-6 flex flex-col justify-between gap-2 sm:flex-row sm:items-center"
  >
    <div class="space-y-0.5">
      <p class="text-sm font-medium text-status-error-text">{overview.status.label}</p>
      <p class="text-xs text-fg-secondary">{overview.status.guidance}</p>
    </div>
    <p class="shrink-0 font-mono text-xs text-fg-secondary">
      Last checked
      <RelativeTime iso={overview.status.checkedAt} />
    </p>
  </AlertBanner>
{/if}

<MorningBriefingCards
  state={briefingState}
  retrying={refreshing}
  onRetry={() => void refreshBriefing()}
/>
