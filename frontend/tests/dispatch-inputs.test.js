import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/runs")} */
let runsLib;
/** @type {typeof import("../src/lib/server/ci")} */
let serverCi;
/** @type {typeof import("../src/lib/proto/garimpo/v1/control").DispatchInputType} */
let DispatchInputType;
/** @type {import("svelte").Component<any>} */
let DispatchRunModal;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  runsLib = /** @type {typeof import("../src/lib/runs")} */ (
    await vite.ssrLoadModule("/src/lib/runs.ts")
  );
  serverCi = /** @type {typeof import("../src/lib/server/ci")} */ (
    await vite.ssrLoadModule("/src/lib/server/ci.ts")
  );
  ({ DispatchInputType } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts"));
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

  it("leaves optional choice without default unset and prunes empty unset fields on submit", () => {
    const specs = [
      {
        name: "required_choice",
        inputType: /** @type {const} */ ("choice"),
        description: null,
        defaultValue: null,
        required: true,
        options: ["staging", "production"],
      },
      {
        name: "optional_choice",
        inputType: /** @type {const} */ ("choice"),
        description: null,
        defaultValue: null,
        required: false,
        options: ["fast", "full"],
      },
      {
        name: "optional_number",
        inputType: /** @type {const} */ ("number"),
        description: null,
        defaultValue: null,
        required: false,
        options: [],
      },
      {
        name: "optional_string",
        inputType: /** @type {const} */ ("string"),
        description: null,
        defaultValue: null,
        required: false,
        options: [],
      },
      {
        name: "defaulted_string",
        inputType: /** @type {const} */ ("string"),
        description: null,
        defaultValue: "bench",
        required: false,
        options: [],
      },
      {
        name: "dry_run",
        inputType: /** @type {const} */ ("boolean"),
        description: null,
        defaultValue: "false",
        required: false,
        options: [],
      },
    ];

    assert.deepEqual(runsLib.defaultDispatchInputValues(specs), {
      required_choice: "staging",
      optional_choice: "",
      optional_number: "",
      optional_string: "",
      defaulted_string: "bench",
      dry_run: "false",
    });

    const formData = new FormData();
    formData.set("input:required_choice", "production");
    formData.set("input:optional_choice", "");
    formData.set("input:optional_number", "");
    formData.set("input:optional_string", "");
    formData.set("input:defaulted_string", "");
    formData.set("input:dry_run", "false");

    runsLib.pruneUnsetDispatchInputFormData(formData, specs);

    assert.equal(formData.get("input:required_choice"), "production");
    assert.equal(formData.has("input:optional_choice"), false);
    assert.equal(formData.has("input:optional_number"), false);
    assert.equal(formData.has("input:optional_string"), false);
    assert.equal(formData.get("input:defaulted_string"), "");
    assert.equal(formData.get("input:dry_run"), "false");
  });

  it("resets incompatible values on branch reload and rejects unspecified proto input type", () => {
    const prevSpecs = [
      {
        name: "target",
        inputType: /** @type {const} */ ("choice"),
        description: null,
        defaultValue: "staging",
        required: true,
        options: ["staging", "canary"],
      },
      {
        name: "mode",
        inputType: /** @type {const} */ ("string"),
        description: null,
        defaultValue: null,
        required: false,
        options: [],
      },
    ];
    const nextSpecs = [
      {
        name: "target",
        inputType: /** @type {const} */ ("choice"),
        description: null,
        defaultValue: "staging",
        required: true,
        options: ["staging", "production"],
      },
      {
        name: "mode",
        inputType: /** @type {const} */ ("number"),
        description: null,
        defaultValue: "2",
        required: false,
        options: [],
      },
    ];

    const merged = runsLib.mergeDispatchInputValues(
      prevSpecs,
      { target: "canary", mode: "fast" },
      nextSpecs,
    );
    assert.deepEqual(merged, { target: "staging", mode: "2" });

    assert.throws(() =>
      serverCi.dispatchInputSpecView({
        name: "env",
        inputType: DispatchInputType.UNSPECIFIED,
        required: false,
        options: [],
      }),
    );
    assert.throws(() =>
      serverCi.dispatchInputSpecView({
        name: "",
        inputType: DispatchInputType.STRING,
        required: false,
        options: [],
      }),
    );
  });
});
