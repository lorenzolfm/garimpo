<script lang="ts">
  import { enhance } from "$app/forms";
  import Timestamp from "$lib/components/Timestamp.svelte";
  import DesignCanvas from "$lib/components/loops/DesignCanvas.svelte";
  import DesignSystem from "$lib/components/loops/DesignSystem.svelte";
  import PageEvidence from "$lib/components/loops/PageEvidence.svelte";
  import SignalChart from "$lib/components/loops/SignalChart.svelte";
  import {
    AlertBanner,
    Button,
    ChoiceInput,
    CopyButton,
    DataTable,
    HiddenInput,
    PageHeader,
    SectionHeading,
    SelectInput,
    StatusBadge,
    SurfaceCard,
    TextInput,
    TextareaInput,
  } from "$lib/components/ui";
  import { pickable, versionTitle, type DesignVersionView } from "$lib/design-canvas";
  import { hasExternalOpenDialog, isEditableTarget } from "$lib/keyboard-shortcuts";
  import {
    ISSUE_TITLE_MAX_LENGTH,
    PROSE_MAX_LENGTH,
    SUGGESTION_OUTCOMES,
    impactText,
    labelOf,
    nextStep,
    optionOfKey,
    shipCommand,
    suggestionBadge,
    type SuggestionDetailView,
  } from "$lib/loops";
  import { untrack } from "svelte";

  interface Props {
    detail: SuggestionDetailView;
    problem?: string;
    message?: string;
  }

  let { detail, problem, message }: Props = $props();

  const suggestion = $derived(detail.item.suggestion);
  const badge = $derived(suggestionBadge(suggestion.state));
  const isNew = $derived(suggestion.state === "new");
  const awaitsReflection = $derived(suggestion.state === "merged" || suggestion.state === "closed");
  const loopHref = $derived(
    `/projects/${detail.item.projectSlug}/loops/${detail.item.loopPublicId}`,
  );

  let selected = $state(untrack(() => detail.chosen ?? detail.recommended));
  let pickedId = $state(
    untrack(() => {
      const { design } = detail;
      return design && (design.chosenVersion ?? pickable(design, selected)?.publicId ?? null);
    }),
  );
  let edits = $state<Record<string, { issueTitle?: string; issueBody?: string }>>({});
  let pending = $state<"start" | "dismiss" | "reflect" | null>(null);

  const picked = $derived(
    detail.design?.versions.find((version) => version.publicId === pickedId) ?? null,
  );
  const draftKey = $derived(picked?.publicId ?? String(selected));
  const draft = $derived({ ...(picked ?? detail.options[selected]), ...edits[draftKey] });
  const needsVersion = $derived(detail.design !== null && picked === null);

  function choose(option: number) {
    selected = option;
    if (detail.design !== null && picked?.option !== option) {
      pickedId = pickable(detail.design, option)?.publicId ?? null;
    }
  }

  function pick(version: DesignVersionView) {
    selected = version.option;
    pickedId = version.publicId;
  }

  function edit(change: { issueTitle?: string; issueBody?: string }) {
    edits[draftKey] = { ...edits[draftKey], ...change };
  }

  const link = "text-accent underline underline-offset-2 hover:text-accent-hover";

  function submitting(action: "start" | "dismiss" | "reflect") {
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

  function chooseByKey(event: KeyboardEvent) {
    if (
      !isNew ||
      pending !== null ||
      event.defaultPrevented ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey ||
      hasExternalOpenDialog(document, null)
    ) {
      return;
    }
    const target = event.target;
    const isChoice = target instanceof HTMLInputElement && target.type === "radio";
    if (!isChoice && isEditableTarget(target)) {
      return;
    }
    const option = optionOfKey(event.key, detail.options.length);
    if (option !== null) {
      event.preventDefault();
      choose(option);
    }
  }
</script>

<svelte:window onkeydown={chooseByKey} />

<div class="space-y-6">
  <PageHeader title={suggestion.title} compact>
    {#snippet eyebrow()}
      <p class="flex flex-wrap items-center gap-2 text-xs text-fg-secondary">
        <a class={link} href="/inbox">Inbox</a>
        <span aria-hidden="true">/</span>
        <a class={[link, "font-mono"]} href={`/projects/${detail.item.projectSlug}/loops`}>
          {detail.item.projectSlug}
        </a>
        <span aria-hidden="true">/</span>
        <a class={link} href={loopHref}>{detail.item.loopName}</a>
      </p>
    {/snippet}
    {nextStep(suggestion.state)}
    {#snippet status()}
      <div class="flex flex-wrap items-center gap-2">
        <StatusBadge tone={badge.tone} label={badge.label} />
        <span class="text-sm text-fg-secondary">{impactText(suggestion.impact)}</span>
      </div>
    {/snippet}
  </PageHeader>

  {#if problem}
    <AlertBanner>{problem}</AlertBanner>
  {:else if message}
    <AlertBanner tone="ok">{message}</AlertBanner>
  {/if}
  {#if detail.beingStarted}
    <AlertBanner tone="status">
      Someone is starting this suggestion now. Reload in a moment.
    </AlertBanner>
  {:else if detail.startWasInterrupted}
    <AlertBanner tone="warning" title="An earlier start didn't finish">
      GitHub may already have the issue. Search
      <a
        class={link}
        rel="noreferrer"
        href={`https://github.com/${detail.repository}/issues?q=${encodeURIComponent(
          `is:issue label:garimpo-loop ${suggestion.publicId}`,
        )}`}>{detail.repository} for this suggestion</a
      >
      before you start it again.
    </AlertBanner>
  {/if}

  {#if suggestion.issueUrl}
    <SurfaceCard as="section" ariaLabelledby="issue" class="space-y-4">
      <SectionHeading id="issue" title="On GitHub" />
      <p class="flex flex-wrap gap-x-5 gap-y-2">
        <a class={link} href={suggestion.issueUrl} rel="noreferrer">
          Issue #{suggestion.issueNumber}
        </a>
        {#if suggestion.pullRequestUrl}
          <a class={link} href={suggestion.pullRequestUrl} rel="noreferrer">
            Pull request #{suggestion.pullRequestNumber}
          </a>
        {/if}
      </p>
      {#if suggestion.state === "started"}
        {@const command = shipCommand(suggestion.issueUrl)}
        <div class="space-y-2">
          <p class="text-sm text-fg-secondary">
            Hand it to lune from a checkout, or do it yourself. garimpo follows the pull request
            that says <code class="font-mono">Closes #{suggestion.issueNumber}</code>.
          </p>
          <div class="flex flex-wrap items-center gap-3">
            <code class="rounded-control bg-canvas px-3 py-2 font-mono text-xs wrap-anywhere">
              {command}
            </code>
            <CopyButton value={command} label="Copy command" />
          </div>
        </div>
      {/if}
    </SurfaceCard>
  {/if}

  {#if awaitsReflection}
    <SurfaceCard as="section" ariaLabelledby="reflect" class="space-y-4">
      <SectionHeading id="reflect" title="Did it work?" />
      <form method="POST" action="?/reflect" class="space-y-4" use:enhance={submitting("reflect")}>
        <SelectInput name="outcome" label="Outcome" wrapperClass="max-w-xs">
          {#each SUGGESTION_OUTCOMES as outcome (outcome.id)}
            <option value={outcome.id}>{outcome.label}</option>
          {/each}
        </SelectInput>
        <TextareaInput
          name="note"
          label="What you saw (optional)"
          rows={3}
          maxlength={PROSE_MAX_LENGTH}
        />
        <Button type="submit" disabled={pending !== null}>
          {pending === "reflect" ? "Recording…" : "Record"}
        </Button>
      </form>
    </SurfaceCard>
  {/if}

  {#if suggestion.outcome}
    <SurfaceCard as="section" ariaLabelledby="outcome" class="space-y-2">
      <SectionHeading id="outcome" title={labelOf(SUGGESTION_OUTCOMES, suggestion.outcome)} />
      {#if suggestion.outcomeNote}
        <p class="whitespace-pre-wrap wrap-anywhere">{suggestion.outcomeNote}</p>
      {/if}
    </SurfaceCard>
  {/if}
  {#if suggestion.dismissReason}
    <SurfaceCard as="section" ariaLabelledby="dismissed" class="space-y-2">
      <SectionHeading id="dismissed" title="Why it was dismissed" />
      <p class="whitespace-pre-wrap wrap-anywhere">{suggestion.dismissReason}</p>
    </SurfaceCard>
  {/if}

  <SurfaceCard as="section" ariaLabelledby="problem" class="space-y-5">
    <SectionHeading id="problem" title="Problem" />
    <p class="max-w-3xl leading-relaxed whitespace-pre-wrap wrap-anywhere">{suggestion.problem}</p>
    <div class="space-y-3">
      <SectionHeading id="evidence" title="Evidence" level="h3" />
      <p class="text-sm text-fg-secondary">
        {#if detail.design}
          garimpo opened the page itself and drew each design below in the same browser.
        {:else if detail.pages.length > 0}
          garimpo visited the pages itself, ran each query again and checked that each run is in
          this project. The words beside them are the agent's.
        {:else}
          garimpo ran each query again and checked that each run is in this project. The words
          beside them are the agent's.
        {/if}
      </p>
      <ul class="space-y-3">
        {#each detail.pages as page}
          <PageEvidence {page} {suggestion} projectSlug={detail.item.projectSlug} />
        {/each}
        {#each detail.runs as run}
          <li class="space-y-1 rounded-control border border-border-subtle p-4">
            <p class="wrap-anywhere">{run.note}</p>
            <p class="flex flex-wrap gap-x-3 text-xs text-fg-secondary">
              <a class={link} href={`/runs/${run.runId}`}>Run {run.runId}</a>
              <span>{run.state}</span>
              <span class="font-mono wrap-anywhere">{run.refName}</span>
              <span class="font-mono">{run.headSha.slice(0, 8)}</span>
              <Timestamp iso={run.createdAt} />
            </p>
          </li>
        {/each}
        {#each detail.signals as signal}
          <li class="space-y-2 rounded-control border border-border-subtle p-4">
            <p class="wrap-anywhere">{signal.note}</p>
            <p class="text-xs text-fg-secondary wrap-anywhere">
              {signal.measure}
              {#if signal.series && signal.series !== "{}"}of <span class="font-mono"
                  >{signal.series}</span
                >{/if}
              was {signal.observedValue} (the agent said {signal.citedValue}), from
              <Timestamp iso={signal.windowStart} /> to <Timestamp iso={signal.windowEnd} />
            </p>
            <SignalChart label={signal.note} points={signal.points} />
            <pre
              class="rounded-control bg-canvas p-3 font-mono text-xs whitespace-pre-wrap
                     wrap-anywhere">{signal.query}</pre>
          </li>
        {/each}
      </ul>
    </div>
    {#if detail.comparison.length > 0}
      <div class="space-y-3">
        <SectionHeading id="comparison" title="Compared with competitors" level="h3" />
        <p class="text-sm text-fg-secondary">
          The agent's reading of the screenshots above. garimpo didn't check it.
        </p>
        <DataTable
          caption="This product compared with its competitors"
          columns={[{ label: "Aspect" }, { label: "This product" }, { label: "Competitors" }]}
        >
          {#each detail.comparison as row}
            <tr class="align-top">
              <th scope="row" class="min-w-32 px-4 py-3 text-left font-medium wrap-anywhere">
                {row.aspect}
              </th>
              <td class="min-w-48 px-4 py-3 wrap-anywhere">{row.ours}</td>
              <td class="min-w-48 px-4 py-3 wrap-anywhere">{row.theirs}</td>
            </tr>
          {/each}
        </DataTable>
      </div>
    {/if}
  </SurfaceCard>

  {#if detail.design}
    <DesignCanvas
      suggestionId={suggestion.publicId}
      design={detail.design}
      {isNew}
      picked={pickedId}
      onpick={pick}
    />
  {/if}

  <section aria-labelledby="options" class="space-y-4">
    <SectionHeading id="options" title="Options" />
    <div
      class={["grid gap-4", detail.options.length === 3 ? "lg:grid-cols-3" : "lg:grid-cols-2"]}
      role={isNew ? "radiogroup" : undefined}
      aria-labelledby={isNew ? "options" : undefined}
    >
      {#each detail.options as option, index}
        <div
          class={[
            "surface-card flex min-w-0 flex-col gap-4 rounded-card border p-5",
            index === selected ? "border-accent" : "border-border-subtle",
          ]}
        >
          <div class="flex flex-wrap gap-2">
            {#if index === detail.recommended}
              <StatusBadge tone="info" label="Recommended" size="sm" live={false} />
            {/if}
            {#if index === detail.chosen}
              <StatusBadge tone="ok" label="Started" size="sm" live={false} />
            {/if}
            <StatusBadge
              tone={option.riskLevel === "high"
                ? "error"
                : option.riskLevel === "medium"
                  ? "warning"
                  : "neutral"}
              label={`${option.riskLevel} risk`}
              size="sm"
              live={false}
            />
          </div>
          <h3 class="font-semibold wrap-anywhere">{option.title}</h3>
          <p class="text-sm whitespace-pre-wrap wrap-anywhere">{option.summary}</p>
          <dl class="space-y-3 text-sm">
            <div>
              <dt class="text-xs font-semibold text-fg-secondary">Impact</dt>
              <dd class="wrap-anywhere">{option.impact}</dd>
            </div>
            <div>
              <dt class="text-xs font-semibold text-fg-secondary">Scope</dt>
              <dd class="wrap-anywhere">{option.scope}</dd>
            </div>
            <div>
              <dt class="text-xs font-semibold text-fg-secondary">Risk</dt>
              <dd class="wrap-anywhere">{option.risk}</dd>
            </div>
          </dl>
          {#if isNew}
            <ChoiceInput
              name="choice"
              value={String(index)}
              checked={index === selected}
              onchange={() => choose(index)}
              disabled={pending !== null}
              aria-label={`Choose option ${index + 1}: ${option.title}`}
              class="mt-auto min-h-11"
            >
              {index === selected ? "Chosen" : "Choose"}
              <kbd class="hidden font-mono text-fg-secondary sm:inline">{index + 1}</kbd>
            </ChoiceInput>
          {/if}
        </div>
      {/each}
    </div>
  </section>

  {#if isNew}
    <SurfaceCard as="section" ariaLabelledby="start" class="space-y-4">
      <SectionHeading id="start" title="Start" />
      <p class="text-sm text-fg-secondary">
        This issue goes to {detail.repository}. An agent wrote it from data that others can
        influence, so read it before you start. Edit what you like.
      </p>
      <form method="POST" action="?/start" class="space-y-4" use:enhance={submitting("start")}>
        <HiddenInput name="option" value={String(selected)} />
        {#if detail.design}
          <HiddenInput name="version" value={picked?.publicId ?? ""} />
          <p role="status" class="text-sm">
            {#if picked}
              With the design of {versionTitle(picked).toLowerCase()}.
            {:else}
              No version of option {selected + 1} passes the checks. Ask for a revision first.
            {/if}
          </p>
        {/if}
        <TextInput
          name="title"
          label="Issue title"
          required
          maxlength={ISSUE_TITLE_MAX_LENGTH}
          bind:value={() => draft.issueTitle, (issueTitle) => edit({ issueTitle })}
        />
        <TextareaInput
          name="body"
          label="Issue text"
          required
          rows={18}
          mono
          bind:value={() => draft.issueBody, (issueBody) => edit({ issueBody })}
        />
        <details class="text-sm text-fg-secondary">
          <summary class="cursor-pointer py-1">garimpo adds this footer</summary>
          <pre
            class="mt-2 font-mono text-xs whitespace-pre-wrap
                   wrap-anywhere">{detail.issueFooter}</pre>
        </details>
        <div class="flex flex-wrap items-center gap-3">
          <Button
            type="submit"
            disabled={pending !== null || !detail.canFile || detail.beingStarted || needsVersion}
            aria-describedby={detail.canFile ? undefined : "cannot-file"}
          >
            {pending === "start" ? "Filing the issue…" : `Start option ${selected + 1}`}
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
        <TextareaInput
          name="reason"
          label="Why not? The loop learns from this"
          required
          rows={2}
          maxlength={PROSE_MAX_LENGTH}
        />
        <Button
          type="submit"
          variant="secondary"
          disabled={pending !== null || detail.beingStarted}
        >
          {pending === "dismiss" ? "Dismissing…" : "Dismiss"}
        </Button>
      </form>
    </SurfaceCard>
  {/if}

  {#if detail.design}
    <DesignSystem system={detail.design.system} />
  {/if}

  <SurfaceCard as="section" ariaLabelledby="history" class="space-y-3">
    <SectionHeading id="history" title="History" />
    <ol class="space-y-2 text-sm">
      {#each detail.events as event}
        <li class="flex flex-wrap gap-x-3">
          <span class="min-w-36 font-medium">{suggestionBadge(event.state).label}</span>
          <span class="text-fg-secondary"><Timestamp iso={event.at} /></span>
        </li>
      {/each}
    </ol>
  </SurfaceCard>
</div>
