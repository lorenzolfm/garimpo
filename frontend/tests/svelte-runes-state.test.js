import assert from "node:assert/strict";
import { readdir, readFile } from "node:fs/promises";
import path from "node:path";
import { after, before, describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { compileModule } from "svelte/compiler";
import { createServer, transformWithOxc } from "vite";

const SRC_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../src");
const SCANNED_EXTENSIONS = new Set([".svelte", ".ts", ".js"]);
const DIRS_MAX = 256;
const ENTRIES_PER_DIR_MAX = 512;
const FILES_MAX = 1024;
const FAKE_TIMER_STEPS_MAX = 10_000;

const SVELTE_STORE_SPECIFIER = "[\"'](svelte/store(?:/[^\"']*)?)[\"']";
const SVELTE_STORE_PATTERNS = [
  new RegExp(`\\bfrom\\s*${SVELTE_STORE_SPECIFIER}`, "g"),
  new RegExp(`\\bimport\\s*${SVELTE_STORE_SPECIFIER}`, "g"),
  new RegExp(`\\bimport\\s*\\(\\s*${SVELTE_STORE_SPECIFIER}\\s*\\)`, "g"),
];

/**
 * @param {DocumentVisibilityState} [initialState="visible"]
 */
function createFakeDocument(initialState = "visible") {
  /** @type {Set<() => void>} */
  const listeners = new Set();
  /** @type {DocumentVisibilityState} */
  let state = initialState;

  return {
    get visibilityState() {
      return state;
    },
    /**
     * @param {"visibilitychange"} type
     * @param {() => void} listener
     */
    addEventListener(type, listener) {
      assert.equal(type, "visibilitychange");
      listeners.add(listener);
    },
    /**
     * @param {"visibilitychange"} type
     * @param {() => void} listener
     */
    removeEventListener(type, listener) {
      assert.equal(type, "visibilitychange");
      listeners.delete(listener);
    },
    /**
     * @param {DocumentVisibilityState} nextState
     */
    setVisibility(nextState) {
      state = nextState;
      for (const listener of [...listeners]) {
        listener();
      }
    },
    listenerCount() {
      return listeners.size;
    },
  };
}

function createFakeTimers() {
  let now = 0;
  let nextId = 1;
  /** @type {Map<number, { due: number; callback: () => void }>} */
  const timers = new Map();

  return {
    /**
     * @param {() => void} callback
     * @param {number} ms
     * @returns {number}
     */
    setTimer(callback, ms) {
      const id = nextId++;
      timers.set(id, { due: now + ms, callback });
      return id;
    },
    /**
     * @param {number} handle
     */
    clearTimer(handle) {
      timers.delete(handle);
    },
    /**
     * @param {number} ms
     */
    async advanceBy(ms) {
      const target = now + ms;
      for (let step = 0; step < FAKE_TIMER_STEPS_MAX; step += 1) {
        /** @type {{ id: number; due: number; callback: () => void } | null} */
        let earliest = null;
        for (const [id, entry] of timers.entries()) {
          if (entry.due <= target && (earliest === null || entry.due < earliest.due)) {
            earliest = { id, ...entry };
          }
        }
        if (earliest === null) {
          now = target;
          return;
        }
        timers.delete(earliest.id);
        now = earliest.due;
        earliest.callback();
        await flushMicrotasks();
      }
      assert.fail(`fake timers exceeded ${FAKE_TIMER_STEPS_MAX} steps`);
    },
    pendingCount() {
      return timers.size;
    },
  };
}

async function flushMicrotasks() {
  for (let i = 0; i < 6; i += 1) {
    await Promise.resolve();
  }
}

/**
 * @param {string} rootDir
 * @returns {Promise<string[]>}
 */
async function listSourceFiles(rootDir) {
  /** @type {string[]} */
  const pendingDirs = [rootDir];
  /** @type {string[]} */
  const files = [];
  let visitedDirs = 0;

  while (pendingDirs.length > 0) {
    assert.ok(visitedDirs < DIRS_MAX, `directory walk exceeded DIRS_MAX (${DIRS_MAX})`);
    const currentDir = pendingDirs.pop();
    assert.ok(currentDir !== undefined);
    visitedDirs += 1;

    const entries = await readdir(currentDir, { withFileTypes: true });
    assert.ok(entries.length <= ENTRIES_PER_DIR_MAX);

    for (const entry of entries) {
      if (entry.isSymbolicLink()) {
        continue;
      }
      const fullPath = path.join(currentDir, entry.name);
      if (entry.isDirectory()) {
        pendingDirs.push(fullPath);
      } else if (entry.isFile() && SCANNED_EXTENSIONS.has(path.extname(entry.name))) {
        assert.ok(files.length < FILES_MAX, `source file count exceeded FILES_MAX (${FILES_MAX})`);
        files.push(fullPath);
      }
    }
  }

  assert.ok(files.length > 0);
  return files.sort();
}

/**
 * @param {string} content
 * @param {number} index
 * @returns {number}
 */
function lineNumberAt(content, index) {
  let line = 1;
  for (let i = 0; i < index; i += 1) {
    if (content.charCodeAt(i) === 10) {
      line += 1;
    }
  }
  return line;
}

/**
 * @param {string} relativePath
 * @param {string} content
 * @returns {string[]}
 */
function findSvelteStoreImports(relativePath, content) {
  /** @type {RegExpExecArray[]} */
  const matches = [];
  for (const pattern of SVELTE_STORE_PATTERNS) {
    for (const match of content.matchAll(pattern)) {
      matches.push(match);
    }
  }
  return matches
    .sort((a, b) => a.index - b.index)
    .map((match) => `${relativePath}:${lineNumberAt(content, match.index)}: ${match[1]}`);
}

describe("Svelte 5 rune state modules (SSR)", () => {
  /** @type {import("vite").ViteDevServer} */
  let ssrVite;
  /** @type {typeof import("svelte/server").render} */
  let render;
  /** @type {typeof import("../src/lib/clock.svelte")} */
  let ssrClockMod;
  /** @type {typeof import("../src/lib/viewer-zone.svelte")} */
  let ssrViewerZoneMod;
  /** @type {import("svelte").Component<any>} */
  let RelativeTime;
  /** @type {import("svelte").Component<any>} */
  let Timestamp;

  before(async () => {
    ssrVite = await createServer({
      logLevel: "error",
      server: { middlewareMode: true, hmr: false },
      appType: "custom",
    });
    ({ render } = await ssrVite.ssrLoadModule("svelte/server"));
    ssrClockMod = /** @type {typeof ssrClockMod} */ (
      await ssrVite.ssrLoadModule("/src/lib/clock.svelte.ts")
    );
    ssrViewerZoneMod = /** @type {typeof ssrViewerZoneMod} */ (
      await ssrVite.ssrLoadModule("/src/lib/viewer-zone.svelte.ts")
    );
    RelativeTime = (await ssrVite.ssrLoadModule("/src/lib/components/RelativeTime.svelte")).default;
    Timestamp = (await ssrVite.ssrLoadModule("/src/lib/components/Timestamp.svelte")).default;
  });

  after(async () => {
    await ssrVite.close();
  });

  it("returns Date.now() for clock.current and UTC for viewerZone.current during SSR", () => {
    const beforeMs = Date.now();
    const currentMs = ssrClockMod.clock.current;
    const afterMs = Date.now();

    assert.equal(ssrClockMod.CLOCK_TICK_MS, 30_000);
    assert.ok(Number.isFinite(currentMs));
    assert.ok(currentMs >= beforeMs && currentMs <= afterMs);
    assert.equal(ssrViewerZoneMod.viewerZone.current, "UTC");
  });

  it("renders RelativeTime and Timestamp with SSR defaults", () => {
    const iso = "2026-04-01T12:34:56.000Z";
    const tsOut = render(Timestamp, { props: { iso } });
    assert.match(tsOut.body, /2026-04-01 12:34:56 UTC/);

    const relWithNow = render(RelativeTime, {
      props: { iso, now: Date.parse("2026-04-01T12:35:26.000Z") },
    });
    assert.match(relWithNow.body, /<time datetime="2026-04-01T12:34:56\.000Z"/);

    const relDefault = render(RelativeTime, { props: { iso } });
    assert.match(relDefault.body, /<time datetime="2026-04-01T12:34:56\.000Z"/);
  });
});

describe("Svelte 5 rune state modules (client reactivity)", () => {
  /** @type {import("vite").ViteDevServer} */
  let clientVite;
  /** @type {typeof import("svelte").flushSync} */
  let flushSync;
  /** @type {{ effect_root: (fn: () => void) => () => void; effect: (fn: () => void) => void }} */
  let svelteInternal;
  /** @type {typeof import("../src/lib/clock.svelte")} */
  let clientClockMod;
  /** @type {typeof import("../src/lib/viewer-zone.svelte")} */
  let clientViewerZoneMod;

  before(async () => {
    clientVite = await createServer({
      configFile: false,
      logLevel: "error",
      server: { middlewareMode: true, hmr: false },
      appType: "custom",
      resolve: { conditions: ["browser", "development"] },
      ssr: {
        noExternal: ["svelte"],
        resolve: {
          conditions: ["browser", "development"],
          externalConditions: ["browser", "development"],
        },
      },
      plugins: [
        {
          name: "test-browser-env",
          resolveId(id) {
            if (id === "$app/env") {
              return "\0test-app-env";
            }
          },
          load(id) {
            if (id === "\0test-app-env") {
              return "export const browser = true;";
            }
          },
          async transform(code, id) {
            if (!id.endsWith(".svelte.ts")) {
              return null;
            }
            const { code: js } = await transformWithOxc(code, id, { lang: "ts" });
            const compiled = compileModule(js, { filename: id, generate: "client" });
            return { code: compiled.js.code, map: compiled.js.map };
          },
        },
      ],
    });
    ({ flushSync } = await clientVite.ssrLoadModule("svelte"));
    svelteInternal = /** @type {typeof svelteInternal} */ (
      await clientVite.ssrLoadModule("svelte/internal/client")
    );
    clientClockMod = /** @type {typeof clientClockMod} */ (
      await clientVite.ssrLoadModule("/src/lib/clock.svelte.ts")
    );
    clientViewerZoneMod = /** @type {typeof clientViewerZoneMod} */ (
      await clientVite.ssrLoadModule("/src/lib/viewer-zone.svelte.ts")
    );
  });

  after(async () => {
    await clientVite.close();
  });

  it("keeps viewerZone at UTC during hydration and resolves once after tick()", async () => {
    let scheduleCalls = 0;
    let resolveCalls = 0;
    /** @type {() => void} */
    let finishTick = () => {};
    const tickPromise = new Promise((resolve) => {
      finishTick = () => resolve(undefined);
    });

    const vz = clientViewerZoneMod.createViewerZone({
      enabled: true,
      schedule: () => {
        scheduleCalls += 1;
        return tickPromise;
      },
      resolveTimeZone: () => {
        resolveCalls += 1;
        return "America/Los_Angeles";
      },
    });

    /** @type {string[]} */
    const seen = [];
    const cleanup = svelteInternal.effect_root(() => {
      svelteInternal.effect(() => {
        seen.push(vz.current);
      });
    });

    try {
      flushSync();
      assert.deepEqual(seen, ["UTC"]);
      assert.equal(vz.current, "UTC");
      assert.equal(scheduleCalls, 1);
      assert.equal(resolveCalls, 0);

      finishTick();
      await flushMicrotasks();
      flushSync();

      assert.deepEqual(seen, ["UTC", "America/Los_Angeles"]);
      assert.equal(vz.current, "America/Los_Angeles");
      assert.equal(scheduleCalls, 1);
      assert.equal(resolveCalls, 1);
    } finally {
      cleanup();
    }
  });

  it("leaves viewerZone at UTC when disabled or when resolved time zone is empty", async () => {
    let scheduleCalls = 0;
    const disabled = clientViewerZoneMod.createViewerZone({
      enabled: false,
      schedule: () => {
        scheduleCalls += 1;
        return Promise.resolve();
      },
      resolveTimeZone: () => "Europe/Berlin",
    });
    assert.equal(disabled.current, "UTC");
    await flushMicrotasks();
    assert.equal(disabled.current, "UTC");
    assert.equal(scheduleCalls, 0);

    const empty = clientViewerZoneMod.createViewerZone({
      enabled: true,
      schedule: () => Promise.resolve(),
      resolveTimeZone: () => "",
    });
    assert.equal(empty.current, "UTC");
    await flushMicrotasks();
    assert.equal(empty.current, "UTC");
  });

  it("pauses clock ticks while hidden, refreshes on visible, and stops on unmount", async () => {
    const doc = createFakeDocument("hidden");
    const timers = createFakeTimers();
    let nowMs = 1_000;

    const testClock = clientClockMod.createClock({
      enabled: true,
      intervalMs: clientClockMod.CLOCK_TICK_MS,
      now: () => nowMs,
      doc,
      setTimer: (cb, ms) => timers.setTimer(cb, ms),
      clearTimer: (handle) => timers.clearTimer(handle),
    });

    /** @type {number[]} */
    const seenA = [];
    /** @type {number[]} */
    const seenB = [];

    const cleanupA = svelteInternal.effect_root(() => {
      svelteInternal.effect(() => {
        seenA.push(testClock.current);
      });
    });
    const cleanupB = svelteInternal.effect_root(() => {
      svelteInternal.effect(() => {
        seenB.push(testClock.current);
      });
    });

    try {
      flushSync();
      assert.deepEqual(seenA, [1_000]);
      assert.deepEqual(seenB, [1_000]);
      assert.equal(doc.listenerCount(), 1);
      assert.equal(timers.pendingCount(), 0);

      nowMs = 91_000;
      await timers.advanceBy(90_000);
      flushSync();
      assert.deepEqual(seenA, [1_000]);
      assert.deepEqual(seenB, [1_000]);

      nowMs = 100_000;
      doc.setVisibility("visible");
      await flushMicrotasks();
      flushSync();
      assert.deepEqual(seenA, [1_000, 100_000]);
      assert.deepEqual(seenB, [1_000, 100_000]);
      assert.equal(timers.pendingCount(), 1);

      nowMs = 130_000;
      await timers.advanceBy(30_000);
      flushSync();
      assert.deepEqual(seenA, [1_000, 100_000, 130_000]);
      assert.deepEqual(seenB, [1_000, 100_000, 130_000]);

      doc.setVisibility("hidden");
      assert.equal(timers.pendingCount(), 0);
      nowMs = 190_000;
      await timers.advanceBy(60_000);
      flushSync();
      assert.deepEqual(seenA, [1_000, 100_000, 130_000]);

      cleanupA();
      await flushMicrotasks();
      assert.equal(doc.listenerCount(), 1);

      nowMs = 200_000;
      doc.setVisibility("visible");
      await flushMicrotasks();
      flushSync();
      assert.deepEqual(seenA, [1_000, 100_000, 130_000]);
      assert.deepEqual(seenB, [1_000, 100_000, 130_000, 200_000]);

      cleanupB();
      await flushMicrotasks();
      assert.equal(doc.listenerCount(), 0);
      assert.equal(timers.pendingCount(), 0);
    } finally {
      cleanupA();
      cleanupB();
    }
  });

  it("handles disabled clocks and missing document safely", () => {
    const doc = createFakeDocument("visible");
    const timers = createFakeTimers();
    const disabledClock = clientClockMod.createClock({
      enabled: false,
      now: () => 42_000,
      doc,
      setTimer: (cb, ms) => timers.setTimer(cb, ms),
      clearTimer: (handle) => timers.clearTimer(handle),
    });

    const cleanupDisabled = svelteInternal.effect_root(() => {
      svelteInternal.effect(() => {
        assert.equal(disabledClock.current, 42_000);
      });
    });
    try {
      flushSync();
      assert.equal(doc.listenerCount(), 0);
      assert.equal(timers.pendingCount(), 0);
    } finally {
      cleanupDisabled();
    }

    const noDocClock = clientClockMod.createClock({
      enabled: true,
      now: () => 77_000,
    });
    const cleanupNoDoc = svelteInternal.effect_root(() => {
      svelteInternal.effect(() => {
        assert.equal(noDocClock.current, 77_000);
      });
    });
    try {
      flushSync();
    } finally {
      cleanupNoDoc();
    }
  });
});

describe("legacy svelte/store import guard", () => {
  it("detects static, re-export, and dynamic svelte/store imports", () => {
    const sample = [
      'import { readable } from "svelte/store";',
      "import type { Readable } from 'svelte/store';",
      'export { writable } from "svelte/store";',
      'const mod = import("svelte/store");',
      'import "svelte/store";',
      'import { createSubscriber } from "svelte/reactivity";',
    ].join("\n");

    assert.deepEqual(findSvelteStoreImports("sample.ts", sample), [
      "sample.ts:1: svelte/store",
      "sample.ts:2: svelte/store",
      "sample.ts:3: svelte/store",
      "sample.ts:4: svelte/store",
      "sample.ts:5: svelte/store",
    ]);
  });

  it("forbids svelte/store imports across all frontend source files", async () => {
    const files = await listSourceFiles(SRC_DIR);
    /** @type {string[]} */
    const violations = [];

    for (const file of files) {
      const relative = path.relative(SRC_DIR, file).split(path.sep).join("/");
      const content = await readFile(file, "utf8");
      violations.push(...findSvelteStoreImports(relative, content));
    }

    assert.deepEqual(
      violations,
      [],
      "Legacy svelte/store imports are forbidden (use Svelte 5 runes instead):\n" +
        violations.join("\n"),
    );
  });
});
