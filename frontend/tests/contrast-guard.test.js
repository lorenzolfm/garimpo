import assert from "node:assert/strict";
import { readdir, readFile } from "node:fs/promises";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

const SRC_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../src");

const LOW_CONTRAST_ZINC =
  /(?:^|[\s"'`{:])(text-zinc-(?:500|600|700)|placeholder(?::text)?-zinc-(?:500|600))(?![\w-])/g;

/**
 * @param {string} dir
 * @returns {Promise<string[]>}
 */
async function listSvelteFiles(dir) {
  const entries = await readdir(dir, { withFileTypes: true });
  /** @type {string[]} */
  const files = [];
  for (const entry of entries) {
    const fullPath = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      files.push(...(await listSvelteFiles(fullPath)));
    } else if (entry.isFile() && entry.name.endsWith(".svelte")) {
      files.push(fullPath);
    }
  }
  return files.sort();
}

describe("contrast guard", () => {
  it("forbids low-contrast zinc text and placeholder utilities in Svelte files", async () => {
    const files = await listSvelteFiles(SRC_DIR);
    assert.ok(files.length > 0, "expected Svelte files under frontend/src");

    /** @type {string[]} */
    const violations = [];
    for (const file of files) {
      const content = await readFile(file, "utf8");
      const lines = content.split(/\r?\n/);
      for (let i = 0; i < lines.length; i += 1) {
        const line = lines[i];
        for (const match of line.matchAll(LOW_CONTRAST_ZINC)) {
          const relative = path.relative(SRC_DIR, file);
          violations.push(`${relative}:${i + 1}: ${match[1]}`);
        }
      }
    }

    assert.deepEqual(
      violations,
      [],
      `Found low-contrast zinc foreground classes (use text-fg-secondary, text-fg-muted, ` +
        `or placeholder:text-fg-muted instead):\n${violations.join("\n")}`,
    );
  });
});
