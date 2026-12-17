import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/run-waterfall")} */
let waterfall;
/** @type {import("svelte").Component<any>} */
let runWaterfallComponent;
/** @type {import("svelte").Component<any>} */
let cargoTimingsComponent;
/** @type {import("svelte").Component<any>} */
let runDetailPage;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  waterfall = /** @type {typeof import("../src/lib/run-waterfall")} */ (
    await vite.ssrLoadModule("/src/lib/run-waterfall.ts")
  );
  runWaterfallComponent = (await vite.ssrLoadModule("/src/lib/components/RunWaterfall.svelte"))
    .default;
  cargoTimingsComponent = (await vite.ssrLoadModule("/src/lib/components/CargoTimings.svelte"))
    .default;
  runDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
});

after(async () => {
  if (vite !== undefined) {
    await vite.close();
  }
});

/** @type {import("../src/lib/runs").RunView} */
const sampleRun = {
  id: "301",
  projectId: "1",
  trigger: "pull_request",
  priority: "normal",
  refName: "refs/heads/feat-waterfall",
  headSha: "a1b2c3d4e5f67890abcdef1234567890abcdef12",
  actor: "lorenzolfm",
  state: "failed",
  cancelReason: null,
  createdAt: "2026-12-15T10:00:00.000Z",
  startedAt: "2026-12-15T10:00:10.000Z",
  finishedAt: "2026-12-15T10:01:40.000Z",
};

/**
 * @param {Partial<import("../src/lib/runs").JobView>} overrides
 * @returns {import("../src/lib/runs").JobView}
 */
function makeJob(overrides) {
  return {
    id: "1",
    name: "nix-eval",
    kind: "nix_eval",
    state: "succeeded",
    attempt: 1,
    maxAttempts: 3,
    workerId: "7",
    exitCode: 0,
    summary: null,
    leaseExpiresAt: null,
    createdAt: "2026-12-15T10:00:00.000Z",
    startedAt: "2026-12-15T10:00:10.000Z",
    finishedAt: "2026-12-15T10:00:30.000Z",
    dependsOn: [],
    ...overrides,
  };
}

describe("run waterfall helpers", () => {
  it("computes shared timeline geometry and wait vs execution segments", () => {
    const jobs = [
      makeJob({
        id: "1",
        name: "nix-eval",
        createdAt: "2026-12-15T10:00:00.000Z",
        startedAt: "2026-12-15T10:00:10.000Z",
        finishedAt: "2026-12-15T10:00:30.000Z",
      }),
      makeJob({
        id: "2",
        name: "clippy",
        state: "failed",
        exitCode: 1,
        createdAt: "2026-12-15T10:00:30.000Z",
        startedAt: "2026-12-15T10:00:40.000Z",
        finishedAt: "2026-12-15T10:01:40.000Z",
        dependsOn: ["nix-eval"],
      }),
    ];

    const timeline = waterfall.buildWaterfallTimeline(
      sampleRun,
      jobs,
      new Date("2026-12-15T10:02:00.000Z"),
    );

    assert.equal(timeline.totalLabel, "1m 40s");
    assert.equal(timeline.rows.length, 2);

    assert.equal(timeline.rows[0].waitLeftPct, 0);
    assert.equal(timeline.rows[0].waitWidthPct, 10);
    assert.equal(timeline.rows[0].execLeftPct, 10);
    assert.equal(timeline.rows[0].execWidthPct, 20);
    assert.equal(timeline.rows[0].waitLabel, "10s");
    assert.equal(timeline.rows[0].execLabel, "20s");
    assert.equal(timeline.rows[0].isError, false);

    assert.equal(timeline.rows[1].waitLeftPct, 30);
    assert.equal(timeline.rows[1].waitWidthPct, 10);
    assert.equal(timeline.rows[1].execLeftPct, 40);
    assert.equal(timeline.rows[1].execWidthPct, 60);
    assert.equal(timeline.rows[1].waitLabel, "10s");
    assert.equal(timeline.rows[1].execLabel, "1m");
    assert.equal(timeline.rows[1].isError, true);
  });

  it("identifies error states, first failed job, keyboard nav, and collapse defaults", () => {
    const jobs = [
      makeJob({ id: "1", name: "a", state: "succeeded" }),
      makeJob({ id: "2", name: "b", state: "running", finishedAt: null }),
      makeJob({ id: "3", name: "c", state: "timed_out" }),
      makeJob({ id: "4", name: "d", state: "failed" }),
      makeJob({ id: "5", name: "e", state: "succeeded" }),
    ];

    assert.equal(waterfall.firstFailedJob(jobs)?.id, "3");
    assert.equal(waterfall.firstFailedJob([jobs[0], jobs[1]]), null);

    assert.equal(waterfall.defaultJobCollapsed(jobs[0], 4), false);
    assert.equal(waterfall.defaultJobCollapsed(jobs[0], 5), true);
    assert.equal(waterfall.defaultJobCollapsed(jobs[1], 5), false);
    assert.equal(waterfall.defaultJobCollapsed(jobs[2], 5), false);
    assert.equal(waterfall.defaultJobCollapsed(jobs[3], 5), false);

    assert.equal(waterfall.nextWaterfallIndex(0, "ArrowDown", 5), 1);
    assert.equal(waterfall.nextWaterfallIndex(4, "ArrowDown", 5), 4);
    assert.equal(waterfall.nextWaterfallIndex(2, "ArrowUp", 5), 1);
    assert.equal(waterfall.nextWaterfallIndex(0, "ArrowUp", 5), 0);
    assert.equal(waterfall.nextWaterfallIndex(3, "Home", 5), 0);
    assert.equal(waterfall.nextWaterfallIndex(1, "End", 5), 4);
    assert.equal(waterfall.nextWaterfallIndex(1, "Tab", 5), null);
  });
});

describe("RunWaterfall, CargoTimings, and /runs/[id] SSR", () => {
  it("renders RunWaterfall with Jump to first failure and keyboard-navigable rows", () => {
    const jobs = [
      makeJob({ id: "1", name: "nix-eval", state: "succeeded" }),
      makeJob({ id: "2", name: "clippy", state: "failed", exitCode: 1 }),
    ];
    const { body } = render(runWaterfallComponent, {
      props: {
        run: sampleRun,
        jobs,
        now: new Date("2026-12-15T10:02:00.000Z"),
        anyCollapsed: false,
        onJumpToJob: () => {},
        onToggleAll: () => {},
      },
    });
    assert.match(body, /Job timeline \(2\)/);
    assert.match(body, /Jump to first failure/);
    assert.match(body, /Collapse all/);
    assert.match(body, /Queue wait/);
    assert.match(body, /Execution/);
    assert.match(body, /tabindex="0"/);
    assert.match(body, /tabindex="-1"/);
  });

  it("renders CargoTimings with status, rebuilt crate names, and semantic tokens", () => {
    const { body } = render(cargoTimingsComponent, {
      props: {
        timings: [
          {
            derivation: "garimpo-clippy",
            command: "cargo clippy --locked",
            seconds: null,
            external: 2,
            restoreId: 1,
            status: "failed",
            crates: ["zeroize", "serde_json"],
          },
          {
            derivation: "garimpo-test",
            command: "cargo nextest run",
            seconds: null,
            external: 1,
            restoreId: 1,
            status: "running",
            crates: ["tokio"],
          },
        ],
      },
    });
    assert.match(body, /zeroize, serde_json/);
    assert.match(body, /Failed/);
    assert.match(body, /Running/);
    assert.match(body, /text-status-warning-text/);
    assert.doesNotMatch(body, /border-zinc-800/);
    assert.doesNotMatch(body, /text-amber-300/);
  });

  it("renders /runs/[id] timings, waterfall strip, and selected failing job", () => {
    const jobs = [
      makeJob({ id: "1", name: "job-a", state: "succeeded" }),
      makeJob({ id: "2", name: "job-b", state: "succeeded" }),
      makeJob({ id: "3", name: "job-c", state: "succeeded" }),
      makeJob({ id: "4", name: "job-d", state: "succeeded" }),
      makeJob({ id: "5", name: "job-fail", state: "failed", exitCode: 1 }),
    ];
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #301",
          run: sampleRun,
          jobs,
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: { 7: "homelab-01" },
          mcpActions: [],
        },
        form: null,
      },
    });
    assert.match(body, /wait 10s/);
    assert.match(body, /exec 1m 30s/);
    assert.match(body, /wall 1m 40s/);
    assert.match(body, /Job timeline \(5\)/);
    assert.match(body, /Jump to first failure/);
    assert.match(body, /id="job-5"/);
    assert.match(body, /id="job-heading-5"/);
    assert.match(body, /aria-label="log of job-fail"/);
  });
});
