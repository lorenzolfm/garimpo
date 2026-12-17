<script lang="ts">
  import { goto, invalidate } from "$app/navigation";
  import {
    AlertBanner,
    Button,
    DataTable,
    LiveRefreshControl,
    PageHeader,
    StatusBadge,
    SurfaceCard,
    type DataTableColumns,
  } from "$lib/components/ui";
  import { runStateLabel, runTriggerLabel } from "$lib/labels";
  import {
    RUN_STATES,
    RUN_TRIGGERS,
    buildRunsUrl,
    formatDuration,
    formatTime,
    isTerminalRun,
    normalizeActorFilter,
    normalizeBranchFilter,
    normalizeShaFilter,
    parseRunStateFilter,
    parseRunTriggerFilter,
    shortSha,
    stateTone,
    triggerFilterParam,
    type RunStateFilter,
    type RunTriggerFilter,
  } from "$lib/runs";
  import type { PageData } from "./$types";

  const REFRESH_MS = 5_000;
  const SHADOW_MODE_HINT =
    "Shadow mode: posts neutral GitHub checks immediately and yields worker priority to gating " +
    "projects.";

  const runColumns: DataTableColumns = [
    { label: "run" },
    { label: "state" },
    { label: "project" },
    { label: "ref" },
    { label: "commit" },
    { label: "trigger" },
    { label: "created" },
    { label: "took" },
  ];

  let { data }: { data: PageData } = $props();

  let now = $state(new Date());
  let paused = $state(false);
  let refreshing = false;
  let loadingOlder = $state(false);
  let loadOlderError = $state<string | null>(null);
  let filterError = $state<string | null>(null);
  let projectSelect = $state<HTMLSelectElement | undefined>(undefined);
  let stateSelect = $state<HTMLSelectElement | undefined>(undefined);
  let triggerSelect = $state<HTMLSelectElement | undefined>(undefined);
  let sentinel: HTMLElement | undefined = $state();

  const projectFilter = $derived(data.filters.projectId ?? data.unknownProjectSlug ?? null);
  const stateFilter = $derived(data.filters.state ?? null);
  const branchFilter = $derived(data.filters.branch ?? null);
  const triggerFilter = $derived(data.filters.trigger ?? null);
  const actorFilter = $derived(data.filters.actor ?? null);
  const shaFilter = $derived(data.filters.sha ?? null);
  let branchInput = $derived(branchFilter ?? "");
  let actorInput = $derived(actorFilter ?? "");
  let shaInput = $derived(shaFilter ?? "");
  const hasMetadataFilters = $derived(
    stateFilter !== null ||
      branchFilter !== null ||
      triggerFilter !== null ||
      actorFilter !== null ||
      shaFilter !== null,
  );
  const hasActiveFilters = $derived(projectFilter !== null || hasMetadataFilters);
  const hasUnknownProjectFilter = $derived(
    data.filters.projectId !== null &&
      !data.projects.some((project) => project.id === data.filters.projectId),
  );
  const activeProjectSlug = $derived(
    data.filters.projectId !== null
      ? (data.projectSummaries[data.filters.projectId]?.slug ?? null)
      : null,
  );

  function runsUrl(next: {
    projectId?: string | null;
    state?: RunStateFilter | null;
    branch?: string | null;
    trigger?: RunTriggerFilter | null;
    actor?: string | null;
    sha?: string | null;
    show?: number;
  }): string {
    return buildRunsUrl(
      {
        projectId: "projectId" in next ? (next.projectId ?? null) : projectFilter,
        state: "state" in next ? (next.state ?? null) : stateFilter,
        branch: "branch" in next ? (next.branch ?? null) : branchFilter,
        trigger: "trigger" in next ? (next.trigger ?? null) : triggerFilter,
        actor: "actor" in next ? (next.actor ?? null) : actorFilter,
        sha: "sha" in next ? (next.sha ?? null) : shaFilter,
      },
      next.show,
    );
  }

  async function applyFilters(next: {
    projectId?: string | null;
    state?: RunStateFilter | null;
    branch?: string | null;
    trigger?: RunTriggerFilter | null;
    actor?: string | null;
    sha?: string | null;
  }) {
    loadOlderError = null;
    filterError = null;
    try {
      await goto(runsUrl(next), { reset: false });
    } catch (caught) {
      console.error("Filtering runs failed:", caught);
      filterError = "Could not apply filters. Try again.";
      if (projectSelect !== undefined) {
        projectSelect.value = projectFilter ?? "";
      }
      if (stateSelect !== undefined) {
        stateSelect.value = stateFilter ?? "";
      }
      if (triggerSelect !== undefined) {
        triggerSelect.value = triggerFilter === null ? "" : triggerFilterParam(triggerFilter);
      }
      branchInput = branchFilter ?? "";
      actorInput = actorFilter ?? "";
      shaInput = shaFilter ?? "";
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
    if (loadingOlder || data.paging?.state !== "more") {
      return;
    }
    const nextShow = data.paging.nextShow;
    loadingOlder = true;
    loadOlderError = null;
    filterError = null;
    try {
      await goto(runsUrl({ show: nextShow }), {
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
    if (sentinel === undefined || data.paging?.state !== "more" || loadOlderError !== null) {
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

  async function refresh() {
    if (refreshing || loadingOlder) {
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
      if (data.runs.some((run) => !isTerminalRun(run.state))) {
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

  <form
    onsubmit={submitTextFilters}
    class="flex flex-wrap items-end justify-between gap-3 rounded-card border border-border-subtle
           bg-surface/80 px-4 py-3"
  >
    <div class="flex flex-wrap items-end gap-3">
      <label class="flex flex-col gap-1">
        <span class="font-mono text-[11px] tracking-wider text-fg-muted uppercase">Project</span>
        <select
          bind:this={projectSelect}
          aria-label="Filter by project"
          value={projectFilter ?? ""}
          onchange={(event) => {
            const raw = event.currentTarget.value;
            void applyFilters({ projectId: raw === "" ? null : raw });
          }}
          class="min-h-9 rounded-control border border-border-default bg-canvas px-2.5 py-1.5
                 font-mono text-xs text-fg-primary transition-colors focus:border-accent"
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
        </select>
      </label>
      <label class="flex flex-col gap-1">
        <span class="font-mono text-[11px] tracking-wider text-fg-muted uppercase">State</span>
        <select
          bind:this={stateSelect}
          aria-label="Filter by state"
          value={stateFilter ?? ""}
          onchange={(event) =>
            void applyFilters({ state: parseRunStateFilter(event.currentTarget.value) })}
          class="min-h-9 rounded-control border border-border-default bg-canvas px-2.5 py-1.5
                 font-mono text-xs text-fg-primary transition-colors focus:border-accent"
        >
          <option value="">All states</option>
          {#each RUN_STATES as state (state)}
            <option value={state}>{runStateLabel(state)}</option>
          {/each}
        </select>
      </label>
      <label class="flex flex-col gap-1">
        <span class="font-mono text-[11px] tracking-wider text-fg-muted uppercase">Trigger</span>
        <select
          bind:this={triggerSelect}
          aria-label="Filter by trigger"
          value={triggerFilter === null ? "" : triggerFilterParam(triggerFilter)}
          onchange={(event) =>
            void applyFilters({ trigger: parseRunTriggerFilter(event.currentTarget.value) })}
          class="min-h-9 rounded-control border border-border-default bg-canvas px-2.5 py-1.5
                 font-mono text-xs text-fg-primary transition-colors focus:border-accent"
        >
          <option value="">All triggers</option>
          {#each RUN_TRIGGERS as trigger (trigger)}
            <option value={triggerFilterParam(trigger)}>{runTriggerLabel(trigger)}</option>
          {/each}
        </select>
      </label>
      <label class="flex flex-col gap-1">
        <span class="font-mono text-[11px] tracking-wider text-fg-muted uppercase">Branch</span>
        <input
          type="text"
          aria-label="Filter by branch or ref"
          placeholder="main or refs/heads/main"
          bind:value={branchInput}
          class="min-h-9 w-44 rounded-control border border-border-default bg-canvas px-2.5 py-1.5
                 font-mono text-xs text-fg-primary transition-colors placeholder:text-fg-muted
                 focus:border-accent"
        />
      </label>
      <label class="flex flex-col gap-1">
        <span class="font-mono text-[11px] tracking-wider text-fg-muted uppercase">Actor</span>
        <input
          type="text"
          aria-label="Filter by actor"
          placeholder="username"
          bind:value={actorInput}
          class="min-h-9 w-36 rounded-control border border-border-default bg-canvas px-2.5 py-1.5
                 font-mono text-xs text-fg-primary transition-colors placeholder:text-fg-muted
                 focus:border-accent"
        />
      </label>
      <label class="flex flex-col gap-1">
        <span class="font-mono text-[11px] tracking-wider text-fg-muted uppercase">Commit</span>
        <input
          type="text"
          aria-label="Filter by commit SHA"
          placeholder="sha prefix"
          bind:value={shaInput}
          class="min-h-9 w-32 rounded-control border border-border-default bg-canvas px-2.5 py-1.5
                 font-mono text-xs text-fg-primary transition-colors placeholder:text-fg-muted
                 focus:border-accent"
        />
      </label>
    </div>
    <div class="flex items-center gap-2">
      <Button type="submit" variant="primary" size="sm" class="min-h-9">Apply</Button>
      <Button
        type="button"
        variant="secondary"
        size="sm"
        class="min-h-9"
        onclick={clearAllFilters}
        disabled={!hasActiveFilters}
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
          <td class="px-4 py-3 font-mono text-xs text-fg-primary">
            <span class="inline-flex items-center gap-1.5">
              <span>{project?.slug ?? run.projectId}</span>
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
            {run.refName.replace(/^refs\/heads\//, "")}
          </td>
          <td class="px-4 py-3 font-mono text-xs text-fg-secondary">{shortSha(run.headSha)}</td>
          <td class="px-4 py-3 text-xs text-fg-secondary">
            {runTriggerLabel(run.trigger)} · {run.actor}
          </td>
          <td class="px-4 py-3 font-mono text-xs text-fg-secondary">
            {formatTime(run.createdAt)}
          </td>
          <td class="px-4 py-3 font-mono text-xs text-fg-secondary">
            {formatDuration(run.startedAt, run.finishedAt, now)}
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
          disabled={loadingOlder}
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
