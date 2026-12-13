<script lang="ts">
  import { page } from "$app/state";
  import { formatErrorPageTitle, formatPageTitle } from "$lib/page-title";
  import "../app.css";

  let { children } = $props();

  // The matched route, not the raw pathname: the router has already parsed the URL, and an
  // unknown path (route id null) can never be mistaken for any section.
  const sections = [
    { href: "/", label: "Overview", owns: (id: string) => id === "/" },
    { href: "/projects", label: "Projects", owns: (id: string) => id === "/projects" },
    {
      href: "/runs",
      label: "Runs",
      owns: (id: string) => id === "/runs" || id.startsWith("/runs/"),
    },
  ];
  const routeId = $derived(page.route.id);
  const resolvedTitle = $derived(
    page.error ? formatErrorPageTitle(page.status) : formatPageTitle(page.data.pageTitle),
  );
</script>

<svelte:head>
  <title>{resolvedTitle}</title>
</svelte:head>

<div class="min-h-screen">
  <a
    href="#main-content"
    class="sr-only focus:not-sr-only focus:fixed focus:top-4 focus:left-4 focus:z-50
           focus:inline-flex focus:items-center focus:rounded-control focus:bg-accent
           focus:px-3.5 focus:py-2 focus:font-mono focus:text-xs focus:font-semibold
           focus:text-canvas focus:shadow-lg focus:ring-2 focus:ring-canvas
           focus:outline-2 focus:outline-offset-2 focus:outline-fg-primary"
  >
    Skip to main content
  </a>

  <header
    class="sticky top-0 z-30 border-b border-border-subtle bg-surface-header/80 backdrop-blur-md"
  >
    <div class="mx-auto flex h-16 max-w-6xl items-center justify-between gap-4 px-6 lg:px-8">
      <div class="flex items-center gap-3">
        <a
          href="/"
          class="inline-flex min-h-11 items-center rounded-sm font-mono text-lg font-semibold
                 tracking-tight text-accent transition-colors hover:text-accent-hover"
        >
          garimpo
        </a>
        <span
          class="rounded-control border border-border-default bg-surface-subtle px-2.5 py-0.5
                 font-mono text-xs font-medium whitespace-nowrap text-fg-secondary"
        >
          control plane
        </span>
      </div>
      <nav aria-label="Primary" class="flex items-center gap-6 text-sm font-medium">
        {#each sections as section (section.href)}
          <a
            href={section.href}
            aria-current={routeId !== null && section.owns(routeId) ? "page" : undefined}
            class="relative -mx-3 inline-flex h-16 items-center rounded-sm px-3 text-fg-secondary
                   transition-colors hover:text-fg-primary focus-visible:-outline-offset-2
                   aria-[current=page]:text-fg-primary aria-[current=page]:after:absolute
                   aria-[current=page]:after:inset-x-2 aria-[current=page]:after:bottom-0
                   aria-[current=page]:after:h-0.5 aria-[current=page]:after:rounded-full
                   aria-[current=page]:after:bg-accent"
          >
            {section.label}
          </a>
        {/each}
      </nav>
    </div>
  </header>

  <main
    id="main-content"
    tabindex="-1"
    class="mx-auto max-w-6xl scroll-mt-16 px-6 py-10 lg:px-8 lg:py-12"
  >
    {@render children()}
  </main>
</div>
