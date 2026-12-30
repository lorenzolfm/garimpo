<script lang="ts">
  import { afterNavigate, invalidate, replaceState } from "$app/navigation";
  import { navigating, page } from "$app/state";
  import PerformanceDashboard from "$lib/components/performance/PerformanceDashboard.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import {
    resolveActiveCheck,
    runRetryInvalidation,
    syncSelectedCheckQuery,
    windowOptions,
    type PerformanceDependency,
    type ProjectPerformanceView,
    type WindowDays,
  } from "$lib/performance";
  import type { Snippet } from "svelte";

  export type PerformanceDashboardHostHeaderContext = {
    statusIndicator: Snippet;
    windowButtons: Snippet;
    activeCheckName: string | null;
    isPending: boolean;
  };

  export type PerformanceDashboardHostBodyContext = {
    activeCheckName: string | null;
  };

  type Props = {
    dependency: PerformanceDependency;
    routeId: string;
    dataToken: unknown;
    windowDays: WindowDays;
    selectedCheck: string | null;
    performance: ProjectPerformanceView | null;
    errorProblem: string | null;
    onSelectWindow: (days: WindowDays, activeCheckName: string | null) => void;
    header: Snippet<[PerformanceDashboardHostHeaderContext]>;
    beforeDashboard?: Snippet<[PerformanceDashboardHostBodyContext]>;
    empty?: Snippet;
  };

  let {
    dependency,
    routeId,
    dataToken,
    windowDays,
    selectedCheck,
    performance,
    errorProblem,
    onSelectWindow,
    header,
    beforeDashboard,
    empty,
  }: Props = $props();

  let localCheckSelection = $state<string | null>(null);
  let retryFailure = $state.raw<{ token: unknown; message: string } | null>(null);

  afterNavigate(() => {
    localCheckSelection = null;
    retryFailure = null;
  });

  const serverSelectedCheck = $derived(selectedCheck);
  const selectedCheckName = $derived(localCheckSelection ?? serverSelectedCheck);
  const activeCheck = $derived(
    performance ? resolveActiveCheck(performance.checkDurationSeries, selectedCheckName) : null,
  );
  const resolvedCheckName = $derived(activeCheck?.checkName ?? selectedCheckName);

  let retrying = $state(false);
  const isPending = $derived(navigating.to?.route.id === routeId || retrying);

  function selectCheck(checkName: string): void {
    if (performance === null) return;
    syncSelectedCheckQuery({
      checkName,
      checkDurationSeries: performance.checkDurationSeries,
      selectedCheckName,
      currentUrl: page.url,
      pageState: page.state,
      onSelect: (nextCheck) => {
        localCheckSelection = nextCheck;
      },
      replaceState,
    });
  }

  async function retry(): Promise<void> {
    const attemptToken = dataToken;
    await runRetryInvalidation({
      isPending,
      dependency,
      invalidate,
      setRetrying: (value) => {
        retrying = value;
      },
      clearFailure: () => {
        retryFailure = null;
      },
      onFailure: (message) => {
        if (dataToken === attemptToken) {
          retryFailure = { token: attemptToken, message };
        }
      },
    });
  }
</script>

{#snippet statusIndicator()}
  <span
    role="status"
    aria-live="polite"
    class={isPending ? "font-mono text-xs text-fg-muted" : "sr-only"}
  >
    {isPending ? "Updating…" : ""}
  </span>
{/snippet}

{#snippet windowButtons()}
  <div class="inline-flex gap-1" role="group" aria-label="Time window">
    {#each windowOptions() as days (days)}
      <Button
        type="button"
        variant="secondary"
        size="sm"
        onclick={() => onSelectWindow(days, resolvedCheckName)}
        aria-pressed={windowDays === days}
        class="font-mono aria-pressed:border-fg-primary aria-pressed:bg-surface-elevated
               aria-pressed:font-semibold"
      >
        {days}d
      </Button>
    {/each}
  </div>
{/snippet}

<section class="space-y-8" aria-busy={isPending}>
  {@render header({
    statusIndicator,
    windowButtons,
    activeCheckName: resolvedCheckName,
    isPending,
  })}

  {#if beforeDashboard}
    {@render beforeDashboard({ activeCheckName: resolvedCheckName })}
  {/if}

  {#if errorProblem !== null}
    {@const activeProblem =
      retryFailure !== null && retryFailure.token === dataToken
        ? retryFailure.message
        : errorProblem}
    <AlertBanner tone="error">
      Could not load performance data: {activeProblem}
      {#snippet action()}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          onclick={retry}
          aria-disabled={isPending}
          class="aria-disabled:cursor-wait aria-disabled:opacity-70"
        >
          {retrying ? "Retrying…" : "Retry"}
        </Button>
      {/snippet}
    </AlertBanner>
  {:else if performance !== null}
    <PerformanceDashboard {performance} {activeCheck} {isPending} onSelectCheck={selectCheck} />
  {:else if empty}
    {@render empty()}
  {/if}
</section>
