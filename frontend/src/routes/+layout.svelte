<script lang="ts">
  import { page } from "$app/state";
  import "../app.css";

  let { data, children } = $props();

  const navItems = [
    { href: "/", label: "Overview" },
    { href: "/machines", label: "Machines" },
    { href: "/projects", label: "Projects" },
    { href: "/runs", label: "Runs" },
  ];

  function isActive(href: string): boolean {
    if (href === "/") {
      return page.url.pathname === "/";
    }
    return page.url.pathname.startsWith(href);
  }
</script>

<div class="min-h-screen bg-surface text-on-surface flex flex-col">
  <header class="sticky top-0 z-30 border-b border-outline-variant bg-surface">
    <div class="mx-auto flex h-14 w-full max-w-7xl items-center justify-between px-6 lg:px-8">
      <div class="flex items-center gap-3">
        <a href="/" class="font-mono text-sm font-bold tracking-tight text-primary">garimpo</a>
        <span
          class="rounded border border-outline-variant bg-surface-container-low px-2 py-0.5 font-mono text-[11px] font-medium text-on-surface-variant"
        >
          Control Plane
        </span>
      </div>

      <div class="flex items-center gap-6">
        <nav aria-label="Primary Navigation" class="flex items-center gap-5 sm:gap-7">
          {#each navItems as item (item.href)}
            {#if isActive(item.href)}
              <a
                href={item.href}
                class="border-b-2 border-primary pb-1 font-mono text-xs font-medium text-primary transition-colors duration-150"
              >
                {item.label}
              </a>
            {:else}
              <a
                href={item.href}
                class="rounded px-2 py-1 pb-1 font-mono text-xs font-medium text-on-surface-variant transition-colors duration-150 hover:bg-surface-container-high hover:text-on-surface"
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
              class="rounded border border-outline-variant bg-surface-container-low px-2.5 py-1 font-mono text-[11px] text-secondary hover:bg-surface-container-high transition-colors duration-150"
              title="Signed in as operator — click to sign out"
            >
              Operator · Sign out
            </button>
          </form>
        {/if}
      </div>
    </div>
  </header>

  <main class="mx-auto w-full max-w-7xl flex-1 px-6 py-8 lg:px-8">
    {@render children()}
  </main>
</div>
