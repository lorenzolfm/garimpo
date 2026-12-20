import assert from "node:assert/strict";
import { readdir, readFile } from "node:fs/promises";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

const SRC_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../src");
const GENERATED_PROTO_DIR = path.join(SRC_DIR, "lib", "proto");
const SERVER_LIB_DIR = path.join(SRC_DIR, "lib", "server");

const SCANNED_EXTENSIONS = new Set([".svelte", ".ts", ".js"]);

const DIRS_MAX = 256;
const ENTRIES_PER_DIR_MAX = 512;
const FILES_MAX = 1024;
const MATCHES_PER_FILE_MAX = 64;

const PROTO_SPECIFIER = "[\"']((?:[^\"']*/)?proto/[^\"']*)[\"']";
const NAMED_BINDINGS = "\\{[^}]*\\}";
const IMPORT_BINDINGS = `(?:[\\w$]+|\\*\\s*as\\s+[\\w$]+|${NAMED_BINDINGS})`;
const EXPORT_BINDINGS = `(?:\\*(?:\\s*as\\s+[\\w$]+)?|${NAMED_BINDINGS})`;

/**
 * The bindings spell out the full clause grammar, so a `type` modifier never matches and a match
 * cannot run on from one statement into the next.
 */
const RUNTIME_PROTO_IMPORT_PATTERNS = [
  new RegExp(
    `\\bimport\\b\\s*(?:[\\w$]+\\s*,\\s*)?${IMPORT_BINDINGS}\\s*from\\s*${PROTO_SPECIFIER}`,
    "g",
  ),
  new RegExp(`\\bimport\\s*${PROTO_SPECIFIER}`, "g"),
  new RegExp(`\\bimport\\s*\\(\\s*${PROTO_SPECIFIER}\\s*\\)`, "g"),
  new RegExp(`\\bexport\\s*${EXPORT_BINDINGS}\\s*from\\s*${PROTO_SPECIFIER}`, "g"),
];

/**
 * @param {string} fileName
 * @returns {boolean}
 */
function isServerOnlyFileName(fileName) {
  return (
    fileName === "+server.ts" ||
    fileName === "+server.js" ||
    fileName.endsWith(".server.ts") ||
    fileName.endsWith(".server.js")
  );
}

/**
 * @param {string} rootDir
 * @returns {Promise<string[]>}
 */
async function listClientSourceFiles(rootDir) {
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
        if (fullPath === GENERATED_PROTO_DIR || fullPath === SERVER_LIB_DIR) {
          continue;
        }
        assert.ok(
          pendingDirs.length < DIRS_MAX,
          `pending directory queue exceeded DIRS_MAX (${DIRS_MAX})`,
        );
        pendingDirs.push(fullPath);
      } else if (
        entry.isFile() &&
        SCANNED_EXTENSIONS.has(path.extname(entry.name)) &&
        !isServerOnlyFileName(entry.name)
      ) {
        assert.ok(files.length < FILES_MAX, `source file count exceeded FILES_MAX (${FILES_MAX})`);
        files.push(fullPath);
      }
    }
  }

  assert.ok(files.length > 0, `expected scanned client source files under ${rootDir}`);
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
function findRuntimeProtoImports(relativePath, content) {
  assert.ok(relativePath.length > 0, "relativePath must be non-empty");
  /** @type {RegExpExecArray[]} */
  const matches = [];
  for (const pattern of RUNTIME_PROTO_IMPORT_PATTERNS) {
    for (const match of content.matchAll(pattern)) {
      assert.ok(
        matches.length < MATCHES_PER_FILE_MAX,
        `${relativePath} exceeded ${MATCHES_PER_FILE_MAX} runtime proto import matches`,
      );
      matches.push(match);
    }
  }
  return matches
    .sort((a, b) => a.index - b.index)
    .map((match) => `${relativePath}:${lineNumberAt(content, match.index)}: ${match[1]}`);
}

describe("client protobuf import guard", () => {
  it("blocks runtime proto imports while allowing type-only imports", () => {
    const sample = [
      'import type { JobTestTimings } from "$lib/proto/garimpo/v1/control";',
      "import type {",
      "  MutationPriorityTier,",
      "  SurvivingMutant,",
      '} from "./proto/garimpo/v1/runs.ts";',
      'export type { RunState } from "$lib/proto/garimpo/v1/types";',
      'import { helper } from "./other";',
      'import { MutationPriorityTier } from "./proto/garimpo/v1/runs.ts";',
      "import {",
      "  JunitFailureKind,",
      "  type JunitTestFailure,",
      '} from "$lib/proto/garimpo/v1/control";',
      'import * as protoTypes from "$lib/proto/garimpo/v1/types";',
      'import "./proto/garimpo/v1/runs";',
      'const lazy = import("$lib/proto/garimpo/v1/control");',
      'export { JobState } from "$lib/proto/garimpo/v1/types";',
    ].join("\n");

    const matches = findRuntimeProtoImports("sample.ts", sample);
    assert.deepEqual(matches, [
      "sample.ts:8: ./proto/garimpo/v1/runs.ts",
      "sample.ts:9: $lib/proto/garimpo/v1/control",
      "sample.ts:13: $lib/proto/garimpo/v1/types",
      "sample.ts:14: ./proto/garimpo/v1/runs",
      "sample.ts:15: $lib/proto/garimpo/v1/control",
      "sample.ts:16: $lib/proto/garimpo/v1/types",
    ]);
  });

  it("classifies each statement by its own clause", () => {
    const allowed = [
      'import type Proto from "./proto/a";',
      'import type * as proto from "./proto/a";',
      'export type * from "./proto/a";',
      'import { helper } from "./notproto/a";',
      'export interface Empty {}\nimport type { A } from "./proto/a";',
      'export function noop() {}\nexport type { A } from "./proto/a";',
    ];
    for (const content of allowed) {
      assert.deepEqual(findRuntimeProtoImports("sample.ts", content), [], content);
    }

    const blocked = [
      'import Proto from "./proto/a";',
      'import Proto, { A } from "./proto/a";',
      'import type, { A } from "./proto/a";',
      'import { type A } from "./proto/a";',
      'import{A}from"./proto/a";',
      'import { // don\'t drop; keep\n  A,\n} from "./proto/a";',
      'import { A } from "proto/a";',
      'export * from "./proto/a";',
      'export * as proto from "./proto/a";',
    ];
    for (const content of blocked) {
      const matches = findRuntimeProtoImports("sample.ts", content);
      assert.equal(matches.length, 1, content);
      assert.ok(matches[0].startsWith("sample.ts:1: "), matches[0]);
    }
  });

  it("blocks non-type proto imports across all client source files", async () => {
    const files = await listClientSourceFiles(SRC_DIR);
    /** @type {string[]} */
    const violations = [];

    for (const file of files) {
      const relative = path.relative(SRC_DIR, file).split(path.sep).join("/");
      const content = await readFile(file, "utf8");
      const matches = findRuntimeProtoImports(relative, content);
      violations.push(...matches);
    }

    assert.deepEqual(
      violations,
      [],
      "Runtime imports from proto/ are forbidden in client code (use `import type` instead):\n" +
        violations.join("\n"),
    );
  });
});
