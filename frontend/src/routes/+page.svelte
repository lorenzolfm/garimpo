<script lang="ts">
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import { invalidate } from "$app/navigation";
  import {
    type BackendStatus,
    deriveOverviewState,
    makeBackendErrorStatus,
    overviewBadgeState,
  } from "$lib/backend-status";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import LiveRefreshControl from "$lib/components/ui/LiveRefreshControl.svelte";
  import PageHeader from "$lib/components/ui/PageHeader.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import { createLivePoll } from "$lib/live-poll.svelte";
  import {
    deriveBriefingViewState,
    makeBriefingErrorState,
    type MorningBriefing,
  } from "$lib/morning-briefing";
  import MorningBriefingCards from "./MorningBriefingCards.svelte";
  import type { PageData } from "./$types";

  const REFRESH_MS = 10_000;

  let { data }: { data: PageData } = $props();

  let settled: { check: PageData["backend"]; status: BackendStatus } | undefined = $state.raw();
  let settledBriefing: { load: PageData["briefing"]; value: MorningBriefing } | undefined =
    $state.raw();
  let retrying = $state(false);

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
          poll.setRefreshFailed(false);
        }
      },
      (caught) => {
        console.error("Morning briefing stream failed:", caught);
        if (current) {
          poll.setRefreshFailed(true);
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
  const poll = createLivePoll({
    intervalMs: REFRESH_MS,
    refresh: async () => {
      await invalidate("garimpo:briefing");
    },
    errorMessage: "Refreshing morning briefing failed:",
    enabled: () => overview.kind === "connected",
    canRefresh: () => !retrying,
    baseStatus: () => (briefingState.kind === "ready" ? "live" : "connecting"),
  });

  async function retry() {
    if (checking || poll.refreshing) {
      return;
    }
    retrying = true;
    try {
      await invalidate("ci:backend-status");
      poll.setRefreshFailed(false);
    } catch (caught) {
      console.error("Control plane status retry failed:", caught);
      settled = { check: data.backend, status: makeBackendErrorStatus("unreachable") };
    } finally {
      retrying = false;
    }
  }
</script>

<PageHeader title="Morning Briefing">
  {#snippet status()}
    <div class="flex flex-wrap items-center gap-2.5">
      <StatusBadge {...overview.badge} state={overviewBadgeState(overview)} />
      {#if overview.kind === "connected"}
        <LiveRefreshControl
          paused={poll.paused}
          status={poll.status}
          refreshing={poll.refreshing}
          onToggle={poll.togglePause}
          onRefresh={() => void poll.refresh()}
        />
      {:else if overview.kind === "error"}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          onclick={retry}
          aria-disabled={overview.checking}
          class="shrink-0 aria-disabled:cursor-wait aria-disabled:opacity-70"
        >
          {overview.checking ? "Checking…" : "Retry connection"}
        </Button>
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
  retrying={poll.refreshing}
  onRetry={() => void poll.refresh()}
/>
