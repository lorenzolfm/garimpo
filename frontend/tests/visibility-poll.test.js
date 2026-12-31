import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import {
  POLL_INTERVAL_MS_MAX,
  POLL_TICKS_MAX,
  startVisibilityPoll,
} from "../src/lib/visibility-poll.ts";

const SRC_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../src");
const FAKE_TIMER_STEPS_MAX = 10_000;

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
      for (let step = 0; step < FAKE_TIMER_STEPS_MAX; step += 1) {
        /** @type {{ id: number, due: number, callback: () => void } | null} */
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

  it("calls onError and onExhausted immediately when bounded tick throws", async () => {
    const doc = createFakeDocument("visible");
    const timers = createFakeTimers();
    let ticks = 0;
    let exhaustedCalls = 0;
    /** @type {unknown[]} */
    const errors = [];
    /** @type {string[]} */
    const events = [];

    const stop = startVisibilityPoll({
      intervalMs: 3_000,
      maxTicks: 40,
      tick: async () => {
        ticks += 1;
        throw new Error("rpc failed");
      },
      onError: (caught) => {
        errors.push(caught);
        events.push(`error:listeners=${doc.listenerCount()}`);
      },
      onExhausted: () => {
        exhaustedCalls += 1;
        events.push(`exhausted:listeners=${doc.listenerCount()}`);
      },
      doc,
      setTimer: timers.setTimer,
      clearTimer: timers.clearTimer,
    });

    await timers.advanceBy(3_000);
    assert.equal(ticks, 1);
    assert.equal(errors.length, 1);
    assert.match(String(errors[0]), /rpc failed/);
    assert.equal(exhaustedCalls, 1);
    assert.deepEqual(events, ["error:listeners=0", "exhausted:listeners=0"]);
    assert.equal(timers.pendingCount(), 0);
    assert.equal(doc.listenerCount(), 0);

    await timers.advanceBy(30_000);
    assert.equal(ticks, 1);
    assert.equal(exhaustedCalls, 1);

    stop();
  });

  it("reports unbounded tick errors via onError and keeps polling unless stopped", async () => {
    const doc = createFakeDocument("visible");
    const timers = createFakeTimers();
    let ticks = 0;
    /** @type {unknown[]} */
    const errors = [];

    const stop = startVisibilityPoll({
      intervalMs: 5_000,
      tick: async () => {
        ticks += 1;
        if (ticks === 1) {
          throw new Error("transient failure");
        }
        if (ticks === 2) {
          throw new Error("fatal failure");
        }
      },
      onError: (caught) => {
        errors.push(caught);
        if (errors.length === 2) {
          stop();
        }
      },
      doc,
      setTimer: timers.setTimer,
      clearTimer: timers.clearTimer,
    });

    await timers.advanceBy(5_000);
    assert.equal(ticks, 1);
    assert.equal(errors.length, 1);
    assert.equal(timers.pendingCount(), 1);

    await timers.advanceBy(5_000);
    assert.equal(ticks, 2);
    assert.equal(errors.length, 2);
    assert.equal(timers.pendingCount(), 0);
    assert.equal(doc.listenerCount(), 0);

    await timers.advanceBy(15_000);
    assert.equal(ticks, 2);
  });

  it("suppresses onError and onExhausted if stopped before an in-flight tick rejects", async () => {
    const doc = createFakeDocument("visible");
    const timers = createFakeTimers();
    let errorCalls = 0;
    let exhaustedCalls = 0;
    /** @type {((error: Error) => void) | null} */
    let rejectInFlight = null;

    const stop = startVisibilityPoll({
      intervalMs: 5_000,
      maxTicks: 1,
      tick: () =>
        new Promise((_resolve, reject) => {
          rejectInFlight = reject;
        }),
      onError: () => {
        errorCalls += 1;
      },
      onExhausted: () => {
        exhaustedCalls += 1;
      },
      doc,
      setTimer: timers.setTimer,
      clearTimer: timers.clearTimer,
    });

    await timers.advanceBy(5_000);
    stop();

    assert.ok(rejectInFlight !== null);
    const failInFlight = /** @type {(error: Error) => void} */ (rejectInFlight);
    failInFlight(new Error("aborted"));
    await flushMicrotasks();

    assert.equal(errorCalls, 0);
    assert.equal(exhaustedCalls, 0);
    assert.equal(timers.pendingCount(), 0);
    assert.equal(doc.listenerCount(), 0);
  });

  it("ignores stale timer callbacks and recovers if shouldRun throws", async () => {
    const doc = createFakeDocument("visible");
    /** @type {Array<() => void>} */
    const callbacks = [];
    let shouldFail = true;
    let ticks = 0;
    let errorCalls = 0;

    const stop = startVisibilityPoll({
      intervalMs: 5_000,
      shouldRun: () => {
        if (shouldFail) {
          shouldFail = false;
          throw new Error("predicate boom");
        }
        return true;
      },
      tick: async () => {
        ticks += 1;
      },
      onError: () => {
        errorCalls += 1;
      },
      doc,
      setTimer: (callback) => {
        callbacks.push(callback);
        return callbacks.length;
      },
      clearTimer: () => {},
    });

    assert.equal(callbacks.length, 1);
    doc.setVisibility("hidden");
    doc.setVisibility("visible");
    await flushMicrotasks();
    assert.equal(errorCalls, 1);
    assert.equal(ticks, 0);
    assert.equal(callbacks.length, 2);

    callbacks[0]();
    await flushMicrotasks();
    assert.equal(ticks, 0);

    callbacks[1]();
    await flushMicrotasks();
    assert.equal(ticks, 1);

    stop();
  });

  it("rejects invalid intervalMs, maxTicks, and mismatched option pairs fail-fast", () => {
    const doc = createFakeDocument("visible");
    const timers = createFakeTimers();

    for (const badInterval of [
      0,
      -1,
      Number.NaN,
      Number.POSITIVE_INFINITY,
      POLL_INTERVAL_MS_MAX + 1,
    ]) {
      assert.throws(
        () =>
          startVisibilityPoll({
            intervalMs: badInterval,
            tick: () => {},
          }),
        /Invariant violation: intervalMs/,
      );
    }

    for (const badTicks of [0, -1, 1.5, Number.NaN, Number.POSITIVE_INFINITY, POLL_TICKS_MAX + 1]) {
      assert.throws(
        () =>
          startVisibilityPoll({
            intervalMs: 5_000,
            maxTicks: badTicks,
            tick: () => {},
            doc,
            setTimer: timers.setTimer,
            clearTimer: timers.clearTimer,
          }),
        /Invariant violation: maxTicks/,
      );
    }

    assert.throws(
      () =>
        startVisibilityPoll(
          /** @type {any} */ ({
            intervalMs: 5_000,
            tick: () => {},
            onExhausted: () => {},
            doc,
          }),
        ),
      /Invariant violation: onExhausted requires maxTicks/,
    );

    assert.throws(
      () =>
        startVisibilityPoll(
          /** @type {any} */ ({
            intervalMs: 5_000,
            tick: () => {},
            doc,
            setTimer: timers.setTimer,
          }),
        ),
      /Invariant violation: setTimer and clearTimer/,
    );

    assert.throws(
      () =>
        startVisibilityPoll({
          intervalMs: 5_000,
          tick: () => {},
          doc,
          setTimer: (callback) => {
            callback();
            return 1;
          },
          clearTimer: () => {},
        }),
      /Invariant violation: setTimer must not invoke callback synchronously/,
    );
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
  const LIVE_POLL_ROUTES = [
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
      relativePath: "routes/schedule/+page.svelte",
      invalidationKey: "app:schedule",
    },
  ];

  it("live-poll and polling views use visibility polling without unguarded loops", async () => {
    const unguardedIntervalPoll =
      /setInterval\s*\([\s\S]{0,400}?(?:invalidate|refresh|refreshBriefing)\s*\(/;

    const livePollSource = await readFile(path.join(SRC_DIR, "lib/live-poll.svelte.ts"), "utf8");
    assert.match(
      livePollSource,
      /import\s*\{[^}]*\bstartVisibilityPoll\b[^}]*\}\s*from\s*["']\$lib\/visibility-poll["']/,
      "lib/live-poll.svelte.ts must import startVisibilityPoll from $lib/visibility-poll",
    );
    assert.match(
      livePollSource,
      /\bstartVisibilityPoll\s*(?:<[^>]+>)?\s*\(/,
      "lib/live-poll.svelte.ts must invoke startVisibilityPoll",
    );

    for (const view of LIVE_POLL_ROUTES) {
      const fullPath = path.join(SRC_DIR, view.relativePath);
      const source = await readFile(fullPath, "utf8");

      assert.match(
        source,
        /import\s*\{[^}]*\bcreateLivePoll\b[^}]*\}\s*from\s*["']\$lib\/live-poll\.svelte["']/,
        `${view.relativePath} must import createLivePoll from $lib/live-poll.svelte`,
      );
      assert.match(
        source,
        /\bcreateLivePoll\s*\(/,
        `${view.relativePath} must invoke createLivePoll`,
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
    assert.match(
      itemDetailSource,
      /import\s*\{[^}]*\bstartVisibilityPoll\b[^}]*\}\s*from\s*["']\$lib\/visibility-poll["']/,
      "ItemDetail.svelte must import startVisibilityPoll from $lib/visibility-poll",
    );
    assert.match(
      itemDetailSource,
      /\bstartVisibilityPoll\s*\(/,
      "ItemDetail.svelte must invoke startVisibilityPoll",
    );
    assert.ok(
      itemDetailSource.includes("garimpo:inbox-item"),
      "ItemDetail.svelte must preserve invalidation key garimpo:inbox-item",
    );
    assert.doesNotMatch(
      itemDetailSource,
      unguardedIntervalPoll,
      "ItemDetail.svelte must not run unguarded setInterval loops for invalidate/refresh",
    );
    assert.doesNotMatch(
      itemDetailSource,
      /setTimeout\s*\(/,
      "ItemDetail.svelte must not chain unguarded setTimeout loops",
    );
  });
});
