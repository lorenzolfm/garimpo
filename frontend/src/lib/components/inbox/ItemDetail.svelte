<script lang="ts">
  import { enhance, type SubmitFunction } from "$app/forms";
  import { goto } from "$app/navigation";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TabList from "$lib/components/ui/TabList.svelte";
  import { canCheckNow, planEdit, type PlanEdit } from "$lib/fix-check";
  import { itemHref } from "$lib/inbox";
  import {
    ITEM_TABS,
    neighbourOfKey,
    originText,
    startText,
    type ItemTabName,
    type ItemView,
    type SolutionView,
  } from "$lib/inbox-item";
  import { ssrOptionalInboxPanels, type PreloadedInboxPanels } from "$lib/inbox-ssr-panels";
  import { assertInvariant } from "$lib/invariant";
  import { hasExternalOpenDialog, isEditableTarget } from "$lib/keyboard-shortcuts";
  import { createLazyComponentController, type LazyComponentState } from "$lib/lazy-component";
  import { optionOfKey } from "$lib/solutions";
  import { onDestroy, tick, untrack } from "svelte";
  import ItemHeader from "./ItemHeader.svelte";
  import SolutionCard, { type PromptDraft } from "./SolutionCard.svelte";

  interface Props {
    item: ItemView;
    now: number;
    preloadedPanels?: PreloadedInboxPanels;
    problem?: string;
    message?: string;
  }

  let { item, now, preloadedPanels, problem, message }: Props = $props();

  const uid = $props.id();
  const ready = $derived(item.start.kind === "ready" ? item.start.ready : null);
  const issue = $derived(item.member.issueUrl);
  const hasIssue = $derived(item.member.issueUrl !== null);
  const plan = $derived.by(() => {
    if (item.plan === null) {
      return null;
    }
    return planEdits?.digest === item.plan.digest ? planEdits : planEdit(item.plan);
  });
  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";

  const facts = $derived(item.sources);
  let tab = $state<ItemTabName>("solutions");
  let edits = $state<Record<string, Partial<PromptDraft>>>({});
  let startingOption = $state<number | null>(null);
  let isCheckingNow = $state(false);
  let planEdits = $state<PlanEdit | null>(null);
  let pendingSourceFocusId = $state<string | null>(null);
  let sourceFocusGeneration = 0;
  function createReactiveLazyComponent<T>(
    label: string,
    load: () => Promise<{ readonly default: T }>,
    initial: T | null = null,
  ) {
    const controller = createLazyComponentController<T>({
      label,
      load,
      initial,
      onStateChange: (next) => {
        state = next;
      },
    });
    let state = $state.raw<LazyComponentState<T>>(controller.getState());

    return {
      get state() {
        return state;
      },
      ensure: controller.ensure,
      retry: controller.retry,
      resetFailed: controller.resetFailed,
      seed: controller.seed,
      dispose: controller.dispose,
    };
  }

  const initialOptionalPanels = untrack(() => preloadedPanels ?? ssrOptionalInboxPanels);

  const fixPlanLoader = createReactiveLazyComponent(
    "fix plan",
    () => import("./FixPlan.svelte"),
    initialOptionalPanels.fixPlan,
  );
  const fixResultLoader = createReactiveLazyComponent(
    "fix result",
    () => import("./FixResult.svelte"),
    initialOptionalPanels.fixResult,
  );
  const itemActivityLoader = createReactiveLazyComponent(
    "activity",
    () => import("./ItemActivity.svelte"),
    ssrOptionalInboxPanels.itemActivity,
  );
  const itemEvidenceLoader = createReactiveLazyComponent(
    "evidence",
    () => import("./ItemEvidence.svelte"),
    ssrOptionalInboxPanels.itemEvidence,
  );
  const allLazyLoaders = [
    fixPlanLoader,
    fixResultLoader,
    itemActivityLoader,
    itemEvidenceLoader,
  ] as const;

  onDestroy(() => {
    for (const loader of allLazyLoaders) {
      loader.dispose();
    }
  });

  $effect.pre(() => {
    if (!preloadedPanels) {
      return;
    }
    fixPlanLoader.seed(preloadedPanels.fixPlan);
    fixResultLoader.seed(preloadedPanels.fixResult);
  });

  $effect(() => {
    if (item.plan && plan) {
      fixPlanLoader.ensure();
    }
  });

  $effect(() => {
    if (item.fix) {
      fixResultLoader.ensure();
    }
  });

  $effect(() => {});

  $effect(() => {
    if (tab === "activity") {
      itemActivityLoader.ensure();
    }
    if (tab === "evidence") {
      itemEvidenceLoader.ensure();
    }
  });

  $effect(() => {
    const targetId = pendingSourceFocusId;
    if (targetId === null) {
      return;
    }
    if (tab !== "evidence") {
      pendingSourceFocusId = null;
      return;
    }
    if (itemEvidenceLoader.state.kind !== "loaded") {
      return;
    }
    const generation = sourceFocusGeneration;
    pendingSourceFocusId = null;
    void tick().then(() => {
      if (tab === "evidence" && sourceFocusGeneration === generation) {
        document.getElementById(`source-${targetId}`)?.focus();
      }
    });
  });

  function draftOf(solution: SolutionView): PromptDraft {
    const { issueTitle, issueBody } = solution;
    return { title: issueTitle, body: issueBody, ...edits[solution.option] };
  }

  function submitting(solution: SolutionView): SubmitFunction {
    return () => {
      startingOption = solution.option;
      return async ({ update }) => {
        try {
          await update({ reset: false });
        } finally {
          startingOption = null;
        }
      };
    };
  }

  const checkingNow: SubmitFunction = ({ cancel }) => {
    if (isCheckingNow) {
      cancel();
      return;
    }
    isCheckingNow = true;
    return async ({ update }) => {
      try {
        await update({ reset: false });
      } finally {
        assertInvariant(isCheckingNow, "checkingNow must own pending state");
        isCheckingNow = false;
      }
    };
  };

  const answering: SubmitFunction = () => {
    return ({ update }) => update({ reset: false });
  };

  async function openSolution(index: number) {
    sourceFocusGeneration += 1;
    pendingSourceFocusId = null;
    tab = "solutions";
    const generation = sourceFocusGeneration;
    await tick();
    if (tab !== "solutions" || sourceFocusGeneration !== generation) {
      return;
    }
    const card = document.getElementById(`solution-${index + 1}`);
    card?.focus({ preventScroll: true });
    card?.scrollIntoView();
  }

  async function openSource(id: string) {
    sourceFocusGeneration += 1;
    tab = "evidence";
    pendingSourceFocusId = id;
    itemEvidenceLoader.ensure();
  }

  async function handleKeydown(event: KeyboardEvent) {
    if (
      event.defaultPrevented ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey ||
      isEditableTarget(event.target) ||
      hasExternalOpenDialog(document, null)
    ) {
      return;
    }
    const neighbour = neighbourOfKey(event.key, item);
    if (neighbour !== null) {
      event.preventDefault();
      await goto(itemHref(neighbour));
      return;
    }
    const solution = optionOfKey(event.key, item.solutions.length);
    if (solution !== null) {
      event.preventDefault();
      await openSolution(solution);
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#snippet lazyPanelFallback(label: string, state: LazyComponentState<unknown>, onRetry: () => void)}
  {#if state.kind === "failed"}
    <AlertBanner tone="error" title={`Could not load ${label}`}>
      {#snippet action()}
        <Button type="button" size="sm" variant="secondary" onclick={onRetry}>Retry</Button>
      {/snippet}
      <p>The {label} panel failed to load. Check your connection and try again.</p>
    </AlertBanner>
  {:else}
    <p role="status" class="text-xs text-fg-muted">Loading {label}…</p>
  {/if}
{/snippet}

<div class="space-y-6">
  <ItemHeader {item} {now} onsource={openSource} onsolution={openSolution} />

  {#if problem}
    <AlertBanner>{problem}</AlertBanner>
  {:else if message}
    <AlertBanner tone="ok">{message}</AlertBanner>
  {/if}
  {#if issue}
    <AlertBanner tone="ok">
      It is on GitHub: <a class={link} href={issue} rel="noopener noreferrer">open the issue</a>
    </AlertBanner>
  {/if}

  {#if item.fix}
    {#if fixResultLoader.state.kind === "loaded"}
      {@const FixResultView = fixResultLoader.state.component}
      <FixResultView
        fix={item.fix}
        canCheck={canCheckNow(item.fix, hasIssue)}
        onanswer={answering}
      />
    {:else}
      {@render lazyPanelFallback("fix result", fixResultLoader.state, fixResultLoader.retry)}
    {/if}
  {:else if canCheckNow(null, hasIssue)}
    <form method="POST" action="?/checkNow" use:enhance={checkingNow} class="space-y-2">
      <p class="max-w-3xl text-sm text-fg-secondary">
        Has the fix already taken effect? garimpo can check it, but it didn't read the values
        before.
      </p>
      <Button
        type="submit"
        variant="secondary"
        size="sm"
        class="min-h-11 sm:min-h-9"
        disabled={isCheckingNow}
      >
        Check now
      </Button>
    </form>
  {/if}

  <div class="space-y-5">
    <TabList
      label="About this item"
      items={ITEM_TABS}
      bind:value={tab}
      tabIdPrefix={`${uid}-tab`}
      panelIdPrefix={`${uid}-panel`}
    />

    <div
      role="tabpanel"
      id={`${uid}-panel-solutions`}
      aria-labelledby={`${uid}-tab-solutions`}
      hidden={tab !== "solutions"}
      class="space-y-5"
    >
      <h2 id="solutions" class="sr-only">Solutions</h2>
      <div class="max-w-3xl space-y-1 text-sm text-fg-secondary">
        <p>{originText(item.origin)}</p>
        {#if ready}
          <p>
            {startText(ready)}
            {#if ready.labels.length > 0}Labels: {ready.labels.join(", ")}.{/if}
            Nothing is sent before that.
          </p>
        {:else if item.start.kind === "blocked"}
          <p>You can't start it: {item.start.reason}</p>
        {/if}
      </div>
      {#if item.plan && plan}
        {#if fixPlanLoader.state.kind === "loaded"}
          {@const FixPlanView = fixPlanLoader.state.component}
          <FixPlanView plan={item.plan} edit={plan} onedit={(edit) => (planEdits = edit)} />
        {:else}
          {@render lazyPanelFallback("fix plan", fixPlanLoader.state, fixPlanLoader.retry)}
        {/if}
      {/if}
      {#each item.solutions as solution, index (solution.option)}
        <SolutionCard
          {solution}
          {index}
          count={item.solutions.length}
          isRecommended={item.noRecommendation === null}
          {ready}
          draft={draftOf(solution)}
          isEdited={edits[solution.option] !== undefined}
          isChosen={item.chosen === solution.option}
          isPending={startingOption === solution.option}
          {plan}
          onedit={(change) => {
            const key = solution.option;
            edits[key] = { ...edits[key], ...change };
          }}
          onreset={() => delete edits[solution.option]}
          onstart={submitting(solution)}
        />
      {/each}
    </div>

    <div
      role="tabpanel"
      id={`${uid}-panel-activity`}
      aria-labelledby={`${uid}-tab-activity`}
      hidden={tab !== "activity"}
    >
      <SurfaceCard as="section" ariaLabelledby={`${uid}-activity`} class="space-y-4">
        <h2 id={`${uid}-activity`} class="text-lg font-semibold tracking-tight">Activity</h2>
        {#if itemActivityLoader.state.kind === "loaded"}
          {@const ItemActivityView = itemActivityLoader.state.component}
          <ItemActivityView summary={item.activity} events={item.events} {now} />
        {:else if tab === "activity"}
          {@render lazyPanelFallback(
            "activity",
            itemActivityLoader.state,
            itemActivityLoader.retry,
          )}
        {/if}
      </SurfaceCard>
    </div>

    <div
      role="tabpanel"
      id={`${uid}-panel-evidence`}
      aria-labelledby={`${uid}-tab-evidence`}
      hidden={tab !== "evidence"}
    >
      <SurfaceCard as="section" ariaLabelledby={`${uid}-evidence`} class="space-y-4">
        <h2 id={`${uid}-evidence`} class="text-lg font-semibold tracking-tight">Evidence</h2>
        {#if itemEvidenceLoader.state.kind === "loaded"}
          {@const ItemEvidenceView = itemEvidenceLoader.state.component}
          <ItemEvidenceView sources={facts} chart={item.chart} {now} />
        {:else if tab === "evidence"}
          {@render lazyPanelFallback(
            "evidence",
            itemEvidenceLoader.state,
            itemEvidenceLoader.retry,
          )}
        {/if}
      </SurfaceCard>
    </div>
  </div>
</div>
