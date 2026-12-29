import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, before, describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const FRONTEND_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SRC_DIR = path.join(FRONTEND_DIR, "src");

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("svelte").createRawSnippet} */
let createRawSnippet;
/** @type {import("svelte").Component<any>} */
let OverlaySurface;
/** @type {import("svelte").Component<any>} */
let CreateInsightDrawer;
/** @type {import("svelte").Component<any>} */
let SlotOverflow;

before(async () => {
  vite = await createServer({
    root: FRONTEND_DIR,
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ createRawSnippet } = await vite.ssrLoadModule("svelte"));
  OverlaySurface = (await vite.ssrLoadModule("/src/lib/components/ui/OverlaySurface.svelte"))
    .default;
  CreateInsightDrawer = (
    await vite.ssrLoadModule("/src/lib/components/performance/CreateInsightDrawer.svelte")
  ).default;
  SlotOverflow = (await vite.ssrLoadModule("/src/lib/components/schedule/SlotOverflow.svelte"))
    .default;
});

after(async () => {
  await vite?.close();
});

function makeBodySnippet() {
  return createRawSnippet(() => ({
    render: () => "<p>Overlay body content</p>",
  }));
}

function makeFooterSnippet() {
  return createRawSnippet(() => ({
    render: () =>
      '<button type="button" class="min-h-11">Cancel</button>' +
      '<button type="submit" class="min-h-11">Save</button>',
  }));
}

describe("OverlaySurface primitive", () => {
  it("renders centered modal variant with shared backdrop, 44x44px close, and split footer", () => {
    const { body } = render(OverlaySurface, {
      props: {
        open: true,
        variant: "modal",
        size: "md",
        title: "Confirm action",
        description: "Verify before continuing.",
        onClose: () => {},
        children: makeBodySnippet(),
        footer: makeFooterSnippet(),
      },
    });

    assert.match(body, /role="presentation"/);
    assert.match(body, /bg-surface-overlay/);
    assert.match(body, /backdrop-blur-xs/);
    assert.match(body, /items-center justify-center p-4/);
    assert.match(body, /role="dialog"/);
    assert.match(body, /aria-modal="true"/);
    assert.match(body, /Confirm action/);
    assert.match(body, /Verify before continuing\./);
    assert.match(body, /min-h-11 min-w-11/);
    assert.match(body, /aria-label="Close modal"/);
    assert.match(body, /<span aria-hidden="true"[^>]*>×<\/span>/);
    assert.match(body, /justify-between[^>]*border-t border-border-subtle bg-surface-subtle\/60/);
  });

  it("renders right-aligned drawer variant with full viewport height and shared backdrop", () => {
    const { body } = render(OverlaySurface, {
      props: {
        open: true,
        variant: "drawer",
        size: "md",
        title: "Drawer title",
        onClose: () => {},
        children: makeBodySnippet(),
        footer: makeFooterSnippet(),
      },
    });

    assert.match(body, /bg-surface-overlay/);
    assert.match(body, /backdrop-blur-xs/);
    assert.match(body, /items-stretch justify-end/);
    assert.match(body, /h-dvh/);
    assert.match(body, /w-\[420px\]/);
    assert.match(body, /aria-label="Close drawer"/);
    assert.match(body, /min-h-11 min-w-11/);
    assert.match(body, /<span aria-hidden="true"[^>]*>×<\/span>/);
  });

  it("renders nothing when open is false", () => {
    const { body } = render(OverlaySurface, {
      props: {
        open: false,
        title: "Hidden overlay",
        onClose: () => {},
        children: makeBodySnippet(),
      },
    });

    assert.doesNotMatch(body, /role="dialog"/);
    assert.doesNotMatch(body, /role="presentation"/);
    assert.doesNotMatch(body, /Hidden overlay/);
  });

  it("wires lockDocumentScroll, trapDialogTabKey, tick, and open-epoch focus guard", () => {
    const source = readFileSync(
      path.join(SRC_DIR, "lib", "components", "ui", "OverlaySurface.svelte"),
      "utf8",
    );

    assert.match(source, /import \{ lockDocumentScroll \} from "\$lib\/keyboard-shortcuts"/);
    assert.match(source, /import \{ trapDialogTabKey \} from "\$lib\/focus-trap"/);
    assert.match(source, /return lockDocumentScroll\(document\)/);
    assert.match(source, /const currentOpenEpoch = \+\+openEpoch/);
    assert.match(source, /void tick\(\)\.then\(/);
    assert.match(source, /trapDialogTabKey\(event, panelElement\)/);
    assert.match(source, /if \(submitting\)/);
  });
});

describe("Migrated console overlays and SlotOverflow targets", () => {
  it("renders CreateInsightDrawer via OverlaySurface with 44x44px close and footer", () => {
    const { body } = render(CreateInsightDrawer, {
      props: {
        projectSlug: "garimpo",
        checkNames: ["clippy"],
        machineNames: ["worker-1"],
        initialMetric: "job_duration_p95",
        initialScope: "check:clippy",
        onclose: () => {},
      },
    });

    assert.doesNotMatch(body, /backdrop:bg-canvas\//);
    assert.match(body, /bg-surface-overlay/);
    assert.match(body, /backdrop-blur-xs/);
    assert.match(body, /<dialog\b/);
    assert.match(body, /aria-modal="true"/);
    assert.match(body, /min-h-11 min-w-11/);
    assert.match(body, /aria-label="Close drawer"/);
    assert.match(body, /<span aria-hidden="true"[^>]*>×<\/span>/);
    assert.match(body, /justify-between[^>]*border-t border-border-subtle bg-surface-subtle\/60/);
    assert.match(body, /Create insight/);
  });

  it("renders SlotOverflow trigger and Close controls with min-h-7 (>= 28px)", () => {
    const source = readFileSync(
      path.join(SRC_DIR, "lib", "components", "schedule", "SlotOverflow.svelte"),
      "utf8",
    );
    const minH7Matches = source.match(/\bmin-h-7\b/g) ?? [];
    assert.ok(
      minH7Matches.length >= 2,
      `expected SlotOverflow trigger and Close to use min-h-7, found ${minH7Matches.length}`,
    );

    const { body } = render(SlotOverflow, {
      props: {
        group: {
          id: "2026-12-22-overflow-0",
          startMinute: 60,
          endMinute: 300,
          hiddenCount: 2,
          segments: [],
        },
        dateKey: "2026-12-22",
        browserTimeZone: "UTC",
        selectedSlotId: null,
        slotHref: (/** @type {string} */ id) => `/schedule?slot=${id}`,
        topPx: 40,
        opens: "down",
        align: "left",
      },
    });

    assert.match(body, /\bmin-h-7\b/);
  });

  it("migrates runs/[id] lazyOverlayModal and schedule drawers to OverlaySurface", () => {
    const runsDetailSource = readFileSync(
      path.join(SRC_DIR, "routes", "runs", "[id]", "+page.svelte"),
      "utf8",
    );
    const scheduleSource = readFileSync(
      path.join(SRC_DIR, "routes", "schedule", "+page.svelte"),
      "utf8",
    );

    assert.match(runsDetailSource, /<OverlaySurface\b/);
    assert.doesNotMatch(runsDetailSource, /focusDialogOnMount/);

    const scheduleOverlayMatches = scheduleSource.match(/<OverlaySurface\b/g) ?? [];
    assert.equal(
      scheduleOverlayMatches.length,
      2,
      "expected both booking and detail drawers in schedule/+page.svelte to use OverlaySurface",
    );
    assert.doesNotMatch(scheduleSource, /<dialog\b/);
    assert.doesNotMatch(scheduleSource, /backdrop:bg-canvas\//);
  });
});
