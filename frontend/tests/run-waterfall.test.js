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
  supersededByRunId: null,
  createdAt: "2026-12-15T10:00:00.000Z",
  startedAt: "2026-12-15T10:00:10.000Z",
  finishedAt: "2026-12-15T10:01:40.000Z",
  activity: {
    heldSeconds: 0,
    waitingSeconds: 10,
    runningSeconds: 90,
    stateSince: "2026-12-15T10:01:40.000Z",
    releasedAt: null,
  },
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
    updatedAt: null,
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

    assert.deepEqual(timeline.rows[0].wait, { leftPct: 0, widthPct: 10, label: "10s" });
    assert.deepEqual(timeline.rows[0].exec, { leftPct: 10, widthPct: 20, label: "20s" });
    assert.equal(timeline.rows[0].isError, false);
    assert.deepEqual(timeline.rows[1].wait, { leftPct: 30, widthPct: 10, label: "10s" });
    assert.deepEqual(timeline.rows[1].exec, { leftPct: 40, widthPct: 60, label: "1m" });
    assert.equal(timeline.rows[1].isError, true);
  });

  it("excludes blocked time and earlier attempts from queue wait", () => {
    const build = makeJob({});
    const test = makeJob({
      id: "2",
      name: "test",
      dependsOn: [build.name],
      startedAt: null,
      finishedAt: null,
      state: "queued",
      attempt: 0,
    });
    const now = new Date("2026-12-15T10:01:40.000Z");
    const run = { ...sampleRun, state: "running", finishedAt: null };
    const { rows } = waterfall.buildWaterfallTimeline(run, [build, test], now);
    assert.deepEqual(rows[1].wait, { leftPct: 30, widthPct: 70, label: "1m 10s" });
    assert.equal(rows[1].exec, null);

    const running = { ...build, state: "running", finishedAt: null };
    const blocked = waterfall.buildWaterfallTimeline(run, [running, test], now);
    assert.equal(blocked.rows[0].exec?.label, "1m 30s");
    assert.equal(blocked.rows[1].wait, null);
    assert.equal(blocked.rows[1].exec, null);

    const requeued = { ...test, attempt: 1, updatedAt: "2026-12-15T10:01:30.000Z" };
    const retry = waterfall.buildWaterfallTimeline(run, [build, requeued], now);
    assert.deepEqual(retry.rows[1].wait, { leftPct: 90, widthPct: 10, label: "10s" });
    const second = waterfall.buildWaterfallTimeline(run, [{ ...running, attempt: 2 }], now);
    assert.equal(second.rows[0].wait, null);
    assert.equal(second.rows[0].exec?.label, "1m 30s");
    const cancelled = {
      ...requeued,
      state: "cancelled",
      workerId: null,
      finishedAt: now.toISOString(),
    };
    const stopped = waterfall.buildWaterfallTimeline(run, [build, cancelled], now);
    assert.equal(stopped.rows[1].wait, null);
    assert.equal(stopped.rows[1].exec, null);
  });

  it("keeps missing timestamps distinct from zero-length segments", () => {
    const job = makeJob({
      createdAt: null,
      startedAt: sampleRun.finishedAt,
      finishedAt: sampleRun.finishedAt,
      state: "incomplete",
    });
    const { rows } = waterfall.buildWaterfallTimeline(sampleRun, [job], new Date());
    assert.equal(rows[0].wait, null);
    assert.deepEqual(rows[0].exec, { leftPct: 100, widthPct: 0, label: "0s" });
    assert.equal(rows[0].isError, true);
  });

  it("bounds waterfall keyboard navigation", () => {
    assert.equal(waterfall.nextWaterfallIndex(-1, "ArrowUp", 5), null);
    assert.equal(waterfall.nextWaterfallIndex(5, "Home", 5), null);
    assert.equal(waterfall.nextWaterfallIndex(0, "End", 0), null);
    assert.equal(waterfall.nextWaterfallIndex(0, "ArrowDown", 5), 1);
    assert.equal(waterfall.nextWaterfallIndex(4, "ArrowDown", 5), 4);
    assert.equal(waterfall.nextWaterfallIndex(2, "ArrowUp", 5), 1);
    assert.equal(waterfall.nextWaterfallIndex(0, "ArrowUp", 5), 0);
    assert.equal(waterfall.nextWaterfallIndex(3, "Home", 5), 0);
    assert.equal(waterfall.nextWaterfallIndex(1, "End", 5), 4);
    assert.equal(waterfall.nextWaterfallIndex(1, "Tab", 5), null);
  });

  it("keeps the queue bar visible after a sibling finishes executing", () => {
    const run = { ...sampleRun, state: "running", finishedAt: null };
    const jobs = [
      makeJob({ name: "test/linux" }),
      makeJob({
        id: "2",
        name: "test/darwin",
        state: "queued",
        attempt: 0,
        workerId: null,
        startedAt: null,
        finishedAt: null,
      }),
    ];
    const [group] = waterfall.buildWaterfallTimeline(
      run,
      jobs,
      new Date("2026-12-15T10:01:40.000Z"),
    ).entries;
    assert.equal(group.kind, "group");
    assert.equal(group.wait?.widthPct, 100);
    assert.equal(group.exec?.widthPct, 20);
    assert.equal(group.spanLabel, "1m 40s");
  });

  it("aggregates matrix family wait, execution, and rollup spans in timeline entries", () => {
    const jobs = [
      makeJob({
        id: "1",
        name: "test/x86_64-linux/dev",
        state: "failed",
        exitCode: 101,
        createdAt: "2026-12-15T10:00:00.000Z",
        startedAt: "2026-12-15T10:00:10.000Z",
        finishedAt: "2026-12-15T10:01:00.000Z",
      }),
      makeJob({
        id: "2",
        name: "test/aarch64-darwin/dev",
        state: "succeeded",
        exitCode: 0,
        createdAt: "2026-12-15T10:00:00.000Z",
        startedAt: "2026-12-15T10:00:20.000Z",
        finishedAt: "2026-12-15T10:01:40.000Z",
      }),
      makeJob({
        id: "3",
        name: "lint",
        state: "succeeded",
        exitCode: 0,
        createdAt: "2026-12-15T10:00:00.000Z",
        startedAt: "2026-12-15T10:00:10.000Z",
        finishedAt: "2026-12-15T10:00:30.000Z",
      }),
    ];

    const timeline = waterfall.buildWaterfallTimeline(
      sampleRun,
      jobs,
      new Date("2026-12-15T10:02:00.000Z"),
    );

    assert.equal(timeline.rows.length, 3);
    assert.equal(timeline.entries.length, 2);
    assert.equal(timeline.entries[0].kind, "group");
    if (timeline.entries[0].kind === "group") {
      assert.equal(timeline.entries[0].family, "test");
      assert.equal(timeline.entries[0].children.length, 2);
      assert.equal(timeline.entries[0].children[0].displayName, "x86_64-linux/dev");
      assert.equal(timeline.entries[0].isError, true);
      assert.equal(timeline.entries[0].rollup.shortLabel, "1 failed");
      assert.deepEqual(timeline.entries[0].wait, { leftPct: 0, widthPct: 20, label: "20s" });
      assert.deepEqual(timeline.entries[0].exec, { leftPct: 10, widthPct: 90, label: "1m 30s" });
      assert.equal(timeline.entries[0].spanLabel, "1m 40s");
    }
    assert.equal(timeline.entries[1].kind, "single");
  });

  it("preserves static grouping identity and skips Date.parse across live now ticks", () => {
    const activeRun = { ...sampleRun, state: "running", finishedAt: null };
    const jobs = [
      makeJob({
        id: "1",
        name: "test/x86_64-linux/dev",
        state: "running",
        exitCode: null,
        createdAt: "2026-12-15T10:00:00.000Z",
        startedAt: "2026-12-15T10:00:10.000Z",
        finishedAt: null,
      }),
      makeJob({
        id: "2",
        name: "test/aarch64-darwin/dev",
        state: "queued",
        attempt: 0,
        workerId: null,
        exitCode: null,
        createdAt: "2026-12-15T10:00:00.000Z",
        startedAt: null,
        finishedAt: null,
      }),
      makeJob({
        id: "3",
        name: "lint",
        state: "succeeded",
        exitCode: 0,
        createdAt: "2026-12-15T10:00:00.000Z",
        startedAt: "2026-12-15T10:00:05.000Z",
        finishedAt: "2026-12-15T10:00:25.000Z",
      }),
    ];

    const staticModel = waterfall.buildWaterfallStaticModel(activeRun, jobs);
    const initialRows = staticModel.rows;
    const initialEntries = staticModel.entries;
    const initialGroupEntry = staticModel.entries[0];

    const ticks = [
      new Date("2026-12-15T10:00:30.000Z"),
      new Date("2026-12-15T10:01:00.000Z"),
      new Date("2026-12-15T10:01:40.000Z"),
    ];

    const originalDateParse = Date.parse;
    let parseCalls = 0;
    const overlays = [];
    Date.parse = (...args) => {
      parseCalls += 1;
      return originalDateParse(...args);
    };
    try {
      for (const tickNow of ticks) {
        const liveTimings = waterfall.evaluateRunTimings(staticModel, tickNow);
        const overlay = waterfall.buildWaterfallLiveOverlay(staticModel, liveTimings);
        overlays.push({ tickNow, overlay });
      }
    } finally {
      Date.parse = originalDateParse;
    }

    assert.equal(parseCalls, 0);
    assert.strictEqual(staticModel.rows, initialRows);
    assert.strictEqual(staticModel.entries, initialEntries);
    assert.strictEqual(staticModel.entries[0], initialGroupEntry);

    for (const { tickNow, overlay } of overlays) {
      const fullTimeline = waterfall.buildWaterfallTimeline(activeRun, jobs, tickNow);
      assert.equal(overlay.totalLabel, fullTimeline.totalLabel);
      assert.deepEqual(
        overlay.rowOverlays,
        fullTimeline.rows.map((row) => ({ wait: row.wait, exec: row.exec })),
      );
      const groupEntry = fullTimeline.entries[0];
      assert.equal(groupEntry.kind, "group");
      if (groupEntry.kind === "group") {
        assert.deepEqual(overlay.groupOverlaysByFamily.get("test"), {
          wait: groupEntry.wait,
          exec: groupEntry.exec,
          spanLabel: groupEntry.spanLabel,
        });
      }
    }
  });
});

describe("RunWaterfall, CargoTimings, and /runs/[id] SSR", () => {
  it("renders identical RunWaterfall markup with staticModel+overlay and timeline props", () => {
    const jobs = [
      makeJob({ id: "1", name: "test/x86_64-linux/dev", state: "failed", exitCode: 101 }),
      makeJob({ id: "2", name: "test/aarch64-darwin/dev", state: "succeeded", exitCode: 0 }),
      makeJob({ id: "3", name: "lint", state: "succeeded", exitCode: 0 }),
    ];
    const now = new Date("2026-12-15T10:02:00.000Z");
    const timeline = waterfall.buildWaterfallTimeline(sampleRun, jobs, now);
    const staticModel = waterfall.buildWaterfallStaticModel(sampleRun, jobs);
    const liveTimings = waterfall.evaluateRunTimings(staticModel, now);
    const overlay = waterfall.buildWaterfallLiveOverlay(staticModel, liveTimings);

    /** @param {string} html */
    const normalizeIds = (html) => html.replace(/c\d+-wf-/g, "id-wf-");
    const fromTimeline = render(runWaterfallComponent, {
      props: { timeline, selectedJobId: jobs[0].id, onJumpToJob: () => {} },
    }).body;
    const fromSplit = render(runWaterfallComponent, {
      props: { staticModel, overlay, selectedJobId: jobs[0].id, onJumpToJob: () => {} },
    }).body;

    assert.equal(normalizeIds(fromSplit), normalizeIds(fromTimeline));
  });
  it("renders RunWaterfall with Jump to first failure and keyboard-navigable rows", () => {
    const jobs = [
      makeJob({ id: "1", name: "nix-eval", state: "succeeded" }),
      makeJob({ id: "2", name: "clippy", state: "failed", exitCode: 1 }),
    ];
    const { body } = render(runWaterfallComponent, {
      props: {
        timeline: waterfall.buildWaterfallTimeline(sampleRun, jobs, new Date()),
        failedJob: jobs[1],
        selectedJobId: jobs[1].id,
        onJumpToJob: () => {},
      },
    });
    assert.match(body, /Job timeline \(2\)/);
    assert.match(body, /Jump to first failure/);
    assert.match(body, /aria-current="true"/);
    assert.match(body, /Queue wait/);
    assert.match(body, /Execution/);
    assert.match(body, /tabindex="0"/);
    assert.match(body, /tabindex="-1"/);
    assert.doesNotMatch(body, /data-waterfall-group=/);
  });

  it("renders grouped matrix families in RunWaterfall with failing family expanded", () => {
    const jobs = [
      makeJob({ id: "1", name: "test/x86_64-linux/dev", state: "failed", exitCode: 101 }),
      makeJob({ id: "2", name: "test/aarch64-darwin/dev", state: "succeeded", exitCode: 0 }),
      makeJob({ id: "3", name: "build/x86_64-linux", state: "succeeded", exitCode: 0 }),
      makeJob({ id: "4", name: "build/aarch64-darwin", state: "succeeded", exitCode: 0 }),
      makeJob({ id: "5", name: "lint", state: "succeeded", exitCode: 0 }),
    ];
    const { body } = render(runWaterfallComponent, {
      props: {
        timeline: waterfall.buildWaterfallTimeline(sampleRun, jobs, new Date()),
        selectedJobId: jobs[0].id,
        onJumpToJob: () => {},
      },
    });
    assert.match(body, /data-waterfall-group="test"/);
    assert.match(body, /data-waterfall-group="build"/);
    assert.match(body, /test \(2\)/);
    assert.match(body, /1 failed/);
    assert.match(body, /build \(2\)/);
    assert.match(body, /2 passed/);
    assert.match(body, /aria-label="test matrix jobs"/);
    assert.doesNotMatch(body, /aria-label="build matrix jobs"/);
    assert.match(body, /x86_64-linux\/dev/);
  });

  it("renders embedded responsive rows, neutral skipped track, and indented child", () => {
    const jobs = [
      makeJob({ id: "1", name: "test/linux", state: "failed", exitCode: 1 }),
      makeJob({ id: "2", name: "test/macos", state: "succeeded", exitCode: 0 }),
      makeJob({
        id: "3",
        name: "deploy",
        state: "skipped",
        workerId: null,
        exitCode: null,
        attempt: 0,
        dependsOn: ["test/linux"],
        startedAt: null,
      }),
    ];
    const { body } = render(runWaterfallComponent, {
      props: {
        embedded: true,
        timeline: waterfall.buildWaterfallTimeline(sampleRun, jobs, new Date()),
        selectedJobId: "1",
        onJumpToJob: () => {},
      },
    });
    assert.doesNotMatch(body, /\bgrid-cols-12\b/);
    assert.doesNotMatch(body, /\bcol-span-6\b/);
    assert.doesNotMatch(body, /\bleft-1\/2\b/);
    assert.match(body, /data-waterfall-skipped-track="true"/);
    assert.match(body, /data-waterfall-child-label="true"[^>]*\bpl-3\b/);
    assert.match(body, /test \(2\)/);
    assert.match(body, /1 failed/);
  });

  it("gives a critical waterfall track one accent border and no competing border color", () => {
    const jobs = [makeJob({ id: "1", name: "build" }), makeJob({ id: "2", name: "lint" })];
    const { body } = render(runWaterfallComponent, {
      props: {
        embedded: true,
        timeline: waterfall.buildWaterfallTimeline(sampleRun, jobs, new Date()),
        criticalPathJobIds: new Set(["1"]),
        criticalPathActive: true,
        onJumpToJob: () => {},
      },
    });
    const tracks = body.match(/class="relative block h-3\.5[^"]*"/g) ?? [];
    assert.equal(tracks.length, 2);
    assert.match(tracks[0], /\bborder-accent\/50\b/);
    assert.doesNotMatch(tracks[0], /\bborder-border-/);
    assert.match(tracks[1], /\bborder-border-subtle\b/);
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
            derivation: "garimpo-clippy",
            command: "cargo check",
            seconds: 9,
            external: 1,
            restoreId: 1,
            status: "finished",
            crates: ["serde_json"],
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
    assert.match(body, /9s/);
    assert.match(body, /4 external crate builds or checks/);
    assert.doesNotMatch(body, /in total/);
    assert.match(body, /text-status-warning-text/);
    assert.match(body, /<caption[^>]*>\s*Cargo command timings\s*<\/caption>/);
    assert.match(body, /bg-status-error-bg/);
    assert.match(body, /bg-status-ok-bg/);
    assert.match(body, /bg-status-info-bg/);
    assert.doesNotMatch(body, /<span[^>]*role="status"/);
    assert.doesNotMatch(body, /\bsurface-card\b/);
    assert.doesNotMatch(body, /border-zinc-800/);
    assert.doesNotMatch(body, /text-amber-300/);
  });

  it("renders /runs/[id] timings, waterfall strip, and selected failing job", () => {
    const jobs = [
      makeJob({ id: "1", name: "job-a", state: "succeeded" }),
      makeJob({ id: "2", name: "job-b", state: "succeeded" }),
      makeJob({ id: "3", name: "job-c", state: "succeeded" }),
      makeJob({ id: "4", name: "job-d", state: "succeeded" }),
      makeJob({ id: "5", name: "job-fail", state: "incomplete", exitCode: null }),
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
    assert.match(body, /waiting 10s/);
    assert.match(body, /running 1m 30s/);
    assert.match(body, /wall 1m 40s/);
    assert.match(body, /Pipeline and timeline \(5\)/);
    assert.match(body, /Jump to first failure/);
    assert.match(body, /id="job-5"/);
    assert.match(body, /id="job-heading-5"/);
    assert.match(body, /aria-label="log of job-fail"/);
  });
});
