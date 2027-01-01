import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

const NO_PUBLISHERS = {
  kind: /** @type {const} */ ("loaded"),
  inventory: { machines: [], machinesMax: 64, usedBytes: "0", maxBytes: "10737418240" },
};

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/live-refresh")} */
let liveRefresh;
/** @type {typeof import("../src/lib/live-poll.svelte")} */
let livePoll;
/** @type {import("svelte").Component<any>} */
let LiveRefreshControl;
/** @type {import("svelte").Component<any>} */
let machinesPage;
/** @type {import("svelte").Component<any>} */
let runsPage;
/** @type {import("svelte").Component<any>} */
let runDetailPage;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  liveRefresh = /** @type {typeof import("../src/lib/live-refresh")} */ (
    await vite.ssrLoadModule("/src/lib/live-refresh.ts")
  );
  livePoll = /** @type {typeof import("../src/lib/live-poll.svelte")} */ (
    await vite.ssrLoadModule("/src/lib/live-poll.svelte.ts")
  );
  LiveRefreshControl = (
    await vite.ssrLoadModule("/src/lib/components/ui/LiveRefreshControl.svelte")
  ).default;
  machinesPage = (await vite.ssrLoadModule("/src/routes/machines/+page.svelte")).default;
  runsPage = (await vite.ssrLoadModule("/src/routes/runs/+page.svelte")).default;
  runDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
});

after(async () => {
  if (vite !== undefined) {
    await vite.close();
  }
});

describe("live-refresh state model", () => {
  it("resolves legal states and rejects invalid status or paused inputs", () => {
    const { resolveLiveRefreshIndicator, resolveLiveRefreshState } = liveRefresh;

    assert.equal(resolveLiveRefreshState(false, "live"), "live");
    assert.equal(resolveLiveRefreshState(false, "connecting"), "connecting");
    assert.equal(resolveLiveRefreshState(false, "retrying"), "retrying");
    assert.equal(resolveLiveRefreshState(true, "live"), "paused");
    assert.equal(resolveLiveRefreshState(true, "retrying"), "paused");

    assert.equal(resolveLiveRefreshIndicator("paused").pulse, false);
    assert.equal(resolveLiveRefreshIndicator("live").label, "Live");
    assert.equal(resolveLiveRefreshIndicator("connecting").label, "Connecting");
    const retrying = resolveLiveRefreshIndicator("retrying");
    assert.equal(retrying.label, "Reconnecting");
    assert.equal(retrying.dot, "bg-status-warning-dot");
    assert.equal(retrying.text, "text-status-warning-text");

    assert.throws(
      () => resolveLiveRefreshState(false, /** @type {any} */ ("unknown")),
      /unknown LiveRefreshStatus/,
    );
    assert.throws(
      () => resolveLiveRefreshState(true, /** @type {any} */ ("paused")),
      /unknown LiveRefreshStatus/,
    );
    assert.throws(
      () => resolveLiveRefreshState(true, /** @type {any} */ ("toString")),
      /unknown LiveRefreshStatus/,
    );
    assert.throws(
      () => resolveLiveRefreshState(/** @type {any} */ ("yes"), "live"),
      /paused must be a boolean/,
    );
    assert.throws(
      () => resolveLiveRefreshIndicator(/** @type {any} */ ("unknown")),
      /unknown LiveRefreshState/,
    );
  });

  it("announces pause, resume, disconnect, and reconnect transitions without initial noise", () => {
    const { resolveLiveRefreshAnnouncement } = liveRefresh;

    assert.equal(resolveLiveRefreshAnnouncement(undefined, "live"), null);
    assert.equal(resolveLiveRefreshAnnouncement(undefined, "connecting"), null);
    assert.equal(resolveLiveRefreshAnnouncement("live", "live"), null);
    assert.equal(resolveLiveRefreshAnnouncement("connecting", "live"), null);

    assert.equal(resolveLiveRefreshAnnouncement("live", "paused"), "Live updates paused");
    assert.equal(resolveLiveRefreshAnnouncement("retrying", "paused"), "Live updates paused");
    assert.equal(resolveLiveRefreshAnnouncement("paused", "live"), "Live updates active");
    assert.equal(resolveLiveRefreshAnnouncement("paused", "connecting"), "Live updates active");
    assert.equal(resolveLiveRefreshAnnouncement("live", "retrying"), "Reconnecting live updates");
    assert.equal(
      resolveLiveRefreshAnnouncement("connecting", "retrying"),
      "Reconnecting live updates",
    );
    assert.equal(resolveLiveRefreshAnnouncement("retrying", "live"), "Live updates active");

    assert.throws(
      () => resolveLiveRefreshAnnouncement(/** @type {any} */ ("bad"), "live"),
      /unknown previous LiveRefreshState/,
    );
    assert.throws(
      () => resolveLiveRefreshAnnouncement("live", /** @type {any} */ ("bad")),
      /unknown next LiveRefreshState/,
    );
  });
});

describe("LiveRefreshControl", () => {
  it("renders Pause updates toggle without aria-pressed and with polite status region", () => {
    const { body } = render(LiveRefreshControl, {
      props: { paused: false, onToggle: () => {} },
    });
    assert.match(body, /<button[^>]*type="button"[^>]*>/);
    assert.doesNotMatch(body, /\baria-pressed=/);
    assert.match(body, /<button[^>]*min-h-11 sm:min-h-9/);
    assert.match(body, /Pause updates/);
    assert.match(body, /Live/);
    assert.match(body, /role="status"[^>]*aria-live="polite"/);
    assert.doesNotMatch(body, /Refresh now/);
  });

  it("renders Resume updates and Paused indicator when paused without aria-pressed", () => {
    const { body } = render(LiveRefreshControl, {
      props: { paused: true, onToggle: () => {} },
    });
    assert.match(body, /<button[^>]*type="button"[^>]*>/);
    assert.doesNotMatch(body, /\baria-pressed=/);
    assert.match(body, /Resume updates/);
    assert.match(body, /Paused/);
  });

  it("renders optional Refresh now button when onRefresh is provided", () => {
    const { body } = render(LiveRefreshControl, {
      props: { paused: false, onToggle: () => {}, onRefresh: () => {} },
    });
    assert.match(body, /<div[^>]*gap-1\s[^>]*sm:gap-0/);
    assert.match(body, /<span[^>]*min-h-11 sm:min-h-9/);
    assert.equal(body.match(/<button[^>]*min-h-11 sm:min-h-9/g)?.length, 2);
    assert.equal(body.match(/<span[^>]*hidden\s[^>]*w-px[^>]*sm:block/g)?.length, 2);
    assert.match(
      body,
      /<button[^>]*type="button"[^>]*aria-busy="false"[^>]*min-h-9[^>]*>[\s\S]*Refresh now/,
    );
    assert.doesNotMatch(body, /Refreshing\.\.\./);
    assert.doesNotMatch(body, /animate-spin/);
  });

  it("renders inline spinner, Refreshing... text, aria-busy, and aria-disabled", () => {
    const { body } = render(LiveRefreshControl, {
      props: { paused: false, refreshing: true, onToggle: () => {}, onRefresh: () => {} },
    });
    const refreshButton =
      /<button[^>]*type="button"[^>]*aria-busy="true"[^>]*>[\s\S]*?<\/button>/.exec(body);
    assert.ok(refreshButton !== null, "expected busy refresh button");
    assert.match(refreshButton[0], /\baria-disabled="true"/);
    assert.doesNotMatch(refreshButton[0], /\sdisabled(?:=|\s|>)/);
    assert.match(refreshButton[0], /Refreshing\.\.\./);
    assert.match(refreshButton[0], /<svg[^>]*aria-hidden="true"[^>]*animate-spin/);
    assert.doesNotMatch(body, /Refresh now/);
  });

  it("rejects non-boolean refreshing and disabled props", () => {
    assert.throws(
      () =>
        render(LiveRefreshControl, {
          props: {
            paused: false,
            refreshing: /** @type {any} */ ("yes"),
            onToggle: () => {},
            onRefresh: () => {},
          },
        }).body,
      /refreshing must be a boolean/,
    );
    assert.throws(
      () =>
        render(LiveRefreshControl, {
          props: {
            paused: false,
            disabled: /** @type {any} */ ("yes"),
            onToggle: () => {},
          },
        }).body,
      /disabled must be a boolean/,
    );
  });

  it("disables the pause toggle when disabled is true", () => {
    const { body } = render(LiveRefreshControl, {
      props: { paused: false, onToggle: () => {}, disabled: true },
    });
    assert.match(body, /<button[^>]*type="button"[^>]*disabled/);
    assert.doesNotMatch(body, /\baria-pressed=/);
  });

  it("labels every connection state in text and hides its dot from screen readers", () => {
    const states = [
      { paused: false, status: "live", label: "Live" },
      { paused: false, status: "connecting", label: "Connecting" },
      { paused: false, status: "retrying", label: "Reconnecting" },
      { paused: true, status: "live", label: "Paused" },
    ];
    for (const { paused, status, label } of states) {
      const { body } = render(LiveRefreshControl, {
        props: { paused, status, onToggle: () => {} },
      });
      const dots = body.match(/<span\b[^>]*\brounded-full\b[^>]*>/g) ?? [];
      assert.equal(dots.length, 1, `expected one status dot for ${label}`);
      assert.match(dots[0], /\baria-hidden="true"/);
      assert.match(body, new RegExp(`<span>${label}</span>`));
    }
  });

  it("rejects unknown status values instead of falling back to Live", () => {
    assert.throws(
      () =>
        render(LiveRefreshControl, {
          props: { paused: false, status: "invalid", onToggle: () => {} },
        }).body,
      /unknown LiveRefreshStatus/,
    );
    assert.throws(
      () =>
        render(LiveRefreshControl, {
          props: { paused: true, status: "invalid", onToggle: () => {} },
        }).body,
      /unknown LiveRefreshStatus/,
    );
  });
});

describe("createLivePoll controller", () => {
  it("tracks failure status as retrying and clears it on the next successful refresh", async () => {
    let shouldFail = true;
    /** @type {unknown[]} */
    const errors = [];
    const poll = livePoll.createLivePoll({
      intervalMs: 5_000,
      autoStart: false,
      refresh: async () => {
        if (shouldFail) {
          throw new Error("backend timeout");
        }
      },
      onError: (caught) => errors.push(caught),
    });

    assert.equal(poll.paused, false);
    assert.equal(poll.refreshing, false);
    assert.equal(poll.refreshFailed, false);
    assert.equal(poll.status, "live");

    await poll.refresh();
    assert.equal(poll.refreshing, false);
    assert.equal(poll.refreshFailed, true);
    assert.equal(poll.status, "retrying");
    assert.equal(errors.length, 1);

    shouldFail = false;
    await poll.refresh();
    assert.equal(poll.refreshing, false);
    assert.equal(poll.refreshFailed, false);
    assert.equal(poll.status, "live");
  });

  it("ignores overlapping refresh calls while a refresh is already in flight", async () => {
    /** @type {() => void} */
    let release = () => {};
    let calls = 0;
    const poll = livePoll.createLivePoll({
      intervalMs: 5_000,
      autoStart: false,
      refresh: () =>
        new Promise((resolve) => {
          calls += 1;
          release = resolve;
        }),
    });

    const first = poll.refresh();
    assert.equal(poll.refreshing, true);
    const second = poll.refresh();
    assert.equal(calls, 1);

    release();
    await Promise.all([first, second]);
    assert.equal(poll.refreshing, false);
    assert.equal(calls, 1);
  });

  it("triggers an immediate refresh on resume and respects enabled and baseStatus", async () => {
    let calls = 0;
    let enabled = true;
    /** @type {"live" | "connecting"} */
    let baseStatus = "connecting";
    const poll = livePoll.createLivePoll({
      intervalMs: 5_000,
      autoStart: false,
      enabled: () => enabled,
      baseStatus: () => baseStatus,
      refresh: async () => {
        calls += 1;
      },
    });

    assert.equal(poll.status, "connecting");
    poll.togglePause();
    assert.equal(poll.paused, true);
    assert.equal(calls, 0);

    poll.togglePause();
    assert.equal(poll.paused, false);
    await Promise.resolve();
    assert.equal(calls, 1);

    enabled = false;
    assert.equal(poll.effectivePaused, true);
    poll.togglePause();
    assert.equal(poll.paused, false);
    await poll.refresh();
    assert.equal(calls, 1);

    enabled = true;
    baseStatus = "live";
    assert.equal(poll.status, "live");
  });

  it("triggers an immediate refresh when tab visibility returns from hidden", async () => {
    let calls = 0;
    /** @type {DocumentVisibilityState} */
    let visibilityState = "hidden";
    /** @type {Set<() => void>} */
    const listeners = new Set();
    const doc = {
      get visibilityState() {
        return visibilityState;
      },
      addEventListener(/** @type {"visibilitychange"} */ _type, /** @type {() => void} */ fn) {
        listeners.add(fn);
      },
      removeEventListener(/** @type {"visibilitychange"} */ _type, /** @type {() => void} */ fn) {
        listeners.delete(fn);
      },
    };
    const poll = livePoll.createLivePoll({
      intervalMs: 5_000,
      autoStart: false,
      doc,
      refresh: async () => {
        calls += 1;
      },
    });

    const stop = poll.startPolling({
      setTimer: () => 1,
      clearTimer: () => {},
    });
    assert.equal(calls, 0);

    visibilityState = "visible";
    for (const listener of listeners) {
      listener();
    }
    await Promise.resolve();
    assert.equal(calls, 1);
    stop();
  });

  it("skips paused ticks and rejects overlapping poll loops", async () => {
    let calls = 0;
    /** @type {DocumentVisibilityState} */
    let visibilityState = "hidden";
    /** @type {Set<() => void>} */
    const listeners = new Set();
    /** @type {(() => void) | null} */
    let scheduled = null;
    const doc = {
      get visibilityState() {
        return visibilityState;
      },
      addEventListener(/** @type {"visibilitychange"} */ _type, /** @type {() => void} */ fn) {
        listeners.add(fn);
      },
      removeEventListener(/** @type {"visibilitychange"} */ _type, /** @type {() => void} */ fn) {
        listeners.delete(fn);
      },
    };
    const poll = livePoll.createLivePoll({
      intervalMs: 5_000,
      autoStart: false,
      doc,
      refresh: async () => {
        calls += 1;
      },
    });

    poll.togglePause();
    assert.equal(poll.paused, true);

    const stop = poll.startPolling({
      setTimer: (callback) => {
        scheduled = callback;
        return 1;
      },
      clearTimer: () => {
        scheduled = null;
      },
    });

    assert.throws(
      () =>
        poll.startPolling({
          setTimer: () => 2,
          clearTimer: () => {},
        }),
      /polling is already active/,
    );

    visibilityState = "visible";
    for (const listener of listeners) {
      listener();
    }
    await Promise.resolve();
    assert.equal(calls, 0);

    const fire = /** @type {(() => void) | null} */ (scheduled);
    assert.ok(fire !== null, "expected poll to schedule next tick after skipping paused tick");
    fire();
    await Promise.resolve();
    assert.equal(calls, 0);

    stop();
    stop();
    const restartStop = poll.startPolling({
      setTimer: () => 3,
      clearTimer: () => {},
    });
    restartStop();
  });

  it("does not let a stale refresh overwrite a newer setRefreshFailed update", async () => {
    /** @type {() => void} */
    let resolveRefresh = () => {};
    const poll = livePoll.createLivePoll({
      intervalMs: 5_000,
      autoStart: false,
      refresh: () =>
        new Promise((resolve) => {
          resolveRefresh = resolve;
        }),
    });

    const pending = poll.refresh();
    poll.setRefreshFailed(true);
    assert.equal(poll.refreshFailed, true);
    assert.equal(poll.status, "retrying");

    resolveRefresh();
    await pending;
    assert.equal(poll.refreshFailed, true);
    assert.equal(poll.status, "retrying");
  });

  it("rejects invalid createLivePoll and startPolling options", () => {
    assert.throws(
      () =>
        livePoll.createLivePoll({
          intervalMs: 0,
          autoStart: false,
          refresh: async () => {},
        }),
      /intervalMs must be positive/,
    );
    assert.throws(
      () =>
        livePoll.createLivePoll({
          intervalMs: Number.NaN,
          autoStart: false,
          refresh: async () => {},
        }),
      /intervalMs must be finite/,
    );
    assert.throws(
      () =>
        livePoll.createLivePoll(
          /** @type {any} */ ({
            intervalMs: 5_000,
            autoStart: false,
            refresh: async () => {},
            onError: () => {},
            errorMessage: "Duplicate error config",
          }),
        ),
      /onError and errorMessage cannot both be provided/,
    );
    assert.throws(
      () =>
        livePoll.createLivePoll({
          intervalMs: 5_000,
          autoStart: false,
          refresh: async () => {},
          errorMessage: "   ",
        }),
      /errorMessage must not be empty/,
    );

    const poll = livePoll.createLivePoll({
      intervalMs: 5_000,
      autoStart: false,
      refresh: async () => {},
      baseStatus: /** @type {any} */ (() => "retrying"),
    });
    assert.throws(() => poll.status, /baseStatus must return "live" or "connecting"/);
    assert.throws(
      () => poll.setRefreshFailed(/** @type {any} */ ("yes")),
      /failed must be a boolean/,
    );
    assert.throws(
      () => poll.startPolling(/** @type {any} */ ({ setTimer: () => 1 })),
      /setTimer and clearTimer must both be provided or both omitted/,
    );
    assert.throws(
      () => poll.startPolling(/** @type {any} */ ({ clearTimer: () => {} })),
      /setTimer and clearTimer must both be provided or both omitted/,
    );
  });
});

describe("monitoring routes adopt LiveRefreshControl", () => {
  it("renders pause and refresh controls on /machines", () => {
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [],
        },
      },
    });
    assert.match(body, /Pause updates/);
    assert.match(body, /Refresh now/);
    assert.match(body, /aria-busy="false"/);
  });

  it("renders pause and refresh controls beside Run a project on /runs", () => {
    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          problem: null,
          runs: [],
          projectSummaries: {},
          projects: [],
          filters: { projectId: null, state: null },
          show: 50,
          paging: { state: "complete" },
        },
      },
    });
    assert.match(body, /Pause updates/);
    assert.match(body, /Refresh now/);
    assert.match(body, /aria-busy="false"/);
    assert.match(body, /Run a project/);
  });

  it("renders pause and refresh controls in the run detail header", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #42",
          project: { slug: "api-service", repository: "lorenzolfm/api-service", mode: "gate" },
          workerNames: {},
          run: {
            id: "42",
            projectId: "1",
            state: "running",
            refName: "refs/heads/main",
            headSha: "8f3a1c2d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b",
            trigger: "push",
            actor: "lorenzo",
            createdAt: "2026-12-14T09:00:00.000Z",
            startedAt: "2026-12-14T09:00:02.000Z",
            finishedAt: null,
            cancelReason: null,
          },
          jobs: [],
        },
        form: null,
      },
    });
    assert.match(body, /Pause updates/);
    assert.match(body, /Refresh now/);
    assert.match(body, /Cancel run/);
  });
});
