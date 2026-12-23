<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance } from "$app/forms";
  import { invalidate } from "$app/navigation";
  import { tick, untrack } from "svelte";
  import DispatchRunModal, {
    type DispatchRunProject,
  } from "$lib/components/DispatchRunModal.svelte";
  import {
    AlertBanner,
    Button,
    LiveRefreshControl,
    PageHeader,
    SectionHeading,
    SegmentedToggle,
    StatusBadge,
    SurfaceCard,
    TextInput,
  } from "$lib/components/ui";
  import { runStateLabel } from "$lib/labels";
  import {
    GITHUB_APP_SETTINGS_URL,
    INITIAL_COPY_FEEDBACK,
    STARTER_CI_TEMPLATES,
    copyAnnouncement,
    copyButtonAriaLabel,
    copyButtonLabel,
    copyButtonVariant,
    createCopyController,
    formatConfigSyncErrorPreview,
    hasConfigSyncError,
    normalizeDefaultBranch,
    projectStatus,
    starterCiCopyKey,
    starterCiTemplate,
    starterInitCommandCopyKey,
    type CopyFeedback,
    type StarterCiTemplateId,
  } from "$lib/projects";
  import { shortSha, stateTone } from "$lib/runs";
  import type { ActionData, PageData, SubmitFunction } from "./$types";

  const REFRESH_MS = 5_000;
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

  type ResolvedUndeclaredState = Awaited<PageData["undeclaredState"]>;

  let paused = $state(false);
  let refreshing = false;
  let settledUndeclared = $state<ResolvedUndeclaredState | null>(null);
  let undeclaredEpoch = 0;
  let copyFeedback = $state<CopyFeedback>(INITIAL_COPY_FEEDBACK);
  let starterTemplateId = $state<StarterCiTemplateId>("nix");
  let starterCiOpen = $state(false);
  let starterCiDetails = $state<HTMLDetailsElement | undefined>(undefined);
  const activeStarterTemplate = $derived(starterCiTemplate(starterTemplateId));
  const starterTemplateOptions = STARTER_CI_TEMPLATES.map((template) => ({
    value: template.id,
    label: template.label,
  }));
  let localFormOpen = $state(
    initialUpsert !== null || untrack(() => form?.action === "upsert" && Boolean(form.problem)),
  );
  type DispatchModalState = {
    project: DispatchRunProject;
    branch: string;
    sha: string;
    inputs: Record<string, string> | null;
  };
  let dispatchModal = $state<DispatchModalState | null>(null);
  const pollingPausedByForm = $derived(localFormOpen || dispatchModal !== null || pending !== null);
  let advancedOpen = $state(initialAdvanced);
  let localFormDetails = $state<HTMLDetailsElement | undefined>(undefined);
  let slugValue = $state(initialUpsert?.slug ?? "");
  let ownerValue = $state(initialUpsert?.owner ?? "");
  let repoValue = $state(initialUpsert?.repo ?? "");
  let repoIdValue = $state(initialUpsert?.repoId ?? "");
  let installationIdValue = $state(initialUpsert?.installationId ?? "");
  let defaultBranchValue = $state(initialUpsert?.defaultBranch ?? "main");
  let isPrivateValue = $state(initialUpsert?.isPrivate ?? false);
  let createOnly = $state(initialUpsert?.createOnly ?? false);
  let modeValue = $state<"gate" | "shadow">(initialUpsert?.mode ?? "gate");
  let invisibleDeclared = $derived(
    data.projects.filter((project) => project.enabled && !project.appVisible),
  );
  const SYNC_ERROR_LINKS_MAX = 5;
  let syncFailedProjects = $derived(
    data.projects.filter(
      (project) => project.enabled && hasConfigSyncError(project.configSyncError),
    ),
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
        createOnly = form.values.createOnly;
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
    createOnly = true;
    modeValue = "gate";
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
      console.error("Copying snippet failed:", caught);
    },
  });

  $effect(() => () => copyController.dispose());

  $effect(() => {
    const incoming = data.undeclaredState;
    const epoch = ++undeclaredEpoch;
    void Promise.resolve(incoming).then(
      (resolved) => {
        if (epoch === undeclaredEpoch) {
          settledUndeclared = resolved;
        }
      },
      (caught) => {
        if (epoch === undeclaredEpoch) {
          console.error("Refreshing undeclared repositories failed:", caught);
        }
      },
    );
  });

  async function refresh() {
    if (refreshing || pollingPausedByForm) {
      return;
    }
    refreshing = true;
    try {
      await invalidate("garimpo:projects");
    } catch (caught) {
      console.error("Refreshing projects failed:", caught);
    } finally {
      refreshing = false;
    }
  }

  function togglePause() {
    if (pollingPausedByForm) {
      return;
    }
    paused = !paused;
    if (!paused) {
      void refresh();
    }
  }

  $effect(() => {
    if (paused || pollingPausedByForm) {
      return;
    }
    const timer = setInterval(() => {
      void refresh();
    }, REFRESH_MS);
    return () => clearInterval(timer);
  });

  function openDispatchModal(project: DispatchRunProject, formEl: HTMLFormElement) {
    const formData = new FormData(formEl);
    const branch = String(formData.get("branch") ?? project.defaultBranch).trim();
    const sha = String(formData.get("sha") ?? "").trim();
    dispatchModal = {
      project,
      branch: branch.length > 0 ? branch : project.defaultBranch,
      sha,
      inputs: null,
    };
  }

  function closeDispatchModal() {
    dispatchModal = null;
  }

  $effect(() => {
    if (form?.action === "run" && form.projectId && form.problem) {
      const target = data.projects.find((candidate) => candidate.id === form.projectId);
      if (target && (target.dispatchInputs ?? []).length > 0) {
        dispatchModal = {
          project: target,
          branch: form.values?.branch ?? target.defaultBranch,
          sha: form.values?.sha ?? "",
          inputs: form.values?.inputs ?? null,
        };
      }
    }
  });

  function copySnippet(repository: string, snippet: string) {
    void copyController.copy(repository, snippet);
  }

  function openStarterCiConfig() {
    if (starterTemplateId === "nix") {
      starterTemplateId = "minimal";
    }
    starterCiOpen = true;
    queueMicrotask(() => {
      starterCiDetails?.scrollIntoView({ behavior: "smooth", block: "nearest" });
    });
  }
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
    {#snippet status()}
      <LiveRefreshControl
        paused={paused || pollingPausedByForm}
        disabled={pollingPausedByForm}
        onToggle={togglePause}
        onRefresh={pollingPausedByForm ? undefined : () => void refresh()}
      />
    {/snippet}
  </PageHeader>

  {#if data.problem}
    <AlertBanner tone="error">Could not list projects: {data.problem}</AlertBanner>
  {/if}

  {#if !data.problem && data.runsProblem}
    <AlertBanner tone="warning">
      Could not load default-branch run status: {data.runsProblem}
    </AlertBanner>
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
        <a
          href={GITHUB_APP_SETTINGS_URL}
          rel="noreferrer"
          target="_blank"
          class="ml-1 font-medium text-fg-primary underline underline-offset-2 transition-colors
                 hover:text-accent"
        >
          Open GitHub App settings
        </a>
      </p>
    </AlertBanner>
  {/if}

  {#if syncFailedProjects.length > 0}
    <AlertBanner
      tone="error"
      title={`garimpo.toml sync failed for ${
        syncFailedProjects.length === 1 ? "1 project" : `${syncFailedProjects.length} projects`
      }`}
    >
      <p class="text-xs">
        CI schedules, fuzzing, mutation, and observability settings may be stale until fixed.
        {#each syncFailedProjects.slice(0, SYNC_ERROR_LINKS_MAX) as project (project.id)}
          <a
            href={`/projects/${project.slug}`}
            class="ml-1 font-medium text-fg-primary underline underline-offset-2 transition-colors
                   hover:text-accent"
          >
            Inspect {project.slug}
          </a>
        {/each}
        {#if syncFailedProjects.length > SYNC_ERROR_LINKS_MAX}
          and {syncFailedProjects.length - SYNC_ERROR_LINKS_MAX} more below.
        {/if}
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
    <SurfaceCard as="section" padding="none" class="wrap-anywhere">
      <ul class="divide-y divide-border-subtle">
        {#each data.projects as project (project.id)}
          {@const status = projectStatus(project)}
          {@const defaultBranch = normalizeDefaultBranch(project.defaultBranch ?? "")}
          {@const defaultBranchRun = project.defaultBranchRun ?? null}
          {@const syncErrorPreview = project.enabled
            ? formatConfigSyncErrorPreview(project.configSyncError)
            : null}
          {@const hasDispatchInputs = (project.dispatchInputs ?? []).length > 0}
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
                  <StatusBadge tone={status.tone} label={status.label} size="sm" live={false} />
                  {#if defaultBranchRun}
                    {@const runLabel = runStateLabel(defaultBranchRun.state)}
                    {@const runAriaLabel =
                      `Latest ${defaultBranch} run #${defaultBranchRun.id}: ` + runLabel}
                    <a
                      href={`/runs/${defaultBranchRun.id}`}
                      aria-label={runAriaLabel}
                      class="inline-flex flex-wrap items-center gap-1.5 rounded-control text-xs
                             text-fg-secondary transition-colors hover:text-accent"
                    >
                      <StatusBadge
                        tone={stateTone(defaultBranchRun.state)}
                        label={`${defaultBranch}: ${runLabel}`}
                        size="sm"
                        live={false}
                      />
                      <span class="font-mono text-fg-secondary">
                        {shortSha(defaultBranchRun.headSha)}
                      </span>
                      {#if defaultBranchRun.createdAt}
                        <span aria-hidden="true" class="text-fg-muted">·</span>
                        <span class="font-mono text-fg-muted">
                          <Timestamp iso={defaultBranchRun.createdAt} />
                        </span>
                      {/if}
                    </a>
                  {/if}
                  {#if project.mode === "shadow"}
                    <span title={SHADOW_MODE_HINT} class="inline-flex">
                      <StatusBadge tone="info" label="Shadow" size="sm" live={false} />
                    </span>
                  {/if}
                  {#if project.holdBotPullRequests}
                    <span
                      title="Bot pull requests are held until an operator releases them manually."
                      class="inline-flex"
                    >
                      <StatusBadge tone="warning" label="Bot PRs held" size="sm" live={false} />
                    </span>
                  {/if}
                  {#if project.heldRunCount > 0}
                    {@const heldLabel =
                      project.heldRunCount === 1
                        ? "1 held run"
                        : `${project.heldRunCount} held runs`}
                    <a
                      href={`/runs?project=${encodeURIComponent(project.slug)}&state=held`}
                      class="inline-flex rounded-full transition-opacity hover:opacity-85"
                    >
                      <StatusBadge tone="warning" label={heldLabel} size="sm" live={false} />
                    </a>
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
                {#if project.mode === "shadow"}
                  <p
                    class="inline-block rounded-control border border-status-info-border
                           bg-status-info-bg px-2.5 py-1 text-[11px] text-status-info-text"
                  >
                    Shadow mode: posts neutral GitHub checks immediately and yields worker priority
                    to gating projects.
                  </p>
                {/if}
                {#if status.kind === "app_access_needed"}
                  <p class="text-xs text-status-error-text">
                    Install the GitHub App on
                    <code class="font-mono text-fg-primary">{project.repository}</code>
                    {#if project.githubRepoId === null}
                      (repository ID unresolved)
                    {/if}
                    to run builds.
                    <a
                      href={GITHUB_APP_SETTINGS_URL}
                      rel="noreferrer"
                      target="_blank"
                      class="ml-1 font-medium text-fg-primary underline underline-offset-2
                             transition-colors hover:text-accent"
                    >
                      GitHub App settings
                    </a>
                  </p>
                {:else if status.kind === "no_linux_checks"}
                  <p class="text-xs text-status-warning-text">
                    Last run found no
                    <code class="font-mono text-fg-primary">checks.x86_64-linux</code>
                    in the root flake.
                    <a
                      href="#starter-ci-config"
                      onclick={openStarterCiConfig}
                      class="ml-1 font-medium text-fg-primary underline underline-offset-2
                             transition-colors hover:text-accent"
                    >
                      Add a starter ci.toml
                    </a>
                  </p>
                {/if}
                {#if syncErrorPreview}
                  <div class="flex min-w-0 items-baseline gap-2 text-xs">
                    <p
                      title={project.configSyncError ?? undefined}
                      class="min-w-0 truncate font-mono text-status-error-text"
                    >
                      {syncErrorPreview}
                    </p>
                    <a
                      href={`/projects/${project.slug}`}
                      class="shrink-0 font-medium text-fg-primary underline underline-offset-2
                             transition-colors hover:text-accent"
                    >
                      View details
                    </a>
                  </div>
                {/if}
              </div>

              {#if hasDispatchInputs}
                <form
                  onsubmit={(event) => {
                    event.preventDefault();
                    openDispatchModal(project, event.currentTarget);
                  }}
                >
                  <fieldset class="flex min-w-0 flex-wrap items-end gap-2 border-0 p-0">
                    <legend class="sr-only">Run {project.slug}</legend>
                    <TextInput
                      id={`run-branch-${project.id}`}
                      name="branch"
                      label="Branch"
                      defaultValue={form?.action === "run" && form.projectId === project.id
                        ? (form.values?.branch ?? defaultBranch)
                        : defaultBranch}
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
                      aria-label={`Configure inputs and run ${project.slug}`}
                    >
                      Run now
                    </Button>
                  </fieldset>
                </form>
              {:else}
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
                        ? (form.values?.branch ?? defaultBranch)
                        : defaultBranch}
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
              {/if}
            </div>
            {#if !hasDispatchInputs}
              {#if form?.action === "run" && form.projectId === project.id && form.problem}
                <AlertBanner tone="error" class="px-3.5 py-2.5 text-xs">{form.problem}</AlertBanner>
              {/if}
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
        repository to onboard it via GitOps.
      </p>
    </div>
    <div class="grid gap-3 lg:grid-cols-2">
      <SurfaceCard as="div" padding="sm">
        <p class="font-mono text-[11px] font-semibold uppercase tracking-wider text-fg-secondary">
          GitOps onboarding checklist
        </p>
        <ol class="mt-2 list-decimal space-y-1 pl-5 text-xs text-fg-secondary">
          <li>
            Grant repository access in
            <a
              href={GITHUB_APP_SETTINGS_URL}
              rel="noreferrer"
              target="_blank"
              class="font-medium text-fg-primary underline underline-offset-2 transition-colors
                     hover:text-accent"
            >
              GitHub App settings
            </a>.
          </li>
          <li>
            Copy a <code class="font-mono text-fg-primary">[[projects]]</code> TOML block below into
            <code class="font-mono text-fg-primary">projects.toml</code>.
          </li>
          <li>Merge the pull request and wait for Argo CD to sync the ConfigMap.</li>
          <li>
            Confirm the project reloads above with
            <span class="font-mono text-fg-primary">managed in git</span> on the 5s live refresh.
          </li>
        </ol>
      </SurfaceCard>

      <SurfaceCard as="div" padding="sm">
        <details id="starter-ci-config" bind:this={starterCiDetails} bind:open={starterCiOpen}>
          <summary
            class="cursor-pointer font-mono text-[11px] font-semibold uppercase tracking-wider
                   text-fg-secondary"
          >
            Starter ci.toml snippet
            <span class="ml-1.5 font-normal normal-case tracking-normal text-fg-muted">
              (or run garimpo-worker init)
            </span>
          </summary>
          <div class="mt-3 space-y-3">
            <SegmentedToggle
              id="starter-ci-preset"
              label="Template preset"
              options={starterTemplateOptions}
              bind:value={starterTemplateId}
            />
            <p class="text-xs text-fg-secondary">{activeStarterTemplate.summary}</p>
            <div class="flex flex-wrap items-center justify-between gap-2">
              <code
                class="overflow-x-auto rounded-control border border-border-subtle bg-canvas px-2.5
                       py-1 font-mono text-xs text-fg-primary"
              >
                {activeStarterTemplate.initCommand}
              </code>
              <Button
                type="button"
                variant={copyButtonVariant(
                  copyFeedback,
                  starterInitCommandCopyKey(activeStarterTemplate.id),
                  "secondary",
                )}
                size="sm"
                aria-label={copyButtonAriaLabel(
                  copyFeedback,
                  starterInitCommandCopyKey(activeStarterTemplate.id),
                  `garimpo-worker init command for ${activeStarterTemplate.label}`,
                )}
                onclick={() =>
                  copySnippet(
                    starterInitCommandCopyKey(activeStarterTemplate.id),
                    activeStarterTemplate.initCommand,
                  )}
              >
                {copyButtonLabel(
                  copyFeedback,
                  starterInitCommandCopyKey(activeStarterTemplate.id),
                  "Copy command",
                )}
              </Button>
            </div>
            <div class="space-y-1.5">
              <div class="flex items-center justify-between gap-2">
                <span class="font-mono text-[11px] text-fg-muted">ci.toml</span>
                <Button
                  type="button"
                  variant={copyButtonVariant(
                    copyFeedback,
                    starterCiCopyKey(activeStarterTemplate.id),
                    "primary",
                  )}
                  size="sm"
                  aria-label={copyButtonAriaLabel(
                    copyFeedback,
                    starterCiCopyKey(activeStarterTemplate.id),
                    `starter ci.toml for ${activeStarterTemplate.label}`,
                  )}
                  onclick={() =>
                    copySnippet(
                      starterCiCopyKey(activeStarterTemplate.id),
                      activeStarterTemplate.ciToml,
                    )}
                >
                  {copyButtonLabel(
                    copyFeedback,
                    starterCiCopyKey(activeStarterTemplate.id),
                    "Copy ci.toml",
                  )}
                </Button>
              </div>
              <pre
                class="overflow-x-auto rounded-control border border-border-subtle bg-canvas px-3
                       py-2 font-mono text-xs text-fg-primary"><code
                  >{activeStarterTemplate.ciToml}</code
                ></pre>
            </div>
          </div>
        </details>
      </SurfaceCard>
    </div>

    {#snippet undeclaredContent(undeclaredState: ResolvedUndeclaredState)}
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
        <SurfaceCard as="section" padding="none" class="wrap-anywhere">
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
                  <div class="flex flex-wrap items-center gap-2">
                    <Button
                      type="button"
                      variant={copyButtonVariant(copyFeedback, repo.repository, "primary")}
                      size="sm"
                      aria-label={copyButtonAriaLabel(copyFeedback, repo.repository)}
                      onclick={() => copySnippet(repo.repository, repo.projectsTomlSnippet)}
                    >
                      {copyButtonLabel(copyFeedback, repo.repository)}
                    </Button>
                    <span aria-hidden="true" class="h-4 w-px bg-border-default"></span>
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      disabled={pending !== null}
                      aria-label={`Use ${repo.repository} in local form`}
                      onclick={() => prefillLocalForm(repo)}
                    >
                      Use in local form
                    </Button>
                  </div>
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
    {/snippet}

    {#if settledUndeclared !== null}
      {@render undeclaredContent(settledUndeclared)}
    {:else}
      {#await data.undeclaredState}
        <p role="status" class="text-xs text-fg-muted">Loading undeclared repositories…</p>
        <noscript>
          <a
            href="?discovery=wait#undeclared-repositories"
            class="text-sm text-fg-primary underline"
          >
            View undeclared repositories
          </a>
        </noscript>
      {:then undeclaredState}
        {@render undeclaredContent(undeclaredState)}
      {/await}
    {/if}
    <span class="sr-only" role="status" aria-live="polite" aria-atomic="true">
      {copyAnnouncement(copyFeedback)}
    </span>
  </div>

  <SurfaceCard as="section" padding="sm">
    <details bind:this={localFormDetails} bind:open={localFormOpen}>
      <summary class="cursor-pointer text-sm font-medium text-fg-primary">
        Add or update a local project
        <span class="ml-1.5 font-mono text-xs font-normal text-fg-muted">
          (local development / non-GitOps only)
        </span>
      </summary>
      <div
        class="mt-3 rounded-control border border-status-warning-border bg-status-warning-bg
               px-3 py-2 text-xs text-status-warning-text"
      >
        For local development or non-GitOps environments only. Records saved here write directly to
        the local database and bypass
        <code class="font-mono text-fg-primary">projects.toml</code>. Projects marked
        <span class="font-mono text-status-info-text">managed in git</span> are read-only.
      </div>
      <form
        method="POST"
        action="?/upsert"
        class="mt-4 space-y-4"
        use:enhance={submit({ action: "upsert" })}
      >
        {#if createOnly}
          <input type="hidden" name="createOnly" value="on" />
          <p class="text-xs text-fg-secondary">
            Creating a new project. Choose an unused slug.
            <a class="underline" href="/projects" data-sveltekit-reload>Clear form</a>
          </p>
        {/if}
        <div class="grid gap-3 sm:grid-cols-2">
          <TextInput
            id="project-slug"
            name="slug"
            label="Project slug"
            required
            placeholder="my-service"
            bind:value={slugValue}
            size="sm"
            mono
          />
          <TextInput
            id="project-owner"
            name="owner"
            label="GitHub owner"
            required
            placeholder="lorenzolfm"
            bind:value={ownerValue}
            size="sm"
            mono
          />
          <TextInput
            id="project-repo"
            name="repo"
            label="Repository name"
            required
            placeholder="garimpo-docs"
            bind:value={repoValue}
            size="sm"
            mono
          />
          <TextInput
            id="project-default-branch"
            name="defaultBranch"
            label="Default branch"
            required
            placeholder="main"
            bind:value={defaultBranchValue}
            size="sm"
            mono
          />
          <label class="flex items-center gap-2 text-xs text-fg-secondary sm:col-span-2">
            <input
              type="checkbox"
              name="private"
              bind:checked={isPrivateValue}
              class="accent-accent"
            />
            Private repository
          </label>
        </div>

        <fieldset class="space-y-2">
          <legend class="text-xs text-fg-secondary">Mode</legend>
          <div class="grid gap-3 sm:grid-cols-2">
            <label
              class={`cursor-pointer rounded-card border p-3 transition-colors
                      focus-within:outline-2 focus-within:outline-accent ${
                        modeValue === "gate"
                          ? "border-accent/70 bg-accent/10"
                          : "border-border-subtle bg-canvas hover:border-border-default " +
                            "hover:bg-surface-subtle"
                      }`}
            >
              <input type="radio" name="mode" value="gate" bind:group={modeValue} class="sr-only" />
              <span
                class={`block font-mono text-xs font-semibold ${
                  modeValue === "gate" ? "text-accent" : "text-fg-primary"
                }`}
              >
                Gate (default)
              </span>
              <span class="mt-1 block text-xs text-fg-secondary">
                Blocks PR checks and gets priority worker leases.
              </span>
            </label>
            <label
              class={`cursor-pointer rounded-card border p-3 transition-colors
                      focus-within:outline-2 focus-within:outline-accent ${
                        modeValue === "shadow"
                          ? "border-status-info-border bg-status-info-bg"
                          : "border-border-subtle bg-canvas hover:border-border-default " +
                            "hover:bg-surface-subtle"
                      }`}
            >
              <input
                type="radio"
                name="mode"
                value="shadow"
                bind:group={modeValue}
                class="sr-only"
              />
              <span
                class={`block font-mono text-xs font-semibold ${
                  modeValue === "shadow" ? "text-status-info-text" : "text-fg-primary"
                }`}
              >
                Shadow
              </span>
              <span class="mt-1 block text-xs text-fg-secondary">
                Posts neutral checks immediately and yields worker priority.
              </span>
            </label>
          </div>
        </fieldset>

        <p class="text-xs text-fg-muted">
          For new projects, enter the GitHub App installation ID under Advanced. Public repository
          IDs are looked up automatically. Enter private repository IDs manually. Saved with the
          trust policy "trusted authors only: the owner, no forks".
        </p>

        <details class="border-t border-border-subtle pt-3" bind:open={advancedOpen}>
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
              bind:value={repoIdValue}
              size="sm"
              mono
            />
            <TextInput
              id="project-installation-id"
              name="installationId"
              label="Installation ID"
              inputmode="numeric"
              placeholder="e.g. 51209481"
              bind:value={installationIdValue}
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

<DispatchRunModal
  open={dispatchModal !== null}
  project={dispatchModal?.project ?? null}
  initialBranch={dispatchModal?.branch ?? ""}
  initialSha={dispatchModal?.sha ?? ""}
  initialInputs={dispatchModal?.inputs ?? null}
  errorMessage={form?.action === "run" &&
  dispatchModal !== null &&
  form.projectId === dispatchModal.project.id
    ? (form.problem ?? null)
    : null}
  submitting={dispatchModal !== null && queuingProject === dispatchModal.project.id}
  onSubmitStart={() => {
    if (pending !== null || dispatchModal === null) {
      return false;
    }
    pending = { action: "run", projectId: dispatchModal.project.id };
    return true;
  }}
  onSubmitEnd={() => {
    pending = null;
  }}
  onClose={closeDispatchModal}
/>
