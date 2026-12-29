import assert from "node:assert/strict";
import { access, readdir, readFile } from "node:fs/promises";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

const TESTS_DIR = path.dirname(fileURLToPath(import.meta.url));
const FRONTEND_DIR = path.resolve(TESTS_DIR, "..");
const SRC_DIR = path.join(FRONTEND_DIR, "src");
const UI_DIR = path.join(SRC_DIR, "lib", "components", "ui");
const GENERATED_PROTO_DIR = path.join(SRC_DIR, "lib", "proto");

const SCANNED_EXTENSIONS = new Set([".svelte", ".ts", ".js"]);

const DIRS_MAX = 256;
const ENTRIES_PER_DIR_MAX = 512;
const FILES_MAX = 1024;
const MATCHES_PER_FILE_MAX = 64;

const BARREL_SPECIFIER =
  "[\"']((?:\\$lib/|/src/lib/|(?:\\.\\.?/)+(?:lib/)?)components/ui(?:/index(?:\\.[jt]s)?)?)[\"']";
const BARREL_IMPORT_PATTERNS = [
  new RegExp(`\\bfrom\\s*${BARREL_SPECIFIER}`, "g"),
  new RegExp(`\\bimport\\s*${BARREL_SPECIFIER}`, "g"),
  new RegExp(`\\bimport\\s*\\(\\s*${BARREL_SPECIFIER}\\s*\\)`, "g"),
  new RegExp(`\\bssrLoadModule\\s*\\(\\s*${BARREL_SPECIFIER}\\s*\\)`, "g"),
];

/**
 * @param {string} rootDir
 * @returns {Promise<string[]>}
 */
async function listScannedFiles(rootDir) {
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

  assert.ok(files.length > 0, `expected scanned files under ${rootDir}`);
  return files.sort();
}

/**
 * @param {string} content
 * @param {number} index
 * @returns {number}
 */
function lineNumberAt(content, index) {
  let line = 1;
  for (let i = 0; i < index; i += 1) {
    if (content.charCodeAt(i) === 10) {
      line += 1;
    }
  }
  return line;
}

/**
 * @param {string} relativePath
 * @param {string} content
 * @returns {string[]}
 */
function findUiBarrelImports(relativePath, content) {
  assert.ok(relativePath.length > 0, "relativePath must be non-empty");
  /** @type {RegExpExecArray[]} */
  const matches = [];
  for (const pattern of BARREL_IMPORT_PATTERNS) {
    for (const match of content.matchAll(pattern)) {
      assert.ok(
        matches.length < MATCHES_PER_FILE_MAX,
        `${relativePath} exceeded ${MATCHES_PER_FILE_MAX} UI barrel import matches`,
      );
      matches.push(match);
    }
  }
  return matches
    .sort((a, b) => a.index - b.index)
    .map((match) => `${relativePath}:${lineNumberAt(content, match.index)}: ${match[1]}`);
}

/**
 * @param {string} filePath
 * @returns {Promise<boolean>}
 */
async function fileExists(filePath) {
  try {
    await access(filePath);
    return true;
  } catch {
    return false;
  }
}

describe("UI barrel import guard", () => {
  it("flags monolithic UI barrel imports while allowing direct component imports", () => {
    const barrelSpecifier = "$lib/components/" + "ui";
    const barrelIndexSpecifier = "$lib/components/" + "ui/index";
    const ssrBarrelSpecifier = "/src/lib/components/" + "ui/index.ts";

    const allowed = [
      'import Button from "$lib/components/ui/Button.svelte";',
      'import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";',
      'import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";',
      'import { CONTROL_CLASSES } from "$lib/components/ui/form-control";',
      'await vite.ssrLoadModule("/src/lib/components/ui/AlertBanner.svelte");',
    ];
    for (const sample of allowed) {
      assert.deepEqual(findUiBarrelImports("sample.svelte", sample), [], sample);
    }

    const blocked = [
      `import { Button, TextInput } from "${barrelSpecifier}";`,
      `import type { StatusTone } from '${barrelSpecifier}';`,
      `export { Button } from "${barrelIndexSpecifier}";`,
      `const ui = await import("${barrelSpecifier}");`,
      `await vite.ssrLoadModule("${ssrBarrelSpecifier}");`,
      `import { Button } from "../components/${"ui"}";`,
    ];
    for (const sample of blocked) {
      const matches = findUiBarrelImports("sample.svelte", sample);
      assert.equal(matches.length, 1, sample);
      assert.ok(matches[0].startsWith("sample.svelte:1: "), matches[0]);
    }
  });

  it("forbids reintroducing src/lib/components/ui/index.{ts,js}", async () => {
    assert.equal(
      await fileExists(path.join(UI_DIR, "index.ts")),
      false,
      "src/lib/components/ui/index.ts must not exist; import UI primitives directly",
    );
    assert.equal(
      await fileExists(path.join(UI_DIR, "index.js")),
      false,
      "src/lib/components/ui/index.js must not exist; import UI primitives directly",
    );
  });

  it("blocks UI barrel imports across all frontend source and test files", async () => {
    const files = [...(await listScannedFiles(SRC_DIR)), ...(await listScannedFiles(TESTS_DIR))];
    /** @type {string[]} */
    const violations = [];

    for (const file of files) {
      const relative = path.relative(FRONTEND_DIR, file).split(path.sep).join("/");
      const content = await readFile(file, "utf8");
      violations.push(...findUiBarrelImports(relative, content));
    }

    assert.deepEqual(
      violations,
      [],
      "Monolithic UI barrel imports are forbidden (import individual components from " +
        "$lib/components/ui/<Component>.svelte instead):\n" +
        violations.join("\n"),
    );
  });
});
