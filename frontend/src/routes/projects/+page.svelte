<script lang="ts">
  import { enhance } from "$app/forms";
  import { tick } from "svelte";
  import {
    AlertBanner,
    Button,
    PageHeader,
    SectionHeading,
    StatusBadge,
    SurfaceCard,
    TextInput,
    type ButtonVariant,
    type StatusTone,
  } from "$lib/components/ui";
  import {
    INITIAL_COPY_FEEDBACK,
    copyAnnouncement,
    copyButtonAriaLabel,
    copyButtonLabel,
    createCopyController,
    projectStatus,
    type CopyFeedback,
    type ProjectStatusKind,
  } from "$lib/projects";
  import type { ActionData, PageData, SubmitFunction } from "./$types";

  let { data, form }: { data: PageData; form: ActionData } = $props();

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

  let upsertOpen = $derived(form?.action === "upsert" && Boolean(form.problem));
  let copyFeedback = $state<CopyFeedback>(INITIAL_COPY_FEEDBACK);
  let invisibleDeclared = $derived(
    data.projects.filter((project) => project.enabled && !project.appVisible),
  );

  const projectStatusTones: Record<ProjectStatusKind, StatusTone> = {
    disabled: "neutral",
    app_access_needed: "error",
    no_linux_checks: "warning",
    ready: "ok",
    unchecked: "neutral",
  };

  function copyButtonVariant(state: CopyFeedback, repository: string): ButtonVariant {
    if (state.kind === "copied" && state.repository === repository) {
      return "success";
    }
    if (state.kind === "failed" && state.repository === repository) {
      return "destructive";
    }
    return "secondary";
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
  const upsertValues = $derived(form?.action === "upsert" ? form.values : null);
  const showAdvanced = $derived(
    form?.action === "upsert" &&
      Boolean(
        form.advancedNeeded ||
        (form.values?.repoId && form.values.repoId.length > 0) ||
        (form.values?.installationId && form.values.installationId.length > 0),
      ),
  );
</script>

<div class="space-y-6">
  <PageHeader title="Projects">
    "Run now" queues
    <code
      class="rounded-control border border-border-default bg-surface-subtle px-1.5 py-0.5 font-mono
             text-xs text-fg-primary"
    >
      nix-eval
    </code>
    on a branch head (or a commit you paste) to evaluate flake checks and
    <code
      class="rounded-control border border-border-default bg-surface-subtle px-1.5 py-0.5 font-mono
             text-xs text-fg-primary"
    >
      ci.toml
    </code>
    steps across free workers.
  </PageHeader>

  {#if data.problem}
    <AlertBanner tone="error">Could not list projects: {data.problem}</AlertBanner>
  {/if}

  {#if invisibleDeclared.length > 0}
    <AlertBanner
      tone="error"
      title={`GitHub App cannot see ${
        invisibleDeclared.length === 1
          ? "1 declared repository"
          : `${invisibleDeclared.length} declared repositories`
      }`}
    >
      <p class="text-xs">
        Grant the GitHub App access to
        {#each invisibleDeclared as project, index (project.id)}
          {#if index > 0},
          {/if}<code class="font-mono text-fg-primary">{project.repository}</code>
        {/each}
        (or fix the repo name in <code class="font-mono text-fg-primary">projects.toml</code>) so
        garimpo can resolve its repository ID and run builds.
      </p>
    </AlertBanner>
  {/if}

  {#if form?.action === "run" && form.problem && !form.projectId}
    <AlertBanner tone="error">{form.problem}</AlertBanner>
  {/if}

  {#if data.projects.length === 0 && !data.problem}
    <SurfaceCard>
      <p class="text-sm text-fg-secondary">
        No projects yet. Declare repos in
        <code class="font-mono text-fg-primary">projects.toml</code>.
      </p>
    </SurfaceCard>
  {:else if data.projects.length > 0}
    <SurfaceCard as="section" padding="none" class="overflow-hidden">
      <ul class="divide-y divide-border-subtle">
        {#each data.projects as project (project.id)}
          {@const status = projectStatus(project)}
          <li class="space-y-3 px-6 py-5">
            <div class="flex flex-wrap items-center justify-between gap-4">
              <div class="min-w-0 space-y-1.5">
                <div class="flex flex-wrap items-center gap-2">
                  <a
                    href={`/projects/${project.slug}`}
                    class="font-mono text-sm font-semibold text-fg-primary underline-offset-2
                         transition-colors hover:text-accent hover:underline"
                  >
                    {project.slug}
                  </a>
                  <StatusBadge
                    tone={projectStatusTones[status.kind]}
                    label={status.label}
                    size="sm"
                    live={false}
                  />
                  {#if project.mode === "shadow"}
                    <StatusBadge tone="info" label="Shadow" size="sm" live={false} />
                  {/if}
                  <a
                    href={`/projects/${project.slug}/fuzzing`}
                    class="inline-flex items-center rounded-control border border-border-default
                         bg-surface-subtle px-2 py-0.5 font-mono text-[11px] font-medium
                         text-fg-secondary transition-colors hover:border-accent/50
                         hover:text-accent"
                  >
                    Fuzzing
                  </a>
                </div>
                <div class="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-fg-secondary">
                  <a
                    href={`https://github.com/${project.repository}`}
                    class="inline-flex min-h-7 items-center py-1 font-mono text-fg-secondary
                         transition-colors hover:text-fg-primary"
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
                {#if status.kind === "app_access_needed"}
                  <p class="text-xs text-status-error-text">
                    Install the GitHub App on
                    <code class="font-mono text-fg-primary">{project.repository}</code>
                    {#if project.githubRepoId === null}
                      (repository ID unresolved)
                    {/if}
                    to run builds.
                  </p>
                {:else if status.kind === "no_linux_checks"}
                  <p class="text-xs text-status-warning-text">
                    Last run found no
                    <code class="font-mono text-fg-primary">checks.x86_64-linux</code>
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
                  <TextInput
                    id={`run-branch-${project.id}`}
                    name="branch"
                    label="Branch"
                    defaultValue={form?.action === "run" && form.projectId === project.id
                      ? (form.values?.branch ?? "main")
                      : "main"}
                    required
                    size="sm"
                    mono
                    class="w-32"
                  />
                  <TextInput
                    id={`run-sha-${project.id}`}
                    name="sha"
                    label="Commit (optional)"
                    defaultValue={form?.action === "run" && form.projectId === project.id
                      ? (form.values?.sha ?? "")
                      : ""}
                    placeholder="Latest on branch"
                    pattern={"[0-9a-fA-F]{40}"}
                    size="sm"
                    mono
                    class="w-44"
                  />
                  <Button
                    type="submit"
                    variant="primary"
                    size="sm"
                    disabled={pending !== null || !project.enabled || !project.appVisible}
                    aria-label={queuingProject === project.id
                      ? `Queuing… ${project.slug}`
                      : `Run now for ${project.slug}`}
                  >
                    {queuingProject === project.id ? "Queuing…" : "Run now"}
                  </Button>
                </fieldset>
              </form>
            </div>
            {#if form?.action === "run" && form.projectId === project.id && form.problem}
              <AlertBanner tone="error" class="px-3.5 py-2.5 text-xs">{form.problem}</AlertBanner>
            {/if}
          </li>
        {/each}
      </ul>
    </SurfaceCard>
  {/if}

  <div class="space-y-3">
    <div>
      <SectionHeading id="undeclared-repositories" title="Undeclared repositories" />
      <p class="mt-1 text-xs text-fg-secondary">
        Repositories the GitHub App can see that are not yet in
        <code class="font-mono text-fg-primary">projects.toml</code>. Config stays in git. Paste an
        entry into the
        <code class="font-mono text-fg-primary">projects.toml</code>
        repository to onboard it.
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
        <AlertBanner tone="warning" role="alert" class="py-2 text-xs">
          Could not list repositories visible to the GitHub App: {undeclaredState.problem}
        </AlertBanner>
      {:else if undeclaredState.kind === "not_configured"}
        <p class="text-xs text-fg-muted">
          GitHub App is not configured; undeclared repository discovery is inactive.
        </p>
      {:else if undeclaredState.repos.length === 0}
        <p class="text-xs text-fg-muted">
          Every repository visible to the GitHub App is already declared.
        </p>
      {:else}
        <SurfaceCard as="section" padding="none" class="overflow-hidden">
          <ul class="divide-y divide-border-subtle">
            {#each undeclaredState.repos as repo (repo.githubRepoId)}
              <li class="space-y-2.5 px-6 py-4">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="flex flex-wrap items-center gap-2">
                    <a
                      href={`https://github.com/${repo.repository}`}
                      class="font-mono text-sm font-medium text-fg-primary transition-colors
                             hover:text-accent"
                      rel="noreferrer"
                      target="_blank">{repo.repository}</a
                    >
                    <StatusBadge tone="neutral" label={repo.visibility} size="sm" live={false} />
                    {#if repo.archived}
                      <StatusBadge tone="neutral" label="archived" size="sm" live={false} />
                    {/if}
                  </div>
                  <Button
                    type="button"
                    variant={copyButtonVariant(copyFeedback, repo.repository)}
                    size="sm"
                    aria-label={copyButtonAriaLabel(copyFeedback, repo.repository)}
                    onclick={() => copySnippet(repo.repository, repo.projectsTomlSnippet)}
                  >
                    {copyButtonLabel(copyFeedback, repo.repository)}
                  </Button>
                </div>
                <pre
                  class="overflow-x-auto rounded-control border border-border-subtle bg-canvas px-3
                         py-2 font-mono text-xs text-fg-primary"><code
                    >{repo.projectsTomlSnippet}</code
                  ></pre>
              </li>
            {/each}
          </ul>
        </SurfaceCard>
      {/if}
    {/await}
    <span class="sr-only" role="status" aria-live="polite" aria-atomic="true">
      {copyAnnouncement(copyFeedback)}
    </span>
  </div>

  <SurfaceCard as="section" padding="sm">
    <details bind:open={upsertOpen}>
      <summary class="cursor-pointer text-sm font-medium text-fg-primary">
        Add or update a local project
      </summary>
      <p class="mt-3 text-xs text-fg-secondary">
        Projects marked
        <span class="font-mono text-status-info-text">managed in git</span> are read-only.
      </p>
      <form
        method="POST"
        action="?/upsert"
        class="mt-4 space-y-4"
        use:enhance={submit({ action: "upsert" })}
      >
        <div class="grid gap-3 sm:grid-cols-2">
          <TextInput
            id="project-slug"
            name="slug"
            label="Project slug"
            required
            placeholder="my-service"
            value={upsertValues?.slug ?? ""}
            size="sm"
            mono
          />
          <TextInput
            id="project-owner"
            name="owner"
            label="GitHub owner"
            required
            placeholder="lorenzolfm"
            value={upsertValues?.owner ?? ""}
            size="sm"
            mono
          />
          <TextInput
            id="project-repo"
            name="repo"
            label="Repository name"
            required
            placeholder="garimpo-docs"
            value={upsertValues?.repo ?? ""}
            size="sm"
            mono
          />
          <label class="flex items-center gap-2 self-end pb-1.5 text-xs text-fg-secondary">
            <input
              type="checkbox"
              name="private"
              checked={upsertValues?.isPrivate ?? false}
              class="accent-accent"
            />
            Private repository
          </label>
        </div>

        <p class="text-xs text-fg-muted">
          For new projects, enter the GitHub App installation ID under Advanced. Public repository
          IDs are looked up automatically. Enter private repository IDs manually. Saved with the
          trust policy "trusted authors only: the owner, no forks".
        </p>

        <details class="border-t border-border-subtle pt-3" open={showAdvanced}>
          <summary
            class="cursor-pointer text-xs font-medium text-fg-secondary hover:text-fg-primary"
          >
            Advanced: enter repository and installation IDs manually
          </summary>
          <div class="mt-3 grid gap-3 sm:grid-cols-2">
            <TextInput
              id="project-repo-id"
              name="repoId"
              label="Repository ID"
              inputmode="numeric"
              placeholder="e.g. 849201924"
              value={upsertValues?.repoId ?? ""}
              size="sm"
              mono
            />
            <TextInput
              id="project-installation-id"
              name="installationId"
              label="Installation ID"
              inputmode="numeric"
              placeholder="e.g. 51209481"
              value={upsertValues?.installationId ?? ""}
              size="sm"
              mono
            />
          </div>
        </details>

        {#if form?.action === "upsert" && form.problem}
          <AlertBanner tone="error" class="px-3.5 py-2.5 text-xs">{form.problem}</AlertBanner>
        {/if}

        <div>
          <Button type="submit" variant="primary" size="sm" disabled={pending !== null}>
            {pending?.action === "upsert" ? "Saving…" : "Save project"}
          </Button>
        </div>
      </form>
    </details>
  </SurfaceCard>
</div>
