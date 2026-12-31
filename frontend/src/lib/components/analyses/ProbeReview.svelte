<script lang="ts">
  import { enhance } from "$app/forms";
  import type { SubmitFunction } from "$app/forms";
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import SeverityLabel from "$lib/components/inbox/SeverityLabel.svelte";
  import SignalChart from "$lib/components/analyses/SignalChart.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import TextareaInput from "$lib/components/ui/TextareaInput.svelte";
  import { severityLabel } from "$lib/inbox";
  import {
    firingOf,
    type ProbeReviewView,
    type ProposedProbeView,
    type TriedProbeView,
  } from "$lib/analyses";
  import { PROSE_MAX_LENGTH } from "$lib/solutions";
  import {
    COMPARATOR_OPTIONS,
    OBSERVABILITY_PROBE_NAME_MAX_BYTES,
    SEVERITY_OPTIONS,
    formatProbeThreshold,
    formatWindowSeconds,
    type ProbeThresholdView,
  } from "$lib/observability";
  import { untrack } from "svelte";

  type ReviewAction = "tryProbe" | "acceptProbe" | "rejectProbe";

  interface Props {
    probe: ProposedProbeView;
    review: ProbeReviewView | null;
  }

  let { probe, review }: Props = $props();

  const headingId = $derived(`proposal-${probe.publicId}`);
  let name = $state(untrack(() => probe.name));
  let query = $state(untrack(() => review?.tried?.query ?? probe.query));
  let severity = $state(untrack(() => probe.severity));
  let windowSeconds = $state(
    untrack(() => String(review?.tried?.windowSeconds ?? probe.windowSeconds)),
  );
  const first = untrack(() => (review?.tried ? review.tried.threshold : probe.threshold));
  let comparator = $state<string>(first?.comparator ?? "");
  let thresholdValue = $state(first === null ? "" : String(first.value));
  let tried = $state.raw<TriedProbeView | null>(untrack(() => review?.tried ?? null));
  let pending = $state<ReviewAction | null>(null);

  const basis = $derived<TriedProbeView>(tried ?? probe);
  const threshold = $derived.by((): ProbeThresholdView | null | undefined => {
    if (probe.kind === "logs" || (comparator === "" && thresholdValue.trim() === "")) {
      return null;
    }
    const known = COMPARATOR_OPTIONS.find((option) => option.value === comparator);
    const value = Number(thresholdValue);
    return known === undefined || thresholdValue.trim() === "" || !Number.isFinite(value)
      ? undefined
      : { comparator: known.value, value };
  });
  const firing = $derived(
    threshold === undefined
      ? null
      : firingOf(basis, { query, threshold, windowSeconds: Number(windowSeconds) }),
  );
  const firesMostly = $derived(firing !== null && firing.fired > firing.evaluated / 2);
  const line = $derived(
    threshold ? { value: threshold.value, label: formatProbeThreshold(threshold) } : null,
  );

  const submitting: SubmitFunction = ({ action, cancel }) => {
    if (pending !== null) {
      cancel();
      return;
    }
    const asked = action.search.slice("?/".length) as ReviewAction;
    pending = asked;
    return async ({ result, update }) => {
      try {
        if (asked === "tryProbe" && result.type === "success") {
          const answer = result.data?.review as ProbeReviewView | undefined;
          tried = answer?.tried ?? tried;
        }
        await update({ reset: false, invalidateAll: asked !== "tryProbe" });
      } finally {
        pending = null;
      }
    };
  };
</script>

<SurfaceCard as="article" ariaLabelledby={headingId} class="space-y-4">
  <div class="space-y-2">
    <div class="flex flex-wrap items-center gap-2">
      <h4 id={headingId} class="font-mono text-sm font-semibold wrap-anywhere text-fg-primary">
        {probe.name}
      </h4>
      <SeverityLabel severity={probe.severity} />
      <span class="text-xs text-fg-secondary">Proposed, not running</span>
    </div>
    <p class="text-sm whitespace-pre-wrap wrap-anywhere text-fg-primary">{probe.rationale}</p>
    <p class="flex flex-wrap gap-x-2 text-xs text-fg-secondary">
      <span>{probe.kind}{probe.feedName === null ? "" : ` from ${probe.feedName}`}</span>
      <span aria-hidden="true">·</span>
      <span>
        {probe.threshold === null
          ? "fires on any match"
          : `fires ${formatProbeThreshold(probe.threshold)}`}, over
        {formatWindowSeconds(probe.windowSeconds)}
      </span>
      <span aria-hidden="true">·</span>
      <span>proposed <RelativeTime iso={probe.createdAt} /></span>
    </p>
  </div>

  <pre
    class="rounded-control bg-canvas p-3 font-mono text-xs whitespace-pre-wrap
           wrap-anywhere">{probe.query}</pre>
  <div class="flex flex-wrap items-center gap-3">
    <CopyButton
      value={probe.query}
      label="Copy query"
      statusMessage={`Copied query for ${probe.name}`}
      errorMessage="Could not copy query to clipboard"
      variant="secondary"
      size="sm"
    />
    {#if probe.exploreUrl}
      <a
        class="text-xs text-fg-primary underline underline-offset-2 hover:decoration-2"
        href={probe.exploreUrl}
        rel="noreferrer">Open in Grafana</a
      >
    {/if}
  </div>

  <SignalChart label={probe.name} points={basis.points} {line} />
  <p role="status" class="text-sm text-fg-primary">
    {#if threshold === undefined}
      Give the threshold a comparator and a number.
    {:else if firing === null}
      You changed what it reads. Try it to see when it would have fired.
    {:else}
      Would have fired at {firing.fired} of {firing.evaluated} points in
      {tried === null ? "the 7 days before it was proposed" : "the last 7 days"}.
      {#if firesMostly}
        <span class="text-status-warning-text">It would fire most of the time.</span>
      {/if}
    {/if}
  </p>

  {#if review?.problem}
    <AlertBanner>{review.problem}</AlertBanner>
  {/if}

  <form method="POST" action="?/acceptProbe" class="space-y-4" use:enhance={submitting}>
    <HiddenInput name="proposalPublicId" value={probe.publicId} />
    <HiddenInput name="kind" value={probe.kind} />
    <details>
      <summary class="cursor-pointer py-1 text-sm text-fg-secondary">
        Edit before you accept
      </summary>
      <div class="mt-3 space-y-4">
        <div class="grid gap-4 sm:grid-cols-2">
          <TextInput
            name="name"
            label="Name"
            size="sm"
            mono
            required
            maxlength={OBSERVABILITY_PROBE_NAME_MAX_BYTES}
            bind:value={name}
          />
          <SelectInput name="severity" label="Priority" size="sm" bind:value={severity}>
            {#each SEVERITY_OPTIONS as option (option)}
              <option value={option}>{severityLabel(option)}</option>
            {/each}
          </SelectInput>
          {#if probe.kind !== "logs"}
            <SelectInput
              name="thresholdComparator"
              label="Fires when the value is"
              size="sm"
              bind:value={comparator}
            >
              <option value="">above 0, with no threshold</option>
              {#each COMPARATOR_OPTIONS as option (option.value)}
                <option value={option.value}>{option.label}</option>
              {/each}
            </SelectInput>
            <TextInput
              name="thresholdValue"
              label="Threshold"
              size="sm"
              mono
              inputmode="decimal"
              bind:value={thresholdValue}
            />
          {/if}
          <TextInput
            name="windowSeconds"
            label="Window in seconds"
            size="sm"
            mono
            inputmode="numeric"
            required
            bind:value={windowSeconds}
          />
        </div>
        <TextareaInput name="query" label="Query" rows={3} mono required bind:value={query} />
        <Button
          type="submit"
          formaction="?/tryProbe"
          variant="secondary"
          size="sm"
          disabled={pending !== null}
        >
          {pending === "tryProbe" ? "Trying…" : "Try on the last 7 days"}
        </Button>
      </div>
    </details>
    <Button type="submit" size="sm" disabled={pending !== null}>
      {pending === "acceptProbe" ? "Accepting…" : "Accept"}
      <span class="sr-only">{probe.name}</span>
    </Button>
  </form>

  <details class="border-t border-border-subtle pt-3">
    <summary class="cursor-pointer py-1 text-sm text-fg-secondary">Reject</summary>
    <form method="POST" action="?/rejectProbe" class="mt-3 space-y-3" use:enhance={submitting}>
      <HiddenInput name="proposalPublicId" value={probe.publicId} />
      <TextareaInput
        name="reason"
        label="Why not? The next proposals learn from this"
        rows={2}
        required
        maxlength={PROSE_MAX_LENGTH}
      />
      <Button type="submit" size="sm" variant="secondary" disabled={pending !== null}>
        {pending === "rejectProbe" ? "Rejecting…" : "Reject"}
        <span class="sr-only">{probe.name}</span>
      </Button>
    </form>
  </details>
</SurfaceCard>
