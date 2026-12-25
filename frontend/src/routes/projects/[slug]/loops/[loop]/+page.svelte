<script lang="ts">
  import { enhance } from "$app/forms";
  import { invalidate } from "$app/navigation";
  import Timestamp from "$lib/components/Timestamp.svelte";
  import LoopForm from "$lib/components/loops/LoopForm.svelte";
  import {
    AlertBanner,
    Button,
    HiddenInput,
    SectionHeading,
    StatusBadge,
    SurfaceCard,
  } from "$lib/components/ui";
  import { analysisStateBadge, failureText, rejectionText } from "$lib/analyses";
  import {
    LOOP_CADENCES,
    boardOf,
    formatCost,
    formatTokens,
    impactText,
    isRunOpen,
    labelOf,
    runBlocker,
    suggestionBadge,
    usageText,
  } from "$lib/loops";
  import type { PageProps } from "./$types";

  const REFRESH_EVERY_MS = 10_000;

  let { data, form, params }: PageProps = $props();
  let asking = $state(false);

  const link = "text-accent underline underline-offset-2 hover:text-accent-hover";
  const loop = $derived(data.loop);
  const board = $derived(boardOf(data.suggestions));
  const blocker = $derived(runBlocker(loop));
  const isRunning = $derived(isRunOpen(loop.lastRun));

  $effect(() => {
    if (!isRunning) {
      return;
    }
    const timer = setInterval(() => {
      if (document.visibilityState === "visible") {
        void invalidate("garimpo:loop");
      }
    }, REFRESH_EVERY_MS);
    return () => clearInterval(timer);
  });
</script>

<div class="space-y-8">
  {#if form && "problem" in form && form.problem}
    <AlertBanner>{form.problem}</AlertBanner>
  {:else if form && "message" in form && form.message}
    <AlertBanner tone="ok">{form.message}</AlertBanner>
  {/if}

  <SurfaceCard as="section" ariaLabelledby="loop-name" class="space-y-4">
    <a
      class="inline-flex min-h-6 text-xs text-fg-secondary hover:text-fg-primary hover:underline"
      href={`/projects/${params.slug}/loops`}>← All loops</a
    >
    <div class="flex flex-wrap items-start justify-between gap-4">
      <div class="min-w-0 max-w-3xl flex-[1_1_20rem] space-y-2">
        <h2 id="loop-name" class="text-xl font-semibold wrap-anywhere">{loop.settings.name}</h2>
        <p class="whitespace-pre-wrap text-fg-secondary wrap-anywhere">{loop.settings.objective}</p>
        <p class="text-xs text-fg-secondary">
          {labelOf(LOOP_CADENCES, loop.settings.cadence)} · Last 7 days: {usageText(loop)}
        </p>
        {#if data.template}
          <p class="text-xs text-fg-secondary">Template: {data.template.settings.name}</p>
        {/if}
        {#if loop.settings.pageUrl}
          <p class="text-sm">
            Redesigns
            <a class={[link, "wrap-anywhere"]} href={loop.settings.pageUrl} rel="noreferrer"
              >{loop.settings.pageUrl}</a
            >
          </p>
        {/if}
        {#if loop.settings.tour.length > 0}
          <p class="text-sm">Visits these pages:</p>
          <ul class="flex flex-wrap gap-x-4 gap-y-1 text-sm">
            {#each loop.settings.tour as page (page.url)}
              <li class="wrap-anywhere">
                <a class={link} href={page.url} rel="noreferrer">{page.label}</a>
                {#if page.isCompetitor}<span class="text-fg-secondary">(competitor)</span>{/if}
              </li>
            {/each}
          </ul>
        {/if}
      </div>
      <div class="flex flex-wrap gap-2">
        <form
          method="POST"
          action="?/run"
          use:enhance={() => {
            asking = true;
            return async ({ update }) => {
              try {
                await update();
              } finally {
                asking = false;
              }
            };
          }}
        >
          <Button
            type="submit"
            disabled={asking || blocker !== null}
            aria-describedby={blocker === null ? undefined : "run-blocker"}
          >
            {asking ? "Asking…" : "Run now"}
          </Button>
        </form>
        <form method="POST" action="?/pause" use:enhance>
          <HiddenInput name="paused" value={loop.paused ? "false" : "true"} />
          <Button type="submit" variant="secondary">{loop.paused ? "Resume" : "Pause"}</Button>
        </form>
      </div>
    </div>
    {#if blocker !== null}
      <p id="run-blocker" role="status" class="text-sm text-fg-secondary">{blocker}</p>
    {/if}
  </SurfaceCard>

  <section aria-labelledby="board" class="space-y-4">
    <SectionHeading id="board" title="Suggestions" />
    {#if data.suggestions.length === 0}
      <p class="text-sm text-fg-secondary">
        {#if isRunning}
          The agent is looking. This page refreshes by itself.
        {:else if data.runs.length === 0}
          This loop never ran. Run it now, or wait for its schedule.
        {:else}
          No run suggested anything yet. The runs below say what they looked at.
        {/if}
      </p>
    {:else}
      <div class="grid gap-4 md:grid-cols-2 xl:grid-cols-5">
        {#each board as column (column.id)}
          <section aria-labelledby={`column-${column.id}`} class="min-w-0 space-y-3">
            <h3 id={`column-${column.id}`} class="flex gap-2 text-sm font-semibold">
              {column.label}
              <span class="font-mono text-fg-secondary">{column.suggestions.length}</span>
            </h3>
            {#if column.suggestions.length === 0}
              <p
                class="rounded-control border border-dashed border-border-default px-3 py-4 text-xs
                       text-fg-secondary"
              >
                {column.empty}
              </p>
            {:else}
              <ul class="space-y-3">
                {#each column.suggestions as suggestion (suggestion.publicId)}
                  {@const badge = suggestionBadge(suggestion.state)}
                  <li>
                    <a
                      href={`/inbox/suggestion/${suggestion.publicId}`}
                      class="surface-card block space-y-2 rounded-control border
                             border-border-subtle p-4 transition-colors hover:border-border-strong"
                    >
                      <span class="block text-sm font-medium wrap-anywhere">{suggestion.title}</span
                      >
                      <span class="flex flex-wrap items-center gap-2 text-xs text-fg-secondary">
                        <StatusBadge tone={badge.tone} label={badge.label} size="sm" live={false} />
                        <span>{impactText(suggestion.impact)}</span>
                      </span>
                    </a>
                  </li>
                {/each}
              </ul>
            {/if}
          </section>
        {/each}
      </div>
    {/if}
  </section>

  <section aria-labelledby="runs" class="space-y-4">
    <SectionHeading id="runs" title="Runs" />
    {#if data.runs.length === 0}
      <p class="text-sm text-fg-secondary">No runs yet.</p>
    {:else}
      <ul class="divide-y divide-border-subtle rounded-card border border-border-subtle">
        {#each data.runs as run (run.publicId)}
          {@const badge = analysisStateBadge(run.state)}
          <li class="space-y-2 px-5 py-4">
            <p class="flex flex-wrap items-center gap-2 text-xs text-fg-secondary">
              <StatusBadge tone={badge.tone} label={badge.label} size="sm" live={false} />
              <Timestamp iso={run.requestedAt} />
              <span>{run.trigger === "cadence" ? "on schedule" : "by hand"}</span>
              <span aria-hidden="true">·</span>
              <span>{formatTokens(run.tokens)} tokens</span>
              {#if run.costMicrousd !== null}
                <span aria-hidden="true">·</span>
                <span>{formatCost(run.costMicrousd)} at API prices</span>
              {/if}
              {#if run.model}
                <span aria-hidden="true">·</span>
                <span class="font-mono">{run.model}</span>
              {/if}
            </p>
            {#if run.summary}
              <p class="text-sm whitespace-pre-wrap wrap-anywhere">{run.summary}</p>
            {/if}
            {#if run.lastFailure}
              <p class="text-sm text-status-error-text">
                Attempt {run.attempts}: {failureText(run.lastFailure)}.
              </p>
            {/if}
            {#if run.rejections.length > 0}
              <details class="text-sm text-fg-secondary">
                <summary class="cursor-pointer py-1">{run.rejections.length} rejected</summary>
                <ul class="mt-2 list-disc space-y-1 pl-5">
                  {#each run.rejections as rejection}
                    <li class="wrap-anywhere">
                      {rejection.title}: {rejectionText(rejection.reason)}
                    </li>
                  {/each}
                </ul>
              </details>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  <details class="rounded-card border border-border-subtle p-5">
    <summary class="cursor-pointer font-medium">Settings</summary>
    <div class="mt-5">
      {#key loop.publicId}
        <LoopForm
          action="?/save"
          settings={loop.settings}
          pages={data.template?.pages ?? null}
          submitLabel="Save"
        />
      {/key}
    </div>
  </details>
</div>
