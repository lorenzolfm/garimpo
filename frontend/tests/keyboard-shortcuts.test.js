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
  it("routes all 9 g-chords to their matching section paths", () => {
    const expectedChords = [
      ["o", "/"],
      ["p", "/projects"],
      ["m", "/machines"],
      ["r", "/runs"],
      ["s", "/schedule"],
      ["f", "/performance"],
      ["i", "/insights"],
      ["n", "/sentinel"],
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

    assert.equal(navigated.length, expectedChords.length);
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
      shortcuts.filterQuickJumpSections(shortcuts.NAV_SECTIONS, "g n").map((s) => s.href),
      ["/sentinel"],
    );
    assert.deepEqual(
      shortcuts.filterQuickJumpSections(shortcuts.NAV_SECTIONS, "workers").map((s) => s.href),
      ["/machines"],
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
  });
});
