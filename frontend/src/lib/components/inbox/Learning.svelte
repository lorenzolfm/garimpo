<script lang="ts">
  import { tick } from "svelte";
  import { enhance } from "$app/forms";
  import Timestamp from "$lib/components/Timestamp.svelte";
  import {
    Button,
    CopyButton,
    DataTable,
    HiddenInput,
    SectionHeading,
    SegmentedToggle,
    StatusBadge,
    SurfaceCard,
  } from "$lib/components/ui";
  import { opinionsText, percent, timeToAction } from "$lib/sentinel";
  import {
    PROBE_SORT_OPTIONS,
    cancelDecisionConfirm,
    decisionCancelId,
    decisionConfirmPrompt,
    decisionSubmitLabel,
    decisionTriggerId,
    isConfirmingChange,
    isPendingAction,
    openDecisionConfirm,
    precisionTone,
    sortProbes,
    type LearningDecisionAction,
    type LearningDecisionTarget,
    type ProbeSortKey,
  } from "$lib/sentinel-learning";
  import type { LearningView } from "$lib/server/sentinel";

  type Change = LearningView["suggested"][number];
  type ActionOption = { readonly action: LearningDecisionAction; readonly text: string };

  const SUGGESTED_ACTIONS: readonly ActionOption[] = [
    { action: "accept", text: "Accept" },
    { action: "reject", text: "Reject" },
  ];
  const ACCEPTED_ACTIONS: readonly ActionOption[] = [{ action: "revert", text: "Revert" }];

  let { learning }: { learning: LearningView } = $props();
  let confirming = $state<LearningDecisionTarget | null>(null);
  let pending = $state<LearningDecisionTarget | null>(null);
  let probeSort = $state<ProbeSortKey>("precision");

  const scorecard = $derived(learning.scorecard);
  const sortedProbes = $derived(scorecard ? sortProbes(scorecard.probes, probeSort) : []);
  const link = "text-accent underline underline-offset-2 hover:text-accent-hover";
  const fileText = "overflow-x-auto font-mono text-xs whitespace-pre-wrap wrap-anywhere";

  $effect(() => {
    if (confirming === null || pending !== null) {
      return;
    }
    const target = confirming;
    const pool = target.action === "revert" ? learning.accepted : learning.suggested;
    if (!pool.some((change) => change.id === target.changeId)) {
      confirming = null;
    }
  });

  async function openConfirm(changeId: string, action: LearningDecisionAction) {
    const next = openDecisionConfirm(confirming, pending, { changeId, action });
    if (next === confirming) {
      return;
    }
    confirming = next;
    await tick();
    document.getElementById(decisionCancelId(changeId, action))?.focus();
  }

  async function cancelConfirm() {
    if (confirming === null || pending !== null) {
      return;
    }
    const { changeId, action } = confirming;
    confirming = cancelDecisionConfirm(confirming, pending);
    await tick();
    document.getElementById(decisionTriggerId(changeId, action))?.focus();
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented || event.key !== "Escape") {
      return;
    }
    if (confirming !== null && pending === null) {
      event.preventDefault();
      void cancelConfirm();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

{#snippet number(name: string, value: string | number)}
  <div>
    <dt class="text-sm text-fg-secondary">{name}</dt>
    <dd class="font-mono text-xl">{value}</dd>
  </div>
{/snippet}

{#snippet details(change: Change)}
  <div class="flex flex-col justify-between gap-1 sm:flex-row sm:items-baseline">
    <h4 class="font-medium wrap-anywhere">{change.title}</h4>
    {#if change.status === "suggested" && change.suggestedAt}
      <span class="shrink-0 text-xs text-fg-secondary">
        Suggested <Timestamp iso={change.suggestedAt} />
      </span>
    {/if}
  </div>
  <ul class="list-disc space-y-1 pl-5 text-sm text-fg-secondary">
    {#each change.evidence as line}
      <li class="wrap-anywhere">{line}</li>
    {/each}
  </ul>
  {#if change.fingerprints.length}
    <div class="space-y-1.5">
      <p class="text-xs font-medium text-fg-secondary">
        Affected findings ({change.fingerprints.length})
      </p>
      <p class="flex flex-wrap gap-x-3 gap-y-1 text-sm">
        {#each change.fingerprints as fingerprint (fingerprint)}
          <a class={[link, "font-mono"]} href={`/inbox/finding/${fingerprint}`}>{fingerprint}</a>
        {/each}
      </p>
    </div>
  {/if}
  {#if change.fileText}
    <details class="rounded-control border border-border-subtle bg-canvas text-sm">
      <summary
        class="cursor-pointer px-3.5 py-2.5 font-medium text-fg-secondary hover:text-fg-primary"
      >
        The same change in the config file
      </summary>
      <div class="space-y-2.5 border-t border-border-subtle p-3.5">
        <div class="flex justify-end">
          <CopyButton
            value={change.fileText}
            label="Copy config"
            copiedLabel="Copied"
            statusMessage="Copied config snippet to clipboard"
            ariaLabels={{
              idle: `Copy config for ${change.title}`,
              copied: `Copied config for ${change.title}`,
              failed: `Copy failed for ${change.title}`,
            }}
            resetKey={`${change.id}:${change.digest}`}
            variant="secondary"
            size="sm"
          />
        </div>
        <pre class={fileText}>{change.fileText}</pre>
      </div>
    </details>
  {/if}
{/snippet}

{#snippet decisionRow(change: Change, actions: readonly ActionOption[], meta?: string | null)}
  {#if isConfirmingChange(confirming, change.id) && confirming !== null}
    {@const activeAction = confirming.action}
    {@const isSubmitting = isPendingAction(pending, change.id, activeAction)}
    <div
      class={[
        "flex flex-col justify-between gap-3 border-t border-border-subtle pt-3",
        "sm:flex-row sm:items-center",
      ]}
    >
      <p
        class={[
          "text-xs",
          activeAction === "accept" ? "text-fg-secondary" : "text-status-error-text",
        ]}
      >
        {decisionConfirmPrompt(activeAction)}
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <form
          method="POST"
          action={`?/${activeAction}`}
          use:enhance={({ cancel }) => {
            if (pending !== null) {
              cancel();
              return;
            }
            pending = { changeId: change.id, action: activeAction };
            return async ({ update }) => {
              try {
                await update();
              } finally {
                pending = null;
                confirming = null;
              }
            };
          }}
        >
          <HiddenInput name="id" value={change.id} />
          <HiddenInput name="digest" value={change.digest} />
          <Button
            type="submit"
            size="sm"
            class="min-h-11 sm:min-h-9"
            variant={activeAction === "accept" ? "primary" : "danger"}
            disabled={pending !== null}
            aria-label={`Confirm ${activeAction}: ${change.title}`}
          >
            {decisionSubmitLabel(activeAction, isSubmitting)}
          </Button>
        </form>
        <Button
          id={decisionCancelId(change.id, activeAction)}
          type="button"
          size="sm"
          class="min-h-11 sm:min-h-9"
          variant="secondary"
          disabled={pending !== null}
          onclick={() => cancelConfirm()}
        >
          Cancel
        </Button>
        {#each actions as option (option.action)}
          {#if option.action !== activeAction}
            <Button
              type="button"
              size="sm"
              class="min-h-11 sm:min-h-9"
              variant="secondary"
              disabled
              aria-label={`${option.text}: ${change.title}`}
            >
              {option.text}
            </Button>
          {/if}
        {/each}
      </div>
    </div>
  {:else}
    <div class="flex flex-wrap items-center gap-2 text-sm text-fg-secondary">
      {#each actions as option (option.action)}
        <Button
          id={decisionTriggerId(change.id, option.action)}
          type="button"
          size="sm"
          class="min-h-11 sm:min-h-9"
          variant={option.action === "accept" ? "primary" : "secondary"}
          disabled={pending !== null}
          aria-label={`${option.text}: ${change.title}`}
          onclick={() => openConfirm(change.id, option.action)}
        >
          {option.text}
        </Button>
      {/each}
      {#if meta}
        <span class="ml-1">Accepted <Timestamp iso={meta} /></span>
      {/if}
    </div>
  {/if}
{/snippet}

<div class="space-y-6">
  <section aria-labelledby="scorecard" class="space-y-4">
    <SectionHeading id="scorecard" title="Is Sentinel worth your attention?" level="h3" />
    {#if scorecard}
      {@const total = scorecard.total}
      <SurfaceCard as="div" padding="sm" class="space-y-4">
        <p class="text-sm text-fg-secondary">
          Findings raised from <Timestamp iso={scorecard.since} /> to
          <Timestamp iso={scorecard.until} />
        </p>
        <dl class="grid grid-cols-2 gap-4 sm:grid-cols-4">
          {@render number("Precision", percent(total.precision))}
          {@render number("Median time to action", timeToAction(total.minutesToAction))}
          {@render number("Raised", total.raised)}
          {@render number("Acted on", total.acted)}
          {@render number("Dismissed", total.dismissed)}
          {@render number("Ignored", total.ignored)}
          {@render number("Undecided", total.undecided)}
          {@render number("Grade raised by a person", scorecard.regrades.up)}
          {@render number("Grade lowered by a person", scorecard.regrades.down)}
        </dl>
        <h4 class="font-medium">What people called the findings</h4>
        <dl class="grid grid-cols-2 gap-4 sm:grid-cols-4">
          {@render number("Useful", scorecard.opinions.useful)}
          {@render number("Not worth it", scorecard.opinions.notWorthIt)}
          {@render number("Expected", scorecard.opinions.expected)}
          {@render number("Wrong", scorecard.opinions.wrong)}
        </dl>
        <h4 class="font-medium">After a fix, the signal</h4>
        <dl class="grid grid-cols-2 gap-4 sm:grid-cols-5">
          {@render number("Went away", scorecard.fixes.gone)}
          {@render number("Halved or better", scorecard.fixes.reduced)}
          {@render number("Didn't improve", scorecard.fixes.unchanged)}
          {@render number("Too early to tell", scorecard.fixes.tooEarly)}
          {@render number("No data", scorecard.fixes.unknown)}
        </dl>
      </SurfaceCard>
      {#if sortedProbes.length}
        <div class="space-y-3">
          <div class="flex flex-col justify-between gap-2 sm:flex-row sm:items-center">
            <SectionHeading id="outcomes-by-probe" title="Outcomes by probe" level="h3" />
            <div class="flex flex-wrap items-center gap-2">
              <span class="text-xs text-fg-secondary">Sort by:</span>
              <SegmentedToggle
                label="Sort probes by"
                hideLabel
                layout="wrap"
                tone="accent"
                options={PROBE_SORT_OPTIONS}
                bind:value={probeSort}
              />
            </div>
          </div>
          <DataTable
            caption="Outcomes by probe"
            columns={[
              { label: "Probe" },
              { label: "Raised", align: "right" },
              { label: "Acted on", align: "right" },
              { label: "Dismissed", align: "right" },
              { label: "Ignored", align: "right" },
              { label: "Precision", align: "right" },
              { label: "Time to action", align: "right" },
              { label: "Grade changed", align: "right" },
              { label: "People said", align: "right" },
            ]}
          >
            {#each sortedProbes as probe (`${probe.project ?? ""}/${probe.probe}`)}
              <tr>
                <td class="px-4 py-3">
                  <span class="font-mono">{probe.probe}</span>
                  <span class="text-fg-secondary">
                    {probe.kind}{#if probe.project}
                      {" · "}
                      <a class={link} href={`/projects/${encodeURIComponent(probe.project)}`}>
                        {probe.project}
                      </a>
                    {/if}
                  </span>
                </td>
                <td class="px-4 py-3 text-right font-mono">{probe.raised}</td>
                <td class="px-4 py-3 text-right font-mono">{probe.acted}</td>
                <td class="px-4 py-3 text-right font-mono">{probe.dismissed}</td>
                <td class="px-4 py-3 text-right font-mono">{probe.ignored}</td>
                <td class="px-4 py-3 text-right">
                  <StatusBadge
                    tone={precisionTone(probe.precision)}
                    label={percent(probe.precision)}
                    size="sm"
                    live={false}
                  />
                </td>
                <td class="px-4 py-3 text-right font-mono">
                  {timeToAction(probe.minutesToAction)}
                </td>
                <td class="px-4 py-3 text-right font-mono whitespace-nowrap">
                  {probe.regrades.up} up, {probe.regrades.down} down
                </td>
                <td class="px-4 py-3 text-right font-mono">{opinionsText(probe.opinions)}</td>
              </tr>
            {/each}
          </DataTable>
        </div>
      {/if}
    {:else}
      <p class="rounded-card border border-border-subtle p-6 text-fg-secondary">
        No numbers yet. Sentinel measures itself about once an hour.
      </p>
    {/if}
  </section>

  <section aria-labelledby="suggested" class="space-y-4">
    <SectionHeading id="suggested" title="Suggested changes" level="h3" />
    {#each learning.suggested as change (change.id)}
      <SurfaceCard padding="sm" class="space-y-3">
        {@render details(change)}
        {@render decisionRow(change, SUGGESTED_ACTIONS)}
      </SurfaceCard>
    {:else}
      <p class="rounded-card border border-border-subtle p-6 text-fg-secondary">
        Nothing to change.
      </p>
    {/each}
  </section>

  {#if learning.accepted.length}
    <section aria-labelledby="accepted" class="space-y-4">
      <SectionHeading id="accepted" title="Accepted changes" level="h3" />
      {#each learning.accepted as change (change.id)}
        <SurfaceCard padding="sm" class="space-y-3">
          {@render details(change)}
          {@render decisionRow(change, ACCEPTED_ACTIONS, change.decidedAt)}
        </SurfaceCard>
      {/each}
    </section>
  {/if}

  {#if learning.past.length}
    <section aria-labelledby="past" class="space-y-4">
      <SectionHeading id="past" title="Rejected and reverted" level="h3" />
      <ul class="divide-y divide-border-subtle text-sm">
        {#each learning.past as change (change.id)}
          {@const at = change.revertedAt ?? change.decidedAt}
          <li class="flex flex-wrap items-baseline gap-x-3 py-2">
            <span class="wrap-anywhere">{change.title}</span>
            <span class="text-fg-secondary">
              {change.status}
              {#if at}<Timestamp iso={at} />{/if}
            </span>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
</div>
