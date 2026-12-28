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
/** @type {import("svelte").Component<any>} */
let projectLayout;
/** @type {import("svelte").Component<any>} */
let runDetailPage;
/** @type {typeof import("svelte").createRawSnippet} */
let createRawSnippet;
/** @type {typeof import("../src/lib/server/dispatch")} */
let serverDispatch;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ createRawSnippet } = await vite.ssrLoadModule("svelte"));
  runsLib = /** @type {typeof import("../src/lib/runs")} */ (
    await vite.ssrLoadModule("/src/lib/runs.ts")
  );
  serverCi = /** @type {typeof import("../src/lib/server/ci")} */ (
    await vite.ssrLoadModule("/src/lib/server/ci.ts")
  );
  serverDispatch = /** @type {typeof import("../src/lib/server/dispatch")} */ (
    await vite.ssrLoadModule("/src/lib/server/dispatch.ts")
  );
  ({ DispatchInputType } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts"));
  DispatchRunModal = (await vite.ssrLoadModule("/src/lib/components/DispatchRunModal.svelte"))
    .default;
  projectLayout = (await vite.ssrLoadModule("/src/routes/projects/[slug]/+layout.svelte")).default;
  runDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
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
    assert.match(body, /action="\?\/run"/);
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
    assert.match(body, /max-h-\[calc\(100dvh-2rem\)\]/);
    assert.match(body, /min-h-0 flex-1 space-y-5 overflow-y-auto/);
    const busyFieldset = /<fieldset[^>]*aria-busy="false"[^>]*>[\s\S]*<\/fieldset>/.exec(body);
    assert.ok(busyFieldset, "expected the dispatch inputs fieldset");
    assert.match(busyFieldset[0], /name="input:environment"/);
    assert.doesNotMatch(busyFieldset[0], /aria-live=/, "a busy subtree can mute its live region");
    assert.match(body, /\*<\/span>\s*Required/);
    assert.match(
      body,
      /Branch(?:<!--[^>]*-->|\s)*<span aria-hidden="true" class="text-fg-primary">\*<\/span>/,
    );
    assert.doesNotMatch(body, /\bw-28\b/);
    assert.doesNotMatch(body, /<button[^>]*type="submit"[^>]*\sdisabled=""/);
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

  it("accepts a submission only for the branch whose inputs are loaded", () => {
    assert.equal(runsLib.isDispatchBranchSynced("main", "main"), true);
    assert.equal(runsLib.isDispatchBranchSynced("  main  ", "main"), true);
    assert.equal(runsLib.isDispatchBranchSynced("feat/new", "main"), false);
    assert.equal(runsLib.isDispatchBranchSynced("main", null), false);
    assert.equal(runsLib.isDispatchBranchSynced("   ", "main"), false);

    assert.equal(runsLib.branchFromRefName("refs/heads/feat/release"), "feat/release");
    assert.equal(runsLib.branchFromRefName("refs/pull/42/head"), null);
    assert.equal(runsLib.branchFromRefName("refs/tags/v1.0.0"), null);
    assert.equal(runsLib.branchFromRefName("refs/heads/"), null);
  });

  it("describes a failed or unexpected dispatch result", () => {
    const location = "/projects";
    const status = 500;
    const fallback = "The run could not be started. Please try again.";
    /** @param {Record<string, unknown> | undefined} data */
    const failure = (data) =>
      runsLib.dispatchFailureMessage({ type: "failure", status, data, location });
    assert.equal(failure({ problem: "Queue full." }), "Queue full.");
    assert.equal(failure({ problem: " " }), fallback);
    assert.equal(failure({ problem: 7 }), fallback);
    assert.equal(failure(undefined), fallback);

    /** @param {Omit<App.Error, "status">} error */
    const unexpected = (error) =>
      runsLib.dispatchFailureMessage({ type: "error", error: { status, ...error } });
    const message = "An unexpected error occurred.";
    const errorId = /** @type {import("../src/lib/error-id").ErrorId} */ ("0123456789abcdef");
    assert.equal(unexpected({ message }), message);
    assert.equal(unexpected({ message, errorId }), `${message} Error reference: ${errorId}`);
    assert.equal(unexpected({ message: "" }), fallback);
  });

  it("links live status and field helper descriptions via aria-live and aria-describedby", () => {
    const specs = [
      {
        name: "environment",
        inputType: /** @type {const} */ ("choice"),
        description: "Deployment cluster used for integration checks.",
        defaultValue: "staging",
        required: true,
        options: ["staging", "production"],
      },
      {
        name: "max_parallelism",
        inputType: /** @type {const} */ ("number"),
        description: "Worker concurrency cap for this manual run.",
        defaultValue: "8",
        required: false,
        options: [],
      },
      {
        name: "benchmark_filter",
        inputType: /** @type {const} */ ("string"),
        description: "Optional regex for benchmark targets.",
        defaultValue: null,
        required: false,
        options: [],
      },
      {
        name: "notes",
        inputType: /** @type {const} */ ("string"),
        description: null,
        defaultValue: null,
        required: false,
        options: [],
      },
    ];

    const { body } = render(DispatchRunModal, {
      props: {
        open: true,
        project: {
          id: "7",
          slug: "garimpo",
          repository: "lorenzolfm/garimpo",
          defaultBranch: "main",
          dispatchInputs: specs,
        },
        initialBranch: "main",
        initialSha: "",
        onSubmitStart: () => true,
        onSubmitEnd: () => {},
        onClose: () => {},
      },
    });

    assert.match(body, /role="status"[^>]*aria-live="polite"|aria-live="polite"[^>]*role="status"/);
    assert.match(body, /Synced for main/);
    const syncedSubmit = /<button\b[^>]*type="submit"[^>]*>/.exec(body);
    assert.ok(syncedSubmit, "expected submit button");
    assert.doesNotMatch(syncedSubmit[0], /\sdisabled(?:=|\s|>)/);

    for (const [fieldName, expectedText] of [
      ["environment", "Deployment cluster used for integration checks."],
      ["max_parallelism", "Worker concurrency cap for this manual run."],
      ["benchmark_filter", "Optional regex for benchmark targets."],
    ]) {
      const controlPattern = new RegExp(
        `<(?:select|input)\\b[^>]*name="input:${fieldName}"[^>]*aria-describedby="([^"]+)"|` +
          `<(?:select|input)\\b[^>]*aria-describedby="([^"]+)"[^>]*name="input:${fieldName}"`,
      );
      const match = controlPattern.exec(body);
      assert.ok(match, `expected aria-describedby on input:${fieldName}`);
      const descId = match[1] ?? match[2];
      assert.ok(descId && descId.length > 0);
      assert.match(body, new RegExp(`<p\\b[^>]*id="${descId}"[^>]*>${expectedText}</p>`));
    }

    const notesControl = /<input\b[^>]*name="input:notes"[^>]*>/.exec(body);
    assert.ok(notesControl, "expected notes input");
    assert.doesNotMatch(notesControl[0], /aria-describedby=/);

    const unsynced = render(DispatchRunModal, {
      props: {
        open: true,
        project: {
          id: "7",
          slug: "garimpo",
          repository: "lorenzolfm/garimpo",
          defaultBranch: "main",
          dispatchInputs: [],
        },
        initialBranch: "feat/release-pipeline",
        initialSha: "",
        onSubmitStart: () => true,
        onSubmitEnd: () => {},
        onClose: () => {},
      },
    });
    const unsyncedSubmit = /<button\b[^>]*type="submit"[^>]*>/.exec(unsynced.body);
    assert.ok(unsyncedSubmit, "expected unsynced submit button");
    assert.match(unsyncedSubmit[0], /\sdisabled(?:=|\s|>)/);
    assert.doesNotMatch(unsynced.body, /No dispatch inputs declared/);
  });

  it("does not claim to be synced when the default branch inputs could not be loaded", () => {
    const { body } = render(DispatchRunModal, {
      props: {
        open: true,
        project: {
          id: "7",
          slug: "garimpo",
          repository: "lorenzolfm/garimpo",
          defaultBranch: "main",
          dispatchInputs: null,
        },
        initialBranch: "main",
        initialSha: "",
        initialProblem: "Missing required input: environment",
        onSubmitStart: () => true,
        onSubmitEnd: () => {},
        onClose: () => {},
      },
    });
    assert.match(body, /Missing required input: environment/);
    assert.doesNotMatch(body, /Synced for/);
    assert.doesNotMatch(body, /No dispatch inputs declared/);
    const submit = /<button\b[^>]*type="submit"[^>]*>/.exec(body);
    assert.ok(submit, "expected submit button");
    assert.match(submit[0], /\sdisabled(?:=|\s|>)/);
  });

  it("renders SHA format guidance, 44px action buttons, and error banner markup", () => {
    /** @param {string} value */
    const escapeRegExp = (value) => value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

    /**
     * @param {string} openingTag
     * @param {string} label
     * @returns {Set<string>}
     */
    const extractTagClasses = (openingTag, label) => {
      assert.ok(
        openingTag.startsWith("<") && openingTag.endsWith(">"),
        `${label}: expected a single HTML opening tag`,
      );
      const classMatch = openingTag.match(/\bclass="([^"]*)"/);
      assert.ok(classMatch !== null, `${label}: missing class attribute`);
      const tokens = new Set(classMatch[1].trim().split(/\s+/).filter(Boolean));
      assert.ok(tokens.size > 0, `${label}: expected at least one CSS class token`);
      return tokens;
    };

    /**
     * @param {Set<string>} tokens
     * @param {readonly string[]} expectedClasses
     * @param {string} label
     */
    const assertHasClasses = (tokens, expectedClasses, label) => {
      for (const className of expectedClasses) {
        assert.ok(
          tokens.has(className),
          `${label}: missing exact class "${className}" in [${[...tokens].join(" ")}]`,
        );
      }
    };

    /**
     * @param {Set<string>} tokens
     * @param {readonly string[]} forbiddenClasses
     * @param {string} label
     */
    const assertLacksClasses = (tokens, forbiddenClasses, label) => {
      for (const className of forbiddenClasses) {
        assert.ok(
          !tokens.has(className),
          `${label}: unexpected class "${className}" in [${[...tokens].join(" ")}]`,
        );
      }
    };

    const project = {
      id: "7",
      slug: "garimpo",
      repository: "lorenzolfm/garimpo",
      defaultBranch: "main",
      dispatchInputs: [],
    };
    const { body } = render(DispatchRunModal, {
      props: {
        open: true,
        project,
        initialBranch: "main",
        initialSha: "22aa6a2",
        initialProblem: "Dispatch failed: invalid commit SHA.",
        onSubmitStart: () => true,
        onSubmitEnd: () => {},
        onClose: () => {},
      },
    });

    const shaInput = /<input\b[^>]*name="sha"[^>]*>/.exec(body);
    assert.ok(shaInput, "expected Commit SHA input");
    assert.match(shaInput[0], /pattern="\[0-9a-fA-F\]\{40\}"/);
    assert.match(shaInput[0], /title="[^"]*40-character hexadecimal[^"]*"/);
    const shaDescribedBy = /aria-describedby="([^"]+)"/.exec(shaInput[0]);
    assert.ok(shaDescribedBy, "expected aria-describedby on Commit SHA input");
    const shaHintPattern = new RegExp(
      `<p\\b[^>]*id="${escapeRegExp(shaDescribedBy[1])}"[^>]*>` +
        `\\s*Full 40-char hex SHA, or leave blank\\.\\s*</p>`,
    );
    assert.match(body, shaHintPattern);

    const closeBtn = /<button\b[^>]*aria-label="Close modal"[^>]*>/.exec(body);
    assert.ok(closeBtn, "expected Close modal button");
    assert.match(closeBtn[0], /\btype="button"/);
    assertHasClasses(
      extractTagClasses(closeBtn[0], "Close modal button"),
      ["min-h-11", "min-w-11", "px-4", "py-2.5", "text-sm"],
      "Close modal button",
    );

    const cancelPattern = new RegExp(
      `(<button\\b[^>]*type="button"[^>]*>)(?:<!--[\\s\\S]*?-->|\\s)*Cancel` +
        `(?:<!--[\\s\\S]*?-->|\\s)*</button>`,
    );
    const cancelBtn = cancelPattern.exec(body);
    assert.ok(cancelBtn, "expected Cancel button");
    const cancelClasses = extractTagClasses(cancelBtn[1], "Cancel button");
    assertHasClasses(cancelClasses, ["min-h-11", "px-4", "py-2.5", "text-sm"], "Cancel button");
    assertLacksClasses(cancelClasses, ["py-1.5", "text-xs"], "Cancel button");

    const submitBtn = /<button\b[^>]*type="submit"[^>]*>/.exec(body);
    assert.ok(submitBtn, "expected Run now submit button");
    const submitClasses = extractTagClasses(submitBtn[0], "Run now submit button");
    assertHasClasses(
      submitClasses,
      ["min-h-11", "px-4", "py-2.5", "text-sm"],
      "Run now submit button",
    );
    assertLacksClasses(submitClasses, ["py-1.5", "text-xs"], "Run now submit button");

    const alertPattern = new RegExp(
      `<div\\b[^>]*role="alert"[^>]*>(?:<!--[\\s\\S]*?-->|\\s)*` +
        `Dispatch failed: invalid commit SHA\\.` +
        `(?:<!--[\\s\\S]*?-->|\\s)*</div>`,
    );
    assert.match(body, alertPattern);

    for (const emptyProblem of [null, "", "   "]) {
      const { body: cleanBody } = render(DispatchRunModal, {
        props: {
          open: true,
          project,
          initialBranch: "main",
          initialSha: "",
          initialProblem: emptyProblem,
          onSubmitStart: () => true,
          onSubmitEnd: () => {},
          onClose: () => {},
        },
      });
      assert.doesNotMatch(cleanBody, /role="alert"/);
    }
  });

  it("parses dispatch inputs fetch responses and normalizes load error messages", () => {
    const fallback = runsLib.DISPATCH_INPUTS_LOAD_FALLBACK;
    assert.equal(
      runsLib.dispatchInputsLoadErrorMessage({ problem: "  Branch not found.  " }),
      "Branch not found.",
    );
    assert.equal(
      runsLib.dispatchInputsLoadErrorMessage({ problem: "   ", error: "Upstream unavailable" }),
      "Upstream unavailable",
    );
    assert.equal(runsLib.dispatchInputsLoadErrorMessage({ problem: "", error: " " }), fallback);
    assert.equal(runsLib.dispatchInputsLoadErrorMessage({ problem: 42 }), fallback);
    assert.equal(runsLib.dispatchInputsLoadErrorMessage(null), fallback);
    assert.equal(runsLib.dispatchInputsLoadErrorMessage("oops"), fallback);

    const sampleInput = {
      name: "environment",
      inputType: /** @type {const} */ ("string"),
      description: null,
      defaultValue: null,
      required: false,
      options: [],
    };
    assert.deepEqual(runsLib.parseDispatchInputsResponse(true, { inputs: [sampleInput] }), {
      ok: true,
      inputs: [sampleInput],
    });
    assert.deepEqual(runsLib.parseDispatchInputsResponse(true, { inputs: [] }), {
      ok: true,
      inputs: [],
    });
    assert.deepEqual(runsLib.parseDispatchInputsResponse(true, { inputs: "invalid" }), {
      ok: false,
      message: fallback,
    });
    assert.deepEqual(runsLib.parseDispatchInputsResponse(true, null), {
      ok: false,
      message: fallback,
    });
    assert.deepEqual(runsLib.parseDispatchInputsResponse(false, { problem: "Bad branch" }), {
      ok: false,
      message: "Bad branch",
    });
    assert.deepEqual(runsLib.parseDispatchInputsResponse(false, { problem: "" }), {
      ok: false,
      message: fallback,
    });
  });

  it("wires dispatch controls into project and run routes with shared server actions", async () => {
    const emptyChild = createRawSnippet(() => ({ render: () => "<div>overview</div>" }));
    const context = new Map([["__request__", { page: { route: { id: "/projects/[slug]" } } }]]);
    const { body: layoutBody } = render(projectLayout, {
      context,
      props: {
        data: {
          project: {
            id: "7",
            publicId: "prj_01",
            slug: "garimpo",
            repository: "lorenzolfm/garimpo",
            defaultBranch: "main",
            visibility: "private",
            enabled: true,
            appVisible: true,
            mode: "gate",
            configSyncError: null,
            configSyncErrorAt: null,
          },
          fuzzTargetCount: 1,
          unacknowledgedCrashCount: 0,
        },
        children: emptyChild,
      },
    });
    assert.match(layoutBody, /<button\b[^>]*type="button"[^>]*>[\s\S]*?Run now[\s\S]*?<\/button>/);

    /** @param {string} refName */
    const renderRun = (refName) =>
      render(runDetailPage, {
        props: {
          data: {
            initialJobId: null,
            mutations: [],
            stepArtifacts: [],
            mcpActions: [],
            pageTitle: "Run #42",
            run: {
              id: "42",
              projectId: "7",
              trigger: "manual",
              priority: "normal",
              priorityReason: "default",
              refName,
              headSha: "0123456789abcdef0123456789abcdef01234567",
              actor: "lorenzo",
              state: "succeeded",
              cancelReason: null,
              supersededByRunId: null,
              createdAt: "2026-01-01T00:00:00Z",
              startedAt: "2026-01-01T00:00:05Z",
              finishedAt: "2026-01-01T00:01:00Z",
              inputs: { environment: "staging", dry_run: "true" },
            },
            jobs: [],
            annotations: [],
            workerNames: {},
            fuzzSummaries: {},
            project: {
              id: "7",
              slug: "garimpo",
              repository: "lorenzolfm/garimpo",
              defaultBranch: "main",
              enabled: true,
              mode: "gate",
            },
          },
          form: null,
        },
      });
    const { body: runBody } = renderRun("refs/heads/feat/release-pipeline");
    assert.match(
      runBody,
      /<button\b[^>]*type="button"[^>]*>[\s\S]*?Edit and re-dispatch[\s\S]*?<\/button>/,
    );
    for (const refName of ["refs/pull/42/head", "refs/tags/v1.0.0"]) {
      assert.doesNotMatch(renderRun(refName).body, /Edit and re-dispatch/);
    }

    const formData = new FormData();
    formData.set("projectId", "7");
    formData.set("branch", "feat/release-pipeline");
    formData.set("input:environment", "staging");
    formData.set("input:dry_run", "true");
    formData.set("input:", "ignored");
    assert.deepEqual(serverDispatch.collectDispatchInputs(formData), {
      environment: "staging",
      dry_run: "true",
    });

    const projectsActions = (await vite.ssrLoadModule("/src/routes/projects/+page.server.ts"))
      .actions;
    const projectDetailActions = (
      await vite.ssrLoadModule("/src/routes/projects/[slug]/+page.server.ts")
    ).actions;
    const runDetailActions = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.server.ts"))
      .actions;

    const authLocals = {
      session: {
        token: "test-session-token",
        userId: 1n,
        email: "admin@example.com",
        passwordMustChange: false,
        expiresAt: new Date("2027-01-01T00:00:00Z"),
        permissions: [],
      },
    };
    for (const actions of [projectsActions, projectDetailActions, runDetailActions]) {
      assert.equal(typeof actions.run, "function");
      const badForm = new FormData();
      badForm.set("projectId", "not-a-number");
      badForm.set("branch", "main");
      const req = new Request("http://localhost/projects?/run", { method: "POST", body: badForm });
      const res = await actions.run({ locals: authLocals, request: req });
      assert.equal(res.status, 400);
      assert.equal(res.data.action, "run");
      assert.match(res.data.problem, /Choose a project/);
    }
  });
});
