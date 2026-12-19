import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/runs")} */
let runsLib;
/** @type {import("svelte").Component<any>} */
let DispatchRunModal;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  runsLib = await vite.ssrLoadModule("/src/lib/runs.ts");
  DispatchRunModal = (await vite.ssrLoadModule("/src/lib/components/DispatchRunModal.svelte"))
    .default;
});

after(async () => {
  await vite.close();
});

describe("dispatch inputs helpers and modal", () => {
  it("formats snake_case input names and computes typed defaults", () => {
    assert.equal(runsLib.formatDispatchInputLabel("environment"), "Environment");
    assert.equal(runsLib.formatDispatchInputLabel("benchmark_filter"), "Benchmark filter");
    assert.equal(runsLib.formatDispatchInputLabel("dry_run"), "Dry run");

    const defaults = runsLib.defaultDispatchInputValues([
      {
        name: "environment",
        inputType: "choice",
        description: "Target deployment environment",
        defaultValue: "staging",
        required: true,
        options: ["staging", "production"],
      },
      {
        name: "benchmark_filter",
        inputType: "string",
        description: "Optional filter",
        defaultValue: null,
        required: false,
        options: [],
      },
      {
        name: "concurrency",
        inputType: "number",
        description: "Worker jobs",
        defaultValue: "4",
        required: false,
        options: [],
      },
      {
        name: "dry_run",
        inputType: "boolean",
        description: "Skip side effects",
        defaultValue: null,
        required: false,
        options: [],
      },
    ]);

    assert.deepEqual(defaults, {
      environment: "staging",
      benchmark_filter: "",
      concurrency: "4",
      dry_run: "false",
    });
  });

  it("renders DispatchRunModal with typed controls for choice, string, number, and boolean", () => {
    const { body } = render(DispatchRunModal, {
      props: {
        open: true,
        project: {
          id: "7",
          slug: "garimpo",
          repository: "lorenzolfm/garimpo",
          defaultBranch: "main",
          dispatchInputs: [
            {
              name: "environment",
              inputType: "choice",
              description: "Target deployment environment",
              defaultValue: "staging",
              required: true,
              options: ["staging", "production"],
            },
            {
              name: "benchmark_filter",
              inputType: "string",
              description: "Optional regex to filter criterion benchmarks",
              defaultValue: null,
              required: false,
              options: [],
            },
            {
              name: "concurrency",
              inputType: "number",
              description: "Parallel worker jobs (1–16)",
              defaultValue: "4",
              required: false,
              options: [],
            },
            {
              name: "dry_run",
              inputType: "boolean",
              description: "Validate and build without deploying or pushing caches",
              defaultValue: "false",
              required: false,
              options: [],
            },
          ],
        },
        initialBranch: "main",
        initialSha: "",
        onSubmitStart: () => true,
        onSubmitEnd: () => {},
        onClose: () => {},
      },
    });

    assert.match(body, /role="dialog"/);
    assert.match(body, /Run garimpo/);
    assert.match(body, /lorenzolfm\/garimpo · Inputs from ci\.toml/);
    assert.match(body, /Dispatch inputs/);
    assert.match(body, /name="input:environment"/);
    assert.match(body, /<option[^>]*value="staging"/);
    assert.match(body, /<option[^>]*value="production"/);
    assert.match(body, /name="input:benchmark_filter"/);
    assert.match(
      body,
      /name="input:concurrency"[^>]*type="number"|type="number"[^>]*name="input:concurrency"/,
    );
    assert.match(body, /name="input:dry_run"/);
    assert.match(body, /type="checkbox"/);
    assert.match(body, /Cancel/);
    assert.match(body, /Run now/);
  });
});
