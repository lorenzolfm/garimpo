import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;

/** @type {typeof import("../src/lib/scroll-fades")} */
let scrollFades;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  scrollFades = /** @type {typeof import("../src/lib/scroll-fades")} */ (
    await vite.ssrLoadModule("/src/lib/scroll-fades.ts")
  );
});

after(async () => {
  await vite.close();
});

describe("scroll fades", () => {
  it("shows a fade only toward content that is scrolled out of view on either axis", () => {
    /** @type {[number, number, number, boolean, boolean][]} */
    const cases = [
      [0, 800, 640, false, false],
      [0, 342, 680, false, true],
      [120, 342, 680, true, true],
      [338, 342, 680, true, false],
      [0.5, 342, 680, false, true],
      [337.5, 342, 680, true, false],
      [0, 342, 343, false, false],
      [0, 0, 0, false, false],
      [Number.NaN, 342, 680, false, false],
    ];
    for (const [offset, client, scroll, showStartFade, showEndFade] of cases) {
      const expected = { showStartFade, showEndFade };
      assert.deepEqual(
        scrollFades.horizontalScrollFades({
          scrollLeft: offset,
          clientWidth: client,
          scrollWidth: scroll,
        }),
        expected,
      );
      assert.deepEqual(
        scrollFades.verticalScrollFades({
          scrollTop: offset,
          clientHeight: client,
          scrollHeight: scroll,
        }),
        expected,
      );
    }
  });
});
