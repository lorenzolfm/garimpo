import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/runs")} */
let runsLib;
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
