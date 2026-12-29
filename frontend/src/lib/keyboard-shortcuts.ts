import { assertInvariant } from "$lib/invariant";

export type NavSectionIcon =
  | "loops"
  | "inbox"
  | "runs"
  | "projects"
  | "machines"
  | "schedule"
  | "performance"
  | "data-sources"
  | "admin";

export type NavSectionHref =
  | "/loops"
  | "/inbox"
  | "/runs"
  | "/projects"
  | "/machines"
  | "/schedule"
  | "/performance"
  | "/data-sources"
  | "/admin";

export type NavChordKey = "l" | "b" | "r" | "p" | "m" | "s" | "f" | "d" | "a";

export type NavSectionTier = "primary" | "secondary";

export interface NavSection {
  href: NavSectionHref;
  label: string;
  icon: NavSectionIcon;
  tier: NavSectionTier;
  chordKey: NavChordKey;
  keywords: readonly string[];
  owns: (id: string) => boolean;
}

export const CHORD_TIMEOUT_MS = 1000;
export const CHORD_TIMEOUT_MS_MAX = 10_000;
export const NAV_SECTIONS_MAX = 32;
export const EXTERNAL_MODAL_ELEMENTS_MAX = 64;
export const SCROLL_LOCK_DEPTH_MAX = 16;

const LOWERCASE_CHORD_KEY_PATTERN = /^[a-z]$/;

export const NAV_SECTIONS: readonly NavSection[] = [
  {
    href: "/loops",
    label: "Loops",
    icon: "loops",
    tier: "primary",
    chordKey: "l",
    keywords: ["home", "dashboard", "reliability", "sentinel", "ci speed", "standing checks"],
    owns: (id: string) => id === "/" || id === "/loops" || id.startsWith("/loops/"),
  },
  {
    href: "/inbox",
    label: "Inbox",
    icon: "inbox",
    tier: "primary",
    chordKey: "b",
    keywords: [
      "suggestions",
      "review",
      "sentinel",
      "findings",
      "insights",
      "alerts",
      "act now",
      "queue",
    ],
    owns: (id: string) => id === "/inbox" || id.startsWith("/inbox/"),
  },
  {
    href: "/runs",
    label: "Runs",
    icon: "runs",
    tier: "primary",
    chordKey: "r",
    keywords: ["builds", "jobs", "logs"],
    owns: (id: string) => id === "/runs" || id.startsWith("/runs/"),
  },
  {
    href: "/projects",
    label: "Projects",
    icon: "projects",
    tier: "primary",
    chordKey: "p",
    keywords: ["repos", "repositories", "flakes"],
    owns: (id: string) => id === "/projects" || id.startsWith("/projects/"),
  },
  {
    href: "/machines",
    label: "Machines",
    icon: "machines",
    tier: "primary",
    chordKey: "m",
    keywords: ["workers", "hosts", "nodes"],
    owns: (id: string) => id === "/machines",
  },
  {
    href: "/schedule",
    label: "Schedule",
    icon: "schedule",
    tier: "secondary",
    chordKey: "s",
    keywords: ["cron", "calendar", "slots"],
    owns: (id: string) => id === "/schedule" || id.startsWith("/schedule/"),
  },
  {
    href: "/performance",
    label: "Performance",
    icon: "performance",
    tier: "secondary",
    chordKey: "f",
    keywords: ["benchmarks", "trends", "metrics"],
    owns: (id: string) => id === "/performance",
  },
  {
    href: "/data-sources",
    label: "Data sources",
    icon: "data-sources",
    tier: "secondary",
    chordKey: "d",
    keywords: ["grafana", "loki", "prometheus", "tempo", "observability"],
    owns: (id: string) => id === "/data-sources",
  },
  {
    href: "/admin",
    label: "Admin",
    icon: "admin",
    tier: "secondary",
    chordKey: "a",
    keywords: ["settings", "security", "passkeys", "totp", "permissions"],
    owns: (id: string) => id === "/admin" || id.startsWith("/admin/"),
  },
];

export const PRIMARY_NAV_SECTIONS: readonly NavSection[] = NAV_SECTIONS.filter(
  (section) => section.tier === "primary",
);

export const SECONDARY_NAV_SECTIONS: readonly NavSection[] = NAV_SECTIONS.filter(
  (section) => section.tier === "secondary",
);

assertInvariant(PRIMARY_NAV_SECTIONS.length > 0, "PRIMARY_NAV_SECTIONS must not be empty");
assertInvariant(SECONDARY_NAV_SECTIONS.length > 0, "SECONDARY_NAV_SECTIONS must not be empty");
assertInvariant(
  PRIMARY_NAV_SECTIONS.length + SECONDARY_NAV_SECTIONS.length === NAV_SECTIONS.length,
  "primary and secondary nav tiers must partition NAV_SECTIONS",
);

function buildChordRouteMap(sections: readonly NavSection[]): ReadonlyMap<string, NavSectionHref> {
  assertInvariant(sections.length > 0, "NAV_SECTIONS must not be empty");
  assertInvariant(
    sections.length <= NAV_SECTIONS_MAX,
    `NAV_SECTIONS length ${sections.length} exceeds ${NAV_SECTIONS_MAX}`,
  );
  const seenHrefs = new Set<string>();
  const routes = new Map<string, NavSectionHref>();
  for (const section of sections) {
    assertInvariant(section.label.trim().length > 0, `empty label for ${section.href}`);
    assertInvariant(
      section.href.startsWith("/"),
      `section href must start with /: ${section.href}`,
    );
    assertInvariant(!seenHrefs.has(section.href), `duplicate section href: ${section.href}`);
    assertInvariant(
      LOWERCASE_CHORD_KEY_PATTERN.test(section.chordKey),
      `invalid chordKey for ${section.href}: ${section.chordKey}`,
    );
    assertInvariant(!routes.has(section.chordKey), `duplicate chordKey: ${section.chordKey}`);
    seenHrefs.add(section.href);
    routes.set(section.chordKey, section.href);
  }
  assertInvariant(routes.size === sections.length, "chord route count must match NAV_SECTIONS");
  return routes;
}

const CHORD_ROUTES = buildChordRouteMap(NAV_SECTIONS);

const EDITABLE_TAGS = new Set(["INPUT", "TEXTAREA", "SELECT", "OPTION"]);
const FORM_CONTROL_ANCESTOR_SELECTOR = "input, textarea, select";
const EDITABLE_ANCESTOR_SELECTOR =
  "input, textarea, select, [contenteditable=''], [contenteditable='true'], " +
  "[contenteditable='plaintext-only']";
export const EXTERNAL_MODAL_SELECTOR = 'dialog[open], [aria-modal="true"]';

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

export interface ModalQueryRootLike {
  querySelectorAll(selector: string): Iterable<unknown> | ArrayLike<unknown>;
}

export function hasExternalOpenDialog(
  root: ModalQueryRootLike | null | undefined,
  ownDialog: unknown,
): boolean {
  if (!root) {
    return false;
  }
  const modals = Array.from(root.querySelectorAll(EXTERNAL_MODAL_SELECTOR));
  const limit = Math.min(modals.length, EXTERNAL_MODAL_ELEMENTS_MAX);
  for (let index = 0; index < limit; index += 1) {
    if (modals[index] !== ownDialog) {
      return true;
    }
  }
  return modals.length > EXTERNAL_MODAL_ELEMENTS_MAX;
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
  if (typeof el.closest === "function") {
    const selector =
      el.isContentEditable === false ? FORM_CONTROL_ANCESTOR_SELECTOR : EDITABLE_ANCESTOR_SELECTOR;
    if (el.closest(selector) != null) {
      return true;
    }
  }
  return false;
}

export function filterQuickJumpSections(
  sections: readonly NavSection[],
  query: string,
): NavSection[] {
  assertInvariant(
    sections.length <= NAV_SECTIONS_MAX,
    `sections length ${sections.length} exceeds ${NAV_SECTIONS_MAX}`,
  );
  assertInvariant(typeof query === "string", "query must be a string");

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

export function resolveQuickJumpOptionIndex(
  currentIndex: number | null,
  count: number,
  key: string,
): number | null {
  assertInvariant(Number.isInteger(count), `count must be an integer, got ${count}`);
  assertInvariant(count >= 0, `count must be non-negative, got ${count}`);
  assertInvariant(typeof key === "string", "key must be a string");
  if (currentIndex !== null) {
    assertInvariant(
      Number.isInteger(currentIndex),
      `currentIndex must be an integer or null, got ${currentIndex}`,
    );
    assertInvariant(
      currentIndex >= 0,
      `currentIndex must be non-negative or null, got ${currentIndex}`,
    );
  }
  if (count === 0) {
    return null;
  }
  let nextIndex: number | null = null;
  if (key === "ArrowDown") {
    nextIndex = currentIndex === null ? 0 : (Math.min(currentIndex, count - 1) + 1) % count;
  } else if (key === "ArrowUp") {
    nextIndex =
      currentIndex === null ? count - 1 : (Math.min(currentIndex, count - 1) - 1 + count) % count;
  } else if (key === "Home") {
    nextIndex = 0;
  } else if (key === "End") {
    nextIndex = count - 1;
  }
  if (nextIndex !== null) {
    assertInvariant(nextIndex >= 0, `resolved option index must be >= 0, got ${nextIndex}`);
    assertInvariant(
      nextIndex < count,
      `resolved option index ${nextIndex} out of bounds for ${count}`,
    );
  }
  return nextIndex;
}

export function formatQuickJumpResultCount(count: number, query: string): string {
  assertInvariant(Number.isInteger(count), `count must be an integer, got ${count}`);
  assertInvariant(count >= 0, `count must be non-negative, got ${count}`);
  assertInvariant(typeof query === "string", "query must be a string");
  if (query.trim().length > 0) {
    return `${count} matching`;
  }
  return count === 1 ? "1 section" : `${count} sections`;
}

export interface ScrollLockElementLike {
  style: { overflow: string };
}

export interface ScrollLockDocumentLike {
  documentElement?: ScrollLockElementLike | null;
  body?: ScrollLockElementLike | null;
}

interface DocumentScrollLockEntry {
  count: number;
  html: ScrollLockElementLike | null;
  body: ScrollLockElementLike | null;
  prevHtmlOverflow: string;
  prevBodyOverflow: string;
}

const activeDocumentScrollLocks = new WeakMap<ScrollLockDocumentLike, DocumentScrollLockEntry>();

export function lockDocumentScroll(doc: ScrollLockDocumentLike | null | undefined): () => void {
  if (!doc) {
    return () => {};
  }
  let entry = activeDocumentScrollLocks.get(doc);
  if (entry === undefined) {
    const html = doc.documentElement ?? null;
    const body = doc.body ?? null;
    entry = {
      count: 1,
      html,
      body,
      prevHtmlOverflow: html ? html.style.overflow : "",
      prevBodyOverflow: body ? body.style.overflow : "",
    };
    activeDocumentScrollLocks.set(doc, entry);
  } else {
    assertInvariant(entry.count >= 1, `scroll lock count must be >= 1, got ${entry.count}`);
    assertInvariant(
      entry.count < SCROLL_LOCK_DEPTH_MAX,
      `scroll lock depth reached limit ${SCROLL_LOCK_DEPTH_MAX}`,
    );
    entry.count += 1;
  }
  if (entry.html) {
    entry.html.style.overflow = "hidden";
  }
  if (entry.body) {
    entry.body.style.overflow = "hidden";
  }
  let released = false;
  return () => {
    if (released) {
      return;
    }
    released = true;
    const current = activeDocumentScrollLocks.get(doc);
    assertInvariant(current !== undefined, "releasing scroll lock with no active document entry");
    assertInvariant(current.count >= 1, `scroll lock count must be >= 1, got ${current.count}`);
    current.count -= 1;
    if (current.count === 0) {
      activeDocumentScrollLocks.delete(doc);
      if (current.html) {
        current.html.style.overflow = current.prevHtmlOverflow;
      }
      if (current.body) {
        current.body.style.overflow = current.prevBodyOverflow;
      }
    }
  };
}

export interface KeyboardShortcutRouterOptions<TimerId = ReturnType<typeof setTimeout>> {
  isEnabled: () => boolean;
  hasOpenDialog: () => boolean;
  onNavigate: (href: NavSectionHref) => void;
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

type ChordRouterState<TimerId> =
  | { kind: "idle" }
  | { kind: "chord-g"; generation: number; timerId: TimerId }
  | { kind: "disposed" };

export function createKeyboardShortcutRouter<TimerId = ReturnType<typeof setTimeout>>(
  options: KeyboardShortcutRouterOptions<TimerId>,
): KeyboardShortcutRouter {
  const chordTimeoutMs = options.chordTimeoutMs ?? CHORD_TIMEOUT_MS;
  assertInvariant(
    Number.isFinite(chordTimeoutMs),
    `chordTimeoutMs must be finite: ${chordTimeoutMs}`,
  );
  assertInvariant(chordTimeoutMs > 0, `chordTimeoutMs must be positive: ${chordTimeoutMs}`);
  assertInvariant(
    chordTimeoutMs <= CHORD_TIMEOUT_MS_MAX,
    `chordTimeoutMs ${chordTimeoutMs} exceeds ${CHORD_TIMEOUT_MS_MAX}`,
  );
  assertInvariant(
    (options.scheduleTimeout === undefined) === (options.clearScheduledTimeout === undefined),
    "scheduleTimeout and clearScheduledTimeout must both be provided or both omitted",
  );

  const scheduleTimeout =
    options.scheduleTimeout ??
    ((callback: () => void, delayMs: number) => setTimeout(callback, delayMs) as TimerId);
  const clearScheduledTimeout =
    options.clearScheduledTimeout ??
    ((id: TimerId) => {
      clearTimeout(id as ReturnType<typeof setTimeout>);
    });

  let state: ChordRouterState<TimerId> = { kind: "idle" };
  let nextGeneration = 1;

  function clearChord() {
    if (state.kind === "chord-g") {
      const timerId = state.timerId;
      state = { kind: "idle" };
      clearScheduledTimeout(timerId);
    }
  }

  function handleKeydown(event: KeyboardEventLike): boolean {
    if (state.kind === "disposed" || event.defaultPrevented || event.isComposing) {
      return false;
    }
    if (!options.isEnabled()) {
      clearChord();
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
      if (state.kind === "chord-g") {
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

    if (state.kind === "chord-g") {
      if (event.repeat && lowerKey === "g") {
        return false;
      }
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
      const generation = nextGeneration;
      nextGeneration += 1;
      let firedSynchronously = false;
      const timerId = scheduleTimeout(() => {
        firedSynchronously = true;
        if (state.kind === "chord-g" && state.generation === generation) {
          state = { kind: "idle" };
        }
      }, chordTimeoutMs);
      if (!firedSynchronously && state.kind === "idle") {
        state = { kind: "chord-g", generation, timerId };
      }
      return true;
    }

    return false;
  }

  return {
    handleKeydown,
    isChordPending: () => state.kind === "chord-g",
    reset: clearChord,
    dispose: () => {
      clearChord();
      state = { kind: "disposed" };
    },
  };
}

export const FOCUSABLE_SELECTOR = [
  'a[href]:not([tabindex="-1"]):not([hidden])',
  'button:not([disabled]):not([tabindex="-1"]):not([hidden])',
  'input:not([disabled]):not([type="hidden"]):not([tabindex="-1"]):not([hidden])',
  'select:not([disabled]):not([tabindex="-1"]):not([hidden])',
  'textarea:not([disabled]):not([tabindex="-1"]):not([hidden])',
  '[tabindex]:not([tabindex="-1"]):not([hidden])',
].join(", ");

export interface FocusableElementLike {
  focus(): void;
}

export interface FocusContainerLike<T extends FocusableElementLike = FocusableElementLike> {
  querySelectorAll(selector: string): Iterable<T> | ArrayLike<T>;
}

export interface NodeContainsLike {
  contains(node: unknown): boolean;
}

export function getFocusableElements<T extends FocusableElementLike>(
  container: FocusContainerLike<T> | null | undefined,
): T[] {
  if (!container) {
    return [];
  }
  return Array.from(container.querySelectorAll(FOCUSABLE_SELECTOR));
}

export function resolveMenuTabFocusTarget<T extends FocusableElementLike>(
  container: FocusContainerLike<T> | null | undefined,
  trigger: T | null | undefined,
  menuElement: NodeContainsLike | null | undefined,
  shiftKey: boolean,
): T | null {
  if (!trigger) {
    return null;
  }
  if (shiftKey) {
    return trigger;
  }
  const focusables = getFocusableElements(container).filter(
    (element) => !menuElement?.contains(element),
  );
  const triggerIndex = focusables.indexOf(trigger);
  if (triggerIndex < 0) {
    return trigger;
  }
  return focusables[triggerIndex + 1] ?? trigger;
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
  assertInvariant(first !== undefined, "non-empty focusables must have a first element");
  assertInvariant(last !== undefined, "non-empty focusables must have a last element");
  const currentIndex = focusables.indexOf(activeElement as T);
  assertInvariant(currentIndex >= -1, `focus index must be >= -1, got ${currentIndex}`);
  assertInvariant(
    currentIndex < focusables.length,
    `focus index ${currentIndex} out of bounds for ${focusables.length}`,
  );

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
