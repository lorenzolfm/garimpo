<script lang="ts">
  import { enhance } from "$app/forms";
  import { tick, untrack } from "svelte";
  import { AlertBanner, FormField, TextInput } from "$lib/components/ui";
  import {
    INITIAL_COPY_FEEDBACK,
    copyAnnouncement,
    copyButtonAriaLabel,
    copyButtonLabel,
    copyButtonTone,
    createCopyController,
    projectStatus,
    type CopyFeedback,
  } from "$lib/projects";
  import type { ActionData, PageData, SubmitFunction } from "./$types";

  const SHADOW_MODE_HINT =
    "Shadow mode: posts neutral GitHub checks immediately and yields worker priority to gating " +
    "projects.";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  const initialUpsert = untrack(() => (form?.action === "upsert" ? form.values : null));

  const initialAdvanced = untrack(
    () =>
      form?.action === "upsert" &&
      Boolean(
        form.advancedNeeded ||
        (form.values?.repoId && form.values.repoId.length > 0) ||
        (form.values?.installationId && form.values.installationId.length > 0),
      ),
  );

  type Pending = { action: "run"; projectId: string } | { action: "upsert" };
  let pending = $state<Pending | null>(null);
  const queuingProject = $derived(pending?.action === "run" ? pending.projectId : null);

  function submit(operation: Pending): SubmitFunction {
    return ({ cancel }) => {
      if (pending) {
        cancel();
        return;
      }
      pending = operation;
      return async ({ update }) => {
        try {
          await update({ navigate: false });
        } finally {
          pending = null;
        }
      };
    };
  }

  let copyFeedback = $state<CopyFeedback>(INITIAL_COPY_FEEDBACK);
  let localFormOpen = $state(
    initialUpsert !== null || untrack(() => form?.action === "upsert" && Boolean(form.problem)),
  );
  let advancedOpen = $state(initialAdvanced);
  let localFormDetails = $state<HTMLDetailsElement | undefined>(undefined);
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
    if (form?.action === "upsert") {
      if (form.problem) {
        localFormOpen = true;
      }
      if (form.values) {
        localFormOpen = true;
        advancedOpen = Boolean(
          form.advancedNeeded ||
          form.values.repoId.length > 0 ||
          form.values.installationId.length > 0,
        );
        slugValue = form.values.slug;
        ownerValue = form.values.owner;
        repoValue = form.values.repo;
        repoIdValue = form.values.repoId;
        installationIdValue = form.values.installationId;
        defaultBranchValue = form.values.defaultBranch ?? "main";
        isPrivateValue = form.values.isPrivate;
        modeValue = form.values.mode ?? "gate";
      }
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
    advancedOpen = true;
    queueMicrotask(() => {
      localFormDetails?.scrollIntoView({ behavior: "smooth", block: "nearest" });
      localFormDetails?.querySelector<HTMLInputElement>("#project-slug")?.focus();
    });
  }

  const copyController = createCopyController({
    flushTick: () => tick(),
    onChange: (next) => {
      copyFeedback = next;
    },
    onError: (caught) => {
      console.error("Copying projects.toml snippet failed:", caught);
    },
  });

  $effect(() => () => copyController.dispose());

  function copySnippet(repository: string, snippet: string) {
    void copyController.copy(repository, snippet);
  }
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
        {@const status = projectStatus(project)}
        <li class="space-y-3 px-5 py-4">
          <div class="flex flex-wrap items-center justify-between gap-4">
            <div class="min-w-0 space-y-1.5">
              <div class="flex flex-wrap items-center gap-2">
                <a
                  href={`/projects/${project.slug}`}
                  class="font-mono text-sm font-semibold text-zinc-100 underline-offset-2
                         hover:text-amber-300 hover:underline"
                >
                  {project.slug}
                </a>
                <span
                  class={`inline-flex items-center rounded border px-2 py-0.5 font-mono text-[11px]
                          font-medium ${status.tone}`}
                >
                  {status.label}
                </span>
                {#if project.mode === "shadow"}
                  <span
                    title={SHADOW_MODE_HINT}
                    class="inline-flex items-center rounded border border-violet-500/40
                           bg-violet-500/10 px-2 py-0.5 font-mono text-[11px] font-medium
                           text-violet-300"
                  >
                    Shadow
                  </span>
                {/if}
                <a
                  href={`/projects/${project.slug}/fuzzing`}
                  class="inline-flex items-center rounded border border-zinc-700 bg-zinc-900 px-2
                         py-0.5 font-mono text-[11px] font-medium text-fg-secondary
                         transition-colors hover:border-amber-400/50 hover:text-amber-300"
                >
                  Fuzzing
                </a>
              </div>
              <div class="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-fg-secondary">
                <a
                  href={`https://github.com/${project.repository}`}
                  class="inline-flex min-h-7 items-center py-1 font-mono text-fg-secondary
                         hover:text-fg-primary"
                  rel="noreferrer"
                  target="_blank">{project.repository}</a
                >
                <span aria-hidden="true" class="text-fg-muted">·</span>
                <span>{project.visibility}</span>
                {#if project.managedInGit}
                  <span aria-hidden="true" class="text-fg-muted">·</span>
                  <span>managed in git</span>
                {/if}
                {#if project.trustedAuthors.length > 0}
                  <span aria-hidden="true" class="text-fg-muted">·</span>
                  <span class="font-mono text-fg-muted">
                    trusted: {project.trustedAuthors.join(", ")}
                  </span>
                {/if}
                {#if project.labels.length > 0}
                  <span aria-hidden="true" class="text-fg-muted">·</span>
                  <span class="font-mono text-fg-muted">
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
              {#if status.kind === "app_access_needed"}
                <p class="text-xs text-rose-300">
                  Install the GitHub App on
                  <code class="font-mono text-rose-200">{project.repository}</code>
                  {#if project.githubRepoId === null}
                    (repository ID unresolved)
                  {/if}
                  to run builds.
                </p>
              {:else if status.kind === "no_linux_checks"}
                <p class="text-xs text-amber-300/90">
                  Last run found no <code class="font-mono text-amber-200">checks.x86_64-linux</code
                  >
                  in the root flake.
                </p>
              {/if}
            </div>

            <form
              method="POST"
              action="?/run"
              use:enhance={submit({ action: "run", projectId: project.id })}
            >
              <input type="hidden" name="projectId" value={project.id} />
              <fieldset class="flex min-w-0 flex-wrap items-end gap-2 border-0 p-0">
                <legend class="sr-only">Run {project.slug}</legend>
                <FormField
                  for={`run-branch-${project.id}`}
                  label="Branch"
                  density="sm"
                  labelStyle="compact"
                  class="w-32"
                >
                  <TextInput
                    id={`run-branch-${project.id}`}
                    name="branch"
                    defaultValue={form?.action === "run" && form.projectId === project.id
                      ? (form.values?.branch ?? (project.defaultBranch || "main"))
                      : project.defaultBranch || "main"}
                    required
                    size="sm"
                    mono
                  />
                </FormField>
                <FormField
                  for={`run-sha-${project.id}`}
                  label="Commit (optional)"
                  density="sm"
                  labelStyle="compact"
                  class="w-44"
                >
                  <TextInput
                    id={`run-sha-${project.id}`}
                    name="sha"
                    defaultValue={form?.action === "run" && form.projectId === project.id
                      ? (form.values?.sha ?? "")
                      : ""}
                    placeholder="Latest on branch"
                    pattern={"[0-9a-fA-F]{40}"}
                    size="sm"
                    mono
                  />
                </FormField>
                <button
                  type="submit"
                  disabled={pending !== null || !project.enabled || !project.appVisible}
                  aria-label={queuingProject === project.id
                    ? `Queuing… ${project.slug}`
                    : `Run now for ${project.slug}`}
                  class="rounded bg-amber-400 px-3.5 py-1.5 text-xs font-semibold text-zinc-950
                         transition-colors hover:bg-amber-300 disabled:cursor-not-allowed
                         disabled:opacity-50"
                >
                  {queuingProject === project.id ? "Queuing…" : "Run now"}
                </button>
              </fieldset>
            </form>
          </div>
          {#if form?.action === "run" && form.projectId === project.id && form.problem}
            <AlertBanner tone="error" class="px-3.5 py-2.5 text-xs">{form.problem}</AlertBanner>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}

  <div class="space-y-3">
    <div>
      <h2 id="undeclared-repositories" class="text-lg font-semibold tracking-tight text-zinc-100">
        Undeclared repositories
      </h2>
      <p class="mt-1 text-xs text-zinc-400">
        Repositories the GitHub App can see that are not yet in
        <code class="font-mono text-zinc-300">projects.toml</code>. Config stays in git. Paste an
        entry into the
        <code class="font-mono text-zinc-300">projects.toml</code>
        repository to onboard it, or use the local form below.
      </p>
    </div>

    {#await data.undeclaredState}
      <p role="status" class="text-xs text-fg-muted">Loading undeclared repositories…</p>
      <noscript>
        <a href="?discovery=wait#undeclared-repositories" class="text-sm text-fg-primary underline">
          View undeclared repositories
        </a>
      </noscript>
    {:then undeclaredState}
      {#if undeclaredState.kind === "error"}
        <p
          role="alert"
          class="rounded border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs
                 text-amber-200"
        >
          Could not list repositories visible to the GitHub App: {undeclaredState.problem}
        </p>
      {:else if undeclaredState.kind === "not_configured"}
        <p class="text-xs text-fg-muted">
          GitHub App is not configured; undeclared repository discovery is inactive.
        </p>
      {:else if undeclaredState.repos.length === 0}
        <p class="text-xs text-fg-muted">
          Every repository visible to the GitHub App is already declared.
        </p>
      {:else}
        <ul class="divide-y divide-zinc-800 rounded-lg border border-zinc-800 bg-zinc-900/40">
          {#each undeclaredState.repos as repo (repo.githubRepoId)}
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
                    aria-label={copyButtonAriaLabel(copyFeedback, repo.repository)}
                    onclick={() => copySnippet(repo.repository, repo.projectsTomlSnippet)}
                    class={`rounded border px-2.5 py-1 text-[11px] font-medium transition-colors
                            ${copyButtonTone(copyFeedback, repo.repository)}`}
                  >
                    {copyButtonLabel(copyFeedback, repo.repository)}
                  </button>
                </div>
              </div>
              <pre
                class="overflow-x-auto rounded border border-zinc-800 bg-zinc-950 px-3 py-2
                       font-mono text-xs text-zinc-200"><code>{repo.projectsTomlSnippet}</code
                ></pre>
            </li>
          {/each}
        </ul>
      {/if}
    {/await}
    <span class="sr-only" role="status" aria-live="polite" aria-atomic="true">
      {copyAnnouncement(copyFeedback)}
    </span>
  </div>

  <details
    bind:this={localFormDetails}
    bind:open={localFormOpen}
    class="rounded-lg border border-zinc-800 bg-zinc-900/30 px-5 py-4"
  >
    <summary class="cursor-pointer text-sm font-medium text-zinc-200"
      >Add or update a local project</summary
    >
    <p class="mt-3 text-xs text-zinc-400">
      Projects marked <span class="font-mono text-sky-300">managed in git</span> are read-only.
    </p>
    <form
      method="POST"
      action="?/upsert"
      class="mt-4 space-y-4"
      use:enhance={submit({ action: "upsert" })}
    >
      <div class="grid gap-3 sm:grid-cols-2">
        <FormField for="project-slug" label="Project slug" density="sm" labelStyle="compact">
          <TextInput
            id="project-slug"
            name="slug"
            required
            placeholder="my-service"
            bind:value={slugValue}
            size="sm"
            mono
          />
        </FormField>
        <FormField for="project-owner" label="GitHub owner" density="sm" labelStyle="compact">
          <TextInput
            id="project-owner"
            name="owner"
            required
            placeholder="lorenzolfm"
            bind:value={ownerValue}
            size="sm"
            mono
          />
        </FormField>
        <FormField for="project-repo" label="Repository name" density="sm" labelStyle="compact">
          <TextInput
            id="project-repo"
            name="repo"
            required
            placeholder="garimpo-docs"
            bind:value={repoValue}
            size="sm"
            mono
          />
        </FormField>
        <FormField
          for="project-default-branch"
          label="Default branch"
          density="sm"
          labelStyle="compact"
        >
          <TextInput
            id="project-default-branch"
            name="defaultBranch"
            required
            placeholder="main"
            bind:value={defaultBranchValue}
            size="sm"
            mono
          />
        </FormField>
        <label class="flex items-center gap-2 text-xs text-zinc-300 sm:col-span-2">
          <input
            type="checkbox"
            name="private"
            bind:checked={isPrivateValue}
            class="accent-amber-400"
          />
          Private repository
        </label>
      </div>

      <fieldset class="space-y-2">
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

      <p class="text-xs text-fg-muted">
        For new projects, enter the GitHub App installation ID under Advanced. Public repository IDs
        are looked up automatically. Enter private repository IDs manually. Saved with the trust
        policy "trusted authors only: the owner, no forks".
      </p>

      <details class="border-t border-zinc-800/80 pt-3" bind:open={advancedOpen}>
        <summary class="cursor-pointer text-xs font-medium text-zinc-400 hover:text-zinc-200">
          Advanced: enter repository and installation IDs manually
        </summary>
        <div class="mt-3 grid gap-3 sm:grid-cols-2">
          <FormField for="project-repo-id" label="Repository ID" density="sm" labelStyle="compact">
            <TextInput
              id="project-repo-id"
              name="repoId"
              inputmode="numeric"
              placeholder="e.g. 849201924"
              bind:value={repoIdValue}
              size="sm"
              mono
            />
          </FormField>
          <FormField
            for="project-installation-id"
            label="Installation ID"
            density="sm"
            labelStyle="compact"
          >
            <TextInput
              id="project-installation-id"
              name="installationId"
              inputmode="numeric"
              placeholder="e.g. 51209481"
              bind:value={installationIdValue}
              size="sm"
              mono
            />
          </FormField>
        </div>
      </details>

      {#if form?.action === "upsert" && form.problem}
        <AlertBanner tone="error" class="px-3.5 py-2.5 text-xs">{form.problem}</AlertBanner>
      {/if}

      <div>
        <button
          type="submit"
          disabled={pending !== null}
          class="rounded bg-amber-400 px-3.5 py-1.5 text-xs font-semibold text-zinc-950
                 transition-colors hover:bg-amber-300 disabled:cursor-not-allowed
                 disabled:opacity-50"
        >
          {pending?.action === "upsert" ? "Saving…" : "Save project"}
        </button>
      </div>
    </form>
  </details>
</section>
