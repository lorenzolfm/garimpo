import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let LoopForm;
/** @type {typeof import("../src/lib/loops")} */
let loops;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  LoopForm = (await vite.ssrLoadModule("/src/lib/components/loops/LoopForm.svelte")).default;
  loops = /** @type {typeof loops} */ (await vite.ssrLoadModule("/src/lib/loops.ts"));
});

after(async () => {
  if (vite !== undefined) {
    await vite.close();
  }
});

/** @param {Partial<import("../src/lib/loops").LoopSettingsView>} [overrides] */
function makeSettings(overrides = {}) {
  return {
    name: "Parity",
    objective: "Check checkout latency.",
    cadence: /** @type {const} */ ("daily"),
    reads: /** @type {import("../src/lib/loops").LoopReadName[]} */ (["runs", "signals"]),
    runsPerWeekMax: 3,
    tokensPerWeekMax: 5_000_000,
    pageUrl: null,
    template: "competitor-parity",
    tour: [
      { url: "https://shop.example/", label: "Home", isCompetitor: false },
      { url: "https://shop.example/cart", label: "Cart", isCompetitor: false },
      { url: "https://rival.example/", label: "Rival", isCompetitor: true },
    ],
    ...overrides,
  };
}

/** @param {string} value */
function escapeRegExp(value) {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** @param {string} body @param {string} id */
function findInputById(body, id) {
  const match = body.match(new RegExp(`<input[^>]*\\bid="${escapeRegExp(id)}"[^>]*>`));
  assert.ok(match, `expected <input id="${id}"> to be rendered`);
  return match[0];
}

/** @param {string} body @param {string} id */
function findButtonById(body, id) {
  const match = body.match(new RegExp(`<button[^>]*\\bid="${escapeRegExp(id)}"[^>]*>`));
  assert.ok(match, `expected <button id="${id}"> to be rendered`);
  return match[0];
}

const DISABLED_ATTR = /\sdisabled(?=[\s=/>])/;

describe("LoopForm", () => {
  it("renders initial objective, cadence, reads, and deterministic tour URL input IDs", () => {
    const { body } = render(LoopForm, {
      props: {
        action: "?/save",
        settings: makeSettings(),
        pages: "needed_with_competitors",
        submitLabel: "Save",
      },
    });

    assert.match(body, /<textarea[^>]*name="objective"[^>]*>Check checkout latency\.<\/textarea>/);

    const selectMatch = body.match(/<select[^>]*name="cadence"[^>]*>[\s\S]*?<\/select>/);
    assert.ok(selectMatch, "expected cadence <select> to be rendered");
    const selectHtml = selectMatch[0];
    assert.match(selectHtml, /<option[^>]*value="daily"[^>]*selected/);
    assert.doesNotMatch(selectHtml, /<option[^>]*value="weekly"[^>]*selected/);
    assert.doesNotMatch(selectHtml, /<option[^>]*value="manual"[^>]*selected/);

    const readInputs = [...body.matchAll(/<input[^>]*name="reads"[^>]*>/g)].map((m) => m[0]);
    assert.equal(readInputs.length, loops.LOOP_READS.length);
    for (const read of loops.LOOP_READS) {
      const input = readInputs.find((tag) => tag.includes(`value="${read.id}"`));
      assert.ok(input, `expected checkbox for read "${read.id}"`);
      const expectedChecked = read.id === "runs" || read.id === "signals";
      assert.equal(
        /\bchecked\b/.test(input),
        expectedChecked,
        `expected read "${read.id}" checked=${expectedChecked}`,
      );
    }

    const addOwnMatch = body.match(/\bid="([^"]+)-add-own"/);
    assert.ok(addOwnMatch, "expected Add page button ID");
    const prefix = addOwnMatch[1];

    const ownUrl1Id = `${prefix}-own-url-1`;
    const ownUrl2Id = `${prefix}-own-url-2`;
    const compUrl3Id = `${prefix}-comp-url-3`;

    assert.match(body, new RegExp(`<label for="${escapeRegExp(ownUrl1Id)}"`));
    assert.match(findInputById(body, ownUrl1Id), /value="https:\/\/shop\.example\/"/);
    assert.match(findInputById(body, ownUrl2Id), /value="https:\/\/shop\.example\/cart"/);
    assert.match(body, new RegExp(`<label for="${escapeRegExp(compUrl3Id)}"`));
    assert.match(findInputById(body, compUrl3Id), /value="https:\/\/rival\.example\/"/);

    assert.doesNotMatch(findButtonById(body, `${prefix}-add-own`), DISABLED_ATTR);
    assert.doesNotMatch(findButtonById(body, `${prefix}-add-competitor`), DISABLED_ATTR);
  });

  it("disables both Add buttons at TOUR_PAGES_MAX while keeping tour URL inputs enabled", () => {
    const tour = [
      { url: "https://shop.example/", label: "Home", isCompetitor: false },
      ...Array.from({ length: loops.TOUR_PAGES_MAX - 1 }, (_, index) => ({
        url: `https://rival.example/${index + 1}`,
        label: `Rival ${index + 1}`,
        isCompetitor: true,
      })),
    ];

    const { body } = render(LoopForm, {
      props: {
        action: "?/save",
        settings: makeSettings({ tour }),
        pages: "needed_with_competitors",
        submitLabel: "Save",
      },
    });

    assert.match(body, new RegExp(`${loops.TOUR_PAGES_MAX} / ${loops.TOUR_PAGES_MAX}`));

    const addOwnMatch = body.match(/\bid="([^"]+)-add-own"/);
    assert.ok(addOwnMatch, "expected Add page button ID");
    const prefix = addOwnMatch[1];

    assert.match(findButtonById(body, `${prefix}-add-own`), DISABLED_ATTR);
    assert.match(findButtonById(body, `${prefix}-add-competitor`), DISABLED_ATTR);

    const ownInput = findInputById(body, `${prefix}-own-url-1`);
    assert.doesNotMatch(ownInput, DISABLED_ATTR);
    for (let id = 2; id <= loops.TOUR_PAGES_MAX; id += 1) {
      const compInput = findInputById(body, `${prefix}-comp-url-${id}`);
      assert.doesNotMatch(compInput, DISABLED_ATTR);
    }
  });

  it("snapshots objective, cadence, and reads in local $state with two-way bindings", () => {
    const source = readFileSync("src/lib/components/loops/LoopForm.svelte", "utf8");

    assert.match(source, /let objective = \$state\(untrack\(\(\) => settings\.objective\)\)/);
    assert.match(
      source,
      /let cadence = \$state<LoopCadenceName>\(untrack\(\(\) => settings\.cadence\)\)/,
    );
    assert.match(source, /let reads = \$state<Record<LoopReadName, boolean>>\(\s*untrack\(/);

    assert.match(source, /<TextareaInput[\s\S]*?name="objective"[\s\S]*?bind:value=\{objective\}/);
    assert.match(source, /<SelectInput[^>]*name="cadence"[^>]*bind:value=\{cadence\}/);
    assert.match(
      source,
      /<CheckboxInput[\s\S]*?name="reads"[\s\S]*?bind:checked=\{reads\[read\.id\]\}/,
    );

    assert.doesNotMatch(source, /value=\{settings\.objective\}/);
    assert.doesNotMatch(source, /value=\{settings\.cadence\}/);
    assert.doesNotMatch(source, /checked=\{settings\.reads\.includes\(/);
  });

  it("focuses enabled tour URL inputs when adding and removing rows at TOUR_PAGES_MAX", () => {
    const source = readFileSync("src/lib/components/loops/LoopForm.svelte", "utf8");

    const addFn = source.match(/async function addTourRow\([\s\S]*?\n  \}/);
    assert.ok(addFn, "expected async addTourRow");
    assert.match(addFn[0], /await tick\(\);/);
    assert.match(
      addFn[0],
      /document\.getElementById\(tourUrlInputId\(isCompetitor, row\.id\)\)\?\.focus\(\);/,
    );

    const removeFn = source.match(/async function removeTourRow\([\s\S]*?\n  \}/);
    assert.ok(removeFn, "expected async removeTourRow");
    assert.match(removeFn[0], /clearedRequired[\s\S]*?tourUrlInputId\(\s*isCompetitor,\s*rowId/);
    assert.match(removeFn[0], /next\.length > 0[\s\S]*?tourUrlInputId\(\s*isCompetitor,\s*next\[/);
    assert.match(removeFn[0], /isCompetitor\s*\?\s*addCompetitorId\s*:\s*addOwnId/);
    assert.match(
      removeFn[0],
      /await tick\(\);\s*document\.getElementById\(focusId\)\?\.focus\(\);/,
    );
  });
});
