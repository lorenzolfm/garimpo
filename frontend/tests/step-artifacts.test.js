import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/runs")} */
let runsLib;
/** @type {typeof import("../src/lib/run-artifacts")} */
let runArtifactsLib;
/** @type {import("svelte").Component<any>} */
let runArtifactsSection;
/** @type {{ GET: (event: any) => Promise<Response> }} */
let downloadRoute;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  runsLib = /** @type {typeof runsLib} */ (await vite.ssrLoadModule("/src/lib/runs.ts"));
  runArtifactsLib = /** @type {typeof runArtifactsLib} */ (
    await vite.ssrLoadModule("/src/lib/run-artifacts.ts")
  );
  runArtifactsSection = (await vite.ssrLoadModule("/src/lib/components/RunArtifactsSection.svelte"))
    .default;
  downloadRoute = /** @type {typeof downloadRoute} */ (
    await vite.ssrLoadModule("/src/routes/runs/[id]/artifacts/[artifactId]/download/+server.ts")
  );
});

after(async () => {
  if (vite !== undefined) {
    await vite.close();
  }
});

describe("step artifacts helpers", () => {
  it("splits stored paths into the attempt and the path within the artifact", () => {
    assert.deepEqual(
      runsLib.parseStepArtifactPath("step-artifacts/attempt-1/files/dist/app.tar.gz"),
      { attempt: 1, storedPath: "dist/app.tar.gz" },
    );
    assert.deepEqual(
      runsLib.parseStepArtifactPath("step-artifacts/attempt-12/named/dist/dist.tar.zst"),
      { attempt: 12, storedPath: "dist.tar.zst" },
    );
    assert.equal(runsLib.parseStepArtifactPath("junit/attempt-1/junit.xml"), null);
    assert.equal(runsLib.parseStepArtifactPath("step-artifacts/build/app"), null);
  });

  it("groups step artifacts by job while preserving order", () => {
    const groups = runsLib.groupStepArtifactsByJob([
      {
        publicId: "01950000-0000-7000-8000-000000000001",
        jobId: "10",
        jobPublicId: "01950000-0000-7000-8000-000000000010",
        jobName: "build",
        attempt: 1,
        displayPath: "dist/app",
        artifactName: "dist",
        sizeBytes: 2048,
        createdAt: "2026-12-18T12:00:00.000Z",
      },
      {
        publicId: "01950000-0000-7000-8000-000000000002",
        jobId: "11",
        jobPublicId: "01950000-0000-7000-8000-000000000011",
        jobName: "test",
        attempt: 1,
        displayPath: "junit.xml",
        artifactName: null,
        sizeBytes: 512,
        createdAt: "2026-12-18T12:01:00.000Z",
      },
      {
        publicId: "01950000-0000-7000-8000-000000000003",
        jobId: "10",
        jobPublicId: "01950000-0000-7000-8000-000000000010",
        jobName: "build",
        attempt: 1,
        displayPath: "dist/checksums.txt",
        artifactName: null,
        sizeBytes: 128,
        createdAt: "2026-12-18T12:00:01.000Z",
      },
    ]);

    assert.equal(groups.length, 2);
    assert.equal(groups[0].jobName, "build");
    assert.equal(groups[0].artifacts.length, 2);
    assert.equal(groups[1].jobName, "test");
    assert.equal(groups[1].artifacts.length, 1);
  });
});

describe("RunArtifactsSection component", () => {
  it("renders nothing when there are no step artifacts", () => {
    const { body } = render(runArtifactsSection, {
      props: { runId: "42", artifacts: [] },
    });
    assert.equal(body.includes("Artifacts"), false);
  });

  it("renders artifacts grouped by job with path, size, and run-scoped download links", () => {
    const { body } = render(runArtifactsSection, {
      props: {
        runId: "42",
        artifacts: [
          {
            publicId: "01950000-0000-7000-8000-000000000001",
            jobId: "10",
            jobPublicId: "01950000-0000-7000-8000-000000000010",
            jobName: "build",
            attempt: 1,
            displayPath: "dist.tar.zst",
            artifactName: "dist",
            sizeBytes: 4096,
            createdAt: "2026-12-18T12:00:00.000Z",
          },
          {
            publicId: "01950000-0000-7000-8000-000000000002",
            jobId: "11",
            jobPublicId: "01950000-0000-7000-8000-000000000011",
            jobName: "e2e",
            attempt: 2,
            displayPath: "screenshots/fail.png",
            artifactName: null,
            sizeBytes: 512,
            createdAt: "2026-12-18T12:02:00.000Z",
          },
        ],
      },
    });

    assert.equal(body.includes("Artifacts"), true);
    assert.equal(body.includes("2 files"), true);
    assert.equal(body.includes("build"), true);
    assert.equal(body.includes("dist.tar.zst"), true);
    assert.equal(body.includes("4.0 KiB"), true);
    assert.equal(body.includes("e2e"), true);
    assert.equal(body.includes("screenshots/fail.png"), true);
    assert.equal(body.includes("512 B"), true);
    assert.equal(body.includes("attempt 2"), true);
    assert.equal(body.includes("attempt 1"), false);
    assert.equal(
      body.includes('href="/runs/42/artifacts/01950000-0000-7000-8000-000000000001/download"'),
      true,
    );
    assert.equal(
      body.includes('href="/runs/42/artifacts/01950000-0000-7000-8000-000000000002/download"'),
      true,
    );
    assert.match(body, /aria-label="Download dist\.tar\.zst from build"/);
    assert.match(body, /aria-label="Download screenshots\/fail\.png from e2e"/);
    assert.match(body, /aria-expanded="false"[^>]*aria-controls="run-artifacts-body"/);
  });

  it("expands single group without failures and renders interactive job buttons", () => {
    const matchingJob = {
      id: "10",
      name: "test-unit",
      kind: "step",
      state: "succeeded",
      attempt: 1,
      maxAttempts: 3,
      workerId: null,
      exitCode: 0,
      summary: null,
      leaseExpiresAt: null,
      createdAt: null,
      updatedAt: null,
      startedAt: null,
      finishedAt: null,
      dependsOn: [],
    };
    const { body } = render(runArtifactsSection, {
      props: {
        runId: "42",
        jobs: [matchingJob],
        selectedJobId: "10",
        hasFailingJobs: false,
        isLive: true,
        onSelectJob: () => {},
        artifacts: [
          {
            publicId: "01950000-0000-7000-8000-000000000001",
            jobId: "10",
            jobPublicId: "01950000-0000-7000-8000-000000000010",
            jobName: "test-unit",
            attempt: 1,
            displayPath: "target/coverage.xml",
            artifactName: "coverage",
            sizeBytes: 2048,
            createdAt: "2026-12-18T12:00:00.000Z",
          },
        ],
      },
    });

    assert.match(body, /aria-expanded="true"[^>]*aria-controls="run-artifacts-body"/);
    assert.match(body, /Collapse/);
    assert.match(body, /Updated live/);
    assert.doesNotMatch(body, /id="run-artifacts-body"[^>]*hidden/);
    assert.match(body, /id="artifact-group-10"/);
    assert.match(body, /data-selected-group="true"/);
    assert.match(body, /data-artifact-job-trigger/);
    assert.match(body, /aria-current="true"/);
    assert.match(body, /View job\s*<span aria-hidden="true">→<\/span>/);
    assert.match(body, /aria-label="Download target\/coverage\.xml from test-unit"/);
  });

  it("collapses by default when failing jobs exist even with a single artifact group", () => {
    const { body } = render(runArtifactsSection, {
      props: {
        runId: "42",
        hasFailingJobs: true,
        artifacts: [
          {
            publicId: "01950000-0000-7000-8000-000000000001",
            jobId: "10",
            jobPublicId: "01950000-0000-7000-8000-000000000010",
            jobName: "test-unit",
            attempt: 1,
            displayPath: "target/coverage.xml",
            artifactName: null,
            sizeBytes: 1024,
            createdAt: "2026-12-18T12:00:00.000Z",
          },
        ],
      },
    });

    assert.match(body, /aria-expanded="false"[^>]*aria-controls="run-artifacts-body"/);
    assert.match(body, /Expand/);
    assert.match(body, /id="run-artifacts-body"[^>]*hidden/);
    assert.doesNotMatch(body, /data-artifact-job-trigger/);
  });
});

describe("run-artifacts interaction and live refresh helpers", () => {
  it("looks up artifact groups and counts artifacts by jobId", () => {
    const artifacts = [
      {
        publicId: "01950000-0000-7000-8000-000000000001",
        jobId: "10",
        jobPublicId: "01950000-0000-7000-8000-000000000010",
        jobName: "build",
        attempt: 1,
        displayPath: "dist/app.tar.gz",
        artifactName: "dist",
        sizeBytes: 2048,
        createdAt: null,
      },
      {
        publicId: "01950000-0000-7000-8000-000000000002",
        jobId: "10",
        jobPublicId: "01950000-0000-7000-8000-000000000010",
        jobName: "build",
        attempt: 1,
        displayPath: "dist/sha256.txt",
        artifactName: null,
        sizeBytes: 128,
        createdAt: null,
      },
      {
        publicId: "01950000-0000-7000-8000-000000000003",
        jobId: null,
        jobPublicId: "01950000-0000-7000-8000-000000000099",
        jobName: "orphaned job",
        attempt: 1,
        displayPath: "out.log",
        artifactName: null,
        sizeBytes: 64,
        createdAt: null,
      },
    ];
    const groups = runsLib.groupStepArtifactsByJob(artifacts);

    assert.equal(runArtifactsLib.findArtifactGroupForJob(groups, "10")?.jobName, "build");
    assert.equal(runArtifactsLib.findArtifactGroupForJob(groups, "99"), null);
    assert.equal(runArtifactsLib.findArtifactGroupForJob(groups, null), null);
    assert.equal(runArtifactsLib.findArtifactGroupForJob(groups, "   "), null);

    assert.equal(runArtifactsLib.countStepArtifactsForJob(artifacts, "10"), 2);
    assert.equal(runArtifactsLib.countStepArtifactsForJob(artifacts, "99"), 0);
    assert.equal(runArtifactsLib.countStepArtifactsForJob(artifacts, null), 0);

    assert.equal(runArtifactsLib.stepArtifactGroupId(groups[0]), "artifact-group-10");
    assert.equal(
      runArtifactsLib.stepArtifactGroupId(groups[1]),
      "artifact-group-01950000-0000-7000-8000-000000000099",
    );
    assert.equal(
      runArtifactsLib.stepArtifactGroupId({
        jobId: "job 10/a",
        jobPublicId: "",
        jobName: "build",
      }),
      "artifact-group-job-10-a",
    );
  });

  it("computes default collapse state and formats accessible download labels", () => {
    assert.equal(runArtifactsLib.shouldCollapseArtifactsByDefault(false, 0), false);
    assert.equal(runArtifactsLib.shouldCollapseArtifactsByDefault(false, 1), false);
    assert.equal(runArtifactsLib.shouldCollapseArtifactsByDefault(false, 2), true);
    assert.equal(runArtifactsLib.shouldCollapseArtifactsByDefault(true, 1), true);
    assert.throws(
      () => runArtifactsLib.shouldCollapseArtifactsByDefault(false, -1),
      /groupCount must be non-negative/,
    );
    assert.throws(
      () => runArtifactsLib.shouldCollapseArtifactsByDefault(false, 1.5),
      /groupCount must be an integer/,
    );

    assert.equal(
      runArtifactsLib.formatArtifactDownloadAriaLabel("target/coverage.xml", "test-unit"),
      "Download target/coverage.xml from test-unit",
    );
    assert.throws(
      () => runArtifactsLib.formatArtifactDownloadAriaLabel("   ", "test-unit"),
      /displayPath must be non-empty/,
    );
    assert.throws(
      () => runArtifactsLib.formatArtifactDownloadAriaLabel("target/coverage.xml", "   "),
      /jobName must be non-empty/,
    );
  });

  it("detects completed step attempts across terminal, auto-retry, and rerun changes", () => {
    for (const state of [
      "succeeded",
      "failed",
      "cancelled",
      "timed_out",
      "worker_lost",
      "crashed",
      "incomplete",
      "preempted",
      "skipped",
    ]) {
      assert.equal(runArtifactsLib.isTerminalJobState(state), true, `${state} should be terminal`);
    }
    for (const state of ["unspecified", "queued", "leased", "running", "stopping"]) {
      assert.equal(
        runArtifactsLib.isTerminalJobState(state),
        false,
        `${state} should be non-terminal`,
      );
    }

    const tracker = runArtifactsLib.createStepJobTerminalTracker([
      { id: "1", kind: "step", state: "succeeded", attempt: 1 },
      { id: "2", kind: "step", state: "running", attempt: 1 },
      { id: "3", kind: "fuzz", state: "running", attempt: 1 },
      { id: "4", kind: "step", state: "queued", attempt: 0 },
    ]);

    assert.deepEqual(
      tracker.observe([
        { id: "1", kind: "step", state: "succeeded", attempt: 1 },
        { id: "2", kind: "step", state: "running", attempt: 1 },
        { id: "3", kind: "fuzz", state: "succeeded", attempt: 1 },
        { id: "4", kind: "step", state: "skipped", attempt: 0 },
      ]),
      [],
    );

    assert.deepEqual(
      tracker.observe([
        { id: "1", kind: "step", state: "succeeded", attempt: 1 },
        { id: "2", kind: "step", state: "queued", attempt: 1 },
        { id: "3", kind: "fuzz", state: "succeeded", attempt: 1 },
      ]),
      ["2"],
    );

    assert.deepEqual(tracker.observe([{ id: "2", kind: "step", state: "leased", attempt: 2 }]), []);
    assert.deepEqual(tracker.observe([{ id: "2", kind: "step", state: "failed", attempt: 2 }]), [
      "2",
    ]);

    assert.deepEqual(tracker.observe([{ id: "2", kind: "step", state: "failed", attempt: 2 }]), []);

    assert.deepEqual(tracker.observe([{ id: "2", kind: "step", state: "succeeded", attempt: 3 }]), [
      "2",
    ]);

    assert.throws(
      () => tracker.observe([{ id: "2", kind: "step", state: "running", attempt: -1 }]),
      /attempt must be a non-negative integer/,
    );

    tracker.reset([{ id: "10", kind: "step", state: "failed", attempt: 1 }]);
    assert.deepEqual(
      tracker.observe([{ id: "10", kind: "step", state: "failed", attempt: 1 }]),
      [],
    );
    assert.deepEqual(
      tracker.observe([
        { id: "10", kind: "step", state: "failed", attempt: 1 },
        { id: "11", kind: "step", state: "succeeded", attempt: 1 },
      ]),
      ["11"],
    );
  });

  it("throttles rapid triggers with trailing edge, clock-skew guard, and reset", () => {
    let clock = 1_000;
    /** @type {Array<{ id: number; at: number; fn: () => void }>} */
    let timers = [];
    let nextTimerId = 1;
    let calls = 0;

    const throttle = runArtifactsLib.createTrailingThrottle(
      () => {
        calls += 1;
      },
      2_000,
      {
        now: () => clock,
        setTimer: (fn, delayMs) => {
          const handle = { id: nextTimerId++, at: clock + delayMs, fn };
          timers.push(handle);
          return handle;
        },
        clearTimer: (handle) => {
          timers = timers.filter((item) => item.id !== handle.id);
        },
      },
    );

    throttle.trigger();
    assert.equal(calls, 1);
    assert.equal(timers.length, 0);

    clock = 1_400;
    throttle.trigger();
    clock = 1_900;
    throttle.trigger();
    assert.equal(calls, 1);
    assert.equal(timers.length, 1);
    assert.equal(timers[0].at, 3_000);

    clock = 3_000;
    const due = timers.shift();
    due?.fn();
    assert.equal(calls, 2);
    assert.equal(timers.length, 0);

    clock = 3_500;
    throttle.trigger();
    assert.equal(timers.length, 1);
    throttle.cancel();
    assert.equal(timers.length, 0);
    assert.equal(calls, 2);

    clock = 6_000;
    throttle.trigger();
    assert.equal(calls, 3);

    clock = 5_000;
    throttle.trigger();
    assert.equal(calls, 4);
    assert.equal(timers.length, 0);

    clock = 5_500;
    throttle.trigger();
    assert.equal(timers.length, 1);
    throttle.reset();
    assert.equal(timers.length, 0);
    throttle.trigger();
    assert.equal(calls, 5);
  });
});

describe("run-scoped artifact download route", () => {
  it("returns 401 when unauthenticated", async () => {
    await assert.rejects(
      () =>
        downloadRoute.GET({
          locals: { session: { status: "unauthenticated" } },
          params: { id: "42", artifactId: "01950000-0000-7000-8000-000000000001" },
        }),
      (caught) => /** @type {{ status?: number }} */ (caught)?.status === 401,
    );
  });

  it("returns 404 for invalid run IDs or non-UUID artifact IDs", async () => {
    const locals = { session: { status: "authenticated", token: "test-token" } };
    await assert.rejects(
      () =>
        downloadRoute.GET({
          locals,
          params: { id: "not-a-number", artifactId: "01950000-0000-7000-8000-000000000001" },
        }),
      (caught) => /** @type {{ status?: number }} */ (caught)?.status === 404,
    );

    await assert.rejects(
      () =>
        downloadRoute.GET({
          locals,
          params: { id: "42", artifactId: "not-a-uuid" },
        }),
      (caught) => /** @type {{ status?: number }} */ (caught)?.status === 404,
    );
  });
});
