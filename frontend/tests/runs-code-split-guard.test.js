import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { after, before, describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const SRC_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../src");
const RUNS_DETAIL_PAGE = path.join(SRC_DIR, "routes", "runs", "[id]", "+page.svelte");
const MUTATION_REPORT = path.join(SRC_DIR, "lib", "components", "MutationReport.svelte");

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
 * Finds static value import statements targeting any of the given module specifiers, while
 * allowing `import type` declarations that TypeScript erases at build time.
 *
 * @param {string} content
 * @param {readonly string[]} specifiers
 * @returns {string[]}
 */
function findStaticValueImports(content, specifiers) {
  const escaped = specifiers.map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|");
  const bindings = "(?:[\\w$]+|\\*\\s*as\\s+[\\w$]+|\\{[^}]*\\})";
  const patterns = [
    new RegExp(
      `\\bimport\\s+(?!type\\b)(?:[\\w$]+\\s*,\\s*)?${bindings}\\s*from\\s*["'](${escaped})["']`,
      "g",
    ),
    new RegExp(`\\bimport\\s*["'](${escaped})["']`, "g"),
  ];
  /** @type {string[]} */
  const matches = [];
  for (const pattern of patterns) {
    for (const match of content.matchAll(pattern)) {
      matches.push(match[0]);
    }
  }
  return matches;
}

describe("runs/[id] code-splitting and shard-label guards", () => {
  /** @type {import("vite").ViteDevServer} */
  let vite;
  /** @type {typeof import("../src/lib/shard-label")} */
  let shardLabelLib;
  /** @type {typeof import("../src/lib/schedule")} */
  let scheduleLib;

  before(async () => {
    vite = await createServer({
      logLevel: "error",
      server: { middlewareMode: true, hmr: false },
      appType: "custom",
    });
    shardLabelLib = /** @type {typeof shardLabelLib} */ (
      await vite.ssrLoadModule("/src/lib/shard-label.ts")
    );
    scheduleLib = /** @type {typeof scheduleLib} */ (
      await vite.ssrLoadModule("/src/lib/schedule.ts")
    );
  });

  after(async () => {
    await vite.close();
  });

  it("blocks static value imports of the eight split components in runs/[id]", async () => {
    const content = await readFile(RUNS_DETAIL_PAGE, "utf8");
    const violations = findStaticValueImports(content, SPLIT_COMPONENT_SPECIFIERS);
    assert.deepEqual(
      violations,
      [],
      "Expected no static value imports of split components in runs/[id]/+page.svelte:\n" +
        violations.join("\n"),
    );

    for (const specifier of SPLIT_COMPONENT_SPECIFIERS) {
      assert.ok(
        content.includes(`import("${specifier}")`) || content.includes(`import('${specifier}')`),
        `Expected dynamic import() for ${specifier} in runs/[id]/+page.svelte`,
      );
    }
  });

  it("allows type-only imports while flagging static value imports in helper check", () => {
    const allowed =
      'import type { DispatchRunProject } from "$lib/components/DispatchRunModal.svelte";';
    assert.deepEqual(findStaticValueImports(allowed, SPLIT_COMPONENT_SPECIFIERS), []);

    const blocked = [
      'import MutationReport from "$lib/components/MutationReport.svelte";',
      "import DispatchRunModal, { type DispatchRunProject } from " +
        '"$lib/components/DispatchRunModal.svelte";',
      'import "$lib/components/CargoTimings.svelte";',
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
});
