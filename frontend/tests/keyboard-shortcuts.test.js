import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("../src/lib/keyboard-shortcuts")} */
let shortcuts;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  shortcuts = /** @type {typeof import("../src/lib/keyboard-shortcuts")} */ (
    await vite.ssrLoadModule("/src/lib/keyboard-shortcuts.ts")
  );
});

after(async () => {
  if (vite !== undefined) {
    await vite.close();
  }
});

/**
 * @param {string} key
 * @param {Partial<import("../src/lib/keyboard-shortcuts").KeyboardEventLike>} [overrides]
 */
function createKeyEvent(key, overrides = {}) {
  let prevented = false;
  return {
    key,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    defaultPrevented: false,
    repeat: false,
    isComposing: false,
    target: { tagName: "BODY", isContentEditable: false, closest: () => null },
    ...overrides,
    preventDefault() {
      prevented = true;
    },
    get prevented() {
      return prevented;
    },
  };
}

function createFakeTimers() {
  let nextId = 1;
  /** @type {Map<number, { callback: () => void; delayMs: number }>} */
  const scheduled = new Map();
  return {
    scheduled,
    /**
     * @param {() => void} callback
     * @param {number} delayMs
     */
    scheduleTimeout(callback, delayMs) {
      const id = nextId;
      nextId += 1;
      scheduled.set(id, { callback, delayMs });
      return id;
    },
    /** @param {number} id */
    clearScheduledTimeout(id) {
      scheduled.delete(id);
    },
    fireAll() {
      const entries = [...scheduled.entries()];
      scheduled.clear();
      for (const [, entry] of entries) {
        entry.callback();
      }
    },
  };
}

describe("keyboard shortcut router", () => {
  it("routes each g-chord to its section, and none to a page that is gone", () => {
    const expectedChords = [
      ["l", "/loops"],
      ["b", "/inbox"],
      ["r", "/runs"],
      ["p", "/projects"],
      ["m", "/machines"],
      ["s", "/schedule"],
      ["f", "/performance"],
      ["d", "/data-sources"],
      ["a", "/admin"],
    ];

    const timers = createFakeTimers();
    /** @type {string[]} */
    const navigated = [];
    const router = shortcuts.createKeyboardShortcutRouter({
      isEnabled: () => true,
      hasOpenDialog: () => false,
      onNavigate: (href) => navigated.push(href),
      onToggleQuickJump: () => assert.fail("unexpected quick-jump toggle"),
      onOpenShortcutHelp: () => assert.fail("unexpected shortcut-help open"),
      scheduleTimeout: timers.scheduleTimeout,
      clearScheduledTimeout: timers.clearScheduledTimeout,
    });

    for (const [secondKey, expectedHref] of expectedChords) {
      const gEvent = createKeyEvent("g");
      assert.equal(router.handleKeydown(gEvent), true);
      assert.equal(router.isChordPending(), true);
      assert.equal(gEvent.prevented, false);

      const targetEvent = createKeyEvent(secondKey);
      assert.equal(router.handleKeydown(targetEvent), true);
      assert.equal(router.isChordPending(), false);
      assert.equal(targetEvent.prevented, true);
      assert.equal(navigated[navigated.length - 1], expectedHref);
    }

    for (const goneKey of ["i", "n"]) {
      router.handleKeydown(createKeyEvent("g"));
      router.handleKeydown(createKeyEvent(goneKey));
    }
    assert.equal(navigated.length, expectedChords.length);
    assert.equal(expectedChords.length, shortcuts.NAV_SECTIONS.length);
    assert.equal(timers.scheduled.size, 0);
  });

  it("expires pending g-chords after timeout and cancels on Escape or invalid key", () => {
    const timers = createFakeTimers();
    /** @type {string[]} */
    const navigated = [];
    const router = shortcuts.createKeyboardShortcutRouter({
      isEnabled: () => true,
      hasOpenDialog: () => false,
      onNavigate: (href) => navigated.push(href),
      onToggleQuickJump: () => {},
      onOpenShortcutHelp: () => {},
      scheduleTimeout: timers.scheduleTimeout,
      clearScheduledTimeout: timers.clearScheduledTimeout,
    });

    router.handleKeydown(createKeyEvent("g"));
    assert.equal(router.isChordPending(), true);
    timers.fireAll();
    assert.equal(router.isChordPending(), false);
    assert.equal(router.handleKeydown(createKeyEvent("r")), false);
    assert.deepEqual(navigated, []);

    router.handleKeydown(createKeyEvent("g"));
    const escEvent = createKeyEvent("Escape");
    assert.equal(router.handleKeydown(escEvent), true);
    assert.equal(escEvent.prevented, true);
    assert.equal(router.isChordPending(), false);

    router.handleKeydown(createKeyEvent("g"));
    assert.equal(router.handleKeydown(createKeyEvent("z")), false);
    assert.equal(router.isChordPending(), false);
    assert.deepEqual(navigated, []);
  });

  it("opens quick-jump on Cmd+K / Ctrl+K and shortcut help on ?", () => {
    let quickJumpToggles = 0;
    let helpOpens = 0;
    const router = shortcuts.createKeyboardShortcutRouter({
      isEnabled: () => true,
      hasOpenDialog: () => false,
      onNavigate: () => {},
      onToggleQuickJump: () => {
        quickJumpToggles += 1;
      },
      onOpenShortcutHelp: () => {
        helpOpens += 1;
      },
    });

    const cmdK = createKeyEvent("k", { metaKey: true });
    assert.equal(router.handleKeydown(cmdK), true);
    assert.equal(cmdK.prevented, true);

    const ctrlK = createKeyEvent("K", { ctrlKey: true, shiftKey: true });
    assert.equal(router.handleKeydown(ctrlK), true);
    assert.equal(ctrlK.prevented, true);
    assert.equal(quickJumpToggles, 2);

    const help = createKeyEvent("?", { shiftKey: true });
    assert.equal(router.handleKeydown(help), true);
    assert.equal(help.prevented, true);
    assert.equal(helpOpens, 1);
  });

  it("ignores single-key and chord shortcuts in editable targets but allows Cmd/Ctrl+K", () => {
    let quickJumpToggles = 0;
    let helpOpens = 0;
    /** @type {string[]} */
    const navigated = [];

    const router = shortcuts.createKeyboardShortcutRouter({
      isEnabled: () => true,
      hasOpenDialog: () => false,
      onNavigate: (href) => navigated.push(href),
      onToggleQuickJump: () => {
        quickJumpToggles += 1;
      },
      onOpenShortcutHelp: () => {
        helpOpens += 1;
      },
    });

    const editableTargets = [
      { tagName: "INPUT" },
      { tagName: "TEXTAREA" },
      { tagName: "SELECT" },
      { tagName: "DIV", isContentEditable: true },
      { tagName: "SPAN", closest: () => ({ tagName: "DIV" }) },
    ];

    for (const target of editableTargets) {
      assert.equal(shortcuts.isEditableTarget(target), true);
      assert.equal(router.handleKeydown(createKeyEvent("?", { shiftKey: true, target })), false);
      assert.equal(router.handleKeydown(createKeyEvent("g", { target })), false);
      assert.equal(router.handleKeydown(createKeyEvent("r", { target })), false);
    }

    assert.equal(helpOpens, 0);
    assert.deepEqual(navigated, []);

    const cmdKInInput = createKeyEvent("k", { ctrlKey: true, target: { tagName: "INPUT" } });
    assert.equal(router.handleKeydown(cmdKInInput), true);
    assert.equal(quickJumpToggles, 1);
  });

  it("filters quick-jump sections by label, route, chord, and keywords", () => {
    assert.equal(
      shortcuts.filterQuickJumpSections(shortcuts.NAV_SECTIONS, "").length,
      shortcuts.NAV_SECTIONS.length,
    );
    assert.deepEqual(
      shortcuts.filterQuickJumpSections(shortcuts.NAV_SECTIONS, "runs").map((s) => s.href),
      ["/runs"],
    );
    assert.deepEqual(
      shortcuts.filterQuickJumpSections(shortcuts.NAV_SECTIONS, "g b").map((s) => s.href),
      ["/inbox"],
    );
    assert.deepEqual(
      shortcuts.filterQuickJumpSections(shortcuts.NAV_SECTIONS, "workers").map((s) => s.href),
      ["/machines"],
    );
    assert.deepEqual(
      shortcuts.filterQuickJumpSections(shortcuts.NAV_SECTIONS, "sentinel").map((s) => s.href),
      ["/loops", "/inbox"],
    );
    assert.deepEqual(
      shortcuts.filterQuickJumpSections(shortcuts.NAV_SECTIONS, "insights").map((s) => s.href),
      ["/inbox"],
    );
    assert.deepEqual(
      shortcuts.filterQuickJumpSections(shortcuts.NAV_SECTIONS, "g l").map((s) => s.href),
      ["/loops"],
    );
    assert.deepEqual(shortcuts.filterQuickJumpSections(shortcuts.NAV_SECTIONS, "nonexistent"), []);
  });

  it("traps Tab and Shift+Tab inside a focusable container", () => {
    /** @type {string[]} */
    const focused = [];
    const first = {
      focus() {
        focused.push("first");
      },
    };
    const middle = {
      focus() {
        focused.push("middle");
      },
    };
    const last = {
      focus() {
        focused.push("last");
      },
    };
    const container = {
      querySelectorAll: () => [first, middle, last],
    };

    const tabOnLast = createKeyEvent("Tab");
    assert.equal(shortcuts.trapFocusInContainer(tabOnLast, container, last), true);
    assert.equal(tabOnLast.prevented, true);

    const shiftTabOnFirst = createKeyEvent("Tab", { shiftKey: true });
    assert.equal(shortcuts.trapFocusInContainer(shiftTabOnFirst, container, first), true);
    assert.equal(shiftTabOnFirst.prevented, true);

    const tabOnMiddle = createKeyEvent("Tab");
    assert.equal(shortcuts.trapFocusInContainer(tabOnMiddle, container, middle), false);
    assert.equal(tabOnMiddle.prevented, false);

    assert.deepEqual(focused, ["first", "last"]);

    const singleContainer = { querySelectorAll: () => [first] };
    const tabOnSingle = createKeyEvent("Tab");
    assert.equal(shortcuts.trapFocusInContainer(tabOnSingle, singleContainer, first), true);
    assert.equal(tabOnSingle.prevented, true);

    const shiftTabOnSingle = createKeyEvent("Tab", { shiftKey: true });
    assert.equal(shortcuts.trapFocusInContainer(shiftTabOnSingle, singleContainer, first), true);
    assert.equal(shiftTabOnSingle.prevented, true);

    const tabFromOutside = createKeyEvent("Tab");
    assert.equal(shortcuts.trapFocusInContainer(tabFromOutside, container, null), true);
    assert.equal(tabFromOutside.prevented, true);
    assert.deepEqual(focused, ["first", "last", "first", "first", "first"]);
  });

  it("excludes hidden inputs and tabindex=-1 elements in FOCUSABLE_SELECTOR", () => {
    assert.match(
      shortcuts.FOCUSABLE_SELECTOR,
      /input:not\(\[disabled\]\):not\(\[type="hidden"\]\)/,
    );
    assert.match(shortcuts.FOCUSABLE_SELECTOR, /a\[href\]:not\(\[tabindex="-1"\]\)/);
    assert.match(
      shortcuts.FOCUSABLE_SELECTOR,
      /button:not\(\[disabled\]\):not\(\[tabindex="-1"\]\)/,
    );
  });

  it("detects external open modal dialogs while ignoring the shell's own dialog", () => {
    const ownDialog = { id: "quick-jump-dialog" };
    const stepUpModal = { id: "step-up-modal" };

    assert.equal(shortcuts.hasExternalOpenDialog(null, ownDialog), false);
    assert.equal(shortcuts.hasExternalOpenDialog({ querySelectorAll: () => [] }, ownDialog), false);
    assert.equal(
      shortcuts.hasExternalOpenDialog({ querySelectorAll: () => [ownDialog] }, ownDialog),
      false,
    );
    assert.equal(
      shortcuts.hasExternalOpenDialog({ querySelectorAll: () => [stepUpModal] }, ownDialog),
      true,
    );
    assert.equal(
      shortcuts.hasExternalOpenDialog(
        { querySelectorAll: () => [ownDialog, stepUpModal] },
        ownDialog,
      ),
      true,
    );
  });

  it("handles repeated g, disabled transitions, stale timers, dispose, and invalid options", () => {
    let enabled = true;
    /** @type {string[]} */
    const navigated = [];
    const timers = createFakeTimers();
    const router = shortcuts.createKeyboardShortcutRouter({
      isEnabled: () => enabled,
      hasOpenDialog: () => false,
      onNavigate: (href) => navigated.push(href),
      onToggleQuickJump: () => assert.fail("unexpected quick-jump toggle"),
      onOpenShortcutHelp: () => assert.fail("unexpected shortcut-help open"),
      scheduleTimeout: timers.scheduleTimeout,
      clearScheduledTimeout: timers.clearScheduledTimeout,
    });

    assert.equal(router.handleKeydown(createKeyEvent("g")), true);
    assert.equal(router.handleKeydown(createKeyEvent("g", { repeat: true })), false);
    assert.equal(router.isChordPending(), true);
    assert.equal(router.handleKeydown(createKeyEvent("r")), true);
    assert.deepEqual(navigated, ["/runs"]);

    assert.equal(router.handleKeydown(createKeyEvent("g")), true);
    enabled = false;
    assert.equal(router.handleKeydown(createKeyEvent("p")), false);
    assert.equal(router.isChordPending(), false);
    assert.equal(timers.scheduled.size, 0);

    enabled = true;
    assert.equal(router.handleKeydown(createKeyEvent("g")), true);
    router.dispose();
    assert.equal(router.isChordPending(), false);
    assert.equal(timers.scheduled.size, 0);
    assert.equal(router.handleKeydown(createKeyEvent("k", { metaKey: true })), false);

    assert.throws(
      () =>
        shortcuts.createKeyboardShortcutRouter({
          isEnabled: () => true,
          hasOpenDialog: () => false,
          onNavigate: () => {},
          onToggleQuickJump: () => {},
          onOpenShortcutHelp: () => {},
          chordTimeoutMs: 0,
        }),
      /Invariant violation/,
    );
    assert.throws(
      () =>
        shortcuts.createKeyboardShortcutRouter({
          isEnabled: () => true,
          hasOpenDialog: () => false,
          onNavigate: () => {},
          onToggleQuickJump: () => {},
          onOpenShortcutHelp: () => {},
          scheduleTimeout: timers.scheduleTimeout,
        }),
      /Invariant violation/,
    );
  });

  it("handles option tags, undefined closest results, and non-editable islands safely", () => {
    assert.equal(shortcuts.isEditableTarget({ tagName: "OPTION" }), true);
    assert.equal(
      shortcuts.isEditableTarget({
        tagName: "DIV",
        isContentEditable: false,
        closest: () => undefined,
      }),
      false,
    );
    /** @type {string[]} */
    const selectorsQueried = [];
    assert.equal(
      shortcuts.isEditableTarget({
        tagName: "BUTTON",
        isContentEditable: false,
        closest: (selector) => {
          selectorsQueried.push(selector);
          return null;
        },
      }),
      false,
    );
    assert.deepEqual(selectorsQueried, ["input, textarea, select"]);
  });

  it("partitions NAV_SECTIONS into five primary and four secondary links", () => {
    assert.deepEqual(
      shortcuts.PRIMARY_NAV_SECTIONS.map((s) => s.href),
      ["/loops", "/inbox", "/runs", "/projects", "/machines"],
    );
    assert.deepEqual(
      shortcuts.SECONDARY_NAV_SECTIONS.map((s) => s.href),
      ["/schedule", "/performance", "/data-sources", "/admin"],
    );
    assert.equal(
      shortcuts.PRIMARY_NAV_SECTIONS.length + shortcuts.SECONDARY_NAV_SECTIONS.length,
      shortcuts.NAV_SECTIONS.length,
    );
  });

  it("resolves Tab and Shift+Tab focus handoff targets for disclosure menus", () => {
    const insights = { focus() {} };
    const moreButton = { focus() {} };
    const perfItem = { focus() {} };
    const adminItem = { focus() {} };
    const quickJump = { focus() {} };
    const menuItems = new Set([perfItem, adminItem]);
    const header = {
      querySelectorAll: () => [insights, moreButton, perfItem, adminItem, quickJump],
    };
    const menu = {
      contains: (/** @type {unknown} */ node) => menuItems.has(/** @type {any} */ (node)),
    };

    // Forward Tab skips menu items inside the closing menu and lands on Quick Jump.
    assert.equal(shortcuts.resolveMenuTabFocusTarget(header, moreButton, menu, false), quickJump);

    // Shift+Tab hands focus back to the More trigger button.
    assert.equal(shortcuts.resolveMenuTabFocusTarget(header, moreButton, menu, true), moreButton);

    // Falls back to trigger when no next focusable element exists after it.
    const trailingHeader = { querySelectorAll: () => [insights, moreButton, perfItem] };
    assert.equal(
      shortcuts.resolveMenuTabFocusTarget(trailingHeader, moreButton, menu, false),
      moreButton,
    );

    // A trigger outside the container keeps focus instead of jumping to the first control.
    const detachedHeader = { querySelectorAll: () => [insights, quickJump] };
    assert.equal(
      shortcuts.resolveMenuTabFocusTarget(detachedHeader, moreButton, menu, false),
      moreButton,
    );

    // Handles null trigger safely.
    assert.equal(shortcuts.resolveMenuTabFocusTarget(header, null, menu, false), null);
    assert.equal(shortcuts.resolveMenuTabFocusTarget(header, null, menu, true), null);
  });

  it("keeps Quick Jump tabindex=-1 option links out of the Tab trap loop", () => {
    /** @type {string[]} */
    const focused = [];
    const closeButton = {
      tag: "button",
      tabindex: null,
      focus() {
        focused.push("close");
      },
    };
    const searchInput = {
      tag: "input",
      tabindex: null,
      focus() {
        focused.push("input");
      },
    };
    const optionOverview = {
      tag: "a",
      href: "/",
      tabindex: "-1",
      focus() {
        focused.push("overview");
      },
    };
    const optionInbox = {
      tag: "a",
      href: "/inbox",
      tabindex: "-1",
      focus() {
        focused.push("inbox");
      },
    };

    const allElements = [closeButton, searchInput, optionOverview, optionInbox];
    const quickJumpContainer = {
      /** @param {string} selector */
      querySelectorAll(selector) {
        assert.equal(selector, shortcuts.FOCUSABLE_SELECTOR);
        const excludesNegativeAnchors = selector.includes('a[href]:not([tabindex="-1"])');
        return allElements.filter((el) => !(excludesNegativeAnchors && el.tabindex === "-1"));
      },
    };

    const focusables = shortcuts.getFocusableElements(quickJumpContainer);
    assert.deepEqual(focusables, [closeButton, searchInput]);

    // Tab from the search input wraps directly to the close button (skipping option links).
    const tabFromInput = createKeyEvent("Tab");
    assert.equal(
      shortcuts.trapFocusInContainer(tabFromInput, quickJumpContainer, searchInput),
      true,
    );
    assert.equal(tabFromInput.prevented, true);

    // Tab from the close button moves naturally to the search input.
    const tabFromClose = createKeyEvent("Tab");
    assert.equal(
      shortcuts.trapFocusInContainer(tabFromClose, quickJumpContainer, closeButton),
      false,
    );
    assert.equal(tabFromClose.prevented, false);

    // Shift+Tab from the close button wraps directly back to the search input.
    const shiftTabFromClose = createKeyEvent("Tab", { shiftKey: true });
    assert.equal(
      shortcuts.trapFocusInContainer(shiftTabFromClose, quickJumpContainer, closeButton),
      true,
    );
    assert.equal(shiftTabFromClose.prevented, true);

    assert.deepEqual(focused, ["close", "input"]);
  });

  it("wraps mobile drawer focus trap across the drawer Close button and trailing actions", () => {
    /** @type {string[]} */
    const focused = [];
    const drawerClose = {
      focus() {
        focused.push("drawer-close");
      },
    };
    const overviewLink = {
      focus() {
        focused.push("overview");
      },
    };
    const signOut = {
      focus() {
        focused.push("sign-out");
      },
    };
    const drawer = {
      querySelectorAll: () => [drawerClose, overviewLink, signOut],
    };

    const tabOnSignOut = createKeyEvent("Tab");
    assert.equal(shortcuts.trapFocusInContainer(tabOnSignOut, drawer, signOut), true);
    assert.equal(tabOnSignOut.prevented, true);

    const shiftTabOnClose = createKeyEvent("Tab", { shiftKey: true });
    assert.equal(shortcuts.trapFocusInContainer(shiftTabOnClose, drawer, drawerClose), true);
    assert.equal(shiftTabOnClose.prevented, true);

    assert.deepEqual(focused, ["drawer-close", "sign-out"]);
  });

  it("resolves Quick Jump ArrowDown, ArrowUp, Home, and End selection indices", () => {
    assert.equal(shortcuts.resolveQuickJumpOptionIndex(0, 9, "ArrowDown"), 1);
    assert.equal(shortcuts.resolveQuickJumpOptionIndex(8, 9, "ArrowDown"), 0);
    assert.equal(shortcuts.resolveQuickJumpOptionIndex(0, 9, "ArrowUp"), 8);
    assert.equal(shortcuts.resolveQuickJumpOptionIndex(4, 9, "ArrowUp"), 3);
    assert.equal(shortcuts.resolveQuickJumpOptionIndex(null, 9, "ArrowDown"), 0);
    assert.equal(shortcuts.resolveQuickJumpOptionIndex(null, 9, "ArrowUp"), 8);
    assert.equal(shortcuts.resolveQuickJumpOptionIndex(5, 9, "Home"), 0);
    assert.equal(shortcuts.resolveQuickJumpOptionIndex(0, 9, "End"), 8);
    assert.equal(shortcuts.resolveQuickJumpOptionIndex(null, 0, "Home"), null);
    assert.equal(shortcuts.resolveQuickJumpOptionIndex(0, 0, "Home"), null);
    assert.equal(shortcuts.resolveQuickJumpOptionIndex(0, 0, "End"), null);
    assert.equal(shortcuts.resolveQuickJumpOptionIndex(0, 9, "Enter"), null);
    assert.throws(
      () => shortcuts.resolveQuickJumpOptionIndex(0, -1, "Home"),
      /Invariant violation/,
    );
    assert.throws(
      () => shortcuts.resolveQuickJumpOptionIndex(-1, 9, "ArrowDown"),
      /Invariant violation/,
    );
    assert.throws(
      () => shortcuts.resolveQuickJumpOptionIndex(Number.NaN, 9, "ArrowDown"),
      /Invariant violation/,
    );
    assert.throws(
      () => shortcuts.resolveQuickJumpOptionIndex(1.5, 9, "ArrowDown"),
      /Invariant violation/,
    );
  });

  it("formats Quick Jump live status counts for unfiltered and filtered queries", () => {
    assert.equal(shortcuts.formatQuickJumpResultCount(9, ""), "9 sections");
    assert.equal(shortcuts.formatQuickJumpResultCount(1, "   "), "1 section");
    assert.equal(shortcuts.formatQuickJumpResultCount(3, "run"), "3 matching");
    assert.equal(shortcuts.formatQuickJumpResultCount(0, "zzz"), "0 matching");
    assert.throws(() => shortcuts.formatQuickJumpResultCount(-1, ""), /Invariant violation/);
    assert.throws(() => shortcuts.formatQuickJumpResultCount(1.5, ""), /Invariant violation/);
  });

  it("locks and restores document scrolling idempotently and across nested locks", () => {
    const doc = {
      documentElement: { style: { overflow: "auto" } },
      body: { style: { overflow: "" } },
    };

    const release = shortcuts.lockDocumentScroll(doc);
    assert.equal(doc.documentElement.style.overflow, "hidden");
    assert.equal(doc.body.style.overflow, "hidden");

    release();
    assert.equal(doc.documentElement.style.overflow, "auto");
    assert.equal(doc.body.style.overflow, "");

    // Second release does not clobber subsequent styles.
    doc.documentElement.style.overflow = "clip";
    release();
    assert.equal(doc.documentElement.style.overflow, "clip");

    // Overlapping locks preserve the original overflow until the final release.
    const releaseOuter = shortcuts.lockDocumentScroll(doc);
    const releaseInner = shortcuts.lockDocumentScroll(doc);
    assert.equal(doc.documentElement.style.overflow, "hidden");
    assert.equal(doc.body.style.overflow, "hidden");

    releaseOuter();
    assert.equal(doc.documentElement.style.overflow, "hidden");
    assert.equal(doc.body.style.overflow, "hidden");

    releaseOuter();
    assert.equal(doc.documentElement.style.overflow, "hidden");

    releaseInner();
    assert.equal(doc.documentElement.style.overflow, "clip");
    assert.equal(doc.body.style.overflow, "");

    // Bounded lock depth rejects runaway nested locks.
    /** @type {Array<() => void>} */
    const releases = [];
    for (let i = 0; i < shortcuts.SCROLL_LOCK_DEPTH_MAX; i += 1) {
      releases.push(shortcuts.lockDocumentScroll(doc));
    }
    assert.throws(() => shortcuts.lockDocumentScroll(doc), /Invariant violation/);
    for (const unlock of releases) {
      unlock();
    }
    assert.equal(doc.documentElement.style.overflow, "clip");

    // Handles null/partial documents safely.
    const noop = shortcuts.lockDocumentScroll(null);
    noop();
  });
});
