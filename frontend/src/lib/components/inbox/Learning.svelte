<script lang="ts">
  import { tick } from "svelte";
  import { enhance, type SubmitFunction } from "$app/forms";
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import DataTable from "$lib/components/ui/DataTable.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import SegmentedToggle from "$lib/components/ui/SegmentedToggle.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { checkName } from "$lib/inbox";
  import { opinionsText, percent, timeToAction } from "$lib/sentinel";
  import {
    PROBE_SORT_OPTIONS,
    decisionCancelId,
    decisionConfirmPrompt,
    decisionSubmitLabel,
    decisionTriggerId,
    openDecision,
    precisionTone,
    sortProbes,
    transitionDecision,
    type DecisionFlow,
    type DecisionOption,
    type DecisionTarget,
    type ProbeSortKey,
  } from "$lib/sentinel-learning";
  import type { LearningView } from "$lib/server/sentinel";

  type Change = LearningView["suggested"][number];

  const SUGGESTED_ACTIONS: readonly DecisionOption[] = [
    { action: "accept", text: "Accept" },
    { action: "reject", text: "Reject" },
  ];
  const ACCEPTED_ACTIONS: readonly DecisionOption[] = [{ action: "revert", text: "Revert" }];

  let { learning }: { learning: LearningView } = $props();
  let flow = $state.raw<DecisionFlow>({ phase: "idle" });
  let probeSort = $state<ProbeSortKey>("precision");

  const scorecard = $derived(learning.scorecard);
  const sortedProbes = $derived(scorecard ? sortProbes(scorecard.probes, probeSort) : []);
  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";
  const fileText = "overflow-x-auto font-mono text-xs whitespace-pre-wrap wrap-anywhere";

  async function requestDecision(target: DecisionTarget) {
    flow = transitionDecision(flow, { kind: "request", target });
    await tick();
    document.getElementById(decisionCancelId(target))?.focus();
  }

  async function dismissDecision() {
    if (flow.phase !== "confirming") {
      return;
    }
    const { target } = flow;
    flow = transitionDecision(flow, { kind: "dismiss" });
    await tick();
    document.getElementById(decisionTriggerId(target))?.focus();
  }

  const submitDecision: SubmitFunction = ({ cancel }) => {
    if (flow.phase !== "confirming") {
      cancel();
      return;
    }
    const { target } = flow;
    flow = transitionDecision(flow, { kind: "submit" });
    return async ({ update }) => {
      try {
        await update();
      } finally {
        flow = transitionDecision(flow, { kind: "settled" });
        await tick();
        if (document.activeElement === document.body) {
          document.getElementById(decisionTriggerId(target))?.focus();
        }
      }
    };
  };

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented || event.key !== "Escape") {
      return;
    }
    if (flow.phase === "confirming") {
      event.preventDefault();
      void dismissDecision();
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
        Suggested <RelativeTime iso={change.suggestedAt} />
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
        Technical detail: the same change as configuration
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

{#snippet decisionRow(
  change: Change,
  actions: readonly DecisionOption[],
  acceptedAt: string | null,
)}
  {@const open = openDecision(flow, change.id, actions)}
  {#if open}
    <div
      class={[
        "flex flex-col justify-between gap-3 border-t border-border-subtle pt-3",
        "sm:flex-row sm:items-center",
      ]}
    >
      <p
        class={[
          "text-xs",
          open.action === "accept" ? "text-fg-secondary" : "text-status-error-text",
        ]}
      >
        {decisionConfirmPrompt(open.action)}
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <form method="POST" action={`?/${open.action}`} use:enhance={submitDecision}>
          <HiddenInput name="id" value={change.id} />
          <HiddenInput name="digest" value={change.digest} />
          <Button
            type="submit"
            size="sm"
            class="min-h-11 sm:min-h-9"
            variant={open.action === "accept" ? "primary" : "danger"}
            disabled={open.isSubmitting}
            aria-label={`${decisionSubmitLabel(open)}: ${change.title}`}
          >
            {decisionSubmitLabel(open)}
          </Button>
        </form>
        <Button
          id={decisionCancelId({ changeId: change.id, action: open.action })}
          type="button"
          size="sm"
          class="min-h-11 sm:min-h-9"
          variant="secondary"
          disabled={open.isSubmitting}
          onclick={dismissDecision}
        >
          Cancel
        </Button>
        {#each actions as option (option.action)}
          {#if option.action !== open.action}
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
        {@const target = { changeId: change.id, action: option.action }}
        <Button
          id={decisionTriggerId(target)}
          type="button"
          size="sm"
          class="min-h-11 sm:min-h-9"
          variant={option.action === "accept" ? "primary" : "secondary"}
          disabled={flow.phase === "submitting"}
          aria-label={`${option.text}: ${change.title}`}
          onclick={() => requestDecision(target)}
        >
          {option.text}
        </Button>
      {/each}
      {#if acceptedAt}
        <span class="ml-1">Accepted <RelativeTime iso={acceptedAt} /></span>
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
          Findings raised from <RelativeTime iso={scorecard.since} /> to
          <RelativeTime iso={scorecard.until} />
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
            <SectionHeading id="outcomes-by-check" title="Outcomes by check" level="h3" />
            <div class="flex flex-wrap items-center gap-2">
              <span class="text-xs text-fg-secondary">Sort by:</span>
              <SegmentedToggle
                label="Sort checks by"
                hideLabel
                layout="wrap"
                tone="strong"
                options={PROBE_SORT_OPTIONS}
                bind:value={probeSort}
              />
            </div>
          </div>
          <DataTable
            caption="Outcomes by check"
            stickyLastColumn
            columns={[
              { label: "Check" },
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
                  <span title={probe.probe}>{checkName(probe.probe)}</span>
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
        {@render decisionRow(change, SUGGESTED_ACTIONS, null)}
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
              {#if at}<RelativeTime iso={at} />{/if}
            </span>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
</div>
