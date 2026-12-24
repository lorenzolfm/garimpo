import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

const PROJECT_ID = "01950000-0000-7000-8000-000000000001";
const SCHEDULE_ID = "01950000-0000-7000-8000-000000000101";
const SLOT_FAILED_ID = "01950000-0000-7000-8000-000000000201";
const SLOT_CRASHED_ID = "01950000-0000-7000-8000-000000000202";
const SLOT_DONE_ID = "01950000-0000-7000-8000-000000000203";
const RUN_OLD_PUBLIC_ID = "01950000-0000-7000-8000-000000000301";
const RUN_NEW_PUBLIC_ID = "01950000-0000-7000-8000-000000000302";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("../src/lib/schedule")} */
let scheduleLib;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let weekCalendarComponent;
/** @type {import("svelte").Component<any>} */
let slotDetailPanelComponent;

/** @param {Partial<import("../src/lib/schedule").SlotView>} overrides */
function makeSlot(overrides = {}) {
  return {
    publicId: SLOT_FAILED_ID,
    projectPublicId: PROJECT_ID,
    projectSlug: "garimpo",
    schedulePublicId: SCHEDULE_ID,
    scheduleDate: "2026-12-22",
    scheduleTimeZone: "UTC",
    kind: /** @type {"mutation"} */ ("mutation"),
    capacityUnit: "homelab-2",
    startsAt: "2026-12-22T01:00:00.000Z",
    endsAt: "2026-12-22T05:00:00.000Z",
    status: /** @type {"completed"} */ ("completed"),
    runId: "8412",
    runPublicId: RUN_OLD_PUBLIC_ID,
    runState: "failed",
    hasCrashedJob: false,
    failureReason: null,
    createdAt: "2026-12-21T00:00:00.000Z",
    updatedAt: "2026-12-22T01:00:01.000Z",
    shardIndex: 3,
    shardCount: 7,
    ...overrides,
  };
}

/** @param {Partial<import("../src/lib/schedule").ScheduleView>} overrides */
function makeSchedule(overrides = {}) {
  return {
    publicId: SCHEDULE_ID,
    projectPublicId: PROJECT_ID,
    projectSlug: "garimpo",
    kind: /** @type {"mutation"} */ ("mutation"),
    capacityUnit: "homelab-2",
    daysOfWeek: scheduleLib.everyNightDays(),
    startMinuteOfDay: 60,
    timeZone: "UTC",
    durationSeconds: 14400,
    enabled: true,
    createdAt: "2026-12-01T00:00:00.000Z",
    updatedAt: "2026-12-22T00:00:00.000Z",
    shardCount: 7,
    nextShard: 4,
    shardCoverage: null,
    lastRun: null,
    ...overrides,
  };
}

/** @param {Partial<import("../src/lib/schedule").SlotRunView>} overrides */
function makeRun(overrides = {}) {
  return {
    id: "8412",
    publicId: RUN_OLD_PUBLIC_ID,
    state: "failed",
    cancelReason: null,
    refName: "refs/heads/main",
    headSha: "abcdef1234567890",
    actor: "garimpo[bot]",
    createdAt: "2026-12-22T01:00:00.000Z",
    startedAt: "2026-12-22T01:00:00.000Z",
    finishedAt: "2026-12-22T01:00:01.000Z",
    ...overrides,
  };
}

before(async () => {
  vite = await createServer({
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
    logLevel: "silent",
  });
  scheduleLib = /** @type {typeof import("../src/lib/schedule")} */ (
    await vite.ssrLoadModule("/src/lib/schedule.ts")
  );
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  weekCalendarComponent = (
    await vite.ssrLoadModule("/src/lib/components/schedule/WeekCalendar.svelte")
  ).default;
  slotDetailPanelComponent = (
    await vite.ssrLoadModule("/src/lib/components/schedule/SlotDetailPanel.svelte")
  ).default;
});

after(async () => {
  if (vite) {
    await vite.close();
  }
});

describe("failed slot classification and visuals", () => {
  it("classifies completed failed slots as failed while preserving crash precedence", () => {
    assert.equal(
      scheduleLib.slotDisplayState({
        status: "completed",
        hasCrashedJob: false,
        runState: "failed",
      }),
      "failed",
    );
    assert.equal(
      scheduleLib.slotDisplayState({
        status: "completed",
        hasCrashedJob: true,
        runState: "failed",
      }),
      "crashed",
    );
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
        status: "active",
        hasCrashedJob: false,
        runState: "failed",
      }),
      "running",
    );
  });

  it("defines semantic error styling tokens for failed slots", () => {
    const visual = scheduleLib.SLOT_STATE_VISUALS.failed;
    assert.equal(visual.label, "failed");
    assert.match(visual.blockClass, /border-status-error-border/);
    assert.match(visual.blockClass, /bg-status-error-bg/);
    assert.match(visual.blockClass, /text-status-error-text/);
    assert.match(visual.badgeClass, /bg-status-error-bg/);
    assert.equal(visual.dotClass, "bg-status-error-dot");
  });
});

describe("resolveSlotFailureReason", () => {
  it("prefers slot.failureReason over schedule.lastRun and run.cancelReason", () => {
    const slotReason =
      "target garimpo-mutants requests 4 CPU / 4096 MiB, exceeding homelab-2 batch limit";
    const resolved = scheduleLib.resolveSlotFailureReason({
      slot: makeSlot({ failureReason: slotReason }),
      schedule: makeSchedule({
        lastRun: {
          runId: "8412",
          runPublicId: RUN_OLD_PUBLIC_ID,
          state: "failed",
          startedAt: "2026-12-22T01:00:00.000Z",
          finishedAt: "2026-12-22T01:00:01.000Z",
          failureReason: "newer or different summary",
        },
      }),
      run: makeRun({ cancelReason: "timeout" }),
    });
    assert.equal(resolved, slotReason);
  });

  it("falls back to matching schedule.lastRun.failureReason when slot reason is unset", () => {
    const lastRunReason = "target garimpo-mutants denied by batch admission";
    const resolved = scheduleLib.resolveSlotFailureReason({
      slot: makeSlot({ failureReason: null }),
      schedule: makeSchedule({
        lastRun: {
          runId: "8412",
          runPublicId: RUN_OLD_PUBLIC_ID,
          state: "failed",
          startedAt: "2026-12-22T01:00:00.000Z",
          finishedAt: "2026-12-22T01:00:01.000Z",
          failureReason: lastRunReason,
        },
      }),
      run: makeRun(),
    });
    assert.equal(resolved, lastRunReason);
  });

  it("does not leak schedule.lastRun.failureReason onto an older historical slot", () => {
    const resolved = scheduleLib.resolveSlotFailureReason({
      slot: makeSlot({
        runId: "8400",
        runPublicId: RUN_OLD_PUBLIC_ID,
        failureReason: null,
      }),
      schedule: makeSchedule({
        lastRun: {
          runId: "8499",
          runPublicId: RUN_NEW_PUBLIC_ID,
          state: "failed",
          startedAt: "2026-12-24T01:00:00.000Z",
          finishedAt: "2026-12-24T01:00:01.000Z",
          failureReason: "unrelated newer failure",
        },
      }),
      run: makeRun({ id: "8400", publicId: RUN_OLD_PUBLIC_ID }),
    });
    assert.equal(resolved, null);
  });

  it("resolves one-off slot failure reasons without a schedule", () => {
    const oneOffReason = "worker lost during one-off fuzzing";
    const resolved = scheduleLib.resolveSlotFailureReason({
      slot: makeSlot({
        schedulePublicId: null,
        scheduleDate: null,
        failureReason: oneOffReason,
      }),
      schedule: null,
      run: makeRun(),
    });
    assert.equal(resolved, oneOffReason);
  });

  it("formats run.cancelReason when no failureReason is recorded", () => {
    const resolved = scheduleLib.resolveSlotFailureReason({
      slot: makeSlot({
        status: "cancelled",
        runState: "cancelled",
        failureReason: null,
      }),
      schedule: makeSchedule(),
      run: makeRun({ state: "cancelled", cancelReason: "timeout" }),
    });
    assert.equal(resolved, "Run cancelled: Timed out");
  });
});

describe("WeekCalendar failed slot rendering", () => {
  it("renders failed slots with error styling and failed aria-label on desktop and mobile", () => {
    const failedSlot = makeSlot({
      publicId: SLOT_FAILED_ID,
      status: "completed",
      runState: "failed",
      hasCrashedJob: false,
    });
    const crashedSlot = makeSlot({
      publicId: SLOT_CRASHED_ID,
      projectSlug: "lune",
      kind: "fuzz",
      startsAt: "2026-12-23T01:00:00.000Z",
      endsAt: "2026-12-23T04:00:00.000Z",
      status: "completed",
      runState: "failed",
      hasCrashedJob: true,
      shardIndex: null,
      shardCount: null,
    });
    const doneSlot = makeSlot({
      publicId: SLOT_DONE_ID,
      projectSlug: "elo",
      kind: "fuzz",
      startsAt: "2026-12-21T01:00:00.000Z",
      endsAt: "2026-12-21T04:00:00.000Z",
      status: "completed",
      runState: "succeeded",
      hasCrashedJob: false,
      shardIndex: null,
      shardCount: null,
    });

    const rendered = render(weekCalendarComponent, {
      props: {
        slots: [doneSlot, failedSlot, crashedSlot],
        ciSchedules: [],
        ciScheduleRuns: [],
        weekStart: "2026-12-21",
        browserTimeZone: "UTC",
        now: new Date("2026-12-24T12:00:00.000Z"),
        selectedSlotId: SLOT_FAILED_ID,
        slotHref: (/** @type {string} */ id) => `/schedule?slot=${id}`,
        onSelectOpenSlot: () => {},
      },
    });

    const failedAriaMatches = rendered.body.match(
      /aria-label="garimpo mutation, shard 3\/7, failed,/g,
    );
    assert.equal(failedAriaMatches?.length, 2);
    assert.match(rendered.body, /aria-label="lune fuzz, crashed,/);
    assert.match(rendered.body, /aria-label="elo fuzz, done,/);
    assert.match(rendered.body, /border-status-error-border bg-status-error-bg/);
  });
});

describe("SlotDetailPanel failure reason banner", () => {
  /** @param {import("../src/lib/schedule").SlotDetailView} detail */
  function renderPanel(detail) {
    return render(slotDetailPanelComponent, {
      props: {
        detail,
        projects: [],
        browserTimeZone: "UTC",
        now: new Date("2026-12-24T12:00:00.000Z"),
        closeHref: "/schedule",
        onEditSchedule: () => {},
        onEditSlot: () => {},
        onActionCompleted: () => {},
      },
    });
  }

  it("renders error AlertBanner with slot.failureReason and failed badge", () => {
    const reason =
      "target garimpo-mutants requests 4 CPU / 4096 MiB, exceeding homelab-2 batch limit";
    const rendered = renderPanel({
      slot: makeSlot({ failureReason: reason }),
      schedule: makeSchedule(),
      run: makeRun(),
      jobs: [],
    });

    assert.match(rendered.body, /role="alert"/);
    assert.match(rendered.body, /Run failed/);
    assert.ok(rendered.body.includes(reason));
    assert.match(rendered.body, /bg-status-error-bg/);
  });

  it("renders graceful fallback with Open run link when no reason exists on a failed slot", () => {
    const rendered = renderPanel({
      slot: makeSlot({
        runId: "8400",
        runPublicId: RUN_OLD_PUBLIC_ID,
        failureReason: null,
      }),
      schedule: makeSchedule({
        lastRun: {
          runId: "8499",
          runPublicId: RUN_NEW_PUBLIC_ID,
          state: "failed",
          startedAt: "2026-12-24T01:00:00.000Z",
          finishedAt: "2026-12-24T01:00:01.000Z",
          failureReason: "newer run reason that must not leak",
        },
      }),
      run: makeRun({ id: "8400", publicId: RUN_OLD_PUBLIC_ID }),
      jobs: [],
    });

    assert.match(rendered.body, /role="alert"/);
    assert.match(rendered.body, /This run failed without a recorded failure reason\./);
    assert.match(rendered.body, /href="\/runs\/8400"/);
    assert.match(rendered.body, /Open run #8400/);
    assert.ok(!rendered.body.includes("newer run reason that must not leak"));
  });

  it("renders formatted cancelReason for cancelled slots", () => {
    const rendered = renderPanel({
      slot: makeSlot({
        status: "cancelled",
        runState: "cancelled",
        failureReason: null,
      }),
      schedule: makeSchedule(),
      run: makeRun({ state: "cancelled", cancelReason: "timeout" }),
      jobs: [],
    });

    assert.match(rendered.body, /role="alert"/);
    assert.match(rendered.body, /Run cancelled: Timed out/);
  });

  it("omits error AlertBanner for succeeded slots", () => {
    const rendered = renderPanel({
      slot: makeSlot({
        status: "completed",
        runState: "succeeded",
        failureReason: null,
      }),
      schedule: makeSchedule(),
      run: makeRun({ state: "succeeded" }),
      jobs: [],
    });

    assert.doesNotMatch(rendered.body, /role="alert"/);
  });
});
