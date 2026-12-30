import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("../src/lib/design-canvas")} */
let lib;

before(async () => {
  vite = await createServer({ logLevel: "error", server: { middlewareMode: true, ws: false } });
  lib = /** @type {typeof lib} */ (await vite.ssrLoadModule("/src/lib/design-canvas.ts"));
});

after(() => vite.close());

/** @typedef {import("../src/lib/design-canvas").DesignVersionView} Version */
/** @typedef {import("../src/lib/design-canvas").DesignView} Design */

/**
 * @param {string} id
 * @param {Partial<import("../src/lib/design-canvas").DesignScreenView>} [size]
 * @returns {import("../src/lib/design-canvas").DesignScreenView[]}
 */
function screens(id, size = {}) {
  return [
    { publicId: `${id}-desktop`, viewport: "desktop", width: 1280, height: 900, ...size },
    { publicId: `${id}-mobile`, viewport: "mobile", width: 390, height: 1400 },
  ];
}

/**
 * @param {Partial<Version>} fields
 * @returns {Version}
 */
function version(fields = {}) {
  const publicId = fields.publicId ?? "a1";
  return {
    publicId,
    option: 0,
    number: 1,
    revisesNumber: null,
    rationale: "Clearer.",
    improves: ["clarity"],
    html: "<p>Hi</p>",
    css: "p { color: red }",
    accessible: true,
    findings: [],
    screens: screens(publicId),
    comments: [],
    issueTitle: "Title",
    issueBody: "Body",
    createdAt: null,
    ...fields,
  };
}

/**
 * @param {Version[]} versions
 * @param {Partial<Design>} [fields]
 * @returns {Design}
 */
function design(versions, fields = {}) {
  return {
    pageUrl: "https://shop.example/",
    capturedAt: null,
    system: {
      colors: [],
      fonts: [],
      typeSizes: [],
      spacing: [],
      radii: [],
      components: [],
      inconsistencies: [],
    },
    screens: screens("page"),
    comments: [],
    versions,
    revision: null,
    revisedVersion: null,
    chosenVersion: null,
    versionsPerOptionMax: 8,
    ...fields,
  };
}

/**
 * @param {import("../src/lib/analyses").AnalysisStateName} state
 * @returns {import("../src/lib/loops").LoopRunView}
 */
function run(state) {
  return {
    publicId: "run",
    trigger: "manual",
    state,
    attempts: 1,
    model: null,
    tokens: 0,
    costMicrousd: null,
    lastFailure: null,
    summary: null,
    requestedAt: null,
    finishedAt: null,
    rejections: [],
    contextFiles: [],
  };
}

const three = () =>
  design([
    version(),
    version({ publicId: "b1", option: 1 }),
    version({ publicId: "a2", number: 2, revisesNumber: 1 }),
  ]);

describe("layout of the canvas", () => {
  it("puts the page first, one option per column, and overlaps nothing", () => {
    const placed = lib.arrange(lib.boardsOf(three()), {});
    const byId = Object.fromEntries(placed.map((board) => [board.id, board]));
    assert.deepEqual([byId.page.x, byId.page.y], [0, 0]);
    assert.ok(byId.page.x < byId.a1.x && byId.a1.x < byId.b1.x);
    assert.equal(byId.a1.x, byId.a2.x);
    assert.ok(byId.a2.y > byId.a1.y);
    for (const [index, one] of placed.entries()) {
      for (const other of placed.slice(index + 1)) {
        const isApart =
          one.x + one.width <= other.x ||
          other.x + other.width <= one.x ||
          one.y + one.height <= other.y ||
          other.y + other.height <= one.y;
        assert.ok(isApart, `${one.id} overlaps ${other.id}`);
      }
    }
  });

  it("keeps what a person moved and leaves the rest", () => {
    const boards = lib.boardsOf(three());
    const before = lib.arrange(boards, {});
    const placed = lib.arrange(boards, { a1: { x: -50, y: 7 } });
    for (const board of placed) {
      const was = before.find(({ id }) => id === board.id);
      const expected = board.id === "a1" ? { x: -50, y: 7 } : { x: was?.x, y: was?.y };
      assert.deepEqual({ x: board.x, y: board.y }, expected);
    }
  });

  it("reads back a stored arrangement and ignores what isn't one", () => {
    const moved = { a1: { x: 1, y: -2 } };
    assert.deepEqual(lib.parseArrangement(JSON.stringify(moved)), moved);
    const mixed = '{"a1":{"x":1,"y":-2},"b":null,"c":{"x":"1","y":2},"d":{"x":1e300,"y":0}}';
    assert.deepEqual(lib.parseArrangement(mixed), moved);
    for (const bad of [null, "", "{", "null", "3", '"a"']) {
      assert.deepEqual(lib.parseArrangement(bad), {});
    }
  });
});

describe("camera", () => {
  it("fits every box inside the view", () => {
    const placed = lib.arrange(lib.boardsOf(three()), { b1: { x: -4000, y: 3000 } });
    const view = { width: 900, height: 600 };
    const camera = lib.fit(placed, view);
    for (const box of placed) {
      const left = camera.x + box.x * camera.scale;
      const top = camera.y + box.y * camera.scale;
      assert.ok(left >= 0 && top >= 0);
      assert.ok(left + box.width * camera.scale <= view.width);
      assert.ok(top + box.height * camera.scale <= view.height);
    }
    assert.ok(lib.fit([], view).scale > 0);
    assert.ok(lib.fit(placed, { width: 0, height: 0 }).scale > 0);
  });

  it("zooms around the pointer, within limits", () => {
    const camera = { x: 10, y: 20, scale: 0.5 };
    const at = { x: 110, y: 220 };
    const zoomed = lib.zoomAt(camera, at, 2);
    assert.equal(zoomed.scale, 1);
    assert.equal((at.x - camera.x) / camera.scale, (at.x - zoomed.x) / zoomed.scale);
    assert.equal((at.y - camera.y) / camera.scale, (at.y - zoomed.y) / zoomed.scale);
    assert.equal(lib.zoomAt(camera, at, 1000).scale, lib.SCALE_MAX);
    assert.equal(lib.zoomAt(camera, at, 0.0001).scale, lib.SCALE_MIN);
  });

  it("moves a frame as far as the pointer moved on the canvas", () => {
    assert.deepEqual(lib.moveBy({ x: 5, y: 5 }, { x: 10, y: -10 }, 0.5), { x: 25, y: -15 });
  });

  it("pinches around the touch midpoint, pans with it, and stays within zoom limits", () => {
    const camera = { x: 20, y: 40, scale: 0.5 };
    const origin = { x: 10, y: 15 };
    const prev = /** @type {const} */ ([
      { x: 110, y: 115 },
      { x: 210, y: 115 },
    ]);
    const spread = /** @type {const} */ ([
      { x: 60, y: 115 },
      { x: 260, y: 115 },
    ]);
    const zoomed = lib.pinchCamera(camera, prev, spread, origin);
    assert.equal(zoomed.scale, 1);
    const localMid = { x: 150, y: 100 };
    assert.equal((localMid.x - camera.x) / camera.scale, (localMid.x - zoomed.x) / zoomed.scale);
    assert.equal((localMid.y - camera.y) / camera.scale, (localMid.y - zoomed.y) / zoomed.scale);

    const shifted = /** @type {const} */ ([
      { x: 140, y: 135 },
      { x: 240, y: 135 },
    ]);
    const panned = lib.pinchCamera(camera, prev, shifted, origin);
    assert.deepEqual(panned, { x: 50, y: 60, scale: 0.5 });

    const huge = /** @type {const} */ ([
      { x: 0, y: 115 },
      { x: 100_000, y: 115 },
    ]);
    assert.equal(lib.pinchCamera(camera, prev, huge, origin).scale, lib.SCALE_MAX);

    const tiny = /** @type {const} */ ([
      { x: 160, y: 115 },
      { x: 160.01, y: 115 },
    ]);
    assert.equal(lib.pinchCamera(camera, prev, tiny, origin).scale, lib.SCALE_MIN);

    const collapsed = /** @type {const} */ ([
      { x: 160, y: 115 },
      { x: 160, y: 115 },
    ]);
    assert.deepEqual(lib.pinchCamera(camera, collapsed, spread, origin), camera);
  });
});

describe("marked regions", () => {
  const size = { width: 200, height: 400 };

  it("are the same whichever corner the drag starts from", () => {
    const expected = { left: 100, top: 250, width: 400, height: 500 };
    const [from, to] = [
      { x: 20, y: 100 },
      { x: 100, y: 300 },
    ];
    assert.deepEqual(lib.regionBetween(from, to, size), expected);
    assert.deepEqual(lib.regionBetween(to, from, size), expected);
  });

  it("stay inside the screen", () => {
    const outside = lib.regionBetween({ x: -50, y: 390 }, { x: 900, y: 900 }, size);
    assert.deepEqual(outside, { left: 0, top: 975, width: 1000, height: 25 });
    const beyond = lib.regionBetween({ x: 210, y: 410 }, { x: 300, y: 500 }, size);
    assert.ok(beyond && beyond.left + beyond.width <= 1000 && beyond.top + beyond.height <= 1000);
  });

  it("need a real drag", () => {
    assert.equal(lib.regionBetween({ x: 5, y: 5 }, { x: 6, y: 90 }, size), null);
  });
});

describe("versions", () => {
  it("draws a version where nothing can run or load", () => {
    const drawn = lib.sketchDocument(version());
    assert.match(drawn, /Content-Security-Policy" content="default-src 'none'/);
    assert.ok(drawn.indexOf("Content-Security-Policy") < drawn.indexOf("p { color: red }"));
    assert.ok(drawn.includes("<body><p>Hi</p></body>"));
    assert.throws(() => lib.sketchDocument(version({ css: "</style><script>" })), /no markup/);
  });

  it("offers the latest version of an option that passes the checks", () => {
    const { versions } = three();
    assert.equal(lib.pickable(design(versions), 0)?.publicId, "a2");
    versions[2].accessible = false;
    assert.equal(lib.pickable(design(versions), 0)?.publicId, "a1");
    versions[1].accessible = false;
    assert.equal(lib.pickable(design(versions), 1), null);
  });

  it("starts the version picked for an option, and keeps the picks of the others", () => {
    const { versions } = three();
    const starts = (
      /** @type {number} */ option,
      /** @type {import("../src/lib/design-canvas").PickedVersions} */ picks,
    ) => lib.versionToStart(design(versions), option, picks)?.publicId;
    assert.equal(starts(0, {}), "a2");
    assert.equal(starts(0, { 0: "a1" }), "a1");
    assert.equal(starts(0, { 0: "a1", 1: "b1" }), "a1");
    assert.equal(starts(1, { 0: "a1" }), "b1");
    assert.equal(starts(1, { 1: "a1" }), "b1");
    assert.equal(starts(0, { 0: "gone" }), "a2");
  });

  it("says why a revision can't start", () => {
    const quiet = version();
    /** @type {import("../src/lib/design-canvas").DesignCommentView} */
    const note = {
      publicId: "c",
      viewport: "mobile",
      region: null,
      body: "Bigger",
      createdAt: null,
    };
    const commented = version({ comments: [note] });
    assert.match(lib.revisionBlocker(design([quiet]), quiet) ?? "", /Comment on it first/);
    assert.equal(lib.revisionBlocker(design([quiet], { comments: [note] }), quiet), null);
    assert.equal(lib.revisionBlocker(design([commented]), commented), null);
    const busy = design([commented], { revision: run("leased"), revisedVersion: "a1" });
    assert.match(lib.revisionBlocker(busy, commented) ?? "", /already/);
    const full = design([commented], { versionsPerOptionMax: 1 });
    assert.match(lib.revisionBlocker(full, commented) ?? "", /the most/);
  });

  it("tells what became of a revision", () => {
    const { versions } = three();
    const after = (/** @type {import("../src/lib/analyses").AnalysisStateName} */ state) =>
      lib.revisionNews(design(versions, { revision: run(state), revisedVersion: "a1" }));
    assert.equal(after("completed")?.result?.publicId, "a2");
    assert.equal(after("queued")?.result, null);
    assert.equal(after("failed")?.result, null);
    assert.equal(lib.revisionNews(design(versions)), null);
  });

  it("paints only plain colors", () => {
    assert.equal(lib.swatch("#0050C8"), "#0050C8");
    for (const bad of ["red;background:url(x)", "url(https://a)", "#12", "#0050c8;x:y"]) {
      assert.equal(lib.swatch(bad), null);
    }
  });
});
