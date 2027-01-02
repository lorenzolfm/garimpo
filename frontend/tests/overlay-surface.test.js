import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, before, describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { createTestViteServer } from "./vite-server.js";

const FRONTEND_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SRC_DIR = path.join(FRONTEND_DIR, "src");

const PROJECT_ID = "0195c4e2-7b1a-7d3e-9f20-4c8b1a92e601";
const SCHEDULE_ID = "0195c4e2-7b1a-7d3e-9f20-4c8b1a92e602";
const SLOT_ID = "0195c4e2-7b1a-7d3e-9f20-4c8b1a92e603";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("svelte").createRawSnippet} */
let createRawSnippet;
/** @type {import("svelte").Component<any>} */
let OverlaySurface;
/** @typedef {import("../src/lib/components/ui/OverlaySurface.svelte")} OverlaySurfaceModule */
/** @typedef {Parameters<OverlaySurfaceModule["classifyOverlayKeydown"]>[1]} OverlayKeydownEvent */
/** @type {OverlaySurfaceModule["classifyOverlayKeydown"]} */
let classifyOverlayKeydown;
/** @type {OverlaySurfaceModule["shouldCloseOnBackdropClick"]} */
let shouldCloseOnBackdropClick;
/** @type {import("svelte").Component<any>} */
let CreateInsightDrawer;
/** @type {import("svelte").Component<any>} */
let SlotOverflow;
/** @type {import("svelte").Component<any>} */
let SlotBookingForm;
/** @type {import("svelte").Component<any>} */
let SlotDetailPanel;
/** @type {import("svelte").Component<any>} */
let SchedulePage;

before(async () => {
  vite = await createTestViteServer({
    root: FRONTEND_DIR,
    logLevel: "error",
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ createRawSnippet } = await vite.ssrLoadModule("svelte"));
  const overlayModule = await vite.ssrLoadModule("/src/lib/components/ui/OverlaySurface.svelte");
  OverlaySurface = overlayModule.default;
  classifyOverlayKeydown = overlayModule.classifyOverlayKeydown;
  shouldCloseOnBackdropClick = overlayModule.shouldCloseOnBackdropClick;
  CreateInsightDrawer = (
    await vite.ssrLoadModule("/src/lib/components/performance/CreateInsightDrawer.svelte")
  ).default;
  SlotOverflow = (await vite.ssrLoadModule("/src/lib/components/schedule/SlotOverflow.svelte"))
    .default;
  SlotBookingForm = (
    await vite.ssrLoadModule("/src/lib/components/schedule/SlotBookingForm.svelte")
  ).default;
  SlotDetailPanel = (
    await vite.ssrLoadModule("/src/lib/components/schedule/SlotDetailPanel.svelte")
  ).default;
  SchedulePage = (await vite.ssrLoadModule("/src/routes/schedule/+page.svelte")).default;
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

/**
 * @param {Partial<OverlayKeydownEvent>} overrides
 */
function makeKeydownEvent(overrides = {}) {
  return {
    key: "Escape",
    defaultPrevented: false,
    isComposing: false,
    altKey: false,
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    ...overrides,
  };
}

function makeSchedulePageData() {
  return {
    loadedAt: "2026-12-14T00:00:00.000Z",
    weekStart: "2026-12-14",
    machineFilter: null,
    projectFilter: null,
    kindFilter: null,
    selectedSlotId: null,
    selectedSlotState: { kind: "none" },
    problem: null,
    ciSchedulesProblem: null,
    ciScheduleRunsProblem: null,
    queryPrefill: {
      openBooking: false,
      projectPublicId: null,
      kind: null,
    },
    projects: [
      {
        publicId: PROJECT_ID,
        slug: "garimpo",
        enabled: true,
        config: {
          status: "synced",
          targets: [
            {
              publicId: "0195c4e2-7b1a-7d3e-9f20-4c8b1a92e604",
              name: "fuzz-parser",
              kind: "fuzz",
              enabled: true,
              cpuMillicores: 2000,
              memoryMib: 2048,
            },
          ],
        },
        configSyncError: null,
      },
    ],
    workers: [
      {
        name: "builder-1",
        status: "online",
        arch: "x86_64",
        fuzzCapable: true,
        paused: false,
        batchLane: null,
      },
    ],
    schedules: [],
    slots: [],
    ciSchedules: [],
    ciScheduleRuns: [],
    preloadedDrawer: { kind: "none" },
  };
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

  it("omits aria-describedby for whitespace-only descriptions and rejects empty titles", () => {
    const { body } = render(OverlaySurface, {
      props: {
        open: true,
        title: "Clean title",
        description: "   ",
        onClose: () => {},
        children: makeBodySnippet(),
      },
    });
    assert.doesNotMatch(body, /aria-describedby=/);

    assert.throws(
      () =>
        render(OverlaySurface, {
          props: {
            open: true,
            title: "   ",
            onClose: () => {},
            children: makeBodySnippet(),
          },
        }).body,
      /OverlaySurface title must be non-empty/,
    );
  });

  it("classifies overlay keydowns while guarding IME, defaultPrevented, and modifiers", () => {
    assert.equal(classifyOverlayKeydown(false, makeKeydownEvent({ key: "Escape" })), "ignore");
    assert.equal(
      classifyOverlayKeydown(true, makeKeydownEvent({ key: "Escape", defaultPrevented: true })),
      "ignore",
    );
    assert.equal(
      classifyOverlayKeydown(true, makeKeydownEvent({ key: "Escape", isComposing: true })),
      "ignore",
    );
    assert.equal(
      classifyOverlayKeydown(true, makeKeydownEvent({ key: "Escape", ctrlKey: true })),
      "ignore",
    );
    assert.equal(
      classifyOverlayKeydown(true, makeKeydownEvent({ key: "Escape", altKey: true })),
      "ignore",
    );
    assert.equal(
      classifyOverlayKeydown(true, makeKeydownEvent({ key: "Escape", metaKey: true })),
      "ignore",
    );
    assert.equal(
      classifyOverlayKeydown(true, makeKeydownEvent({ key: "Escape", shiftKey: true })),
      "ignore",
    );
    assert.equal(classifyOverlayKeydown(true, makeKeydownEvent({ key: "Escape" })), "escape");
    assert.equal(classifyOverlayKeydown(true, makeKeydownEvent({ key: "Tab" })), "trap-tab");
    assert.equal(
      classifyOverlayKeydown(true, makeKeydownEvent({ key: "Tab", shiftKey: true })),
      "trap-tab",
    );
    assert.equal(classifyOverlayKeydown(true, makeKeydownEvent({ key: "Enter" })), "ignore");
  });

  it("closes on backdrop click only when pointer started and ended on backdrop while idle", () => {
    assert.equal(shouldCloseOnBackdropClick(false, true, false), true);
    assert.equal(shouldCloseOnBackdropClick(true, true, false), false);
    assert.equal(shouldCloseOnBackdropClick(false, false, false), false);
    assert.equal(shouldCloseOnBackdropClick(false, true, true), false);
  });

  it("wires lockDocumentScroll, trapDialogTabKey, tick, and focus session guards", () => {
    const source = readFileSync(
      path.join(SRC_DIR, "lib", "components", "ui", "OverlaySurface.svelte"),
      "utf8",
    );

    assert.match(source, /import \{ lockDocumentScroll \} from "\$lib\/keyboard-shortcuts"/);
    assert.match(source, /import \{ trapDialogTabKey \} from "\$lib\/focus-trap"/);
    assert.match(source, /return lockDocumentScroll\(document\)/);
    assert.match(source, /const currentOpenEpoch = openFocusSession\(\)/);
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

  it("renders SlotOverflow trigger and Close controls with min-h-11 sm:min-h-9", () => {
    const source = readFileSync(
      path.join(SRC_DIR, "lib", "components", "schedule", "SlotOverflow.svelte"),
      "utf8",
    );
    const minH11Matches = source.match(/\bmin-h-11\b/g) ?? [];
    assert.ok(
      minH11Matches.length >= 2,
      `expected SlotOverflow trigger and Close to use min-h-11, found ${minH11Matches.length}`,
    );
    const smMinH9Matches = source.match(/\bsm:min-h-9\b/g) ?? [];
    assert.ok(
      smMinH9Matches.length >= 2,
      `expected SlotOverflow trigger and Close to use sm:min-h-9, found ${smMinH9Matches.length}`,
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

    assert.match(body, /\bmin-h-11\b/);
    assert.match(body, /\bsm:min-h-9\b/);
  });

  it("renders enabled SSR booking submit button with synchronized label in schedule drawer", () => {
    const { body } = render(SchedulePage, {
      props: {
        data: {
          ...makeSchedulePageData(),
          queryPrefill: {
            openBooking: true,
            projectPublicId: PROJECT_ID,
            kind: "fuzz",
          },
          preloadedDrawer: { kind: "booking-form", component: SlotBookingForm },
        },
        form: null,
      },
    });

    const submitMatch = body.match(
      /<button\b[^>]*form="slot-booking-form"[^>]*>([\s\S]*?)<\/button>/,
    );
    assert.ok(submitMatch !== null, "expected footer submit button targeting slot-booking-form");
    assert.doesNotMatch(submitMatch[0], /\bdisabled(?:="")?(?=[\s>])/);
    assert.match(submitMatch[1], /Save schedule/);
  });

  it("renders a single Edit schedule or Edit slot action in the schedule detail drawer", () => {
    const baseSlot = {
      publicId: SLOT_ID,
      projectPublicId: PROJECT_ID,
      projectSlug: "garimpo",
      schedulePublicId: SCHEDULE_ID,
      scheduleDate: "2026-12-17",
      scheduleTimeZone: "UTC",
      kind: "fuzz",
      capacityUnit: "builder-1",
      startsAt: "2026-12-17T04:00:00.000Z",
      endsAt: "2026-12-17T06:00:00.000Z",
      status: "scheduled",
      runId: "",
      runPublicId: "",
      runState: null,
      hasCrashedJob: false,
      failureReason: null,
      createdAt: null,
      updatedAt: null,
      shardIndex: null,
      shardCount: null,
    };
    const recurringSchedule = {
      publicId: SCHEDULE_ID,
      projectPublicId: PROJECT_ID,
      projectSlug: "garimpo",
      kind: "fuzz",
      capacityUnit: "builder-1",
      startMinuteOfDay: 240,
      durationSeconds: 7200,
      timeZone: "UTC",
      daysOfWeek: {
        monday: true,
        tuesday: true,
        wednesday: true,
        thursday: true,
        friday: true,
        saturday: true,
        sunday: true,
      },
      enabled: true,
      shardCount: null,
      shardCoverage: null,
      lastRun: null,
    };

    const recurringRender = render(SchedulePage, {
      props: {
        data: {
          ...makeSchedulePageData(),
          selectedSlotId: SLOT_ID,
          selectedSlotState: {
            kind: "loaded",
            detail: { slot: baseSlot, schedule: recurringSchedule, run: null, jobs: [] },
          },
          preloadedDrawer: { kind: "detail-panel", component: SlotDetailPanel },
        },
        form: null,
      },
    });
    const editSchedulePattern = />(?:<!--[^>]*-->|\s)*Edit schedule(?:<!--[^>]*-->|\s)*<\/button>/g;
    const editScheduleButtons = recurringRender.body.match(editSchedulePattern) ?? [];
    assert.equal(editScheduleButtons.length, 1, "expected exactly one Edit schedule button");

    const oneOffRender = render(SchedulePage, {
      props: {
        data: {
          ...makeSchedulePageData(),
          selectedSlotId: SLOT_ID,
          selectedSlotState: {
            kind: "loaded",
            detail: {
              slot: { ...baseSlot, schedulePublicId: "" },
              schedule: null,
              run: null,
              jobs: [],
            },
          },
          preloadedDrawer: { kind: "detail-panel", component: SlotDetailPanel },
        },
        form: null,
      },
    });
    const editSlotPattern = />(?:<!--[^>]*-->|\s)*Edit slot(?:<!--[^>]*-->|\s)*<\/button>/g;
    const editSlotButtons = oneOffRender.body.match(editSlotPattern) ?? [];
    assert.equal(editSlotButtons.length, 1, "expected exactly one Edit slot button");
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
