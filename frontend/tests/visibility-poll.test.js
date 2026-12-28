import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { startVisibilityPoll } from "../src/lib/visibility-poll.ts";

const SRC_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../src");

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
  /** @type {Map<number, { due: number, callback: () => void }>} */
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
      while (true) {
        /** @type {{ id: number, due: number, callback: () => void } | null} */
        let earliest = null;
        for (const [id, entry] of timers.entries()) {
          if (entry.due <= target && (earliest === null || entry.due < earliest.due)) {
            earliest = { id, ...entry };
          }
        }
        if (earliest === null) {
          break;
        }
        timers.delete(earliest.id);
        now = earliest.due;
        earliest.callback();
        await flushMicrotasks();
      }
      now = target;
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

describe("startVisibilityPoll", () => {
  it("executes zero ticks while hidden across multiple interval periods", async () => {
    const doc = createFakeDocument("hidden");
    const timers = createFakeTimers();
    let ticks = 0;

    const stop = startVisibilityPoll({
      intervalMs: 5_000,
      tick: async () => {
        ticks += 1;
      },
      doc,
      setTimer: timers.setTimer,
      clearTimer: timers.clearTimer,
    });

    await timers.advanceBy(60_000);
    assert.equal(ticks, 0);
    assert.equal(timers.pendingCount(), 0);

    doc.setVisibility("visible");
    await flushMicrotasks();
    assert.equal(ticks, 1);

    doc.setVisibility("hidden");
    assert.equal(timers.pendingCount(), 0);
    await timers.advanceBy(60_000);
    assert.equal(ticks, 1);

    stop();
  });

  it("triggers one catch-up tick when returning from hidden to visible and resumes", async () => {
    const doc = createFakeDocument("visible");
    const timers = createFakeTimers();
    let ticks = 0;

    const stop = startVisibilityPoll({
      intervalMs: 5_000,
      tick: async () => {
        ticks += 1;
      },
      doc,
      setTimer: timers.setTimer,
      clearTimer: timers.clearTimer,
    });

    await timers.advanceBy(5_000);
    assert.equal(ticks, 1);

    doc.setVisibility("hidden");
    await timers.advanceBy(30_000);
    assert.equal(ticks, 1);

    doc.setVisibility("visible");
    await flushMicrotasks();
    assert.equal(ticks, 2);

    doc.setVisibility("visible");
    await flushMicrotasks();
    assert.equal(ticks, 2);

    await timers.advanceBy(5_000);
    assert.equal(ticks, 3);
    await timers.advanceBy(5_000);
    assert.equal(ticks, 4);

    stop();
  });

  it("blocks overlapping interval and visibility triggers while tick is in flight", async () => {
    const doc = createFakeDocument("visible");
    const timers = createFakeTimers();
    let ticks = 0;
    /** @type {(() => void) | null} */
    let releaseFirst = null;

    const stop = startVisibilityPoll({
      intervalMs: 5_000,
      tick: () => {
        ticks += 1;
        if (ticks === 1) {
          return new Promise((resolve) => {
            releaseFirst = resolve;
          });
        }
        return Promise.resolve();
      },
      doc,
      setTimer: timers.setTimer,
      clearTimer: timers.clearTimer,
    });

    await timers.advanceBy(5_000);
    assert.equal(ticks, 1);
    assert.ok(releaseFirst !== null);

    await timers.advanceBy(15_000);
    doc.setVisibility("hidden");
    doc.setVisibility("visible");
    await flushMicrotasks();
    assert.equal(ticks, 1);

    const resolveFirst = /** @type {() => void} */ (releaseFirst);
    resolveFirst();
    await flushMicrotasks();
    assert.equal(ticks, 1);

    await timers.advanceBy(5_000);
    assert.equal(ticks, 2);

    stop();
  });

  it("preserves maxTicks while hidden and calls onExhausted after 40 visible ticks", async () => {
    const doc = createFakeDocument("visible");
    const timers = createFakeTimers();
    let ticks = 0;
    let exhaustedCalls = 0;

    const stop = startVisibilityPoll({
      intervalMs: 3_000,
      maxTicks: 40,
      tick: async () => {
        ticks += 1;
      },
      onExhausted: () => {
        exhaustedCalls += 1;
      },
      doc,
      setTimer: timers.setTimer,
      clearTimer: timers.clearTimer,
    });

    await timers.advanceBy(3_000 * 10);
    assert.equal(ticks, 10);
    assert.equal(exhaustedCalls, 0);

    doc.setVisibility("hidden");
    await timers.advanceBy(3_000 * 60);
    assert.equal(ticks, 10);
    assert.equal(exhaustedCalls, 0);

    doc.setVisibility("visible");
    await flushMicrotasks();
    assert.equal(ticks, 11);
    assert.equal(exhaustedCalls, 0);

    await timers.advanceBy(3_000 * 29);
    assert.equal(ticks, 40);
    assert.equal(exhaustedCalls, 1);
    assert.equal(timers.pendingCount(), 0);
    assert.equal(doc.listenerCount(), 0);

    doc.setVisibility("hidden");
    doc.setVisibility("visible");
    await timers.advanceBy(3_000 * 10);
    assert.equal(ticks, 40);
    assert.equal(exhaustedCalls, 1);

    stop();
  });

  it("calls onExhausted immediately when bounded tick throws", async () => {
    const doc = createFakeDocument("visible");
    const timers = createFakeTimers();
    let ticks = 0;
    let exhaustedCalls = 0;

    const stop = startVisibilityPoll({
      intervalMs: 3_000,
      maxTicks: 40,
      tick: async () => {
        ticks += 1;
        throw new Error("rpc failed");
      },
      onExhausted: () => {
        exhaustedCalls += 1;
      },
      doc,
      setTimer: timers.setTimer,
      clearTimer: timers.clearTimer,
    });

    await timers.advanceBy(3_000);
    assert.equal(ticks, 1);
    assert.equal(exhaustedCalls, 1);
    assert.equal(timers.pendingCount(), 0);
    assert.equal(doc.listenerCount(), 0);

    await timers.advanceBy(30_000);
    assert.equal(ticks, 1);
    assert.equal(exhaustedCalls, 1);

    stop();
  });

  it("honors shouldRun without consuming maxTicks when suppressed", async () => {
    const doc = createFakeDocument("visible");
    const timers = createFakeTimers();
    let allowed = false;
    let ticks = 0;
    let exhaustedCalls = 0;

    const stop = startVisibilityPoll({
      intervalMs: 5_000,
      maxTicks: 2,
      shouldRun: () => allowed,
      tick: async () => {
        ticks += 1;
      },
      onExhausted: () => {
        exhaustedCalls += 1;
      },
      doc,
      setTimer: timers.setTimer,
      clearTimer: timers.clearTimer,
    });

    await timers.advanceBy(15_000);
    assert.equal(ticks, 0);
    assert.equal(exhaustedCalls, 0);

    doc.setVisibility("hidden");
    doc.setVisibility("visible");
    await flushMicrotasks();
    assert.equal(ticks, 0);

    allowed = true;
    await timers.advanceBy(5_000);
    assert.equal(ticks, 1);
    assert.equal(exhaustedCalls, 0);

    await timers.advanceBy(5_000);
    assert.equal(ticks, 2);
    assert.equal(exhaustedCalls, 1);

    stop();
  });

  it("stops timers, detaches visibilitychange, and prevents post-cleanup ticks", async () => {
    const doc = createFakeDocument("visible");
    const timers = createFakeTimers();
    let ticks = 0;
    let exhaustedCalls = 0;
    /** @type {(() => void) | null} */
    let releaseInFlight = null;

    const stop = startVisibilityPoll({
      intervalMs: 5_000,
      maxTicks: 1,
      tick: () => {
        ticks += 1;
        return new Promise((resolve) => {
          releaseInFlight = resolve;
        });
      },
      onExhausted: () => {
        exhaustedCalls += 1;
      },
      doc,
      setTimer: timers.setTimer,
      clearTimer: timers.clearTimer,
    });

    assert.equal(doc.listenerCount(), 1);
    assert.equal(timers.pendingCount(), 1);

    await timers.advanceBy(5_000);
    assert.equal(ticks, 1);

    stop();
    assert.equal(doc.listenerCount(), 0);
    assert.equal(timers.pendingCount(), 0);

    assert.ok(releaseInFlight !== null);
    const resolveInFlight = /** @type {() => void} */ (releaseInFlight);
    resolveInFlight();
    await flushMicrotasks();
    assert.equal(exhaustedCalls, 0);
    assert.equal(timers.pendingCount(), 0);

    doc.setVisibility("hidden");
    doc.setVisibility("visible");
    await timers.advanceBy(30_000);
    assert.equal(ticks, 1);
  });

  it("is SSR-safe when document is undefined", () => {
    const stop = startVisibilityPoll({
      intervalMs: 5_000,
      tick: () => {
        throw new Error("should not run without document");
      },
    });
    assert.doesNotThrow(() => stop());
  });
});

describe("dashboard polling views regression guard", () => {
  const TARGET_VIEWS = [
    {
      relativePath: "routes/+page.svelte",
      invalidationKey: "garimpo:briefing",
    },
    {
      relativePath: "routes/projects/+page.svelte",
      invalidationKey: "garimpo:projects",
    },
    {
      relativePath: "routes/machines/+page.svelte",
      invalidationKey: "garimpo:machines",
    },
    {
      relativePath: "routes/runs/+page.svelte",
      invalidationKey: "garimpo:runs",
    },
    {
      relativePath: "lib/components/inbox/ItemDetail.svelte",
      invalidationKey: "garimpo:inbox-item",
    },
  ];

  it("five target Svelte views import startVisibilityPoll without unguarded polling", async () => {
    const unguardedIntervalPoll =
      /setInterval\s*\([\s\S]{0,400}?(?:invalidate|refresh|refreshBriefing)\s*\(/;

    for (const view of TARGET_VIEWS) {
      const fullPath = path.join(SRC_DIR, view.relativePath);
      const source = await readFile(fullPath, "utf8");

      assert.match(
        source,
        /import\s*\{[^}]*\bstartVisibilityPoll\b[^}]*\}\s*from\s*["']\$lib\/visibility-poll["']/,
        `${view.relativePath} must import startVisibilityPoll from $lib/visibility-poll`,
      );
      assert.match(
        source,
        /\bstartVisibilityPoll\s*\(/,
        `${view.relativePath} must invoke startVisibilityPoll`,
      );
      assert.ok(
        source.includes(view.invalidationKey),
        `${view.relativePath} must preserve invalidation key ${view.invalidationKey}`,
      );
      assert.doesNotMatch(
        source,
        unguardedIntervalPoll,
        `${view.relativePath} must not run unguarded setInterval loops for invalidate/refresh`,
      );
    }

    const itemDetailSource = await readFile(
      path.join(SRC_DIR, "lib/components/inbox/ItemDetail.svelte"),
      "utf8",
    );
    assert.doesNotMatch(
      itemDetailSource,
      /setTimeout\s*\(/,
      "ItemDetail.svelte must not chain unguarded setTimeout loops",
    );
  });
});
