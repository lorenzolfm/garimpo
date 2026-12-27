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

  it("updates local selection and syncs check query while preserving existing params", () => {
    /** @type {string | null} */
    let selected = null;
    /** @type {Array<{ url: URL; state: { tab: string } }>} */
    const calls = [];
    const pageState = { tab: "checks" };

    const updated = perfLib.syncSelectedCheckQuery({
      checkName: "nextest",
      checkDurationSeries: series,
      selectedCheckName: "clippy",
      currentUrlHref: "https://garimpo.test/performance?project=core&days=30&check=clippy#chart",
      pageState,
      onSelect: (nextCheck) => {
        selected = nextCheck;
      },
      replaceState: (url, state) => {
        calls.push({ url, state });
      },
    });

    assert.equal(updated, true);
    assert.equal(selected, "nextest");
    assert.equal(calls.length, 1);
    assert.equal(
      calls[0].url.href,
      "https://garimpo.test/performance?project=core&days=30&check=nextest#chart",
    );
    assert.equal(calls[0].state, pageState);
  });

  it("is a no-op when series is null, checkName is unknown, or selection is unchanged", () => {
    let selectCalls = 0;
    let replaceCalls = 0;

    const base = {
      currentUrlHref: "https://garimpo.test/performance?days=30",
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
        checkDurationSeries: null,
        selectedCheckName: null,
      }),
      false,
    );
    assert.equal(
      perfLib.syncSelectedCheckQuery({
        ...base,
        checkName: "unknown-check",
        checkDurationSeries: series,
        selectedCheckName: "clippy",
      }),
      false,
    );
    assert.equal(
      perfLib.syncSelectedCheckQuery({
        ...base,
        checkName: "clippy",
        checkDurationSeries: series,
        selectedCheckName: "clippy",
      }),
      false,
    );

    assert.equal(selectCalls, 0);
    assert.equal(replaceCalls, 0);
  });

  it("still updates local selection when replaceState throws", () => {
    /** @type {string | null} */
    let selected = null;
    /** @type {unknown[]} */
    const logged = [];
    const boom = new Error("history unavailable");

    const updated = perfLib.syncSelectedCheckQuery({
      checkName: "nextest",
      checkDurationSeries: series,
      selectedCheckName: "clippy",
      currentUrlHref: "https://garimpo.test/projects/core/observability?days=14",
      pageState: {},
      onSelect: (nextCheck) => {
        selected = nextCheck;
      },
      replaceState: () => {
        throw boom;
      },
      onError: (caught) => {
        logged.push(caught);
      },
    });

    assert.equal(updated, true);
    assert.equal(selected, "nextest");
    assert.deepEqual(logged, [boom]);
  });

  it("falls back to console.error when replaceState throws and onError is omitted", () => {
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
      const updated = perfLib.syncSelectedCheckQuery({
        checkName: "clippy",
        checkDurationSeries: series,
        selectedCheckName: null,
        currentUrlHref: "https://garimpo.test/performance",
        pageState: {},
        onSelect: (nextCheck) => {
          selected = nextCheck;
        },
        replaceState: () => {
          throw boom;
        },
      });
      assert.equal(updated, true);
    } finally {
      console.error = originalError;
    }

    assert.equal(selected, "clippy");
    assert.deepEqual(consoleCalls, [["Failed to sync selected check to URL:", boom]]);
  });
});

describe("runRetryInvalidation", () => {
  it("skips invalidation and state transitions when already pending", async () => {
    let invalidateCalls = 0;
    let retryingCalls = 0;
    let clearCalls = 0;
    let failureCalls = 0;

    const succeeded = await perfLib.runRetryInvalidation({
      isPending: true,
      dependency: "garimpo:performance",
      errorLabel: "Retry performance load failed:",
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

    assert.equal(succeeded, false);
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

    const succeeded = await perfLib.runRetryInvalidation({
      isPending: false,
      dependency: "garimpo:performance",
      errorLabel: "Retry performance load failed:",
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

    assert.equal(succeeded, true);
    assert.deepEqual(dependencies, ["garimpo:performance"]);
    assert.deepEqual(events, ["retrying:true", "clearFailure", "invalidate", "retrying:false"]);
    assert.deepEqual(failures, []);
  });

  it("passes trimmed Error message to onFailure and resets retrying in finally", async () => {
    /** @type {boolean[]} */
    const retryingStates = [];
    /** @type {string[]} */
    const failures = [];
    /** @type {Array<[string, unknown]>} */
    const errors = [];
    const boom = new Error("  upstream timeout  ");

    const succeeded = await perfLib.runRetryInvalidation({
      isPending: false,
      dependency: "garimpo:project-observability",
      errorLabel: "Retry observability load failed:",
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
      onError: (label, caught) => {
        errors.push([label, caught]);
      },
    });

    assert.equal(succeeded, false);
    assert.deepEqual(retryingStates, [true, false]);
    assert.deepEqual(failures, ["upstream timeout"]);
    assert.deepEqual(errors, [["Retry observability load failed:", boom]]);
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
        const succeeded = await perfLib.runRetryInvalidation({
          isPending: false,
          dependency: "garimpo:performance",
          errorLabel: "Retry performance load failed:",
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
        assert.equal(succeeded, false);
      } finally {
        console.error = originalError;
      }

      assert.deepEqual(retryingStates, [true, false]);
      assert.deepEqual(failures, ["Retry request failed."]);
      assert.deepEqual(consoleCalls, [["Retry performance load failed:", thrown]]);
    }
  });
});
