import assert from "node:assert/strict";
import { readdir, readFile } from "node:fs/promises";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

const SRC_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../src");
const GENERATED_PROTO_DIR = path.join(SRC_DIR, "lib", "proto");

const SCANNED_EXTENSIONS = new Set([".svelte", ".ts", ".html"]);

const DIRS_MAX = 256;
const ENTRIES_PER_DIR_MAX = 512;
const FILES_MAX = 1024;
const LINES_PER_FILE_MAX = 10_000;
const VIOLATIONS_PER_LINE_MAX = 64;

const LOW_CONTRAST_ZINC_PATTERN = new RegExp(
  "(?:^|[\\s\"'`{:!])(" +
    "text-zinc-(?:500|600|700|800|900)|" +
    "placeholder(?::text)?-zinc-(?:500|600|700|800|900|950)" +
    ")(?![\\w-])",
  "g",
);

/**
 * @param {string} rootDir
 * @returns {Promise<string[]>}
 */
async function listSourceFiles(rootDir) {
  assert.ok(path.isAbsolute(rootDir), `expected absolute rootDir, got: ${rootDir}`);

  /** @type {string[]} */
  const pendingDirs = [rootDir];
  /** @type {string[]} */
  const files = [];
  let visitedDirsCount = 0;

  while (pendingDirs.length > 0) {
    assert.ok(visitedDirsCount < DIRS_MAX, `directory walk exceeded DIRS_MAX (${DIRS_MAX})`);
    const currentDir = pendingDirs.pop();
    assert.ok(currentDir !== undefined, "pendingDirs stack pop must yield a directory path");
    visitedDirsCount += 1;

    const entries = await readdir(currentDir, { withFileTypes: true });
    assert.ok(
      entries.length <= ENTRIES_PER_DIR_MAX,
      `${currentDir} has ${entries.length} entries, exceeding ${ENTRIES_PER_DIR_MAX}`,
    );

    for (const entry of entries) {
      if (entry.isSymbolicLink()) {
        continue;
      }
      const fullPath = path.join(currentDir, entry.name);
      if (entry.isDirectory()) {
        if (fullPath === GENERATED_PROTO_DIR) {
          continue;
        }
        assert.ok(
          pendingDirs.length < DIRS_MAX,
          `pending directory queue exceeded DIRS_MAX (${DIRS_MAX})`,
        );
        pendingDirs.push(fullPath);
      } else if (entry.isFile() && SCANNED_EXTENSIONS.has(path.extname(entry.name))) {
        assert.ok(files.length < FILES_MAX, `source file count exceeded FILES_MAX (${FILES_MAX})`);
        files.push(fullPath);
      }
    }
  }

  assert.ok(files.length > 0, `expected scanned source files under ${rootDir}`);
  return files.sort();
}

/**
 * @param {string} relativePath
 * @param {string} content
 * @returns {string[]}
 */
function findLowContrastZincViolations(relativePath, content) {
  assert.ok(relativePath.length > 0, "relativePath must be non-empty");
  assert.equal(typeof content, "string", "content must be a string");

  const lines = content.split(/\r?\n/);
  assert.ok(
    lines.length <= LINES_PER_FILE_MAX,
    `${relativePath} has ${lines.length} lines, exceeding ${LINES_PER_FILE_MAX}`,
  );

  /** @type {string[]} */
  const violations = [];
  for (let lineIndex = 0; lineIndex < lines.length; lineIndex += 1) {
    const line = lines[lineIndex];
    const lineNumber = lineIndex + 1;
    let matchesOnLineCount = 0;
    for (const match of line.matchAll(LOW_CONTRAST_ZINC_PATTERN)) {
      matchesOnLineCount += 1;
      assert.ok(
        matchesOnLineCount <= VIOLATIONS_PER_LINE_MAX,
        `${relativePath}:${lineNumber} exceeded ${VIOLATIONS_PER_LINE_MAX} matches on one line`,
      );
      const token = match[1];
      assert.ok(token !== undefined, "regex capture group 1 must be defined");
      assert.ok(token.length > 0, "regex capture group 1 must be non-empty");
      violations.push(`${relativePath}:${lineNumber}: ${token}`);
    }
  }
  return violations;
}

describe("contrast guard", () => {
  it("catches low-contrast zinc utilities and allows semantic or high-contrast utilities", () => {
    const sample = [
      '<p class="text-zinc-500 text-zinc-600 text-zinc-700 text-zinc-800 text-zinc-900">',
      '<p class="hover:text-zinc-500 !text-zinc-600 text-zinc-500/80 text-zinc-700!">',
      '<input class="placeholder-zinc-500 placeholder-zinc-700 placeholder-zinc-950" />',
      '<input class="placeholder:text-zinc-600 placeholder:text-zinc-800" />',
      '<input class="!placeholder:text-zinc-500" />',
      "<span class:text-zinc-500={muted}></span>",
      '<p class="text-fg-primary text-fg-secondary text-fg-muted placeholder:text-fg-muted">',
      '<button class="bg-amber-400 text-zinc-950 border-zinc-700 bg-zinc-500">',
      '<span class="text-zinc-100 text-zinc-400 my-text-zinc-500 text-zinc-5000"></span>',
    ].join("\n");

    const violations = findLowContrastZincViolations("sample.svelte", sample);
    assert.deepEqual(violations, [
      "sample.svelte:1: text-zinc-500",
      "sample.svelte:1: text-zinc-600",
      "sample.svelte:1: text-zinc-700",
      "sample.svelte:1: text-zinc-800",
      "sample.svelte:1: text-zinc-900",
      "sample.svelte:2: text-zinc-500",
      "sample.svelte:2: text-zinc-600",
      "sample.svelte:2: text-zinc-500",
      "sample.svelte:2: text-zinc-700",
      "sample.svelte:3: placeholder-zinc-500",
      "sample.svelte:3: placeholder-zinc-700",
      "sample.svelte:3: placeholder-zinc-950",
      "sample.svelte:4: placeholder:text-zinc-600",
      "sample.svelte:4: placeholder:text-zinc-800",
      "sample.svelte:5: placeholder:text-zinc-500",
      "sample.svelte:6: text-zinc-500",
    ]);
  });

  it("forbids low-contrast zinc text and placeholder utilities in source files", async () => {
    const files = await listSourceFiles(SRC_DIR);
    assert.ok(
      files.some((file) => file.endsWith(".svelte")),
      "expected .svelte files under frontend/src",
    );
    assert.ok(
      files.some((file) => file.endsWith(".ts")),
      "expected .ts files under frontend/src",
    );

    /** @type {string[]} */
    const violations = [];
    for (const file of files) {
      const content = await readFile(file, "utf8");
      const relative = path.relative(SRC_DIR, file);
      violations.push(...findLowContrastZincViolations(relative, content));
    }

    assert.deepEqual(
      violations,
      [],
      `Found low-contrast zinc foreground classes (use text-fg-secondary, text-fg-muted, ` +
        `or placeholder:text-fg-muted instead):\n${violations.join("\n")}`,
    );
  });
});
