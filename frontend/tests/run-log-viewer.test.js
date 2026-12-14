import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/runs").streamLabel} */
let streamLabel;
/** @type {import("svelte").Component<any>} */
let runDetailPage;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ streamLabel } = await vite.ssrLoadModule("/src/lib/runs.ts"));
  runDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

const baseRun = {
  id: "42",
  projectId: "1",
  trigger: "push",
  refName: "refs/heads/main",
  headSha: "a1b2c3d4e5f67890abcdef1234567890abcdef12",
  actor: "lorenzo",
  state: "running",
  cancelReason: null,
  createdAt: "2026-12-13T19:05:00.000Z",
  startedAt: "2026-12-13T19:05:02.000Z",
  finishedAt: null,
};

const baseJob = {
  id: "101",
  name: "build-and-test",
  kind: "ci",
  state: "running",
  attempt: 1,
  maxAttempts: 3,
  workerId: "worker-01",
  exitCode: null,
  summary: null,
  leaseExpiresAt: null,
  startedAt: "2026-12-13T19:05:04.000Z",
  finishedAt: null,
};

describe("streamLabel", () => {
  it("returns explicit text badges for stderr and system and null for stdout", () => {
    assert.equal(streamLabel("stderr"), "[stderr]");
    assert.equal(streamLabel("system"), "[system]");
    assert.equal(streamLabel("stdout"), null);
  });
});

describe("run log viewer", () => {
  it("renders a keyboard-focusable region with inset focus ring and aria-label", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #42",
          run: baseRun,
          jobs: [baseJob],
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo" },
        },
        form: null,
      },
    });
    const pre = body.match(/<pre\b[^>]*>/);
    assert.ok(pre, "renders a <pre> log container");
    assert.match(pre[0], /\brole="region"/);
    assert.match(pre[0], /\btabindex="0"/);
    assert.match(pre[0], /\baria-label="log of build-and-test"/);
    assert.match(pre[0], /focus-visible:-outline-offset-2/);
    assert.match(body, /No output yet\./);
    assert.doesNotMatch(body, /\[stderr\]|\[system\]/);
  });

  it("renders queued placeholder text without stream badges", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #42",
          run: { ...baseRun, state: "queued", startedAt: null },
          jobs: [{ ...baseJob, state: "queued", workerId: null, startedAt: null }],
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo" },
        },
        form: null,
      },
    });
    assert.match(body, /Waiting for a worker…/);
    assert.doesNotMatch(body, /\[stderr\]|\[system\]/);
  });

  it("hides decorative live and reconnecting status dots from screen readers", () => {
    const source = readFileSync(
      new URL("../src/routes/runs/[id]/+page.svelte", import.meta.url),
      "utf8",
    );
    const dotSpans = source.match(/<span\b[^>]*>●<\/span>/g) ?? [];
    assert.equal(dotSpans.length, 2, "expected live and reconnecting status dot spans");
    for (const span of dotSpans) {
      assert.match(span, /\baria-hidden="true"/);
    }
  });
});
