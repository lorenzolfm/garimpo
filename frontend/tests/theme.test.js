import assert from "node:assert/strict";
import { readdir, readFile } from "node:fs/promises";
import path from "node:path";
import { after, before, describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { parse } from "svelte/compiler";
import { startFakeGarimpo } from "./fake-garimpo.js";
import {
  contrast,
  difference,
  hueDistance,
  over,
  readTokens,
  resolveColor,
  THEMES,
  toHex,
} from "./theme-colors.js";

/**
 * @typedef {import("./theme-colors.js").Color} Color
 * @typedef {import("./theme-colors.js").Theme} Theme
 */

const SRC_DIR = fileURLToPath(new URL("../src/", import.meta.url));
const TEXT_RATIO_MIN = 4.5;
const MARK_RATIO_MIN = 3;

const SITE_PALETTE = {
  "--ink": "#17120e",
  "--cream": "#fff2d2",
  "--yellow": "#f7c93d",
  "--aqua": "#86cdc4",
  "--pink": "#f59cab",
  "--green": "#a5cc63",
};
const SURFACES = ["canvas", "surface", "surface-header", "surface-elevated"];
const STATES = [
  "status-ok",
  "status-error",
  "status-warning",
  "status-missed",
  "status-info",
  "status-neutral",
  "category",
];
const FOREGROUNDS = ["fg-primary", "fg-secondary", "fg-muted"];
const CHART_COLORS = ["aqua", "orange", "green", "pink", "violet", "blue", "neutral"];

const tokens = await readTokens();

/**
 * @param {string} name
 * @param {Theme} theme
 */
const color = (name, theme) => resolveColor(tokens, `var(--color-${name})`, theme);

/**
 * @param {string} name
 * @param {Theme} theme
 */
const palette = (name, theme = "light") => resolveColor(tokens, `var(--${name})`, theme);

/**
 * Every plain background of a page: the surfaces, and the faint tint that some boxes put on them.
 * @param {Theme} theme
 * @returns {[name: string, color: Color][]}
 */
function backgrounds(theme) {
  return SURFACES.flatMap((name) => {
    const surface = color(name, theme);
    return /** @type {[string, Color][]} */ ([
      [name, surface],
      [`surface-subtle on ${name}`, over(color("surface-subtle", theme), surface)],
    ]);
  });
}

/**
 * @param {string} what
 * @param {Color} mark
 * @param {string} where
 * @param {Color} background
 * @param {number} ratioMin
 * @returns {string[]} what is too faint
 */
function faint(what, mark, where, background, ratioMin) {
  const shown = over(mark, background);
  const ratio = contrast(shown, background);
  return ratio >= ratioMin
    ? []
    : [`${what} (${toHex(shown)}) on ${where} (${toHex(background)}): ${ratio.toFixed(2)}:1`];
}

/** @returns {Promise<{ name: string; content: string }[]>} */
async function sources() {
  const names = await readdir(SRC_DIR, { recursive: true });
  const read = names
    .map((name) => name.split(path.sep).join("/"))
    .filter((name) => /\.(?:svelte|ts)$/.test(name) && !name.startsWith("lib/proto/"))
    .sort()
    .map(async (name) => ({ name, content: await readFile(path.join(SRC_DIR, name), "utf8") }));
  const files = await Promise.all(read);
  assert.ok(files.length > 100, `only ${files.length} source files`);
  return files;
}

describe("theme", () => {
  it("has the site's palette and builds every token from colors for light and for dark", () => {
    for (const [name, value] of Object.entries(SITE_PALETTE)) {
      assert.equal(tokens.get(name), value, name);
    }
    for (const [name, value] of tokens) {
      if (!name.startsWith("--color-")) continue;
      assert.match(value, /^light-dark\(.*\)$/, `${name} has one value for both themes`);
      if (!name.startsWith("--color-chart-")) {
        assert.doesNotMatch(value, /#|\brgba?\(/, `${name} must come from the palette`);
      }
    }
  });

  it("is ink on cream in light and cream on ink in dark, and every gray is warm", () => {
    for (const [theme, paper, text] of /** @type {const} */ ([
      ["light", "cream", "ink"],
      ["dark", "ink", "cream"],
    ])) {
      assert.deepEqual(color("canvas", theme), palette(paper));
      assert.deepEqual(color("fg-primary", theme), palette(text));
      const grays = [...tokens.keys()]
        .map((name) => name.replace("--color-", ""))
        .filter((name) => /^(?:canvas|surface|border|fg-|status-neutral|chart-neutral)/.test(name));
      assert.ok(grays.length >= 15, `only ${grays.length} grays`);
      for (const name of grays) {
        const [red, green, blue] = color(name, theme);
        assert.ok(red >= green && green > blue, `${name} is not warm in ${theme}`);
      }
    }
  });

  it("keeps the states apart and close to the site color that each comes from", () => {
    const origins = { "status-ok": "green", "status-info": "aqua", category: "pink" };
    for (const theme of THEMES) {
      for (const part of ["dot", "text"]) {
        for (const [state, origin] of Object.entries(origins)) {
          const distance = hueDistance(color(`${state}-${part}`, theme), palette(origin));
          assert.ok(distance <= 16, `${state}-${part} is ${distance} degrees from ${origin}`);
        }
        const marks = STATES.map((state) => `${state}-${part}`).map((name) => ({
          name,
          value: color(name, theme),
        }));
        marks.push({ name: "the brand yellow", value: palette("yellow") });
        for (const [index, first] of marks.entries()) {
          for (const second of marks.slice(index + 1)) {
            const apart = difference(first.value, second.value);
            const pair = `${first.name} and ${second.name} in ${theme}: ${apart.toFixed(1)}`;
            assert.ok(apart >= 5, pair);
            if (part === "dot") assert.ok(apart >= 9, pair);
          }
        }
      }
      const warning = color("status-warning-dot", theme);
      assert.ok(hueDistance(warning, palette("yellow")) >= 25, "the warning looks like the brand");
      const error = color("status-error-dot", theme);
      assert.ok(hueDistance(error, palette("pink")) >= 18, "the error looks like the category");
    }
  });

  for (const theme of THEMES) {
    it(`has readable text on every background in ${theme}`, () => {
      const plain = backgrounds(theme);
      const tinted = STATES.flatMap((state) =>
        SURFACES.map((name) => ({
          state,
          name: `${state}-bg on ${name}`,
          background: over(color(`${state}-bg`, theme), color(name, theme)),
        })),
      );
      const problems = [
        ...FOREGROUNDS.flatMap((text) => [
          ...plain.flatMap(([name, background]) =>
            faint(text, color(text, theme), name, background, TEXT_RATIO_MIN),
          ),
          ...tinted.flatMap(({ name, background }) =>
            faint(text, color(text, theme), name, background, TEXT_RATIO_MIN),
          ),
        ]),
        ...STATES.flatMap((state) => {
          const text = color(`${state}-text`, theme);
          return [
            ...plain.flatMap(([name, background]) =>
              faint(`${state}-text`, text, name, background, TEXT_RATIO_MIN),
            ),
            ...tinted
              .filter((tint) => tint.state === state)
              .flatMap(({ name, background }) =>
                faint(`${state}-text`, text, name, background, TEXT_RATIO_MIN),
              ),
          ];
        }),
        ...["accent", "accent-hover"].flatMap((fill) =>
          faint(
            "accent-text",
            color("accent-text", theme),
            fill,
            color(fill, theme),
            TEXT_RATIO_MIN,
          ),
        ),
      ];
      assert.deepEqual(problems, []);
    });

    it(`has readable text wherever an element sets its own background in ${theme}`, async () => {
      /** @type {Map<string, string>} */
      const pairs = new Map();
      for (const { name, content } of await sources()) {
        for (const [, classes] of content.matchAll(/["'`]([^"'`]*)["'`]/g)) {
          const words = classes.split(/\s+/);
          const fills = words.filter((word) => /^bg-[a-z-]+(?:\/\d+)?$/.test(word));
          const texts = words.filter((word) => /^text-[a-z-]+$/.test(word));
          for (const fill of fills) for (const text of texts) pairs.set(`${fill} ${text}`, name);
        }
      }
      /** @type {string[]} */
      const problems = [];
      let checked = 0;
      for (const [pair, file] of pairs) {
        const [fill, text] = pair.split(" ").map((word) => word.replace(/^(?:bg|text)-/, ""));
        const [background, share] = fill.split("/");
        if (!tokens.has(`--color-${background}`) || !tokens.has(`--color-${text}`)) continue;
        checked += 1;
        const [red, green, blue, alpha] = color(background, theme);
        for (const [name, surface] of backgrounds(theme)) {
          const shown = over([red, green, blue, (alpha * Number(share ?? 100)) / 100], surface);
          const where = `${fill} on ${name} in ${file}`;
          problems.push(...faint(text, color(text, theme), where, shown, TEXT_RATIO_MIN));
        }
      }
      assert.ok(checked >= 20, `only ${checked} pairs of text and background`);
      assert.deepEqual(problems, []);
    });

    it(`shows the borders of controls, the focus ring and the dots in ${theme}`, () => {
      const plain = backgrounds(theme);
      /** @type {string[]} */
      const problems = [];
      for (const [name, surface] of plain) {
        for (const line of ["fg-primary", "fg-secondary", "accent-border"]) {
          problems.push(...faint(line, color(line, theme), name, surface, MARK_RATIO_MIN));
        }
        for (const chart of CHART_COLORS) {
          const mark = color(`chart-${chart}`, theme);
          problems.push(...faint(`chart-${chart}`, mark, name, surface, MARK_RATIO_MIN));
        }
        for (const state of STATES) {
          const dot = color(`${state}-dot`, theme);
          problems.push(...faint(`${state}-dot`, dot, name, surface, MARK_RATIO_MIN));
          const tint = over(color(`${state}-bg`, theme), surface);
          const where = `${state}-bg on ${name}`;
          problems.push(...faint(`${state}-dot`, dot, where, tint, MARK_RATIO_MIN));
        }
        for (const [inside, fill] of plain) {
          const border = over(color("border-control", theme), fill);
          const where = `${name}, around ${inside}`;
          problems.push(...faint("border-control", border, where, surface, MARK_RATIO_MIN));
        }
      }
      assert.deepEqual(problems, []);
    });
  }

  it("gives every control a border that shows", async () => {
    const controls = /^(?:a|button|input|select|textarea|Button|\w+Input)$/;
    const stateVariant = "(?:(?:hover|focus|focus-visible|focus-within):)*";
    const isFaint = new RegExp(
      `(?<![\\w-])${stateVariant}border-border-(?:subtle|default|strong)(?![\\w-])`,
    );
    const isStatusBorder = new RegExp(
      `(?<![\\w-])${stateVariant}border-status-[a-z-]+-border(?:/\\d+)?(?![\\w-])`,
    );

    /**
     * @param {any} node
     * @param {string} attrName
     */
    const getAttr = (node, attrName) =>
      node.attributes?.find(
        (/** @type {any} */ attr) => attr.type === "Attribute" && attr.name === attrName,
      );

    /**
     * @param {string} name
     * @param {string} content
     * @returns {{ checked: number; problems: string[] }}
     */
    const inspectControlBorders = (name, content) => {
      const { fragment, instance } = parse(content, { modern: true });
      /** @type {Map<string, string>} */
      const constants = new Map();
      for (const { type, declarations } of /** @type {any[]} */ (instance?.content.body ?? [])) {
        if (type !== "VariableDeclaration") continue;
        for (const { id, start, end } of declarations) {
          if (id.type === "Identifier") constants.set(id.name, content.slice(start, end));
        }
      }

      /** @param {any} node */
      const resolveClasses = (node) => {
        const attribute = getAttr(node, "class");
        if (!attribute) return null;
        const written = content.slice(attribute.start, attribute.end);
        const named = written.match(/\w+/g)?.map((word) => constants.get(word) ?? "") ?? [];
        return { attribute, classes: [written, ...named].join(" ") };
      };

      /** @param {any} node */
      const isHiddenInput = (node) => {
        if (node.name !== "input") return false;
        const typeAttr = getAttr(node, "type");
        if (!typeAttr) return false;
        return /["']hidden["']/.test(content.slice(typeAttr.start, typeAttr.end));
      };

      /** @param {any} wrapper */
      const wrapsBorderlessControl = (wrapper) => {
        let found = false;
        /** @param {any} node */
        const walk = (node) => {
          if (found || node === null || typeof node !== "object") return;
          if (Array.isArray(node)) return node.forEach(walk);
          if (node.type === "RegularElement") {
            const isChildControl =
              node.name === "button" ||
              (node.name === "input" && !isHiddenInput(node)) ||
              Boolean(getAttr(node, "aria-pressed"));
            if (isChildControl) {
              const classes = resolveClasses(node)?.classes ?? "";
              const isSrOnly = /(?<![\w-])sr-only(?![\w-])/.test(classes);
              const hasOwnBorder = /(?<![\w-])border(?![\w-])/.test(classes);
              if (isSrOnly || !hasOwnBorder) found = true;
            }
            return;
          }
          if (node.type === "Component") return;
          for (const [key, child] of Object.entries(node)) {
            if (key !== "loc" && key !== "attributes") walk(child);
          }
        };
        walk(wrapper.fragment);
        return found;
      };

      /** @type {string[]} */
      const problems = [];
      let checked = 0;

      /** @param {any} node */
      const visit = (node) => {
        if (node === null || typeof node !== "object") return;
        if (Array.isArray(node)) return node.forEach(visit);
        const isDirect =
          ["RegularElement", "Component"].includes(node.type) && controls.test(node.name);
        const isWrapper =
          node.type === "RegularElement" && !isDirect && wrapsBorderlessControl(node);
        if (isDirect || isWrapper) {
          const resolved = resolveClasses(node);
          if (resolved) {
            checked += 1;
            const { attribute, classes } = resolved;
            const dividesOnly = /(?<![\w-])border-[trblxy](?![\w-])/.test(classes);
            if (!dividesOnly) {
              const line = content.slice(0, attribute.start).split("\n").length;
              if (isFaint.test(classes)) {
                problems.push(`${name}:${line}: <${node.name}> needs border-border-control`);
              }
              if (isStatusBorder.test(classes)) {
                problems.push(`${name}:${line}: <${node.name}> needs border-status-*-dot`);
              }
            }
          }
        }
        for (const [key, child] of Object.entries(node)) if (key !== "loc") visit(child);
      };
      visit(fragment);
      return { checked, problems };
    };

    const fixture = [
      '<button type="button" class="border border-status-error-border">Job</button>',
      '<Button variant="secondary" class="hover:border-status-error-border">Cancel</Button>',
      '<label class="border border-status-info-border">' +
        '<input type="radio" class="sr-only" /></label>',
      '<div class="inline-flex border border-border-default">' +
        '<button type="button" aria-pressed="false">Pause</button></div>',
      '<div role="status" class="border border-status-error-border">Static alert</div>',
      '<label class="border border-border-subtle">' +
        '<input type="checkbox" class="border border-border-control" /></label>',
    ].join("\n");
    assert.deepEqual(inspectControlBorders("fixture.svelte", fixture).problems, [
      "fixture.svelte:1: <button> needs border-status-*-dot",
      "fixture.svelte:2: <Button> needs border-status-*-dot",
      "fixture.svelte:3: <label> needs border-status-*-dot",
      "fixture.svelte:4: <div> needs border-border-control",
    ]);

    /** @type {string[]} */
    const problems = [];
    let checked = 0;
    for (const { name, content } of await sources()) {
      if (!name.endsWith(".svelte")) continue;
      const result = inspectControlBorders(name, content);
      checked += result.checked;
      problems.push(...result.problems);
    }
    assert.ok(checked > 200, `only ${checked} controls with classes`);
    assert.deepEqual(problems, []);
  });

  it("names only colors that app.css has", async () => {
    const names = (await sources()).flatMap(({ name, content }) =>
      [...content.matchAll(/var\((--color-[\w-]+)/g)].map(([, token]) => ({ name, token })),
    );
    assert.ok(names.length > 20, `only ${names.length} colors by name`);
    assert.deepEqual(
      names.filter(({ token }) => !tokens.has(token)),
      [],
    );
  });

  it("keeps yellow for the primary button and the logo", async () => {
    const allowed = [
      "lib/components/BrandMark.svelte",
      "lib/components/ui/Button.svelte",
      "routes/+error.svelte",
    ];
    const yellow = /(?<![\w-])[a-z]+-accent(?:-[a-z]+)?(?![\w-])|--color-accent|--yellow/;
    const files = await sources();
    const found = files.filter(({ content }) => yellow.test(content)).map(({ name }) => name);
    assert.deepEqual(found, allowed);
    const [mark, button, error] = allowed.map((name) => {
      const file = files.find((source) => source.name === name);
      assert.ok(file !== undefined);
      return file.content;
    });
    assert.match(mark, /fill-accent/);
    for (const content of [button, error]) {
      assert.match(content, /border-accent-border\s+bg-accent[^;]*text-accent-text/);
      assert.doesNotMatch(content, /text-accent(?!-text)/);
    }
  });

  it("takes every color from the tokens, except the ones of logs and of the QR code", async () => {
    const allowed = ["lib/ansi.ts", "routes/admin/totp/+page.svelte"];
    const literal = /#[0-9a-f]{6}\b|\brgba?\(/i;
    const found = (await sources())
      .filter(({ content }) => literal.test(content))
      .map(({ name }) => name);
    assert.deepEqual(found, allowed);
  });
});

describe("page head", () => {
  /** @type {Awaited<ReturnType<typeof startFakeGarimpo>>} */
  let garimpo;

  before(async () => {
    garimpo = await startFakeGarimpo();
    const admin = await garimpo.vite.ssrLoadModule("/src/lib/proto/garimpo/admin/v1/admin.ts");
    garimpo.register(admin.AdminService, () => ({ publicId: "admin", totpEnabled: true }));
  });

  after(() => garimpo.stop());

  const iconLink = '<link rel="icon" type="image/svg+xml" href="/favicon.svg" />';

  /** @param {string} html */
  function themeColors(html) {
    const meta =
      /<meta name="theme-color" content="(#[0-9a-f]{6})" media="\(prefers-color-scheme: (\w+)\)"/;
    const metas = [...html.matchAll(new RegExp(meta, "g"))];
    return Object.fromEntries(metas.map(([, value, theme]) => [theme, value]));
  }

  it("has the site's favicon, unchanged", async () => {
    const [ours, site] = await Promise.all(
      ["../static/favicon.svg", "../../site/favicon.svg"].map((file) =>
        readFile(new URL(file, import.meta.url), "utf8"),
      ),
    );
    assert.equal(ours, site);
    const mark = await readFile(path.join(SRC_DIR, "lib/components/BrandMark.svelte"), "utf8");
    /** @param {string} svg */
    const outlines = (svg) => [...svg.matchAll(/ d="([^"]+)"/g)].map(([, outline]) => outline);
    assert.equal(outlines(site).length, 5);
    assert.deepEqual(outlines(mark), outlines(site));
  });

  it("shows the icon without signing in, on the login page and on an error page", async () => {
    const icon = await fetch(`${garimpo.origin}/favicon.svg`, { redirect: "manual" });
    assert.equal(icon.status, 200);
    assert.match(icon.headers.get("content-type") ?? "", /^image\/svg\+xml/);
    assert.match(await icon.text(), /^<svg /);

    const login = await fetch(`${garimpo.origin}/login`, { redirect: "manual" });
    assert.equal(login.status, 200);
    assert.ok((await login.text()).includes(iconLink));

    const missing = await garimpo.page("/no-such-page");
    assert.equal(missing.status, 404);
    assert.ok(missing.body.includes(iconLink));
    assert.match(missing.body, /<header[^>]*>.*<svg viewBox="0 0 48 48".*garimpo.*<\/header>/s);
  });

  it("colors the browser like the header", async () => {
    const [app, layout] = await Promise.all(
      ["app.html", "routes/+layout.svelte"].map((name) =>
        readFile(path.join(SRC_DIR, name), "utf8"),
      ),
    );
    const [, share] = /<header[^>]*bg-surface-header\/(\d+)/.exec(layout) ?? [];
    assert.ok(share !== undefined, "the header has no background");
    const expected = THEMES.map((theme) => {
      const [red, green, blue] = color("surface-header", theme);
      const header = over([red, green, blue, Number(share) / 100], color("canvas", theme));
      return [theme, toHex(header)];
    });
    assert.deepEqual(themeColors(app), Object.fromEntries(expected));
  });

  it("gives the fallback error page the same icon and colors", async () => {
    const html = await readFile(path.join(SRC_DIR, "error.html"), "utf8");
    assert.ok(html.includes(iconLink));
    assert.deepEqual(themeColors(html), {
      light: SITE_PALETTE["--cream"],
      dark: SITE_PALETTE["--ink"],
    });
    const hexes = new Set(html.match(/#[0-9a-f]{6}\b/g));
    const { "--ink": ink, "--cream": cream, "--yellow": yellow } = SITE_PALETTE;
    assert.deepEqual([...hexes].sort(), [ink, yellow, cream].sort());
    assert.doesNotMatch(html, /rgba?\(/);
  });
});

describe("log colors", () => {
  /** @type {import("vite").ViteDevServer} */
  let vite;
  /** @type {typeof import("../src/lib/ansi")} */
  let ansi;

  before(async () => {
    const { createServer } = await import("vite");
    vite = await createServer({
      logLevel: "error",
      server: { middlewareMode: true, hmr: false, ws: false },
      appType: "custom",
    });
    ansi = /** @type {typeof ansi} */ (await vite.ssrLoadModule("/src/lib/ansi.ts"));
  });

  after(() => vite.close());

  it("reads all ANSI colors on the log's background", () => {
    const background = color("canvas", "dark");
    const black = 0;
    for (let index = 0; index < 16; index += 1) {
      const hex = ansi.ansi256Color(index);
      assert.ok(hex !== null);
      const ratio = contrast(resolveColor(tokens, hex, "dark"), background);
      const ratioMin = index === black ? 2.3 : TEXT_RATIO_MIN;
      assert.ok(ratio >= ratioMin, `ANSI color ${index} is ${ratio.toFixed(2)}:1 on the log`);
    }
  });
});
