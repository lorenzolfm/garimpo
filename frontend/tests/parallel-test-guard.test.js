import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

const TESTS_DIR = path.dirname(fileURLToPath(import.meta.url));
const SELF_FILE = path.basename(fileURLToPath(import.meta.url));
const FRONTEND_DIR = path.resolve(TESTS_DIR, "..");

describe("parallel frontend test guard", () => {
  it("does not pin --test-concurrency=1 and splits sync from check/test scripts", () => {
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
    assert.match(scripts.check, /npm run sync/);
    assert.match(scripts.test, /npm run sync/);
  });

  it("ensures every Vite createServer() in frontend/tests/ disables HMR and WebSockets", () => {
    const files = readdirSync(TESTS_DIR)
      .filter((name) => name.endsWith(".js") && name !== SELF_FILE)
      .sort();

    let totalCalls = 0;

    for (const file of files) {
      const source = readFileSync(path.join(TESTS_DIR, file), "utf8");
      const pattern = /\bcreateServer\s*\(/g;
      /** @type {RegExpExecArray | null} */
      let match;

      while ((match = pattern.exec(source)) !== null) {
        const prefix = source.slice(Math.max(0, match.index - 40), match.index);
        if (prefix.includes("createServer as")) continue;

        totalCalls += 1;
        const snippet = source.slice(match.index, match.index + 900);
        assert.match(
          snippet,
          /\bws\s*:\s*false\b/,
          `${file} calls createServer() without ws: false`,
        );
        assert.match(
          snippet,
          /\bhmr\s*:\s*false\b/,
          `${file} calls createServer() without hmr: false`,
        );
      }
    }

    assert.ok(totalCalls >= 1, "expected at least one Vite createServer() call in frontend/tests/");
  });
});
