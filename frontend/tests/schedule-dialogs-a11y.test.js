import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

const PROJECT_ID = "01950000-0000-7000-8000-000000000001";
const SCHEDULE_ID = "01950000-0000-7000-8000-000000000101";
const SLOT_SCHEDULED_ID = "01950000-0000-7000-8000-000000000201";
const SLOT_ACTIVE_ID = "01950000-0000-7000-8000-000000000202";
const SLOT_UPCOMING_ID = "01950000-0000-7000-8000-000000000203";
const RUN_PUBLIC_ID = "01950000-0000-7000-8000-000000000301";
const JOB_PUBLIC_ID = "01950000-0000-7000-8000-000000000401";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let SlotOverflow;
/** @typedef {import("../src/lib/components/schedule/SlotOverflow.svelte")} SlotOverflowModule */
/** @type {SlotOverflowModule["shouldCloseOverflowOnKeydown"]} */
let shouldCloseOverflowOnKeydown;
/** @type {import("svelte").Component<any>} */
let SlotBookingForm;
/** @type {import("svelte").Component<any>} */
let SlotDetailPanel;
/**
 * @typedef {import("../src/lib/components/schedule/SlotDetailPanel.svelte")}
 *   SlotDetailPanelModule
 */
/** @type {SlotDetailPanelModule["shouldDismissCancelConfirmationOnEscape"]} */
let shouldDismissCancelConfirmationOnEscape;
/** @type {SlotDetailPanelModule["cancelConfirmationPrompt"]} */
let cancelConfirmationPrompt;
/** @type {import("svelte").Component<any>} */
let SchedulePage;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  const overflowModule = await vite.ssrLoadModule(
    "/src/lib/components/schedule/SlotOverflow.svelte",
  );
  SlotOverflow = overflowModule.default;
  shouldCloseOverflowOnKeydown = overflowModule.shouldCloseOverflowOnKeydown;
  SlotBookingForm = (
    await vite.ssrLoadModule("/src/lib/components/schedule/SlotBookingForm.svelte")
  ).default;
  const detailPanelModule = await vite.ssrLoadModule(
    "/src/lib/components/schedule/SlotDetailPanel.svelte",
  );
  SlotDetailPanel = detailPanelModule.default;
  shouldDismissCancelConfirmationOnEscape =
    detailPanelModule.shouldDismissCancelConfirmationOnEscape;
  cancelConfirmationPrompt = detailPanelModule.cancelConfirmationPrompt;
  SchedulePage = (await vite.ssrLoadModule("/src/routes/schedule/+page.svelte")).default;
});

after(async () => {
  if (vite) {
    await vite.close();
  }
});

/**
 * @param {string} raw
 * @returns {string}
 */
function stripHtml(raw) {
  return raw
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(/<[^>]+>/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

/**
 * @returns {import("../src/lib/schedule").ProjectScheduleOption}
 */
function makeProject() {
  return {
    publicId: PROJECT_ID,
    slug: "garimpo",
    enabled: true,
    config: {
      status: "synced",
      targets: [
        {
          publicId: "01950000-0000-7000-8000-000000000501",
          name: "parser_fuzz",
          kind: "fuzz",
          enabled: true,
          cpuMillicores: 2000,
          memoryMib: 2048,
          defaultDurationSeconds: 3600,
        },
        {
          publicId: "01950000-0000-7000-8000-000000000502",
          name: "scheduler_mutants",
          kind: "mutation",
          enabled: true,
          cpuMillicores: 2000,
          memoryMib: 2048,
          defaultDurationSeconds: 3600,
        },
      ],
    },
    configSyncError: null,
  };
}

/**
 * @returns {import("../src/lib/schedule").WorkerOption}
 */
function makeWorker() {
  return {
    name: "homelab-2",
    status: "online",
    arch: "x86_64",
    fuzzCapable: true,
    paused: false,
    batchLane: {
      maxCpuMillicores: 4000,
      maxMemoryMib: 8192,
    },
  };
}

/**
 * @param {Partial<import("../src/lib/schedule").ScheduleView>} overrides
 * @returns {import("../src/lib/schedule").ScheduleView}
 */
function makeSchedule(overrides = {}) {
  return {
    publicId: SCHEDULE_ID,
    projectPublicId: PROJECT_ID,
    projectSlug: "garimpo",
    kind: "mutation",
    capacityUnit: "homelab-2",
    timeZone: "UTC",
    startMinuteOfDay: 1320,
    durationSeconds: 7200,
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
    shardCount: 4,
    nextShard: 1,
    shardCoverage: null,
    lastRun: null,
    createdAt: "2026-12-20T00:00:00.000Z",
    updatedAt: "2026-12-20T00:00:00.000Z",
    ...overrides,
  };
}

/**
 * @param {Partial<import("../src/lib/schedule").SlotView>} overrides
 * @returns {import("../src/lib/schedule").SlotView}
 */
function makeSlot(overrides = {}) {
  return {
    publicId: SLOT_SCHEDULED_ID,
    projectPublicId: PROJECT_ID,
    projectSlug: "garimpo",
    schedulePublicId: SCHEDULE_ID,
    scheduleDate: "2026-12-22",
    scheduleTimeZone: "UTC",
    kind: "mutation",
    capacityUnit: "homelab-2",
    startsAt: "2026-12-22T22:00:00.000Z",
    endsAt: "2026-12-23T00:00:00.000Z",
    status: "scheduled",
    runId: "8412",
    runPublicId: RUN_PUBLIC_ID,
    runState: null,
    hasCrashedJob: false,
    failureReason: null,
    createdAt: "2026-12-21T00:00:00.000Z",
    updatedAt: "2026-12-21T00:00:00.000Z",
    shardIndex: 1,
    shardCount: 4,
    ...overrides,
  };
}

describe("SlotOverflow viewport clamping, touch targets, and Escape handling", () => {
  it("guards IME, defaultPrevented, modifiers, and external modals on Escape", () => {
    assert.equal(shouldCloseOverflowOnKeydown(false, { key: "Escape", isComposing: false }), false);
    assert.equal(shouldCloseOverflowOnKeydown(true, { key: "Escape", isComposing: true }), false);
    assert.equal(
      shouldCloseOverflowOnKeydown(true, { key: "Escape", defaultPrevented: true }),
      false,
    );
    assert.equal(shouldCloseOverflowOnKeydown(true, { key: "Escape", ctrlKey: true }), false);
    assert.equal(shouldCloseOverflowOnKeydown(true, { key: "Escape", altKey: true }), false);
    assert.equal(shouldCloseOverflowOnKeydown(true, { key: "Escape", metaKey: true }), false);
    assert.equal(shouldCloseOverflowOnKeydown(true, { key: "Escape", shiftKey: true }), false);
    assert.equal(shouldCloseOverflowOnKeydown(true, { key: "Escape" }, true), false);
    assert.equal(shouldCloseOverflowOnKeydown(true, { key: "Enter", isComposing: false }), false);
    assert.equal(shouldCloseOverflowOnKeydown(true, { key: "Escape", isComposing: false }), true);
    assert.equal(shouldCloseOverflowOnKeydown(true, { key: "Escape" }), true);
    assert.throws(
      () => shouldCloseOverflowOnKeydown(/** @type {any} */ ("yes"), { key: "Escape" }),
      /overflow open flag must be a boolean/,
    );
  });

  it("clamps dialog width, scrolls, stops Escape propagation, and sizes controls", () => {
    const source = readFileSync(
      new URL("../src/lib/components/schedule/SlotOverflow.svelte", import.meta.url),
      "utf8",
    );

    assert.match(source, /max-w-\[calc\(100vw-2rem\)\]/);
    assert.match(source, /max-h-\[min\(24rem,70vh\)\]/);
    assert.match(source, /\boverflow-y-auto\b/);
    assert.doesNotMatch(source, /\bmin-h-7\b/);

    const keydownBody = source.match(/function\s+handleWindowKeydown[\s\S]*?\n  \}/);
    assert.ok(keydownBody, "expected handleWindowKeydown function");
    assert.match(
      keydownBody[0],
      /shouldCloseOverflowOnKeydown\(open,\s*event,\s*externalDialogOpen\)/,
    );
    assert.match(keydownBody[0], /event\.preventDefault\(\)/);
    assert.match(keydownBody[0], /event\.stopPropagation\(\)/);
    assert.match(keydownBody[0], /closeAndRestoreFocus\(\)/);

    const { body } = render(SlotOverflow, {
      props: {
        group: {
          id: "2026-12-22-overflow-0",
          startMinute: 60,
          endMinute: 300,
          hiddenCount: 3,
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

    const triggerMatch = body.match(/<button\b[^>]*aria-haspopup="dialog"[^>]*>/);
    assert.ok(triggerMatch, "expected SlotOverflow trigger button");
    assert.match(triggerMatch[0], /\bmin-h-11\b/);
    assert.match(triggerMatch[0], /\bsm:min-h-9\b/);
  });
});

describe("SlotBookingForm ARIA semantics, presets, and touch targets", () => {
  it("adds Duration fieldset/legend, preset aria-pressed, touch targets, and role=status", () => {
    const { body } = render(SlotBookingForm, {
      props: {
        mode: { kind: "new" },
        projects: [makeProject()],
        workers: [makeWorker()],
        existingSlots: [],
        browserTimeZone: "UTC",
        now: new Date("2026-12-22T10:00:00.000Z"),
        serverProblem: null,
        initialValues: {
          projectPublicId: PROJECT_ID,
          kind: "mutation",
          capacityUnit: "homelab-2",
          repeat: "every_night",
          durationMinutes: "240",
          shardCount: "4",
        },
        onClose: () => {},
        onSuccess: () => {},
      },
    });

    const toggleMatch = body.match(
      /<button\b[^>]*>[\s\S]*?(?:Type custom|Pick paired)[\s\S]*?<\/button>/,
    );
    assert.ok(toggleMatch, "expected machine input mode toggle button");
    assert.match(toggleMatch[0], /\bmin-h-11\b/);
    assert.match(toggleMatch[0], /\bsm:min-h-9\b/);

    const durationFieldset = body.match(
      /<fieldset\b[^>]*>\s*<legend\b[^>]*>Duration<\/legend>[\s\S]*?<\/fieldset>/,
    );
    assert.ok(durationFieldset, "expected Duration group to use <fieldset> and <legend>");

    const durationPresets = [
      ...durationFieldset[0].matchAll(/<button\b[^>]*>([\s\S]*?)<\/button>/g),
    ];
    assert.ok(durationPresets.length >= 4, "expected duration preset buttons");
    const pressedDurations = durationPresets.filter(([html]) => /\baria-pressed="true"/.test(html));
    assert.equal(pressedDurations.length, 1, "expected exactly one active duration preset");
    assert.equal(stripHtml(pressedDurations[0][1]), "4h");
    for (const [html] of durationPresets) {
      assert.match(html, /\baria-pressed="(?:true|false)"/);
      assert.match(html, /\bmin-h-11\b/);
      assert.match(html, /\bmin-w-11\b/);
      assert.match(html, /\bsm:min-h-9\b/);
    }

    const allButtons = [...body.matchAll(/<button\b[^>]*>([\s\S]*?)<\/button>/g)];
    const shardPresets = allButtons.filter(([, inner]) => /^\d+\s+shards?$/.test(stripHtml(inner)));
    assert.ok(shardPresets.length >= 3, "expected mutation shard preset buttons");
    const pressedShards = shardPresets.filter(([html]) => /\baria-pressed="true"/.test(html));
    assert.equal(pressedShards.length, 1, "expected exactly one active shard preset");
    assert.equal(stripHtml(pressedShards[0][1]), "4 shards");
    for (const [html] of shardPresets) {
      assert.match(html, /\baria-pressed="(?:true|false)"/);
      assert.match(html, /\bmin-h-11\b/);
      assert.match(html, /\bsm:min-h-9\b/);
    }

    const statusMatch = body.match(/<p\b[^>]*role="status"[^>]*>([\s\S]*?)<\/p>/);
    assert.ok(statusMatch, "expected conflict-free confirmation paragraph to have role=status");
    assert.match(stripHtml(statusMatch[1]), /^No conflicts found across /);
  });
});

describe("SlotDetailPanel stationary action bar, docked cancel strip, and log links", () => {
  it("renders stationary action controls and 44px mobile log links", () => {
    const slot = makeSlot({ status: "scheduled" });
    const schedule = makeSchedule();
    const { body } = render(SlotDetailPanel, {
      props: {
        detail: {
          slot,
          schedule,
          run: {
            id: "8412",
            publicId: RUN_PUBLIC_ID,
            state: "running",
            cancelReason: null,
            refName: "refs/heads/main",
            headSha: "abcdef1234567890",
            actor: "garimpo[bot]",
            createdAt: "2026-12-22T22:00:00.000Z",
            startedAt: "2026-12-22T22:00:00.000Z",
            finishedAt: null,
          },
          jobs: [
            {
              id: "9001",
              publicId: JOB_PUBLIC_ID,
              name: "mutation:scheduler_mutants",
              targetName: "scheduler_mutants",
              kind: "mutation",
              state: "running",
              attempt: 1,
              maxAttempts: 1,
              startedAt: "2026-12-22T22:00:05.000Z",
              stoppingAt: null,
              finishedAt: null,
              budgetSeconds: 3600,
              exitCode: null,
              shard: { index: 1, count: 4 },
            },
          ],
        },
        projects: [makeProject()],
        workers: [makeWorker()],
        browserTimeZone: "UTC",
        now: new Date("2026-12-22T21:00:00.000Z"),
        closeHref: "/schedule",
        onEditSchedule: () => {},
        onEditSlot: () => {},
        onActionCompleted: () => {},
      },
    });

    const cancelButton = body.match(/<button\b[^>]*>[\s\S]*?Cancel this night[\s\S]*?<\/button>/);
    assert.ok(cancelButton, "expected Cancel this night button in action bar");
    assert.match(cancelButton[0], /\baria-expanded="false"/);
    assert.match(cancelButton[0], /\baria-controls="slot-cancel-confirmation"/);
    assert.match(cancelButton[0], /\bmin-h-11\b/);

    const logLink = body.match(/<a\b[^>]*href="\/runs\/8412#job-9001"[^>]*>([\s\S]*?)<\/a>/);
    assert.ok(logLink, "expected job log link");
    assert.match(logLink[0], /\bmin-h-11\b/);
    assert.match(logLink[0], /\bsm:min-h-9\b/);
    assert.match(logLink[0], /\binline-flex\b/);
  });

  it("docks cancel confirmation below the action bar without replacing sibling buttons", () => {
    const source = readFileSync(
      new URL("../src/lib/components/schedule/SlotDetailPanel.svelte", import.meta.url),
      "utf8",
    );

    const actionBarEnd = source.indexOf("{#if canCancel && confirmingCancel}");
    assert.ok(actionBarEnd > 0, "expected dedicated docked cancel confirmation block");

    const beforeDockedStrip = source.slice(0, actionBarEnd);
    const dockedStrip = source.slice(actionBarEnd, source.indexOf("{#if jobs.length > 0}"));

    assert.match(beforeDockedStrip, /aria-controls="slot-cancel-confirmation"/);
    assert.match(beforeDockedStrip, /variant=\{confirmingCancel \? "destructive" : "secondary"\}/);
    assert.match(beforeDockedStrip, /Edit schedule/);
    assert.match(beforeDockedStrip, /Pause schedule/);
    assert.doesNotMatch(beforeDockedStrip, /Confirm cancel/);

    assert.match(dockedStrip, /id="slot-cancel-confirmation"/);
    assert.match(dockedStrip, /Confirm cancel/);
    assert.match(dockedStrip, /Keep slot/);
    assert.match(source, /async function openCancelConfirmation[\s\S]*keepSlotButton\?\.focus\(\)/);
    assert.match(
      source,
      /async function dismissCancelConfirmation[\s\S]*cancelTriggerButton\?\.focus\(\)/,
    );
  });

  it("guards card-mode cancel Escape and formats status-accurate cancel prompts", () => {
    assert.equal(
      shouldDismissCancelConfirmationOnEscape({
        surface: "card",
        hasCloseHandler: false,
        canDismiss: true,
        externalDialogOpen: false,
        event: { key: "Escape", isComposing: false },
      }),
      true,
    );
    assert.equal(
      shouldDismissCancelConfirmationOnEscape({
        surface: "drawer",
        hasCloseHandler: false,
        canDismiss: true,
        externalDialogOpen: false,
        event: { key: "Escape" },
      }),
      false,
    );
    assert.equal(
      shouldDismissCancelConfirmationOnEscape({
        surface: "card",
        hasCloseHandler: true,
        canDismiss: true,
        externalDialogOpen: false,
        event: { key: "Escape" },
      }),
      false,
    );
    assert.equal(
      shouldDismissCancelConfirmationOnEscape({
        surface: "card",
        hasCloseHandler: false,
        canDismiss: false,
        externalDialogOpen: false,
        event: { key: "Escape" },
      }),
      false,
    );
    assert.equal(
      shouldDismissCancelConfirmationOnEscape({
        surface: "card",
        hasCloseHandler: false,
        canDismiss: true,
        externalDialogOpen: true,
        event: { key: "Escape" },
      }),
      false,
    );
    assert.equal(
      shouldDismissCancelConfirmationOnEscape({
        surface: "card",
        hasCloseHandler: false,
        canDismiss: true,
        externalDialogOpen: false,
        event: { key: "Escape", defaultPrevented: true },
      }),
      false,
    );
    assert.equal(
      shouldDismissCancelConfirmationOnEscape({
        surface: "card",
        hasCloseHandler: false,
        canDismiss: true,
        externalDialogOpen: false,
        event: { key: "Escape", isComposing: true },
      }),
      false,
    );
    assert.equal(
      shouldDismissCancelConfirmationOnEscape({
        surface: "card",
        hasCloseHandler: false,
        canDismiss: true,
        externalDialogOpen: false,
        event: { key: "Escape", ctrlKey: true },
      }),
      false,
    );

    assert.equal(
      cancelConfirmationPrompt(
        { status: "active", projectSlug: "garimpo", kind: "mutation" },
        true,
      ),
      "Cancel this running garimpo mutation slot?",
    );
    assert.equal(
      cancelConfirmationPrompt(
        { status: "scheduled", projectSlug: "garimpo", kind: "mutation" },
        true,
      ),
      "Cancel this scheduled garimpo mutation slot?",
    );
    assert.equal(
      cancelConfirmationPrompt(
        { status: "scheduled", projectSlug: "garimpo", kind: "fuzz" },
        false,
      ),
      "Cancel this garimpo fuzz slot?",
    );
    assert.throws(
      () =>
        cancelConfirmationPrompt(
          { status: "completed", projectSlug: "garimpo", kind: "fuzz" },
          false,
        ),
      /requires cancellable slot status/,
    );
  });
});

describe("schedule/+page.svelte heading ID, reduced-motion, StatusBadge, and touch targets", () => {
  it("moves recurring heading ID, guards pulse, uses StatusBadge, and sizes mobile links", () => {
    const activeSlot = makeSlot({
      publicId: SLOT_ACTIVE_ID,
      status: "active",
      runState: "running",
      startsAt: "2026-12-22T20:00:00.000Z",
      endsAt: "2026-12-22T22:00:00.000Z",
      shardIndex: 1,
      shardCount: 4,
    });
    const upcomingSlot = makeSlot({
      publicId: SLOT_UPCOMING_ID,
      status: "scheduled",
      startsAt: "2026-12-22T23:00:00.000Z",
      endsAt: "2026-12-23T01:00:00.000Z",
      shardIndex: 2,
      shardCount: 4,
    });
    const failedSchedule = makeSchedule({
      lastRun: {
        runId: "8400",
        runPublicId: RUN_PUBLIC_ID,
        state: "failed",
        startedAt: "2026-12-21T22:00:00.000Z",
        finishedAt: "2026-12-21T22:10:00.000Z",
        failureReason: "worker exited with code 1 while running scheduler_mutants",
      },
    });

    const { body } = render(SchedulePage, {
      props: {
        data: {
          loadedAt: "2026-12-22T21:00:00.000Z",
          weekStart: "2026-12-21",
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
          projects: [makeProject()],
          workers: [makeWorker()],
          schedules: [failedSchedule],
          slots: [activeSlot, upcomingSlot],
          ciSchedules: [],
          ciScheduleRuns: [],
          idleRuns: [],
          idleRunsProblem: null,
          preloadedDrawer: { kind: "none" },
        },
        form: null,
      },
    });

    const recurringHeading = body.match(
      /<h2\b[^>]*id="recurring-schedules-heading"[^>]*>([\s\S]*?)<\/h2>/,
    );
    assert.ok(recurringHeading, "expected recurring-schedules-heading on <h2>");
    assert.equal(stripHtml(recurringHeading[1]), "Recurring schedules");
    assert.doesNotMatch(body, /<div\b[^>]*id="recurring-schedules-heading"/);

    assert.match(
      body,
      /<span\b[^>]*animate-pulse[^>]*motion-reduce:animate-none[^>]*><\/span>\s*Running now/,
    );

    assert.doesNotMatch(body, /border-category-border/);
    assert.match(body, /shard 1\/4/);
    assert.match(body, /shard 2\/4/);

    const showFullReason = body.match(/<button\b[^>]*>[\s\S]*?Show full reason[\s\S]*?<\/button>/);
    assert.ok(showFullReason, "expected Show full reason button");
    assert.match(showFullReason[0], /\bmin-h-11\b/);
    assert.match(showFullReason[0], /\bsm:min-h-9\b/);

    const viewIdleRuns = body.match(
      /<a\b[^>]*href="\/runs\?trigger=idle"[^>]*>[\s\S]*?View all idle runs[\s\S]*?<\/a>/,
    );
    assert.ok(viewIdleRuns, "expected View all idle runs link");
    assert.match(viewIdleRuns[0], /\bmin-h-11\b/);
    assert.match(viewIdleRuns[0], /\bsm:min-h-9\b/);
  });
});
