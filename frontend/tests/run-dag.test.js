import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/run-dag")} */
let runDag;
/** @type {typeof import("../src/lib/run-waterfall")} */
let waterfall;
/** @type {typeof import("../src/lib/labels")} */
let labels;
/** @type {typeof import("../src/lib/runs")} */
let runs;
/** @type {import("svelte").Component<any>} */
let splitViewComponent;
/** @type {import("svelte").Component<any>} */
let runDetailPage;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  runDag = /** @type {typeof import("../src/lib/run-dag")} */ (
    await vite.ssrLoadModule("/src/lib/run-dag.ts")
  );
  waterfall = /** @type {typeof import("../src/lib/run-waterfall")} */ (
    await vite.ssrLoadModule("/src/lib/run-waterfall.ts")
  );
  labels = /** @type {typeof import("../src/lib/labels")} */ (
    await vite.ssrLoadModule("/src/lib/labels.ts")
  );
  runs = /** @type {typeof import("../src/lib/runs")} */ (
    await vite.ssrLoadModule("/src/lib/runs.ts")
  );
  splitViewComponent = (await vite.ssrLoadModule("/src/lib/components/RunPipelineSplitView.svelte"))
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
  id: "1428",
  projectId: "1",
  trigger: "push",
  priority: "normal",
  refName: "refs/heads/main",
  headSha: "c50994cb1234567890abcdef1234567890abcdef",
  actor: "lorenzolfm",
  state: "failed",
  cancelReason: null,
  supersededByRunId: null,
  createdAt: "2026-12-15T10:00:00.000Z",
  startedAt: "2026-12-15T10:00:02.000Z",
  finishedAt: "2026-12-15T10:04:18.000Z",
};

/**
 * @param {Partial<import("../src/lib/runs").JobView> & { id: string; name: string }} overrides
 * @returns {import("../src/lib/runs").JobView}
 */
function makeJob(overrides) {
  return {
    kind: "step",
    state: "succeeded",
    attempt: 1,
    maxAttempts: 3,
    workerId: "7",
    exitCode: 0,
    summary: null,
    leaseExpiresAt: null,
    updatedAt: null,
    createdAt: "2026-12-15T10:00:00.000Z",
    startedAt: "2026-12-15T10:00:05.000Z",
    finishedAt: "2026-12-15T10:00:25.000Z",
    dependsOn: [],
    ...overrides,
  };
}

describe("run-dag graph analysis", () => {
  /**
   * @param {import("../src/lib/run-dag").RunDag} dag
   * @param {string} id
   * @param {string} key
   */
  const nextFocus = (dag, id, key) =>
    runDag.nextDagFocusId(runDag.buildVisibleDagFocusColumns(dag, new Set()), id, key);

  it("computes topological columns, transitive lineage, and critical path", () => {
    const jobs = [
      makeJob({
        id: "1",
        name: "nix-eval",
        createdAt: "2026-12-15T10:00:00.000Z",
        startedAt: "2026-12-15T10:00:02.000Z",
        finishedAt: "2026-12-15T10:00:20.000Z",
      }),
      makeJob({
        id: "2",
        name: "lint",
        createdAt: "2026-12-15T10:00:00.000Z",
        startedAt: "2026-12-15T10:00:02.000Z",
        finishedAt: "2026-12-15T10:00:26.000Z",
      }),
      makeJob({
        id: "3",
        name: "build-worker",
        state: "failed",
        exitCode: 1,
        dependsOn: ["nix-eval"],
        createdAt: "2026-12-15T10:00:00.000Z",
        startedAt: "2026-12-15T10:00:25.000Z",
        finishedAt: "2026-12-15T10:02:07.000Z",
      }),
      makeJob({
        id: "4",
        name: "unit-tests",
        dependsOn: ["lint"],
        createdAt: "2026-12-15T10:00:00.000Z",
        startedAt: "2026-12-15T10:00:30.000Z",
        finishedAt: "2026-12-15T10:01:16.000Z",
      }),
      makeJob({
        id: "5",
        name: "integration-tests",
        state: "skipped",
        workerId: null,
        exitCode: null,
        attempt: 0,
        dependsOn: ["build-worker"],
        startedAt: null,
        finishedAt: "2026-12-15T10:02:07.000Z",
      }),
      makeJob({
        id: "6",
        name: "e2e-suite",
        state: "skipped",
        workerId: null,
        exitCode: null,
        attempt: 0,
        dependsOn: ["integration-tests"],
        startedAt: null,
        finishedAt: "2026-12-15T10:02:07.000Z",
      }),
    ];

    const dag = runDag.buildRunDag(sampleRun, jobs, new Date("2026-12-15T10:05:00.000Z"));
    assert.equal(dag.columns.length, 4);
    assert.deepEqual(
      dag.columns.map((col) => col.nodes.map((node) => node.job.name)),
      [["nix-eval", "lint"], ["build-worker", "unit-tests"], ["integration-tests"], ["e2e-suite"]],
    );

    const buildLineage = runDag.lineageForJob(dag, "3");
    assert.ok(buildLineage !== null);
    assert.deepEqual(Array.from(buildLineage.upstreamIds), ["1"]);
    assert.deepEqual(Array.from(buildLineage.downstreamIds).sort(), ["5", "6"]);
    assert.equal(buildLineage.relatedIds.has("2"), false);
    assert.equal(buildLineage.relatedIds.has("4"), false);

    assert.deepEqual(dag.criticalPathJobIds, ["1", "3"]);
    assert.equal(dag.criticalPathJobSet.has("5"), false);
    assert.equal(dag.criticalPathJobSet.has("6"), false);
    assert.equal(dag.criticalPathEdgeIds.has("1->3"), true);
    assert.equal(dag.criticalPathEdgeIds.has("3->5"), false);
    assert.equal(dag.criticalPathEdgeIds.has("2->4"), false);
    assert.equal(dag.criticalPathLabel, "2m 7s");

    const failureEdge = dag.edges.find((edge) => edge.id === "3->5");
    assert.equal(failureEdge?.isFailurePropagation, true);
  });

  it("handles disconnected subgraphs and ignores missing, self, or duplicate dependencies", () => {
    const jobs = [
      makeJob({ id: "1", name: "a", dependsOn: ["missing-job", "a"] }),
      makeJob({ id: "2", name: "b", dependsOn: ["a", "a"] }),
      makeJob({ id: "3", name: "island", dependsOn: ["ghost"] }),
      makeJob({ id: "4", name: "island-child", dependsOn: ["island"] }),
    ];

    const dag = runDag.buildRunDag(sampleRun, jobs, new Date("2026-12-15T10:05:00.000Z"));
    assert.equal(dag.columns.length, 2);
    assert.deepEqual(
      dag.columns.map((col) => col.nodes.map((node) => node.job.name)),
      [
        ["a", "island"],
        ["b", "island-child"],
      ],
    );
    assert.equal(dag.edges.length, 2);
  });

  it("lays out a 512-job chain in reverse dependency order", () => {
    const jobs = Array.from({ length: 512 }, (_, index) =>
      makeJob({
        id: String(index + 1),
        name: String(index),
        dependsOn: index === 0 ? [] : [String(index - 1)],
      }),
    );
    const dag = runDag.buildRunDag(sampleRun, jobs.reverse(), new Date("2026-12-15T10:05:00.000Z"));
    assert.equal(dag.columns.length, jobs.length);
    assert.equal(dag.edges.length, jobs.length - 1);
    assert.equal(dag.nodes[0].job.name, "0");
    assert.equal(dag.nodes.at(-1)?.job.name, "511");
  });

  it("keeps navigation and independent edges intact on a malformed cycle", () => {
    const dag = runDag.buildRunDag(
      sampleRun,
      [
        makeJob({ id: "1", name: "a", dependsOn: ["b"] }),
        makeJob({ id: "2", name: "b", dependsOn: ["a"] }),
        makeJob({ id: "3", name: "root" }),
        makeJob({ id: "4", name: "child", dependsOn: ["root"] }),
      ],
      new Date("2026-12-15T10:05:00.000Z"),
    );
    assert.equal(dag.nodes.length, 4);
    assert.equal(dag.edges.length, 1);
    assert.equal(dag.edges[0].fromJobId, "3");
    assert.equal(dag.edges[0].toJobId, "4");
    for (const edge of dag.edges) {
      assert.ok(edge.fromColumn < edge.toColumn);
    }
    assert.equal(nextFocus(dag, "3", "ArrowLeft"), "3");
    assert.equal(nextFocus(dag, "3", "ArrowRight"), "4");
  });

  it("distinguishes blocked cancellations from jobs cancelled after starting", () => {
    const dag = runDag.buildRunDag(
      sampleRun,
      [
        makeJob({ id: "1", name: "build", state: "failed", exitCode: 1 }),
        makeJob({
          id: "2",
          name: "test",
          state: "cancelled",
          dependsOn: ["build"],
          startedAt: null,
          workerId: null,
          exitCode: null,
          attempt: 0,
        }),
        makeJob({
          id: "3",
          name: "cleanup",
          state: "cancelled",
          dependsOn: ["build"],
          exitCode: null,
        }),
      ],
      new Date("2026-12-15T10:05:00.000Z"),
    );
    const blocked = dag.edges.find((edge) => edge.id === "1->2");
    const startedThenCancelled = dag.edges.find((edge) => edge.id === "1->3");
    assert.equal(blocked?.isFailurePropagation, true);
    assert.equal(startedThenCancelled?.isFailurePropagation, false);
  });

  it("navigates DAG nodes with arrow, Home, and End keys", () => {
    const jobs = [
      makeJob({ id: "1", name: "a" }),
      makeJob({ id: "2", name: "b" }),
      makeJob({ id: "3", name: "c", dependsOn: ["a"] }),
    ];
    const dag = runDag.buildRunDag(sampleRun, jobs, new Date());
    assert.equal(nextFocus(dag, "1", "ArrowDown"), "2");
    assert.equal(nextFocus(dag, "2", "ArrowUp"), "1");
    assert.equal(nextFocus(dag, "1", "ArrowRight"), "3");
    assert.equal(nextFocus(dag, "3", "ArrowLeft"), "1");
    assert.equal(nextFocus(dag, "3", "Home"), "1");
    assert.equal(nextFocus(dag, "1", "End"), "3");
    assert.equal(nextFocus(dag, "1", "Tab"), null);
  });

  it("groups matrix jobs per column, resolves collapsed edges, and navigates focus items", () => {
    const jobs = [
      makeJob({ id: "1", name: "lint", state: "succeeded" }),
      makeJob({ id: "2", name: "build/linux", state: "succeeded", dependsOn: ["lint"] }),
      makeJob({ id: "3", name: "build/darwin", state: "succeeded", dependsOn: ["lint"] }),
      makeJob({ id: "4", name: "test/linux", state: "failed", exitCode: 1, dependsOn: ["lint"] }),
      makeJob({ id: "5", name: "test/darwin", state: "succeeded", dependsOn: ["lint"] }),
      makeJob({
        id: "6",
        name: "deploy",
        state: "skipped",
        workerId: null,
        exitCode: null,
        attempt: 0,
        startedAt: null,
        dependsOn: ["build/linux", "build/darwin", "test/linux", "test/darwin"],
      }),
    ];

    const dag = runDag.buildRunDag(sampleRun, jobs, new Date("2026-12-15T10:05:00.000Z"));
    assert.equal(dag.columns.length, 3);
    assert.equal(dag.columns[0].entries.length, 1);
    assert.equal(dag.columns[0].entries[0].kind, "single");
    assert.equal(dag.columns[1].entries.length, 2);
    assert.equal(dag.columns[1].entries[0].kind, "group");
    assert.equal(dag.columns[1].entries[1].kind, "group");

    const buildGroup = dag.columns[1].entries[0];
    const testGroup = dag.columns[1].entries[1];
    assert.equal(buildGroup.kind, "group");
    assert.equal(testGroup.kind, "group");
    if (buildGroup.kind === "group" && testGroup.kind === "group") {
      assert.equal(buildGroup.id, "group:1:build");
      assert.equal(buildGroup.rollup.shortLabel, "2 passed");
      assert.equal(testGroup.id, "group:1:test");
      assert.equal(testGroup.rollup.shortLabel, "1 failed");

      const collapsed = new Set([buildGroup.id]);
      const resolved = runDag.resolveDagEdges(dag, collapsed);
      assert.equal(
        resolved.some((e) => e.fromAnchorId === "1" && e.toAnchorId === "group:1:build"),
        true,
      );
      assert.equal(
        resolved.some((e) => e.fromAnchorId === "group:1:build" && e.toAnchorId === "6"),
        true,
      );
      assert.equal(resolved.filter((e) => e.toAnchorId === "group:1:build").length, 1);
      assert.equal(
        resolved.some((e) => e.fromAnchorId === "1" && e.toAnchorId === "4"),
        true,
      );
      assert.equal(
        resolved.some(
          (e) => e.fromAnchorId === "4" && e.toAnchorId === "6" && e.isFailurePropagation,
        ),
        true,
      );

      const expandedAll = runDag.resolveDagEdges(dag, new Set());
      assert.equal(expandedAll.length, dag.edges.length);
      assert.equal(
        expandedAll.some((e) => e.toAnchorId === "2"),
        true,
      );
      assert.equal(
        expandedAll.some((e) => e.toAnchorId === "3"),
        true,
      );

      const focusCols = runDag.buildVisibleDagFocusColumns(dag, collapsed);
      assert.deepEqual(
        focusCols.map((col) => col.map((item) => item.id)),
        [["1"], ["group:1:build", "group:1:test", "4", "5"], ["6"]],
      );
      assert.equal(runDag.nextDagFocusId(focusCols, "1", "ArrowRight"), "group:1:build");
      assert.equal(runDag.nextDagFocusId(focusCols, "group:1:build", "ArrowDown"), "group:1:test");
      assert.equal(runDag.nextDagFocusId(focusCols, "group:1:test", "ArrowDown"), "4");
      assert.equal(runDag.nextDagFocusId(focusCols, "4", "ArrowRight"), "6");
      assert.equal(runDag.nextDagFocusId(focusCols, "6", "Home"), "1");
      assert.equal(runDag.nextDagFocusId(focusCols, "1", "End"), "6");
    }
  });

  it("bundles every edge between two collapsed groups into one that keeps their flags", () => {
    const targets = ["linux", "darwin", "windows"];
    const jobs = [
      ...targets.map((target, i) =>
        makeJob({
          id: String(1 + i),
          name: `build/${target}`,
          state: i === 2 ? "failed" : "succeeded",
        }),
      ),
      ...targets.map((target, i) =>
        makeJob({
          id: String(4 + i),
          name: `test/${target}`,
          state: "skipped",
          startedAt: null,
          dependsOn: targets.map((dependency) => `build/${dependency}`),
        }),
      ),
    ];
    const dag = runDag.buildRunDag(sampleRun, jobs, new Date("2026-12-15T10:05:00.000Z"));
    const collapsed = new Set(["group:0:build", "group:1:test"]);
    const bundles = runDag.resolveDagEdges(dag, collapsed);
    assert.equal(bundles.length, 1);
    assert.equal(bundles[0].id, "group:0:build->group:1:test");
    assert.deepEqual(bundles[0].edges, dag.edges);
    assert.equal(bundles[0].edges.length, 9);
    assert.equal(bundles[0].isFailurePropagation, true);
    assert.deepEqual(
      runDag.resolveDagEdges(dag, new Set()).map((edge) => edge.id),
      dag.edges.map((edge) => edge.id),
    );
  });

  it("exposes Skipped label and neutral status tone", () => {
    assert.equal(labels.jobStateLabel("skipped"), "Skipped");
    assert.equal(runs.stateTone("skipped"), "neutral");
    assert.equal(runs.isRerunnableJob("skipped"), false);
    assert.equal(runs.isRerunnableJob("failed"), true);
  });

  it("preserves static topology identity and skips Date.parse across live now ticks", () => {
    const activeRun = { ...sampleRun, state: "running", finishedAt: null };
    const jobs = [
      makeJob({
        id: "1",
        name: "nix-eval",
        createdAt: "2026-12-15T10:00:00.000Z",
        startedAt: "2026-12-15T10:00:02.000Z",
        finishedAt: "2026-12-15T10:00:20.000Z",
      }),
      makeJob({
        id: "2",
        name: "lint",
        createdAt: "2026-12-15T10:00:00.000Z",
        startedAt: "2026-12-15T10:00:02.000Z",
        finishedAt: "2026-12-15T10:00:45.000Z",
      }),
      makeJob({
        id: "3",
        name: "build-worker",
        state: "running",
        exitCode: null,
        dependsOn: ["nix-eval"],
        createdAt: "2026-12-15T10:00:00.000Z",
        startedAt: "2026-12-15T10:00:25.000Z",
        finishedAt: null,
      }),
      makeJob({
        id: "4",
        name: "integration-tests",
        state: "queued",
        workerId: null,
        exitCode: null,
        attempt: 0,
        dependsOn: ["build-worker"],
        createdAt: "2026-12-15T10:00:00.000Z",
        startedAt: null,
        finishedAt: null,
      }),
    ];

    const topology = runDag.buildDagTopology(jobs);
    const waterfallStatic = waterfall.buildWaterfallStaticModel(activeRun, jobs);
    const initialColumns = topology.columns;
    const initialNodes = topology.nodes;
    const initialEdges = topology.edges;
    const initialLineage = runDag.lineageForJob(topology, "3");

    const ticks = [
      new Date("2026-12-15T10:00:35.000Z"),
      new Date("2026-12-15T10:00:50.000Z"),
      new Date("2026-12-15T10:01:15.000Z"),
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
        const liveTimings = waterfall.evaluateRunTimings(waterfallStatic, tickNow);
        const dagOverlay = runDag.buildDagLiveOverlay(topology, liveTimings);
        overlays.push({ tickNow, dagOverlay });
      }
    } finally {
      Date.parse = originalDateParse;
    }

    assert.equal(parseCalls, 0);
    assert.strictEqual(topology.columns, initialColumns);
    assert.strictEqual(topology.nodes, initialNodes);
    assert.strictEqual(topology.edges, initialEdges);
    assert.strictEqual(initialLineage?.upstreamIds, topology.nodeById.get("3")?.upstreamIds);
    assert.strictEqual(initialLineage?.downstreamIds, topology.nodeById.get("3")?.downstreamIds);

    // At 10:00:35 lint (45s) leads; by 10:01:15 nix-eval -> build-worker (75s) overtakes.
    assert.deepEqual(overlays[0].dagOverlay.criticalPathJobIds, ["2"]);
    assert.deepEqual(overlays[2].dagOverlay.criticalPathJobIds, ["1", "3"]);

    for (const { tickNow, dagOverlay } of overlays) {
      const fullDag = runDag.buildRunDag(activeRun, jobs, tickNow);
      assert.deepEqual(dagOverlay.criticalPathJobIds, fullDag.criticalPathJobIds);
      assert.deepEqual(
        Array.from(dagOverlay.criticalPathJobSet),
        Array.from(fullDag.criticalPathJobSet),
      );
      assert.deepEqual(
        Array.from(dagOverlay.criticalPathEdgeIds),
        Array.from(fullDag.criticalPathEdgeIds),
      );
      assert.equal(dagOverlay.criticalPathDurationMs, fullDag.criticalPathDurationMs);
      assert.equal(dagOverlay.criticalPathLabel, fullDag.criticalPathLabel);
      assert.deepEqual(
        dagOverlay.nodeDurations.map((item) => item.durationLabel),
        fullDag.nodes.map((node) => node.durationLabel),
      );
    }
  });
});

describe("RunPipelineSplitView and /runs/[id] SSR", () => {
  it("renders identical split view markup with split static/live props and timeline prop", () => {
    const jobs = [
      makeJob({ id: "1", name: "nix-eval", state: "succeeded" }),
      makeJob({
        id: "2",
        name: "build-worker",
        state: "failed",
        exitCode: 1,
        dependsOn: ["nix-eval"],
      }),
      makeJob({
        id: "3",
        name: "test/linux",
        state: "skipped",
        workerId: null,
        exitCode: null,
        attempt: 0,
        dependsOn: ["build-worker"],
        startedAt: null,
      }),
      makeJob({
        id: "4",
        name: "test/darwin",
        state: "skipped",
        workerId: null,
        exitCode: null,
        attempt: 0,
        dependsOn: ["build-worker"],
        startedAt: null,
      }),
    ];
    const now = new Date("2026-12-15T10:05:00.000Z");
    const timeline = waterfall.buildWaterfallTimeline(sampleRun, jobs, now);
    const waterfallStatic = waterfall.buildWaterfallStaticModel(sampleRun, jobs);
    const liveTimings = waterfall.evaluateRunTimings(waterfallStatic, now);
    const waterfallOverlay = waterfall.buildWaterfallLiveOverlay(waterfallStatic, liveTimings);

    const commonProps = {
      run: sampleRun,
      jobs,
      now,
      failedJob: jobs[1],
      selectedJobId: "2",
      rerunning: null,
      submitRerun: () => () => {},
      onSelectJob: () => {},
      onJumpToJob: () => {},
    };

    /** @param {string} html */
    const normalizeIds = (html) => html.replace(/c\d+-(wf|dag)-/g, "id-$1-");
    const fromTimeline = render(splitViewComponent, {
      props: { ...commonProps, timeline },
    }).body;
    const fromSplit = render(splitViewComponent, {
      props: { ...commonProps, waterfallStatic, liveTimings, waterfallOverlay },
    }).body;

    assert.equal(normalizeIds(fromSplit), normalizeIds(fromTimeline));
  });

  it("renders split view with critical path, Skipped badges, and shared rerun footer bar", () => {
    const jobs = [
      makeJob({ id: "1", name: "nix-eval", state: "succeeded" }),
      makeJob({ id: "2", name: "lint", state: "succeeded" }),
      makeJob({
        id: "3",
        name: "build-worker",
        state: "failed",
        exitCode: 1,
        dependsOn: ["nix-eval"],
      }),
      makeJob({
        id: "4",
        name: "integration-tests",
        state: "skipped",
        workerId: null,
        exitCode: null,
        attempt: 0,
        dependsOn: ["build-worker"],
        startedAt: null,
      }),
    ];
    const now = new Date("2026-12-15T10:05:00.000Z");
    const timeline = waterfall.buildWaterfallTimeline(sampleRun, jobs, now);
    const { body } = render(splitViewComponent, {
      props: {
        run: sampleRun,
        jobs,
        now,
        timeline,
        failedJob: jobs[2],
        selectedJobId: "3",
        rerunning: null,
        submitRerun: () => () => {},
        onSelectJob: () => {},
        onJumpToJob: () => {},
      },
    });

    assert.match(body, /Pipeline and timeline \(4\)/);
    assert.match(body, /Critical path ·/);
    assert.match(body, /Showing lineage for/);
    assert.match(body, /Dependency graph/);
    assert.match(body, /Execution timeline/);
    assert.match(body, /Skipped/);
    assert.match(body, /Jump to logs/);
    assert.match(body, /Rerun job/);
    assert.match(body, /Rerun with downstream/);
    assert.doesNotMatch(body, /data-dag-rerun-toolbar/);
    assert.equal(body.match(/data-split-view-action-bar/g)?.length, 1);
    assert.match(body, />\s*exit 1\s*</);
    assert.match(body, /1 upstream, 1 downstream\s*</);
    assert.equal(body.match(/name="includeDownstream" value="true"/g)?.length, 1);
    assert.equal(body.match(/name="includeDownstream" value="false"/g)?.length, 1);
    assert.match(body, /data-dag-scroll-container[^>]*max-h-\[50vh\]/);
    assert.match(body, /min-width:\s*37\.5rem;/);
    assert.match(body, /data-dag-dimmed="true"/);
    assert.match(body, /data-waterfall-dimmed="true"/);
  });

  it("renders bounded 50vh DAG with collapsed passing and expanded failing matrix groups", () => {
    const jobs = [
      makeJob({ id: "1", name: "lint", state: "succeeded" }),
      ...Array.from({ length: 6 }, (_, i) =>
        makeJob({ id: String(2 + i), name: `build/target-${i + 1}`, dependsOn: ["lint"] }),
      ),
      ...Array.from({ length: 12 }, (_, i) =>
        makeJob({
          id: String(8 + i),
          name: `test/target-${i + 1}`,
          state: i === 0 ? "failed" : "succeeded",
          exitCode: i === 0 ? 1 : 0,
          dependsOn: ["lint"],
        }),
      ),
      makeJob({
        id: "20",
        name: "deploy",
        state: "skipped",
        workerId: null,
        exitCode: null,
        attempt: 0,
        startedAt: null,
        dependsOn: ["build/target-1", "test/target-1"],
      }),
    ];
    const now = new Date("2026-12-15T10:05:00.000Z");
    const timeline = waterfall.buildWaterfallTimeline(sampleRun, jobs, now);
    const { body } = render(splitViewComponent, {
      props: {
        run: sampleRun,
        jobs,
        now,
        timeline,
        failedJob: jobs[7],
        selectedJobId: "8",
        rerunning: null,
        submitRerun: () => () => {},
        onSelectJob: () => {},
        onJumpToJob: () => {},
      },
    });

    assert.match(body, /data-dag-scroll-container[^>]*max-h-\[50vh\]/);
    assert.match(body, /data-dag-group="build"/);
    assert.match(body, /data-dag-node-card="group:1:build"/);
    assert.match(body, /data-dag-edge-to="group:1:build"/);
    assert.match(body, /data-dag-group="test"/);
    assert.match(body, /data-dag-node-card="8"/);
    assert.match(body, /data-dag-edge-to="8"/);
    assert.match(body, /build \(6\)/);
    assert.match(body, /test \(12\)/);
  });

  it("dims an unrelated expanded matrix group once, not once more per job", () => {
    const jobs = [
      makeJob({ id: "1", name: "lint", state: "succeeded" }),
      makeJob({ id: "2", name: "test/linux", state: "failed", exitCode: 1 }),
      makeJob({ id: "3", name: "test/darwin", state: "succeeded" }),
      makeJob({ id: "4", name: "deploy", dependsOn: ["lint"] }),
    ];
    const now = new Date("2026-12-15T10:05:00.000Z");
    const { body } = render(splitViewComponent, {
      props: {
        run: sampleRun,
        jobs,
        now,
        timeline: waterfall.buildWaterfallTimeline(sampleRun, jobs, now),
        failedJob: jobs[1],
        selectedJobId: "1",
        rerunning: null,
        submitRerun: () => () => {},
        onSelectJob: () => {},
        onJumpToJob: () => {},
      },
    });
    assert.match(body, /data-dag-group="test"[^>]*data-dag-dimmed="true"/);
    assert.match(body, /data-dag-node-card="2"/);
    assert.equal(body.match(/data-dag-dimmed="true"/g)?.length, 1);
  });

  it("marks only the submitted shared rerun action as rerunning and disables both", () => {
    const jobs = [
      makeJob({ id: "1", name: "build-worker", state: "failed", exitCode: 1 }),
      makeJob({ id: "2", name: "publish", state: "cancelled", dependsOn: ["build-worker"] }),
    ];
    const now = new Date("2026-12-15T10:05:00.000Z");
    const timeline = waterfall.buildWaterfallTimeline(sampleRun, jobs, now);
    for (const includeDownstream of [false, true]) {
      const { body } = render(splitViewComponent, {
        props: {
          run: sampleRun,
          jobs,
          now,
          timeline,
          failedJob: jobs[0],
          selectedJobId: "1",
          rerunning: { kind: "job", id: "1", name: "build-worker", includeDownstream },
          submitRerun: () => () => {},
          onSelectJob: () => {},
          onJumpToJob: () => {},
        },
      });
      const submits = body.match(/<button[^>]*type="submit"[^>]*>[\s\S]*?<\/button>/g) ?? [];
      assert.equal(submits.length, 2);
      assert.ok(submits.every((button) => /\sdisabled(?=[\s>=])/.test(button)));
      assert.deepEqual(
        submits.map((button) => button.includes("Rerunning…")),
        [!includeDownstream, includeDownstream],
      );
    }
  });

  it("omits rerun actions on succeeded runs and non-rerunnable skipped jobs", () => {
    const jobs = [
      makeJob({ id: "1", name: "build-worker", state: "failed", exitCode: 1 }),
      makeJob({
        id: "2",
        name: "integration-tests",
        state: "skipped",
        workerId: null,
        exitCode: null,
        attempt: 0,
        dependsOn: ["build-worker"],
        startedAt: null,
      }),
    ];
    const now = new Date("2026-12-15T10:05:00.000Z");
    const timeline = waterfall.buildWaterfallTimeline(sampleRun, jobs, now);
    const skippedSelected = render(splitViewComponent, {
      props: {
        run: sampleRun,
        jobs,
        now,
        timeline,
        failedJob: jobs[0],
        selectedJobId: "2",
        rerunning: null,
        submitRerun: () => () => {},
        onSelectJob: () => {},
        onJumpToJob: () => {},
      },
    }).body;
    assert.match(skippedSelected, /data-split-view-action-bar/);
    assert.doesNotMatch(skippedSelected, /action="\?\/rerun"/);

    const succeededRun = { ...sampleRun, state: "succeeded" };
    const succeededSelected = render(splitViewComponent, {
      props: {
        run: succeededRun,
        jobs: [makeJob({ id: "1", name: "build-worker", state: "succeeded" })],
        now,
        timeline,
        failedJob: null,
        selectedJobId: "1",
        rerunning: null,
        submitRerun: () => () => {},
        onSelectJob: () => {},
        onJumpToJob: () => {},
      },
    }).body;
    assert.match(succeededSelected, /data-split-view-action-bar/);
    assert.doesNotMatch(succeededSelected, /action="\?\/rerun"/);
  });

  it("renders Skipped badge and dual rerun forms in split view and header on /runs/[id]", () => {
    const jobs = [
      makeJob({ id: "1", name: "build-worker", state: "failed", exitCode: 1 }),
      makeJob({
        id: "2",
        name: "integration-tests",
        state: "skipped",
        workerId: null,
        exitCode: null,
        attempt: 0,
        dependsOn: ["build-worker"],
        startedAt: null,
      }),
    ];
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #1428",
          run: sampleRun,
          jobs,
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: { 7: "homelab-01" },
          mcpActions: [],
        },
        form: null,
      },
    });

    assert.match(body, /Pipeline and timeline \(2\)/);
    assert.match(body, /Skipped/);
    assert.doesNotMatch(body, />Cancelled</);
    assert.equal(body.match(/name="includeDownstream" value="false"/g)?.length, 2);
    assert.equal(body.match(/name="includeDownstream" value="true"/g)?.length, 2);
  });

  it("labels a replaced deploy job Replaced in both the DAG and the waterfall", () => {
    const jobs = [
      makeJob({ id: "1", name: "build" }),
      makeJob({
        id: "2",
        name: "deploy",
        state: "skipped",
        workerId: null,
        exitCode: null,
        attempt: 0,
        dependsOn: ["build"],
        startedAt: null,
        replacedByRunId: "1430",
      }),
    ];
    const now = new Date("2026-12-15T10:05:00.000Z");
    const { body } = render(splitViewComponent, {
      props: {
        run: sampleRun,
        jobs,
        now,
        timeline: waterfall.buildWaterfallTimeline(sampleRun, jobs, now),
        failedJob: null,
        selectedJobId: "2",
        rerunning: null,
        submitRerun: () => () => {},
        onSelectJob: () => {},
        onJumpToJob: () => {},
      },
    });

    assert.equal(body.match(/aria-label="deploy, Replaced, /g)?.length, 2);
    assert.doesNotMatch(body, /Skipped/);
  });
});
