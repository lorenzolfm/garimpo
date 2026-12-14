<script lang="ts">
  import { enhance } from "$app/forms";
  import {
    AlertBanner,
    Button,
    PageHeader,
    StatusBadge,
    SurfaceCard,
    TextInput,
  } from "$lib/components/ui";
  import type { ActionData, PageData } from "./$types";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let pending = $state<string | null>(null);
</script>

<div class="space-y-6">
  <PageHeader title="Projects">
    "Run now" queues
    <code
      class="rounded-control border border-border-default bg-surface-subtle px-1.5 py-0.5 font-mono
             text-xs text-fg-primary"
    >
      nix flake check -L
    </code>
    on a branch head (or a commit you paste) for the next free worker.
  </PageHeader>

  {#if data.problem}
    <AlertBanner tone="error">Could not list projects: {data.problem}</AlertBanner>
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
          <li class="flex flex-wrap items-center justify-between gap-4 px-6 py-5">
            <div class="min-w-0 space-y-1.5">
              <div class="flex flex-wrap items-center gap-2">
                <span class="font-mono text-sm font-semibold text-fg-primary">{project.slug}</span>
                <StatusBadge tone="neutral" label={project.visibility} size="sm" live={false} />
                {#if project.managedInGit}
                  <StatusBadge tone="info" label="managed in git" size="sm" live={false} />
                {/if}
                {#if !project.appInstalled}
                  <StatusBadge tone="warning" label="App not installed" size="sm" live={false} />
                {/if}
                {#if !project.enabled}
                  <StatusBadge tone="neutral" label="disabled" size="sm" live={false} />
                {/if}
              </div>
              <div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-fg-secondary">
                <a
                  href={`https://github.com/${project.repository}`}
                  class="font-mono text-fg-secondary transition-colors hover:text-fg-primary"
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
              {#if !project.appInstalled}
                <p class="text-xs text-status-warning-text">
                  Install the GitHub App on
                  <code class="font-mono text-fg-primary">{project.repository}</code>
                  to run builds.
                </p>
              {/if}
              {#if project.managedInGit}
                <p class="text-[11px] text-fg-muted">
                  Read-only; edit
                  <code class="font-mono text-fg-secondary">projects.toml</code> in git.
                </p>
              {/if}
              {#if form?.action === "run" && form.projectId === project.id && form.problem}
                <AlertBanner tone="error" class="mt-2 py-2 text-xs">{form.problem}</AlertBanner>
              {/if}
            </div>

            <form
              method="POST"
              action="?/run"
              class="flex flex-wrap items-end gap-2"
              use:enhance={() => {
                pending = project.id;
                return async ({ update }) => {
                  await update();
                  pending = null;
                };
              }}
            >
              <input type="hidden" name="projectId" value={project.id} />
              <TextInput
                id={`branch-${project.id}`}
                name="branch"
                label="branch"
                value="main"
                required
                size="sm"
                mono
                class="w-32"
              />
              <TextInput
                id={`sha-${project.id}`}
                name="sha"
                label="commit (optional)"
                placeholder="branch head"
                pattern={"[0-9a-fA-F]{40}"}
                size="sm"
                mono
                class="w-44"
              />
              <Button
                type="submit"
                variant="primary"
                size="sm"
                disabled={pending !== null || !project.enabled || !project.appInstalled}
              >
                {pending === project.id ? "Queuing…" : "Run now"}
              </Button>
            </form>
          </li>
        {/each}
      </ul>
    </SurfaceCard>
  {/if}

  <SurfaceCard as="section" padding="sm">
    <details>
      <summary class="cursor-pointer text-sm font-medium text-fg-primary">
        Add or update a local project
      </summary>
      <p class="mt-3 text-xs text-fg-secondary">
        Projects marked
        <span class="font-mono text-status-info-text">managed in git</span> are read-only.
      </p>
      <form method="POST" action="?/upsert" class="mt-4 grid gap-3 sm:grid-cols-2">
        <TextInput
          id="project-slug"
          name="slug"
          label="slug"
          required
          placeholder="garimpo"
          value={form?.action === "upsert" ? (form.values?.slug ?? "") : ""}
          size="sm"
          mono
        />
        <TextInput
          id="project-owner"
          name="owner"
          label="GitHub owner"
          required
          placeholder="lorenzolfm"
          value={form?.action === "upsert" ? (form.values?.owner ?? "") : ""}
          size="sm"
          mono
        />
        <TextInput
          id="project-repo"
          name="repo"
          label="GitHub repository"
          required
          placeholder="ci"
          value={form?.action === "upsert" ? (form.values?.repo ?? "") : ""}
          size="sm"
          mono
        />
        <TextInput
          id="project-repoId"
          name="repoId"
          required
          inputmode="numeric"
          value={form?.action === "upsert" ? (form.values?.repoId ?? "") : ""}
          size="sm"
          mono
        >
          {#snippet labelContent()}
            repository id (<code class="font-mono">gh api repos/OWNER/REPO -q .id</code>)
          {/snippet}
        </TextInput>
        <TextInput
          id="project-installationId"
          name="installationId"
          label="GitHub App installation id"
          required
          inputmode="numeric"
          value={form?.action === "upsert" ? (form.values?.installationId ?? "") : ""}
          size="sm"
          mono
        />
        <label class="flex items-center gap-2 self-end pb-1.5 text-xs text-fg-secondary">
          <input type="checkbox" name="private" class="accent-accent" />
          private repository
        </label>
        <p class="text-xs text-fg-muted sm:col-span-2">
          Saved with the trust policy "trusted authors only: the owner, no forks".
        </p>
        {#if form?.action === "upsert" && form.problem}
          <div class="sm:col-span-2">
            <AlertBanner tone="error" class="py-2 text-xs">{form.problem}</AlertBanner>
          </div>
        {/if}
        <div class="sm:col-span-2">
          <Button type="submit" variant="secondary" size="sm">Save project</Button>
        </div>
      </form>
    </details>
  </SurfaceCard>
</div>
