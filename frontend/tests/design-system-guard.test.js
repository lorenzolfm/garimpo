import assert from "node:assert/strict";
import { readdir, readFile } from "node:fs/promises";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

const SRC_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../src");
const APP_CSS_PATH = path.join(SRC_DIR, "app.css");
const GENERATED_PROTO_DIR = path.join(SRC_DIR, "lib", "proto");
const UI_PRIMITIVES_PREFIX = "lib/components/ui/";

const SCANNED_EXTENSIONS = new Set([".svelte", ".ts", ".html"]);

const DIRS_MAX = 256;
const ENTRIES_PER_DIR_MAX = 512;
const FILES_MAX = 1024;
const LINES_PER_FILE_MAX = 10_000;
const MATCHES_PER_LINE_MAX = 64;

const TAILWIND_PALETTE_CLASS_PATTERN = new RegExp(
  "(?:^|[\\s\"'`{:!])(" +
    "(?:bg|text|border(?:-[trblxyse])?|ring(?:-offset)?|outline|divide|from|via|to|" +
    "fill|stroke|accent|caret|decoration|placeholder|shadow)-" +
    "(?:(?:slate|gray|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|" +
    "teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose)-" +
    "(?:50|100|200|300|400|500|600|700|800|900|950)|white|black)" +
    "(?:/\\d{1,3})?" +
    ")(?![\\w-])",
  "g",
);

const RAW_HTML_CONTROL_PATTERN = /<(button|input|select|textarea)(?=[\s/>]|$)/g;
const RAW_DIALOG_PATTERN = /<(dialog)(?=[\s/>]|$)/g;
const RAW_TABLE_PATTERN = /<(table)(?=[\s/>]|$)/g;
const BACKDROP_CANVAS_PATTERN = /(?:^|[\s"'`{:!])(backdrop:bg-canvas\/[\w./[\]-]*)/g;
const COPY_BUTTON_TAG_PATTERN = /<CopyButton\b([\s\S]*?)\/>/g;
const SELECT_INPUT_TAG_PATTERN = /<SelectInput\b(?:=>|\S >=?\s|[^>])*>/g;
const SELECT_INPUT_FORBIDDEN_CLASS_PATTERN = /[\s"'`:!]((?:font|p[xrlse]?)-[\w.[\]-]+)/g;
const COPY_BUTTON_FORBIDDEN_CLASS_PATTERN = /(?:^|[\s:!])((?:min-h|border|px|py|bg)-[\w./[\]-]+)/g;

/**
 * Per-file baseline ratchet for hardcoded Tailwind palette classes.
 * Unlisted files (including all files in src/lib/components/ui/ and all new files)
 * must have 0 hardcoded palette classes. Lower counts as legacy files are migrated;
 * never raise them.
 * @type {Readonly<Record<string, number>>}
 */
const PALETTE_CLASS_BASELINE = Object.freeze({
  "routes/admin/totp/+page.svelte": 1,
});

/**
 * Per-file baseline ratchet for raw HTML form controls (<button>, <input>, <select>, <textarea>)
 * outside src/lib/components/ui/. Unlisted files must have 0 raw controls.
 * @type {Readonly<Record<string, number>>}
 */
const RAW_HTML_CONTROL_BASELINE = Object.freeze({
  "routes/admin/+page.svelte": 2,
  "routes/admin/passkeys/+page.svelte": 1,
  "routes/login/+page.svelte": 1,
  "routes/projects/+page.svelte": 1,
});

const ACCENT_TOKEN_PATTERN =
  /(?:^|[\s"'`{:!(])((?:[a-z]+-accent(?:-[a-z]+)?)|--color-accent|--yellow)(?![\w-])/g;

const ACCENT_ALLOWED_FILES = new Set([
  "error.html",
  "lib/components/BrandMark.svelte",
  "lib/components/ui/Button.svelte",
]);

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
 * @param {RegExp} pattern
 * @returns {string[]}
 */
function findMatchesByLine(relativePath, content, pattern) {
  assert.ok(relativePath.length > 0, "relativePath must be non-empty");
  const lines = content.split(/\r?\n/);
  assert.ok(
    lines.length <= LINES_PER_FILE_MAX,
    `${relativePath} has ${lines.length} lines, exceeding ${LINES_PER_FILE_MAX}`,
  );

  /** @type {string[]} */
  const matches = [];
  for (let lineIndex = 0; lineIndex < lines.length; lineIndex += 1) {
    const line = lines[lineIndex];
    const lineNumber = lineIndex + 1;
    let matchesOnLine = 0;
    for (const match of line.matchAll(pattern)) {
      matchesOnLine += 1;
      assert.ok(
        matchesOnLine <= MATCHES_PER_LINE_MAX,
        `${relativePath}:${lineNumber} exceeded ${MATCHES_PER_LINE_MAX} matches on one line`,
      );
      const token = match[1];
      assert.ok(token !== undefined && token.length > 0, "regex capture group 1 must be non-empty");
      matches.push(`${relativePath}:${lineNumber}: ${token}`);
    }
  }
  return matches;
}

/**
 * @param {string} relativePath
 * @param {string} content
 * @returns {string[]}
 */
function findCopyButtonClassOverrides(relativePath, content) {
  assert.ok(relativePath.length > 0, "relativePath must be non-empty");
  /** @type {string[]} */
  const violations = [];
  for (const tagMatch of content.matchAll(COPY_BUTTON_TAG_PATTERN)) {
    const attrs = tagMatch[1] ?? "";
    const classAttrMatch = attrs.match(/\bclass\s*=\s*(?:"([^"]*)"|'([^']*)'|\{)/);
    if (!classAttrMatch) {
      continue;
    }
    const classLiteral = classAttrMatch[1] ?? classAttrMatch[2];
    const tagIndex = tagMatch.index ?? 0;
    const lineNumber = content.slice(0, tagIndex).split(/\r?\n/).length;
    if (classLiteral === undefined || classLiteral.includes("{")) {
      violations.push(`${relativePath}:${lineNumber}: class must be a plain string`);
      continue;
    }
    for (const tokenMatch of classLiteral.matchAll(COPY_BUTTON_FORBIDDEN_CLASS_PATTERN)) {
      const token = tokenMatch[1];
      if (token) {
        violations.push(`${relativePath}:${lineNumber}: ${token}`);
      }
    }
  }
  return violations;
}

/**
 * @param {string} relativePath
 * @param {string} content
 * @returns {string[]}
 */
function findSelectInputClassOverrides(relativePath, content) {
  assert.ok(relativePath.length > 0, "relativePath must be non-empty");
  /** @type {string[]} */
  const violations = [];
  for (const tagMatch of content.matchAll(SELECT_INPUT_TAG_PATTERN)) {
    const lineNumber = content.slice(0, tagMatch.index).split(/\r?\n/).length;
    for (const tokenMatch of tagMatch[0].matchAll(SELECT_INPUT_FORBIDDEN_CLASS_PATTERN)) {
      violations.push(`${relativePath}:${lineNumber}: ${tokenMatch[1]}`);
    }
  }
  return violations;
}

/**
 * @param {Readonly<Record<string, number>>} baseline
 * @param {ReadonlySet<string>} scannedPaths
 * @param {string} baselineName
 */
function assertValidBaseline(baseline, scannedPaths, baselineName) {
  for (const [relativePath, allowed] of Object.entries(baseline)) {
    assert.ok(
      scannedPaths.has(relativePath),
      `${baselineName} entry ${relativePath} does not match any scanned file`,
    );
    assert.ok(
      Number.isInteger(allowed),
      `${baselineName} entry ${relativePath} must be an integer, got ${allowed}`,
    );
    assert.ok(
      allowed > 0,
      `${baselineName} entry ${relativePath} must be positive (remove 0 entries), got ${allowed}`,
    );
  }
}

describe("design system token and primitive guard", () => {
  it("catches hardcoded Tailwind palette classes and allows semantic tokens", () => {
    const sample = [
      '<div class="border-amber-500/40 bg-amber-950/40 text-amber-200 bg-black/75">',
      '<span class="hover:bg-zinc-900 !text-violet-200 border-t-rose-400"></span>',
      '<div class="border-status-warning-border bg-status-warning-bg text-status-warning-text">',
      '<div class="bg-surface-overlay border-category-border bg-category-bg text-category-text">',
    ].join("\n");

    const matches = findMatchesByLine("sample.svelte", sample, TAILWIND_PALETTE_CLASS_PATTERN);
    assert.deepEqual(matches, [
      "sample.svelte:1: border-amber-500/40",
      "sample.svelte:1: bg-amber-950/40",
      "sample.svelte:1: text-amber-200",
      "sample.svelte:1: bg-black/75",
      "sample.svelte:2: bg-zinc-900",
      "sample.svelte:2: text-violet-200",
      "sample.svelte:2: border-t-rose-400",
    ]);
  });

  it("catches raw HTML controls and allows shared Svelte UI primitives", () => {
    const sample = [
      '<button type="button">Raw</button>',
      '<input type="text" />',
      '<select name="x"></select>',
      "<textarea></textarea>",
      "<button",
      '  type="button"',
      ">Multiline</button>",
      "<input",
      '  type="search"',
      "/>",
      "<select",
      '  name="y"',
      "></select>",
      "<textarea",
      '  rows="2"',
      "></textarea>",
      "<button-group></button-group>",
      '<Button variant="secondary">Shared</Button>',
      '<TextInput label="Query" />',
      '<SelectInput name="y" />',
    ].join("\n");

    const matches = findMatchesByLine("sample.svelte", sample, RAW_HTML_CONTROL_PATTERN);
    assert.deepEqual(matches, [
      "sample.svelte:1: button",
      "sample.svelte:2: input",
      "sample.svelte:3: select",
      "sample.svelte:4: textarea",
      "sample.svelte:5: button",
      "sample.svelte:8: input",
      "sample.svelte:11: select",
      "sample.svelte:14: textarea",
    ]);
  });

  it("defines surface overlay and category accent semantic tokens in app.css", async () => {
    const css = await readFile(APP_CSS_PATH, "utf8");
    for (const token of [
      "--color-surface-overlay",
      "--color-category-bg",
      "--color-category-border",
      "--color-category-dot",
      "--color-category-text",
    ]) {
      assert.match(
        css,
        new RegExp(`^\\s*${token}\\s*:`, "m"),
        `expected semantic token ${token} in frontend/src/app.css`,
      );
    }
  });

  it("blocks new hardcoded Tailwind palette classes beyond the per-file baseline", async () => {
    const files = await listSourceFiles(SRC_DIR);
    const scannedPaths = new Set(
      files.map((file) => path.relative(SRC_DIR, file).split(path.sep).join("/")),
    );
    assertValidBaseline(PALETTE_CLASS_BASELINE, scannedPaths, "PALETTE_CLASS_BASELINE");
    /** @type {string[]} */
    const regressions = [];

    for (const file of files) {
      const relative = path.relative(SRC_DIR, file).split(path.sep).join("/");
      const content = await readFile(file, "utf8");
      const matches = findMatchesByLine(relative, content, TAILWIND_PALETTE_CLASS_PATTERN);
      const allowed = Object.hasOwn(PALETTE_CLASS_BASELINE, relative)
        ? PALETTE_CLASS_BASELINE[relative]
        : 0;

      if (relative.startsWith(UI_PRIMITIVES_PREFIX)) {
        assert.equal(
          allowed,
          0,
          `UI primitive ${relative} must not have a non-zero palette baseline`,
        );
      }

      if (matches.length > allowed) {
        regressions.push(
          `${relative}: found ${matches.length} hardcoded Tailwind palette classes ` +
            `(baseline max: ${allowed}):\n  ${matches.join("\n  ")}`,
        );
      }
    }

    assert.deepEqual(
      regressions,
      [],
      "New hardcoded Tailwind palette classes detected (use semantic tokens from " +
        `frontend/src/app.css instead):\n${regressions.join("\n")}`,
    );
  });

  it("blocks new raw HTML controls outside src/lib/components/ui/ beyond baseline", async () => {
    const files = await listSourceFiles(SRC_DIR);
    const scannedControlPaths = new Set(
      files
        .map((file) => path.relative(SRC_DIR, file).split(path.sep).join("/"))
        .filter(
          (relative) => relative.endsWith(".svelte") && !relative.startsWith(UI_PRIMITIVES_PREFIX),
        ),
    );
    assertValidBaseline(
      RAW_HTML_CONTROL_BASELINE,
      scannedControlPaths,
      "RAW_HTML_CONTROL_BASELINE",
    );
    /** @type {string[]} */
    const regressions = [];

    for (const file of files) {
      const relative = path.relative(SRC_DIR, file).split(path.sep).join("/");
      if (!relative.endsWith(".svelte") || relative.startsWith(UI_PRIMITIVES_PREFIX)) {
        continue;
      }
      const content = await readFile(file, "utf8");
      const matches = findMatchesByLine(relative, content, RAW_HTML_CONTROL_PATTERN);
      const allowed = Object.hasOwn(RAW_HTML_CONTROL_BASELINE, relative)
        ? RAW_HTML_CONTROL_BASELINE[relative]
        : 0;

      if (matches.length > allowed) {
        regressions.push(
          `${relative}: found ${matches.length} raw HTML controls ` +
            `(baseline max: ${allowed}):\n  ${matches.join("\n  ")}`,
        );
      }
    }

    assert.deepEqual(
      regressions,
      [],
      "New raw HTML controls detected outside src/lib/components/ui/ (use shared primitives " +
        `like Button, TextInput, or SelectInput instead):\n${regressions.join("\n")}`,
    );
  });

  it("blocks bespoke sizing and border class overrides on CopyButton callers", async () => {
    const sample = [
      '<CopyButton value="x" label="Copy" variant="secondary" size="sm" class="font-mono" />',
      '<CopyButton value="x" label="Copy" class="min-h-9 border-border-default px-3 py-1.5" />',
      '<CopyButton value="x" label="Copy" class={copyButtonClass} />',
      '<CopyButton value="x" label="Copy" class="font-mono {copyButtonClass}" />',
    ].join("\n");
    assert.deepEqual(findCopyButtonClassOverrides("sample.svelte", sample), [
      "sample.svelte:2: min-h-9",
      "sample.svelte:2: border-border-default",
      "sample.svelte:2: px-3",
      "sample.svelte:2: py-1.5",
      "sample.svelte:3: class must be a plain string",
      "sample.svelte:4: class must be a plain string",
    ]);

    const files = await listSourceFiles(SRC_DIR);
    /** @type {string[]} */
    const violations = [];
    for (const file of files) {
      const relative = path.relative(SRC_DIR, file).split(path.sep).join("/");
      if (!relative.endsWith(".svelte") || relative.startsWith(UI_PRIMITIVES_PREFIX)) {
        continue;
      }
      const content = await readFile(file, "utf8");
      violations.push(...findCopyButtonClassOverrides(relative, content));
    }

    assert.deepEqual(
      violations,
      [],
      "CopyButton callers must use variant/size props instead of custom sizing or border " +
        `classes:\n${violations.join("\n")}`,
    );
  });

  it("blocks font and horizontal padding overrides on SelectInput callers", async () => {
    const sample = [
      '<SelectInput name="kind" size="sm" class="min-h-9 w-auto bg-surface">',
      '<SelectInput onchange={(event) => pick(event)} class="min-h-9 font-mono">',
      "<SelectInput",
      '  class="sm:px-4 pr-2"',
      ">",
      '<TextInput class="font-mono px-3" />',
      '<SelectInput disabled={count > 0} class="font-mono">',
    ].join("\n");
    assert.deepEqual(findSelectInputClassOverrides("sample.svelte", sample), [
      "sample.svelte:2: font-mono",
      "sample.svelte:3: px-4",
      "sample.svelte:3: pr-2",
      "sample.svelte:7: font-mono",
    ]);

    /** @type {string[]} */
    const violations = [];
    for (const file of await listSourceFiles(SRC_DIR)) {
      const relative = path.relative(SRC_DIR, file).split(path.sep).join("/");
      const content = await readFile(file, "utf8");
      violations.push(...findSelectInputClassOverrides(relative, content));
    }

    assert.deepEqual(
      violations,
      [],
      "SelectInput sets one font for every dropdown, and its padding keeps the text clear of the " +
        `chevron:\n${violations.join("\n")}`,
    );
  });

  it("restricts brand yellow accent usage to primary action controls and BrandMark", async () => {
    const files = await listSourceFiles(SRC_DIR);
    /** @type {string[]} */
    const violations = [];
    for (const file of files) {
      const relative = path.relative(SRC_DIR, file).split(path.sep).join("/");
      if (ACCENT_ALLOWED_FILES.has(relative)) {
        continue;
      }
      const content = await readFile(file, "utf8");
      violations.push(...findMatchesByLine(relative, content, ACCENT_TOKEN_PATTERN));
    }
    assert.deepEqual(
      violations,
      [],
      "Brand yellow accent tokens are reserved for primary Button actions and BrandMark:\n" +
        violations.join("\n"),
    );
  });

  it("keeps visual-system primitives and typed token constants in sync with app.css", async () => {
    const tokensPath = path.join(SRC_DIR, "lib", "visual-system.ts");
    const uiDir = path.join(SRC_DIR, "lib", "components", "ui");
    const [css, tokenSource, stateIcon, skeleton, overlaySurface, pageHeader] = await Promise.all([
      readFile(APP_CSS_PATH, "utf8"),
      readFile(tokensPath, "utf8"),
      readFile(path.join(uiDir, "StateIcon.svelte"), "utf8"),
      readFile(path.join(uiDir, "Skeleton.svelte"), "utf8"),
      readFile(path.join(uiDir, "OverlaySurface.svelte"), "utf8"),
      readFile(path.join(uiDir, "PageHeader.svelte"), "utf8"),
    ]);
    assert.match(css, /^\s*--color-accent\s*:/m);
    assert.ok(stateIcon.length > 0, "expected StateIcon.svelte to exist and be non-empty");
    assert.ok(skeleton.length > 0, "expected Skeleton.svelte to exist and be non-empty");
    assert.ok(
      overlaySurface.length > 0,
      "expected OverlaySurface.svelte to exist and be non-empty",
    );
    assert.ok(pageHeader.length > 0, "expected PageHeader.svelte to exist and be non-empty");
    assert.match(tokenSource, /COMPACT_ROW_MAX_HEIGHT_PX = 40/);
    assert.match(tokenSource, /SKELETON_DELAY_MS = 200/);
    assert.match(tokenSource, /LIFECYCLE_VISUALS/);
    for (const allowedFile of ACCENT_ALLOWED_FILES) {
      if (allowedFile === "error.html") {
        continue;
      }
      assert.ok(
        tokenSource.includes(`"${allowedFile}"`),
        `expected visual-system.ts PRIMARY_ACTION_RULE.allowedSources to list ${allowedFile}`,
      );
    }
  });

  it("blocks raw <dialog> elements and backdrop:bg-canvas/ classes outside ui/", async () => {
    const sample = [
      "<dialog open>",
      "<dialog",
      '  class="backdrop:bg-canvas/60 backdrop:backdrop-blur-[1px]"',
      "></dialog>",
      '<div class="backdrop:bg-canvas/70"></div>',
      '<OverlaySurface open={true} variant="drawer" title="Example" onClose={() => {}} />',
      '<div class="bg-surface-overlay backdrop-blur-xs"></div>',
    ].join("\n");

    assert.deepEqual(findMatchesByLine("sample.svelte", sample, RAW_DIALOG_PATTERN), [
      "sample.svelte:1: dialog",
      "sample.svelte:2: dialog",
    ]);
    assert.deepEqual(findMatchesByLine("sample.svelte", sample, BACKDROP_CANVAS_PATTERN), [
      "sample.svelte:3: backdrop:bg-canvas/60",
      "sample.svelte:5: backdrop:bg-canvas/70",
    ]);

    const files = await listSourceFiles(SRC_DIR);
    /** @type {string[]} */
    const dialogViolations = [];
    /** @type {string[]} */
    const backdropViolations = [];

    for (const file of files) {
      const relative = path.relative(SRC_DIR, file).split(path.sep).join("/");
      if (relative.startsWith(UI_PRIMITIVES_PREFIX)) {
        continue;
      }
      const content = await readFile(file, "utf8");
      if (relative.endsWith(".svelte")) {
        dialogViolations.push(...findMatchesByLine(relative, content, RAW_DIALOG_PATTERN));
      }
      backdropViolations.push(...findMatchesByLine(relative, content, BACKDROP_CANVAS_PATTERN));
    }

    assert.deepEqual(
      dialogViolations,
      [],
      "Raw <dialog> elements are forbidden outside src/lib/components/ui/ " +
        `(use OverlaySurface instead):\n${dialogViolations.join("\n")}`,
    );
    assert.deepEqual(
      backdropViolations,
      [],
      "backdrop:bg-canvas/ classes are forbidden outside src/lib/components/ui/ " +
        `(use OverlaySurface with bg-surface-overlay instead):\n${backdropViolations.join("\n")}`,
    );
  });

  it("blocks raw <table> elements outside src/lib/components/ui/", async () => {
    const sample = [
      '<table class="w-full">',
      "<table></table>",
      "<table",
      '  class="border-collapse"',
      "></table>",
      "<table-row></table-row>",
      '<DataTable variant="embedded" caption="Metrics" columns={[{ label: "Name" }]} />',
    ].join("\n");

    assert.deepEqual(findMatchesByLine("sample.svelte", sample, RAW_TABLE_PATTERN), [
      "sample.svelte:1: table",
      "sample.svelte:2: table",
      "sample.svelte:3: table",
    ]);

    const files = await listSourceFiles(SRC_DIR);
    /** @type {string[]} */
    const tableViolations = [];

    for (const file of files) {
      const relative = path.relative(SRC_DIR, file).split(path.sep).join("/");
      if (!relative.endsWith(".svelte") || relative.startsWith(UI_PRIMITIVES_PREFIX)) {
        continue;
      }
      const content = await readFile(file, "utf8");
      tableViolations.push(...findMatchesByLine(relative, content, RAW_TABLE_PATTERN));
    }

    assert.deepEqual(
      tableViolations,
      [],
      "Raw <table> elements are forbidden outside src/lib/components/ui/ " +
        `(use DataTable instead):\n${tableViolations.join("\n")}`,
    );
  });
});
