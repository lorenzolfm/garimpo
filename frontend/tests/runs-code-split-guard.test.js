import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { after, before, describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const SRC_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../src");
const RUNS_DETAIL_PAGE = path.join(SRC_DIR, "routes", "runs", "[id]", "+page.svelte");
const RUNS_DETAIL_LOAD = path.join(SRC_DIR, "routes", "runs", "[id]", "+page.ts");
const RUN_SUMMARY_PANEL = path.join(SRC_DIR, "lib", "components", "RunSummaryPanel.svelte");
const RUNS_SSR_VIEWERS = path.join(SRC_DIR, "lib", "runs-ssr-viewers.ts");
const MUTATION_REPORT = path.join(SRC_DIR, "lib", "components", "MutationReport.svelte");

const MATCHES_PER_FILE_MAX = 64;

const SPLIT_COMPONENT_SPECIFIERS = [
  "$lib/components/CargoTimings.svelte",
  "$lib/components/DispatchRunModal.svelte",
  "$lib/components/TestReport.svelte",
  "$lib/components/TestTimings.svelte",
  "$lib/components/MutationReport.svelte",
  "$lib/components/performance/CreateInsightDrawer.svelte",
  "$lib/components/FuzzJobSummaryCard.svelte",
  "$lib/components/MarkdownSummary.svelte",
];

/**
 * Finds static value import or re-export statements targeting any of the given module specifiers,
 * while allowing `import type` and `export type` declarations that TypeScript erases at build time.
 *
 * @param {string} content
 * @param {readonly string[]} specifiers
 * @returns {string[]}
 */
function findStaticValueImports(content, specifiers) {
  assert.equal(typeof content, "string", "content must be a string");
  assert.ok(specifiers.length > 0, "specifiers must be non-empty");

  const escaped = specifiers.map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|");
  const importBindings = "(?:[\\w$]+|\\*\\s*as\\s+[\\w$]+|\\{[^}]*\\})";
  const exportBindings = "(?:\\*(?:\\s*as\\s+[\\w$]+)?|\\{[^}]*\\})";
  const patterns = [
    new RegExp(
      `\\bimport\\s+(?!type\\b)(?:[\\w$]+\\s*,\\s*)?${importBindings}` +
        `\\s*from\\s*["'](${escaped})["']`,
      "g",
    ),
    new RegExp(`\\bimport\\s*["'](${escaped})["']`, "g"),
    new RegExp(`\\bexport\\s+(?!type\\b)${exportBindings}\\s*from\\s*["'](${escaped})["']`, "g"),
  ];
  /** @type {string[]} */
  const matches = [];
  for (const pattern of patterns) {
    for (const match of content.matchAll(pattern)) {
      assert.ok(
        matches.length < MATCHES_PER_FILE_MAX,
        `static import match count exceeded MATCHES_PER_FILE_MAX (${MATCHES_PER_FILE_MAX})`,
      );
      matches.push(match[0]);
    }
  }
  return matches;
}

/**
 * @template T
 */
function createDeferred() {
  /** @type {((value: T) => void) | undefined} */
  let resolve;
  /** @type {((reason?: unknown) => void) | undefined} */
  let reject;
  /** @type {Promise<T>} */
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  assert.ok(resolve !== undefined, "Promise executor must initialize resolve");
  assert.ok(reject !== undefined, "Promise executor must initialize reject");
  return { promise, resolve, reject };
}

/**
 * @param {Partial<import("../src/lib/runs").JobView> & {
 *   id: string;
 *   name: string;
 *   state: string;
 * }} overrides
 */
function makeJob(overrides) {
  return {
    kind: "step",
    attempt: 1,
    maxAttempts: 1,
    workerId: "1",
    exitCode: 0,
    summary: null,
    leaseExpiresAt: null,
    createdAt: "2026-12-28T00:00:00.000Z",
    updatedAt: null,
    dependsOn: [],
    startedAt: "2026-12-28T00:00:01.000Z",
    finishedAt: "2026-12-28T00:00:10.000Z",
    ...overrides,
  };
}

describe("runs/[id] code-splitting, lazy loader, and shard-label guards", () => {
  /** @type {import("vite").ViteDevServer | undefined} */
  let vite;
  /** @type {typeof import("../src/lib/shard-label")} */
  let shardLabelLib;
  /** @type {typeof import("../src/lib/schedule")} */
  let scheduleLib;
  /** @type {typeof import("../src/lib/lazy-component")} */
  let lazyComponentLib;
  /** @type {typeof import("../src/routes/runs/[id]/+page")} */
  let runDetailLoadModule;

  before(async () => {
    vite = await createServer({
      logLevel: "error",
      server: { middlewareMode: true, hmr: false, ws: false },
      appType: "custom",
    });
    shardLabelLib = /** @type {typeof shardLabelLib} */ (
      await vite.ssrLoadModule("/src/lib/shard-label.ts")
    );
    scheduleLib = /** @type {typeof scheduleLib} */ (
      await vite.ssrLoadModule("/src/lib/schedule.ts")
    );
    lazyComponentLib = /** @type {typeof lazyComponentLib} */ (
      await vite.ssrLoadModule("/src/lib/lazy-component.ts")
    );
    runDetailLoadModule = /** @type {typeof runDetailLoadModule} */ (
      await vite.ssrLoadModule("/src/routes/runs/[id]/+page.ts")
    );
  });

  after(async () => {
    if (vite !== undefined) {
      await vite.close();
    }
  });

  it("blocks static value imports of split components across /runs/[id] entry files", async () => {
    const pageContent = await readFile(RUNS_DETAIL_PAGE, "utf8");
    const pageViolations = findStaticValueImports(pageContent, SPLIT_COMPONENT_SPECIFIERS);
    assert.deepEqual(
      pageViolations,
      [],
      "Expected no static value imports of split components in runs/[id]/+page.svelte:\n" +
        pageViolations.join("\n"),
    );
    assert.doesNotMatch(
      pageContent,
      /\bbg-surface-card\b/,
      "runs/[id]/+page.svelte must use the real surface-card utility, not bg-surface-card",
    );

    for (const specifier of SPLIT_COMPONENT_SPECIFIERS) {
      assert.ok(
        pageContent.includes(`import("${specifier}")`) ||
          pageContent.includes(`import('${specifier}')`),
        `Expected dynamic import() for ${specifier} in runs/[id]/+page.svelte`,
      );
    }

    const loadContent = await readFile(RUNS_DETAIL_LOAD, "utf8");
    assert.deepEqual(
      findStaticValueImports(loadContent, SPLIT_COMPONENT_SPECIFIERS),
      [],
      "runs/[id]/+page.ts must only dynamically import optional viewers",
    );

    const summaryPanelContent = await readFile(RUN_SUMMARY_PANEL, "utf8");
    assert.deepEqual(
      findStaticValueImports(summaryPanelContent, SPLIT_COMPONENT_SPECIFIERS),
      [],
      "RunSummaryPanel.svelte must not statically import MarkdownSummary or split components",
    );

    const ssrViewersContent = await readFile(RUNS_SSR_VIEWERS, "utf8");
    assert.deepEqual(
      findStaticValueImports(ssrViewersContent, SPLIT_COMPONENT_SPECIFIERS),
      [],
      "runs-ssr-viewers.ts must not statically import split components",
    );
    assert.match(
      ssrViewersContent,
      /import\.meta\.env\.SSR/,
      "runs-ssr-viewers.ts must guard SSR preloads behind import.meta.env.SSR",
    );
  });

  it("allows type-only imports while flagging static value imports and re-exports", () => {
    const allowed = [
      'import type { DispatchRunProject } from "$lib/components/DispatchRunModal.svelte";',
      'export type { DispatchRunProject } from "$lib/components/DispatchRunModal.svelte";',
    ];
    for (const sample of allowed) {
      assert.deepEqual(findStaticValueImports(sample, SPLIT_COMPONENT_SPECIFIERS), [], sample);
    }

    const blocked = [
      'import MutationReport from "$lib/components/MutationReport.svelte";',
      "import DispatchRunModal, { type DispatchRunProject } from " +
        '"$lib/components/DispatchRunModal.svelte";',
      'import "$lib/components/CargoTimings.svelte";',
      'export { default as MutationReport } from "$lib/components/MutationReport.svelte";',
      'export * from "$lib/components/MarkdownSummary.svelte";',
    ];
    for (const sample of blocked) {
      assert.equal(findStaticValueImports(sample, SPLIT_COMPONENT_SPECIFIERS).length, 1, sample);
    }
  });

  it("prevents MutationReport.svelte from importing $lib/schedule", async () => {
    const content = await readFile(MUTATION_REPORT, "utf8");
    assert.doesNotMatch(
      content,
      /from\s+["']\$lib\/schedule["']|import\s*\(\s*["']\$lib\/schedule["']\s*\)/,
      "MutationReport.svelte must import formatShardLabel from $lib/shard-label, not $lib/schedule",
    );
    assert.match(
      content,
      /import\s+\{[^}]*\bformatShardLabel\b[^}]*\}\s+from\s+["']\$lib\/shard-label["']/,
    );
  });

  it("keeps shard-label exports and schedule.ts re-exports identical", () => {
    assert.equal(scheduleLib.MUTATION_SHARD_COUNT_MIN, shardLabelLib.MUTATION_SHARD_COUNT_MIN);
    assert.equal(scheduleLib.MUTATION_SHARD_COUNT_MAX, shardLabelLib.MUTATION_SHARD_COUNT_MAX);
    assert.equal(scheduleLib.isValidMutationShardCount, shardLabelLib.isValidMutationShardCount);
    assert.equal(scheduleLib.formatShardLabel, shardLabelLib.formatShardLabel);

    assert.equal(shardLabelLib.isValidMutationShardCount(1), true);
    assert.equal(shardLabelLib.isValidMutationShardCount(31), true);
    assert.equal(shardLabelLib.isValidMutationShardCount(0), false);
    assert.equal(shardLabelLib.isValidMutationShardCount(32), false);
    assert.equal(shardLabelLib.formatShardLabel(2, 7), "shard 2/7");
    assert.equal(shardLabelLib.formatShardLabel(7, 7), null);
    assert.equal(shardLabelLib.formatShardLabel(null, 7), null);
  });

  it("transitions lazy loader through idle, loading, failed, retry, and loaded", async () => {
    const FakeComponent = () => null;
    /** @type {string[]} */
    const states = [];
    /** @type {Array<{ label: string; error: unknown }>} */
    const errors = [];
    let attempt = 0;

    /** @type {ReturnType<typeof createDeferred<{ default: typeof FakeComponent }>>[]} */
    const deferreds = [createDeferred(), createDeferred()];
    const controller = lazyComponentLib.createLazyComponentController({
      label: "test viewer",
      load: () => {
        const next = deferreds[attempt];
        attempt += 1;
        return next.promise;
      },
      onStateChange: (next) => {
        states.push(next.kind);
      },
      onError: (label, error) => {
        errors.push({ label, error });
      },
    });

    assert.equal(controller.getState().kind, "idle");
    controller.ensure();
    controller.ensure();
    assert.equal(attempt, 1);
    assert.equal(controller.getState().kind, "loading");

    const boom = new Error("chunk 503");
    deferreds[0].reject(boom);
    await new Promise((resolve) => setTimeout(resolve, 0));

    assert.equal(controller.getState().kind, "failed");
    assert.equal(errors.length, 1);
    assert.equal(errors[0].label, "test viewer");
    assert.equal(errors[0].error, boom);

    controller.ensure();
    assert.equal(attempt, 1, "ensure() must not auto-retry a failed loader");

    controller.retry();
    assert.equal(attempt, 2);
    assert.equal(controller.getState().kind, "loading");

    deferreds[1].resolve({ default: FakeComponent });
    await new Promise((resolve) => setTimeout(resolve, 0));

    const loadedState = controller.getState();
    assert.equal(loadedState.kind, "loaded");
    if (loadedState.kind === "loaded") {
      assert.equal(loadedState.component, FakeComponent);
    }
    assert.deepEqual(states, ["loading", "failed", "loading", "loaded"]);

    controller.resetFailed();
    assert.equal(controller.getState().kind, "loaded", "resetFailed() must preserve loaded state");
    controller.dispose();
  });

  it("rejects invalid default exports and supports resetFailed, seed, and dispose", async () => {
    /** @type {unknown[]} */
    const errors = [];
    const invalidController = lazyComponentLib.createLazyComponentController({
      label: "broken module",
      load: () => Promise.resolve(/** @type {any} */ ({ default: undefined })),
      onStateChange: () => {},
      onError: (_label, error) => {
        errors.push(error);
      },
    });

    invalidController.ensure();
    await new Promise((resolve) => setTimeout(resolve, 0));
    assert.equal(invalidController.getState().kind, "failed");
    assert.equal(errors.length, 1);

    invalidController.resetFailed();
    assert.equal(invalidController.getState().kind, "idle");

    const SeededComponent = () => null;
    invalidController.seed(SeededComponent);
    const seeded = invalidController.getState();
    assert.equal(seeded.kind, "loaded");
    if (seeded.kind === "loaded") {
      assert.equal(seeded.component, SeededComponent);
    }

    const lateDeferred = createDeferred();
    /** @type {string[]} */
    const disposedStates = [];
    const disposedController = lazyComponentLib.createLazyComponentController({
      label: "disposed viewer",
      load: () => lateDeferred.promise,
      onStateChange: (next) => {
        disposedStates.push(next.kind);
      },
      onError: () => {},
    });
    disposedController.ensure();
    disposedController.dispose();
    lateDeferred.resolve({ default: SeededComponent });
    await new Promise((resolve) => setTimeout(resolve, 0));
    assert.deepEqual(disposedStates, ["loading"]);
    assert.equal(disposedController.getState().kind, "loading");

    assert.throws(
      () =>
        lazyComponentLib.createLazyComponentController({
          label: "   ",
          load: () => Promise.resolve({ default: SeededComponent }),
          onStateChange: () => {},
        }),
      /Invariant violation/,
    );
  });

  it("preloads only viewers needed for the initial /runs/[id] view in +page.ts", async () => {
    const plainResult = await runDetailLoadModule.load(
      /** @type {any} */ ({
        data: {
          initialJobId: null,
          jobs: [makeJob({ id: "1", name: "clippy", state: "succeeded" })],
          annotations: [],
          mutations: [],
          fuzzSummaries: {},
        },
      }),
    );
    assert.ok(plainResult && "preloadedViewers" in plainResult);
    assert.deepEqual(plainResult.preloadedViewers, {
      fuzzJobSummary: null,
      markdownSummary: null,
      mutationReport: null,
    });

    const mutationResult = await runDetailLoadModule.load(
      /** @type {any} */ ({
        data: {
          initialJobId: "2",
          jobs: [makeJob({ id: "2", name: "mutants", state: "failed", summary: "## Summary" })],
          annotations: [],
          mutations: [{ jobId: "2" }],
          fuzzSummaries: { 2: { jobId: "2" } },
        },
      }),
    );
    assert.ok(mutationResult && "preloadedViewers" in mutationResult);
    assert.equal(typeof mutationResult.preloadedViewers.markdownSummary, "function");
    assert.equal(typeof mutationResult.preloadedViewers.mutationReport, "function");
    assert.equal(typeof mutationResult.preloadedViewers.fuzzJobSummary, "function");
  });
});
