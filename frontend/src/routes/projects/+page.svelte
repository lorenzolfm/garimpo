<script lang="ts">
  import { enhance } from "$app/forms";
  import { NIX_SYSTEMS } from "$lib/format";

  let { data, form } = $props();

  let showRegisterForm = $state(false);
</script>

<svelte:head>
  <title>Projects — garimpo</title>
</svelte:head>

<div class="space-y-6">
  <div
    class="flex flex-col gap-4 border-b border-outline-variant pb-5 sm:flex-row sm:items-end
           sm:justify-between"
  >
    <div>
      <h1 class="text-xl font-semibold tracking-tight text-on-surface">Registered Projects</h1>
      <p class="mt-1 text-xs text-on-surface-variant">
        {data.projects.length} repositories configured for pull-based Nix &amp; Cargo dispatch
      </p>
    </div>

    <button
      type="button"
      onclick={() => (showRegisterForm = !showRegisterForm)}
      class="rounded bg-primary px-3.5 py-2 font-mono text-xs font-semibold text-on-primary
             transition-colors duration-150 hover:bg-primary/90"
    >
      + Register Project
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

  {#if form?.ok && form.action === "dispatchRun" && form.run}
    <div
      class="rounded border border-secondary/40 bg-secondary/10 px-4 py-3 font-mono text-xs
             text-secondary flex items-center justify-between"
    >
      <span>Queued {form.run.jobType} for {form.run.projectName} ({form.run.gitRef})</span>
      <a href="/runs" class="underline text-primary">View in Runs →</a>
    </div>
  {/if}

  {#if showRegisterForm}
    <section class="rounded border border-outline-variant bg-surface-container-low p-5 space-y-4">
      <div class="flex items-center justify-between">
        <h2 class="text-sm font-semibold text-on-surface">Register Repository</h2>
        <button
          type="button"
          onclick={() => (showRegisterForm = false)}
          class="font-mono text-xs text-on-surface-variant hover:text-on-surface"
        >
          Close
        </button>
      </div>

      <form
        method="POST"
        action="?/registerProject"
        use:enhance={() => {
          return async ({ result, update }) => {
            await update();
            if (result.type === "success") {
              showRegisterForm = false;
            }
          };
        }}
        class="grid grid-cols-1 gap-4 sm:grid-cols-2"
      >
        <div>
          <label
            for="proj-name"
            class="block font-mono text-[11px] uppercase tracking-wider text-on-surface-variant"
          >
            Project Name
          </label>
          <input
            id="proj-name"
            name="name"
            type="text"
            required
            placeholder="garimpo-core"
            class="mt-1.5 w-full rounded border border-outline-variant bg-surface-container-lowest
                   px-3 py-2 font-mono text-xs text-on-surface focus:border-primary
                   focus:outline-none"
          />
        </div>

        <div>
          <label
            for="proj-branch"
            class="block font-mono text-[11px] uppercase tracking-wider text-on-surface-variant"
          >
            Default Branch
          </label>
          <input
            id="proj-branch"
            name="defaultBranch"
            type="text"
            value="main"
            required
            class="mt-1.5 w-full rounded border border-outline-variant bg-surface-container-lowest
                   px-3 py-2 font-mono text-xs text-on-surface focus:border-primary
                   focus:outline-none"
          />
        </div>

        <div class="sm:col-span-2">
          <label
            for="proj-url"
            class="block font-mono text-[11px] uppercase tracking-wider text-on-surface-variant"
          >
            Git Repository URL
          </label>
          <input
            id="proj-url"
            name="repoUrl"
            type="text"
            required
            placeholder="https://github.com/org/repo.git"
            class="mt-1.5 w-full rounded border border-outline-variant bg-surface-container-lowest
                   px-3 py-2 font-mono text-xs text-on-surface focus:border-primary
                   focus:outline-none"
          />
        </div>

        <div>
          <label
            for="proj-system"
            class="block font-mono text-[11px] uppercase tracking-wider text-on-surface-variant"
          >
            Target Nix System
          </label>
          <select
            id="proj-system"
            name="targetNixSystem"
            class="mt-1.5 w-full rounded border border-outline-variant bg-surface-container-lowest
                   px-3 py-2 font-mono text-xs text-on-surface focus:border-primary
                   focus:outline-none"
          >
            {#each NIX_SYSTEMS as sys (sys)}
              <option value={sys}>{sys}</option>
            {/each}
          </select>
        </div>

        <div class="flex items-end justify-end">
          <button
            type="submit"
            class="rounded bg-primary px-4 py-2 font-mono text-xs font-semibold text-on-primary
                   hover:bg-primary/90"
          >
            Save Project
          </button>
        </div>
      </form>
    </section>
  {/if}

  <section class="overflow-hidden rounded border border-outline-variant bg-surface-container-low">
    {#if data.projects.length === 0}
      <div class="px-6 py-12 text-center space-y-2">
        <p class="text-sm font-medium text-on-surface">No projects registered</p>
        <p class="text-xs text-on-surface-variant">
          Register a repository with its target Nix system to begin dispatching CI runs.
        </p>
      </div>
    {:else}
      <div class="divide-y divide-outline-variant/60">
        {#each data.projects as project (project.id)}
          <div
            class="flex flex-col gap-3 px-5 py-4 sm:flex-row sm:items-center sm:justify-between
                   hover:bg-surface-container-high/30 transition-colors duration-100"
          >
            <div class="min-w-0 space-y-1">
              <div class="flex items-center gap-2.5">
                <span class="font-mono text-sm font-semibold text-on-surface">{project.name}</span>
                <span
                  class="rounded border border-outline-variant bg-surface-container-lowest px-2
                         py-0.5 font-mono text-[11px] text-on-surface-variant"
                >
                  {project.targetNixSystem}
                </span>
                <span class="font-mono text-[11px] text-on-surface-variant">
                  branch: {project.defaultBranch}
                </span>
              </div>
              <p class="truncate font-mono text-xs text-on-surface-variant">{project.repoUrl}</p>
            </div>

            <form
              method="POST"
              action="?/dispatchRun"
              use:enhance
              class="flex items-center gap-2 shrink-0"
            >
              <input type="hidden" name="projectId" value={project.id} />
              <input type="hidden" name="gitRef" value={project.defaultBranch} />
              <select
                name="jobType"
                aria-label="Job type for {project.name}"
                class="rounded border border-outline-variant bg-surface-container-lowest px-2.5
                       py-1.5 font-mono text-xs text-on-surface focus:border-primary
                       focus:outline-none"
              >
                <option value="nix_build">nix build</option>
                <option value="cargo_test">cargo test</option>
                <option value="fuzz">fuzz</option>
                <option value="mutants">mutants</option>
              </select>
              <button
                type="submit"
                class="rounded border border-primary/40 bg-primary/10 px-3 py-1.5 font-mono text-xs
                       font-medium text-primary hover:bg-primary/20 transition-colors duration-150"
              >
                Dispatch
              </button>
            </form>
          </div>
        {/each}
      </div>
    {/if}
  </section>
</div>
