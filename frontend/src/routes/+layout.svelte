<script lang="ts">
  import { page } from "$app/state";
  import { formatErrorPageTitle, formatPageTitle } from "$lib/page-title";
  import "../app.css";

  let { children } = $props();

  const onOverview = $derived(page.url.pathname === "/");
  const resolvedTitle = $derived(
    page.error ? formatErrorPageTitle(page.status) : formatPageTitle(page.data.pageTitle),
  );
</script>

<svelte:head>
  <title>{resolvedTitle}</title>
</svelte:head>

<div class="min-h-screen bg-zinc-950 text-zinc-100">
  <a
    href="#main-content"
    class="sr-only focus:not-sr-only focus:fixed focus:top-4 focus:left-4 focus:z-50
           focus:inline-flex focus:items-center focus:rounded-md focus:bg-amber-400
           focus:px-3.5 focus:py-2 focus:font-mono focus:text-xs focus:font-semibold
           focus:text-zinc-950 focus:shadow-lg focus:ring-2 focus:ring-zinc-950
           focus:outline-2 focus:outline-offset-2 focus:outline-zinc-100"
  >
    Skip to main content
  </a>

  <header class="border-b border-zinc-800 bg-zinc-900/60 backdrop-blur">
    <div class="mx-auto flex max-w-6xl items-center justify-between px-6 py-2">
      <div class="flex items-center gap-3">
        <a
          href="/"
          class="inline-flex min-h-11 items-center rounded-sm font-mono text-lg font-semibold
                 tracking-tight text-amber-400"
        >
          garimpo
        </a>
        <span class="rounded border border-zinc-800 px-2 py-0.5 font-mono text-xs text-zinc-400">
          control plane
        </span>
      </div>
      <nav aria-label="Primary" class="flex items-center gap-6 text-sm text-zinc-400">
        <a
          href="/"
          aria-current={onOverview ? "page" : undefined}
          class="-mx-3 inline-flex min-h-11 items-center rounded-sm px-3
                 aria-[current=page]:text-zinc-100"
        >
          Overview
        </a>
      </nav>
    </div>
  </header>

  <main id="main-content" tabindex="-1" class="mx-auto max-w-6xl px-6 py-8">
    {@render children()}
  </main>
</div>
