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
/** @type {typeof import("../src/lib/components/loops/loop-ui")} */
let loopUi;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  LoopForm = (await vite.ssrLoadModule("/src/lib/components/loops/LoopForm.svelte")).default;
  loops = /** @type {typeof loops} */ (await vite.ssrLoadModule("/src/lib/loops.ts"));
  loopUi = /** @type {typeof loopUi} */ (
    await vite.ssrLoadModule("/src/lib/components/loops/loop-ui.ts")
  );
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
  it("renders initial settings and deterministic tour URL input IDs", () => {
    const { body } = render(LoopForm, {
      props: {
        action: "?/save",
        settings: makeSettings(),
        pages: "needed_with_competitors",
        submitLabel: "Save",
      },
    });

    assert.match(body, /<input[^>]*name="name"[^>]*value="Parity"/);
    assert.match(body, /<textarea[^>]*name="objective"[^>]*>Check checkout latency\.<\/textarea>/);
    assert.match(body, /<input[^>]*name="runs_per_week_max"[^>]*value="3"/);
    assert.match(body, /<input[^>]*name="tokens_per_week_max"[^>]*value="5000000"/);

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

    const ownUrl1Id = loopUi.tourUrlInputId(prefix, "own", 1);
    const ownUrl2Id = loopUi.tourUrlInputId(prefix, "own", 2);
    const compUrl3Id = loopUi.tourUrlInputId(prefix, "competitor", 3);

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

    const ownInput = findInputById(body, loopUi.tourUrlInputId(prefix, "own", 1));
    assert.doesNotMatch(ownInput, DISABLED_ATTR);
    for (let id = 2; id <= loops.TOUR_PAGES_MAX; id += 1) {
      const compInput = findInputById(body, loopUi.tourUrlInputId(prefix, "competitor", id));
      assert.doesNotMatch(compInput, DISABLED_ATTR);
    }
  });

  it("does not bind editable LoopForm controls directly to reactive settings props", () => {
    const source = readFileSync("src/lib/components/loops/LoopForm.svelte", "utf8");
    const editableFields = [
      "name",
      "objective",
      "pageUrl",
      "cadence",
      "runsPerWeekMax",
      "tokensPerWeekMax",
      "reads",
    ];
    for (const field of editableFields) {
      assert.doesNotMatch(
        source,
        new RegExp(`\\b(?:defaultValue|value|checked)=\\{settings\\.${field}\\b`),
        `expected editable field "${field}" to be snapshotted in local state`,
      );
    }
  });

  it("builds exhaustive reads selection maps and rejects unknown reads", () => {
    assert.deepEqual(loopUi.readsSelectionFrom(["runs", "signals"]), {
      runs: true,
      job_logs: false,
      tests: false,
      signals: true,
      insights: false,
    });
    assert.deepEqual(loopUi.readsSelectionFrom([]), {
      runs: false,
      job_logs: false,
      tests: false,
      signals: false,
      insights: false,
    });
    assert.throws(
      () => loopUi.readsSelectionFrom(/** @type {any} */ (["unknown"])),
      /Invariant violation/,
    );
  });

  it("validates tour URL input IDs", () => {
    assert.equal(loopUi.tourUrlInputId("f1", "own", 1), "f1-own-url-1");
    assert.equal(loopUi.tourUrlInputId("f1", "competitor", 4), "f1-comp-url-4");
    assert.throws(() => loopUi.tourUrlInputId("", "own", 1), /Invariant violation/);
    assert.throws(() => loopUi.tourUrlInputId("f1", "own", 0), /Invariant violation/);
    assert.throws(() => loopUi.tourUrlInputId("f1", "own", 1.5), /Invariant violation/);
  });

  it("adds tour rows up to TOUR_PAGES_MAX and focuses the new URL input", () => {
    const own = [{ id: 1, url: "https://shop.example/", label: "Home" }];
    const competitors = Array.from({ length: loops.TOUR_PAGES_MAX - 2 }, (_, index) => ({
      id: index + 2,
      url: `https://rival.example/${index + 1}`,
      label: `Rival ${index + 1}`,
    }));

    const atCap = loopUi.addTourRowTo(own, competitors, "competitor", loops.TOUR_PAGES_MAX);
    assert.ok(atCap !== null);
    assert.equal(atCap.ownRows.length, 1);
    assert.equal(atCap.competitorRows.length, loops.TOUR_PAGES_MAX - 1);
    assert.deepEqual(atCap.focus, {
      kind: "row",
      section: "competitor",
      rowId: loops.TOUR_PAGES_MAX,
    });

    assert.equal(
      loopUi.addTourRowTo(atCap.ownRows, atCap.competitorRows, "own", loops.TOUR_PAGES_MAX + 1),
      null,
    );
    assert.throws(() => loopUi.addTourRowTo(own, competitors, "own", 1), /Invariant violation/);
    assert.throws(() => loopUi.addTourRowTo(own, competitors, "own", 0), /Invariant violation/);
  });

  it("removes or clears tour rows and resolves an enabled focus target", () => {
    const ownOne = [{ id: 1, url: "https://shop.example/", label: "Home" }];
    const compSeven = Array.from({ length: loops.TOUR_PAGES_MAX - 1 }, (_, index) => ({
      id: index + 2,
      url: `https://rival.example/${index + 1}`,
      label: `Rival ${index + 1}`,
    }));

    const clearedAtCap = loopUi.removeTourRowFrom(ownOne, compSeven, "own", 1, true);
    assert.ok(clearedAtCap !== null);
    assert.deepEqual(clearedAtCap.ownRows, [{ id: 1, url: "", label: "" }]);
    assert.deepEqual(clearedAtCap.focus, { kind: "row", section: "own", rowId: 1 });

    const threeOwn = [
      { id: 1, url: "https://shop.example/1", label: "One" },
      { id: 2, url: "https://shop.example/2", label: "Two" },
      { id: 3, url: "https://shop.example/3", label: "Three" },
    ];

    const removedFirst = loopUi.removeTourRowFrom(threeOwn, [], "own", 1, true);
    assert.ok(removedFirst !== null);
    assert.deepEqual(
      removedFirst.ownRows.map((row) => row.id),
      [2, 3],
    );
    assert.deepEqual(removedFirst.focus, { kind: "row", section: "own", rowId: 2 });

    const removedMiddle = loopUi.removeTourRowFrom(threeOwn, [], "own", 2, true);
    assert.ok(removedMiddle !== null);
    assert.deepEqual(
      removedMiddle.ownRows.map((row) => row.id),
      [1, 3],
    );
    assert.deepEqual(removedMiddle.focus, { kind: "row", section: "own", rowId: 3 });

    const removedLast = loopUi.removeTourRowFrom(threeOwn, [], "own", 3, true);
    assert.ok(removedLast !== null);
    assert.deepEqual(
      removedLast.ownRows.map((row) => row.id),
      [1, 2],
    );
    assert.deepEqual(removedLast.focus, { kind: "row", section: "own", rowId: 2 });

    const removedOnlyOptional = loopUi.removeTourRowFrom(ownOne, [], "own", 1, false);
    assert.ok(removedOnlyOptional !== null);
    assert.deepEqual(removedOnlyOptional.ownRows, []);
    assert.deepEqual(removedOnlyOptional.focus, { kind: "add", section: "own" });

    const ownEight = Array.from({ length: loops.TOUR_PAGES_MAX }, (_, index) => ({
      id: index + 1,
      url: `https://shop.example/${index + 1}`,
      label: `Own ${index + 1}`,
    }));
    const compOverflow = [{ id: 9, url: "https://rival.example/", label: "Rival" }];
    const removedWhileAddDisabled = loopUi.removeTourRowFrom(
      ownEight,
      compOverflow,
      "competitor",
      9,
      false,
    );
    assert.ok(removedWhileAddDisabled !== null);
    assert.deepEqual(removedWhileAddDisabled.competitorRows, []);
    assert.deepEqual(removedWhileAddDisabled.focus, { kind: "row", section: "own", rowId: 1 });

    assert.equal(loopUi.removeTourRowFrom(ownOne, compSeven, "own", 99, true), null);
    assert.equal(loopUi.removeTourRowFrom([], [], "own", 1, true), null);
    assert.throws(
      () => loopUi.removeTourRowFrom(ownOne, [], "own", 0, false),
      /Invariant violation/,
    );
  });
});
