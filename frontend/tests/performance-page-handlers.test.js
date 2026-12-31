import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("../src/lib/performance")} */
let perfLib;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  perfLib = /** @type {typeof import("../src/lib/performance")} */ (
    await vite.ssrLoadModule("/src/lib/performance.ts")
  );
});

after(async () => {
  await vite.close();
});

describe("syncSelectedCheckQuery", () => {
  const series = [{ checkName: "clippy" }, { checkName: "nextest" }];

  it("updates local selection and syncs check query without mutating currentUrl", () => {
    /** @type {string | null} */
    let selected = null;
    /** @type {Array<{ url: URL; state: { tab: string } }>} */
    const calls = [];
    const pageState = { tab: "checks" };
    const currentUrl = new URL(
      "https://garimpo.test/performance?project=core&days=30&check=clippy#chart",
    );

    const outcome = perfLib.syncSelectedCheckQuery({
      checkName: "nextest",
      checkDurationSeries: series,
      selectedCheckName: "clippy",
      currentUrl,
      pageState,
      onSelect: (nextCheck) => {
        selected = nextCheck;
      },
      replaceState: (url, state) => {
        calls.push({ url, state });
      },
    });

    assert.equal(outcome, "synced");
    assert.equal(selected, "nextest");
    assert.equal(calls.length, 1);
    assert.equal(
      calls[0].url.href,
      "https://garimpo.test/performance?project=core&days=30&check=nextest#chart",
    );
    assert.equal(
      currentUrl.href,
      "https://garimpo.test/performance?project=core&days=30&check=clippy#chart",
    );
    assert.equal(calls[0].state, pageState);
  });

  it("returns unchanged when series is empty, checkName is unknown, or selection matches", () => {
    let selectCalls = 0;
    let replaceCalls = 0;

    const base = {
      currentUrl: new URL("https://garimpo.test/performance?days=30"),
      pageState: {},
      onSelect: () => {
        selectCalls += 1;
      },
      replaceState: () => {
        replaceCalls += 1;
      },
    };

    assert.equal(
      perfLib.syncSelectedCheckQuery({
        ...base,
        checkName: "clippy",
        checkDurationSeries: [],
        selectedCheckName: null,
      }),
      "unchanged",
    );
    assert.equal(
      perfLib.syncSelectedCheckQuery({
        ...base,
        checkName: "unknown-check",
        checkDurationSeries: series,
        selectedCheckName: "clippy",
      }),
      "unchanged",
    );
    assert.equal(
      perfLib.syncSelectedCheckQuery({
        ...base,
        checkName: "clippy",
        checkDurationSeries: series,
        selectedCheckName: "clippy",
      }),
      "unchanged",
    );

    assert.equal(selectCalls, 0);
    assert.equal(replaceCalls, 0);
  });

  it("keeps local selection, logs, and reports url_sync_failed when replaceState throws", () => {
    /** @type {string | null} */
    let selected = null;
    /** @type {unknown[][]} */
    const consoleCalls = [];
    const originalError = console.error;
    const boom = new Error("replaceState blocked");
    console.error = (...args) => {
      consoleCalls.push(args);
    };

    try {
      const outcome = perfLib.syncSelectedCheckQuery({
        checkName: "clippy",
        checkDurationSeries: series,
        selectedCheckName: null,
        currentUrl: new URL("https://garimpo.test/performance"),
        pageState: {},
        onSelect: (nextCheck) => {
          selected = nextCheck;
        },
        replaceState: () => {
          throw boom;
        },
      });
      assert.equal(outcome, "url_sync_failed");
    } finally {
      console.error = originalError;
    }

    assert.equal(selected, "clippy");
    assert.deepEqual(consoleCalls, [["Failed to sync selected check to URL:", boom]]);
  });

  it("rejects invalid currentUrl without invoking onSelect", () => {
    let selectCalls = 0;
    assert.throws(
      () =>
        perfLib.syncSelectedCheckQuery({
          checkName: "clippy",
          checkDurationSeries: series,
          selectedCheckName: null,
          currentUrl: /** @type {URL} */ (/** @type {unknown} */ ("not-a-url")),
          pageState: {},
          onSelect: () => {
            selectCalls += 1;
          },
          replaceState: () => {},
        }),
      /Invariant violation: currentUrl must be a URL/,
    );
    assert.throws(
      () =>
        perfLib.syncSelectedCheckQuery({
          checkName: "clippy",
          checkDurationSeries: series,
          selectedCheckName: null,
          currentUrl: /** @type {URL} */ (/** @type {unknown} */ ({ href: "not-a-url" })),
          pageState: {},
          onSelect: () => {
            selectCalls += 1;
          },
          replaceState: () => {},
        }),
      TypeError,
    );
    assert.equal(selectCalls, 0);
  });
});

describe("runRetryInvalidation", () => {
  it("skips invalidation and state transitions when already pending", async () => {
    let invalidateCalls = 0;
    let retryingCalls = 0;
    let clearCalls = 0;
    let failureCalls = 0;

    const outcome = await perfLib.runRetryInvalidation({
      isPending: true,
      dependency: perfLib.PERFORMANCE_DEPENDENCY,
      invalidate: async () => {
        invalidateCalls += 1;
      },
      setRetrying: () => {
        retryingCalls += 1;
      },
      clearFailure: () => {
        clearCalls += 1;
      },
      onFailure: () => {
        failureCalls += 1;
      },
    });

    assert.equal(outcome, "skipped");
    assert.equal(invalidateCalls, 0);
    assert.equal(retryingCalls, 0);
    assert.equal(clearCalls, 0);
    assert.equal(failureCalls, 0);
  });

  it("toggles retrying, clears prior failure, and awaits invalidate on success", async () => {
    /** @type {string[]} */
    const events = [];
    /** @type {string[]} */
    const dependencies = [];
    /** @type {string[]} */
    const failures = [];

    const outcome = await perfLib.runRetryInvalidation({
      isPending: false,
      dependency: perfLib.PERFORMANCE_DEPENDENCY,
      invalidate: async (dep) => {
        events.push("invalidate");
        dependencies.push(dep);
      },
      setRetrying: (value) => {
        events.push(`retrying:${value}`);
      },
      clearFailure: () => {
        events.push("clearFailure");
      },
      onFailure: (message) => {
        failures.push(message);
      },
    });

    assert.equal(outcome, "succeeded");
    assert.deepEqual(dependencies, ["garimpo:performance"]);
    assert.deepEqual(events, ["retrying:true", "clearFailure", "invalidate", "retrying:false"]);
    assert.deepEqual(failures, []);
  });

  it("passes trimmed Error message to onFailure and resets retrying", async () => {
    /** @type {boolean[]} */
    const retryingStates = [];
    /** @type {string[]} */
    const failures = [];
    /** @type {unknown[][]} */
    const consoleCalls = [];
    const originalError = console.error;
    const boom = new Error("  upstream timeout  ");
    console.error = (...args) => {
      consoleCalls.push(args);
    };

    try {
      const outcome = await perfLib.runRetryInvalidation({
        isPending: false,
        dependency: perfLib.PROJECT_OBSERVABILITY_DEPENDENCY,
        invalidate: async () => {
          throw boom;
        },
        setRetrying: (value) => {
          retryingStates.push(value);
        },
        clearFailure: () => {},
        onFailure: (message) => {
          failures.push(message);
        },
      });
      assert.equal(outcome, "failed");
    } finally {
      console.error = originalError;
    }

    assert.deepEqual(retryingStates, [true, false]);
    assert.deepEqual(failures, ["upstream timeout"]);
    assert.deepEqual(consoleCalls, [["Retry observability load failed:", boom]]);
  });

  it("falls back to default error message for blank or non-Error throws", async () => {
    for (const thrown of [new Error("   "), "network down", null]) {
      /** @type {boolean[]} */
      const retryingStates = [];
      /** @type {string[]} */
      const failures = [];
      /** @type {unknown[][]} */
      const consoleCalls = [];
      const originalError = console.error;
      console.error = (...args) => {
        consoleCalls.push(args);
      };

      try {
        const outcome = await perfLib.runRetryInvalidation({
          isPending: false,
          dependency: perfLib.PERFORMANCE_DEPENDENCY,
          invalidate: async () => {
            throw thrown;
          },
          setRetrying: (value) => {
            retryingStates.push(value);
          },
          clearFailure: () => {},
          onFailure: (message) => {
            failures.push(message);
          },
        });
        assert.equal(outcome, "failed");
      } finally {
        console.error = originalError;
      }

      assert.deepEqual(retryingStates, [true, false]);
      assert.deepEqual(failures, ["Retry request failed."]);
      assert.deepEqual(consoleCalls, [["Retry performance load failed:", thrown]]);
    }
  });

  it("resets retrying in finally even if clearFailure throws", async () => {
    /** @type {boolean[]} */
    const retryingStates = [];
    let invalidateCalls = 0;

    await assert.rejects(
      () =>
        perfLib.runRetryInvalidation({
          isPending: false,
          dependency: perfLib.PERFORMANCE_DEPENDENCY,
          invalidate: async () => {
            invalidateCalls += 1;
          },
          setRetrying: (value) => {
            retryingStates.push(value);
          },
          clearFailure: () => {
            throw new Error("clear failed");
          },
          onFailure: () => {},
        }),
      /clear failed/,
    );

    assert.deepEqual(retryingStates, [true, false]);
    assert.equal(invalidateCalls, 0);
  });

  it("rejects unknown dependency keys via invariant check", async () => {
    let retryingCalls = 0;
    await assert.rejects(
      () =>
        perfLib.runRetryInvalidation({
          isPending: false,
          dependency: /** @type {import("../src/lib/performance").PerformanceDependency} */ (
            /** @type {unknown} */ ("garimpo:unknown")
          ),
          invalidate: async () => {},
          setRetrying: () => {
            retryingCalls += 1;
          },
          clearFailure: () => {},
          onFailure: () => {},
        }),
      /Invariant violation: unknown performance dependency/,
    );
    assert.equal(retryingCalls, 0);
  });
});

describe("performanceRouteId", () => {
  it("maps each known performance dependency to its SvelteKit route id", () => {
    assert.equal(perfLib.performanceRouteId(perfLib.PERFORMANCE_DEPENDENCY), "/performance");
    assert.equal(
      perfLib.performanceRouteId(perfLib.PROJECT_OBSERVABILITY_DEPENDENCY),
      "/projects/[slug]/observability",
    );
  });

  it("rejects unknown performance dependencies", () => {
    assert.throws(
      () =>
        perfLib.performanceRouteId(
          /** @type {import("../src/lib/performance").PerformanceDependency} */ (
            /** @type {unknown} */ ("garimpo:unknown")
          ),
        ),
      /Invariant violation: unknown performance dependency/,
    );
  });
});
