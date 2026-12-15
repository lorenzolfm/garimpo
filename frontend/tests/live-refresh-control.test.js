import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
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
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ LiveRefreshControl } = await vite.ssrLoadModule("/src/lib/components/ui/index.ts"));
  machinesPage = (await vite.ssrLoadModule("/src/routes/machines/+page.svelte")).default;
  runsPage = (await vite.ssrLoadModule("/src/routes/runs/+page.svelte")).default;
  runDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

describe("LiveRefreshControl", () => {
  it("renders Pause updates toggle with aria-pressed=false and polite status region", () => {
    const { body } = render(LiveRefreshControl, {
      props: { paused: false, onToggle: () => {} },
    });
    assert.match(body, /<button[^>]*type="button"[^>]*aria-pressed="false"[^>]*>/);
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
    assert.match(body, /<button[^>]*type="button"[^>]*>[\s\S]*Refresh now/);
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
});

describe("monitoring routes adopt LiveRefreshControl", () => {
  it("renders pause and refresh controls on /machines", () => {
    const { body } = render(machinesPage, {
      props: { data: { pageTitle: "Machines", problem: null, workers: [] } },
    });
    assert.match(body, /aria-pressed="false"/);
    assert.match(body, /Pause updates/);
    assert.match(body, /Refresh now/);
  });

  it("renders pause and refresh controls beside Run a project on /runs", () => {
    const { body } = render(runsPage, {
      props: { data: { pageTitle: "Runs", problem: null, runs: [], slugs: {} } },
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
          project: { slug: "api-service", repository: "lorenzolfm/api-service" },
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
