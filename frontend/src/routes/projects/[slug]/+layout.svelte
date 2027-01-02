<script lang="ts">
  import DispatchRunModal, {
    type DispatchRunProject,
  } from "$lib/components/DispatchRunModal.svelte";
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { page } from "$app/state";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import { kindHref } from "$lib/inbox";
  import {
    GITHUB_APP_SETTINGS_URL,
    normalizeDefaultBranch,
    projectHeaderStatus,
  } from "$lib/projects";
  import {
    isProjectTabActive,
    PROJECT_TABS,
    projectTabHref,
    resolveTabScrollBehavior,
    scrollToProjectTab,
  } from "$lib/project-tabs";
  import { horizontalScrollFades, NO_SCROLL_FADES } from "$lib/scroll-fades";
  import type { LayoutProps } from "./$types";

  let { data, children }: LayoutProps = $props();

  const routeId = $derived(page.route.id);
  const slug = $derived(data.project.slug);
  const unackedCount = $derived(data.unacknowledgedCrashCount);
  const defaultBranch = $derived(normalizeDefaultBranch(data.project.defaultBranch));
  const headerStatus = $derived(projectHeaderStatus(data.project));
  const dispatchProject = $derived<DispatchRunProject>({
    id: data.project.id,
    slug,
    repository: data.project.repository,
    defaultBranch,
  });

  let tabRail = $state<HTMLDivElement | undefined>(undefined);
  let scrollFades = $state.raw(NO_SCROLL_FADES);
  let hasScrolledInitialTab = false;
  let dispatchModalOpen = $state(false);
  let dispatchSubmitting = $state(false);

  $effect(() => {
    void slug;
    dispatchModalOpen = false;
    dispatchSubmitting = false;
  });

  function updateScrollFades() {
    if (!tabRail) {
      scrollFades = NO_SCROLL_FADES;
      return;
    }
    scrollFades = horizontalScrollFades(tabRail);
  }

  $effect(() => {
    const rail = tabRail;
    void slug;
    void unackedCount;
    if (!rail) {
      return;
    }

    updateScrollFades();

    if (typeof ResizeObserver !== "undefined") {
      const observer = new ResizeObserver(() => {
        updateScrollFades();
      });
      observer.observe(rail);
      return () => {
        observer.disconnect();
      };
    }

    window.addEventListener("resize", updateScrollFades);
    return () => {
      window.removeEventListener("resize", updateScrollFades);
    };
  });

  $effect(() => {
    const rail = tabRail;
    void routeId;
    void slug;
    if (!rail) {
      return;
    }

    const activeTab = rail.querySelector<HTMLElement>('[aria-current="page"]');
    if (activeTab) {
      const prefersReducedMotion =
        typeof window !== "undefined" &&
        typeof window.matchMedia === "function" &&
        window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      const behavior = resolveTabScrollBehavior(prefersReducedMotion, !hasScrolledInitialTab);
      hasScrolledInitialTab = true;
      scrollToProjectTab(rail, activeTab, behavior);
    }
    updateScrollFades();
  });
  const tabLinkClass = [
    "relative inline-flex min-h-11 sm:min-h-10 shrink-0 snap-start items-center rounded-sm px-3.5",
    "text-sm font-medium whitespace-nowrap text-fg-secondary transition-colors",
    "hover:text-fg-primary focus-visible:-outline-offset-2",
    "aria-[current=page]:text-fg-primary",
    "aria-[current=page]:after:absolute aria-[current=page]:after:inset-x-0",
    "aria-[current=page]:after:bottom-0 aria-[current=page]:after:h-0.5",
    "aria-[current=page]:after:bg-fg-primary",
  ];
</script>

<div class="space-y-6">
  <div class="space-y-3">
    <a
      href="/projects"
      class="-ml-2 inline-flex min-h-11 sm:min-h-9 items-center gap-1.5 rounded-control px-2
             text-xs font-medium text-fg-secondary transition-colors hover:bg-surface-elevated
             hover:text-fg-primary"
    >
      ← Projects
    </a>

    <div class="flex flex-wrap items-start justify-between gap-4">
      <div class="space-y-1">
        <div class="flex flex-wrap items-center gap-2.5">
          <h1 class="font-mono text-2xl font-semibold tracking-tight text-fg-primary">
            {slug}
          </h1>
          <StatusBadge tone={headerStatus.tone} label={headerStatus.label} size="sm" live={false} />
          {#if data.project.mode === "shadow"}
            <StatusBadge tone="info" label="Shadow" size="sm" live={false} />
          {/if}
          {#if data.project.holdBotPullRequests}
            <StatusBadge tone="warning" label="Bot PRs held" size="sm" live={false} />
          {/if}
        </div>
        <p class="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-fg-secondary">
          <a
            href={`https://github.com/${data.project.repository}`}
            rel="noreferrer"
            target="_blank"
            class="font-mono hover:text-fg-primary hover:underline"
          >
            {data.project.repository}
          </a>
          <span aria-hidden="true" class="text-fg-muted">·</span>
          <span>{data.project.visibility}</span>
          <span aria-hidden="true" class="text-fg-muted">·</span>
          <span class="font-mono">default: {data.project.defaultBranch}</span>
        </p>
      </div>

      <div class="flex w-full flex-col gap-1.5 sm:w-auto sm:items-end">
        <div class="grid w-full grid-cols-2 gap-2 sm:flex sm:w-auto sm:flex-wrap sm:items-center">
          <Button
            type="button"
            variant="primary"
            size="sm"
            disabled={dispatchSubmitting || !headerStatus.canDispatch}
            aria-haspopup="dialog"
            aria-label={`Run now for ${slug}`}
            aria-describedby={headerStatus.dispatchBlockedReason !== null
              ? "project-dispatch-blocked-reason"
              : undefined}
            onclick={() => {
              if (dispatchSubmitting || !headerStatus.canDispatch) {
                return;
              }
              dispatchModalOpen = true;
            }}
          >
            Run now
          </Button>
          <Button href={`/runs?project=${encodeURIComponent(slug)}`} variant="secondary" size="sm">
            Runs
          </Button>
          <Button
            href={`/schedule?project=${encodeURIComponent(slug)}&book=0`}
            variant="secondary"
            size="sm"
          >
            Schedule
          </Button>
          <Button href={kindHref(null, slug)} variant="secondary" size="sm">Inbox</Button>
        </div>
        {#if headerStatus.dispatchBlockedReason !== null}
          <p id="project-dispatch-blocked-reason" class="text-xs text-fg-secondary sm:text-right">
            {headerStatus.dispatchBlockedReason}
          </p>
        {/if}
      </div>
    </div>

    <nav aria-label={`${slug} sections`} class="relative border-b border-border-subtle">
      <div
        bind:this={tabRail}
        onscroll={updateScrollFades}
        class="relative no-scrollbar flex flex-nowrap items-center gap-1 overflow-x-auto
               overscroll-x-contain whitespace-nowrap snap-x snap-proximity scroll-px-10"
      >
        {#each PROJECT_TABS as tab (tab.id)}
          {@const active = isProjectTabActive(tab.id, routeId)}
          {#if tab.id === "fuzzing"}
            <a
              href={projectTabHref(slug, tab)}
              aria-current={active ? "page" : undefined}
              class={[...tabLinkClass, "gap-2"]}
            >
              <span>{tab.label}</span>
              {#if unackedCount > 0}
                <StatusBadge tone="error" label={String(unackedCount)} size="sm" live={false} />
                <span class="sr-only">
                  {unackedCount === 1 ? "unacknowledged fuzz crash" : "unacknowledged fuzz crashes"}
                </span>
              {/if}
            </a>
          {:else}
            <a
              href={projectTabHref(slug, tab)}
              aria-current={active ? "page" : undefined}
              class={tabLinkClass}
            >
              {tab.label}
            </a>
          {/if}
        {/each}
      </div>

      <div
        aria-hidden="true"
        data-scroll-fade="start"
        data-visible={scrollFades.showStartFade ? "true" : "false"}
        class={[
          "pointer-events-none absolute inset-y-0 left-0 w-8 bg-linear-to-r from-canvas",
          "to-transparent transition-opacity duration-150",
          scrollFades.showStartFade ? "opacity-100" : "opacity-0",
        ]}
      ></div>
      <div
        aria-hidden="true"
        data-scroll-fade="end"
        data-visible={scrollFades.showEndFade ? "true" : "false"}
        class={[
          "pointer-events-none absolute inset-y-0 right-0 w-8 bg-linear-to-l from-canvas",
          "to-transparent transition-opacity duration-150",
          scrollFades.showEndFade ? "opacity-100" : "opacity-0",
        ]}
      ></div>
    </nav>
  </div>

  {#if headerStatus.kind === "app_access_needed"}
    <AlertBanner tone="error" title="GitHub App access needed">
      {#snippet action()}
        <Button
          href={GITHUB_APP_SETTINGS_URL}
          rel="noreferrer"
          target="_blank"
          variant="secondary"
          size="sm"
        >
          Open GitHub App settings<span class="sr-only">{" (opens in new tab)"}</span>
        </Button>
      {/snippet}
      <p class="text-xs">
        Manual dispatch and builds require GitHub App access for
        <code class="font-mono text-fg-primary">{data.project.repository}</code>.
      </p>
    </AlertBanner>
  {/if}

  {#if data.project.configSyncError}
    <AlertBanner tone="error" title="garimpo.toml sync failed">
      <p class="font-mono text-xs break-words whitespace-pre-wrap">
        {data.project.configSyncError}
      </p>
      {#if data.project.configSyncErrorAt}
        <p class="mt-1 text-xs text-fg-secondary">
          Last failed <Timestamp iso={data.project.configSyncErrorAt} />
        </p>
      {/if}
    </AlertBanner>
  {/if}

  {@render children()}
</div>

<DispatchRunModal
  open={dispatchModalOpen}
  project={dispatchProject}
  initialBranch={defaultBranch}
  initialSha=""
  action={`/projects/${encodeURIComponent(slug)}?/run`}
  submitting={dispatchSubmitting}
  onSubmitStart={() => {
    if (dispatchSubmitting || !headerStatus.canDispatch) {
      return false;
    }
    dispatchSubmitting = true;
    return true;
  }}
  onSubmitEnd={() => {
    dispatchSubmitting = false;
  }}
  onClose={() => {
    dispatchModalOpen = false;
  }}
/>
