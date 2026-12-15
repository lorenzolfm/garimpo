<script lang="ts">
  import { enhance } from "$app/forms";
  import { untrack } from "svelte";
  import { AlertBanner } from "$lib/components/ui";
  import type { ActionData, PageData } from "./$types";

  const SHADOW_MODE_HINT =
    "Shadow mode: posts neutral GitHub checks immediately and yields worker priority to gating " +
    "projects.";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  const initialUpsert = untrack(() => (form?.action === "upsert" ? form.values : null));

  let pending = $state<string | null>(null);
  let copiedRepo = $state<string | null>(null);
  let localFormOpen = $state(initialUpsert !== null);
  let localFormDetails = $state<HTMLDetailsElement | undefined>(undefined);
  let slugInput = $state<HTMLInputElement | undefined>(undefined);
  let slugValue = $state(initialUpsert?.slug ?? "");
  let ownerValue = $state(initialUpsert?.owner ?? "");
  let repoValue = $state(initialUpsert?.repo ?? "");
  let repoIdValue = $state(initialUpsert?.repoId ?? "");
  let installationIdValue = $state(initialUpsert?.installationId ?? "");
  let defaultBranchValue = $state(initialUpsert?.defaultBranch ?? "main");
  let isPrivateValue = $state(initialUpsert?.isPrivate ?? false);
  let modeValue = $state<"gate" | "shadow">(initialUpsert?.mode ?? "gate");
  let invisibleDeclared = $derived(
    data.projects.filter((project) => project.enabled && !project.appVisible),
  );

  $effect(() => {
    if (form?.action === "upsert" && form.values) {
      localFormOpen = true;
      slugValue = form.values.slug;
      ownerValue = form.values.owner;
      repoValue = form.values.repo;
      repoIdValue = form.values.repoId;
      installationIdValue = form.values.installationId;
      defaultBranchValue = form.values.defaultBranch;
      isPrivateValue = form.values.isPrivate;
      modeValue = form.values.mode;
    }
  });

  function prefillLocalForm(repo: {
    suggestedSlug: string;
    githubOwner: string;
    githubRepo: string;
    githubRepoId: string;
    installationId: string;
    defaultBranch: string;
    visibility: string;
  }) {
    slugValue = repo.suggestedSlug;
    ownerValue = repo.githubOwner;
    repoValue = repo.githubRepo;
    repoIdValue = repo.githubRepoId;
    installationIdValue = repo.installationId;
    defaultBranchValue = repo.defaultBranch || "main";
    isPrivateValue = repo.visibility === "private";
    localFormOpen = true;
    queueMicrotask(() => {
      localFormDetails?.scrollIntoView({ behavior: "smooth", block: "nearest" });
      slugInput?.focus();
    });
  }

  async function copySnippet(repository: string, snippet: string) {
    try {
      await navigator.clipboard.writeText(snippet);
      copiedRepo = repository;
      setTimeout(() => {
        if (copiedRepo === repository) {
          copiedRepo = null;
        }
      }, 2000);
    } catch {
      copiedRepo = null;
    }
  }

  const inputClass =
    "w-full rounded border border-zinc-700 bg-zinc-950 px-2.5 py-1.5 font-mono text-xs " +
    "text-zinc-100 placeholder:text-fg-muted focus:border-amber-400 focus:outline-none";
</script>

<section class="space-y-6">
  <div>
    <h1 class="text-2xl font-semibold tracking-tight">Projects</h1>
    <p class="mt-1 text-sm text-zinc-400">
      "Run now" queues
      <code class="font-mono text-zinc-300">nix-eval</code>
      on a branch head (or a commit you paste) to evaluate flake checks and
      <code class="font-mono text-zinc-300">ci.toml</code> steps across free workers.
    </p>
  </div>

  {#if data.problem}
    <AlertBanner tone="error">Could not list projects: {data.problem}</AlertBanner>
  {/if}

  {#if invisibleDeclared.length > 0}
    <div
      role="alert"
      class="rounded border border-rose-500/50 bg-rose-500/10 px-4 py-3 text-sm text-rose-200"
    >
      <p class="font-medium text-rose-100">
        GitHub App cannot see {invisibleDeclared.length === 1
          ? "1 declared repository"
          : `${invisibleDeclared.length} declared repositories`}
      </p>
      <p class="mt-1 text-xs text-rose-200/90">
        Grant the GitHub App access to
        {#each invisibleDeclared as project, index (project.id)}
          {#if index > 0},
          {/if}<code class="font-mono text-rose-100">{project.repository}</code>
        {/each}
        (or fix the repo name in <code class="font-mono text-rose-100">projects.toml</code>) so
        garimpo can resolve its repository ID and run builds.
      </p>
    </div>
  {/if}

  {#if form?.action === "run" && form.problem && !form.projectId}
    <AlertBanner tone="error">{form.problem}</AlertBanner>
  {/if}

  {#if data.projects.length === 0 && !data.problem}
    <p class="text-sm text-zinc-400">
      No projects yet. Declare repos in <code class="font-mono text-zinc-300">projects.toml</code>.
    </p>
  {:else}
    <ul class="divide-y divide-zinc-800 rounded-lg border border-zinc-800 bg-zinc-900/50">
      {#each data.projects as project (project.id)}
        <li class="flex flex-wrap items-center justify-between gap-4 px-5 py-4">
          <div class="min-w-0 space-y-1">
            <div class="flex flex-wrap items-center gap-2">
              <span class="font-mono text-sm font-semibold text-zinc-100">{project.slug}</span>
              <span
                class="rounded border border-zinc-700 px-1.5 py-0.5 font-mono text-[10px]
                       uppercase text-zinc-400"
              >
                {project.visibility}
              </span>
              {#if project.managedInGit}
                <span
                  class="rounded border border-sky-500/40 bg-sky-500/10 px-1.5 py-0.5 font-mono
                         text-[10px] uppercase text-sky-300"
                >
                  managed in git
                </span>
              {/if}
              {#if project.mode === "shadow"}
                <span
                  title={SHADOW_MODE_HINT}
                  class="rounded border border-violet-500/40 bg-violet-500/10 px-1.5 py-0.5
                         font-mono text-[10px] uppercase text-violet-300"
                >
                  shadow
                </span>
              {/if}
              {#if !project.appInstalled}
                <span
                  class="rounded border border-rose-500/50 bg-rose-500/15 px-1.5 py-0.5 font-mono
                         text-[10px] uppercase text-rose-200"
                >
                  App not installed
                </span>
              {/if}
              {#if project.githubRepoId === null}
                <span
                  class="rounded border border-rose-500/50 bg-rose-500/15 px-1.5 py-0.5 font-mono
                         text-[10px] uppercase text-rose-200"
                >
                  Repo ID unresolved
                </span>
              {/if}
              {#if project.lastRunHasX8664LinuxChecks === true}
                <span
                  class="rounded border border-emerald-500/40 bg-emerald-500/10 px-1.5 py-0.5
                         font-mono text-[10px] text-emerald-300"
                >
                  checks.x86_64-linux
                </span>
              {:else if project.lastRunHasX8664LinuxChecks === false}
                <span
                  class="rounded border border-amber-500/40 bg-amber-500/10 px-1.5 py-0.5 font-mono
                         text-[10px] text-amber-300"
                >
                  no checks.x86_64-linux
                </span>
              {:else}
                <span
                  class="rounded border border-zinc-700 px-1.5 py-0.5 font-mono text-[10px]
                         text-fg-muted"
                >
                  checks.x86_64-linux: not checked
                </span>
              {/if}
              {#if !project.enabled}
                <span
                  class="rounded border border-zinc-700 px-1.5 py-0.5 font-mono text-[10px]
                         uppercase text-fg-muted"
                >
                  disabled
                </span>
              {/if}
            </div>
            <div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-fg-secondary">
              <a
                href={`https://github.com/${project.repository}`}
                class="inline-flex min-h-7 items-center py-1 font-mono text-fg-secondary
                       hover:text-fg-primary"
                rel="noreferrer"
                target="_blank">{project.repository}</a
              >
              {#if project.trustedAuthors.length > 0}
                <span class="font-mono text-[11px] text-fg-muted">
                  trusted: {project.trustedAuthors.join(", ")}
                </span>
              {/if}
              {#if project.labels.length > 0}
                <span class="font-mono text-[11px] text-fg-muted">
                  labels: {project.labels.join(", ")}
                </span>
              {/if}
            </div>
            {#if project.mode === "shadow"}
              <p
                class="inline-block rounded border border-violet-500/30 bg-violet-500/10 px-2.5
                       py-1 text-[11px] text-violet-200"
              >
                Shadow mode: posts neutral GitHub checks immediately and yields worker priority to
                gating projects.
              </p>
            {/if}
            {#if !project.appVisible}
              <p class="text-xs text-rose-300" role="alert">
                Install the GitHub App on
                <code class="font-mono text-rose-200">{project.repository}</code>
                {#if project.githubRepoId === null}
                  (repository ID could not be resolved from the App installation)
                {/if}
                to run builds.
              </p>
            {/if}
            {#if project.lastRunHasX8664LinuxChecks === false}
              <p class="text-[11px] text-amber-300/90">
                Last run found no <code class="font-mono text-amber-200">checks.x86_64-linux</code>
                in the root flake.
              </p>
            {/if}
            {#if project.managedInGit}
              <p class="text-[11px] text-fg-muted">
                Read-only; edit
                <code class="font-mono text-fg-secondary">projects.toml</code>
                in git.
              </p>
            {/if}
            {#if form?.action === "run" && form.projectId === project.id && form.problem}
              <p class="mt-2 text-xs text-rose-300" role="alert">{form.problem}</p>
            {/if}
          </div>

          <form
            method="POST"
            action="?/run"
            use:enhance={() => {
              pending = project.id;
              return async ({ update }) => {
                await update();
                pending = null;
              };
            }}
          >
            <input type="hidden" name="projectId" value={project.id} />
            <fieldset class="flex min-w-0 flex-wrap items-end gap-2 border-0 p-0">
              <legend class="sr-only">Run {project.slug}</legend>
              <label class="flex flex-col gap-1 text-[11px] text-fg-secondary">
                branch
                <input
                  name="branch"
                  value={project.defaultBranch || "main"}
                  required
                  class={`${inputClass} w-32`}
                />
              </label>
              <label class="flex flex-col gap-1 text-[11px] text-fg-secondary">
                commit (optional)
                <input
                  name="sha"
                  placeholder="branch head"
                  pattern={"[0-9a-fA-F]{40}"}
                  class={`${inputClass} w-44`}
                />
              </label>
              <button
                type="submit"
                disabled={pending !== null || !project.enabled || !project.appVisible}
                aria-label={pending === project.id
                  ? `Queuing… ${project.slug}`
                  : `Run now for ${project.slug}`}
                class="rounded bg-amber-400 px-3.5 py-1.5 text-xs font-semibold text-zinc-950
                       transition-colors hover:bg-amber-300 disabled:cursor-not-allowed
                       disabled:opacity-50"
              >
                {pending === project.id ? "Queuing…" : "Run now"}
              </button>
            </fieldset>
          </form>
        </li>
      {/each}
    </ul>
  {/if}

  <div class="space-y-3">
    <div>
      <h2 class="text-lg font-semibold tracking-tight text-zinc-100">Undeclared repositories</h2>
      <p class="mt-1 text-xs text-zinc-400">
        Repositories the GitHub App can see that are not yet in
        <code class="font-mono text-zinc-300">projects.toml</code>. Add an entry to your
        <code class="font-mono text-zinc-300">projects.toml</code> repository or use the local form.
      </p>
    </div>

    {#if data.undeclaredState.kind === "error"}
      <p
        role="alert"
        class="rounded border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-200"
      >
        Could not list repositories visible to the GitHub App: {data.undeclaredState.problem}
      </p>
    {:else if data.undeclaredState.kind === "not_configured"}
      <p class="text-xs text-fg-muted">
        GitHub App is not configured; undeclared repository discovery is inactive.
      </p>
    {:else if data.undeclaredState.repos.length === 0}
      <p class="text-xs text-fg-muted">
        Every repository visible to the GitHub App is already declared.
      </p>
    {:else}
      <ul class="divide-y divide-zinc-800 rounded-lg border border-zinc-800 bg-zinc-900/40">
        {#each data.undeclaredState.repos as repo (repo.githubRepoId)}
          <li class="space-y-2.5 px-5 py-4">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-2">
                <a
                  href={`https://github.com/${repo.repository}`}
                  class="font-mono text-sm font-medium text-zinc-100 hover:text-amber-300"
                  rel="noreferrer"
                  target="_blank">{repo.repository}</a
                >
                <span
                  class="rounded border border-zinc-700 px-1.5 py-0.5 font-mono text-[10px]
                         uppercase text-zinc-400"
                >
                  {repo.visibility}
                </span>
                {#if repo.archived}
                  <span
                    class="rounded border border-zinc-700 px-1.5 py-0.5 font-mono text-[10px]
                           uppercase text-fg-muted"
                  >
                    archived
                  </span>
                {/if}
              </div>
              <div class="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onclick={() => prefillLocalForm(repo)}
                  class="rounded border border-amber-500/40 bg-amber-500/15 px-2.5 py-1
                         text-[11px] font-medium text-amber-200 transition-colors
                         hover:border-amber-400/60 hover:bg-amber-500/25"
                >
                  Use in local form
                </button>
                <button
                  type="button"
                  onclick={() => copySnippet(repo.repository, repo.projectsTomlSnippet)}
                  class="rounded border border-zinc-700 bg-zinc-900 px-2.5 py-1 text-[11px]
                         font-medium text-zinc-300 transition-colors hover:border-zinc-600
                         hover:bg-zinc-800"
                >
                  {copiedRepo === repo.repository ? "Copied" : "Copy TOML"}
                </button>
              </div>
            </div>
            <pre
              class="overflow-x-auto rounded border border-zinc-800 bg-zinc-950 px-3 py-2 font-mono
                     text-xs text-zinc-200"><code>{repo.projectsTomlSnippet}</code></pre>
          </li>
        {/each}
      </ul>
    {/if}
  </div>

  <details
    bind:this={localFormDetails}
    bind:open={localFormOpen}
    class="rounded-lg border border-zinc-800 bg-zinc-900/30 px-5 py-4"
  >
    <summary class="cursor-pointer text-sm font-medium text-zinc-300"
      >Add or update a local project</summary
    >
    <p class="mt-3 text-xs text-zinc-400">
      Projects marked <span class="font-mono text-sky-300">managed in git</span> are read-only.
    </p>
    <form method="POST" action="?/upsert" class="mt-4 grid gap-3 sm:grid-cols-2">
      <label class="flex flex-col gap-1 text-xs text-zinc-400">
        slug
        <input
          bind:this={slugInput}
          name="slug"
          required
          placeholder="garimpo"
          bind:value={slugValue}
          class={inputClass}
        />
      </label>
      <label class="flex flex-col gap-1 text-xs text-zinc-400">
        GitHub owner
        <input
          name="owner"
          required
          placeholder="lorenzolfm"
          bind:value={ownerValue}
          class={inputClass}
        />
      </label>
      <label class="flex flex-col gap-1 text-xs text-zinc-400">
        GitHub repository
        <input name="repo" required placeholder="ci" bind:value={repoValue} class={inputClass} />
      </label>
      <label class="flex flex-col gap-1 text-xs text-zinc-400">
        <span>repository id (<code>gh api repos/OWNER/REPO -q .id</code>)</span>
        <input
          name="repoId"
          required
          inputmode="numeric"
          bind:value={repoIdValue}
          class={inputClass}
        />
      </label>
      <label class="flex flex-col gap-1 text-xs text-zinc-400">
        GitHub App installation id
        <input
          name="installationId"
          required
          inputmode="numeric"
          bind:value={installationIdValue}
          class={inputClass}
        />
      </label>
      <label class="flex flex-col gap-1 text-xs text-zinc-400">
        Default branch
        <input
          name="defaultBranch"
          required
          placeholder="main"
          bind:value={defaultBranchValue}
          class={inputClass}
        />
      </label>
      <label class="flex items-center gap-2 text-xs text-zinc-400 sm:col-span-2">
        <input
          type="checkbox"
          name="private"
          bind:checked={isPrivateValue}
          class="accent-amber-400"
        />
        private repository
      </label>
      <fieldset class="space-y-2 sm:col-span-2">
        <legend class="text-xs text-zinc-400">Mode</legend>
        <div class="grid gap-3 sm:grid-cols-2">
          <label
            class={`cursor-pointer rounded-lg border p-3 transition-colors ${
              modeValue === "gate"
                ? "border-amber-400/70 bg-amber-400/10"
                : "border-zinc-800 bg-zinc-950 hover:border-zinc-700 hover:bg-zinc-900/60"
            }`}
          >
            <input type="radio" name="mode" value="gate" bind:group={modeValue} class="sr-only" />
            <span
              class={`block font-mono text-xs font-semibold ${
                modeValue === "gate" ? "text-amber-300" : "text-zinc-200"
              }`}
            >
              Gate (default)
            </span>
            <span class="mt-1 block text-xs text-zinc-400">
              Blocks PR checks and gets priority worker leases.
            </span>
          </label>
          <label
            class={`cursor-pointer rounded-lg border p-3 transition-colors ${
              modeValue === "shadow"
                ? "border-violet-500/60 bg-violet-500/10"
                : "border-zinc-800 bg-zinc-950 hover:border-zinc-700 hover:bg-zinc-900/60"
            }`}
          >
            <input type="radio" name="mode" value="shadow" bind:group={modeValue} class="sr-only" />
            <span
              class={`block font-mono text-xs font-semibold ${
                modeValue === "shadow" ? "text-violet-300" : "text-zinc-200"
              }`}
            >
              Shadow
            </span>
            <span class="mt-1 block text-xs text-zinc-400">
              Posts neutral checks immediately and yields worker priority.
            </span>
          </label>
        </div>
      </fieldset>
      <p class="text-xs text-fg-muted sm:col-span-2">
        Saved with the trust policy "trusted authors only: the owner, no forks".
      </p>
      {#if form?.action === "upsert" && form.problem}
        <p class="text-xs text-rose-300 sm:col-span-2" role="alert">{form.problem}</p>
      {/if}
      <div class="sm:col-span-2">
        <button
          type="submit"
          class="rounded border border-zinc-700 bg-zinc-900 px-3.5 py-1.5 text-xs font-medium
                 text-zinc-200 transition-colors hover:border-zinc-600 hover:bg-zinc-800"
        >
          Save project
        </button>
      </div>
    </form>
  </details>
</section>
