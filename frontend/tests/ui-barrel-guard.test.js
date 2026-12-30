import assert from "node:assert/strict";
import { readdir, readFile } from "node:fs/promises";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

const TESTS_DIR = path.dirname(fileURLToPath(import.meta.url));
const FRONTEND_DIR = path.resolve(TESTS_DIR, "..");
const SRC_DIR = path.join(FRONTEND_DIR, "src");
const UI_DIR = path.join(SRC_DIR, "lib", "components", "ui");
const GENERATED_PROTO_DIR = path.join(SRC_DIR, "lib", "proto");

const UI_RELATIVE_DIR = "src/lib/components/ui";
const UI_BARREL_ENTRY_PATTERN = /^index(?:\.[^.]+)?$/i;
const UI_BARREL_TARGET_PATTERN = /^src\/lib\/components\/ui\/index(?:\.[^/]+|\/.*)?$/i;

const SCANNED_EXTENSIONS = new Set([".svelte", ".ts", ".js", ".mts", ".mjs", ".cts", ".cjs"]);

const DIRS_MAX = 256;
const ENTRIES_PER_DIR_MAX = 512;
const FILES_MAX = 1024;
const SPECIFIERS_PER_FILE_MAX = 512;
const MATCHES_PER_FILE_MAX = 64;

const MODULE_SPECIFIER = "([\"'])([^\"'\\r\\n]+)\\1";
const MODULE_LOAD_PATTERNS = [
  new RegExp(`\\bfrom\\s*${MODULE_SPECIFIER}`, "g"),
  new RegExp(`\\bimport\\s*${MODULE_SPECIFIER}`, "g"),
  new RegExp(`\\bimport\\s*\\(\\s*${MODULE_SPECIFIER}(?:\\s*,|\\s*\\))`, "g"),
  new RegExp(`\\bssrLoadModule\\s*\\(\\s*${MODULE_SPECIFIER}(?:\\s*,|\\s*\\))`, "g"),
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
  assert.ok(Number.isInteger(index), `expected integer index, got: ${index}`);
  assert.ok(index >= 0, `expected non-negative index, got: ${index}`);
  assert.ok(index <= content.length, `index ${index} exceeded content length ${content.length}`);

  let line = 1;
  for (let i = 0; i < index; i += 1) {
    if (content.charCodeAt(i) === 10) {
      line += 1;
    }
  }
  assert.ok(line >= 1, `expected positive line number, got: ${line}`);
  return line;
}

/**
 * @param {string} relativePath
 * @param {string} specifier
 * @returns {string | null}
 */
function resolveModuleTarget(relativePath, specifier) {
  assert.ok(relativePath.length > 0, "relativePath must be non-empty");
  assert.ok(!path.isAbsolute(relativePath), `relativePath must be relative, got: ${relativePath}`);
  assert.ok(!relativePath.includes("\\"), `relativePath must use POSIX slashes: ${relativePath}`);
  assert.ok(specifier.length > 0, "specifier must be non-empty");

  const withoutQuery = specifier.split(/[?#]/, 1)[0];
  if (withoutQuery.length === 0) {
    return null;
  }

  /** @type {string} */
  let rawTarget;
  if (withoutQuery === "$lib") {
    rawTarget = "src/lib";
  } else if (withoutQuery.startsWith("$lib/")) {
    rawTarget = `src/lib/${withoutQuery.slice("$lib/".length)}`;
  } else if (withoutQuery.startsWith("/src/")) {
    rawTarget = withoutQuery.slice(1);
  } else if (
    withoutQuery === "." ||
    withoutQuery === ".." ||
    withoutQuery.startsWith("./") ||
    withoutQuery.startsWith("../")
  ) {
    rawTarget = path.posix.join(path.posix.dirname(relativePath), withoutQuery);
  } else {
    return null;
  }

  const normalized = path.posix.normalize(rawTarget).replace(/\/+$/, "");
  return normalized.length > 0 ? normalized : null;
}

/**
 * @param {string} targetPath
 * @returns {boolean}
 */
function isUiBarrelTarget(targetPath) {
  assert.ok(targetPath.length > 0, "targetPath must be non-empty");
  assert.ok(!targetPath.includes("\\"), `targetPath must use POSIX slashes: ${targetPath}`);
  return targetPath === UI_RELATIVE_DIR || UI_BARREL_TARGET_PATTERN.test(targetPath);
}

/**
 * @param {string} relativePath
 * @param {string} content
 * @returns {string[]}
 */
function findUiBarrelImports(relativePath, content) {
  assert.ok(relativePath.length > 0, "relativePath must be non-empty");
  assert.ok(!path.isAbsolute(relativePath), `relativePath must be relative, got: ${relativePath}`);
  assert.ok(!relativePath.includes("\\"), `relativePath must use POSIX slashes: ${relativePath}`);

  /** @type {{ index: number, specifier: string }[]} */
  const matches = [];
  let scannedSpecifiersCount = 0;

  for (const pattern of MODULE_LOAD_PATTERNS) {
    for (const match of content.matchAll(pattern)) {
      scannedSpecifiersCount += 1;
      assert.ok(
        scannedSpecifiersCount <= SPECIFIERS_PER_FILE_MAX,
        `${relativePath} exceeded ${SPECIFIERS_PER_FILE_MAX} scanned module specifiers`,
      );
      const specifier = match[2];
      assert.ok(specifier !== undefined, "module load pattern must capture specifier group");
      assert.ok(Number.isInteger(match.index), "regex match must expose integer index");

      const targetPath = resolveModuleTarget(relativePath, specifier);
      if (targetPath !== null && isUiBarrelTarget(targetPath)) {
        assert.ok(
          matches.length < MATCHES_PER_FILE_MAX,
          `${relativePath} exceeded ${MATCHES_PER_FILE_MAX} UI barrel import matches`,
        );
        matches.push({ index: match.index, specifier });
      }
    }
  }

  return matches
    .sort((a, b) => a.index - b.index)
    .map((match) => `${relativePath}:${lineNumberAt(content, match.index)}: ${match.specifier}`);
}

/**
 * @param {string} uiDir
 * @returns {Promise<string[]>}
 */
async function findUiBarrelEntryNames(uiDir) {
  assert.ok(path.isAbsolute(uiDir), `expected absolute uiDir, got: ${uiDir}`);
  const entries = await readdir(uiDir, { withFileTypes: true });
  assert.ok(entries.length > 0, `expected UI primitive files in ${uiDir}`);
  assert.ok(
    entries.length <= ENTRIES_PER_DIR_MAX,
    `${uiDir} has ${entries.length} entries, exceeding ${ENTRIES_PER_DIR_MAX}`,
  );
  return entries
    .map((entry) => entry.name)
    .filter((name) => UI_BARREL_ENTRY_PATTERN.test(name))
    .sort();
}

describe("UI barrel import guard", () => {
  it("flags monolithic UI barrel imports while allowing direct component imports", () => {
    const barrelSpecifier = "$lib/components/" + "ui";
    const barrelIndexSpecifier = "$lib/components/" + "ui/index";
    const ssrBarrelSpecifier = "/src/lib/components/" + "ui/index.ts";
    const testRelativeBarrel = "../src/lib/components/" + "ui";

    const allowed = [
      {
        path: "src/routes/+page.svelte",
        code: 'import Button from "$lib/components/ui/Button.svelte";',
      },
      {
        path: "src/routes/+page.svelte",
        code:
          "import DataTable, { type DataTableColumns } from " +
          '"$lib/components/ui/DataTable.svelte";',
      },
      {
        path: "src/lib/runs.ts",
        code: 'import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";',
      },
      {
        path: "src/lib/components/SecondFactorFields.svelte",
        code: 'import { CONTROL_CLASSES } from "$lib/components/ui/form-control";',
      },
      {
        path: "src/lib/components/ui/Button.svelte",
        code: 'import { CONTROL_CLASSES } from "./form-control";',
      },
      {
        path: "src/lib/components/inbox/InboxRow.svelte",
        code: 'import { helper } from "./index";',
      },
      {
        path: "tests/alert-and-copy.test.js",
        code: 'await vite.ssrLoadModule("/src/lib/components/ui/AlertBanner.svelte");',
      },
      {
        path: "tests/ui-primitives.test.js",
        code: 'await vite.ssrLoadModule(\n  "/src/lib/components/ui/TextInput.svelte",\n);',
      },
    ];
    for (const sample of allowed) {
      assert.deepEqual(findUiBarrelImports(sample.path, sample.code), [], sample.code);
    }

    const blocked = [
      {
        path: "src/routes/+page.svelte",
        code: `import { Button, TextInput } from "${barrelSpecifier}";`,
      },
      {
        path: "src/lib/runs.ts",
        code: `import type { StatusTone } from '${barrelSpecifier}';`,
      },
      {
        path: "src/routes/+page.svelte",
        code: `import { Button } from "${barrelSpecifier}/";`,
      },
      {
        path: "src/routes/+page.svelte",
        code: `export { Button } from "${barrelIndexSpecifier}";`,
      },
      {
        path: "src/routes/+page.svelte",
        code: `import { Button } from "${barrelIndexSpecifier}.mts";`,
      },
      {
        path: "src/routes/+page.svelte",
        code: `const ui = await import("${barrelSpecifier}?raw");`,
      },
      {
        path: "src/routes/+page.svelte",
        code: `const ui = await import("${barrelSpecifier}", { with: {} });`,
      },
      {
        path: "tests/alert-and-copy.test.js",
        code: `await vite.ssrLoadModule("${ssrBarrelSpecifier}");`,
      },
      {
        path: "tests/live-refresh-control.test.js",
        code: `await vite.ssrLoadModule(\n  "${ssrBarrelSpecifier}",\n);`,
      },
      {
        path: "tests/alert-and-copy.test.js",
        code: `import { Button } from "${testRelativeBarrel}";`,
      },
      {
        path: "src/lib/runs.ts",
        code: `import { Button } from "./components/${"ui"}";`,
      },
      {
        path: "src/lib/components/CargoTimings.svelte",
        code: 'import { Button } from "./ui";',
      },
      {
        path: "src/lib/components/inbox/InboxRow.svelte",
        code: 'import { Button } from "../ui/index.js";',
      },
      {
        path: "src/lib/components/ui/Button.svelte",
        code: 'import { AlertBanner } from ".";',
      },
      {
        path: "src/lib/components/ui/Button.svelte",
        code: 'import { AlertBanner } from "./index";',
      },
    ];
    for (const sample of blocked) {
      const matches = findUiBarrelImports(sample.path, sample.code);
      assert.equal(matches.length, 1, `${sample.path}: ${sample.code}`);
      assert.ok(matches[0].startsWith(`${sample.path}:1: `), matches[0]);
    }
  });

  it("forbids reintroducing any index barrel entry in src/lib/components/ui/", async () => {
    const barrelEntries = await findUiBarrelEntryNames(UI_DIR);
    assert.deepEqual(
      barrelEntries,
      [],
      "src/lib/components/ui/ must not contain an index barrel entry; " +
        "import UI primitives directly",
    );
  });

  it("blocks UI barrel imports across all frontend source and test files", async () => {
    const files = [...(await listScannedFiles(SRC_DIR)), ...(await listScannedFiles(TESTS_DIR))];
    assert.ok(files.length > 0, "expected scanned frontend source and test files");
    assert.ok(
      files.length <= FILES_MAX * 2,
      `total scanned files (${files.length}) exceeded ${FILES_MAX * 2}`,
    );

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
