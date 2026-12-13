<script lang="ts">
  import { enhance } from "$app/forms";
  import { invalidate } from "$app/navigation";
  import {
    NIX_SYSTEMS,
    formatJobType,
    formatRelativeAge,
    formatRunDuration,
    formatStatusLabel,
  } from "$lib/format";
  import type { ActionData, PageData } from "./$types";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  type BackendStatus = Awaited<PageData["backend"]>;

  let settled: { check: PageData["backend"]; status: BackendStatus } | undefined = $state.raw();
  const checking = $derived(settled?.check !== data.backend);

  const runs = $derived(data.overview?.runs ?? []);
  const machines = $derived(data.overview?.machines ?? []);
  const projects = $derived(data.overview?.projects ?? []);
  const serverTimeMs = $derived(data.overview?.serverTimeMs ?? 0);

  let selectedRunId = $state<string | null>(null);
  let activeModal = $state<"pair" | "register" | "dispatch" | "signIn" | null>(null);
  let dispatchProjectId = $state("");
  let dispatchGitRef = $state("main");
  let dispatchJobType = $state("nix_build");
  let copiedCommand = $state(false);

  let effectiveSelectedRunId = $derived(selectedRunId ?? (runs.length > 0 ? runs[0].id : null));

  $effect(() => {
    const check = data.backend;
    let current = true;
    check.then((status) => {
      if (current) {
        settled = { check, status };
      }
    });
    return () => {
      current = false;
    };
  });

  $effect(() => {
    if (!form) return;
    if ("unauthenticated" in form && form.unauthenticated) {
      activeModal = "signIn";
      return;
    }
    if ("ok" in form && form.ok) {
      if (form.action === "pair") {
        activeModal = "pair";
      } else {
        activeModal = null;
      }
    }
  });

  function retry() {
    if (!checking) {
      invalidate("ci:backend-status");
    }
  }

  function openDispatchModal(projectId?: string, defaultBranch?: string) {
    const fallback = projects[0];
    dispatchProjectId = projectId ?? fallback?.id ?? "";
    dispatchGitRef = defaultBranch ?? fallback?.defaultBranch ?? "main";
    dispatchJobType = "nix_build";
    activeModal = "dispatch";
  }

  function openPairModal() {
    copiedCommand = false;
    activeModal = "pair";
  }

  async function copyPairingCommand(command: string) {
    try {
      await navigator.clipboard.writeText(command);
      copiedCommand = true;
      setTimeout(() => {
        copiedCommand = false;
      }, 2000);
    } catch {
      copiedCommand = false;
    }
  }

  function logLines(logTail: string): string[] {
    const trimmed = logTail.trimEnd();
    if (!trimmed) return [];
    return trimmed.split("\n");
  }

  function statusBadgeClasses(status: string): string {
    switch (status) {
      case "running":
        return "bg-primary-container/10 text-primary border border-primary-container/30";
      case "succeeded":
        return "bg-secondary/10 text-secondary border border-secondary/30";
      case "failed":
        return "bg-tertiary/10 text-tertiary border border-tertiary/30";
      default:
        return "bg-surface-container-high text-on-surface-variant border border-outline-variant";
    }
  }

  function statusDotClasses(status: string): string {
    switch (status) {
      case "running":
        return "bg-primary-container";
      case "succeeded":
        return "bg-secondary";
      case "failed":
        return "bg-tertiary";
      default:
        return "bg-on-surface-variant";
    }
  }
</script>

<!-- Main Content Header -->
<div
  class="flex flex-col justify-between gap-4 border-b border-outline-variant/60 pb-8 md:flex-row
         md:items-end"
>
  <div>
    <h1 class="text-2xl font-semibold tracking-tight text-on-surface sm:text-[32px] sm:leading-10">
      CI &amp; Fleet Control Plane
    </h1>
    <p class="mt-1.5 text-sm text-on-surface-variant">
      Dispatch Nix builds, tests, fuzzing, and mutation sweeps across your connected machines.
    </p>
  </div>

  <div class="flex flex-wrap items-center gap-3 shrink-0">
    <div
      role="status"
      class="flex items-center gap-2 rounded border border-outline-variant bg-surface-container-low
             px-3 py-1.5 font-mono text-[11px] font-medium"
    >
      {#if settled === undefined || checking}
        <span
          aria-hidden="true"
          class="inline-block h-2 w-2 animate-pulse rounded-full bg-on-surface-variant"
        ></span>
        <span class="text-on-surface-variant">Checking control plane…</span>
      {:else if settled.status.state === "connected"}
        <span aria-hidden="true" class="inline-block h-2 w-2 rounded-full bg-secondary"></span>
        <span class="text-on-surface">Control plane connected</span>
      {:else}
        <span aria-hidden="true" class="inline-block h-2 w-2 rounded-full bg-tertiary"></span>
        <span class="text-tertiary">{settled.status.label}</span>
      {/if}
    </div>

    <button
      type="button"
      onclick={openPairModal}
      class="rounded border border-outline-variant bg-surface-container-low px-3.5 py-1.5
             text-[13px] font-medium text-on-surface transition-colors duration-150
             hover:bg-surface-container-high"
    >
      Pair Machine
    </button>

    <button
      type="button"
      onclick={() => openDispatchModal()}
      class="rounded bg-primary-container px-4 py-1.5 text-[13px] font-semibold
             text-on-primary-fixed transition-colors duration-150 hover:bg-primary"
    >
      Dispatch Run
    </button>
  </div>
</div>

{#if settled?.status.state === "error"}
  <div
    class="mt-6 flex flex-col gap-3 rounded-lg border border-tertiary/30 bg-tertiary/10 px-5 py-3.5
           sm:flex-row sm:items-center sm:justify-between"
  >
    <div class="space-y-0.5">
      <p class="text-sm font-medium text-on-surface">{settled.status.label}</p>
      <p class="text-xs text-on-surface-variant">{settled.status.guidance}</p>
    </div>
    <button
      type="button"
      onclick={retry}
      aria-disabled={checking}
      class="shrink-0 self-start rounded border border-outline-variant bg-surface-container-low
             px-3 py-1.5 text-xs font-medium text-on-surface transition-colors duration-150
             hover:bg-surface-container-high aria-disabled:cursor-wait aria-disabled:opacity-70
             sm:self-auto"
    >
      {checking ? "Retrying…" : "Retry"}
    </button>
  </div>
{/if}

{#if form && "error" in form && form.error && activeModal === null}
  <div
    class="mt-6 flex items-center justify-between gap-4 rounded border border-tertiary/40
           bg-tertiary/10 px-4 py-3 text-sm text-tertiary"
  >
    <span>{form.error}</span>
    {#if "unauthenticated" in form && form.unauthenticated}
      <button
        type="button"
        onclick={() => (activeModal = "signIn")}
        class="rounded border border-tertiary/40 bg-surface-container-low px-3 py-1 font-mono
               text-xs text-on-surface hover:bg-surface-container-high"
      >
        Sign In
      </button>
    {/if}
  </div>
{/if}

<!-- Asymmetric Two-Column Layout -->
<div class="mt-8 grid grid-cols-1 items-start gap-6 lg:grid-cols-12">
  <!-- Left Column: Recent & Active Runs (8 of 12 cols) -->
  <section
    class="overflow-hidden rounded-lg border border-outline-variant bg-surface-container-low
           lg:col-span-8"
  >
    <div class="flex items-center justify-between border-b border-outline-variant px-5 py-4">
      <h2 class="text-base font-semibold text-on-surface">Recent &amp; Active Runs</h2>
      <span class="font-mono text-[11px] font-medium text-on-surface-variant tabular-nums">
        {runs.length}
        {runs.length === 1 ? "run" : "runs"}
      </span>
    </div>

    {#if runs.length === 0}
      <div class="px-5 py-10 text-center">
        <p class="text-sm text-on-surface-variant">No builds or checks have been dispatched yet.</p>
        <div class="mt-4 flex justify-center gap-3">
          {#if projects.length > 0}
            <button
              type="button"
              onclick={() => openDispatchModal()}
              class="rounded bg-primary-container px-4 py-1.5 text-[13px] font-semibold
                     text-on-primary-fixed transition-colors duration-150 hover:bg-primary"
            >
              Dispatch Run
            </button>
          {:else}
            <button
              type="button"
              onclick={() => (activeModal = "register")}
              class="rounded bg-primary-container px-4 py-1.5 text-[13px] font-semibold
                     text-on-primary-fixed transition-colors duration-150 hover:bg-primary"
            >
              Register Project
            </button>
          {/if}
        </div>
      </div>
    {:else}
      <div class="divide-y divide-outline-variant">
        {#each runs as run (run.id)}
          {@const selected = effectiveSelectedRunId === run.id}
          {@const lines = logLines(run.logTail)}
          <div
            class={selected
              ? "border-l-2 border-l-primary bg-surface-container-high/70"
              : "transition-colors duration-150 hover:bg-surface-container-high/50"}
          >
            <button
              type="button"
              onclick={() => (selectedRunId = run.id)}
              class="flex w-full items-center justify-between gap-4 px-5 py-3.5 text-left"
            >
              <div class="min-w-0">
                <div class="truncate text-sm font-medium text-on-surface">
                  {run.projectName} · {run.gitRef} · {formatJobType(run.jobType)}
                </div>
                <div class="mt-0.5 font-mono text-[11px] text-on-surface-variant">
                  {#if run.machineName}
                    on <span class="text-on-surface">{run.machineName}</span>
                  {:else}
                    waiting for <span class="text-on-surface">{run.targetNixSystem}</span>
                  {/if}
                </div>
              </div>

              <div class="flex shrink-0 items-center gap-4">
                <span class="font-mono text-xs text-on-surface-variant tabular-nums">
                  {formatRunDuration(run.startedAtMs, run.finishedAtMs, serverTimeMs)}
                </span>
                <span
                  class="inline-flex items-center gap-1.5 rounded px-2.5 py-0.5 font-mono
                         text-[11px] font-medium {statusBadgeClasses(run.status)}"
                >
                  <span class={`h-1.5 w-1.5 rounded-full ${statusDotClasses(run.status)}`}></span>
                  {formatStatusLabel(run.status)}
                </span>
              </div>
            </button>

            {#if selected}
              <div
                class="overflow-x-auto border-t border-outline-variant bg-surface-container-lowest
                       px-5 py-3.5 font-mono text-[11px] leading-relaxed"
              >
                {#if lines.length === 0}
                  <div class="text-on-surface-variant/70">
                    {#if run.status === "queued"}
                      Queued for a {run.targetNixSystem} worker...
                    {:else}
                      No log output reported yet.
                    {/if}
                  </div>
                {:else}
                  {#each lines as line, idx (idx)}
                    <div class="flex gap-4">
                      <span class="select-none text-on-surface-variant/40 tabular-nums">
                        {String(idx + 1).padStart(3, "0")}
                      </span>
                      <span
                        class={idx === lines.length - 1 && run.status === "running"
                          ? "text-primary whitespace-pre"
                          : "text-on-surface-variant whitespace-pre"}
                      >
                        {line}
                      </span>
                    </div>
                  {/each}
                {/if}
              </div>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
  </section>

  <!-- Right Column: Connected Machines & Registered Projects (4 of 12 cols) -->
  <aside class="space-y-6 lg:col-span-4">
    <!-- Panel 1: Connected Machines -->
    <section
      class="overflow-hidden rounded-lg border border-outline-variant bg-surface-container-low"
    >
      <div class="flex items-center justify-between border-b border-outline-variant px-5 py-3.5">
        <h2 class="text-base font-semibold text-on-surface">Connected Machines</h2>
        <button
          type="button"
          onclick={openPairModal}
          class="rounded border border-outline-variant bg-surface-container px-2 py-1 font-mono
                 text-[11px] font-medium text-on-surface-variant transition-colors duration-150
                 hover:bg-surface-container-high hover:text-on-surface"
        >
          + Pair
        </button>
      </div>

      {#if machines.length === 0}
        <div class="px-5 py-6 text-center">
          <p class="text-sm text-on-surface-variant">No workers paired yet.</p>
          <button
            type="button"
            onclick={openPairModal}
            class="mt-3 rounded bg-primary-container px-3.5 py-1.5 text-[13px] font-semibold
                   text-on-primary-fixed transition-colors duration-150 hover:bg-primary"
          >
            Pair Machine
          </button>
        </div>
      {:else}
        <div class="divide-y divide-outline-variant">
          {#each machines as machine (machine.id)}
            <div
              class="px-5 py-3.5 transition-colors duration-150 hover:bg-surface-container-high/40"
            >
              <div class="flex items-center justify-between">
                <span class="text-sm font-medium text-on-surface">{machine.name}</span>
                {#if machine.online}
                  <span
                    class="inline-flex items-center gap-1.5 font-mono text-[11px] font-medium
                           text-secondary"
                  >
                    <span class="h-1.5 w-1.5 rounded-full bg-secondary"></span>
                    Online
                  </span>
                {:else}
                  <span
                    class="inline-flex items-center gap-1.5 font-mono text-[11px] font-medium
                           text-tertiary"
                  >
                    <span class="h-1.5 w-1.5 rounded-full bg-tertiary"></span>
                    Offline
                  </span>
                {/if}
              </div>
              <div class="mt-1 font-mono text-[11px] text-on-surface-variant tabular-nums">
                {machine.nixSystem} · {machine.cpuCores} cores · {formatRelativeAge(
                  machine.lastHeartbeatAtMs,
                  serverTimeMs,
                )}
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </section>

    <!-- Panel 2: Registered Projects -->
    <section
      class="overflow-hidden rounded-lg border border-outline-variant bg-surface-container-low"
    >
      <div class="flex items-center justify-between border-b border-outline-variant px-5 py-3.5">
        <h2 class="text-base font-semibold text-on-surface">Registered Projects</h2>
        <button
          type="button"
          onclick={() => (activeModal = "register")}
          class="rounded border border-outline-variant bg-surface-container px-2 py-1 font-mono
                 text-[11px] font-medium text-on-surface-variant transition-colors duration-150
                 hover:bg-surface-container-high hover:text-on-surface"
        >
          + Register
        </button>
      </div>

      {#if projects.length === 0}
        <div class="px-5 py-6 text-center">
          <p class="text-sm text-on-surface-variant">No projects registered yet.</p>
          <button
            type="button"
            onclick={() => (activeModal = "register")}
            class="mt-3 rounded bg-primary-container px-3.5 py-1.5 text-[13px] font-semibold
                   text-on-primary-fixed transition-colors duration-150 hover:bg-primary"
          >
            Register Project
          </button>
        </div>
      {:else}
        <div class="divide-y divide-outline-variant">
          {#each projects as project (project.id)}
            <div
              class="flex items-center justify-between px-5 py-3 transition-colors duration-150
                     hover:bg-surface-container-high/40"
            >
              <span class="font-mono text-xs font-medium text-on-surface">{project.name}</span>
              <button
                type="button"
                onclick={() => openDispatchModal(project.id, project.defaultBranch)}
                class="rounded border border-outline-variant bg-surface-container px-2.5 py-1
                       font-mono text-[11px] font-medium text-on-surface-variant transition-colors
                       duration-150 hover:bg-surface-container-high hover:text-on-surface"
              >
                Run
              </button>
            </div>
          {/each}
        </div>
      {/if}
    </section>
  </aside>
</div>

<!-- Modal Backdrop & Dialogs -->
{#if activeModal !== null}
  <div
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-xs"
    role="dialog"
    aria-modal="true"
  >
    <div
      class="w-full max-w-lg rounded-lg border border-outline-variant bg-surface-container-low
             shadow-2xl"
    >
      {#if activeModal === "pair"}
        <div class="flex items-center justify-between border-b border-outline-variant px-5 py-4">
          <h3 class="text-base font-semibold text-on-surface">Pair a Machine</h3>
          <button
            type="button"
            onclick={() => (activeModal = null)}
            class="font-mono text-xs text-on-surface-variant hover:text-on-surface"
          >
            Esc
          </button>
        </div>
        <div class="space-y-4 p-5">
          <p class="text-sm text-on-surface-variant">
            Generate a single-use pairing token valid for 15 minutes and run the command on your
            homelab host.
          </p>

          {#if form?.action === "pair" && "ok" in form && form.ok && "command" in form}
            <div class="space-y-2">
              <div class="font-mono text-[11px] text-secondary">
                Token generated · expires in 15 minutes · single use
              </div>
              <pre
                class="overflow-x-auto rounded border border-outline-variant
                       bg-surface-container-lowest p-3 font-mono text-xs text-primary">
{form.command}</pre>
              <div class="flex justify-end gap-2">
                <button
                  type="button"
                  onclick={() => copyPairingCommand(form.command)}
                  class="rounded border border-outline-variant bg-surface-container px-3 py-1.5
                         font-mono text-xs text-on-surface hover:bg-surface-container-high"
                >
                  {copiedCommand ? "Copied!" : "Copy Command"}
                </button>
                <button
                  type="button"
                  onclick={() => (activeModal = null)}
                  class="rounded bg-primary-container px-3.5 py-1.5 text-xs font-semibold
                         text-on-primary-fixed hover:bg-primary"
                >
                  Done
                </button>
              </div>
            </div>
          {:else}
            {#if form?.action === "pair" && "error" in form && form.error}
              <div
                class="rounded border border-tertiary/40 bg-tertiary/10 px-3 py-2 text-xs
                       text-tertiary"
              >
                {form.error}
              </div>
            {/if}
            <form method="POST" action="?/pair" use:enhance class="space-y-4">
              <div>
                <label for="pair-label" class="block font-mono text-xs text-on-surface-variant">
                  Machine Name (optional)
                </label>
                <input
                  id="pair-label"
                  name="label"
                  type="text"
                  placeholder="homelab-2"
                  class="mt-1.5 w-full rounded border border-outline-variant
                         bg-surface-container-lowest px-3 py-2 font-mono text-sm text-on-surface
                         focus:border-primary focus:outline-none"
                />
              </div>
              <div class="flex justify-end gap-2">
                <button
                  type="button"
                  onclick={() => (activeModal = null)}
                  class="rounded border border-outline-variant bg-surface-container px-3.5 py-1.5
                         text-xs text-on-surface-variant hover:text-on-surface"
                >
                  Cancel
                </button>
                <button
                  type="submit"
                  class="rounded bg-primary-container px-4 py-1.5 text-xs font-semibold
                         text-on-primary-fixed hover:bg-primary"
                >
                  Generate Token
                </button>
              </div>
            </form>
          {/if}
        </div>
      {:else if activeModal === "register"}
        <div class="flex items-center justify-between border-b border-outline-variant px-5 py-4">
          <h3 class="text-base font-semibold text-on-surface">Register Project</h3>
          <button
            type="button"
            onclick={() => (activeModal = null)}
            class="font-mono text-xs text-on-surface-variant hover:text-on-surface"
          >
            Esc
          </button>
        </div>
        <form method="POST" action="?/registerProject" use:enhance class="space-y-4 p-5">
          {#if form?.action === "registerProject" && "error" in form && form.error}
            <div
              class="rounded border border-tertiary/40 bg-tertiary/10 px-3 py-2 text-xs
                     text-tertiary"
            >
              {form.error}
            </div>
          {/if}
          <div>
            <label for="proj-name" class="block font-mono text-xs text-on-surface-variant">
              Project Name
            </label>
            <input
              id="proj-name"
              name="name"
              type="text"
              required
              placeholder="elo"
              class="mt-1.5 w-full rounded border border-outline-variant bg-surface-container-lowest
                     px-3 py-2 font-mono text-sm text-on-surface focus:border-primary
                     focus:outline-none"
            />
          </div>
          <div>
            <label for="proj-url" class="block font-mono text-xs text-on-surface-variant">
              Repository URL
            </label>
            <input
              id="proj-url"
              name="repoUrl"
              type="text"
              required
              placeholder="https://github.com/lorenzolfm/elo.git"
              class="mt-1.5 w-full rounded border border-outline-variant bg-surface-container-lowest
                     px-3 py-2 font-mono text-sm text-on-surface focus:border-primary
                     focus:outline-none"
            />
          </div>
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label for="proj-branch" class="block font-mono text-xs text-on-surface-variant">
                Default Branch
              </label>
              <input
                id="proj-branch"
                name="defaultBranch"
                type="text"
                value="main"
                required
                class="mt-1.5 w-full rounded border border-outline-variant
                       bg-surface-container-lowest px-3 py-2 font-mono text-sm text-on-surface
                       focus:border-primary focus:outline-none"
              />
            </div>
            <div>
              <label for="proj-system" class="block font-mono text-xs text-on-surface-variant">
                Target Nix System
              </label>
              <select
                id="proj-system"
                name="targetNixSystem"
                class="mt-1.5 w-full rounded border border-outline-variant
                       bg-surface-container-lowest px-3 py-2 font-mono text-sm text-on-surface
                       focus:border-primary focus:outline-none"
              >
                {#each NIX_SYSTEMS as sys (sys)}
                  <option value={sys}>{sys}</option>
                {/each}
              </select>
            </div>
          </div>
          <div class="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onclick={() => (activeModal = null)}
              class="rounded border border-outline-variant bg-surface-container px-3.5 py-1.5
                     text-xs text-on-surface-variant hover:text-on-surface"
            >
              Cancel
            </button>
            <button
              type="submit"
              class="rounded bg-primary-container px-4 py-1.5 text-xs font-semibold
                     text-on-primary-fixed hover:bg-primary"
            >
              Register Project
            </button>
          </div>
        </form>
      {:else if activeModal === "dispatch"}
        <div class="flex items-center justify-between border-b border-outline-variant px-5 py-4">
          <h3 class="text-base font-semibold text-on-surface">Dispatch Run</h3>
          <button
            type="button"
            onclick={() => (activeModal = null)}
            class="font-mono text-xs text-on-surface-variant hover:text-on-surface"
          >
            Esc
          </button>
        </div>
        <form method="POST" action="?/dispatchRun" use:enhance class="space-y-4 p-5">
          {#if form?.action === "dispatchRun" && "error" in form && form.error}
            <div
              class="rounded border border-tertiary/40 bg-tertiary/10 px-3 py-2 text-xs
                     text-tertiary"
            >
              {form.error}
            </div>
          {/if}
          {#if projects.length === 0}
            <p class="text-sm text-on-surface-variant">
              Register a project first before dispatching a run.
            </p>
            <div class="flex justify-end gap-2">
              <button
                type="button"
                onclick={() => (activeModal = "register")}
                class="rounded bg-primary-container px-4 py-1.5 text-xs font-semibold
                       text-on-primary-fixed hover:bg-primary"
              >
                Register Project
              </button>
            </div>
          {:else}
            <div>
              <label for="run-project" class="block font-mono text-xs text-on-surface-variant">
                Project
              </label>
              <select
                id="run-project"
                name="projectId"
                bind:value={dispatchProjectId}
                class="mt-1.5 w-full rounded border border-outline-variant
                       bg-surface-container-lowest px-3 py-2 font-mono text-sm text-on-surface
                       focus:border-primary focus:outline-none"
              >
                {#each projects as project (project.id)}
                  <option value={project.id}>{project.name} ({project.targetNixSystem})</option>
                {/each}
              </select>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="run-ref" class="block font-mono text-xs text-on-surface-variant">
                  Git Ref
                </label>
                <input
                  id="run-ref"
                  name="gitRef"
                  type="text"
                  bind:value={dispatchGitRef}
                  required
                  class="mt-1.5 w-full rounded border border-outline-variant
                         bg-surface-container-lowest px-3 py-2 font-mono text-sm text-on-surface
                         focus:border-primary focus:outline-none"
                />
              </div>
              <div>
                <label for="run-job" class="block font-mono text-xs text-on-surface-variant">
                  Job Type
                </label>
                <select
                  id="run-job"
                  name="jobType"
                  bind:value={dispatchJobType}
                  class="mt-1.5 w-full rounded border border-outline-variant
                         bg-surface-container-lowest px-3 py-2 font-mono text-sm text-on-surface
                         focus:border-primary focus:outline-none"
                >
                  <option value="nix_build">Nix build</option>
                  <option value="cargo_test">Cargo test</option>
                  <option value="fuzz">Nightly fuzz</option>
                  <option value="mutants">Mutants sweep</option>
                </select>
              </div>
            </div>
            <div class="flex justify-end gap-2 pt-2">
              <button
                type="button"
                onclick={() => (activeModal = null)}
                class="rounded border border-outline-variant bg-surface-container px-3.5 py-1.5
                       text-xs text-on-surface-variant hover:text-on-surface"
              >
                Cancel
              </button>
              <button
                type="submit"
                class="rounded bg-primary-container px-4 py-1.5 text-xs font-semibold
                       text-on-primary-fixed hover:bg-primary"
              >
                Dispatch Run
              </button>
            </div>
          {/if}
        </form>
      {:else if activeModal === "signIn"}
        <div class="flex items-center justify-between border-b border-outline-variant px-5 py-4">
          <h3 class="text-base font-semibold text-on-surface">Operator Sign In</h3>
          <button
            type="button"
            onclick={() => (activeModal = null)}
            class="font-mono text-xs text-on-surface-variant hover:text-on-surface"
          >
            Esc
          </button>
        </div>
        <form method="POST" action="?/signIn" use:enhance class="space-y-4 p-5">
          <p class="text-sm text-on-surface-variant">
            Sign in with your operator account to pair machines, register projects, or dispatch
            runs.
          </p>
          {#if form?.action === "signIn" && "error" in form && form.error}
            <div
              class="rounded border border-tertiary/40 bg-tertiary/10 px-3 py-2 text-xs
                     text-tertiary"
            >
              {form.error}
            </div>
          {/if}
          <div>
            <label for="admin-email" class="block font-mono text-xs text-on-surface-variant">
              Email
            </label>
            <input
              id="admin-email"
              name="email"
              type="email"
              required
              autocomplete="username"
              class="mt-1.5 w-full rounded border border-outline-variant bg-surface-container-lowest
                     px-3 py-2 font-mono text-sm text-on-surface focus:border-primary
                     focus:outline-none"
            />
          </div>
          <div>
            <label for="admin-password" class="block font-mono text-xs text-on-surface-variant">
              Password
            </label>
            <input
              id="admin-password"
              name="password"
              type="password"
              required
              autocomplete="current-password"
              class="mt-1.5 w-full rounded border border-outline-variant bg-surface-container-lowest
                     px-3 py-2 font-mono text-sm text-on-surface focus:border-primary
                     focus:outline-none"
            />
          </div>
          <div>
            <label for="admin-totp" class="block font-mono text-xs text-on-surface-variant">
              TOTP Code (if enabled)
            </label>
            <input
              id="admin-totp"
              name="totpCode"
              type="text"
              inputmode="numeric"
              placeholder="Optional"
              class="mt-1.5 w-full rounded border border-outline-variant bg-surface-container-lowest
                     px-3 py-2 font-mono text-sm text-on-surface focus:border-primary
                     focus:outline-none"
            />
          </div>
          <div class="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onclick={() => (activeModal = null)}
              class="rounded border border-outline-variant bg-surface-container px-3.5 py-1.5
                     text-xs text-on-surface-variant hover:text-on-surface"
            >
              Cancel
            </button>
            <button
              type="submit"
              class="rounded bg-primary-container px-4 py-1.5 text-xs font-semibold
                     text-on-primary-fixed hover:bg-primary"
            >
              Sign In
            </button>
          </div>
        </form>
      {/if}
    </div>
  </div>
{/if}
