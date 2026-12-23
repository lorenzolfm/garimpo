<script lang="ts">
  import { untrack } from "svelte";
  import RunPriorityBadge from "$lib/components/RunPriorityBadge.svelte";
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { afterNavigate, goto, invalidate } from "$app/navigation";
  import { navigating } from "$app/state";
  import {
    AlertBanner,
    Button,
    DataTable,
    LiveRefreshControl,
    PageHeader,
    SelectInput,
    StatusBadge,
    SurfaceCard,
    TextInput,
    type DataTableColumns,
  } from "$lib/components/ui";
  import { runStateLabel, runTriggerLabel } from "$lib/labels";
  import {
    RUN_TRIGGERS,
    buildRunsUrl,
    formatRunSeconds,
    isTerminalRun,
    isValidActorFilter,
    isValidBranchFilter,
    isValidShaFilter,
    normalizeActorFilter,
    normalizeBranchFilter,
    normalizeShaFilter,
    parseRunTriggerFilter,
    pendingTextFilterFields,
    runTimes,
    shortSha,
    stateTone,
    syncTextFilterDrafts,
    triggerFilterParam,
    type RunStateFilter,
    type RunsAppliedTextFilters,
    type RunsFilters,
  } from "$lib/runs";
  import type { PageData } from "./$types";

  const REFRESH_MS = 5_000;
  const SHADOW_MODE_HINT =
    "Shadow mode: posts neutral GitHub checks immediately and yields worker priority to gating " +
    "projects.";
  const HELD_RUN_HINT = "A bot pushed this commit, so the run waits for a person to ask for it.";

  const runColumns: DataTableColumns = [
    { label: "run" },
    { label: "state" },
    { label: "priority" },
    { label: "project" },
    { label: "ref" },
    { label: "commit" },
    { label: "trigger" },
    { label: "created" },
    { label: "waited" },
    { label: "ran" },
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

  let { data }: { data: PageData } = $props();

  let now = $state(new Date());
  let paused = $state(false);
  let refreshing = false;
  let loadingOlder = $state(false);
  let loadOlderError = $state<string | null>(null);
  let filterError = $state<string | null>(null);
  let applyingFilters = $state(false);
  let sentinel: HTMLElement | undefined = $state();

  const projectFilter = $derived(data.filters.projectId ?? data.unknownProjectSlug ?? null);
  const stateFilter = $derived(data.filters.state ?? null);
  const branchFilter = $derived(data.filters.branch ?? null);
  const triggerFilter = $derived(data.filters.trigger ?? null);
  const actorFilter = $derived(data.filters.actor ?? null);
  const shaFilter = $derived(data.filters.sha ?? null);
  let projectInput = $derived(projectFilter ?? "");
  let triggerInput = $derived(triggerFilter === null ? "" : triggerFilterParam(triggerFilter));
  let branchInput = $state(untrack(() => data.filters.branch ?? ""));
  let actorInput = $state(untrack(() => data.filters.actor ?? ""));
  let shaInput = $state(untrack(() => data.filters.sha ?? ""));
  let syncedTextFilters: RunsAppliedTextFilters = untrack(() => ({
    branch: data.filters.branch ?? null,
    actor: data.filters.actor ?? null,
    sha: data.filters.sha ?? null,
  }));

  $effect(() => {
    const nextApplied: RunsAppliedTextFilters = {
      branch: branchFilter,
      actor: actorFilter,
      sha: shaFilter,
    };
    const nextDrafts = untrack(() =>
      syncTextFilterDrafts(
        { branch: branchInput, actor: actorInput, sha: shaInput },
        syncedTextFilters,
        nextApplied,
      ),
    );
    branchInput = nextDrafts.branch;
    actorInput = nextDrafts.actor;
    shaInput = nextDrafts.sha;
    syncedTextFilters = nextApplied;
  });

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
      await goto(buildRunsUrl({ ...currentFilters, ...next }), { reset: false });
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

  afterNavigate(() => {
    loadOlderError = null;
    filterError = null;
  });

  async function refresh() {
    if (applyingFilters || refreshing || loadingOlder) {
      return;
    }
    now = new Date();
    refreshing = true;
    try {
      await invalidate("garimpo:runs");
    } catch (caught) {
      console.error("Refreshing runs failed:", caught);
    } finally {
      refreshing = false;
    }
  }

  function togglePause() {
    paused = !paused;
    if (!paused) {
      now = new Date();
      void refresh();
    }
  }

  $effect(() => {
    if (paused) {
      return;
    }
    const timer = setInterval(() => {
      now = new Date();
      if (
        (hasMetadataFilters && data.problem === null && !data.unknownProjectSlug) ||
        data.runs.some((run) => !isTerminalRun(run.state))
      ) {
        void refresh();
      }
    }, REFRESH_MS);
    return () => clearInterval(timer);
  });
</script>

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
        <LiveRefreshControl {paused} onToggle={togglePause} onRefresh={() => void refresh()} />
        {#if activeProjectSlug}
          <Button
            href={`/performance?project=${encodeURIComponent(activeProjectSlug)}`}
            variant="secondary"
            size="sm"
            class="min-h-9"
          >
            Performance
          </Button>
        {/if}
        <Button href="/projects" variant="primary" size="sm" class="min-h-9">Run a project</Button>
      </div>
    {/snippet}
  </PageHeader>

  <nav aria-label="State presets" class="flex flex-wrap items-center gap-2">
    {#each STATE_PRESETS as preset (preset.label)}
      {@const active = stateFilter === preset.value}
      {@const nextState = preset.value !== null && active ? null : preset.value}
      <Button
        href={buildRunsUrl({ ...currentFilters, state: nextState })}
        variant="plain"
        aria-current={active ? "page" : undefined}
        class={[
          "inline-flex min-h-9 items-center rounded-control border px-3 font-mono text-xs " +
            "font-medium",
          active
            ? "border-accent/60 bg-surface-elevated text-fg-primary"
            : "border-border-default bg-surface-subtle text-fg-secondary " +
              "hover:border-border-strong hover:text-fg-primary",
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
    <div class="flex flex-wrap items-end gap-3">
      <SelectInput
        name="project"
        label="Project"
        aria-label="Filter by project"
        size="sm"
        class="min-h-9 font-mono"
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
        class="min-h-9 font-mono"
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
        class={pendingText.branch ? "min-h-9 border-accent!" : "min-h-9"}
        bind:value={branchInput}
      >
        {#snippet label()}
          <span class="flex items-center justify-between gap-2">
            <span>Branch</span>
            {#if pendingText.branch}
              <span class="font-mono text-[10px] text-accent">draft</span>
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
        class={pendingText.actor ? "min-h-9 border-accent!" : "min-h-9"}
        bind:value={actorInput}
      >
        {#snippet label()}
          <span class="flex items-center justify-between gap-2">
            <span>Actor</span>
            {#if pendingText.actor}
              <span class="font-mono text-[10px] text-accent">draft</span>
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
        class={pendingText.sha ? "min-h-9 border-accent!" : "min-h-9"}
        bind:value={shaInput}
      >
        {#snippet label()}
          <span class="flex items-center justify-between gap-2">
            <span>Commit</span>
            {#if pendingText.sha}
              <span class="font-mono text-[10px] text-accent">draft</span>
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
        class="min-h-9 gap-1.5"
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
        class="min-h-9"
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
    <DataTable caption="Runs" columns={runColumns} density="compact">
      {#each data.runs as run (run.id)}
        {@const project = data.projectSummaries[run.projectId]}
        {@const refLabel = run.refName.replace(/^refs\/heads\//, "")}
        {@const commitShort = shortSha(run.headSha)}
        {@const commitFilter = commitShort.toLowerCase()}
        {@const times = runTimes(run, now)}
        {@const parsedTrigger = parseRunTriggerFilter(run.trigger)}
        <tr class="transition-colors hover:bg-surface-subtle">
          <td class="px-4 py-3 font-mono text-xs">
            <a
              href={`/runs/${run.id}`}
              class="inline-flex min-h-7 min-w-7 items-center rounded-sm py-1 font-medium
                     text-accent transition-colors hover:text-accent-hover"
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
            <span class="inline-flex items-center gap-1.5">
              <a
                href={buildRunsUrl({ ...currentFilters, projectId: run.projectId })}
                title={`Filter by project ${project?.slug ?? run.projectId}`}
                class="rounded-sm underline-offset-2 transition-colors hover:text-accent
                       hover:underline"
              >
                {project?.slug ?? run.projectId}
              </a>
              {#if project?.mode === "shadow"}
                <span
                  title={SHADOW_MODE_HINT}
                  class="rounded-control border border-status-info-border bg-status-info-bg
                         px-1.5 py-0.5 font-mono text-[10px] uppercase text-status-info-text"
                >
                  shadow
                </span>
              {/if}
            </span>
          </td>
          <td class="px-4 py-3 font-mono text-xs text-fg-primary">
            {#if isValidBranchFilter(refLabel)}
              <a
                href={buildRunsUrl({ ...currentFilters, branch: refLabel })}
                title={`Filter by ref ${refLabel}`}
                class="rounded-sm underline-offset-2 transition-colors hover:text-accent
                       hover:underline"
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
                href={buildRunsUrl({ ...currentFilters, sha: commitFilter })}
                title={`Filter by commit ${commitShort}`}
                class="rounded-sm underline-offset-2 transition-colors hover:text-accent
                       hover:underline"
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
                href={buildRunsUrl({ ...currentFilters, trigger: parsedTrigger })}
                title={`Filter by trigger ${runTriggerLabel(run.trigger)}`}
                class="rounded-sm underline-offset-2 transition-colors hover:text-accent
                       hover:underline"
              >
                {runTriggerLabel(run.trigger)}
              </a>
            {:else}
              {runTriggerLabel(run.trigger)}
            {/if}
            {" · "}
            {#if isValidActorFilter(run.actor)}
              <a
                href={buildRunsUrl({ ...currentFilters, actor: run.actor })}
                title={`Filter by actor ${run.actor}`}
                class="rounded-sm underline-offset-2 transition-colors hover:text-accent
                       hover:underline"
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
          <td class="px-4 py-3 font-mono text-xs tabular-nums text-fg-secondary">
            {#if run.state === "held"}
              <div class="whitespace-nowrap">held {formatRunSeconds(times?.held)}</div>
              <a
                href={`/runs/${run.id}`}
                title={HELD_RUN_HINT}
                class="mt-0.5 inline-block whitespace-nowrap font-sans text-xs text-accent
                       underline-offset-2 transition-colors hover:text-accent-hover hover:underline"
              >
                Needs release →
              </a>
            {:else if times !== null && times.held > 0}
              <div class="whitespace-nowrap">{formatRunSeconds(times.waiting)}</div>
              <div class="whitespace-nowrap text-[11px] text-fg-muted">
                held {formatRunSeconds(times.held)}
              </div>
            {:else}
              {formatRunSeconds(times?.waiting)}
            {/if}
          </td>
          <td class="px-4 py-3 font-mono text-xs tabular-nums text-fg-secondary">
            {run.state === "held" ? "—" : formatRunSeconds(times?.running)}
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
