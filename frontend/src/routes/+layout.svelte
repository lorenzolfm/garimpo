<script lang="ts">
  import { afterNavigate } from "$app/navigation";
  import { page } from "$app/state";
  import { formatErrorPageTitle, resolvePageTitle } from "$lib/page-title";
  import "../app.css";
  import type { LayoutProps } from "./$types";

  let { data, children }: LayoutProps = $props();

  type SectionIcon =
    | "overview"
    | "projects"
    | "machines"
    | "runs"
    | "schedule"
    | "performance"
    | "insights"
    | "sentinel"
    | "admin";
  type SignOutVariant = "desktop" | "top-bar" | "mobile-drawer";

  interface Section {
    href: string;
    label: string;
    icon: SectionIcon;
    owns: (id: string) => boolean;
  }

  const DESKTOP_MEDIA_QUERY = "(min-width: 48rem)";

  const signOutBaseClass = [
    "inline-flex items-center rounded-control border border-border-default",
    "bg-surface-subtle px-3 text-xs font-medium transition-colors hover:border-border-strong",
  ].join(" ");

  const signOutVariantStyle: Record<SignOutVariant, { formClass?: string; buttonClass: string }> = {
    desktop: {
      buttonClass: "min-h-9 py-1.5 whitespace-nowrap text-fg-secondary hover:text-fg-primary",
    },
    "top-bar": {
      buttonClass:
        "min-h-11 py-1.5 whitespace-nowrap text-fg-secondary hover:text-fg-primary sm:min-h-9",
    },
    "mobile-drawer": {
      formClass: "w-full",
      buttonClass: "min-h-11 w-full justify-center py-2 text-fg-primary hover:bg-surface-elevated",
    },
  };

  // The matched route, not the raw pathname: the router has already parsed the URL, and an
  // unknown path (route id null) can never be mistaken for any section.
  const sections: Section[] = [
    { href: "/", label: "Overview", icon: "overview", owns: (id: string) => id === "/" },
    {
      href: "/projects",
      label: "Projects",
      icon: "projects",
      owns: (id: string) => id === "/projects" || id.startsWith("/projects/"),
    },
    {
      href: "/machines",
      label: "Machines",
      icon: "machines",
      owns: (id: string) => id === "/machines",
    },
    {
      href: "/runs",
      label: "Runs",
      icon: "runs",
      owns: (id: string) => id === "/runs" || id.startsWith("/runs/"),
    },
    {
      href: "/schedule",
      label: "Schedule",
      icon: "schedule",
      owns: (id: string) => id === "/schedule" || id.startsWith("/schedule/"),
    },
    {
      href: "/performance",
      label: "Performance",
      icon: "performance",
      owns: (id: string) => id === "/performance",
    },
    {
      href: "/insights",
      label: "Insights",
      icon: "insights",
      owns: (id: string) => id === "/insights" || id.startsWith("/insights/"),
    },
    {
      href: "/sentinel",
      label: "Sentinel",
      icon: "sentinel",
      owns: (id: string) => id === "/sentinel" || id.startsWith("/sentinel/"),
    },
    {
      href: "/admin",
      label: "Admin",
      icon: "admin",
      owns: (id: string) => id === "/admin" || id.startsWith("/admin/"),
    },
  ];
  const routeId = $derived(page.route.id);
  const resolvedTitle = $derived(
    page.error ? formatErrorPageTitle(page.status) : resolvePageTitle(routeId, page.data.pageTitle),
  );
  const isAuthenticated = $derived(data.admin?.status === "authenticated");

  let mobileMenuOpen = $state(false);
  let headerElement = $state<HTMLElement | undefined>(undefined);
  let menuButton = $state<HTMLButtonElement | undefined>(undefined);
  const isMobileMenuOpen = $derived(isAuthenticated && mobileMenuOpen);

  function assertNever(value: never): never {
    throw new Error(`Unexpected variant: ${String(value)}`);
  }

  function isSectionActive(section: Section): boolean {
    return routeId !== null && section.owns(routeId);
  }

  afterNavigate(() => {
    mobileMenuOpen = false;
  });

  $effect(() => {
    if (!isAuthenticated) {
      mobileMenuOpen = false;
      return;
    }
    const mediaQuery = window.matchMedia(DESKTOP_MEDIA_QUERY);
    if (mediaQuery.matches) {
      mobileMenuOpen = false;
    }
    const handleViewportChange = (event: MediaQueryListEvent) => {
      if (event.matches) {
        mobileMenuOpen = false;
      }
    };
    mediaQuery.addEventListener("change", handleViewportChange);
    return () => {
      mediaQuery.removeEventListener("change", handleViewportChange);
    };
  });

  function handleWindowKeydown(event: KeyboardEvent) {
    if (!event.defaultPrevented && event.key === "Escape" && isMobileMenuOpen) {
      event.preventDefault();
      mobileMenuOpen = false;
      menuButton?.focus();
    }
  }

  function handleWindowClick(event: MouseEvent) {
    if (!isMobileMenuOpen || !headerElement) {
      return;
    }
    if (!event.composedPath().includes(headerElement)) {
      mobileMenuOpen = false;
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} onclick={handleWindowClick} />

<svelte:head>
  <title>{resolvedTitle}</title>
</svelte:head>

{#snippet signOut(variant: SignOutVariant)}
  {@const style = signOutVariantStyle[variant]}
  <form method="POST" action="/logout" class={style.formClass}>
    <button type="submit" class={`${signOutBaseClass} ${style.buttonClass}`}>Sign out</button>
  </form>
{/snippet}

{#snippet sectionIcon(icon: SectionIcon, active: boolean)}
  <svg
    class={`h-4 w-4 shrink-0 ${active ? "text-accent" : "text-current"}`}
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.75"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    {#if icon === "overview"}
      <rect width="7" height="9" x="3" y="3" rx="1" />
      <rect width="7" height="5" x="14" y="3" rx="1" />
      <rect width="7" height="9" x="14" y="12" rx="1" />
      <rect width="7" height="5" x="3" y="16" rx="1" />
    {:else if icon === "projects"}
      <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
    {:else if icon === "machines"}
      <rect width="20" height="8" x="2" y="3" rx="2" />
      <rect width="20" height="8" x="2" y="13" rx="2" />
      <line x1="6" x2="6.01" y1="7" y2="7" />
      <line x1="6" x2="6.01" y1="17" y2="17" />
    {:else if icon === "runs"}
      <circle cx="12" cy="12" r="10" />
      <polygon points="10 8 16 12 10 16 10 8" />
    {:else if icon === "schedule"}
      <rect width="18" height="18" x="3" y="4" rx="2" />
      <line x1="16" x2="16" y1="2" y2="6" />
      <line x1="8" x2="8" y1="2" y2="6" />
      <line x1="3" x2="21" y1="10" y2="10" />
    {:else if icon === "performance"}
      <polyline points="22 12 18 12 15 21 9 3 6 12 2 12" />
    {:else if icon === "insights"}
      <path d="M9 18h6" />
      <path d="M10 22h4" />
      <path d="M12 2a7 7 0 0 0-4 12.7V16a1 1 0 0 0 1 1h6a1 1 0 0 0 1-1v-1.3A7 7 0 0 0 12 2z" />
    {:else if icon === "sentinel"}
      <path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z" />
      <circle cx="12" cy="12" r="3" />
    {:else if icon === "admin"}
      <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
    {:else}
      {assertNever(icon)}
    {/if}
  </svg>
{/snippet}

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
    bind:this={headerElement}
    class="sticky top-0 z-30 border-b border-border-subtle bg-surface-header/80 backdrop-blur-md"
  >
    <div
      class="mx-auto flex h-16 max-w-6xl items-center justify-between gap-4 px-4 sm:px-6 lg:px-8"
    >
      <div class="flex min-w-0 items-center gap-3">
        <a
          href="/"
          onclick={() => (mobileMenuOpen = false)}
          class="inline-flex min-h-11 items-center rounded-sm font-mono text-lg font-semibold
                 tracking-tight text-accent transition-colors hover:text-accent-hover"
        >
          garimpo
        </a>
        <span
          class="hidden rounded-control border border-border-default bg-surface-subtle px-2.5 py-0.5
                 font-mono text-xs font-medium whitespace-nowrap text-fg-secondary sm:inline-flex
                 md:hidden lg:inline-flex"
        >
          control plane
        </span>
      </div>

      {#if data.admin?.status === "authenticated"}
        <div class="hidden items-center gap-4 md:flex lg:gap-6">
          <nav aria-label="Primary" class="flex items-center gap-4 text-sm font-medium lg:gap-6">
            {#each sections as section (section.href)}
              <a
                href={section.href}
                aria-current={isSectionActive(section) ? "page" : undefined}
                class="relative -mx-3 inline-flex h-16 items-center rounded-sm px-3
                       text-fg-secondary transition-colors hover:text-fg-primary
                       focus-visible:-outline-offset-2 aria-[current=page]:text-fg-primary
                       aria-[current=page]:after:absolute aria-[current=page]:after:inset-x-2
                       aria-[current=page]:after:bottom-0 aria-[current=page]:after:h-0.5
                       aria-[current=page]:after:rounded-full aria-[current=page]:after:bg-accent"
              >
                {section.label}
              </a>
            {/each}
          </nav>
          {@render signOut("desktop")}
        </div>

        <button
          bind:this={menuButton}
          type="button"
          aria-expanded={isMobileMenuOpen}
          aria-controls="mobile-primary-nav"
          aria-label={isMobileMenuOpen ? "Close navigation menu" : "Open navigation menu"}
          onclick={() => (mobileMenuOpen = !mobileMenuOpen)}
          class="inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-control border
                 border-border-default bg-surface-subtle text-fg-primary transition-colors
                 hover:border-border-strong hover:bg-surface-elevated md:hidden"
        >
          <svg
            class="h-5 w-5"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.75"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            {#if isMobileMenuOpen}
              <line x1="18" x2="6" y1="6" y2="18" />
              <line x1="6" x2="18" y1="6" y2="18" />
            {:else}
              <line x1="4" x2="20" y1="6" y2="6" />
              <line x1="4" x2="20" y1="12" y2="12" />
              <line x1="4" x2="20" y1="18" y2="18" />
            {/if}
          </svg>
        </button>
      {:else if data.admin?.status === "must_change_password"}
        <div class="flex items-center gap-4">
          <span
            class="hidden rounded-control border border-accent/40 bg-accent/10 px-2.5 py-1 font-mono
                   text-xs whitespace-nowrap text-accent-hover sm:inline-flex"
          >
            Password change required
          </span>
          {@render signOut("top-bar")}
        </div>
      {:else if data.admin !== null}
        {assertNever(data.admin)}
      {/if}
    </div>

    {#if data.admin?.status === "authenticated"}
      {#if isMobileMenuOpen}
        <nav
          id="mobile-primary-nav"
          aria-label="Mobile primary"
          class="max-h-[calc(100dvh-4rem)] overflow-y-auto border-t border-border-subtle bg-surface
                 px-4 py-3 md:hidden"
        >
          <div class="flex flex-col gap-1">
            {#each sections as section (section.href)}
              {@const active = isSectionActive(section)}
              <a
                href={section.href}
                aria-current={active ? "page" : undefined}
                onclick={() => (mobileMenuOpen = false)}
                class="flex min-h-12 items-center gap-3 rounded-control border-l-2
                       border-transparent px-3 text-sm font-medium text-fg-secondary
                       transition-colors hover:bg-surface-subtle hover:text-fg-primary
                       aria-[current=page]:border-accent aria-[current=page]:bg-surface-elevated
                       aria-[current=page]:text-fg-primary"
              >
                {@render sectionIcon(section.icon, active)}
                <span>{section.label}</span>
              </a>
            {/each}
          </div>
          <div class="my-2.5 border-t border-border-subtle"></div>
          {@render signOut("mobile-drawer")}
        </nav>
      {/if}
    {:else if data.admin?.status === "must_change_password"}
      <div class="border-t border-accent/25 bg-accent/10 px-4 py-2 sm:hidden">
        <p class="font-mono text-xs font-medium text-accent-hover">Password change required</p>
      </div>
    {:else if data.admin !== null}
      {assertNever(data.admin)}
    {/if}
  </header>

  <main
    id="main-content"
    tabindex="-1"
    class="mx-auto max-w-6xl scroll-mt-16 px-6 py-10 lg:px-8 lg:py-12"
  >
    {@render children()}
  </main>
</div>
