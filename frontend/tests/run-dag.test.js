import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/run-dag")} */
let runDag;
/** @type {typeof import("../src/lib/labels")} */
let labels;
/** @type {typeof import("../src/lib/runs")} */
let runsLib;
/** @type {import("svelte").Component<any>} */
let runPipelineGraphComponent;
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
  labels = /** @type {typeof import("../src/lib/labels")} */ (
    await vite.ssrLoadModule("/src/lib/labels.ts")
  );
  runsLib = /** @type {typeof import("../src/lib/runs")} */ (
    await vite.ssrLoadModule("/src/lib/runs.ts")
  );
  runPipelineGraphComponent = (
    await vite.ssrLoadModule("/src/lib/components/RunPipelineGraph.svelte")
  ).default;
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
 * @param {Partial<import("../src/lib/runs").JobView>} overrides
 * @returns {import("../src/lib/runs").JobView}
 */
function makeJob(overrides) {
  return {
    id: "1",
    name: "nix-eval",
    kind: "step",
    state: "succeeded",
    attempt: overrides.state === "skipped" ? 0 : 1,
    maxAttempts: 2,
    workerId: overrides.state === "skipped" ? null : "7",
    exitCode: overrides.state === "skipped" ? null : 0,
    summary: null,
    leaseExpiresAt: null,
    updatedAt: null,
    createdAt: "2026-12-15T10:00:00.000Z",
    startedAt: "2026-12-15T10:00:02.000Z",
    finishedAt: "2026-12-15T10:00:20.000Z",
    dependsOn: [],
    ...overrides,
  };
}

describe("run-dag topological layout and navigation", () => {
  it("computes default view mode from job dependencies", () => {
    const flat = [makeJob({ id: "1", name: "a" }), makeJob({ id: "2", name: "b" })];
    assert.equal(runDag.hasJobDependencies(flat), false);
    assert.equal(runDag.defaultPipelineViewMode(flat), "timeline");

    const layered = [
      makeJob({ id: "1", name: "a" }),
      makeJob({ id: "2", name: "b", dependsOn: ["a"] }),
    ];
    assert.equal(runDag.hasJobDependencies(layered), true);
    assert.equal(runDag.defaultPipelineViewMode(layered), "graph");
  });

  it("assigns left-to-right topological layers and orders nodes to minimize crossings", () => {
    const jobs = [
      makeJob({ id: "1", name: "nix-eval", state: "succeeded" }),
      makeJob({ id: "2", name: "lint", state: "succeeded" }),
      makeJob({
        id: "3",
        name: "unit-tests",
        state: "succeeded",
        dependsOn: ["lint"],
      }),
      makeJob({
        id: "4",
        name: "build-worker",
        state: "failed",
        exitCode: 1,
        dependsOn: ["nix-eval"],
      }),
      makeJob({
        id: "5",
        name: "integration-tests",
        state: "skipped",
        startedAt: null,
        finishedAt: "2026-12-15T10:02:00.000Z",
        exitCode: null,
        dependsOn: ["build-worker"],
      }),
      makeJob({
        id: "6",
        name: "publish-image",
        state: "skipped",
        startedAt: null,
        finishedAt: "2026-12-15T10:02:00.000Z",
        exitCode: null,
        dependsOn: ["integration-tests", "unit-tests"],
      }),
    ];

    const dag = runDag.buildPipelineDag(jobs);
    assert.equal(dag.columns.length, 4);
    assert.deepEqual(
      dag.columns[0].map((node) => node.job.name),
      ["nix-eval", "lint"],
    );
    assert.deepEqual(
      dag.columns[1].map((node) => node.job.name),
      ["build-worker", "unit-tests"],
    );
    assert.deepEqual(
      dag.columns[2].map((node) => node.job.name),
      ["integration-tests"],
    );
    assert.deepEqual(
      dag.columns[3].map((node) => node.job.name),
      ["publish-image"],
    );

    const blockedEdge = dag.edges.find(
      (edge) => edge.fromName === "build-worker" && edge.toName === "integration-tests",
    );
    assert.ok(blockedEdge !== undefined);
    assert.equal(blockedEdge.kind, "blocked");
    assert.match(blockedEdge.path, /^M \d+ \d+ C /);

    const okEdge = dag.edges.find(
      (edge) => edge.fromName === "nix-eval" && edge.toName === "build-worker",
    );
    assert.equal(okEdge?.kind, "ok");

    const skippedEdge = dag.edges.find(
      (edge) => edge.fromName === "integration-tests" && edge.toName === "publish-image",
    );
    assert.equal(skippedEdge?.kind, "skipped");
  });

  it("handles disconnected subgraphs and ignores missing or self dependencies gracefully", () => {
    const jobs = [
      makeJob({ id: "1", name: "a", dependsOn: ["missing-job", "a"] }),
      makeJob({ id: "2", name: "b", dependsOn: ["a", "a"] }),
      makeJob({ id: "3", name: "island", dependsOn: ["ghost"] }),
      makeJob({ id: "4", name: "island-child", dependsOn: ["island"] }),
    ];

    const dag = runDag.buildPipelineDag(jobs);
    assert.equal(dag.columns.length, 2);
    assert.deepEqual(
      dag.columns[0].map((node) => node.job.name),
      ["a", "island"],
    );
    assert.deepEqual(
      dag.columns[1].map((node) => node.job.name),
      ["b", "island-child"],
    );
    assert.equal(dag.edges.length, 2);
  });

  it("routes a direct dependency around an intervening job in the same row", () => {
    const dag = runDag.buildPipelineDag([
      makeJob({ id: "1", name: "a" }),
      makeJob({ id: "2", name: "b", dependsOn: ["a"] }),
      makeJob({ id: "3", name: "c", dependsOn: ["a", "b"] }),
      makeJob({ id: "4", name: "d", dependsOn: ["a", "c"] }),
    ]);
    const direct = dag.edges.find((edge) => edge.fromName === "a" && edge.toName === "c");
    assert.ok(direct);
    const lane = direct.path.match(/ V (\d+) H /);
    assert.ok(lane);
    assert.ok(Number(lane[1]) < dag.nodes[1].y);
    const second = dag.edges.find((edge) => edge.fromName === "a" && edge.toName === "d");
    assert.ok(second);
    assert.notEqual(second.path.match(/ V (\d+) H /)?.[1], lane[1]);
    assert.equal(dag.edges.length, 5);
  });

  it("lays out a full run in reverse dependency order", () => {
    const jobs = Array.from({ length: 512 }, (_, index) =>
      makeJob({
        id: String(index + 1),
        name: String(index),
        dependsOn: index === 0 ? [] : [String(index - 1)],
      }),
    );
    const dag = runDag.buildPipelineDag(jobs.reverse());
    assert.equal(dag.columns.length, jobs.length);
    assert.equal(dag.edges.length, jobs.length - 1);
    assert.equal(dag.nodes[0].job.name, "0");
    assert.equal(dag.nodes.at(-1)?.job.name, "511");
  });

  it("keeps navigation and independent edges intact on a malformed cycle", () => {
    const dag = runDag.buildPipelineDag([
      makeJob({ id: "1", name: "a", dependsOn: ["b"] }),
      makeJob({ id: "2", name: "b", dependsOn: ["a"] }),
      makeJob({ id: "3", name: "root" }),
      makeJob({ id: "4", name: "child", dependsOn: ["root"] }),
    ]);
    assert.equal(dag.nodes.length, 4);
    assert.equal(dag.edges.length, 1);
    assert.equal(dag.edges[0].toName, "child");
    assert.equal(runDag.nextDagNodeIndex(dag, 0, "ArrowLeft"), 0);
    assert.equal(runDag.nextDagNodeIndex(dag, 0, "ArrowRight"), 3);
  });

  it("classifies blocked edges for timed_out, crashed, and worker_lost upstreams", () => {
    const states = ["failed", "timed_out", "crashed", "worker_lost"];
    for (const upstreamState of states) {
      const jobs = [
        makeJob({ id: "1", name: "upstream", state: upstreamState }),
        makeJob({
          id: "2",
          name: "downstream",
          state: "skipped",
          startedAt: null,
          exitCode: null,
          dependsOn: ["upstream"],
        }),
      ];
      const dag = runDag.buildPipelineDag(jobs);
      assert.equal(dag.edges[0].kind, "blocked", `expected blocked for ${upstreamState}`);
    }
  });

  it("distinguishes blocked cancellations from jobs cancelled after starting", () => {
    const dag = runDag.buildPipelineDag([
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
    ]);
    assert.deepEqual(
      dag.edges.map((edge) => edge.kind),
      ["blocked", "neutral"],
    );
  });

  it("navigates across columns and rows with arrow keys, Home, and End", () => {
    const jobs = [
      makeJob({ id: "1", name: "c0-r0" }),
      makeJob({ id: "2", name: "c0-r1" }),
      makeJob({ id: "3", name: "c1-r0", dependsOn: ["c0-r0"] }),
      makeJob({ id: "4", name: "c1-r1", dependsOn: ["c0-r1"] }),
    ];
    const dag = runDag.buildPipelineDag(jobs);
    assert.equal(runDag.nextDagNodeIndex(dag, 0, "ArrowDown"), 1);
    assert.equal(runDag.nextDagNodeIndex(dag, 1, "ArrowDown"), 1);
    assert.equal(runDag.nextDagNodeIndex(dag, 1, "ArrowUp"), 0);
    assert.equal(runDag.nextDagNodeIndex(dag, 0, "ArrowUp"), 0);
    assert.equal(runDag.nextDagNodeIndex(dag, 0, "ArrowRight"), 2);
    assert.equal(runDag.nextDagNodeIndex(dag, 1, "ArrowRight"), 3);
    assert.equal(runDag.nextDagNodeIndex(dag, 2, "ArrowRight"), 2);
    assert.equal(runDag.nextDagNodeIndex(dag, 3, "ArrowLeft"), 1);
    assert.equal(runDag.nextDagNodeIndex(dag, 0, "ArrowLeft"), 0);
    assert.equal(runDag.nextDagNodeIndex(dag, 2, "Home"), 0);
    assert.equal(runDag.nextDagNodeIndex(dag, 0, "End"), 3);
    assert.equal(runDag.nextDagNodeIndex(dag, 0, "Tab"), null);
    assert.equal(runDag.nextDagNodeIndex(dag, -1, "ArrowDown"), null);
  });

  it("formats accessible node announcements with state and upstream dependencies", () => {
    const jobs = [
      makeJob({ id: "1", name: "nix-eval", state: "succeeded" }),
      makeJob({
        id: "2",
        name: "integration-tests",
        state: "skipped",
        startedAt: null,
        dependsOn: ["nix-eval"],
      }),
    ];
    const dag = runDag.buildPipelineDag(jobs);
    assert.equal(
      runDag.formatDagNodeAnnouncement(dag.nodes[0]),
      "nix-eval, Succeeded, no upstream dependencies.",
    );
    assert.equal(
      runDag.formatDagNodeAnnouncement(dag.nodes[1]),
      "integration-tests, Skipped, depends on nix-eval.",
    );
  });
});

describe("Skipped status label, tone, and pipeline graph SSR", () => {
  it("exposes Skipped label and neutral tone", () => {
    assert.equal(labels.jobStateLabel("skipped"), "Skipped");
    assert.equal(runsLib.stateTone("skipped"), "neutral");
  });

  it("renders RunPipelineGraph with SVG edges, Skipped badges, and selection", () => {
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
        name: "integration-tests",
        state: "skipped",
        startedAt: null,
        exitCode: null,
        dependsOn: ["build-worker"],
      }),
    ];
    const dag = runDag.buildPipelineDag(jobs);
    const { body } = render(runPipelineGraphComponent, {
      props: {
        dag,
        selectedJobId: jobs[1].id,
        now: new Date("2026-12-15T10:04:18.000Z"),
        onJumpToJob: () => {},
      },
    });
    assert.match(body, /aria-current="true"/);
    assert.equal(body.match(/tabindex="0"/g)?.length, 1);
    assert.match(body, /data-edge-kind="blocked"/);
    assert.match(body, /stroke-dasharray="5 4"/);
    assert.match(body, /Skipped/);
    assert.match(body, /exit 1/);
  });

  it("defaults /runs/[id] to Graph view when jobs have dependencies", () => {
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
        name: "integration-tests",
        state: "skipped",
        startedAt: null,
        exitCode: null,
        dependsOn: ["build-worker"],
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
    assert.match(body, /Pipeline \(3\)/);
    assert.match(body, /Graph/);
    assert.match(body, /Timeline/);
    assert.match(body, /Jump to first failure/);
    assert.match(body, /Pipeline dependency graph/);
    assert.match(body, /data-edge-kind="blocked"/);
    assert.match(body, /Skipped/);
  });
});
