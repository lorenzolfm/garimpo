<script lang="ts">
  import { enhance } from "$app/forms";
  import { invalidateAll } from "$app/navigation";
  import {
    formatJobType,
    formatRelativeAge,
    formatRunDuration,
    formatStatusLabel,
  } from "$lib/format";
  import { onMount } from "svelte";

  let { data, form } = $props();

  let expandedRunId = $state<string | null>(null);
  let showDispatch = $state(false);

  const statusTabs = [
    { key: "all", label: "All", href: "/runs" },
    { key: "running", label: "Running", href: "/runs?status=running" },
    { key: "queued", label: "Queued", href: "/runs?status=queued" },
    { key: "succeeded", label: "Succeeded", href: "/runs?status=succeeded" },
    { key: "failed", label: "Failed", href: "/runs?status=failed" },
  ];

  onMount(() => {
    const timer = setInterval(() => {
      void invalidateAll();
    }, 5000);
    return () => clearInterval(timer);
  });

  function toggleLog(runId: string) {
    expandedRunId = expandedRunId === runId ? null : runId;
  }

  function statusBadgeClasses(status: string): string {
    switch (status) {
      case "succeeded":
        return "bg-secondary/15 text-secondary border-secondary/30";
      case "failed":
        return "bg-error-container/30 text-error border-error/40";
      case "running":
        return "bg-primary/15 text-primary border-primary/30";
      default:
        return "bg-surface-container-high text-on-surface-variant border-outline-variant";
    }
  }
</script>

<svelte:head>
  <title>Runs — garimpo</title>
</svelte:head>

<div class="space-y-6">
  <div
    class="flex flex-col gap-4 border-b border-outline-variant pb-5 sm:flex-row sm:items-end
           sm:justify-between"
  >
    <div>
      <h1 class="text-xl font-semibold tracking-tight text-on-surface">CI Runs</h1>
      <p class="mt-1 text-xs text-on-surface-variant">
        Live execution queue, machine assignments, and captured stdout/stderr log tails
      </p>
    </div>

    <button
      type="button"
      onclick={() => (showDispatch = !showDispatch)}
      disabled={data.projects.length === 0}
      class="rounded bg-primary px-3.5 py-2 font-mono text-xs font-semibold text-on-primary
             transition-colors duration-150 hover:bg-primary/90 disabled:opacity-40"
    >
      + Dispatch Run
    </button>
  </div>

  {#if !data.backendOk}
    <div
      class="rounded border border-error/40 bg-error-container/20 px-4 py-3 font-mono text-xs
             text-error"
    >
      Unable to reach garimpo gRPC control plane at {data.grpcTarget}.
    </div>
  {/if}

  {#if form?.error}
    <div
      class="rounded border border-error/40 bg-error-container/20 px-4 py-3 font-mono text-xs
             text-error"
    >
      {form.error}
      {#if form.unauthenticated}
        <a href="/" class="ml-2 underline text-primary">Sign in on Overview</a>
      {/if}
    </div>
  {/if}

  {#if showDispatch && data.projects.length > 0}
    <section class="rounded border border-outline-variant bg-surface-container-low p-5 space-y-4">
      <div class="flex items-center justify-between">
        <h2 class="text-sm font-semibold text-on-surface">Dispatch New Run</h2>
        <button
          type="button"
          onclick={() => (showDispatch = false)}
          class="font-mono text-xs text-on-surface-variant hover:text-on-surface"
        >
          Close
        </button>
      </div>

      <form
        method="POST"
        action="?/dispatchRun"
        use:enhance={() => {
          return async ({ result, update }) => {
            await update();
            if (result.type === "success") {
              showDispatch = false;
            }
          };
        }}
        class="grid grid-cols-1 gap-4 sm:grid-cols-4"
      >
        <div>
          <label
            for="run-project"
            class="block font-mono text-[11px] uppercase tracking-wider text-on-surface-variant"
          >
            Project
          </label>
          <select
            id="run-project"
            name="projectId"
            required
            class="mt-1.5 w-full rounded border border-outline-variant bg-surface-container-lowest
                   px-3 py-2 font-mono text-xs text-on-surface focus:border-primary
                   focus:outline-none"
          >
            {#each data.projects as project (project.id)}
              <option value={project.id}>{project.name} ({project.targetNixSystem})</option>
            {/each}
          </select>
        </div>

        <div>
          <label
            for="run-ref"
            class="block font-mono text-[11px] uppercase tracking-wider text-on-surface-variant"
          >
            Git Ref
          </label>
          <input
            id="run-ref"
            name="gitRef"
            type="text"
            value="main"
            required
            class="mt-1.5 w-full rounded border border-outline-variant bg-surface-container-lowest
                   px-3 py-2 font-mono text-xs text-on-surface focus:border-primary
                   focus:outline-none"
          />
        </div>

        <div>
          <label
            for="run-job"
            class="block font-mono text-[11px] uppercase tracking-wider text-on-surface-variant"
          >
            Job Type
          </label>
          <select
            id="run-job"
            name="jobType"
            class="mt-1.5 w-full rounded border border-outline-variant bg-surface-container-lowest
                   px-3 py-2 font-mono text-xs text-on-surface focus:border-primary
                   focus:outline-none"
          >
            <option value="nix_build">Nix build</option>
            <option value="cargo_test">Cargo test</option>
            <option value="fuzz">Nightly fuzz</option>
            <option value="mutants">Mutants sweep</option>
          </select>
        </div>

        <div class="flex items-end">
          <button
            type="submit"
            class="w-full rounded bg-primary px-4 py-2 font-mono text-xs font-semibold
                   text-on-primary hover:bg-primary/90"
          >
            Enqueue Run
          </button>
        </div>
      </form>
    </section>
  {/if}

  <div class="flex flex-wrap items-center gap-2">
    {#each statusTabs as tab (tab.key)}
      {@const tabClass =
        data.statusFilter === tab.key
          ? "border-primary bg-primary/15 text-primary"
          : "border-outline-variant bg-surface-container-low text-on-surface-variant " +
            "hover:bg-surface-container-high hover:text-on-surface"}
      <a
        href={tab.href}
        class="rounded border px-3 py-1 font-mono text-xs transition-colors duration-150 {tabClass}"
      >
        {tab.label}
      </a>
    {/each}
  </div>

  <section class="overflow-hidden rounded border border-outline-variant bg-surface-container-low">
    {#if data.runs.length === 0}
      <div class="px-6 py-12 text-center space-y-2">
        <p class="text-sm font-medium text-on-surface">No runs found</p>
        <p class="text-xs text-on-surface-variant">
          Dispatch a run for a registered project to see workers pull and execute jobs here.
        </p>
      </div>
    {:else}
      <div class="divide-y divide-outline-variant/60">
        {#each data.runs as run (run.id)}
          {@const badgeClass = statusBadgeClasses(run.status)}
          <div class="px-5 py-4 space-y-3">
            <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
              <div class="flex flex-wrap items-center gap-2.5">
                <span
                  class="rounded border px-2 py-0.5 font-mono text-[11px] font-medium {badgeClass}"
                >
                  {formatStatusLabel(run.status)}
                </span>
                <span class="font-mono text-sm font-semibold text-on-surface"
                  >{run.projectName}</span
                >
                <span class="font-mono text-xs text-on-surface-variant"
                  >{formatJobType(run.jobType)}</span
                >
                <span
                  class="rounded bg-surface-container-lowest px-2 py-0.5 font-mono text-[11px]
                         text-on-surface-variant"
                >
                  {run.gitRef}
                </span>
                <span class="font-mono text-[11px] text-on-surface-variant">
                  {run.targetNixSystem}
                </span>
              </div>

              <div
                class="flex items-center gap-4 font-mono text-xs text-on-surface-variant
                       tabular-nums"
              >
                <span>{run.machineName || "unassigned"}</span>
                <span
                  >{formatRunDuration(run.startedAtMs, run.finishedAtMs, data.serverTimeMs)}</span
                >
                <span>{formatRelativeAge(run.createdAtMs, data.serverTimeMs)}</span>
                <button
                  type="button"
                  onclick={() => toggleLog(run.id)}
                  class="rounded border border-outline-variant bg-surface-container-lowest px-2.5
                         py-1 text-[11px] text-on-surface hover:bg-surface-container-high"
                >
                  {expandedRunId === run.id ? "Hide log" : "View log"}
                </button>
              </div>
            </div>

            {#if expandedRunId === run.id}
              <div class="rounded border border-outline-variant bg-surface-container-lowest p-4">
                <div
                  class="mb-2 flex items-center justify-between font-mono text-[11px]
                         text-on-surface-variant"
                >
                  <span>Run ID: {run.id}</span>
                  <span>
                    Exit code: {run.exitCode === null ? "—" : run.exitCode}
                  </span>
                </div>
                <pre
                  class="max-h-80 overflow-auto whitespace-pre-wrap break-words font-mono text-xs
                         leading-relaxed text-on-surface/90">
{run.logTail || "No log output captured yet."}</pre>
              </div>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
  </section>
</div>
