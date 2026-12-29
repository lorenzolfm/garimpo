import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { after, before, describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const SRC_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../src");
const SCHEDULE_PAGE = path.join(SRC_DIR, "routes", "schedule", "+page.svelte");
const SCHEDULE_LOAD = path.join(SRC_DIR, "routes", "schedule", "+page.ts");
const SCHEDULE_SSR_DRAWERS = path.join(SRC_DIR, "lib", "schedule-ssr-drawers.ts");

const MATCHES_PER_FILE_MAX = 64;

const SPLIT_DRAWER_SPECIFIERS = [
  "$lib/components/schedule/SlotBookingForm.svelte",
  "$lib/components/schedule/SlotDetailPanel.svelte",
];

/**
 * Finds static value import or re-export statements targeting any of the given module specifiers,
 * while allowing `import type` and `export type` declarations that TypeScript erases at build time.
 *
 * @param {string} content
 * @param {readonly string[]} specifiers
 * @returns {string[]}
 */
function findStaticValueImports(content, specifiers) {
  assert.equal(typeof content, "string", "content must be a string");
  assert.ok(specifiers.length > 0, "specifiers must be non-empty");

  const escaped = specifiers.map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|");
  const importBindings = "(?:[\\w$]+|\\*\\s*as\\s+[\\w$]+|\\{[^}]*\\})";
  const exportBindings = "(?:\\*(?:\\s*as\\s+[\\w$]+)?|\\{[^}]*\\})";
  const patterns = [
    new RegExp(
      `\\bimport\\s+(?!type\\b)(?:[\\w$]+\\s*,\\s*)?${importBindings}` +
        `\\s*from\\s*["'](${escaped})["']`,
      "g",
    ),
    new RegExp(`\\bimport\\s*["'](${escaped})["']`, "g"),
    new RegExp(`\\bexport\\s+(?!type\\b)${exportBindings}\\s*from\\s*["'](${escaped})["']`, "g"),
  ];
  /** @type {string[]} */
  const matches = [];
  for (const pattern of patterns) {
    for (const match of content.matchAll(pattern)) {
      assert.ok(
        matches.length < MATCHES_PER_FILE_MAX,
        `static import match count exceeded MATCHES_PER_FILE_MAX (${MATCHES_PER_FILE_MAX})`,
      );
      matches.push(match[0]);
    }
  }
  return matches;
}

const ELO_PROJECT_ID = "01950000-0000-7000-8000-000000000001";
const SCHEDULE_ID = "01950000-0000-7000-8000-000000000101";
const SLOT_ID = "01950000-0000-7000-8000-000000000201";

function makeBasePageData() {
  return {
    pageTitle: "Schedule",
    problem: null,
    ciSchedules: [],
    ciSchedulesProblem: null,
    ciScheduleRuns: [],
    ciScheduleRunsProblem: null,
    loadedAt: "2026-12-17T04:30:00.000Z",
    weekStart: "2026-12-14",
    machineFilter: null,
    projectFilter: null,
    kindFilter: null,
    selectedSlotId: null,
    queryPrefill: { openBooking: false },
    selectedSlotState: { kind: "none" },
    projects: [
      {
        publicId: ELO_PROJECT_ID,
        slug: "elo",
        enabled: true,
        config: { status: "not_synced" },
      },
    ],
    workers: [
      {
        name: "homelab-1",
        status: "online",
        arch: "x86_64",
        fuzzCapable: true,
        paused: false,
        batchLane: null,
      },
    ],
    schedules: [],
    slots: [],
  };
}

function makeLoadedSlotState() {
  const slot = {
    publicId: SLOT_ID,
    projectPublicId: ELO_PROJECT_ID,
    projectSlug: "elo",
    schedulePublicId: SCHEDULE_ID,
    scheduleDate: "2026-12-17",
    scheduleTimeZone: "UTC",
    kind: "fuzz",
    capacityUnit: "homelab-1",
    startsAt: "2026-12-17T04:00:00.000Z",
    endsAt: "2026-12-17T06:00:00.000Z",
    status: "scheduled",
    runId: null,
    runPublicId: null,
    runState: null,
    hasCrashedJob: false,
    failureReason: null,
    createdAt: "2026-12-16T10:00:00.000Z",
    updatedAt: "2026-12-16T10:00:00.000Z",
    shardIndex: null,
    shardCount: null,
  };
  return {
    kind: "loaded",
    detail: {
      slot,
      schedule: null,
      run: null,
      jobs: [],
    },
  };
}

describe("schedule code-splitting, preloading, and lazy drawer guards", () => {
  /** @type {import("vite").ViteDevServer | undefined} */
  let vite;
  /** @type {typeof import("../src/routes/schedule/+page")} */
  let scheduleLoadModule;
  /** @type {typeof import("svelte/server").render} */
  let render;
  /** @type {import("svelte").Component<any>} */
  let schedulePage;

  before(async () => {
    vite = await createServer({
      logLevel: "error",
      server: { middlewareMode: true, hmr: false, ws: false },
      appType: "custom",
    });
    scheduleLoadModule = /** @type {typeof scheduleLoadModule} */ (
      await vite.ssrLoadModule("/src/routes/schedule/+page.ts")
    );
    ({ render } = /** @type {{ render: typeof render }} */ (
      await vite.ssrLoadModule("svelte/server")
    ));
    schedulePage = (await vite.ssrLoadModule("/src/routes/schedule/+page.svelte")).default;
  });

  after(async () => {
    if (vite !== undefined) {
      await vite.close();
    }
  });

  it("blocks static value imports of drawer components across /schedule entry files", async () => {
    const pageContent = await readFile(SCHEDULE_PAGE, "utf8");
    const pageViolations = findStaticValueImports(pageContent, SPLIT_DRAWER_SPECIFIERS);
    assert.deepEqual(
      pageViolations,
      [],
      "Expected no static value imports of schedule drawers in schedule/+page.svelte:\n" +
        pageViolations.join("\n"),
    );

    for (const specifier of SPLIT_DRAWER_SPECIFIERS) {
      assert.ok(
        pageContent.includes(`import("${specifier}")`) ||
          pageContent.includes(`import('${specifier}')`),
        `Expected dynamic import() for ${specifier} in schedule/+page.svelte`,
      );
    }

    const loadContent = await readFile(SCHEDULE_LOAD, "utf8");
    assert.deepEqual(
      findStaticValueImports(loadContent, SPLIT_DRAWER_SPECIFIERS),
      [],
      "schedule/+page.ts must only dynamically import schedule drawers",
    );

    const ssrDrawersContent = await readFile(SCHEDULE_SSR_DRAWERS, "utf8");
    assert.deepEqual(
      findStaticValueImports(ssrDrawersContent, SPLIT_DRAWER_SPECIFIERS),
      [],
      "schedule-ssr-drawers.ts must not statically import schedule drawers",
    );
    assert.match(
      ssrDrawersContent,
      /import\.meta\.env\.SSR/,
      "schedule-ssr-drawers.ts must guard SSR preloads behind import.meta.env.SSR",
    );
  });

  it("preloads at most one drawer for the initial /schedule view in +page.ts", async () => {
    const plainResult = await scheduleLoadModule.load(
      /** @type {any} */ ({
        data: makeBasePageData(),
      }),
    );
    assert.ok(plainResult && "preloadedDrawer" in plainResult);
    assert.deepEqual(plainResult.preloadedDrawer, { kind: "none" });

    const missingSlotResult = await scheduleLoadModule.load(
      /** @type {any} */ ({
        data: {
          ...makeBasePageData(),
          selectedSlotId: SLOT_ID,
          selectedSlotState: { kind: "missing" },
        },
      }),
    );
    assert.ok(missingSlotResult && "preloadedDrawer" in missingSlotResult);
    assert.deepEqual(missingSlotResult.preloadedDrawer, { kind: "none" });

    const errorSlotResult = await scheduleLoadModule.load(
      /** @type {any} */ ({
        data: {
          ...makeBasePageData(),
          selectedSlotId: SLOT_ID,
          selectedSlotState: { kind: "error", message: "backend unavailable" },
        },
      }),
    );
    assert.ok(errorSlotResult && "preloadedDrawer" in errorSlotResult);
    assert.deepEqual(errorSlotResult.preloadedDrawer, { kind: "none" });

    const bookingPrefillResult = await scheduleLoadModule.load(
      /** @type {any} */ ({
        data: {
          ...makeBasePageData(),
          queryPrefill: {
            openBooking: true,
            projectPublicId: ELO_PROJECT_ID,
            kind: "fuzz",
          },
        },
      }),
    );
    assert.ok(bookingPrefillResult && "preloadedDrawer" in bookingPrefillResult);
    assert.equal(bookingPrefillResult.preloadedDrawer.kind, "booking-form");
    if (bookingPrefillResult.preloadedDrawer.kind === "booking-form") {
      assert.equal(typeof bookingPrefillResult.preloadedDrawer.component, "function");
    }

    const detailLinkResult = await scheduleLoadModule.load(
      /** @type {any} */ ({
        data: {
          ...makeBasePageData(),
          selectedSlotId: SLOT_ID,
          selectedSlotState: makeLoadedSlotState(),
        },
      }),
    );
    assert.ok(detailLinkResult && "preloadedDrawer" in detailLinkResult);
    assert.equal(detailLinkResult.preloadedDrawer.kind, "detail-panel");
    if (detailLinkResult.preloadedDrawer.kind === "detail-panel") {
      assert.equal(typeof detailLinkResult.preloadedDrawer.component, "function");
    }

    const bothSlotAndPrefillLoadedResult = await scheduleLoadModule.load(
      /** @type {any} */ ({
        data: {
          ...makeBasePageData(),
          selectedSlotId: SLOT_ID,
          selectedSlotState: makeLoadedSlotState(),
          queryPrefill: {
            openBooking: true,
            projectPublicId: ELO_PROJECT_ID,
            kind: "fuzz",
          },
        },
      }),
    );
    assert.ok(
      bothSlotAndPrefillLoadedResult && "preloadedDrawer" in bothSlotAndPrefillLoadedResult,
    );
    assert.equal(bothSlotAndPrefillLoadedResult.preloadedDrawer.kind, "detail-panel");

    const bothSlotAndPrefillMissingResult = await scheduleLoadModule.load(
      /** @type {any} */ ({
        data: {
          ...makeBasePageData(),
          selectedSlotId: SLOT_ID,
          selectedSlotState: { kind: "missing" },
          queryPrefill: {
            openBooking: true,
            projectPublicId: ELO_PROJECT_ID,
            kind: "fuzz",
          },
        },
      }),
    );
    assert.ok(
      bothSlotAndPrefillMissingResult && "preloadedDrawer" in bothSlotAndPrefillMissingResult,
    );
    assert.deepEqual(bothSlotAndPrefillMissingResult.preloadedDrawer, { kind: "none" });
  });

  it("renders calendar without drawers by default and shows loading fallback", async () => {
    const plainData = await scheduleLoadModule.load(
      /** @type {any} */ ({
        data: makeBasePageData(),
      }),
    );
    const plainRender = render(schedulePage, {
      props: { data: plainData, form: null },
    });
    assert.match(plainRender.body, /aria-label="Weekly schedule by day"/);
    assert.doesNotMatch(plainRender.body, /id="booking-form-heading"/);
    assert.doesNotMatch(plainRender.body, /id="slot-detail-heading"/);

    const bookingFallback = render(schedulePage, {
      props: {
        data: {
          ...makeBasePageData(),
          queryPrefill: {
            openBooking: true,
            projectPublicId: ELO_PROJECT_ID,
            kind: "fuzz",
          },
          preloadedDrawer: { kind: "none" },
        },
        form: null,
      },
    });
    assert.match(bookingFallback.body, /aria-labelledby="booking-form-heading"/);
    assert.match(bookingFallback.body, /id="booking-form-heading"/);
    assert.match(bookingFallback.body, /Loading booking form/);
    assert.match(bookingFallback.body, /role="status"/);

    const nonBookingFormErrorFallback = render(schedulePage, {
      props: {
        data: {
          ...makeBasePageData(),
          queryPrefill: {
            openBooking: true,
            projectPublicId: ELO_PROJECT_ID,
            kind: "fuzz",
          },
          preloadedDrawer: { kind: "none" },
        },
        form: { action: "cancelSlot", problem: "Invalid slot ID." },
      },
    });
    assert.match(nonBookingFormErrorFallback.body, /Loading booking form/);
    assert.doesNotMatch(nonBookingFormErrorFallback.body, /name="durationMinutes"/);

    const detailFallback = render(schedulePage, {
      props: {
        data: {
          ...makeBasePageData(),
          selectedSlotId: SLOT_ID,
          selectedSlotState: makeLoadedSlotState(),
          preloadedDrawer: { kind: "none" },
        },
        form: null,
      },
    });
    assert.match(detailFallback.body, /aria-labelledby="slot-detail-heading"/);
    assert.match(detailFallback.body, /id="slot-detail-heading"/);
    assert.match(detailFallback.body, /Loading slot detail panel/);
    assert.match(detailFallback.body, /role="status"/);
  });

  it("renders full SSR drawer when preloaded via +page.ts or booking error", async () => {
    const bookingData = await scheduleLoadModule.load(
      /** @type {any} */ ({
        data: {
          ...makeBasePageData(),
          queryPrefill: {
            openBooking: true,
            projectPublicId: ELO_PROJECT_ID,
            kind: "fuzz",
          },
        },
      }),
    );
    const bookingRender = render(schedulePage, {
      props: { data: bookingData, form: null },
    });
    assert.match(bookingRender.body, /id="booking-form-heading"/);
    assert.doesNotMatch(bookingRender.body, /Loading booking form/);
    assert.match(bookingRender.body, /name="durationMinutes"/);

    const bookingFormErrorRender = render(schedulePage, {
      props: {
        data: {
          ...makeBasePageData(),
          preloadedDrawer: { kind: "none" },
        },
        form: { action: "book", problem: "Choose a project." },
      },
    });
    assert.match(bookingFormErrorRender.body, /id="booking-form-heading"/);
    assert.doesNotMatch(bookingFormErrorRender.body, /Loading booking form/);
    assert.match(bookingFormErrorRender.body, /name="durationMinutes"/);
    assert.match(bookingFormErrorRender.body, /Choose a project\./);

    const detailData = await scheduleLoadModule.load(
      /** @type {any} */ ({
        data: {
          ...makeBasePageData(),
          selectedSlotId: SLOT_ID,
          selectedSlotState: makeLoadedSlotState(),
        },
      }),
    );
    const detailRender = render(schedulePage, {
      props: { data: detailData, form: null },
    });
    assert.match(detailRender.body, /id="slot-detail-heading"/);
    assert.doesNotMatch(detailRender.body, /Loading slot detail panel/);
    assert.match(detailRender.body, /Start now/);
  });
});
