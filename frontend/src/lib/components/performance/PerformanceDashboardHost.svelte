<script lang="ts">
  import { afterNavigate, invalidate, replaceState } from "$app/navigation";
  import { navigating, page } from "$app/state";
  import PerformanceDashboard from "$lib/components/performance/PerformanceDashboard.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import { assertInvariant, assertNever } from "$lib/invariant";
  import {
    performanceRouteId,
    resolveActiveCheck,
    runRetryInvalidation,
    syncSelectedCheckQuery,
    windowOptions,
    type PerformanceDependency,
    type ProjectPerformanceView,
    type WindowDays,
  } from "$lib/performance";
  import { onDestroy, type Snippet } from "svelte";

  export type PerformanceDashboardHostHeaderContext = {
    statusIndicator: Snippet;
    windowButtons: Snippet;
  };

  export type PerformanceDashboardHostBodyContext = {
    activeCheckName: string | null;
  };

  export type PerformanceDashboardHostState =
    | {
        readonly kind: "ready";
        readonly performance: ProjectPerformanceView;
        readonly selectedCheck: string | null;
      }
    | {
        readonly kind: "error";
        readonly problem: string;
        readonly selectedCheck: string | null;
      }
    | {
        readonly kind: "empty";
        readonly content: Snippet;
      };

  type Props = {
    dependency: PerformanceDependency;
    dataToken: unknown;
    windowDays: WindowDays;
    state: PerformanceDashboardHostState;
    onSelectWindow: (days: WindowDays, activeCheckName: string | null) => void;
    header: Snippet<[PerformanceDashboardHostHeaderContext]>;
    beforeDashboard?: Snippet<[PerformanceDashboardHostBodyContext]>;
  };

  let {
    dependency,
    dataToken,
    windowDays,
    state: hostState,
    onSelectWindow,
    header,
    beforeDashboard,
  }: Props = $props();

  let localCheckSelection = $state<string | null>(null);
  let retryFailure = $state.raw<{ token: unknown; message: string } | null>(null);
  let retrying = $state(false);
  let retryAttempt = 0;

  afterNavigate(() => {
    localCheckSelection = null;
    retryFailure = null;
    retryAttempt += 1;
    retrying = false;
  });

  onDestroy(() => {
    retryAttempt += 1;
  });

  function assertSelectedCheck(value: string | null): void {
    assertInvariant(
      value === null || (typeof value === "string" && value.trim().length > 0),
      "selectedCheck must be null or a non-empty string",
    );
  }

  const routeId = $derived(performanceRouteId(dependency));

  const validatedState = $derived.by((): PerformanceDashboardHostState => {
    assertInvariant(
      windowOptions().includes(windowDays),
      `invalid windowDays: ${String(windowDays)}`,
    );
    assertInvariant(
      hostState !== null && typeof hostState === "object",
      "host state must be an object",
    );
    switch (hostState.kind) {
      case "ready":
        assertInvariant(
          hostState.performance !== null && typeof hostState.performance === "object",
          "ready host state requires performance data",
        );
        assertSelectedCheck(hostState.selectedCheck);
        return hostState;
      case "error":
        assertInvariant(
          typeof hostState.problem === "string" && hostState.problem.trim().length > 0,
          "error host state requires a non-empty problem message",
        );
        assertSelectedCheck(hostState.selectedCheck);
        return hostState;
      case "empty":
        assertInvariant(
          typeof hostState.content === "function",
          "empty host state requires a content snippet",
        );
        return hostState;
      default:
        return assertNever(hostState, "PerformanceDashboardHostState");
    }
  });

  const selectedCheckName = $derived.by((): string | null => {
    if (validatedState.kind === "empty") return null;
    return localCheckSelection ?? validatedState.selectedCheck;
  });

  const activeCheck = $derived(
    validatedState.kind === "ready"
      ? resolveActiveCheck(validatedState.performance.checkDurationSeries, selectedCheckName)
      : null,
  );

  const resolvedCheckName = $derived(activeCheck?.checkName ?? selectedCheckName);

  const isPending = $derived(navigating.to?.route.id === routeId || retrying);

  function selectCheck(checkName: string): void {
    assertInvariant(
      validatedState.kind === "ready",
      "selectCheck is only valid when host state is ready",
    );
    assertInvariant(
      typeof checkName === "string" && checkName.trim().length > 0,
      "checkName must be a non-empty string",
    );
    syncSelectedCheckQuery({
      checkName,
      checkDurationSeries: validatedState.performance.checkDurationSeries,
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
    assertInvariant(
      validatedState.kind === "error",
      "retry is only valid when host state is error",
    );
    if (isPending) return;
    const attempt = ++retryAttempt;
    const attemptToken = dataToken;
    await runRetryInvalidation({
      isPending,
      dependency,
      invalidate,
      setRetrying: (value) => {
        if (retryAttempt === attempt) {
          retrying = value;
        }
      },
      clearFailure: () => {
        if (retryAttempt === attempt) {
          retryFailure = null;
        }
      },
      onFailure: (message) => {
        if (retryAttempt === attempt && dataToken === attemptToken) {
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
  {@render header({ statusIndicator, windowButtons })}

  {#if beforeDashboard}
    {@render beforeDashboard({ activeCheckName: resolvedCheckName })}
  {/if}

  {#if validatedState.kind === "error"}
    {@const activeProblem =
      retryFailure !== null && retryFailure.token === dataToken
        ? retryFailure.message
        : validatedState.problem}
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
  {:else if validatedState.kind === "ready"}
    <PerformanceDashboard
      performance={validatedState.performance}
      {activeCheck}
      {isPending}
      onSelectCheck={selectCheck}
    />
  {:else}
    {@render validatedState.content()}
  {/if}
</section>
