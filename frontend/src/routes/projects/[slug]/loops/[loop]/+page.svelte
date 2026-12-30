<script lang="ts">
  import { enhance } from "$app/forms";
  import { invalidate } from "$app/navigation";
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import LoopForm from "$lib/components/loops/LoopForm.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TabList from "$lib/components/ui/TabList.svelte";
  import {
    buildSuggestionTabs,
    defaultSuggestionTab,
    visibleSuggestionsForTab,
    type SuggestionTab,
  } from "$lib/components/loops/loop-ui";
  import { analysisStateBadge, failureText, rejectionText } from "$lib/analyses";
  import {
    LOOP_CADENCES,
    boardOf,
    contextFileStatusBadge,
    contextFileWarning,
    formatBytesKiB,
    formatCost,
    formatTokens,
    impactText,
    isRunOpen,
    labelOf,
    runBlocker,
    shortSha,
    suggestionBadge,
    usageText,
  } from "$lib/loops";
  import type { PageProps } from "./$types";

  const REFRESH_EVERY_MS = 10_000;

  let { data, form, params }: PageProps = $props();
  const tabUid = $props.id();
  let asking = $state(false);
  let pausing = $state(false);
  let picked = $state<{ loopId: string; tab: SuggestionTab } | null>(null);

  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";
  const loop = $derived(data.loop);
  const board = $derived(boardOf(data.suggestions));
  const suggestionTabs = $derived(buildSuggestionTabs(board));
  const activeTab = $derived(
    picked?.loopId === loop.publicId ? picked.tab : defaultSuggestionTab(board),
  );
  const activeSuggestions = $derived(visibleSuggestionsForTab(board, activeTab));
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
        <div class="flex flex-wrap items-center gap-2.5">
          <h2 id="loop-name" class="text-xl font-semibold wrap-anywhere">{loop.settings.name}</h2>
          {#if loop.paused}
            <StatusBadge tone="neutral" label="Paused" size="sm" live={false} />
          {/if}
        </div>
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
          action="?/pause"
          use:enhance={() => {
            pausing = true;
            return async ({ update }) => {
              try {
                await update();
              } finally {
                pausing = false;
              }
            };
          }}
        >
          <HiddenInput name="paused" value={loop.paused ? "false" : "true"} />
          <Button type="submit" variant="secondary" disabled={pausing}>
            {pausing ? (loop.paused ? "Resuming…" : "Pausing…") : loop.paused ? "Resume" : "Pause"}
          </Button>
        </form>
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
      <div class="space-y-4">
        <TabList
          label="Filter suggestions by status"
          items={suggestionTabs}
          value={activeTab}
          onchange={(next) => {
            picked = { loopId: loop.publicId, tab: next };
          }}
          tabIdPrefix={`${tabUid}-tab`}
          panelIdPrefix={`${tabUid}-panel`}
        />
        <div
          role="tabpanel"
          id={`${tabUid}-panel-${activeTab}`}
          aria-labelledby={`${tabUid}-tab-${activeTab}`}
        >
          {#if activeSuggestions.suggestions.length === 0}
            <p
              class="rounded-control border border-dashed border-border-default px-4 py-6 text-sm
                     text-fg-secondary"
            >
              {activeSuggestions.emptyMessage}
            </p>
          {:else}
            <ul
              class="divide-y divide-border-subtle overflow-hidden rounded-card border
                     border-border-subtle bg-surface-subtle/40"
            >
              {#each activeSuggestions.suggestions as suggestion (suggestion.publicId)}
                {@const badge = suggestionBadge(suggestion.state)}
                <li>
                  <a
                    href={`/inbox/suggestion/${suggestion.publicId}`}
                    class="flex flex-col justify-between gap-2 px-5 py-4 transition-colors
                           hover:bg-surface-elevated/60 sm:flex-row sm:items-center sm:gap-4"
                  >
                    <span class="min-w-0 text-sm font-medium text-fg-primary wrap-anywhere">
                      {suggestion.title}
                    </span>
                    <span
                      class="flex shrink-0 flex-wrap items-center gap-3 text-xs text-fg-secondary"
                    >
                      <StatusBadge tone={badge.tone} label={badge.label} size="sm" live={false} />
                      <span class="sm:w-28 sm:text-right">{impactText(suggestion.impact)}</span>
                    </span>
                  </a>
                </li>
              {/each}
            </ul>
          {/if}
        </div>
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
              <RelativeTime iso={run.requestedAt} />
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
            {#if run.contextFiles.length > 0}
              <div class="space-y-1.5 pt-1">
                <p class="text-xs font-medium text-fg-secondary">Context files</p>
                <ul class="space-y-1 text-xs">
                  {#each run.contextFiles as file, index (`${index}-${file.filePath}`)}
                    {@const fileBadge = contextFileStatusBadge(file.status)}
                    <li class="flex flex-wrap items-center gap-2">
                      <StatusBadge
                        tone={fileBadge.tone}
                        label={fileBadge.label}
                        size="sm"
                        live={false}
                      />
                      {#if file.status === "loaded"}
                        <code class="font-mono text-fg-primary wrap-anywhere">{file.filePath}</code>
                        {#if file.commitSha}
                          <code
                            class="rounded border border-border-subtle bg-surface-subtle px-1.5
                                   py-0.5 font-mono text-fg-secondary"
                            title={`Loaded at commit ${file.commitSha}`}
                          >
                            {shortSha(file.commitSha)}
                          </code>
                        {/if}
                        {#if file.byteLen !== null}
                          <span class="text-fg-secondary">{formatBytesKiB(file.byteLen)}</span>
                        {/if}
                      {:else}
                        <span class="text-status-warning-text wrap-anywhere">
                          {contextFileWarning(file)}
                        </span>
                      {/if}
                    </li>
                  {/each}
                </ul>
              </div>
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
