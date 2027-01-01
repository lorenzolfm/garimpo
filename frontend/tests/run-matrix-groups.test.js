import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("../src/lib/run-matrix-groups")} */
let matrixGroups;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  matrixGroups = /** @type {typeof import("../src/lib/run-matrix-groups")} */ (
    await vite.ssrLoadModule("/src/lib/run-matrix-groups.ts")
  );
});

after(async () => {
  if (vite !== undefined) {
    await vite.close();
  }
});

/**
 * @param {Partial<import("../src/lib/runs").JobView> & {
 *   id: string;
 *   name: string;
 *   state: string;
 * }} overrides
 * @returns {import("../src/lib/runs").JobView}
 */
function makeJob(overrides) {
  return {
    kind: "step",
    attempt: 1,
    maxAttempts: 3,
    workerId: "7",
    exitCode: overrides.state === "succeeded" ? 0 : overrides.state === "failed" ? 1 : null,
    summary: null,
    leaseExpiresAt: null,
    createdAt: "2026-12-16T10:00:00.000Z",
    updatedAt: null,
    dependsOn: [],
    startedAt: "2026-12-16T10:00:05.000Z",
    finishedAt:
      overrides.state === "running" || overrides.state === "queued"
        ? null
        : "2026-12-16T10:01:25.000Z",
    ...overrides,
  };
}

describe("run-matrix-groups helpers", () => {
  it("splits valid <group>/<axis...> names and rejects malformed slashes", () => {
    assert.deepEqual(matrixGroups.splitMatrixJobName("test/x86_64-linux/dev"), {
      family: "test",
      label: "x86_64-linux/dev",
    });
    assert.deepEqual(matrixGroups.splitMatrixJobName("build/aarch64-darwin"), {
      family: "build",
      label: "aarch64-darwin",
    });
    assert.equal(matrixGroups.splitMatrixJobName("lint"), null);
    assert.equal(matrixGroups.splitMatrixJobName("/leading"), null);
    assert.equal(matrixGroups.splitMatrixJobName("trailing/"), null);
    assert.equal(matrixGroups.splitMatrixJobName(" /blank"), null);
    assert.equal(matrixGroups.splitMatrixJobName("blank/ "), null);
  });

  it("groups only prefixes shared by two or more jobs and preserves custom names flat", () => {
    const jobs = [
      makeJob({ id: "1", name: "test/x86_64-linux/dev", state: "failed" }),
      makeJob({ id: "2", name: "lint", state: "succeeded" }),
      makeJob({ id: "3", name: "test/aarch64-darwin/dev", state: "succeeded" }),
      makeJob({ id: "4", name: "deploy/prod", state: "succeeded" }),
      makeJob({ id: "5", name: "custom-x86_64-linux", state: "succeeded" }),
      makeJob({ id: "6", name: "build/linux", state: "succeeded" }),
      makeJob({ id: "7", name: "build/darwin", state: "succeeded" }),
    ];

    const families = matrixGroups.inferMatrixFamilies(jobs);
    assert.deepEqual(Array.from(families).sort(), ["build", "test"]);
    assert.equal(matrixGroups.getJobMatrixFamily("test/x86_64-linux/dev", families), "test");
    assert.equal(matrixGroups.getJobMatrixFamily("deploy/prod", families), null);
    assert.equal(matrixGroups.getJobMatrixFamily("lint", families), null);

    const grouped = matrixGroups.groupJobsByMatrixPrefix(jobs);
    assert.equal(grouped.length, 5);
    assert.equal(grouped[0].kind, "group");
    if (grouped[0].kind === "group") {
      assert.equal(grouped[0].family, "test");
      assert.deepEqual(
        grouped[0].items.map((item) => item.displayName),
        ["x86_64-linux/dev", "aarch64-darwin/dev"],
      );
      assert.equal(grouped[0].rollup.tone, "error");
      assert.equal(grouped[0].rollup.label, "1/2 failed");
      assert.equal(grouped[0].rollup.shortLabel, "1 failed");
    }
    assert.equal(grouped[1].kind, "single");
    assert.equal(grouped[2].kind, "single");
    assert.equal(grouped[3].kind, "single");
    assert.equal(grouped[4].kind, "group");
    if (grouped[4].kind === "group") {
      assert.equal(grouped[4].family, "build");
      assert.equal(grouped[4].rollup.tone, "ok");
      assert.equal(grouped[4].rollup.label, "2 passed");
    }

    assert.deepEqual(
      matrixGroups.flattenGroupedJobs(grouped).map((job) => job.id),
      ["1", "3", "2", "4", "5", "6", "7"],
    );
  });

  it("keeps a single filtered match inside its known matrix family", () => {
    const allJobs = [
      makeJob({ id: "1", name: "test/x86_64-linux/dev", state: "failed" }),
      makeJob({ id: "2", name: "test/aarch64-darwin/dev", state: "succeeded" }),
    ];
    const families = matrixGroups.inferMatrixFamilies(allJobs);
    const filtered = [allJobs[0]];
    const grouped = matrixGroups.groupJobsByMatrixPrefix(filtered, families);
    assert.equal(grouped.length, 1);
    assert.equal(grouped[0].kind, "group");
    if (grouped[0].kind === "group") {
      assert.equal(grouped[0].family, "test");
      assert.equal(grouped[0].items.length, 1);
      assert.equal(grouped[0].items[0].displayName, "x86_64-linux/dev");
    }
  });

  it("computes semantic rollup summaries for running, queued, and neutral states", () => {
    const runningRollup = matrixGroups.summarizeMatrixGroup([
      makeJob({ id: "1", name: "test/a", state: "succeeded" }),
      makeJob({ id: "2", name: "test/b", state: "running" }),
    ]);
    assert.equal(runningRollup.tone, "info");
    assert.equal(runningRollup.label, "1/2 running");

    const queuedRollup = matrixGroups.summarizeMatrixGroup([
      makeJob({ id: "1", name: "test/a", state: "queued" }),
      makeJob({ id: "2", name: "test/b", state: "queued" }),
    ]);
    assert.equal(queuedRollup.tone, "warning");
    assert.equal(queuedRollup.label, "2 queued");

    const mixedQueue = matrixGroups.summarizeMatrixGroup([
      makeJob({ id: "1", name: "test/a", state: "queued" }),
      makeJob({ id: "2", name: "test/b", state: "skipped" }),
    ]);
    assert.equal(mixedQueue.label, "1/2 queued");
    assert.equal(mixedQueue.shortLabel, "1/2 queued");

    const partialPassed = matrixGroups.summarizeMatrixGroup([
      makeJob({ id: "1", name: "test/a", state: "succeeded" }),
      makeJob({ id: "2", name: "test/b", state: "queued" }),
    ]);
    assert.equal(partialPassed.tone, "warning");
    assert.equal(partialPassed.label, "1/2 passed");

    const cancelledRollup = matrixGroups.summarizeMatrixGroup([
      makeJob({ id: "1", name: "test/a", state: "cancelled" }),
      makeJob({ id: "2", name: "test/b", state: "cancelled" }),
    ]);
    assert.equal(cancelledRollup.tone, "neutral");
    assert.equal(cancelledRollup.label, "2 cancelled");
  });

  it("checks selection only when neither an override nor a failure decides expansion", () => {
    const unexpectedScan = () => assert.fail("selection should not be checked");
    assert.equal(
      matrixGroups.isMatrixGroupExpanded({}, "test", 0, () => false),
      false,
    );
    assert.equal(
      matrixGroups.isMatrixGroupExpanded({}, "test", 0, () => true),
      true,
    );
    assert.equal(matrixGroups.isMatrixGroupExpanded({}, "test", 1, unexpectedScan), true);
    assert.equal(
      matrixGroups.isMatrixGroupExpanded({ test: true }, "test", 0, unexpectedScan),
      true,
    );
    assert.equal(
      matrixGroups.isMatrixGroupExpanded({ test: false }, "test", 2, unexpectedScan),
      false,
    );
  });

  it("keeps overrides separate for the same family in different DAG columns", () => {
    const overrides = { "group:0:test": false };
    assert.equal(
      matrixGroups.isMatrixGroupExpanded(overrides, "group:0:test", 0, () => true),
      false,
    );
    assert.equal(
      matrixGroups.isMatrixGroupExpanded(overrides, "group:1:test", 0, () => true),
      true,
    );
  });

  it("uses only own overrides for family names shared with Object.prototype", () => {
    for (const family of ["constructor", "toString", "hasOwnProperty", "__proto__"]) {
      assert.equal(
        matrixGroups.isMatrixGroupExpanded({}, family, 0, () => false),
        false,
      );
      const overrides = { [family]: false };
      assert.equal(
        matrixGroups.isMatrixGroupExpanded(overrides, family, 1, () => true),
        false,
      );
    }
  });

  it("rejects invalid failure and job counts", () => {
    for (const failedCount of [-1, 0.5]) {
      assert.throws(
        () => matrixGroups.isMatrixGroupExpanded({}, "test", failedCount, () => false),
        /failedCount/,
      );
    }
    for (const jobCount of [0, 1.5]) {
      assert.throws(
        () => matrixGroups.formatMatrixGroupToggleAnnouncement("test", true, jobCount),
        /jobCount/,
      );
    }
  });

  it("formats expanded and collapsed matrix group toggle announcements", () => {
    assert.equal(
      matrixGroups.formatMatrixGroupToggleAnnouncement("test", true, 3),
      "test group expanded, 3 jobs.",
    );
    assert.equal(
      matrixGroups.formatMatrixGroupToggleAnnouncement("build", false, 2),
      "build group collapsed, 2 jobs.",
    );
  });
});
