<script lang="ts">
  import { enhance } from "$app/forms";
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import SeverityLabel from "$lib/components/inbox/SeverityLabel.svelte";
  import OptionCards from "$lib/components/analyses/OptionCards.svelte";
  import SignalChart from "$lib/components/analyses/SignalChart.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import TextareaInput from "$lib/components/ui/TextareaInput.svelte";
  import { dueText } from "$lib/inbox";
  import {
    INSIGHT_DISMISSALS,
    authorText,
    insightBadge,
    insightNextStep,
    type InsightDetailView,
  } from "$lib/analyses";
  import { ISSUE_TITLE_MAX_LENGTH, PROSE_MAX_LENGTH, formatPoint, labelOf } from "$lib/solutions";
  import { untrack } from "svelte";

  interface Props {
    detail: InsightDetailView;
    problem?: string;
    message?: string;
  }

  let { detail, problem, message }: Props = $props();

  const insight = $derived(detail.insight);
  const badge = $derived(insightBadge(insight.state));
  const isOpen = $derived(insight.state === "open");
  const measurement = $derived(detail.measurement);
  const observabilityHref = $derived(
    `/projects/${encodeURIComponent(detail.projectSlug)}/observability`,
  );

  let selected = $state(untrack(() => detail.chosen ?? detail.recommended ?? 0));
  let edits = $state<Record<number, { title?: string; body?: string }>>({});
  let pending = $state<"file" | "dismiss" | null>(null);

  const written = $derived.by(() => {
    const option = detail.options[selected];
    return option === undefined
      ? (detail.issue ?? { title: "", body: "" })
      : { title: option.issueTitle, body: option.issueBody };
  });
  const draft = $derived({ ...written, ...edits[selected] });

  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";

  function edit(change: { title?: string; body?: string }) {
    edits[selected] = { ...edits[selected], ...change };
  }

  function submitting(action: "file" | "dismiss") {
    return () => {
      pending = action;
      return async ({ update }: { update: (options: { reset: boolean }) => Promise<void> }) => {
        try {
          await update({ reset: false });
        } finally {
          pending = null;
        }
      };
    };
  }
</script>

<div class="space-y-6">
  <SurfaceCard as="section" ariaLabelledby="insight" class="space-y-4">
    <a class={[link, "text-xs"]} href={observabilityHref}>← Observability</a>
    <div class="flex flex-wrap items-start justify-between gap-3">
      <h2
        id="insight"
        class="max-w-3xl text-xl font-semibold tracking-tight wrap-anywhere text-fg-primary"
      >
        {insight.title}
      </h2>
      <div class="flex flex-wrap items-center gap-2">
        <StatusBadge tone={badge.tone} label={badge.label} />
        <SeverityLabel severity={insight.severity} />
      </div>
    </div>
    <p class="text-sm text-fg-secondary">{insightNextStep(insight.state)}</p>
    <p class="text-xs text-fg-secondary">
      Written by {authorText(insight)}, <RelativeTime iso={insight.createdAt} />
      {#if insight.confidence}
        <span>· {insight.confidence} confidence</span>
      {/if}
    </p>
    {#if insight.similarDismissed > 0}
      <p class="text-xs text-fg-secondary">
        Ranked lower, as {insight.similarDismissed} with the same evidence
        {insight.similarDismissed === 1 ? "was" : "were"} dismissed before.
      </p>
    {/if}
  </SurfaceCard>

  {#if problem}
    <AlertBanner>{problem}</AlertBanner>
  {:else if message}
    <AlertBanner tone="ok">{message}</AlertBanner>
  {/if}
  {#if detail.beingFiled}
    <AlertBanner tone="status">Someone is filing this now. Reload in a moment.</AlertBanner>
  {:else if detail.filingWasInterrupted}
    <AlertBanner tone="warning" title="An earlier hand-off didn't finish">
      GitHub may already have the issue. Search
      <a
        class={link}
        rel="noreferrer"
        href={`https://github.com/${detail.repository}/issues?q=${encodeURIComponent(
          `is:issue label:garimpo-insight ${insight.publicId}`,
        )}`}>{detail.repository} for this insight</a
      >
      before you file it again.
    </AlertBanner>
  {/if}

  {#if insight.issueUrl}
    <SurfaceCard as="section" ariaLabelledby="issue" class="space-y-2">
      <SectionHeading id="issue" title="On GitHub" />
      <p class="text-sm">
        <a class={link} href={insight.issueUrl} rel="noreferrer">Issue #{insight.issueNumber}</a>,
        filed <RelativeTime iso={insight.filedAt} />{#if insight.issueClosedAt}, closed
          <RelativeTime iso={insight.issueClosedAt} />{/if}
      </p>
      {#if insight.state === "measuring"}
        <p class="text-sm text-fg-secondary">
          Next measurement: <RelativeTime iso={insight.measureAfter} text={dueText} />.
        </p>
      {/if}
    </SurfaceCard>
  {/if}

  {#if measurement?.measuredAt}
    <SurfaceCard as="section" ariaLabelledby="outcome" class="space-y-4">
      <SectionHeading id="outcome" title="Did it help?" />
      <p class="text-sm wrap-anywhere">
        {measurement.evidence.measure} of the tracked query went from
        <strong>{formatPoint(measurement.evidence.observedValue)}</strong> to
        <strong>{measurement.value === null ? "no value" : formatPoint(measurement.value)}</strong>.
        {measurement.better === "lower" ? "Lower" : "Higher"} is better.
      </p>
      <div class="grid gap-6 lg:grid-cols-2">
        <div class="min-w-0 space-y-2">
          <h3 class="text-sm font-semibold">Before</h3>
          <SignalChart label="the tracked query before" points={measurement.evidence.points} />
        </div>
        <div class="min-w-0 space-y-2">
          <h3 class="text-sm font-semibold">After</h3>
          <SignalChart label="the tracked query after" points={measurement.points} />
        </div>
      </div>
      <p class="text-xs text-fg-secondary">
        Measured <RelativeTime iso={measurement.measuredAt} />, from
        <RelativeTime iso={measurement.windowStart} /> to <RelativeTime
          iso={measurement.windowEnd}
        />.
      </p>
    </SurfaceCard>
  {/if}

  {#if insight.dismissal}
    <SurfaceCard as="section" ariaLabelledby="dismissed" class="space-y-2">
      <SectionHeading
        id="dismissed"
        title={`Dismissed: ${labelOf(INSIGHT_DISMISSALS, insight.dismissal).toLowerCase()}`}
      />
      {#if insight.dismissNote}
        <p class="whitespace-pre-wrap wrap-anywhere">{insight.dismissNote}</p>
      {/if}
      <p class="text-xs text-fg-secondary"><RelativeTime iso={insight.dismissedAt} /></p>
    </SurfaceCard>
  {/if}

  <SurfaceCard as="section" ariaLabelledby="happening" class="space-y-5">
    <div class="space-y-2">
      <SectionHeading id="happening" title="What is happening" />
      <p class="max-w-3xl leading-relaxed whitespace-pre-wrap wrap-anywhere">{insight.summary}</p>
    </div>
    {#if insight.importance}
      <div class="space-y-2">
        <SectionHeading id="importance" title="Why it matters" level="h3" />
        <p class="max-w-3xl leading-relaxed whitespace-pre-wrap wrap-anywhere">
          {insight.importance}
        </p>
      </div>
    {/if}
    <div class="space-y-3">
      <SectionHeading id="evidence" title="Evidence" level="h3" />
      <p class="text-sm text-fg-secondary">
        garimpo ran each query again and got the same values. The text above is the agent's.
      </p>
      <ul class="space-y-3">
        {#each insight.evidence as cited, index (index)}
          <li class="space-y-2 rounded-control border border-border-subtle p-4">
            <p class="text-sm wrap-anywhere">
              {cited.measure}
              {#if cited.series && cited.series !== "{}"}of
                <span class="font-mono">{cited.series}</span>
              {/if}
              was <strong>{formatPoint(cited.observedValue)}</strong>
              <span class="text-fg-secondary">
                (the agent said {formatPoint(cited.citedValue)}), from
                <RelativeTime iso={cited.windowStart} /> to <RelativeTime iso={cited.windowEnd} />
              </span>
            </p>
            <SignalChart label={cited.query || "every line"} points={cited.points} />
            <pre
              class="rounded-control bg-canvas p-3 font-mono text-xs whitespace-pre-wrap
                     wrap-anywhere">{cited.query || "every line"}</pre>
            {#if cited.exploreUrl}
              <a class={[link, "text-xs"]} href={cited.exploreUrl} rel="noreferrer">
                Open in Grafana
              </a>
            {/if}
          </li>
        {/each}
        {#each insight.databaseEvidence as cited, index (index)}
          <li class="space-y-2 rounded-control border border-border-subtle p-4">
            <p class="text-sm wrap-anywhere">
              {cited.column ?? "The number of rows"} was
              <strong>{formatPoint(cited.observedValue)}</strong>
              <span class="text-fg-secondary">
                (the agent said {formatPoint(cited.citedValue)}), read
                <RelativeTime iso={cited.askedAt} />{cited.savedQuery
                  ? `, by the saved query ${cited.savedQuery}`
                  : ""}
              </span>
            </p>
            <pre
              class="rounded-control bg-canvas p-3 font-mono text-xs whitespace-pre-wrap
                     wrap-anywhere">{cited.query}</pre>
          </li>
        {/each}
      </ul>
    </div>
  </SurfaceCard>

  {#if detail.options.length > 0}
    <OptionCards
      options={detail.options}
      recommended={detail.recommended}
      chosen={detail.chosen}
      chosenLabel="Filed"
      {selected}
      onchoose={isOpen ? (option) => (selected = option) : undefined}
      disabled={pending !== null}
    />
  {:else}
    <SurfaceCard as="section" ariaLabelledby="action" class="space-y-2">
      <SectionHeading id="action" title="What to do" />
      <p class="whitespace-pre-wrap wrap-anywhere">{insight.action}</p>
    </SurfaceCard>
  {/if}

  {#if isOpen}
    <SurfaceCard as="section" ariaLabelledby="file" class="space-y-4">
      <SectionHeading id="file" title="Hand off to GitHub" />
      {#if detail.isPublic}
        <AlertBanner tone="warning" title={`${detail.repository} is public`}>
          Anyone can read this issue. garimpo left out copied log lines, log queries, personal
          details of known shapes and database evidence. Read the agent's text before you file it.
          What you add yourself is sent as you write it.
        </AlertBanner>
      {:else}
        <p class="text-sm text-fg-secondary">
          This issue goes to {detail.repository}. garimpo left out copied log lines and log queries.
          What you add yourself is sent as you write it.
        </p>
      {/if}
      <form method="POST" action="?/file" class="space-y-4" use:enhance={submitting("file")}>
        <HiddenInput name="option" value={detail.options.length > 0 ? String(selected) : ""} />
        <TextInput
          name="title"
          label="Issue title"
          required
          maxlength={ISSUE_TITLE_MAX_LENGTH}
          bind:value={() => draft.title, (title) => edit({ title })}
        />
        <TextareaInput
          name="body"
          label="Issue text"
          required
          rows={18}
          mono
          bind:value={() => draft.body, (body) => edit({ body })}
        />
        <div class="space-y-1 text-sm text-fg-secondary">
          <p>garimpo adds this at the end:</p>
          <pre
            class="font-mono text-xs whitespace-pre-wrap wrap-anywhere">{detail.issueFooter}</pre>
        </div>
        <div class="flex flex-wrap items-center gap-3">
          <Button
            type="submit"
            disabled={pending !== null || !detail.canFile || detail.beingFiled}
            aria-describedby={detail.canFile ? undefined : "cannot-file"}
          >
            {pending === "file" ? "Filing the issue…" : "File this issue"}
          </Button>
          {#if !detail.canFile}
            <p id="cannot-file" class="text-sm text-fg-secondary">
              garimpo needs its GitHub App to file issues.
            </p>
          {/if}
        </div>
      </form>
    </SurfaceCard>

    <SurfaceCard as="section" ariaLabelledby="dismiss" class="space-y-4">
      <SectionHeading id="dismiss" title="Dismiss" />
      <form method="POST" action="?/dismiss" class="space-y-4" use:enhance={submitting("dismiss")}>
        <SelectInput name="dismissal" label="Why?" required wrapperClass="max-w-md">
          <option value="">Choose a reason</option>
          {#each INSIGHT_DISMISSALS as reason (reason.id)}
            <option value={reason.id}>{reason.label}: {reason.description}</option>
          {/each}
        </SelectInput>
        <TextareaInput
          name="note"
          label="Anything else the next analysis should know (optional)"
          rows={2}
          maxlength={PROSE_MAX_LENGTH}
        />
        <Button type="submit" variant="secondary" disabled={pending !== null || detail.beingFiled}>
          {pending === "dismiss" ? "Dismissing…" : "Dismiss"}
        </Button>
      </form>
    </SurfaceCard>
  {/if}
</div>
