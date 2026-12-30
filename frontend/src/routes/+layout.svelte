<script lang="ts">
  import { afterNavigate, goto, invalidate } from "$app/navigation";
  import { page } from "$app/state";
  import BrandMark from "$lib/components/BrandMark.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import { ACT_NOW_KEY, ACT_NOW_REFRESH_MS, actNowText, isAway } from "$lib/inbox";
  import { assertNever } from "$lib/invariant";
  import {
    createKeyboardShortcutRouter,
    filterQuickJumpSections,
    getFocusableElements,
    hasExternalOpenDialog,
    lockDocumentScroll,
    NAV_SECTIONS,
    PRIMARY_NAV_SECTIONS,
    resolveMenuTabFocusTarget,
    resolveQuickJumpOptionIndex,
    SECONDARY_NAV_SECTIONS,
    trapFocusInContainer,
    type NavSection,
    type NavSectionHref,
    type NavSectionIcon,
  } from "$lib/keyboard-shortcuts";
  import { INBOX_SHORTCUTS } from "$lib/loops";
  import { LOOPS_SHORTCUTS } from "$lib/loops-home";
  import { formatErrorPageTitle, resolvePageTitle } from "$lib/page-title";
  import {
    QUICK_JUMP_DEBOUNCE_MS,
    formatUnifiedQuickJumpCount,
    quickJumpCategoryLabel,
    type QuickJumpItem,
    type QuickJumpResponse,
  } from "$lib/quick-jump";
  import { RUN_DETAIL_SHORTCUTS } from "$lib/run-detail-controls";
  import { onDestroy, tick } from "svelte";
  import "../app.css";
  import type { LayoutProps } from "./$types";

  let { data, children }: LayoutProps = $props();

  type SignOutVariant = "desktop" | "top-bar" | "mobile-drawer";
  type ShellDialogKind = "quick-jump" | "shortcut-help";
  type ShellOverlay =
    | { kind: "closed" }
    | { kind: "mobile-menu" }
    | { kind: "more-menu" }
    | {
        kind: "quick-jump";
        query: string;
        selectedIndex: number;
        previousFocus: HTMLElement | null;
      }
    | { kind: "shortcut-help"; previousFocus: HTMLElement | null };

  const DESKTOP_MEDIA_QUERY = "(min-width: 64rem)";

  const signOutVariantStyle: Record<SignOutVariant, { formClass?: string; buttonClass: string }> = {
    desktop: {
      buttonClass: "min-h-9 whitespace-nowrap text-fg-secondary hover:text-fg-primary",
    },
    "top-bar": {
      buttonClass: "whitespace-nowrap text-fg-secondary hover:text-fg-primary",
    },
    "mobile-drawer": {
      formClass: "w-full",
      buttonClass: "min-h-11 py-2 text-fg-primary",
    },
  };

  // The matched route, not the raw pathname: the router has already parsed the URL, and an
  // unknown path (route id null) can never be mistaken for any section.
  const sections = NAV_SECTIONS;
  const routeId = $derived(page.route.id);
  const resolvedTitle = $derived(
    page.error ? formatErrorPageTitle(page.status) : resolvePageTitle(routeId, page.data.pageTitle),
  );
  const isAuthenticated = $derived(data.admin?.status === "authenticated");

  let headerElement = $state<HTMLElement | undefined>(undefined);
  let menuButton = $state<HTMLButtonElement | undefined>(undefined);
  let mobileNavElement = $state<HTMLElement | undefined>(undefined);
  let moreMenuContainer = $state<HTMLDivElement | undefined>(undefined);
  let moreMenuButton = $state<HTMLButtonElement | undefined>(undefined);
  let moreMenuElement = $state<HTMLDivElement | undefined>(undefined);
  let dialogElement = $state<HTMLDivElement | undefined>(undefined);
  let overlay = $state<ShellOverlay>({ kind: "closed" });
  let overlayEpoch = 0;
  let destroyed = false;

  const isMobileMenuOpen = $derived(isAuthenticated && overlay.kind === "mobile-menu");
  const isMoreMenuOpen = $derived(isAuthenticated && overlay.kind === "more-menu");
  const isQuickJumpOpen = $derived(isAuthenticated && overlay.kind === "quick-jump");
  const isShortcutHelpOpen = $derived(isAuthenticated && overlay.kind === "shortcut-help");
  const isDialogOpen = $derived(isQuickJumpOpen || isShortcutHelpOpen);
  const isModalOverlayOpen = $derived(isDialogOpen || isMobileMenuOpen);
  const activeSecondarySection = $derived(
    SECONDARY_NAV_SECTIONS.find((section) => isSectionActive(section)),
  );
  const quickJumpQuery = $derived(overlay.kind === "quick-jump" ? overlay.query : "");
  const filteredSections = $derived(filterQuickJumpSections(sections, quickJumpQuery));
  let remoteQuickJumpItems = $state<QuickJumpItem[]>([]);
  let remoteQuickJumpLoading = $state(false);

  $effect(() => {
    if (!isQuickJumpOpen) {
      remoteQuickJumpItems = [];
      remoteQuickJumpLoading = false;
      return;
    }
    const trimmed = quickJumpQuery.trim();
    if (!trimmed) {
      remoteQuickJumpItems = [];
      remoteQuickJumpLoading = false;
      return;
    }
    remoteQuickJumpLoading = true;
    const controller = new AbortController();
    const timer = window.setTimeout(async () => {
      try {
        const response = await fetch(`/api/quick-jump?q=${encodeURIComponent(trimmed)}`, {
          signal: controller.signal,
        });
        if (!response.ok) {
          remoteQuickJumpItems = [];
          return;
        }
        const payload = (await response.json()) as QuickJumpResponse;
        if (!controller.signal.aborted) {
          remoteQuickJumpItems = Array.isArray(payload.items) ? payload.items : [];
        }
      } catch {
        if (!controller.signal.aborted) {
          remoteQuickJumpItems = [];
        }
      } finally {
        if (!controller.signal.aborted) {
          remoteQuickJumpLoading = false;
        }
      }
    }, QUICK_JUMP_DEBOUNCE_MS);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  });

  const unifiedQuickJumpItems = $derived<QuickJumpItem[]>([
    ...filteredSections.map((section): QuickJumpItem => ({
      id: `section-${section.chordKey}`,
      category: "section",
      label: section.label,
      subtitle: section.href,
      href: section.href,
      badge: quickJumpCategoryLabel("section"),
      shortcut: `g ${section.chordKey}`,
    })),
    ...remoteQuickJumpItems,
  ]);
  const quickJumpResultCount = $derived(
    formatUnifiedQuickJumpCount(
      unifiedQuickJumpItems.length,
      quickJumpQuery,
      remoteQuickJumpLoading,
    ),
  );
  const clampedQuickJumpIndex = $derived<number | null>(
    overlay.kind !== "quick-jump" || unifiedQuickJumpItems.length === 0
      ? null
      : Math.max(0, Math.min(overlay.selectedIndex, unifiedQuickJumpItems.length - 1)),
  );
  const activeQuickJumpOptionId = $derived(
    clampedQuickJumpIndex !== null ? `quick-jump-option-${clampedQuickJumpIndex}` : undefined,
  );

  function setOverlay(next: ShellOverlay): number {
    overlay = next;
    overlayEpoch += 1;
    return overlayEpoch;
  }

  function restoreFocusAfterTick(target: HTMLElement | null | undefined, expectedEpoch: number) {
    if (!target) {
      return;
    }
    void tick().then(() => {
      if (
        !destroyed &&
        overlayEpoch === expectedEpoch &&
        overlay.kind === "closed" &&
        target.isConnected
      ) {
        target.focus();
      }
    });
  }

  function isSectionActive(section: NavSection): boolean {
    return routeId !== null && section.owns(routeId);
  }

  async function openMobileMenu() {
    if (!isAuthenticated) {
      return;
    }
    const epoch = setOverlay({ kind: "mobile-menu" });
    await tick();
    if (destroyed || overlayEpoch !== epoch || !isMobileMenuOpen) {
      return;
    }
    const firstFocusable = getFocusableElements<HTMLElement>(mobileNavElement)[0];
    firstFocusable?.focus();
  }

  function closeMobileMenu(restoreFocus: boolean) {
    if (overlay.kind !== "mobile-menu") {
      return;
    }
    const epoch = setOverlay({ kind: "closed" });
    if (restoreFocus) {
      restoreFocusAfterTick(menuButton, epoch);
    }
  }

  function toggleMobileMenu() {
    if (overlay.kind === "mobile-menu") {
      closeMobileMenu(true);
    } else {
      void openMobileMenu();
    }
  }

  function getMoreMenuItems(): HTMLElement[] {
    if (!moreMenuElement) {
      return [];
    }
    return Array.from(moreMenuElement.querySelectorAll<HTMLElement>('[role="menuitem"]'));
  }

  async function openMoreMenu(focusTarget: "first" | "last") {
    if (!isAuthenticated) {
      return;
    }
    const epoch = setOverlay({ kind: "more-menu" });
    await tick();
    if (destroyed || overlayEpoch !== epoch || !isMoreMenuOpen) {
      return;
    }
    const items = getMoreMenuItems();
    const target = focusTarget === "last" ? items[items.length - 1] : items[0];
    target?.focus();
  }

  function closeMoreMenu(restoreFocus: boolean) {
    if (overlay.kind !== "more-menu") {
      return;
    }
    setOverlay({ kind: "closed" });
    if (restoreFocus && moreMenuButton?.isConnected) {
      moreMenuButton.focus();
    }
  }

  function toggleMoreMenu() {
    if (overlay.kind === "more-menu") {
      closeMoreMenu(true);
    } else {
      void openMoreMenu("first");
    }
  }

  function handleMoreButtonKeydown(event: KeyboardEvent) {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      void openMoreMenu("first");
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      void openMoreMenu("last");
    } else if (event.key === "Escape" && isMoreMenuOpen) {
      event.preventDefault();
      closeMoreMenu(true);
    }
  }

  function handleMoreMenuKeydown(event: KeyboardEvent) {
    if (!isMoreMenuOpen) {
      return;
    }
    event.stopPropagation();
    if (event.isComposing || event.defaultPrevented) {
      return;
    }
    const items = getMoreMenuItems();
    if (items.length === 0) {
      return;
    }
    const currentIndex = items.findIndex((item) => item === document.activeElement);
    if (event.key === "ArrowDown") {
      event.preventDefault();
      const nextIndex = currentIndex < 0 ? 0 : (currentIndex + 1) % items.length;
      items[nextIndex]?.focus();
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      const prevIndex =
        currentIndex < 0 ? items.length - 1 : (currentIndex - 1 + items.length) % items.length;
      items[prevIndex]?.focus();
    } else if (event.key === "Home") {
      event.preventDefault();
      items[0]?.focus();
    } else if (event.key === "End") {
      event.preventDefault();
      items[items.length - 1]?.focus();
    } else if (event.key === "Tab") {
      event.preventDefault();
      const target = resolveMenuTabFocusTarget<HTMLElement>(
        headerElement,
        moreMenuButton,
        moreMenuElement,
        event.shiftKey,
      );
      closeMoreMenu(false);
      if (target?.isConnected) {
        target.focus();
      }
    } else if (event.key === " ") {
      event.preventDefault();
      items[currentIndex]?.click();
    } else {
      shortcutRouter.handleKeydown(event);
    }
  }

  async function openDialog(kind: ShellDialogKind) {
    if (!isAuthenticated) {
      return;
    }
    let previousFocus: HTMLElement | null = null;
    if (overlay.kind === "quick-jump" || overlay.kind === "shortcut-help") {
      previousFocus = overlay.previousFocus;
    } else if (overlay.kind === "mobile-menu") {
      previousFocus = menuButton ?? null;
    } else if (overlay.kind === "more-menu") {
      previousFocus = moreMenuButton ?? null;
    } else if (typeof document !== "undefined" && document.activeElement instanceof HTMLElement) {
      previousFocus = document.activeElement;
    }

    const epoch = setOverlay(
      kind === "quick-jump"
        ? { kind: "quick-jump", query: "", selectedIndex: 0, previousFocus }
        : { kind: "shortcut-help", previousFocus },
    );

    await tick();
    if (destroyed || overlayEpoch !== epoch || !isAuthenticated || overlay.kind !== kind) {
      return;
    }
    if (kind === "quick-jump") {
      const searchInput = dialogElement?.querySelector<HTMLInputElement>("input");
      (searchInput ?? dialogElement)?.focus();
    } else {
      const closeBtn = dialogElement?.querySelector<HTMLElement>("button");
      (closeBtn ?? dialogElement)?.focus();
    }
  }

  function closeDialog(restoreFocus: boolean) {
    if (overlay.kind !== "quick-jump" && overlay.kind !== "shortcut-help") {
      return;
    }
    const target = overlay.previousFocus;
    const epoch = setOverlay({ kind: "closed" });
    if (restoreFocus) {
      restoreFocusAfterTick(target, epoch);
    }
  }

  function toggleQuickJump() {
    if (overlay.kind === "quick-jump") {
      closeDialog(true);
    } else {
      void openDialog("quick-jump");
    }
  }

  function navigateToHref(href: string) {
    setOverlay({ kind: "closed" });
    void goto(href).catch((caught) => {
      console.error("Navigation failed:", caught);
    });
  }

  function navigateToSection(href: NavSectionHref) {
    navigateToHref(href);
  }

  function handleQuickJumpLinkClick(event: MouseEvent, href: string) {
    if (
      event.defaultPrevented ||
      event.button !== 0 ||
      event.metaKey ||
      event.ctrlKey ||
      event.shiftKey ||
      event.altKey
    ) {
      closeDialog(false);
      return;
    }
    event.preventDefault();
    navigateToHref(href);
  }

  function scrollSelectedQuickJumpIntoView() {
    if (destroyed || typeof document === "undefined" || activeQuickJumpOptionId === undefined) {
      return;
    }
    const optionEl = document.getElementById(activeQuickJumpOptionId);
    if (optionEl && typeof optionEl.scrollIntoView === "function") {
      optionEl.scrollIntoView({ block: "nearest" });
    }
  }

  const shortcutRouter = createKeyboardShortcutRouter({
    isEnabled: () =>
      isAuthenticated &&
      (typeof document === "undefined" || !hasExternalOpenDialog(document, dialogElement)),
    hasOpenDialog: () => isDialogOpen,
    onNavigate: navigateToSection,
    onToggleQuickJump: toggleQuickJump,
    onOpenShortcutHelp: () => {
      void openDialog("shortcut-help");
    },
    onEscape: () => {
      if (isDialogOpen) {
        closeDialog(true);
        return true;
      }
      if (isMoreMenuOpen) {
        closeMoreMenu(true);
        return true;
      }
      if (isMobileMenuOpen) {
        closeMobileMenu(true);
        return true;
      }
      return false;
    },
  });

  onDestroy(() => {
    destroyed = true;
    shortcutRouter.dispose();
  });

  afterNavigate(() => {
    setOverlay({ kind: "closed" });
    shortcutRouter.reset();
  });

  $effect(() => {
    if (!isModalOverlayOpen) {
      return;
    }
    return lockDocumentScroll(document);
  });

  $effect(() => {
    if (!isAuthenticated) {
      setOverlay({ kind: "closed" });
      shortcutRouter.reset();
      return;
    }
    const mediaQuery = window.matchMedia(DESKTOP_MEDIA_QUERY);
    if (mediaQuery.matches && overlay.kind === "mobile-menu") {
      setOverlay({ kind: "closed" });
    } else if (!mediaQuery.matches && overlay.kind === "more-menu") {
      setOverlay({ kind: "closed" });
    }
    const handleViewportChange = (event: MediaQueryListEvent) => {
      if (event.matches && overlay.kind === "mobile-menu") {
        setOverlay({ kind: "closed" });
      } else if (!event.matches && overlay.kind === "more-menu") {
        setOverlay({ kind: "closed" });
      }
    };
    mediaQuery.addEventListener("change", handleViewportChange);
    return () => {
      mediaQuery.removeEventListener("change", handleViewportChange);
    };
  });

  $effect(() => {
    if (!isAuthenticated) {
      return;
    }
    // Each request keeps the admin session alive, so a page that nobody uses must stop asking.
    let lastActiveAt = Date.now();
    const refresh = () => {
      if (document.visibilityState === "visible" && !isAway(lastActiveAt, Date.now())) {
        void invalidate(ACT_NOW_KEY).catch((caught) => {
          console.error("Refreshing the Act now count failed:", caught);
        });
      }
    };
    const noteActivity = () => {
      const wasAway = isAway(lastActiveAt, Date.now());
      lastActiveAt = Date.now();
      if (wasAway) {
        refresh();
      }
    };
    const activities = ["pointerdown", "pointermove", "keydown", "wheel"] as const;
    for (const activity of activities) {
      window.addEventListener(activity, noteActivity, { passive: true });
    }
    const timer = setInterval(refresh, ACT_NOW_REFRESH_MS);
    return () => {
      clearInterval(timer);
      for (const activity of activities) {
        window.removeEventListener(activity, noteActivity);
      }
    };
  });

  function handleWindowKeydown(event: KeyboardEvent) {
    if (isModalOverlayOpen) {
      if (event.key === "Tab") {
        const activeContainer = isDialogOpen ? dialogElement : mobileNavElement;
        trapFocusInContainer(event, activeContainer, document.activeElement);
      } else {
        shortcutRouter.handleKeydown(event);
      }
      event.stopImmediatePropagation();
      return;
    }
    const handled = shortcutRouter.handleKeydown(event);
    if (handled && event.defaultPrevented) {
      event.stopImmediatePropagation();
    }
  }

  function handleWindowClick(event: MouseEvent) {
    if (isMoreMenuOpen && moreMenuContainer) {
      if (!event.composedPath().includes(moreMenuContainer)) {
        closeMoreMenu(false);
      }
      return;
    }
    if (!isMobileMenuOpen || !headerElement) {
      return;
    }
    if (!event.composedPath().includes(headerElement)) {
      closeMobileMenu(false);
    }
  }

  function handleQuickJumpInputKeydown(event: KeyboardEvent) {
    if (
      event.isComposing ||
      event.defaultPrevented ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey ||
      event.shiftKey ||
      overlay.kind !== "quick-jump"
    ) {
      return;
    }
    const nextIndex = resolveQuickJumpOptionIndex(
      clampedQuickJumpIndex,
      unifiedQuickJumpItems.length,
      event.key,
    );
    if (nextIndex !== null) {
      event.preventDefault();
      overlay.selectedIndex = nextIndex;
      void tick().then(scrollSelectedQuickJumpIntoView);
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
    } else if (event.key === "Enter" && clampedQuickJumpIndex !== null) {
      const selected = unifiedQuickJumpItems[clampedQuickJumpIndex];
      if (selected) {
        event.preventDefault();
        navigateToHref(selected.href);
      }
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
    <Button
      type="submit"
      variant="secondary"
      size="sm"
      fullWidth={variant === "mobile-drawer"}
      class={style.buttonClass}
    >
      Sign out
    </Button>
  </form>
{/snippet}

{#snippet actNowBadge()}
  {#if data.actNow && data.actNow.problems > 0}
    <span
      data-act-now
      class="ml-1.5 inline-flex min-w-5 items-center justify-center rounded-full border
             border-status-error-border bg-status-error-bg px-1.5 font-mono text-[11px]
             leading-5 font-semibold text-status-error-text"
    >
      <span aria-hidden="true">{data.actNow.problems}{data.actNow.isPartial ? "+" : ""}</span>
      <span class="sr-only">({actNowText(data.actNow)})</span>
    </span>
  {/if}
{/snippet}

{#snippet sectionIcon(icon: NavSectionIcon, active: boolean)}
  <svg
    class={`h-4 w-4 shrink-0 ${active ? "text-fg-primary" : "text-current"}`}
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.75"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    {#if icon === "loops"}
      <path d="M17 2l4 4-4 4" />
      <path d="M3 11V9a3 3 0 0 1 3-3h15" />
      <path d="M7 22l-4-4 4-4" />
      <path d="M21 13v2a3 3 0 0 1-3 3H3" />
    {:else if icon === "inbox"}
      <path d="M22 12h-6l-2 3h-4l-2-3H2" />
      <path d="M2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6" />
      <path d="M2 12 5.5 5a2 2 0 0 1 1.8-1h9.4a2 2 0 0 1 1.8 1l3.5 7" />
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
    {:else if icon === "data-sources"}
      <ellipse cx="12" cy="5" rx="9" ry="3" />
      <path d="M3 5v14c0 1.7 4 3 9 3s9-1.3 9-3V5" />
      <path d="M3 12c0 1.7 4 3 9 3s9-1.3 9-3" />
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
    inert={isModalOverlayOpen}
    class="sr-only focus:not-sr-only focus:fixed focus:top-4 focus:left-4 focus:z-50
           focus:inline-flex focus:items-center focus:rounded-control focus:bg-fg-primary
           focus:px-3.5 focus:py-2 focus:font-mono focus:text-xs focus:font-semibold
           focus:text-canvas focus:shadow-lg focus:ring-2 focus:ring-canvas
           focus:outline-2 focus:outline-offset-2 focus:outline-fg-primary"
  >
    Skip to main content
  </a>

  <header
    bind:this={headerElement}
    inert={isDialogOpen}
    class="sticky top-0 z-30 border-b border-border-subtle bg-surface-header/80 backdrop-blur-md"
  >
    <div
      class="mx-auto flex h-16 max-w-6xl items-center justify-between gap-4 px-4 sm:px-6 lg:px-8"
    >
      <div class="flex min-w-0 items-center gap-3">
        <a
          href="/loops"
          onclick={() => closeMobileMenu(false)}
          class="inline-flex min-h-11 items-center gap-2 rounded-sm font-mono text-lg font-semibold
                 tracking-tight text-fg-primary"
        >
          <BrandMark class="h-6 w-6" />
          garimpo
        </a>
        <span
          class="hidden rounded-control border border-border-default bg-surface-subtle px-2.5 py-0.5
                 font-mono text-xs font-medium whitespace-nowrap text-fg-secondary sm:inline-flex
                 lg:hidden"
        >
          control plane
        </span>
      </div>

      {#if data.admin?.status === "authenticated"}
        <div class="hidden min-w-0 items-center gap-3 lg:flex xl:gap-5">
          <nav
            aria-label="Primary"
            class="flex min-w-0 items-center gap-4 text-sm font-medium xl:gap-5"
          >
            {#each PRIMARY_NAV_SECTIONS as section (section.href)}
              <a
                href={section.href}
                aria-current={isSectionActive(section) ? "page" : undefined}
                class="relative -mx-2 inline-flex h-16 items-center rounded-sm px-2
                       whitespace-nowrap text-fg-secondary transition-colors hover:text-fg-primary
                       focus-visible:-outline-offset-2 aria-[current=page]:text-fg-primary
                       aria-[current=page]:after:absolute aria-[current=page]:after:inset-x-1.5
                       aria-[current=page]:after:bottom-0 aria-[current=page]:after:h-0.5
                       aria-[current=page]:after:rounded-full
                       aria-[current=page]:after:bg-fg-primary xl:-mx-2.5 xl:px-2.5"
              >
                {section.label}
                {#if section.href === "/inbox"}
                  {@render actNowBadge()}
                {/if}
              </a>
            {/each}

            <div bind:this={moreMenuContainer} class="relative">
              <Button
                bind:element={moreMenuButton}
                id="desktop-more-menu-button"
                variant="plain"
                aria-label={activeSecondarySection
                  ? `More sections (${activeSecondarySection.label} active)`
                  : "More sections"}
                aria-haspopup="menu"
                aria-expanded={isMoreMenuOpen}
                aria-controls={isMoreMenuOpen ? "desktop-more-menu" : undefined}
                data-active={activeSecondarySection ? "true" : undefined}
                onclick={toggleMoreMenu}
                onkeydown={handleMoreButtonKeydown}
                class="relative -mx-2 inline-flex h-16 items-center gap-1 rounded-sm px-2
                       whitespace-nowrap text-fg-secondary hover:text-fg-primary
                       focus-visible:-outline-offset-2 data-[active=true]:text-fg-primary
                       data-[active=true]:after:absolute data-[active=true]:after:inset-x-1.5
                       data-[active=true]:after:bottom-0 data-[active=true]:after:h-0.5
                       data-[active=true]:after:rounded-full data-[active=true]:after:bg-fg-primary
                       xl:-mx-2.5 xl:px-2.5"
              >
                <span>More</span>
                <svg
                  class={[
                    "h-3.5 w-3.5 shrink-0 transition-transform",
                    isMoreMenuOpen && "rotate-180",
                  ]}
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="2"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
                >
                  <polyline points="6 9 12 15 18 9" />
                </svg>
              </Button>

              {#if isMoreMenuOpen}
                <div
                  bind:this={moreMenuElement}
                  id="desktop-more-menu"
                  role="menu"
                  aria-labelledby="desktop-more-menu-button"
                  tabindex="-1"
                  onkeydown={handleMoreMenuKeydown}
                  class="absolute right-0 top-full z-40 mt-1 max-h-[calc(100dvh-4.5rem)]
                         w-56 overflow-y-auto rounded-control border border-border-default
                         bg-surface p-1 shadow-2xl"
                >
                  {#each SECONDARY_NAV_SECTIONS as section (section.href)}
                    {@const active = isSectionActive(section)}
                    <a
                      href={section.href}
                      role="menuitem"
                      aria-current={active ? "page" : undefined}
                      onclick={() => closeMoreMenu(false)}
                      class="flex min-h-9 items-center justify-between gap-3 rounded-control
                             px-3 py-2 text-sm font-medium text-fg-secondary transition-colors
                             hover:bg-surface-elevated hover:text-fg-primary
                             aria-[current=page]:bg-surface-elevated
                             aria-[current=page]:text-fg-primary"
                    >
                      <span class="flex items-center gap-2.5">
                        {@render sectionIcon(section.icon, active)}
                        <span>{section.label}</span>
                      </span>
                      <kbd class="font-mono text-[11px] text-fg-muted">
                        g {section.chordKey}
                      </kbd>
                    </a>
                  {/each}
                </div>
              {/if}
            </div>
          </nav>

          <div class="flex shrink-0 items-center gap-2">
            <Button
              variant="secondary"
              size="sm"
              aria-label="Quick jump to section"
              aria-keyshortcuts="Control+K Meta+K"
              aria-haspopup="dialog"
              aria-expanded={isQuickJumpOpen}
              onclick={() => void openDialog("quick-jump")}
              class="min-h-9 gap-1.5 px-2.5 whitespace-nowrap text-fg-secondary
                     hover:text-fg-primary"
            >
              <svg
                class="h-3.5 w-3.5 shrink-0"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
              >
                <circle cx="11" cy="11" r="8" />
                <line x1="21" x2="16.65" y1="21" y2="16.65" />
              </svg>
              <span class="hidden xl:inline">Quick Jump</span>
              <kbd class="font-mono text-[11px] text-fg-muted">⌘K</kbd>
            </Button>
            <Button
              variant="secondary"
              size="sm"
              aria-label="Keyboard shortcuts"
              aria-keyshortcuts="?"
              aria-haspopup="dialog"
              aria-expanded={isShortcutHelpOpen}
              title="Keyboard shortcuts (?)"
              onclick={() => void openDialog("shortcut-help")}
              class="min-h-9 min-w-9 px-2 font-mono text-xs text-fg-secondary hover:text-fg-primary"
            >
              ?
            </Button>
            {#if !data.admin.withoutLogin}
              {@render signOut("desktop")}
            {/if}
          </div>
        </div>

        <div class="flex items-center gap-2 lg:hidden">
          {#if data.actNow && data.actNow.problems > 0}
            <a
              href="/inbox"
              onclick={() => closeMobileMenu(false)}
              class="inline-flex min-h-11 items-center rounded-control px-1 text-xs font-medium
                     text-fg-secondary hover:text-fg-primary"
            >
              <span aria-hidden="true">Act now</span>
              {@render actNowBadge()}
            </a>
          {/if}
          <Button
            variant="secondary"
            size="sm"
            aria-label="Quick jump to section"
            aria-keyshortcuts="Control+K Meta+K"
            aria-haspopup="dialog"
            aria-expanded={isQuickJumpOpen}
            onclick={() => void openDialog("quick-jump")}
            class="min-h-11 min-w-11 shrink-0 px-0 text-fg-secondary hover:text-fg-primary"
          >
            <svg
              class="h-4 w-4 shrink-0"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <circle cx="11" cy="11" r="8" />
              <line x1="21" x2="16.65" y1="21" y2="16.65" />
            </svg>
          </Button>
          <Button
            bind:element={menuButton}
            variant="secondary"
            size="sm"
            aria-expanded={isMobileMenuOpen}
            aria-controls="mobile-primary-nav"
            aria-label={isMobileMenuOpen ? "Close navigation menu" : "Open navigation menu"}
            onclick={toggleMobileMenu}
            class="h-11 w-11 shrink-0 lg:hidden"
          >
            <svg
              class="h-5 w-5 shrink-0"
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
          </Button>
        </div>
      {:else if data.admin?.status === "must_change_password"}
        <div class="flex items-center gap-4">
          <span
            class="hidden rounded-control border border-status-warning-border
                   bg-status-warning-bg px-2.5 py-1 font-mono text-xs whitespace-nowrap
                   text-status-warning-text sm:inline-flex"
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
          bind:this={mobileNavElement}
          id="mobile-primary-nav"
          aria-label="Mobile primary"
          class="max-h-[calc(100dvh-4rem)] overflow-y-auto overscroll-contain border-t
                 border-border-subtle bg-surface px-4 py-3 sm:px-6 lg:hidden"
        >
          <div
            class="mb-2.5 flex items-center justify-between gap-3 border-b border-border-subtle
                   pb-2.5"
          >
            <span class="font-mono text-xs font-semibold tracking-wider text-fg-muted uppercase">
              Navigation
            </span>
            <Button
              variant="secondary"
              size="sm"
              aria-label="Close navigation menu"
              onclick={() => closeMobileMenu(true)}
              class="px-3 text-fg-secondary hover:text-fg-primary"
            >
              Close
            </Button>
          </div>
          <div class="flex flex-col gap-1">
            {#each sections as section (section.href)}
              {@const active = isSectionActive(section)}
              <a
                href={section.href}
                aria-current={active ? "page" : undefined}
                onclick={() => closeMobileMenu(false)}
                class="flex min-h-12 items-center gap-3 rounded-control border-l-2
                       border-transparent px-3 text-sm font-medium text-fg-secondary
                       transition-colors hover:bg-surface-subtle hover:text-fg-primary
                       aria-[current=page]:border-fg-primary aria-[current=page]:bg-surface-elevated
                       aria-[current=page]:text-fg-primary"
              >
                {@render sectionIcon(section.icon, active)}
                <span>{section.label}</span>
                {#if section.href === "/inbox"}
                  {@render actNowBadge()}
                {/if}
              </a>
            {/each}
          </div>
          <div class="my-2.5 border-t border-border-subtle"></div>
          <div class="flex flex-col gap-1">
            <Button
              variant="plain"
              fullWidth
              aria-haspopup="dialog"
              aria-expanded={isQuickJumpOpen}
              onclick={() => void openDialog("quick-jump")}
              class="flex min-h-12 items-center justify-between gap-3 rounded-control px-3 text-sm
                     font-medium text-fg-secondary hover:bg-surface-subtle hover:text-fg-primary"
            >
              <span class="flex items-center gap-3">
                <svg
                  class="h-4 w-4 shrink-0"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="2"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
                >
                  <circle cx="11" cy="11" r="8" />
                  <line x1="21" x2="16.65" y1="21" y2="16.65" />
                </svg>
                <span>Quick jump</span>
              </span>
              <kbd
                class="rounded-control border border-border-default bg-canvas px-1.5 py-0.5
                       font-mono text-[11px] text-fg-muted"
              >
                ⌘K
              </kbd>
            </Button>
            <Button
              variant="plain"
              fullWidth
              aria-haspopup="dialog"
              aria-expanded={isShortcutHelpOpen}
              onclick={() => void openDialog("shortcut-help")}
              class="flex min-h-12 items-center justify-between gap-3 rounded-control px-3 text-sm
                     font-medium text-fg-secondary hover:bg-surface-subtle hover:text-fg-primary"
            >
              <span class="flex items-center gap-3">
                <svg
                  class="h-4 w-4 shrink-0"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.75"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
                >
                  <circle cx="12" cy="12" r="10" />
                  <path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3" />
                  <line x1="12" x2="12.01" y1="17" y2="17" />
                </svg>
                <span>Keyboard shortcuts</span>
              </span>
              <kbd
                class="rounded-control border border-border-default bg-canvas px-1.5 py-0.5
                       font-mono text-[11px] text-fg-muted"
              >
                ?
              </kbd>
            </Button>
          </div>
          {#if !data.admin.withoutLogin}
            <div class="my-2.5 border-t border-border-subtle"></div>
            {@render signOut("mobile-drawer")}
          {/if}
        </nav>
      {/if}
    {:else if data.admin?.status === "must_change_password"}
      <div class="border-t border-status-warning-border bg-status-warning-bg px-4 py-2 sm:hidden">
        <p class="font-mono text-xs font-medium text-status-warning-text">
          Password change required
        </p>
      </div>
    {:else if data.admin !== null}
      {assertNever(data.admin)}
    {/if}
  </header>

  {#if isMobileMenuOpen}
    <div
      aria-hidden="true"
      data-mobile-nav-backdrop
      class="fixed inset-0 z-20 bg-surface-overlay backdrop-blur-xs lg:hidden"
      onclick={() => closeMobileMenu(false)}
    ></div>
  {/if}

  <main
    id="main-content"
    tabindex="-1"
    inert={isModalOverlayOpen}
    class="mx-auto max-w-6xl scroll-mt-16 px-4 py-10 sm:px-6 lg:px-8 lg:py-12"
  >
    {@render children()}
  </main>

  {#if isQuickJumpOpen && overlay.kind === "quick-jump"}
    <div
      class="fixed inset-0 z-50 flex items-start justify-center bg-surface-overlay p-4
             backdrop-blur-xs [@media(min-height:36rem)]:pt-20"
      role="presentation"
      onclick={(event) => {
        if (event.target === event.currentTarget) {
          closeDialog(true);
        }
      }}
    >
      <div
        bind:this={dialogElement}
        id="quick-jump-dialog"
        tabindex="-1"
        role="dialog"
        aria-modal="true"
        aria-labelledby="quick-jump-title"
        class="flex max-h-full w-full max-w-lg flex-col overflow-y-auto overscroll-contain
               rounded-card border border-border-default bg-surface p-4 shadow-2xl"
      >
        <div class="flex items-center justify-between gap-3 border-b border-border-subtle pb-3">
          <h2 id="quick-jump-title" class="text-sm font-semibold text-fg-primary">Quick jump</h2>
          <div class="flex items-center gap-3">
            <span
              id="quick-jump-status"
              role="status"
              aria-live="polite"
              aria-atomic="true"
              class="font-mono text-xs text-fg-muted"
            >
              {quickJumpResultCount}
            </span>
            <Button
              variant="secondary"
              size="sm"
              aria-label="Close quick jump"
              onclick={() => closeDialog(true)}
            >
              Esc
            </Button>
          </div>
        </div>

        <div class="mt-3">
          <TextInput
            type="search"
            bind:value={overlay.query}
            oninput={() => {
              if (overlay.kind === "quick-jump") {
                overlay.selectedIndex = 0;
              }
            }}
            onkeydown={handleQuickJumpInputKeydown}
            placeholder="Jump to sections, loops, items, runs, or projects…"
            aria-label="Search sections, loops, items, runs, and projects"
            role="combobox"
            aria-expanded={unifiedQuickJumpItems.length > 0}
            aria-controls={unifiedQuickJumpItems.length > 0 ? "quick-jump-listbox" : undefined}
            aria-autocomplete="list"
            aria-activedescendant={activeQuickJumpOptionId}
            autocomplete="off"
          />
        </div>

        <div class="mt-3 max-h-80 min-h-12 overflow-y-auto">
          {#if unifiedQuickJumpItems.length === 0}
            <p class="px-3 py-6 text-center text-sm text-fg-muted">
              {remoteQuickJumpLoading ? "Searching…" : "No matching results."}
            </p>
          {:else}
            <ul id="quick-jump-listbox" role="listbox" aria-label="Quick jump results">
              {#each unifiedQuickJumpItems as item, index (item.id)}
                {@const selected = index === clampedQuickJumpIndex}
                <li role="none">
                  <a
                    id={`quick-jump-option-${index}`}
                    role="option"
                    tabindex="-1"
                    aria-selected={selected}
                    href={item.href}
                    data-selected={selected ? "true" : undefined}
                    onclick={(event) => handleQuickJumpLinkClick(event, item.href)}
                    onmouseenter={() => {
                      if (overlay.kind === "quick-jump") {
                        overlay.selectedIndex = index;
                      }
                    }}
                    class={[
                      "flex items-center justify-between gap-3 rounded-control px-3 py-2.5 text-sm",
                      "transition-colors",
                      selected
                        ? "bg-surface-elevated text-fg-primary"
                        : "text-fg-secondary hover:bg-surface-subtle hover:text-fg-primary",
                    ]}
                  >
                    <span class="flex min-w-0 items-center gap-2.5 font-medium">
                      <span
                        class="shrink-0 rounded-control border border-border-default
                               bg-surface-subtle px-1.5 py-0.5 font-mono text-[10px]
                               text-fg-secondary"
                      >
                        {item.badge}
                      </span>
                      <span class="truncate">{item.label}</span>
                      {#if item.subtitle}
                        <span class="truncate font-mono text-xs text-fg-muted">
                          {item.subtitle}
                        </span>
                      {/if}
                    </span>
                    {#if item.shortcut}
                      <kbd
                        class="shrink-0 rounded-control border border-border-default bg-canvas
                               px-1.5 py-0.5 font-mono text-[11px] text-fg-muted"
                      >
                        {item.shortcut}
                      </kbd>
                    {/if}
                  </a>
                </li>
              {/each}
            </ul>
          {/if}
        </div>

        <div
          aria-hidden="true"
          class="-mx-4 -mb-4 mt-3 flex flex-wrap items-center gap-x-4 gap-y-1 border-t
                 border-border-subtle bg-surface-subtle px-4 py-2.5 font-mono text-[11px]
                 text-fg-muted"
        >
          <span>↑↓ Move</span>
          <span>Home/End Jump</span>
          <span>Enter Open</span>
          <span>Esc Close</span>
        </div>
      </div>
    </div>
  {:else if isShortcutHelpOpen}
    <div
      class="fixed inset-0 z-50 flex items-center justify-center bg-surface-overlay p-4
             backdrop-blur-xs"
      role="presentation"
      onclick={(event) => {
        if (event.target === event.currentTarget) {
          closeDialog(true);
        }
      }}
    >
      <div
        bind:this={dialogElement}
        id="shortcut-help-dialog"
        tabindex="-1"
        role="dialog"
        aria-modal="true"
        aria-labelledby="shortcut-help-title"
        class="max-h-[calc(100dvh-2rem)] w-full max-w-lg overflow-y-auto overscroll-contain
               rounded-card border border-border-default bg-surface p-5 shadow-2xl"
      >
        <div class="flex items-center justify-between gap-3 border-b border-border-subtle pb-3">
          <h2 id="shortcut-help-title" class="text-base font-semibold text-fg-primary">
            Keyboard shortcuts
          </h2>
          <Button
            variant="secondary"
            size="sm"
            aria-label="Close keyboard shortcuts"
            onclick={() => closeDialog(true)}
          >
            Close
          </Button>
        </div>

        <div class="mt-4 space-y-4">
          <div class="space-y-2">
            <h3 class="font-mono text-xs font-semibold uppercase tracking-wider text-fg-muted">
              Global
            </h3>
            <dl class="space-y-1.5 text-sm">
              <div class="flex items-center justify-between gap-4">
                <dt class="text-fg-secondary">Quick jump to section</dt>
                <dd class="font-mono text-xs text-fg-primary">
                  <kbd class="rounded-control border border-border-default bg-canvas px-1.5 py-0.5">
                    Cmd/Ctrl+K
                  </kbd>
                </dd>
              </div>
              <div class="flex items-center justify-between gap-4">
                <dt class="text-fg-secondary">Open shortcut help</dt>
                <dd class="font-mono text-xs text-fg-primary">
                  <kbd class="rounded-control border border-border-default bg-canvas px-1.5 py-0.5">
                    ?
                  </kbd>
                </dd>
              </div>
              <div class="flex items-center justify-between gap-4">
                <dt class="text-fg-secondary">Close dialog or menu</dt>
                <dd class="font-mono text-xs text-fg-primary">
                  <kbd class="rounded-control border border-border-default bg-canvas px-1.5 py-0.5">
                    Esc
                  </kbd>
                </dd>
              </div>
            </dl>
          </div>

          <div class="space-y-2 border-t border-border-subtle pt-4">
            <h3 class="font-mono text-xs font-semibold uppercase tracking-wider text-fg-muted">
              Loops
            </h3>
            <dl class="space-y-1.5 text-sm">
              {#each LOOPS_SHORTCUTS as shortcut (shortcut.keys)}
                <div class="flex items-center justify-between gap-4">
                  <dt class="text-fg-secondary">{shortcut.label}</dt>
                  <dd class="font-mono text-xs text-fg-primary">
                    <kbd
                      class="rounded-control border border-border-default bg-canvas px-1.5 py-0.5"
                    >
                      {shortcut.keys}
                    </kbd>
                  </dd>
                </div>
              {/each}
            </dl>
          </div>

          <div class="space-y-2 border-t border-border-subtle pt-4">
            <h3 class="font-mono text-xs font-semibold uppercase tracking-wider text-fg-muted">
              Inbox and suggestions
            </h3>
            <dl class="space-y-1.5 text-sm">
              {#each INBOX_SHORTCUTS as shortcut (shortcut.keys)}
                <div class="flex items-center justify-between gap-4">
                  <dt class="text-fg-secondary">{shortcut.label}</dt>
                  <dd class="font-mono text-xs text-fg-primary">
                    <kbd
                      class="rounded-control border border-border-default bg-canvas px-1.5 py-0.5"
                    >
                      {shortcut.keys}
                    </kbd>
                  </dd>
                </div>
              {/each}
            </dl>
          </div>

          <div class="space-y-2 border-t border-border-subtle pt-4">
            <h3 class="font-mono text-xs font-semibold uppercase tracking-wider text-fg-muted">
              Run detail
            </h3>
            <dl class="space-y-1.5 text-sm">
              {#each RUN_DETAIL_SHORTCUTS as shortcut (shortcut.keys)}
                <div class="flex items-center justify-between gap-4">
                  <dt class="text-fg-secondary">{shortcut.label}</dt>
                  <dd class="font-mono text-xs text-fg-primary">
                    <kbd
                      class="rounded-control border border-border-default bg-canvas px-1.5 py-0.5"
                    >
                      {shortcut.keys}
                    </kbd>
                  </dd>
                </div>
              {/each}
            </dl>
          </div>

          <div class="space-y-2 border-t border-border-subtle pt-4">
            <h3 class="font-mono text-xs font-semibold uppercase tracking-wider text-fg-muted">
              Navigation chords
            </h3>
            <dl class="grid grid-cols-1 gap-x-6 gap-y-1.5 text-sm sm:grid-cols-2">
              {#each sections as section (section.href)}
                <div class="flex items-center justify-between gap-3">
                  <dt class="text-fg-secondary">{section.label}</dt>
                  <dd class="font-mono text-xs text-fg-primary">
                    <kbd
                      class="rounded-control border border-border-default bg-canvas px-1.5 py-0.5"
                    >
                      g {section.chordKey}
                    </kbd>
                  </dd>
                </div>
              {/each}
            </dl>
          </div>
        </div>
      </div>
    </div>
  {/if}
</div>
