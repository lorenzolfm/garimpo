import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

/** @type {import("vite").ViteDevServer} */
let vite;

/** @type {typeof import("../src/lib/scroll-fades")} */
let scrollFades;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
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

it("tracks content growth in a capped region and stops updating on teardown", (t) => {
  const scroller = Object.assign(new EventTarget(), {
    scrollTop: 80,
    clientHeight: 320,
    scrollHeight: 400,
  });
  const content = {};
  const observed = new Set();
  /** @type {() => void} */
  let resize = () => assert.fail("expected resize observer");
  const original = Object.getOwnPropertyDescriptor(globalThis, "ResizeObserver");
  t.after(() => {
    if (original) {
      Object.defineProperty(globalThis, "ResizeObserver", original);
    } else {
      Reflect.deleteProperty(globalThis, "ResizeObserver");
    }
  });
  Object.defineProperty(globalThis, "ResizeObserver", {
    configurable: true,
    value: class {
      /** @param {() => void} update */
      constructor(update) {
        resize = update;
      }
      /** @param {Element} element */
      observe(element) {
        observed.add(element);
      }
      disconnect() {
        observed.clear();
      }
    },
  });

  let fades = scrollFades.NO_SCROLL_FADES;
  const stop = scrollFades.observeVerticalScrollFades(
    /** @type {HTMLElement} */ (scroller),
    /** @type {HTMLElement} */ (content),
    (next) => (fades = next),
  );
  assert.ok(observed.has(scroller));
  assert.ok(observed.has(content));
  assert.deepEqual(fades, { showStartFade: true, showEndFade: false });

  scroller.scrollHeight += 80;
  resize();
  assert.deepEqual(fades, { showStartFade: true, showEndFade: true });
  scroller.scrollTop = 0;
  scroller.dispatchEvent(new Event("scroll"));
  assert.deepEqual(fades, { showStartFade: false, showEndFade: true });

  stop();
  assert.equal(observed.size, 0);
  scroller.dispatchEvent(new Event("scroll"));
  assert.equal(fades, scrollFades.NO_SCROLL_FADES);
});
