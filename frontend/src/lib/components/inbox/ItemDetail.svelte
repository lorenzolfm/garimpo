<script lang="ts">
  import { deserialize, enhance, type SubmitFunction } from "$app/forms";
  import { goto, invalidate } from "$app/navigation";
  import SuggestionProgress from "$lib/components/loops/SuggestionProgress.svelte";
  import { AlertBanner, Button, SurfaceCard, TabList } from "$lib/components/ui";
  import { versionToStart, type DesignVersionView } from "$lib/design-canvas";
  import { canCheckNow, planEdit, type PlanEdit } from "$lib/fix-check";
  import { INBOX_KINDS, itemHref, labelIn } from "$lib/inbox";
  import {
    ITEM_TABS,
    RUNBOOK_SOURCE,
    STARTED_POLLS_MAX,
    STARTED_POLL_MS,
    needsStepUp,
    neighbourOfKey,
    originText,
    startText,
    type ItemTabName,
    type ItemView,
    type SolutionView,
  } from "$lib/inbox-item";
  import {
    ssrOptionalInboxPanels,
    type PreloadedInboxDesignPanels,
    type StepUpModalComponent,
  } from "$lib/inbox-ssr-panels";
  import { assertInvariant } from "$lib/invariant";
  import { hasExternalOpenDialog, isEditableTarget } from "$lib/keyboard-shortcuts";
  import { createLazyComponentController, type LazyComponentState } from "$lib/lazy-component";
  import { optionOfKey, type SuggestionDetailView } from "$lib/loops";
  import { readFilingOutcome } from "$lib/sentinel";
  import { StepUpActionError, type PasskeyEnrollment, type StepUpPayload } from "$lib/step-up";
  import { startVisibilityPoll } from "$lib/visibility-poll";
  import { onDestroy, tick, untrack } from "svelte";
  import ItemHeader from "./ItemHeader.svelte";
  import SolutionCard, { type PromptDraft } from "./SolutionCard.svelte";

  interface Props {
    item: ItemView;
    suggestion: SuggestionDetailView | null;
    hasFailed: boolean;
    now: number;
    passkeyEnrollment: PasskeyEnrollment | null;
    totpEnabled: boolean;
    preloadedDesignPanels?: PreloadedInboxDesignPanels;
    problem?: string;
    message?: string;
  }

  let {
    item,
    suggestion,
    hasFailed,
    now,
    passkeyEnrollment,
    totpEnabled,
    preloadedDesignPanels,
    problem,
    message,
  }: Props = $props();

  const uid = $props.id();
  const design = $derived(suggestion?.design ?? null);
  const ready = $derived(item.start.kind === "ready" ? item.start.ready : null);
  const isQueued = $derived(item.start.kind === "queued");
  const issue = $derived(suggestion === null ? item.member.issueUrl : null);
  const hasIssue = $derived(item.member.issueUrl !== null);
  const plan = $derived.by(() => {
    if (item.plan === null) {
      return null;
    }
    return planEdits?.digest === item.plan.digest ? planEdits : planEdit(item.plan);
  });
  const runbook = $derived(item.sources.find(({ id }) => id === RUNBOOK_SOURCE) ?? null);
  const isRunbookASolution = $derived(item.solutions.some((solution) => solution.isRunbook));
  const facts = $derived(item.sources.filter((source) => source !== runbook));
  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";

  let tab = $state<ItemTabName>("solutions");
  let edits = $state<Record<string, Partial<PromptDraft>>>({});
  let startingOption = $state<number | null>(null);
  let isCheckingNow = $state(false);
  let planEdits = $state<PlanEdit | null>(null);
  let toConfirm = $state<{ action: "start" | "answerFix"; form: FormData; title: string } | null>(
    null,
  );
  let pendingSourceFocusId = $state<string | null>(null);
  let stepUpTriggerEl: HTMLElement | null = null;
  let isPollingPaused = $state(false);
  let pickedOption = $state(untrack(() => item.chosen ?? item.recommended));
  let picks = $state<Record<number, string>>(
    untrack(() => {
      const first =
        design && (design.chosenVersion ?? versionToStart(design, pickedOption, {})?.publicId);
      return first ? { [pickedOption]: first } : {};
    }),
  );

  function createReactiveLazyComponent<T>(
    label: string,
    load: () => Promise<{ readonly default: T }>,
    initial: T | null = null,
  ) {
    let state = $state.raw<LazyComponentState<T>>(
      initial !== null ? { kind: "loaded", component: initial } : { kind: "idle" },
    );
    const controller = createLazyComponentController<T>({
      label,
      load,
      initial,
      onStateChange: (next) => {
        state = next;
      },
    });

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

  const initialDesignCanvas = untrack(
    () => preloadedDesignPanels?.designCanvas ?? ssrOptionalInboxPanels.designCanvas,
  );
  const initialDesignSystem = untrack(
    () => preloadedDesignPanels?.designSystem ?? ssrOptionalInboxPanels.designSystem,
  );

  const designCanvasLoader = createReactiveLazyComponent(
    "design canvas",
    () => import("$lib/components/loops/DesignCanvas.svelte"),
    initialDesignCanvas,
  );
  const designSystemLoader = createReactiveLazyComponent(
    "design system",
    () => import("$lib/components/loops/DesignSystem.svelte"),
    initialDesignSystem,
  );
  const suggestionEvidenceLoader = createReactiveLazyComponent(
    "suggestion evidence",
    () => import("$lib/components/loops/SuggestionEvidence.svelte"),
    ssrOptionalInboxPanels.suggestionEvidence,
  );
  const fixPlanLoader = createReactiveLazyComponent(
    "fix plan",
    () => import("./FixPlan.svelte"),
    ssrOptionalInboxPanels.fixPlan,
  );
  const fixResultLoader = createReactiveLazyComponent(
    "fix result",
    () => import("./FixResult.svelte"),
    ssrOptionalInboxPanels.fixResult,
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
  const runbookLoader = createReactiveLazyComponent(
    "runbook",
    () => import("./Runbook.svelte"),
    ssrOptionalInboxPanels.runbook,
  );
  const stepUpModalLoader = createReactiveLazyComponent<StepUpModalComponent>(
    "verification dialog",
    () => import("$lib/components/StepUpModal.svelte"),
  );

  const allLazyLoaders = [
    designCanvasLoader,
    designSystemLoader,
    suggestionEvidenceLoader,
    fixPlanLoader,
    fixResultLoader,
    itemActivityLoader,
    itemEvidenceLoader,
    runbookLoader,
    stepUpModalLoader,
  ] as const;

  onDestroy(() => {
    for (const loader of allLazyLoaders) {
      loader.dispose();
    }
  });

  function focusDialogOnMount(node: HTMLElement) {
    node.focus();
  }

  function captureStepUpTrigger() {
    if (typeof document !== "undefined" && document.activeElement instanceof HTMLElement) {
      stepUpTriggerEl = document.activeElement;
    } else {
      stepUpTriggerEl = null;
    }
  }

  function closeStepUpConfirm() {
    const trigger = stepUpTriggerEl;
    stepUpTriggerEl = null;
    toConfirm = null;
    stepUpModalLoader.resetFailed();
    if (trigger !== null) {
      void tick().then(() => {
        if (trigger.isConnected && document.activeElement !== trigger) {
          trigger.focus();
        }
      });
    }
  }

  function handleLazyStepUpKeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      closeStepUpConfirm();
    }
  }

  $effect(() => {
    if (preloadedDesignPanels?.designCanvas) {
      designCanvasLoader.seed(preloadedDesignPanels.designCanvas);
    }
    if (preloadedDesignPanels?.designSystem) {
      designSystemLoader.seed(preloadedDesignPanels.designSystem);
    }
  });

  $effect(() => {
    if (design && suggestion) {
      designCanvasLoader.ensure();
    }
    if (design) {
      designSystemLoader.ensure();
    }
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

  $effect(() => {
    if (runbook) {
      runbookLoader.ensure();
    }
  });

  $effect(() => {
    if (tab === "activity") {
      itemActivityLoader.ensure();
    }
    if (tab === "evidence") {
      itemEvidenceLoader.ensure();
      if (suggestion) {
        suggestionEvidenceLoader.ensure();
      }
    }
  });

  $effect(() => {
    if (passkeyEnrollment !== null && toConfirm !== null) {
      stepUpModalLoader.ensure();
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
    pendingSourceFocusId = null;
    void tick().then(() => {
      if (tab === "evidence") {
        document.getElementById(`source-${targetId}`)?.focus();
      }
    });
  });

  function versionOf({ option }: SolutionView): DesignVersionView | null {
    return design && versionToStart(design, option, picks);
  }

  function pick(version: DesignVersionView) {
    pickedOption = version.option;
    picks[version.option] = version.publicId;
  }

  function pickSolution(solution: SolutionView) {
    const version = versionOf(solution);
    if (version !== null) {
      pick(version);
    }
  }

  function keyOf(solution: SolutionView): string {
    return `${solution.option}:${versionOf(solution)?.publicId ?? ""}`;
  }

  function draftOf(solution: SolutionView): PromptDraft {
    const { issueTitle, issueBody } = versionOf(solution) ?? solution;
    return { title: issueTitle, body: issueBody, ...edits[keyOf(solution)] };
  }

  function problemOf(solution: SolutionView): string | null {
    return design !== null && versionOf(solution) === null
      ? "No version of this design passes the checks. Ask for a revision first."
      : null;
  }

  function submitting(solution: SolutionView): SubmitFunction {
    return ({ formData, cancel }) => {
      if (needsStepUp(item.member.kind)) {
        cancel();
        captureStepUpTrigger();
        toConfirm = { action: "start", form: formData, title: solution.title };
        return;
      }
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

  const answering: SubmitFunction = ({ formData, cancel }) => {
    if (needsStepUp(item.member.kind)) {
      cancel();
      captureStepUpTrigger();
      const title = formData.get("answer") === "reopen" ? "Reopen the issue" : "Add the comment";
      toConfirm = { action: "answerFix", form: formData, title };
      return;
    }
    return ({ update }) => update({ reset: false });
  };

  async function confirmStart(stepUp: StepUpPayload) {
    if (toConfirm === null) {
      return;
    }
    const { action, form: body } = toConfirm;
    for (const name of ["assertion", "password", "secondFactorKind", "secondFactorCode"]) {
      body.delete(name);
    }
    if (stepUp.kind === "passkey") {
      body.set("assertion", JSON.stringify(stepUp.assertion));
    } else {
      body.set("password", stepUp.password);
      body.set("secondFactorKind", stepUp.secondFactorKind);
      if (stepUp.secondFactorKind !== "none") {
        body.set("secondFactorCode", stepUp.secondFactorCode);
      }
    }
    let responseText: string;
    try {
      const response = await fetch(`${itemHref(item.member)}?/${action}`, {
        method: "POST",
        headers: { accept: "application/json", "x-sveltekit-action": "true" },
        body,
      });
      responseText = await response.text();
    } catch {
      throw new StepUpActionError("Could not reach the server. Please try again.");
    }
    let result: unknown;
    try {
      result = deserialize(responseText);
    } catch {
      throw new StepUpActionError("Unexpected server response. Please try again.");
    }
    const outcome = readFilingOutcome(result);
    if (outcome.kind === "failed") {
      await invalidate("garimpo:inbox-item");
      throw new StepUpActionError(outcome.problem);
    }
    stepUpTriggerEl = null;
    toConfirm = null;
    await goto(outcome.location, { refreshAll: true });
  }

  async function openSolution(index: number) {
    tab = "solutions";
    await tick();
    const card = document.getElementById(`solution-${index + 1}`);
    card?.focus({ preventScroll: true });
    card?.scrollIntoView();
  }

  async function openSource(id: string) {
    if (id === RUNBOOK_SOURCE) {
      pendingSourceFocusId = null;
      tab = "solutions";
      await tick();
      document.getElementById(`source-${id}`)?.focus();
      return;
    }
    tab = "evidence";
    pendingSourceFocusId = id;
    itemEvidenceLoader.ensure();
    if (itemEvidenceLoader.state.kind === "loaded") {
      await tick();
      if (tab === "evidence" && pendingSourceFocusId === id) {
        pendingSourceFocusId = null;
        document.getElementById(`source-${id}`)?.focus();
      }
    }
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

  $effect(() => {
    isPollingPaused = false;
    if (!isQueued) {
      return;
    }
    return startVisibilityPoll({
      intervalMs: STARTED_POLL_MS,
      maxTicks: STARTED_POLLS_MAX,
      tick: () => invalidate("garimpo:inbox-item"),
      onError: (caught) => {
        console.error("Refreshing inbox item failed:", caught);
      },
      onExhausted: () => {
        isPollingPaused = true;
      },
    });
  });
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

{#snippet renderRunbook(text: string)}
  {#if runbookLoader.state.kind === "loaded"}
    {@const RunbookView = runbookLoader.state.component}
    <RunbookView {text} />
  {:else}
    {@render lazyPanelFallback("runbook", runbookLoader.state, runbookLoader.retry)}
  {/if}
{/snippet}

{#snippet steps()}
  {#if runbook && !isRunbookASolution}
    <section
      id={`source-${runbook.id}`}
      tabindex="-1"
      aria-labelledby={`${uid}-runbook`}
      class="surface-card scroll-mt-20 space-y-4 rounded-card border border-border-subtle p-5
             sm:p-6"
    >
      <h3 id={`${uid}-runbook`} class="text-lg font-semibold tracking-tight">Runbook</h3>
      {@render renderRunbook(runbook.text)}
    </section>
  {/if}
{/snippet}

<div class="space-y-6">
  <ItemHeader {item} {now} onsource={openSource} onsolution={openSolution} />

  {#if problem}
    <AlertBanner>{problem}</AlertBanner>
  {:else if message}
    <AlertBanner tone="ok">{message}</AlertBanner>
  {/if}
  {#if isQueued}
    <AlertBanner tone="status">
      Started. It waits for GitHub.
      {#if isPollingPaused}
        Automatic updates paused. <a href={itemHref(item.member)} class={link} data-sveltekit-reload
          >Check again</a
        >
      {/if}
    </AlertBanner>
  {:else if hasFailed}
    <AlertBanner>GitHub didn't take it. Activity says why. You can start it again.</AlertBanner>
  {/if}
  {#if ready?.warning}
    <AlertBanner tone="warning">{ready.warning}</AlertBanner>
  {/if}
  {#if issue}
    <AlertBanner tone="ok">
      It is on GitHub: <a class={link} href={issue} rel="noopener noreferrer">open the issue</a>
    </AlertBanner>
  {/if}
  {#if suggestion}
    <SuggestionProgress suggestion={suggestion.item.suggestion} />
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
        Is its fix deployed already? garimpo can check it, but it didn't read the values before.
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
        {#each item.sameProblem as other (`${other.kind}:${other.id}`)}
          <p>
            Same problem: <a class={link} href={itemHref(other)}>{other.title}</a>
            ({labelIn(INBOX_KINDS, other.kind)}{other.isUnderWay ? ", already started" : ""})
          </p>
        {/each}
      </div>
      {#if design && suggestion}
        {#if designCanvasLoader.state.kind === "loaded"}
          {@const DesignCanvasView = designCanvasLoader.state.component}
          <DesignCanvasView
            suggestionId={suggestion.item.suggestion.publicId}
            {design}
            isNew={suggestion.item.suggestion.state === "new"}
            picked={picks[pickedOption] ?? null}
            onpick={pick}
          />
        {:else}
          {@render lazyPanelFallback(
            "design canvas",
            designCanvasLoader.state,
            designCanvasLoader.retry,
          )}
        {/if}
      {/if}
      {#if item.plan && plan}
        {#if fixPlanLoader.state.kind === "loaded"}
          {@const FixPlanView = fixPlanLoader.state.component}
          <FixPlanView plan={item.plan} edit={plan} onedit={(edit) => (planEdits = edit)} />
        {:else}
          {@render lazyPanelFallback("fix plan", fixPlanLoader.state, fixPlanLoader.retry)}
        {/if}
      {/if}
      {#if item.noRecommendation !== null}{@render steps()}{/if}
      {#each item.solutions as solution, index (solution.option)}
        <SolutionCard
          {solution}
          runbook={solution.isRunbook ? runbook : null}
          {renderRunbook}
          {index}
          count={item.solutions.length}
          isRecommended={item.noRecommendation === null}
          {ready}
          draft={draftOf(solution)}
          isEdited={edits[keyOf(solution)] !== undefined}
          isChosen={item.chosen === solution.option}
          isPending={startingOption === solution.option}
          version={versionOf(solution)?.publicId ?? null}
          problem={problemOf(solution)}
          {plan}
          onedit={(change) => {
            const key = keyOf(solution);
            edits[key] = { ...edits[key], ...change };
          }}
          onreset={() => delete edits[keyOf(solution)]}
          onstart={submitting(solution)}
          onselect={() => pickSolution(solution)}
        />
      {/each}
      {#if item.noRecommendation === null}{@render steps()}{/if}
      {#if design}
        {#if designSystemLoader.state.kind === "loaded"}
          {@const DesignSystemView = designSystemLoader.state.component}
          <DesignSystemView system={design.system} />
        {:else}
          {@render lazyPanelFallback(
            "design system",
            designSystemLoader.state,
            designSystemLoader.retry,
          )}
        {/if}
      {/if}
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
        {#if suggestion}
          {#if suggestionEvidenceLoader.state.kind === "loaded"}
            {@const SuggestionEvidenceView = suggestionEvidenceLoader.state.component}
            <SuggestionEvidenceView detail={suggestion} />
          {:else if tab === "evidence"}
            {@render lazyPanelFallback(
              "suggestion evidence",
              suggestionEvidenceLoader.state,
              suggestionEvidenceLoader.retry,
            )}
          {/if}
        {/if}
      </SurfaceCard>
    </div>
  </div>
</div>

{#if passkeyEnrollment}
  {#if stepUpModalLoader.state.kind === "loaded"}
    {@const StepUpModalView = stepUpModalLoader.state.component}
    <StepUpModalView
      open={toConfirm !== null}
      title={toConfirm?.action === "answerFix" ? "Answer on GitHub" : "Start"}
      description="Verify your identity to authorize this write to GitHub."
      summaryItems={[
        { label: "Finding", value: item.member.title },
        {
          label: toConfirm?.action === "answerFix" ? "Action" : "Solution",
          value: toConfirm?.title ?? "",
        },
      ]}
      confirmLabel={toConfirm?.action === "answerFix" ? "Send" : "Start"}
      confirmTone="primary"
      {passkeyEnrollment}
      {totpEnabled}
      onConfirm={confirmStart}
      onClose={closeStepUpConfirm}
    />
  {:else if toConfirm !== null}
    <div
      class="fixed inset-0 z-50 flex items-center justify-center bg-canvas/75 p-4 backdrop-blur-xs"
      role="presentation"
      onkeydown={handleLazyStepUpKeydown}
      onclick={(event) => {
        if (event.target === event.currentTarget) {
          closeStepUpConfirm();
        }
      }}
    >
      <div
        use:focusDialogOnMount
        role="dialog"
        aria-modal="true"
        aria-labelledby={`${uid}-lazy-step-up-title`}
        tabindex="-1"
        class="surface-card w-full max-w-md rounded-card border border-border-default p-5
               shadow-2xl"
      >
        <div class="flex items-start justify-between gap-3">
          <h2 id={`${uid}-lazy-step-up-title`} class="text-base font-semibold text-fg-primary">
            {stepUpModalLoader.state.kind === "failed"
              ? "Could not load verification dialog"
              : "Loading verification dialog…"}
          </h2>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            aria-label="Close verification dialog"
            onclick={closeStepUpConfirm}
          >
            <span aria-hidden="true" class="text-base leading-none">×</span>
          </Button>
        </div>
        {#if stepUpModalLoader.state.kind === "failed"}
          <div class="mt-3">
            <AlertBanner tone="error">
              <p>The verification dialog failed to load. Check your connection and try again.</p>
            </AlertBanner>
          </div>
          <div class="mt-4 flex items-center justify-end gap-2">
            <Button type="button" size="sm" variant="secondary" onclick={closeStepUpConfirm}>
              Close
            </Button>
            <Button type="button" size="sm" variant="primary" onclick={stepUpModalLoader.retry}>
              Retry
            </Button>
          </div>
        {:else}
          <p role="status" class="mt-3 text-xs text-fg-secondary">Loading verification dialog…</p>
        {/if}
      </div>
    </div>
  {/if}
{/if}
