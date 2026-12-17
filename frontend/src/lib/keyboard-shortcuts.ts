export type NavSectionIcon =
  | "overview"
  | "projects"
  | "machines"
  | "runs"
  | "schedule"
  | "performance"
  | "insights"
  | "sentinel"
  | "admin";

export interface NavSection {
  href: string;
  label: string;
  icon: NavSectionIcon;
  chordKey: string;
  keywords: readonly string[];
  owns: (id: string) => boolean;
}

export const CHORD_TIMEOUT_MS = 1000;

export const NAV_SECTIONS: readonly NavSection[] = [
  {
    href: "/",
    label: "Overview",
    icon: "overview",
    chordKey: "o",
    keywords: ["home", "dashboard", "summary"],
    owns: (id: string) => id === "/",
  },
  {
    href: "/projects",
    label: "Projects",
    icon: "projects",
    chordKey: "p",
    keywords: ["repos", "repositories", "flakes"],
    owns: (id: string) => id === "/projects" || id.startsWith("/projects/"),
  },
  {
    href: "/machines",
    label: "Machines",
    icon: "machines",
    chordKey: "m",
    keywords: ["workers", "hosts", "nodes"],
    owns: (id: string) => id === "/machines",
  },
  {
    href: "/runs",
    label: "Runs",
    icon: "runs",
    chordKey: "r",
    keywords: ["builds", "jobs", "logs"],
    owns: (id: string) => id === "/runs" || id.startsWith("/runs/"),
  },
  {
    href: "/schedule",
    label: "Schedule",
    icon: "schedule",
    chordKey: "s",
    keywords: ["cron", "calendar", "slots"],
    owns: (id: string) => id === "/schedule" || id.startsWith("/schedule/"),
  },
  {
    href: "/performance",
    label: "Performance",
    icon: "performance",
    chordKey: "f",
    keywords: ["benchmarks", "trends", "metrics"],
    owns: (id: string) => id === "/performance",
  },
  {
    href: "/insights",
    label: "Insights",
    icon: "insights",
    chordKey: "i",
    keywords: ["analysis", "findings", "reports"],
    owns: (id: string) => id === "/insights" || id.startsWith("/insights/"),
  },
  {
    href: "/sentinel",
    label: "Sentinel",
    icon: "sentinel",
    chordKey: "n",
    keywords: ["alerts", "inbox", "sweeps"],
    owns: (id: string) => id === "/sentinel" || id.startsWith("/sentinel/"),
  },
  {
    href: "/admin",
    label: "Admin",
    icon: "admin",
    chordKey: "a",
    keywords: ["settings", "security", "passkeys", "totp", "permissions"],
    owns: (id: string) => id === "/admin" || id.startsWith("/admin/"),
  },
];

const CHORD_ROUTES = new Map<string, string>(
  NAV_SECTIONS.map((section) => [section.chordKey, section.href]),
);

const EDITABLE_TAGS = new Set(["INPUT", "TEXTAREA", "SELECT"]);
const EDITABLE_ANCESTOR_SELECTOR =
  "input, textarea, select, [contenteditable=''], [contenteditable='true'], " +
  "[contenteditable='plaintext-only']";

export interface EventTargetLike {
  tagName?: unknown;
  isContentEditable?: unknown;
  contentEditable?: unknown;
  closest?: (selector: string) => unknown;
}

export interface KeyboardEventLike {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  defaultPrevented: boolean;
  repeat?: boolean;
  isComposing?: boolean;
  target: EventTargetLike | EventTarget | null;
  preventDefault(): void;
}

export function isEditableTarget(target: EventTargetLike | EventTarget | null): boolean {
  if (!target || typeof target !== "object") {
    return false;
  }
  const el = target as EventTargetLike;
  if (typeof el.tagName === "string" && EDITABLE_TAGS.has(el.tagName.toUpperCase())) {
    return true;
  }
  if (el.isContentEditable === true) {
    return true;
  }
  if (
    typeof el.contentEditable === "string" &&
    (el.contentEditable === "" ||
      el.contentEditable.toLowerCase() === "true" ||
      el.contentEditable.toLowerCase() === "plaintext-only")
  ) {
    return true;
  }
  if (typeof el.closest === "function" && el.closest(EDITABLE_ANCESTOR_SELECTOR) !== null) {
    return true;
  }
  return false;
}

export function filterQuickJumpSections(
  sections: readonly NavSection[],
  query: string,
): NavSection[] {
  const normalized = query.trim().toLowerCase();
  if (normalized.length === 0) {
    return [...sections];
  }
  return sections.filter((section) => {
    if (section.label.toLowerCase().includes(normalized)) {
      return true;
    }
    if (section.href.toLowerCase().includes(normalized)) {
      return true;
    }
    if (`g ${section.chordKey}`.includes(normalized)) {
      return true;
    }
    return section.keywords.some((keyword) => keyword.toLowerCase().includes(normalized));
  });
}

export interface KeyboardShortcutRouterOptions<TimerId = ReturnType<typeof setTimeout>> {
  isEnabled: () => boolean;
  hasOpenDialog: () => boolean;
  onNavigate: (href: string) => void;
  onToggleQuickJump: () => void;
  onOpenShortcutHelp: () => void;
  onEscape?: () => boolean;
  chordTimeoutMs?: number;
  scheduleTimeout?: (callback: () => void, delayMs: number) => TimerId;
  clearScheduledTimeout?: (id: TimerId) => void;
}

export interface KeyboardShortcutRouter {
  handleKeydown: (event: KeyboardEventLike) => boolean;
  isChordPending: () => boolean;
  reset: () => void;
  dispose: () => void;
}

export function createKeyboardShortcutRouter<TimerId = ReturnType<typeof setTimeout>>(
  options: KeyboardShortcutRouterOptions<TimerId>,
): KeyboardShortcutRouter {
  const chordTimeoutMs = options.chordTimeoutMs ?? CHORD_TIMEOUT_MS;
  const scheduleTimeout =
    options.scheduleTimeout ??
    ((callback: () => void, delayMs: number) => setTimeout(callback, delayMs) as TimerId);
  const clearScheduledTimeout =
    options.clearScheduledTimeout ??
    ((id: TimerId) => {
      clearTimeout(id as ReturnType<typeof setTimeout>);
    });

  let pendingChord: "g" | null = null;
  let chordTimer: TimerId | undefined;
  let disposed = false;

  function clearChord() {
    pendingChord = null;
    if (chordTimer !== undefined) {
      clearScheduledTimeout(chordTimer);
      chordTimer = undefined;
    }
  }

  function handleKeydown(event: KeyboardEventLike): boolean {
    if (disposed || event.defaultPrevented || event.isComposing || !options.isEnabled()) {
      return false;
    }

    const lowerKey = event.key.toLowerCase();

    if ((event.metaKey || event.ctrlKey) && !event.altKey && lowerKey === "k") {
      if (event.repeat) {
        return false;
      }
      clearChord();
      event.preventDefault();
      options.onToggleQuickJump();
      return true;
    }

    if (event.key === "Escape") {
      if (options.onEscape?.()) {
        clearChord();
        event.preventDefault();
        return true;
      }
      if (pendingChord !== null) {
        clearChord();
        event.preventDefault();
        return true;
      }
      return false;
    }

    if (options.hasOpenDialog() || isEditableTarget(event.target)) {
      clearChord();
      return false;
    }

    if (event.ctrlKey || event.metaKey || event.altKey) {
      clearChord();
      return false;
    }

    if (event.key === "?") {
      if (event.repeat) {
        return false;
      }
      clearChord();
      event.preventDefault();
      options.onOpenShortcutHelp();
      return true;
    }

    if (event.shiftKey) {
      clearChord();
      return false;
    }

    if (pendingChord === "g") {
      const targetHref = CHORD_ROUTES.get(lowerKey);
      clearChord();
      if (targetHref !== undefined) {
        event.preventDefault();
        options.onNavigate(targetHref);
        return true;
      }
      return false;
    }

    if (lowerKey === "g") {
      if (event.repeat) {
        return false;
      }
      pendingChord = "g";
      chordTimer = scheduleTimeout(() => {
        pendingChord = null;
        chordTimer = undefined;
      }, chordTimeoutMs);
      return true;
    }

    return false;
  }

  return {
    handleKeydown,
    isChordPending: () => pendingChord !== null,
    reset: clearChord,
    dispose: () => {
      disposed = true;
      clearChord();
    },
  };
}

export const FOCUSABLE_SELECTOR = [
  "a[href]",
  "button:not([disabled])",
  "input:not([disabled])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  '[tabindex]:not([tabindex="-1"])',
].join(", ");

export interface FocusableElementLike {
  focus(): void;
}

export interface FocusContainerLike<T extends FocusableElementLike = FocusableElementLike> {
  querySelectorAll(selector: string): Iterable<T> | ArrayLike<T>;
}

export function getFocusableElements<T extends FocusableElementLike>(
  container: FocusContainerLike<T> | null | undefined,
): T[] {
  if (!container) {
    return [];
  }
  return Array.from(container.querySelectorAll(FOCUSABLE_SELECTOR));
}

export function trapFocusInContainer<T extends FocusableElementLike>(
  event: Pick<KeyboardEventLike, "key" | "shiftKey" | "preventDefault">,
  container: FocusContainerLike<T> | null | undefined,
  activeElement: unknown,
): boolean {
  if (event.key !== "Tab") {
    return false;
  }
  const focusables = getFocusableElements(container);
  if (focusables.length === 0) {
    return false;
  }
  const first = focusables[0];
  const last = focusables[focusables.length - 1];
  const currentIndex = focusables.indexOf(activeElement as T);

  if (event.shiftKey) {
    if (currentIndex <= 0) {
      event.preventDefault();
      last.focus();
      return true;
    }
    return false;
  }

  if (currentIndex === -1 || currentIndex >= focusables.length - 1) {
    event.preventDefault();
    first.focus();
    return true;
  }

  return false;
}
