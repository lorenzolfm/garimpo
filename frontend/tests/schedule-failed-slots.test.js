import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/schedule")} */
let scheduleLib;
/** @type {typeof import("../src/lib/week-calendar")} */
let weekCalendarLib;
/** @type {import("svelte").Component<any>} */
let WeekCalendar;
/** @type {import("svelte").Component<any>} */
let SlotDetailPanel;

const PROJECT_ID = "0194b1a0-0000-7000-8000-000000000001";
const SCHEDULE_ID = "0194b1a0-0000-7000-8000-000000000010";
const SLOT_ID = "0194b1a0-0000-7000-8000-000000000100";
const RUN_PUBLIC_ID = "0194b1a0-0000-7000-8000-000000000200";
const NEWER_RUN_PUBLIC_ID = "0194b1a0-0000-7000-8000-000000000201";

/**
 * @param {Partial<import("../src/lib/schedule").SlotView>} [overrides]
 * @returns {import("../src/lib/schedule").SlotView}
 */
function makeSlot(overrides = {}) {
  return {
    publicId: SLOT_ID,
    projectPublicId: PROJECT_ID,
    projectSlug: "garimpo",
    schedulePublicId: SCHEDULE_ID,
    scheduleDate: "2026-12-22",
    scheduleTimeZone: "UTC",
    kind: "mutation",
    capacityUnit: "homelab-2",
    startsAt: "2026-12-22T01:00:00.000Z",
    endsAt: "2026-12-22T05:00:00.000Z",
    status: "completed",
    runId: "8412",
    runPublicId: RUN_PUBLIC_ID,
    runState: "failed",
    hasCrashedJob: false,
    failureReason: null,
    createdAt: "2026-12-21T00:00:00.000Z",
    updatedAt: "2026-12-22T01:00:02.000Z",
    shardIndex: 3,
    shardCount: 7,
    ...overrides,
  };
}

/**
 * @param {Partial<import("../src/lib/schedule").ScheduleView>} [overrides]
 * @returns {import("../src/lib/schedule").ScheduleView}
 */
function makeSchedule(overrides = {}) {
  return {
    publicId: SCHEDULE_ID,
    projectPublicId: PROJECT_ID,
    projectSlug: "garimpo",
    kind: "mutation",
    capacityUnit: "homelab-2",
    daysOfWeek: {
      monday: true,
      tuesday: true,
      wednesday: true,
      thursday: true,
      friday: true,
      saturday: true,
      sunday: true,
    },
    startMinuteOfDay: 60,
    timeZone: "UTC",
    durationSeconds: 14_400,
    enabled: true,
    createdAt: "2026-12-01T00:00:00.000Z",
    updatedAt: "2026-12-21T00:00:00.000Z",
    shardCount: 7,
    nextShard: 4,
    shardCoverage: null,
    lastRun: null,
    ...overrides,
  };
}

/**
 * @param {Partial<import("../src/lib/schedule").SlotRunView>} [overrides]
 * @returns {import("../src/lib/schedule").SlotRunView}
 */
function makeRun(overrides = {}) {
  return {
    id: "8412",
    publicId: RUN_PUBLIC_ID,
    state: "failed",
    cancelReason: null,
    refName: "refs/heads/main",
    headSha: "abcdef1234567890",
    actor: "garimpo[bot]",
    createdAt: "2026-12-22T01:00:00.000Z",
    startedAt: "2026-12-22T01:00:01.000Z",
    finishedAt: "2026-12-22T01:00:02.000Z",
    ...overrides,
  };
}

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  scheduleLib = /** @type {typeof import("../src/lib/schedule")} */ (
    await vite.ssrLoadModule("/src/lib/schedule.ts")
  );
  weekCalendarLib = /** @type {typeof import("../src/lib/week-calendar")} */ (
    await vite.ssrLoadModule("/src/lib/week-calendar.ts")
  );
  WeekCalendar = (await vite.ssrLoadModule("/src/lib/components/schedule/WeekCalendar.svelte"))
    .default;
  SlotDetailPanel = (
    await vite.ssrLoadModule("/src/lib/components/schedule/SlotDetailPanel.svelte")
  ).default;
});

after(async () => {
  await vite?.close();
});

describe("failed slot display state classification", () => {
  it("classifies completed non-crashed failed runs as failed", () => {
    assert.equal(
      scheduleLib.slotDisplayState({
        status: "completed",
        hasCrashedJob: false,
        runState: "failed",
      }),
      "failed",
    );
  });

  it("preserves crash precedence over failed runState", () => {
    assert.equal(
      scheduleLib.slotDisplayState({
        status: "completed",
        hasCrashedJob: true,
        runState: "failed",
      }),
      "crashed",
    );
  });

  it("classifies completed succeeded or unspecified runState slots as done", () => {
    assert.equal(
      scheduleLib.slotDisplayState({
        status: "completed",
        hasCrashedJob: false,
        runState: "succeeded",
      }),
      "done",
    );
    assert.equal(
      scheduleLib.slotDisplayState({
        status: "completed",
        hasCrashedJob: false,
        runState: null,
      }),
      "done",
    );
    assert.equal(
      scheduleLib.slotDisplayState({
        status: "completed",
        hasCrashedJob: false,
      }),
      "done",
    );
  });

  it("uses semantic error tokens for SLOT_STATE_VISUALS.failed", () => {
    const visual = scheduleLib.SLOT_STATE_VISUALS.failed;
    assert.equal(visual.label, "failed");
    assert.equal(visual.tone, "error");
    assert.match(visual.blockClass, /border-status-error-border/);
    assert.match(visual.blockClass, /bg-status-error-bg/);
    assert.match(visual.blockClass, /text-status-error-text/);
    assert.equal(visual.dotClass, "bg-status-error-dot");
  });
});

describe("slotFailureReason resolution", () => {
  const denial =
    "Run failed: target garimpo-mutants requests 4 CPU / 4096 MiB, exceeding homelab-2 limit";

  it("prefers slot.failureReason for current failed slots", () => {
    const reason = scheduleLib.slotFailureReason({
      slot: makeSlot({ failureReason: denial }),
      schedule: makeSchedule({
        lastRun: {
          runId: "8412",
          runPublicId: RUN_PUBLIC_ID,
          state: "failed",
          startedAt: "2026-12-22T01:00:01.000Z",
          finishedAt: "2026-12-22T01:00:02.000Z",
          failureReason: "stale schedule summary",
        },
      }),
      run: makeRun(),
    });
    assert.equal(reason, denial);
  });

  it("returns stored slot.failureReason for historical slots even after a newer run", () => {
    const historicalReason = "historical night admission failure";
    const reason = scheduleLib.slotFailureReason({
      slot: makeSlot({ failureReason: historicalReason }),
      schedule: makeSchedule({
        lastRun: {
          runId: "9001",
          runPublicId: NEWER_RUN_PUBLIC_ID,
          state: "succeeded",
          startedAt: "2026-12-23T01:00:01.000Z",
          finishedAt: "2026-12-23T04:00:00.000Z",
          failureReason: null,
        },
      }),
      run: makeRun(),
    });
    assert.equal(reason, historicalReason);
  });

  it("does not leak an unrelated schedule.lastRun.failureReason onto historical slots", () => {
    const reason = scheduleLib.slotFailureReason({
      slot: makeSlot({ failureReason: null }),
      schedule: makeSchedule({
        lastRun: {
          runId: "9001",
          runPublicId: NEWER_RUN_PUBLIC_ID,
          state: "failed",
          startedAt: "2026-12-23T01:00:01.000Z",
          finishedAt: "2026-12-23T01:00:02.000Z",
          failureReason: "newer night failure",
        },
      }),
      run: makeRun(),
    });
    assert.equal(reason, null);
  });

  it("falls back to matching schedule.lastRun.failureReason when slot reason is unset", () => {
    const reason = scheduleLib.slotFailureReason({
      slot: makeSlot({ failureReason: null }),
      schedule: makeSchedule({
        lastRun: {
          runId: "8412",
          runPublicId: RUN_PUBLIC_ID,
          state: "failed",
          startedAt: "2026-12-22T01:00:01.000Z",
          finishedAt: "2026-12-22T01:00:02.000Z",
          failureReason: denial,
        },
      }),
      run: makeRun(),
    });
    assert.equal(reason, denial);
  });

  it("resolves slot.failureReason for one-off failed slots without a schedule", () => {
    const reason = scheduleLib.slotFailureReason({
      slot: makeSlot({
        schedulePublicId: null,
        scheduleDate: null,
        scheduleTimeZone: null,
        failureReason: denial,
      }),
      schedule: null,
      run: makeRun(),
    });
    assert.equal(reason, denial);
  });

  it("formats run.cancelReason for cancelled slots and ignores unspecified", () => {
    const cancelledReason = scheduleLib.slotFailureReason({
      slot: makeSlot({ status: "cancelled", runState: "cancelled", failureReason: null }),
      schedule: null,
      run: makeRun({ state: "cancelled", cancelReason: "timeout" }),
    });
    assert.equal(cancelledReason, "Run cancelled: Timed out");

    const unspecifiedReason = scheduleLib.slotFailureReason({
      slot: makeSlot({ status: "cancelled", runState: "cancelled", failureReason: null }),
      schedule: null,
      run: makeRun({ state: "cancelled", cancelReason: "unspecified" }),
    });
    assert.equal(unspecifiedReason, null);
  });
});

describe("WeekCalendar and SlotDetailPanel failed slot rendering", () => {
  it("renders failed slots with error styling and failed aria-label on desktop and mobile", () => {
    const slot = makeSlot();
    const segmentsByDay = scheduleLib.segmentSlotsForWeek([slot], "2026-12-21", "UTC");
    const segment = segmentsByDay["2026-12-22"][0];
    assert.equal(segment.displayState, "failed");
    const expectedAria = weekCalendarLib.segmentAriaLabel(segment, "UTC");
    assert.match(expectedAria, /garimpo mutation, shard 3\/7, failed, 01:00–05:00 on homelab-2/);

    const { body } = render(WeekCalendar, {
      props: {
        slots: [slot],
        ciSchedules: [],
        ciScheduleRuns: [],
        weekStart: "2026-12-21",
        browserTimeZone: "UTC",
        now: new Date("2026-12-24T11:30:00.000Z"),
        selectedSlotId: slot.publicId,
        slotHref: (/** @type {string} */ id) => `/schedule?slot=${id}`,
        onSelectOpenSlot: () => {},
      },
    });
    const ariaMatches = body.match(
      /garimpo mutation, shard 3\/7, failed, 01:00–05:00 on homelab-2/g,
    );
    assert.equal(ariaMatches?.length, 2, "expected failed aria-label on both desktop and mobile");
    assert.match(body, /border-status-error-border bg-status-error-bg text-status-error-text/);
    assert.doesNotMatch(body, /bg-status-ok-bg/);
  });

  it("renders error AlertBanner with failure reason in SlotDetailPanel", () => {
    const denial =
      "target garimpo-mutants requests 4 CPU / 4096 MiB, exceeding homelab-2 batch admission limit";
    const { body } = render(SlotDetailPanel, {
      props: {
        detail: {
          slot: makeSlot({ failureReason: denial }),
          schedule: makeSchedule(),
          run: makeRun(),
          jobs: [],
        },
        projects: [],
        browserTimeZone: "UTC",
        now: new Date("2026-12-24T11:30:00.000Z"),
        closeHref: "/schedule",
        onEditSchedule: () => {},
        onEditSlot: () => {},
        onActionCompleted: () => {},
      },
    });
    assert.match(body, /role="alert"/);
    assert.match(body, /border-status-error-border bg-status-error-bg text-status-error-text/);
    assert.ok(body.includes(denial));
    assert.match(body, /Open run #8412/);
  });

  it("falls back gracefully with run link when a failed slot has no stored reason", () => {
    const { body } = render(SlotDetailPanel, {
      props: {
        detail: {
          slot: makeSlot({ failureReason: null }),
          schedule: null,
          run: makeRun(),
          jobs: [],
        },
        projects: [],
        browserTimeZone: "UTC",
        now: new Date("2026-12-24T11:30:00.000Z"),
        closeHref: "/schedule",
        onEditSchedule: () => {},
        onEditSlot: () => {},
        onActionCompleted: () => {},
      },
    });
    assert.match(body, /role="alert"/);
    assert.match(body, /This slot's run failed\./);
    assert.match(body, /href="\/runs\/8412"/);
    assert.match(body, /Open run #8412/);
  });
});
