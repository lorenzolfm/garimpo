<script lang="ts">
  import { deserialize, enhance, type SubmitFunction } from "$app/forms";
  import { goto, invalidate } from "$app/navigation";
  import StepUpModal, {
    StepUpActionError,
    type StepUpPayload,
  } from "$lib/components/StepUpModal.svelte";
  import DesignCanvas from "$lib/components/loops/DesignCanvas.svelte";
  import DesignSystem from "$lib/components/loops/DesignSystem.svelte";
  import SuggestionEvidence from "$lib/components/loops/SuggestionEvidence.svelte";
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
  import { hasExternalOpenDialog, isEditableTarget } from "$lib/keyboard-shortcuts";
  import { assertInvariant } from "$lib/invariant";
  import { optionOfKey, type SuggestionDetailView } from "$lib/loops";
  import { readFilingOutcome } from "$lib/sentinel";
  import type { PasskeyEnrollment } from "$lib/step-up";
  import { startVisibilityPoll } from "$lib/visibility-poll";
  import { tick, untrack } from "svelte";
  import FixPlan from "./FixPlan.svelte";
  import FixResult from "./FixResult.svelte";
  import ItemActivity from "./ItemActivity.svelte";
  import ItemEvidence from "./ItemEvidence.svelte";
  import ItemHeader from "./ItemHeader.svelte";
  import Runbook from "./Runbook.svelte";
  import SolutionCard, { type PromptDraft } from "./SolutionCard.svelte";

  interface Props {
    item: ItemView;
    suggestion: SuggestionDetailView | null;
    hasFailed: boolean;
    now: number;
    passkeyEnrollment: PasskeyEnrollment | null;
    totpEnabled: boolean;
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
  let isPollingPaused = $state(false);
  let pickedOption = $state(untrack(() => item.chosen ?? item.recommended));
  let picks = $state<Record<number, string>>(
    untrack(() => {
      const first =
        design && (design.chosenVersion ?? versionToStart(design, pickedOption, {})?.publicId);
      return first ? { [pickedOption]: first } : {};
    }),
  );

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
    tab = id === RUNBOOK_SOURCE ? "solutions" : "evidence";
    await tick();
    document.getElementById(`source-${id}`)?.focus();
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
      <Runbook text={runbook.text} />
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
    <FixResult fix={item.fix} canCheck={canCheckNow(item.fix, hasIssue)} onanswer={answering} />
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
        <DesignCanvas
          suggestionId={suggestion.item.suggestion.publicId}
          {design}
          isNew={suggestion.item.suggestion.state === "new"}
          picked={picks[pickedOption] ?? null}
          onpick={pick}
        />
      {/if}
      {#if item.plan && plan}
        <FixPlan plan={item.plan} edit={plan} onedit={(edit) => (planEdits = edit)} />
      {/if}
      {#if item.noRecommendation !== null}{@render steps()}{/if}
      {#each item.solutions as solution, index (solution.option)}
        <SolutionCard
          {solution}
          runbook={solution.isRunbook ? runbook : null}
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
      {#if design}<DesignSystem system={design.system} />{/if}
    </div>

    <div
      role="tabpanel"
      id={`${uid}-panel-activity`}
      aria-labelledby={`${uid}-tab-activity`}
      hidden={tab !== "activity"}
    >
      <SurfaceCard as="section" ariaLabelledby={`${uid}-activity`} class="space-y-4">
        <h2 id={`${uid}-activity`} class="text-lg font-semibold tracking-tight">Activity</h2>
        <ItemActivity summary={item.activity} events={item.events} {now} />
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
        <ItemEvidence sources={facts} chart={item.chart} {now} />
        {#if suggestion}<SuggestionEvidence detail={suggestion} />{/if}
      </SurfaceCard>
    </div>
  </div>
</div>

{#if passkeyEnrollment}
  <StepUpModal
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
    onClose={() => (toConfirm = null)}
  />
{/if}
