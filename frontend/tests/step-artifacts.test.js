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
  it("strips the step-artifacts/<job>/ prefix for display paths", () => {
    assert.equal(
      runsLib.stepArtifactDisplayPath("step-artifacts/build/dist/app.tar.gz", "build"),
      "dist/app.tar.gz",
    );
    assert.equal(runsLib.stepArtifactDisplayPath("other/path.txt", "build"), "other/path.txt");
  });

  it("groups step artifacts by job while preserving order", () => {
    const groups = runsLib.groupStepArtifactsByJob([
      {
        publicId: "01950000-0000-7000-8000-000000000001",
        jobId: "10",
        jobPublicId: "01950000-0000-7000-8000-000000000010",
        jobName: "build",
        relativePath: "step-artifacts/build/dist/app",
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
        relativePath: "step-artifacts/test/junit.xml",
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
        relativePath: "step-artifacts/build/dist/checksums.txt",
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
            relativePath: "step-artifacts/build/dist.tar.zst",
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
            relativePath: "step-artifacts/e2e/screenshots/fail.png",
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
  it("returns 404 for invalid run IDs or non-UUID artifact IDs", async () => {
    await assert.rejects(
      () =>
        downloadRoute.GET({
          params: { id: "not-a-number", artifactId: "01950000-0000-7000-8000-000000000001" },
        }),
      (caught) => /** @type {{ status?: number }} */ (caught)?.status === 404,
    );

    await assert.rejects(
      () =>
        downloadRoute.GET({
          params: { id: "42", artifactId: "not-a-uuid" },
        }),
      (caught) => /** @type {{ status?: number }} */ (caught)?.status === 404,
    );
  });
});
