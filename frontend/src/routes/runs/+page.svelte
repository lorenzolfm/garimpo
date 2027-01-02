<script lang="ts">
  import { failureCauseDescription } from "$lib/failures";
  import { applyAction, enhance, type SubmitFunction } from "$app/forms";
  import RunPriorityBadge from "$lib/components/RunPriorityBadge.svelte";
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { afterNavigate, goto, invalidate, refreshAll } from "$app/navigation";
  import { navigating } from "$app/state";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import LiveRefreshControl from "$lib/components/ui/LiveRefreshControl.svelte";
  import PageHeader from "$lib/components/ui/PageHeader.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import { hasExternalOpenDialog } from "$lib/keyboard-shortcuts";
  import { failureCauseLabel, runStateLabel, runTriggerLabel } from "$lib/labels";
  import { createLivePoll } from "$lib/live-poll.svelte";
  import {
    CLOSED_RUN_HINT_STATE,
    RUN_TRIGGERS,
    RUNS_FILTER_FALLBACK_ID,
    RUNS_RELEASE_BANNER_LINK_ID,
    buildRunsFilterLinkUrl,
    buildRunsUrl,
    captureHeldRunFocusNeighbors,
    dismissReleaseBannerFocusCandidateIds,
    formatRunSeconds,
    isRunHintOpen,
    isValidActorFilter,
    isValidBranchFilter,
    isValidShaFilter,
    normalizeActorFilter,
    normalizeBranchFilter,
    normalizeShaFilter,
    parseRunTriggerFilter,
    pendingTextFilterFields,
    releaseRunButtonId,
    releaseRunFocusCandidateIds,
    resolveRunHintState,
    runHintNoteId,
    runRowLinkId,
    runTimes,
    shortSha,
    shouldDismissRunHintOnKeydown,
    stateTone,
    toggleRunHintState,
    triggerFilterParam,
    type RunHintKind,
    type RunHintState,
    type RunStateFilter,
    type RunsFilters,
  } from "$lib/runs";
  import { onDestroy, tick, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import type { ActionData, PageData } from "./$types";

  const REFRESH_MS = 5_000;
  const SHADOW_MODE_HINT =
    "Shadow mode: posts neutral GitHub checks immediately and yields worker priority to gating " +
    "projects.";
  const BOT_PRS_HELD_HINT = "Bot pull requests are held until an operator releases them manually.";
  const CELL_FILTER_LINK_CLASS =
    "inline-flex min-h-11 items-center rounded-sm underline decoration-dotted underline-offset-2 " +
    "transition-colors hover:text-fg-primary hover:decoration-solid sm:min-h-7";

  const runColumns: DataTableColumns = [
    { label: "run" },
    { label: "state" },
    { label: "priority" },
    { label: "project" },
    { label: "ref" },
    { label: "commit" },
    { label: "trigger" },
    { label: "created" },
    { label: "held" },
    { label: "waited" },
    { label: "ran" },
    { label: "actions", align: "right" },
  ];

  const STATE_PRESETS: readonly { label: string; value: RunStateFilter | null }[] = [
    { label: "All", value: null },
    { label: "Failed", value: "failed" },
    { label: "Running", value: "running" },
    { label: "Waiting", value: "waiting" },
    { label: "Pending", value: "pending" },
    { label: "Held", value: "held" },
    { label: "Succeeded", value: "succeeded" },
    { label: "Cancelled", value: "cancelled" },
  ];

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let now = $state(new Date());
  let loadingOlder = $state(false);
  let loadOlderError = $state<string | null>(null);
  let filterError = $state<string | null>(null);
  let applyingFilters = $state(false);
  let openHint = $state.raw<RunHintState>(CLOSED_RUN_HINT_STATE);
  const releasingRunIds = new SvelteSet<string>();
  let dismissedForm = $state.raw<ActionData>(null);
  let navigationToken = 0;
  let destroyed = false;
  let sentinel: HTMLElement | undefined = $state();

  const activeForm = $derived(form === dismissedForm ? null : form);

  const projectFilter = $derived(data.filters.projectId ?? data.unknownProjectSlug ?? null);
  const stateFilter = $derived(data.filters.state ?? null);
  const branchFilter = $derived(data.filters.branch ?? null);
  const triggerFilter = $derived(data.filters.trigger ?? null);
  const actorFilter = $derived(data.filters.actor ?? null);
  const shaFilter = $derived(data.filters.sha ?? null);
  let projectInput = $derived(projectFilter ?? "");
  let triggerInput = $derived(triggerFilter === null ? "" : triggerFilterParam(triggerFilter));
  let branchInput = $derived(branchFilter ?? "");
  let actorInput = $derived(actorFilter ?? "");
  let shaInput = $derived(shaFilter ?? "");
  const pendingText = $derived(
    pendingTextFilterFields(
      { branch: branchInput, actor: actorInput, sha: shaInput },
      { branch: branchFilter, actor: actorFilter, sha: shaFilter },
    ),
  );
  const hasMetadataFilters = $derived(
    stateFilter !== null ||
      branchFilter !== null ||
      triggerFilter !== null ||
      actorFilter !== null ||
      shaFilter !== null,
  );
  const hasActiveFilters = $derived(
    projectFilter !== null ||
      hasMetadataFilters ||
      data.problem !== null ||
      branchInput !== "" ||
      actorInput !== "" ||
      shaInput !== "",
  );
  const currentFilters = $derived({ ...data.filters, projectId: projectFilter });
  function filterLinkUrl(overrides: Partial<RunsFilters>): string {
    return buildRunsFilterLinkUrl(
      currentFilters,
      { branch: branchInput, actor: actorInput, sha: shaInput },
      overrides,
    );
  }
  const hasUnknownProjectFilter = $derived(
    data.filters.projectId !== null &&
      !data.projects.some((project) => project.id === data.filters.projectId),
  );
  const activeProjectSlug = $derived(
    data.filters.projectId !== null
      ? (data.projectSummaries[data.filters.projectId]?.slug ?? null)
      : null,
  );

  async function applyFilters(next: Partial<RunsFilters>) {
    if (applyingFilters) {
      return;
    }
    applyingFilters = true;
    loadOlderError = null;
    filterError = null;
    try {
      await goto(filterLinkUrl(next), { reset: false });
    } catch (caught) {
      console.error("Filtering runs failed:", caught);
      filterError = "Could not apply filters. Try again.";
      projectInput = projectFilter ?? "";
      triggerInput = triggerFilter === null ? "" : triggerFilterParam(triggerFilter);
    } finally {
      applyingFilters = false;
    }
  }

  function submitTextFilters(event: SubmitEvent) {
    event.preventDefault();
    void applyFilters({
      branch: normalizeBranchFilter(branchInput),
      actor: normalizeActorFilter(actorInput),
      sha: normalizeShaFilter(shaInput),
    });
  }

  function clearAllFilters() {
    branchInput = "";
    actorInput = "";
    shaInput = "";
    void applyFilters({
      projectId: null,
      state: null,
      branch: null,
      trigger: null,
      actor: null,
      sha: null,
    });
  }

  async function loadOlder() {
    if (
      applyingFilters ||
      loadingOlder ||
      navigating.to !== null ||
      data.paging?.state !== "more"
    ) {
      return;
    }
    const nextShow = data.paging.nextShow;
    loadingOlder = true;
    loadOlderError = null;
    filterError = null;
    try {
      await goto(buildRunsUrl(currentFilters, nextShow), {
        reset: false,
        replace: true,
      });
    } catch (caught) {
      console.error("Loading older runs failed:", caught);
      loadOlderError = "Could not load older runs. Try again.";
    } finally {
      loadingOlder = false;
    }
  }

  $effect(() => {
    void data.show;
    if (
      applyingFilters ||
      navigating.to !== null ||
      sentinel === undefined ||
      data.paging?.state !== "more" ||
      loadOlderError !== null
    ) {
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          void loadOlder();
        }
      },
      { rootMargin: "400px" },
    );
    observer.observe(sentinel);
    return () => observer.disconnect();
  });

  const activeHint = $derived(resolveRunHintState(openHint, data.runs, data.projectSummaries));

  function toggleRunHint(runId: string, kind: RunHintKind): void {
    openHint = toggleRunHintState(activeHint, runId, kind);
  }

  $effect(() => {
    if (activeHint.kind === "closed") {
      untrack(() => {
        if (openHint.kind !== "closed") {
          openHint = CLOSED_RUN_HINT_STATE;
        }
      });
    }
  });

  $effect(() => {
    if (activeHint.kind === "closed") {
      return;
    }
    const handleWindowKeydown = (event: KeyboardEvent) => {
      const externalDialogOpen =
        typeof document !== "undefined" && hasExternalOpenDialog(document, null);
      if (shouldDismissRunHintOnKeydown(event, activeHint, externalDialogOpen)) {
        event.preventDefault();
        openHint = CLOSED_RUN_HINT_STATE;
      }
    };
    window.addEventListener("keydown", handleWindowKeydown);
    return () => {
      window.removeEventListener("keydown", handleWindowKeydown);
    };
  });

  afterNavigate(() => {
    navigationToken += 1;
    loadOlderError = null;
    filterError = null;
    openHint = CLOSED_RUN_HINT_STATE;
  });

  onDestroy(() => {
    destroyed = true;
  });

  function isKeyboardFocused(target: EventTarget | null): boolean {
    return target instanceof HTMLElement && target.matches(":focus-visible");
  }

  function focusFirstAvailable(candidateIds: readonly string[], scroll: boolean): void {
    for (const candidateId of candidateIds) {
      const element = document.getElementById(candidateId);
      if (element !== null && !element.matches(":disabled")) {
        element.focus({ preventScroll: !scroll });
        return;
      }
    }
  }

  function focusedElementExcept(elementId: string): HTMLElement | null {
    const focused = document.activeElement;
    return focused instanceof HTMLElement && focused !== document.body && focused.id !== elementId
      ? focused
      : null;
  }

  async function dismissReleaseBanner(event: MouseEvent) {
    const token = navigationToken;
    const scroll = isKeyboardFocused(event.currentTarget);
    const release = activeForm?.release ?? null;
    dismissedForm = form;
    await tick();
    if (destroyed || token !== navigationToken) {
      return;
    }
    focusFirstAvailable(
      dismissReleaseBannerFocusCandidateIds(release, data.runs[0]?.id ?? null),
      scroll,
    );
  }

  function submittingRelease(runId: string): SubmitFunction {
    return ({ submitter }) => {
      const token = navigationToken;
      const scroll = isKeyboardFocused(submitter);
      const neighbors = captureHeldRunFocusNeighbors(
        data.runs.filter((run) => run.state === "held").map((run) => run.id),
        runId,
      );
      releasingRunIds.add(runId);
      dismissedForm = form;
      return async ({ result }) => {
        let focusedElsewhere: HTMLElement | null = null;
        try {
          if (result.type === "success" && !destroyed) {
            await refreshAll();
          }
          if (destroyed) {
            return;
          }
          focusedElsewhere = focusedElementExcept(releaseRunButtonId(runId));
          await applyAction(result);
        } finally {
          releasingRunIds.delete(runId);
        }
        await tick();
        if (destroyed) {
          return;
        }
        if (focusedElsewhere !== null) {
          focusedElsewhere.focus({ preventScroll: true });
          return;
        }
        if (token !== navigationToken) {
          return;
        }
        focusFirstAvailable(
          releaseRunFocusCandidateIds(
            neighbors,
            result.type === "success" ? "deleted" : "retained",
            data.runs.find((run) => run.state === "held")?.id ?? null,
          ),
          scroll,
        );
      };
    };
  }

  function ignoreHeldEnter(event: KeyboardEvent) {
    if (event.repeat && event.key === "Enter") {
      event.preventDefault();
    }
  }

  const poll = createLivePoll({
    intervalMs: REFRESH_MS,
    refresh: async () => {
      now = new Date();
      await invalidate("garimpo:runs");
    },
    errorMessage: "Refreshing runs failed:",
    canRefresh: () => !applyingFilters && !loadingOlder,
  });
</script>

{#snippet dismissButton(label: string)}
  <Button
    type="button"
    variant="secondary"
    size="sm"
    aria-label={label}
    onclick={dismissReleaseBanner}
  >
    Dismiss
  </Button>
{/snippet}

<div class="space-y-6">
  <PageHeader title="Runs">
    {#if data.unknownProjectSlug}
      No matching project.
    {:else if activeProjectSlug}
      Every run for
      <span class="font-mono text-fg-primary">{activeProjectSlug}</span>, newest first. Older runs
      load as you scroll.
    {:else}
      Every run, newest first. Older runs load as you scroll.
    {/if}
    {#snippet status()}
      <div class="flex flex-wrap items-center gap-3">
        <LiveRefreshControl
          paused={poll.paused}
          status={poll.status}
          refreshing={poll.refreshing}
          onToggle={poll.togglePause}
          onRefresh={() => void poll.refresh()}
        />
        {#if activeProjectSlug}
          <Button
            href={`/performance?project=${encodeURIComponent(activeProjectSlug)}`}
            variant="secondary"
            size="sm"
          >
            Performance
          </Button>
        {/if}
        <Button href="/projects" variant="primary" size="sm">Run a project</Button>
      </div>
    {/snippet}
  </PageHeader>

  <nav aria-label="State presets" class="flex flex-wrap items-center gap-2">
    {#each STATE_PRESETS as preset (preset.label)}
      {@const active = stateFilter === preset.value}
      {@const nextState = preset.value !== null && active ? null : preset.value}
      <Button
        href={filterLinkUrl({ state: nextState })}
        variant="plain"
        aria-current={active ? "page" : undefined}
        class={[
          "inline-flex min-h-11 items-center rounded-control border px-3 font-mono text-xs " +
            "font-medium sm:min-h-9",
          active
            ? "border-fg-primary bg-surface-elevated text-fg-primary"
            : "border-border-control bg-surface-subtle text-fg-secondary " +
              "hover:border-fg-secondary hover:text-fg-primary",
        ]}
      >
        {preset.label}
      </Button>
    {/each}
  </nav>

  <form
    method="get"
    action="/runs"
    onsubmit={submitTextFilters}
    class="flex flex-wrap items-end justify-between gap-3 rounded-card border border-border-subtle
           bg-surface/80 px-4 py-3"
  >
    {#if stateFilter !== null}
      <HiddenInput name="state" value={stateFilter} />
    {/if}
    <div class="flex flex-wrap items-end gap-3">
      <SelectInput
        id={RUNS_FILTER_FALLBACK_ID}
        name="project"
        label="Project"
        aria-label="Filter by project"
        size="sm"
        bind:value={projectInput}
        disabled={applyingFilters}
        onchange={(event) => void applyFilters({ projectId: event.currentTarget.value || null })}
      >
        <option value="">All projects</option>
        {#if data.unknownProjectSlug}
          <option value={data.unknownProjectSlug}>{data.unknownProjectSlug} (unknown)</option>
        {:else if hasUnknownProjectFilter && data.filters.projectId !== null}
          <option value={data.filters.projectId}>project #{data.filters.projectId}</option>
        {/if}
        {#each data.projects as project (project.id)}
          <option value={project.id}>{project.slug}</option>
        {/each}
      </SelectInput>
      <SelectInput
        name="trigger"
        label="Trigger"
        aria-label="Filter by trigger"
        size="sm"
        bind:value={triggerInput}
        disabled={applyingFilters}
        onchange={(event) =>
          void applyFilters({ trigger: parseRunTriggerFilter(event.currentTarget.value) })}
      >
        <option value="">All triggers</option>
        {#each RUN_TRIGGERS as trigger (trigger)}
          <option value={triggerFilterParam(trigger)}>{runTriggerLabel(trigger)}</option>
        {/each}
      </SelectInput>
      <TextInput
        name="branch"
        aria-label="Filter by branch or ref"
        placeholder="main or refs/heads/main"
        size="sm"
        mono
        wrapperClass="w-44"
        class={pendingText.branch ? "border-fg-primary!" : undefined}
        aria-describedby={pendingText.branch ? "branch-draft" : undefined}
        bind:value={branchInput}
      >
        {#snippet label()}
          <span class="flex items-center justify-between gap-2">
            <span>Branch</span>
            {#if pendingText.branch}
              <span id="branch-draft" class="font-mono text-[10px] font-semibold text-fg-primary"
                >draft</span
              >
            {/if}
          </span>
        {/snippet}
      </TextInput>
      <TextInput
        name="actor"
        aria-label="Filter by actor"
        placeholder="username"
        size="sm"
        mono
        wrapperClass="w-36"
        class={pendingText.actor ? "border-fg-primary!" : undefined}
        aria-describedby={pendingText.actor ? "actor-draft" : undefined}
        bind:value={actorInput}
      >
        {#snippet label()}
          <span class="flex items-center justify-between gap-2">
            <span>Actor</span>
            {#if pendingText.actor}
              <span id="actor-draft" class="font-mono text-[10px] font-semibold text-fg-primary"
                >draft</span
              >
            {/if}
          </span>
        {/snippet}
      </TextInput>
      <TextInput
        name="sha"
        aria-label="Filter by commit SHA"
        placeholder="sha prefix"
        size="sm"
        mono
        wrapperClass="w-32"
        class={pendingText.sha ? "border-fg-primary!" : undefined}
        aria-describedby={pendingText.sha ? "sha-draft" : undefined}
        bind:value={shaInput}
      >
        {#snippet label()}
          <span class="flex items-center justify-between gap-2">
            <span>Commit</span>
            {#if pendingText.sha}
              <span id="sha-draft" class="font-mono text-[10px] font-semibold text-fg-primary"
                >draft</span
              >
            {/if}
          </span>
        {/snippet}
      </TextInput>
    </div>
    <div class="flex items-center gap-2">
      <Button
        type="submit"
        variant={pendingText.any ? "primary" : "secondary"}
        size="sm"
        class="gap-1.5"
        data-pending={pendingText.any ? "true" : "false"}
        disabled={applyingFilters}
      >
        {#if pendingText.any}
          <span aria-hidden="true" class="h-1.5 w-1.5 rounded-full bg-canvas"></span>
        {/if}
        Apply
      </Button>
      <Button
        type="button"
        variant="secondary"
        size="sm"
        onclick={clearAllFilters}
        disabled={applyingFilters || !hasActiveFilters}
      >
        Clear filters
      </Button>
    </div>
  </form>

  {#if filterError !== null}
    <AlertBanner tone="error">{filterError}</AlertBanner>
  {/if}

  {#if activeForm?.release}
    {@const release = activeForm.release}
    {@const startedRunId = release.kind === "released" ? release.runId : release.startedRunId}
    <AlertBanner tone="ok">
      {#if release.kind === "released"}
        Released held run
        <span class="font-mono tabular-nums">#{release.runId}</span>.
      {:else}
        A new run started for the same commit, because this run was no longer held:
        <span class="font-mono tabular-nums">#{release.runId}</span>.
      {/if}
      <a
        id={RUNS_RELEASE_BANNER_LINK_ID}
        href={`/runs/${encodeURIComponent(startedRunId)}`}
        class="ml-1.5 font-medium text-fg-primary underline underline-offset-4 hover:decoration-2"
      >
        View run #{startedRunId}
      </a>
      {#snippet action()}
        {@render dismissButton("Dismiss release confirmation")}
      {/snippet}
    </AlertBanner>
  {:else if activeForm?.problem}
    <AlertBanner tone="error">
      {activeForm.problem}
      {#snippet action()}
        {@render dismissButton("Dismiss release error")}
      {/snippet}
    </AlertBanner>
  {/if}

  {#if data.unknownProjectSlug}
    <AlertBanner tone="warning">
      Project '{data.unknownProjectSlug}' not found.
      <a href="/runs" class="ml-1 underline underline-offset-4 hover:text-fg-primary">
        View all runs
      </a>
    </AlertBanner>
  {/if}

  {#if data.problem !== null}
    <AlertBanner tone="error">Could not list runs: {data.problem}</AlertBanner>
  {:else if data.unknownProjectSlug}
    <SurfaceCard as="div" padding="sm">
      <p class="text-sm text-fg-secondary">Select a registered project above to view its runs.</p>
    </SurfaceCard>
  {:else if data.runs.length === 0}
    <SurfaceCard as="div" padding="sm">
      <p class="text-sm text-fg-secondary">
        {#if hasMetadataFilters}
          No runs match the current filters.
        {:else if data.filters.projectId !== null}
          No runs for this project yet.
        {:else}
          No runs yet.
        {/if}
      </p>
    </SurfaceCard>
  {:else}
    <DataTable caption="Runs" columns={runColumns} density="compact" stickyLastColumn>
      {#each data.runs as run (run.id)}
        {@const project = data.projectSummaries[run.projectId]}
        {@const refLabel = run.refName.replace(/^refs\/heads\//, "")}
        {@const commitShort = shortSha(run.headSha)}
        {@const commitFilter = commitShort.toLowerCase()}
        {@const times = runTimes(run, now)}
        {@const parsedTrigger = parseRunTriggerFilter(run.trigger)}
        {@const failureHintOpen = isRunHintOpen(activeHint, run.id, "failure-cause")}
        {@const failureHintId = runHintNoteId(run.id, "failure-cause")}
        {@const shadowHintOpen = isRunHintOpen(activeHint, run.id, "shadow")}
        {@const shadowHintId = runHintNoteId(run.id, "shadow")}
        {@const botPrsHeldHintOpen = isRunHintOpen(activeHint, run.id, "bot-prs-held")}
        {@const botPrsHeldHintId = runHintNoteId(run.id, "bot-prs-held")}
        <tr class="transition-colors hover:bg-surface-subtle">
          <td class="px-4 py-3 font-mono text-xs tabular-nums">
            <a
              id={runRowLinkId(run.id)}
              href={`/runs/${run.id}`}
              class="inline-flex min-h-11 min-w-11 items-center rounded-sm py-1 font-semibold
                     text-fg-primary underline underline-offset-2 hover:decoration-2 sm:min-h-7
                     sm:min-w-7"
            >
              #{run.id}
            </a>
          </td>
          <td class="px-4 py-3">
            <StatusBadge
              tone={stateTone(run.state)}
              label={runStateLabel(run.state)}
              size="sm"
              live={false}
            />
            {#if run.failureCause}
              <Button
                type="button"
                variant="plain"
                aria-expanded={failureHintOpen}
                aria-controls={failureHintId}
                onclick={() => toggleRunHint(run.id, "failure-cause")}
                class="mt-1 flex w-fit min-h-11 items-center rounded-sm text-left text-xs
                       text-fg-secondary underline decoration-dotted underline-offset-2
                       hover:text-fg-primary hover:decoration-solid sm:min-h-7"
              >
                {failureCauseLabel(run.failureCause)}
              </Button>
              <p
                id={failureHintId}
                hidden={!failureHintOpen}
                class={[
                  !failureHintOpen && "hidden",
                  "mt-1 min-w-44 max-w-56 rounded-control border border-border-subtle " +
                    "bg-surface-subtle px-2 py-1 text-xs leading-snug text-fg-secondary " +
                    "whitespace-normal",
                ]}
              >
                {failureCauseDescription(run.failureCause)}
              </p>
            {/if}
          </td>
          <td class="px-4 py-3">
            {#if run.priority !== null}
              <span class="inline-flex items-center gap-1.5">
                <RunPriorityBadge {run} />
              </span>
            {:else}
              <span class="font-mono text-xs text-fg-muted">—</span>
            {/if}
          </td>
          <td class="px-4 py-3 font-mono text-xs text-fg-primary">
            <span class="inline-flex flex-wrap items-center gap-1.5 sm:flex-nowrap">
              <a
                href={filterLinkUrl({ projectId: run.projectId })}
                title={`Filter by project ${project?.slug ?? run.projectId}`}
                class={CELL_FILTER_LINK_CLASS}
              >
                {project?.slug ?? run.projectId}
              </a>
              {#if project?.mode === "shadow"}
                <Button
                  type="button"
                  variant="plain"
                  aria-expanded={shadowHintOpen}
                  aria-controls={shadowHintId}
                  onclick={() => toggleRunHint(run.id, "shadow")}
                  class="inline-flex min-h-11 items-center rounded-sm sm:min-h-7"
                >
                  <span
                    class="rounded-control border border-status-info-border bg-status-info-bg
                           px-1.5 py-0.5 font-mono text-[10px] uppercase text-status-info-text
                           transition-colors hover:border-status-info-text"
                  >
                    shadow
                  </span>
                </Button>
              {/if}
              {#if run.state === "held" && project?.holdBotPullRequests}
                <Button
                  type="button"
                  variant="plain"
                  aria-expanded={botPrsHeldHintOpen}
                  aria-controls={botPrsHeldHintId}
                  onclick={() => toggleRunHint(run.id, "bot-prs-held")}
                  class="inline-flex min-h-11 items-center rounded-sm sm:min-h-7"
                >
                  <span
                    class="rounded-control border border-border-default bg-surface-elevated
                           px-1.5 py-0.5 font-mono text-[10px] text-fg-secondary transition-colors
                           hover:border-fg-secondary hover:text-fg-primary whitespace-nowrap"
                  >
                    Bot PRs held
                  </span>
                </Button>
              {/if}
            </span>
            {#if project?.mode === "shadow"}
              <p
                id={shadowHintId}
                hidden={!shadowHintOpen}
                class={[
                  !shadowHintOpen && "hidden",
                  "mt-1 min-w-48 max-w-64 rounded-control border border-status-info-border " +
                    "bg-status-info-bg px-2 py-1 font-sans text-xs leading-snug " +
                    "text-status-info-text whitespace-normal",
                ]}
              >
                {SHADOW_MODE_HINT}
              </p>
            {/if}
            {#if run.state === "held" && project?.holdBotPullRequests}
              <p
                id={botPrsHeldHintId}
                hidden={!botPrsHeldHintOpen}
                class={[
                  !botPrsHeldHintOpen && "hidden",
                  "mt-1 min-w-48 max-w-64 rounded-control border border-border-subtle " +
                    "bg-surface-subtle px-2 py-1 font-sans text-xs leading-snug " +
                    "text-fg-secondary whitespace-normal",
                ]}
              >
                {BOT_PRS_HELD_HINT}
              </p>
            {/if}
          </td>
          <td class="px-4 py-3 font-mono text-xs text-fg-primary">
            {#if isValidBranchFilter(refLabel)}
              <a
                href={filterLinkUrl({ branch: refLabel })}
                title={`Filter by ref ${refLabel}`}
                class={CELL_FILTER_LINK_CLASS}
              >
                {refLabel}
              </a>
            {:else}
              {refLabel}
            {/if}
          </td>
          <td class="px-4 py-3 font-mono text-xs text-fg-secondary">
            {#if isValidShaFilter(commitFilter)}
              <a
                href={filterLinkUrl({ sha: commitFilter })}
                title={`Filter by commit ${commitShort}`}
                class={CELL_FILTER_LINK_CLASS}
              >
                {commitShort}
              </a>
            {:else}
              {commitShort}
            {/if}
          </td>
          <td class="px-4 py-3 text-xs text-fg-secondary">
            {#if parsedTrigger !== null}
              <a
                href={filterLinkUrl({ trigger: parsedTrigger })}
                title={`Filter by trigger ${runTriggerLabel(run.trigger)}`}
                class={CELL_FILTER_LINK_CLASS}
              >
                {runTriggerLabel(run.trigger)}
              </a>
            {:else}
              {runTriggerLabel(run.trigger)}
            {/if}
            {" · "}
            {#if isValidActorFilter(run.actor)}
              <a
                href={filterLinkUrl({ actor: run.actor })}
                title={`Filter by actor ${run.actor}`}
                class={CELL_FILTER_LINK_CLASS}
              >
                {run.actor}
              </a>
            {:else}
              {run.actor}
            {/if}
          </td>
          <td class="px-4 py-3 font-mono text-xs text-fg-secondary">
            <Timestamp iso={run.createdAt} />
          </td>
          <td
            class={[
              "px-4 py-3 font-mono text-xs tabular-nums",
              run.state === "held" ? "text-status-warning-text" : "text-fg-secondary",
            ]}
          >
            {formatRunSeconds(times?.held)}
          </td>
          <td class="px-4 py-3 font-mono text-xs tabular-nums text-fg-secondary">
            {run.state === "held" ? "—" : formatRunSeconds(times?.waiting)}
          </td>
          <td class="px-4 py-3 font-mono text-xs tabular-nums text-fg-secondary">
            {run.state === "held" ? "—" : formatRunSeconds(times?.running)}
          </td>
          <td class="px-4 py-3 text-right whitespace-nowrap">
            {#if run.state === "held"}
              <form
                method="POST"
                action="?/release"
                class="inline-flex"
                use:enhance={submittingRelease(run.id)}
              >
                <HiddenInput name="runId" value={run.id} />
                <Button
                  id={releaseRunButtonId(run.id)}
                  type="submit"
                  variant="primary"
                  size="sm"
                  aria-describedby={runRowLinkId(run.id)}
                  disabled={releasingRunIds.has(run.id)}
                  onkeydown={ignoreHeldEnter}
                >
                  {releasingRunIds.has(run.id) ? "Starting…" : "Run now"}
                </Button>
              </form>
            {/if}
          </td>
        </tr>
      {/each}
    </DataTable>
    <div bind:this={sentinel} class="flex flex-col items-center gap-2">
      {#if data.paging.state === "more"}
        {#if loadOlderError !== null}
          <p class="text-xs text-status-error-text">{loadOlderError}</p>
        {/if}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          onclick={loadOlder}
          disabled={applyingFilters || loadingOlder}
        >
          {loadingOlder ? "Loading older runs…" : "Load older runs"}
        </Button>
      {:else if data.paging.state === "capped"}
        <p class="text-xs text-fg-muted">
          Showing the latest {data.runs.length} runs (display limit reached).
        </p>
      {:else}
        <p class="text-xs text-fg-muted">
          {data.runs.length === 1
            ? "1 run: that's all."
            : `${data.runs.length} runs: that's all of them.`}
        </p>
      {/if}
    </div>
  {/if}
</div>
