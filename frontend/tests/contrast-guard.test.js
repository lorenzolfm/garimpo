import assert from "node:assert/strict";
import { readdir, readFile } from "node:fs/promises";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

const SRC_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../src");
const APP_CSS_PATH = path.join(SRC_DIR, "app.css");
const GENERATED_PROTO_DIR = path.join(SRC_DIR, "lib", "proto");

const SCANNED_EXTENSIONS = new Set([".svelte", ".ts", ".html"]);

const DIRS_MAX = 256;
const ENTRIES_PER_DIR_MAX = 512;
const FILES_MAX = 1024;
const LINES_PER_FILE_MAX = 10_000;
const VIOLATIONS_PER_LINE_MAX = 64;
const THEME_TOKENS_MAX = 256;

const WCAG_AA_NORMAL_TEXT_RATIO_MIN = 4.5;

const LOW_CONTRAST_ZINC_PATTERN = new RegExp(
  "(?:^|[\\s\"'`{:!])(" +
    "text-zinc-(?:500|600|700|800|900)|" +
    "placeholder(?::text)?-zinc-(?:500|600|700|800|900|950)" +
    ")(?![\\w-])",
  "g",
);

const THEME_TOKEN_PATTERN = /^\s*(--color-[a-z0-9-]+)\s*:\s*([^;]+);/gm;
const HEX_COLOR_PATTERN = /^#([0-9a-fA-F]{6})$/;
const HIGH_CONTRAST_ZINC_VAR_PATTERN = /^var\(--color-zinc-(?:50|100|200|300|400)\)$/;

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

/**
 * @param {string} css
 * @returns {Map<string, string>}
 */
function parseThemeColorTokens(css) {
  assert.ok(css.length > 0, "app.css must be non-empty");

  /** @type {Map<string, string>} */
  const tokens = new Map();
  for (const match of css.matchAll(THEME_TOKEN_PATTERN)) {
    assert.ok(tokens.size < THEME_TOKENS_MAX, `theme color tokens exceeded ${THEME_TOKENS_MAX}`);
    const name = match[1];
    const value = match[2];
    assert.ok(name !== undefined, "theme token name capture group must exist");
    assert.ok(value !== undefined, "theme token value capture group must exist");
    assert.ok(!tokens.has(name), `duplicate theme token ${name} in app.css`);
    tokens.set(name, value.trim());
  }

  assert.ok(tokens.size > 0, "expected @theme --color-* tokens in app.css");
  return tokens;
}

/**
 * @param {string} hex
 * @returns {number}
 */
function relativeLuminance(hex) {
  const match = HEX_COLOR_PATTERN.exec(hex);
  assert.ok(match !== null, `expected 6-digit hex color, got: ${hex}`);
  const digits = match[1];
  assert.ok(digits !== undefined, "hex capture group must be defined");
  assert.equal(digits.length, 6, "hex color must contain 6 hex digits");

  const channels = [
    Number.parseInt(digits.slice(0, 2), 16) / 255,
    Number.parseInt(digits.slice(2, 4), 16) / 255,
    Number.parseInt(digits.slice(4, 6), 16) / 255,
  ];
  const linear = channels.map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  const luminance = 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2];
  assert.ok(luminance >= 0, `luminance must be >= 0: ${luminance}`);
  assert.ok(luminance <= 1, `luminance must be <= 1: ${luminance}`);
  return luminance;
}

/**
 * @param {string} fgHex
 * @param {string} bgHex
 * @returns {number}
 */
function contrastRatio(fgHex, bgHex) {
  const fgLum = relativeLuminance(fgHex);
  const bgLum = relativeLuminance(bgHex);
  const lighter = Math.max(fgLum, bgLum);
  const darker = Math.min(fgLum, bgLum);
  const ratio = (lighter + 0.05) / (darker + 0.05);
  assert.ok(ratio >= 1, `contrast ratio must be >= 1: ${ratio}`);
  assert.ok(ratio <= 21, `contrast ratio must be <= 21: ${ratio}`);
  return ratio;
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

  it("defines semantic foreground tokens in app.css meeting WCAG AA on dark surfaces", async () => {
    const css = await readFile(APP_CSS_PATH, "utf8");
    const tokens = parseThemeColorTokens(css);

    const surfaceNames = [
      "--color-canvas",
      "--color-surface",
      "--color-surface-header",
      "--color-surface-elevated",
    ];
    /** @type {Array<[string, string]>} */
    const surfaces = surfaceNames.map((name) => {
      const value = tokens.get(name);
      assert.ok(value !== undefined, `missing surface token ${name} in app.css`);
      assert.ok(HEX_COLOR_PATTERN.test(value), `expected hex surface token ${name}, got: ${value}`);
      return [name, value];
    });

    for (const fgName of ["--color-fg-primary", "--color-fg-muted"]) {
      const fgHex = tokens.get(fgName);
      assert.ok(fgHex !== undefined, `missing foreground token ${fgName} in app.css`);
      for (const [surfaceName, surfaceHex] of surfaces) {
        const ratio = contrastRatio(fgHex, surfaceHex);
        assert.ok(
          ratio >= WCAG_AA_NORMAL_TEXT_RATIO_MIN,
          `${fgName} (${fgHex}) on ${surfaceName} (${surfaceHex}) contrast ${ratio.toFixed(2)}:1 ` +
            `is below WCAG AA (${WCAG_AA_NORMAL_TEXT_RATIO_MIN}:1)`,
        );
      }
    }

    const secondaryValue = tokens.get("--color-fg-secondary");
    assert.ok(secondaryValue !== undefined, "missing --color-fg-secondary token in app.css");
    if (HEX_COLOR_PATTERN.test(secondaryValue)) {
      for (const [surfaceName, surfaceHex] of surfaces) {
        const ratio = contrastRatio(secondaryValue, surfaceHex);
        assert.ok(
          ratio >= WCAG_AA_NORMAL_TEXT_RATIO_MIN,
          `--color-fg-secondary (${secondaryValue}) on ${surfaceName} (${surfaceHex}) contrast ` +
            `${ratio.toFixed(2)}:1 is below WCAG AA (${WCAG_AA_NORMAL_TEXT_RATIO_MIN}:1)`,
        );
      }
    } else {
      assert.ok(
        HIGH_CONTRAST_ZINC_VAR_PATTERN.test(secondaryValue),
        `expected --color-fg-secondary to be a hex color or high-contrast zinc var, got: ` +
          `${secondaryValue}`,
      );
    }
  });
});
