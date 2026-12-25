import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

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
/** @type {import("svelte").Component<any>} */
let LiveRefreshControl;
/** @type {import("svelte").Component<any>} */
let machinesPage;
/** @type {import("svelte").Component<any>} */
let runsPage;
/** @type {import("svelte").Component<any>} */
let runDetailPage;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  liveRefresh = /** @type {typeof import("../src/lib/live-refresh")} */ (
    await vite.ssrLoadModule("/src/lib/live-refresh.ts")
  );
  ({ LiveRefreshControl } = await vite.ssrLoadModule("/src/lib/components/ui/index.ts"));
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
  it("renders Pause updates toggle with aria-pressed=false and polite status region", () => {
    const { body } = render(LiveRefreshControl, {
      props: { paused: false, onToggle: () => {} },
    });
    assert.match(body, /<button[^>]*type="button"[^>]*aria-pressed="false"[^>]*>/);
    assert.match(body, /min-h-9/);
    assert.match(body, /Pause updates/);
    assert.match(body, /Live/);
    assert.match(body, /role="status"[^>]*aria-live="polite"/);
    assert.doesNotMatch(body, /Refresh now/);
  });

  it("renders Resume updates and Paused indicator when paused", () => {
    const { body } = render(LiveRefreshControl, {
      props: { paused: true, onToggle: () => {} },
    });
    assert.match(body, /<button[^>]*type="button"[^>]*aria-pressed="true"[^>]*>/);
    assert.match(body, /Resume updates/);
    assert.match(body, /Paused/);
  });

  it("renders optional Refresh now button when onRefresh is provided", () => {
    const { body } = render(LiveRefreshControl, {
      props: { paused: false, onToggle: () => {}, onRefresh: () => {} },
    });
    assert.match(body, /<button[^>]*type="button"[^>]*min-h-9[^>]*>[\s\S]*Refresh now/);
  });

  it("disables the pause toggle when disabled is true", () => {
    const { body } = render(LiveRefreshControl, {
      props: { paused: false, onToggle: () => {}, disabled: true },
    });
    assert.match(body, /<button[^>]*aria-pressed="false"[^>]*disabled/);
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
    assert.match(body, /aria-pressed="false"/);
    assert.match(body, /Pause updates/);
    assert.match(body, /Refresh now/);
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
    assert.match(body, /aria-pressed="false"/);
    assert.match(body, /Pause updates/);
    assert.match(body, /Refresh now/);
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
    assert.match(body, /aria-pressed="false"/);
    assert.match(body, /Pause updates/);
    assert.match(body, /Refresh now/);
    assert.match(body, /Cancel run/);
  });
});
