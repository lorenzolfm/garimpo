<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { page } from "$app/state";
  import { AlertBanner, StatusBadge } from "$lib/components/ui";
  import type { LayoutProps } from "./$types";

  let { data, children }: LayoutProps = $props();

  const routeId = $derived(page.route.id);
  const slug = $derived(data.project.slug);
  const unackedCount = $derived(data.fuzzing.unacknowledgedCrashes.length);
  const isOverview = $derived(routeId === "/projects/[slug]");
  const isFuzzing = $derived(
    routeId === "/projects/[slug]/fuzzing" || routeId === "/projects/[slug]/crashes/[artifactId]",
  );
</script>

<div class="space-y-6">
  <div class="space-y-3">
    <a
      href="/projects"
      class="-ml-2 inline-flex min-h-9 items-center gap-1.5 rounded-control px-2 text-xs font-medium
             text-fg-secondary transition-colors hover:bg-surface-elevated hover:text-fg-primary"
    >
      ← Projects
    </a>

    <div class="flex flex-wrap items-start justify-between gap-4">
      <div class="space-y-1">
        <div class="flex flex-wrap items-center gap-2.5">
          <h1 class="font-mono text-2xl font-semibold tracking-tight text-fg-primary">
            {slug}
          </h1>
          <StatusBadge
            tone={data.project.enabled ? "ok" : "neutral"}
            label={data.project.enabled ? "Enabled" : "Disabled"}
            size="sm"
            live={false}
          />
          {#if data.project.mode === "shadow"}
            <StatusBadge tone="info" label="Shadow" size="sm" live={false} />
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

      <div class="flex flex-wrap items-center gap-2 text-xs">
        <a
          href={`/runs?project=${encodeURIComponent(slug)}`}
          class="inline-flex min-h-9 items-center rounded border border-border-strong
                 bg-surface-elevated px-3 font-medium text-fg-secondary transition-colors
                 hover:border-fg-muted hover:text-fg-primary"
        >
          Runs
        </a>
        <a
          href="/schedule"
          class="inline-flex min-h-9 items-center rounded border border-border-strong
                 bg-surface-elevated px-3 font-medium text-fg-secondary transition-colors
                 hover:border-fg-muted hover:text-fg-primary"
        >
          Schedule
        </a>
        <a
          href={`/insights?project=${encodeURIComponent(slug)}`}
          class="inline-flex min-h-9 items-center rounded border border-border-strong
                 bg-surface-elevated px-3 font-medium text-fg-secondary transition-colors
                 hover:border-fg-muted hover:text-fg-primary"
        >
          Insights
        </a>
      </div>
    </div>

    <nav
      aria-label={`${slug} sections`}
      class="flex flex-wrap items-center gap-1 border-b border-border-subtle"
    >
      <a
        href={`/projects/${slug}`}
        aria-current={isOverview ? "page" : undefined}
        class="relative inline-flex min-h-10 items-center px-3.5 text-sm font-medium
               text-fg-secondary transition-colors hover:text-fg-primary
               aria-[current=page]:text-fg-primary
               aria-[current=page]:after:absolute aria-[current=page]:after:inset-x-0
               aria-[current=page]:after:bottom-0 aria-[current=page]:after:h-0.5
               aria-[current=page]:after:bg-accent"
      >
        Overview
      </a>
      <a
        href={`/projects/${slug}/fuzzing`}
        aria-current={isFuzzing ? "page" : undefined}
        class="relative inline-flex min-h-10 items-center gap-2 px-3.5 text-sm font-medium
               text-fg-secondary transition-colors hover:text-fg-primary
               aria-[current=page]:text-fg-primary
               aria-[current=page]:after:absolute aria-[current=page]:after:inset-x-0
               aria-[current=page]:after:bottom-0 aria-[current=page]:after:h-0.5
               aria-[current=page]:after:bg-accent"
      >
        <span>Fuzzing</span>
        {#if unackedCount > 0}
          <StatusBadge tone="error" label={String(unackedCount)} size="sm" live={false} />
        {/if}
      </a>
      <a
        href={`/projects/${slug}/mutants`}
        aria-current={routeId === "/projects/[slug]/mutants" ? "page" : undefined}
        class="relative inline-flex min-h-10 items-center px-3.5 text-sm font-medium
               text-fg-secondary transition-colors hover:text-fg-primary
               aria-[current=page]:text-fg-primary
               aria-[current=page]:after:absolute aria-[current=page]:after:inset-x-0
               aria-[current=page]:after:bottom-0 aria-[current=page]:after:h-0.5
               aria-[current=page]:after:bg-accent"
      >
        Mutants
      </a>
      <a
        href={`/projects/${slug}/observability`}
        aria-current={routeId === "/projects/[slug]/observability" ? "page" : undefined}
        class="relative inline-flex min-h-10 items-center px-3.5 text-sm font-medium
               text-fg-secondary transition-colors hover:text-fg-primary
               aria-[current=page]:text-fg-primary
               aria-[current=page]:after:absolute aria-[current=page]:after:inset-x-0
               aria-[current=page]:after:bottom-0 aria-[current=page]:after:h-0.5
               aria-[current=page]:after:bg-accent"
      >
        Observability
      </a>
      <a
        href={`/projects/${slug}/notifications`}
        aria-current={routeId === "/projects/[slug]/notifications" ? "page" : undefined}
        class="relative inline-flex min-h-10 items-center px-3.5 text-sm font-medium
               text-fg-secondary transition-colors hover:text-fg-primary
               aria-[current=page]:text-fg-primary
               aria-[current=page]:after:absolute aria-[current=page]:after:inset-x-0
               aria-[current=page]:after:bottom-0 aria-[current=page]:after:h-0.5
               aria-[current=page]:after:bg-accent"
      >
        Notifications
      </a>
      <a
        href={`/projects/${slug}/secrets`}
        aria-current={routeId === "/projects/[slug]/secrets" ? "page" : undefined}
        class="relative inline-flex min-h-10 items-center px-3.5 text-sm font-medium
               text-fg-secondary transition-colors hover:text-fg-primary
               aria-[current=page]:text-fg-primary
               aria-[current=page]:after:absolute aria-[current=page]:after:inset-x-0
               aria-[current=page]:after:bottom-0 aria-[current=page]:after:h-0.5
               aria-[current=page]:after:bg-accent"
      >
        Secrets
      </a>
      <a
        href={`/projects/${slug}/webhooks`}
        aria-current={routeId === "/projects/[slug]/webhooks" ? "page" : undefined}
        class="relative inline-flex min-h-10 items-center px-3.5 text-sm font-medium
               text-fg-secondary transition-colors hover:text-fg-primary
               aria-[current=page]:text-fg-primary
               aria-[current=page]:after:absolute aria-[current=page]:after:inset-x-0
               aria-[current=page]:after:bottom-0 aria-[current=page]:after:h-0.5
               aria-[current=page]:after:bg-accent"
      >
        Webhooks
      </a>
    </nav>
  </div>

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
