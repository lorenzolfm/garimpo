<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance } from "$app/forms";
  import { invalidate } from "$app/navigation";
  import { untrack } from "svelte";
  import DispatchRunModal, {
    type DispatchRunProject,
  } from "$lib/components/DispatchRunModal.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CheckboxInput from "$lib/components/ui/CheckboxInput.svelte";
  import ChoiceInput from "$lib/components/ui/ChoiceInput.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import LiveRefreshControl from "$lib/components/ui/LiveRefreshControl.svelte";
  import PageHeader from "$lib/components/ui/PageHeader.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import SegmentedToggle from "$lib/components/ui/SegmentedToggle.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import { runStateLabel } from "$lib/labels";
  import {
    GITHUB_APP_SETTINGS_URL,
    STARTER_CI_TEMPLATES,
    formatConfigSyncErrorPreview,
    hasConfigSyncError,
    normalizeDefaultBranch,
    projectStatus,
    starterCiTemplate,
    type StarterCiTemplateId,
  } from "$lib/projects";
  import { createLivePoll } from "$lib/live-poll.svelte";
  import { heldRunCountLabel, shortSha, stateTone } from "$lib/runs";
  import type { ActionData, PageData, SubmitFunction } from "./$types";

  const REFRESH_MS = 5_000;
  const SHADOW_MODE_HINT =
    "Shadow mode: posts neutral GitHub checks immediately and yields worker priority to gating " +
    "projects.";
  const BOT_PRS_HELD_HINT = "Bot pull requests are held until an operator releases them manually.";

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

  let settledUndeclared = $state<ResolvedUndeclaredState | null>(null);
  let undeclaredEpoch = 0;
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
    problem: string | null;
  };

  function dispatchModalFromForm(): DispatchModalState | null {
    if (form?.action !== "run" || !form.projectId || !form.problem) {
      return null;
    }
    const target = data.projects.find((candidate) => candidate.id === form.projectId);
    if (!target) {
      return null;
    }
    return {
      project: target,
      branch: form.values?.branch ?? target.defaultBranch,
      sha: form.values?.sha ?? "",
      inputs: form.values?.inputs ?? null,
      problem: form.problem,
    };
  }

  let dispatchModal = $state<DispatchModalState | null>(untrack(() => dispatchModalFromForm()));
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

  const poll = createLivePoll({
    intervalMs: REFRESH_MS,
    refresh: async () => {
      await invalidate("garimpo:projects");
    },
    errorMessage: "Refreshing projects failed:",
    enabled: () => !pollingPausedByForm,
  });

  function openDispatchModal(project: DispatchRunProject) {
    dispatchModal = {
      project,
      branch: project.defaultBranch,
      sha: "",
      inputs: null,
      problem: null,
    };
  }

  function closeDispatchModal() {
    dispatchModal = null;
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

{#snippet disclosureChevron()}
  <svg
    class="h-4 w-4 shrink-0 text-fg-secondary transition-transform group-open:rotate-180"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.75"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <path d="M6 9l6 6 6-6" />
  </svg>
{/snippet}

<div class="space-y-6">
  <PageHeader title="Projects">
    "Run…" opens manual dispatch to queue
    <code
      class="rounded-control border border-border-default bg-surface-subtle px-1.5 py-0.5 font-mono
             text-xs text-fg-primary"
    >
      nix-eval
    </code>
    on a branch head (or a commit you paste), with any
    <code
      class="rounded-control border border-border-default bg-surface-subtle px-1.5 py-0.5 font-mono
             text-xs text-fg-primary"
    >
      ci.toml
    </code>
    inputs for that branch, across free workers.
    {#snippet status()}
      <LiveRefreshControl
        paused={poll.effectivePaused}
        disabled={pollingPausedByForm}
        status={poll.status}
        refreshing={poll.refreshing}
        onToggle={poll.togglePause}
        onRefresh={pollingPausedByForm ? undefined : () => void poll.refresh()}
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

  {#if !data.problem && data.heldRunsProblem}
    <AlertBanner tone="warning">Could not count held runs: {data.heldRunsProblem}</AlertBanner>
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
                 hover:decoration-2"
        >
          Open GitHub App settings<span class="sr-only">{" (opens in new tab)"}</span>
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
                   hover:decoration-2"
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
          {@const fullSyncError = project.enabled ? (project.configSyncError?.trim() ?? "") : ""}
          {@const hasTruncatedSyncError =
            syncErrorPreview !== null &&
            fullSyncError.length > 0 &&
            fullSyncError.replace(/\s+/g, " ") !== syncErrorPreview}
          <li class="space-y-3 px-6 py-5">
            <div class="flex flex-wrap items-center justify-between gap-4">
              <div class="min-w-0 space-y-1.5">
                <div class="flex flex-wrap items-center gap-2">
                  <a
                    href={`/projects/${project.slug}`}
                    class="inline-flex min-h-11 sm:min-h-9 items-center font-mono text-sm
                           font-semibold text-fg-primary underline-offset-2 transition-colors
                           hover:underline"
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
                             text-fg-secondary transition-colors hover:text-fg-primary"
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
                    <StatusBadge tone="info" label="Shadow" size="sm" live={false} />
                  {/if}
                  {#if project.holdBotPullRequests}
                    <StatusBadge tone="warning" label="Bot PRs held" size="sm" live={false} />
                  {/if}
                  {#if project.heldRuns && project.heldRuns.count > 0}
                    {@const heldCount = heldRunCountLabel(project.heldRuns)}
                    {@const heldLabel = `${heldCount} held ${heldCount === "1" ? "run" : "runs"}`}
                    <a
                      href={`/runs?project=${encodeURIComponent(project.slug)}&state=held`}
                      class="inline-flex rounded-full transition-opacity hover:opacity-85"
                    >
                      <StatusBadge tone="warning" label={heldLabel} size="sm" live={false} />
                    </a>
                  {/if}
                </div>
                <div class="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-fg-secondary">
                  <a
                    href={`https://github.com/${project.repository}`}
                    class="inline-flex min-h-11 sm:min-h-9 items-center py-1 font-mono
                           text-fg-secondary transition-colors hover:text-fg-primary"
                    rel="noreferrer"
                    target="_blank"
                  >
                    {project.repository}<span class="sr-only">{" (opens in new tab)"}</span>
                  </a>
                  <span aria-hidden="true" class="text-fg-muted">·</span>
                  <span>{project.visibility}</span>
                  {#if project.managedInGit}
                    <span aria-hidden="true" class="text-fg-muted">·</span>
                    <span>managed in git</span>
                  {/if}
                </div>
                {#if project.mode === "shadow" || project.holdBotPullRequests}
                  <div class="space-y-1 text-xs text-fg-secondary">
                    {#if project.mode === "shadow"}
                      <p>{SHADOW_MODE_HINT}</p>
                    {/if}
                    {#if project.holdBotPullRequests}
                      <p>{BOT_PRS_HELD_HINT}</p>
                    {/if}
                  </div>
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
                             transition-colors hover:decoration-2"
                    >
                      GitHub App settings<span class="sr-only">{" (opens in new tab)"}</span>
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
                             transition-colors hover:decoration-2"
                    >
                      Add a starter ci.toml
                    </a>
                  </p>
                {/if}
                {#if syncErrorPreview}
                  <div class="space-y-1.5 text-xs">
                    <div class="flex min-w-0 items-baseline gap-2">
                      <p class="min-w-0 truncate font-mono text-status-error-text">
                        {syncErrorPreview}
                      </p>
                      <a
                        href={`/projects/${project.slug}`}
                        class="shrink-0 font-medium text-fg-primary underline underline-offset-2
                               transition-colors hover:decoration-2"
                      >
                        View details
                      </a>
                    </div>
                    {#if hasTruncatedSyncError}
                      <details class="group">
                        <summary
                          class="flex min-h-11 sm:min-h-9 cursor-pointer list-none items-center
                                 justify-between gap-2 font-medium text-fg-secondary
                                 transition-colors hover:text-fg-primary
                                 [&::-webkit-details-marker]:hidden"
                        >
                          <span>Show full sync error</span>
                          {@render disclosureChevron()}
                        </summary>
                        <pre
                          class="mt-1.5 overflow-x-auto whitespace-pre-wrap break-words
                                 rounded-control border border-status-error-border
                                 bg-status-error-bg px-3 py-2 font-mono text-xs
                                 text-status-error-text">{fullSyncError}</pre>
                      </details>
                    {/if}
                  </div>
                {/if}
              </div>

              <div class="shrink-0">
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  disabled={pending !== null || !project.enabled || !project.appVisible}
                  aria-haspopup="dialog"
                  aria-label={`Run ${project.slug}`}
                  onclick={() => openDispatchModal(project)}
                >
                  Run…
                </Button>
              </div>
            </div>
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
                     hover:decoration-2"
            >
              GitHub App settings<span class="sr-only">{" (opens in new tab)"}</span>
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
        <details
          id="starter-ci-config"
          class="group"
          bind:this={starterCiDetails}
          bind:open={starterCiOpen}
        >
          <summary
            class="flex min-h-11 sm:min-h-9 cursor-pointer list-none items-center justify-between
                   gap-2 font-mono text-[11px] font-semibold uppercase tracking-wider
                   text-fg-secondary [&::-webkit-details-marker]:hidden"
          >
            <span>
              Starter ci.toml snippet
              <span class="ml-1.5 font-normal normal-case tracking-normal text-fg-muted">
                (or run garimpo-worker init)
              </span>
            </span>
            {@render disclosureChevron()}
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
              <CopyButton
                value={activeStarterTemplate.initCommand}
                variant="secondary"
                size="sm"
                label="Copy command"
                ariaLabels={{
                  idle: `Copy garimpo-worker init command for ${activeStarterTemplate.label}`,
                  copied: "Copied garimpo-worker init command for " + activeStarterTemplate.label,
                  failed:
                    "Copy failed for garimpo-worker init command for " +
                    activeStarterTemplate.label,
                }}
                statusMessage={`Copied garimpo-worker init command (${activeStarterTemplate.id}).`}
                errorMessage={"Unable to copy garimpo-worker init command " +
                  `(${activeStarterTemplate.id}).`}
              />
            </div>
            <div class="space-y-1.5">
              <div class="flex items-center justify-between gap-2">
                <span class="font-mono text-[11px] text-fg-muted">ci.toml</span>
                <CopyButton
                  value={activeStarterTemplate.ciToml}
                  variant="primary"
                  size="sm"
                  label="Copy ci.toml"
                  ariaLabels={{
                    idle: `Copy starter ci.toml for ${activeStarterTemplate.label}`,
                    copied: `Copied starter ci.toml for ${activeStarterTemplate.label}`,
                    failed: "Copy failed for starter ci.toml for " + activeStarterTemplate.label,
                  }}
                  statusMessage={`Copied starter ci.toml (${activeStarterTemplate.id}).`}
                  errorMessage={`Unable to copy starter ci.toml (${activeStarterTemplate.id}).`}
                />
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
                      class="inline-flex min-h-11 sm:min-h-9 items-center font-mono text-sm
                             font-medium text-fg-primary underline-offset-2 hover:underline"
                      rel="noreferrer"
                      target="_blank"
                    >
                      {repo.repository}<span class="sr-only">{" (opens in new tab)"}</span>
                    </a>
                    <StatusBadge tone="neutral" label={repo.visibility} size="sm" live={false} />
                    {#if repo.archived}
                      <StatusBadge tone="neutral" label="archived" size="sm" live={false} />
                    {/if}
                  </div>
                  <div class="flex flex-wrap items-center gap-2">
                    <CopyButton
                      value={repo.projectsTomlSnippet}
                      variant="primary"
                      size="sm"
                      label="Copy TOML"
                      ariaLabels={{
                        idle: `Copy TOML snippet for ${repo.repository}`,
                        copied: `Copied TOML snippet for ${repo.repository}`,
                        failed: `Copy failed for ${repo.repository}`,
                      }}
                      statusMessage={`Copied projects.toml snippet for ${repo.repository}.`}
                      errorMessage={`Unable to copy projects.toml snippet for ${repo.repository}.`}
                    />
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
  </div>

  <SurfaceCard as="section" padding="sm">
    <details class="group" bind:this={localFormDetails} bind:open={localFormOpen}>
      <summary
        class="flex min-h-11 sm:min-h-9 cursor-pointer list-none items-center justify-between
               gap-2 text-sm font-medium text-fg-primary [&::-webkit-details-marker]:hidden"
      >
        <span>
          Add or update a local project
          <span class="ml-1.5 font-mono text-xs font-normal text-fg-muted">
            (local development / non-GitOps only)
          </span>
        </span>
        {@render disclosureChevron()}
      </summary>
      <AlertBanner tone="warning" class="mt-3 px-3 py-2 text-xs">
        For local development or non-GitOps environments only. Records saved here write directly to
        the local database and bypass
        <code class="font-mono text-fg-primary">projects.toml</code>. Projects marked
        <span class="font-mono text-status-info-text">managed in git</span> are read-only.
      </AlertBanner>
      <form
        method="POST"
        action="?/upsert"
        class="mt-4 space-y-4"
        use:enhance={submit({ action: "upsert" })}
      >
        {#if createOnly}
          <HiddenInput name="createOnly" value="on" />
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
          <CheckboxInput
            id="project-private"
            name="private"
            label="Private repository"
            description="Require manual repository ID lookup for private GitHub repositories."
            bind:checked={isPrivateValue}
            class="sm:col-span-2"
          />
        </div>

        <fieldset class="space-y-2">
          <legend class="text-xs text-fg-secondary">Mode</legend>
          <div class="grid gap-3 sm:grid-cols-2">
            <ChoiceInput
              layout="card"
              name="mode"
              value="gate"
              checked={modeValue === "gate"}
              onchange={() => (modeValue = "gate")}
            >
              <span class="block font-mono text-xs font-semibold text-fg-primary">
                Gate (default)
              </span>
              <span class="mt-1 block text-xs text-fg-secondary">
                Blocks PR checks and gets priority worker leases.
              </span>
            </ChoiceInput>
            <ChoiceInput
              layout="card"
              tone="info"
              name="mode"
              value="shadow"
              checked={modeValue === "shadow"}
              onchange={() => (modeValue = "shadow")}
            >
              <span
                class={[
                  "block font-mono text-xs font-semibold",
                  modeValue === "shadow" ? "text-status-info-text" : "text-fg-primary",
                ]}
              >
                Shadow
              </span>
              <span class="mt-1 block text-xs text-fg-secondary">
                Posts neutral checks immediately and yields worker priority.
              </span>
            </ChoiceInput>
          </div>
        </fieldset>

        <p class="text-xs text-fg-muted">
          For new projects, enter the GitHub App installation ID under Advanced. Public repository
          IDs are looked up automatically. Enter private repository IDs manually. Saved with the
          trust policy "trusted authors only: the owner, no forks".
        </p>

        <details class="group border-t border-border-subtle pt-3" bind:open={advancedOpen}>
          <summary
            class="flex min-h-11 sm:min-h-9 cursor-pointer list-none items-center justify-between
                   gap-2 text-xs font-medium text-fg-secondary hover:text-fg-primary
                   [&::-webkit-details-marker]:hidden"
          >
            <span>Advanced: enter repository and installation IDs manually</span>
            {@render disclosureChevron()}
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
  initialProblem={dispatchModal?.problem ?? null}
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
