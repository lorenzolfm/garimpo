import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { CONCURRENCY_MAX, buildNodeTestArgs, resolveConcurrency } from "../scripts/run-tests.js";
import { createTestViteServer } from "./vite-server.js";

const TESTS_DIR = path.dirname(fileURLToPath(import.meta.url));
const SELF_FILE = path.basename(fileURLToPath(import.meta.url));
const VITE_HELPER_FILE = "vite-server.js";
const FRONTEND_DIR = path.resolve(TESTS_DIR, "..");

const FILES_MAX = 512;
const MATCHES_PER_FILE_MAX = 64;

const BLOCK_COMMENT_PATTERN = /\/\*[\s\S]*?\*\//g;
const LINE_COMMENT_PATTERN = /(^|[^:\\])\/\/.*$/gm;
const VITE_IMPORT_PATTERN =
  /\bimport\b[^;]*\bcreateServer\b[^;]*\bfrom\s*["']vite["']|\bimport\s*\(\s*["']vite["']\s*\)/g;
const RAW_CREATE_SERVER_PATTERN = /\bcreateServer\s*\(/g;

/**
 * Strip block and line comments so JSDoc `import("vite")` annotations are not flagged.
 *
 * @param {string} source
 * @returns {string}
 */
function stripComments(source) {
  return source.replace(BLOCK_COMMENT_PATTERN, "").replace(LINE_COMMENT_PATTERN, "$1");
}

describe("parallel frontend test guard", () => {
  it("does not pin --test-concurrency=1, splits sync, and forwards CLI flags", () => {
    const pkg = JSON.parse(readFileSync(path.join(FRONTEND_DIR, "package.json"), "utf8"));
    const scripts = pkg.scripts ?? {};

    for (const [name, command] of Object.entries(scripts)) {
      assert.doesNotMatch(
        String(command),
        /--test-concurrency=1\b/,
        `package.json script "${name}" must not pin --test-concurrency=1`,
      );
    }

    assert.equal(typeof scripts.sync, "string");
    assert.match(scripts.sync, /npm run proto/);
    assert.match(scripts.sync, /svelte-kit sync/);
    assert.equal(typeof scripts["check:only"], "string");
    assert.doesNotMatch(scripts["check:only"], /svelte-kit sync/);
    assert.equal(typeof scripts["test:only"], "string");
    assert.doesNotMatch(scripts["test:only"], /svelte-kit sync/);
    assert.doesNotMatch(
      scripts["test:only"],
      /\btest\.js\b/,
      "test:only runner must not be named test.js (node --test auto-discovers **/test.js)",
    );
    assert.match(scripts.check, /npm run sync && npm run check:only --$/);
    assert.match(scripts.test, /npm run sync && npm run test:only --$/);
  });

  it("centralizes Vite createServer() in vite-server.js with isolated parallel defaults", () => {
    const files = readdirSync(TESTS_DIR)
      .filter((name) => name.endsWith(".js") && name !== SELF_FILE)
      .sort();
    assert.ok(files.length > 0, "expected test files in frontend/tests/");
    assert.ok(files.length <= FILES_MAX, `frontend/tests/ exceeded FILES_MAX (${FILES_MAX})`);
    assert.ok(files.includes(VITE_HELPER_FILE), `missing ${VITE_HELPER_FILE}`);

    for (const file of files) {
      if (file === VITE_HELPER_FILE) {
        continue;
      }
      const source = stripComments(readFileSync(path.join(TESTS_DIR, file), "utf8"));
      const viteImports = [...source.matchAll(VITE_IMPORT_PATTERN)];
      assert.equal(
        viteImports.length,
        0,
        `${file} must use createTestViteServer from ./vite-server.js` +
          " instead of importing Vite createServer",
      );

      let matchCount = 0;
      for (const match of source.matchAll(RAW_CREATE_SERVER_PATTERN)) {
        matchCount += 1;
        assert.ok(
          matchCount <= MATCHES_PER_FILE_MAX,
          `${file} exceeded MATCHES_PER_FILE_MAX (${MATCHES_PER_FILE_MAX})`,
        );
        const prefix = source.slice(Math.max(0, match.index - 40), match.index);
        if (prefix.includes("createServer as")) {
          continue;
        }
        assert.fail(`${file} calls raw createServer() directly; use createTestViteServer()`);
      }
    }

    const helperSource = stripComments(
      readFileSync(path.join(TESTS_DIR, VITE_HELPER_FILE), "utf8"),
    );
    const helperCalls = [...helperSource.matchAll(RAW_CREATE_SERVER_PATTERN)];
    assert.equal(helperCalls.length, 1, `${VITE_HELPER_FILE} must have one Vite createServer call`);
    assert.match(helperSource, /\bconfigFile:\s*false\b/);
    assert.match(helperSource, /\bcacheDir\b/);
    assert.match(helperSource, /\bmiddlewareMode:\s*true\b/);
    assert.match(helperSource, /\bhmr:\s*false\b/);
    assert.match(helperSource, /\bws:\s*options\.wsServer\s*!==\s*undefined\s*\?/);
  });

  it("resolves bounded test concurrency and rejects malformed NIX_BUILD_CORES", () => {
    assert.equal(resolveConcurrency(undefined, 4), 4);
    assert.equal(resolveConcurrency("", 6), 6);
    assert.equal(resolveConcurrency("0", 5), 5);
    assert.equal(resolveConcurrency("1", 12), 1);
    assert.equal(resolveConcurrency("4", 12), 4);
    assert.equal(resolveConcurrency("32", 4), CONCURRENCY_MAX);
    assert.equal(resolveConcurrency(undefined, 64), CONCURRENCY_MAX);

    for (const invalid of ["-1", "4abc", "abc", "1.5", " 4", "4 "]) {
      assert.throws(
        () => resolveConcurrency(invalid, 4),
        RangeError,
        `expected reject: ${invalid}`,
      );
    }

    assert.deepEqual(buildNodeTestArgs([], 4), ["--test", "--test-concurrency=4"]);
    assert.deepEqual(buildNodeTestArgs(["tests/a.test.js"], 4), [
      "--test",
      "--test-concurrency=4",
      "tests/a.test.js",
    ]);
    assert.deepEqual(buildNodeTestArgs(["--test-concurrency=1", "tests/a.test.js"], 4), [
      "--test",
      "--test-concurrency=1",
      "tests/a.test.js",
    ]);
    assert.deepEqual(buildNodeTestArgs(["--test-concurrency", "2"], 4), [
      "--test",
      "--test-concurrency",
      "2",
    ]);
  });

  it("rejects unsafe overrides to createTestViteServer", async () => {
    for (const bad of [
      { configFile: "vite.config.ts" },
      { cacheDir: "/tmp/shared-cache" },
      { server: { ws: true } },
    ]) {
      await assert.rejects(
        () => createTestViteServer(/** @type {any} */ (bad)),
        /does not allow option/,
      );
    }

    await assert.rejects(
      () => createTestViteServer({ root: path.join(FRONTEND_DIR, "tests") }),
      /must contain package\.json/,
    );
  });
});
