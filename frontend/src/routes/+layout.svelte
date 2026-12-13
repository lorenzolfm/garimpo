<script lang="ts">
  import { page } from "$app/state";
  import { formatErrorPageTitle, formatPageTitle } from "$lib/page-title";
  import "../app.css";

  let { data, children } = $props();

  const resolvedTitle = $derived(
    page.error ? formatErrorPageTitle(page.status) : formatPageTitle(page.data.pageTitle),
  );

  const navItems = [
    { href: "/", label: "Overview" },
    { href: "/machines", label: "Machines" },
    { href: "/projects", label: "Projects" },
    { href: "/runs", label: "Runs" },
  ];

  function isActive(href: string): boolean {
    const routeId = page.route.id;
    if (page.error || routeId === null) {
      return false;
    }
    if (href === "/") {
      return routeId === "/";
    }
    return routeId === href || routeId.startsWith(`${href}/`);
  }
</script>

<svelte:head>
  <title>{resolvedTitle}</title>
</svelte:head>

<div class="min-h-screen bg-surface text-on-surface flex flex-col">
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

  <header class="sticky top-0 z-30 border-b border-outline-variant bg-surface">
    <div class="mx-auto flex h-14 w-full max-w-7xl items-center justify-between px-6 lg:px-8">
      <div class="flex items-center gap-3">
        <a
          href="/"
          class="inline-flex min-h-11 items-center rounded-sm font-mono text-sm font-bold
                 tracking-tight text-primary"
        >
          garimpo
        </a>
        <span
          class="rounded border border-outline-variant bg-surface-container-low px-2 py-0.5
                 font-mono text-[11px] font-medium text-on-surface-variant"
        >
          Control Plane
        </span>
      </div>
      <div class="flex items-center gap-6">
        <nav aria-label="Primary" class="flex items-center gap-5 sm:gap-7">
          {#each navItems as item (item.href)}
            {#if isActive(item.href)}
              <a
                href={item.href}
                aria-current="page"
                class="inline-flex min-h-11 items-center border-b-2 border-primary font-mono
                       text-xs font-medium text-primary transition-colors duration-150"
              >
                {item.label}
              </a>
            {:else}
              <a
                href={item.href}
                class="inline-flex min-h-11 items-center rounded px-2 font-mono text-xs font-medium
                       text-on-surface-variant transition-colors duration-150
                       hover:bg-surface-container-high hover:text-on-surface"
              >
                {item.label}
              </a>
            {/if}
          {/each}
        </nav>

        {#if data.operator.signedIn}
          <form method="POST" action="/?/signOut" class="hidden sm:block">
            <button
              type="submit"
              class="rounded border border-outline-variant bg-surface-container-low px-2.5 py-1
                     font-mono text-[11px] text-secondary hover:bg-surface-container-high
                     transition-colors duration-150"
              title="Signed in as operator — click to sign out"
            >
              Operator · Sign out
            </button>
          </form>
        {/if}
      </div>
    </div>
  </header>

  <main
    id="main-content"
    tabindex="-1"
    class="mx-auto w-full max-w-7xl flex-1 scroll-mt-16 px-6 py-8 lg:px-8"
  >
    {@render children()}
  </main>
</div>
