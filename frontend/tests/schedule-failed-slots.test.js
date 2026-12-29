import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

const PROJECT_ID = "01950000-0000-7000-8000-000000000001";
const SCHEDULE_ID = "01950000-0000-7000-8000-000000000101";
const SLOT_FAILED_ID = "01950000-0000-7000-8000-000000000201";
const SLOT_CRASHED_ID = "01950000-0000-7000-8000-000000000202";
const SLOT_DONE_ID = "01950000-0000-7000-8000-000000000203";
const RUN_PUBLIC_ID = "01950000-0000-7000-8000-000000000301";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("../src/lib/schedule")} */
let scheduleLib;
/** @type {typeof import("../src/lib/week-calendar")} */
let weekCalendarLib;
/** @type {typeof import("../src/lib/server/schedule")} */
let serverScheduleLib;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let weekCalendarComponent;
/** @type {import("svelte").Component<any>} */
let slotDetailPanelComponent;
/** @type {import("svelte").Component<any>} */
let schedulePageComponent;

/**
 * @param {Partial<import("../src/lib/schedule").SlotView>} overrides
 * @returns {import("../src/lib/schedule").SlotView}
 */
function makeSlot(overrides = {}) {
  return {
    publicId: SLOT_FAILED_ID,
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
    publicId: RUN_PUBLIC_ID,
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
  weekCalendarLib = /** @type {typeof import("../src/lib/week-calendar")} */ (
    await vite.ssrLoadModule("/src/lib/week-calendar.ts")
  );
  serverScheduleLib = /** @type {typeof import("../src/lib/server/schedule")} */ (
    await vite.ssrLoadModule("/src/lib/server/schedule.ts")
  );
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  weekCalendarComponent = (
    await vite.ssrLoadModule("/src/lib/components/schedule/WeekCalendar.svelte")
  ).default;
  slotDetailPanelComponent = (
    await vite.ssrLoadModule("/src/lib/components/schedule/SlotDetailPanel.svelte")
  ).default;
  schedulePageComponent = (await vite.ssrLoadModule("/src/routes/schedule/+page.svelte")).default;
});

after(async () => {
  if (vite) {
    await vite.close();
  }
});

describe("failed slot classification and visuals", () => {
  it("classifies completed slots by their run's result and puts a crash first", () => {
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
        runState: "cancelled",
      }),
      "cancelled",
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
    assert.equal(visual.tone, "error");
    assert.match(visual.blockClass, /border-status-error-border/);
    assert.match(visual.blockClass, /bg-status-error-bg/);
    assert.match(visual.blockClass, /text-status-error-text/);
    assert.equal(visual.dotClass, "bg-status-error-dot");
  });
});

describe("slotView", () => {
  const slotProto = {
    publicId: SLOT_FAILED_ID,
    projectPublicId: PROJECT_ID,
    projectSlug: "garimpo",
    kind: 1,
    capacityUnit: "homelab-2",
    startsAt: { seconds: 1_798_000_000n, nanos: 0 },
    endsAt: { seconds: 1_798_003_600n, nanos: 0 },
    status: 3,
    runId: 8412n,
    runPublicId: RUN_PUBLIC_ID,
    runState: 4,
    hasCrashedJob: false,
    failureReason: "  batch admission denied on homelab-2\n",
  };

  it("carries the failure reason of the slot's own run", () => {
    const slot = serverScheduleLib.slotView(slotProto);
    assert.equal(slot.runState, "failed");
    assert.equal(slot.failureReason, "batch admission denied on homelab-2");
    assert.equal(
      serverScheduleLib.slotView({ ...slotProto, failureReason: undefined }).failureReason,
      null,
    );
  });

  it("rejects a reason on a run that did not fail, and a run without its state", () => {
    assert.throws(
      () => serverScheduleLib.slotView({ ...slotProto, runState: 3 }),
      /has failure_reason on state 'succeeded'/,
    );
    assert.throws(
      () =>
        serverScheduleLib.slotView({
          ...slotProto,
          runState: undefined,
          failureReason: undefined,
        }),
      /run_id and run_state disagree/,
    );
    assert.throws(
      () =>
        serverScheduleLib.slotView({
          ...slotProto,
          status: 4,
          runId: undefined,
          failureReason: undefined,
        }),
      /run_id and run_state disagree/,
    );
  });
});

describe("slotRunProblem", () => {
  it("titles the problem by the run's result, also before the slot completes", () => {
    const failureReason = "worker lost during fuzzing";
    const run = makeRun();
    assert.deepEqual(scheduleLib.slotRunProblem({ slot: makeSlot({ failureReason }), run }), {
      title: "Run failed",
      reason: failureReason,
    });
    assert.deepEqual(
      scheduleLib.slotRunProblem({ slot: makeSlot({ status: "active", failureReason }), run }),
      { title: "Run failed", reason: failureReason },
    );
    assert.deepEqual(
      scheduleLib.slotRunProblem({ slot: makeSlot({ hasCrashedJob: true, failureReason }), run }),
      { title: "Crash detected", reason: failureReason },
    );
  });

  it("prefers the reason of a cancelled run's jobs over the generic cancel reason", () => {
    const run = makeRun({ state: "cancelled", cancelReason: "timeout" });
    const failureReason = "Not started before its slot ended: desktop is offline";
    assert.deepEqual(
      scheduleLib.slotRunProblem({
        slot: makeSlot({ runState: "cancelled", failureReason }),
        run,
      }),
      { title: "Run cancelled", reason: failureReason },
    );
    assert.deepEqual(
      scheduleLib.slotRunProblem({ slot: makeSlot({ runState: "cancelled" }), run }),
      { title: "Run cancelled", reason: "Timed out" },
    );
  });

  it("reports nothing for a slot without a run or with a run that did not fail", () => {
    for (const runState of /** @type {const} */ ([null, "pending", "running", "succeeded"])) {
      assert.equal(scheduleLib.slotRunProblem({ slot: makeSlot({ runState }), run: null }), null);
    }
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
        workers: [],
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

  it("links to the run when a failed slot has no reason", () => {
    const rendered = renderPanel({
      slot: makeSlot(),
      schedule: makeSchedule(),
      run: makeRun(),
      jobs: [],
    });

    assert.match(rendered.body, /role="alert"/);
    assert.match(rendered.body, /No reason was recorded\./);
    assert.equal(rendered.body.match(/href="\/runs\/8412"/g)?.length, 2);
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
    assert.match(rendered.body, /Run cancelled/);
    assert.match(rendered.body, /Timed out/);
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

describe("batch-lane inadmissibility across calendar and Next up overview", () => {
  const SLOT_INADMISSIBLE_ID = "01950000-0000-7000-8000-000000000211";
  const SLOT_SHORT_INADMISSIBLE_ID = "01950000-0000-7000-8000-000000000212";
  const SLOT_ADMISSIBLE_ID = "01950000-0000-7000-8000-000000000213";
  const SLOT_RUNNING_ID = "01950000-0000-7000-8000-000000000214";

  it("extends segmentAriaLabel only for inadmissible scheduled segments", () => {
    const scheduledSlot = makeSlot({
      publicId: SLOT_INADMISSIBLE_ID,
      status: "scheduled",
      runId: null,
      runPublicId: null,
      runState: null,
      startsAt: "2026-12-22T01:00:00.000Z",
      endsAt: "2026-12-22T03:00:00.000Z",
    });
    const completedSlot = makeSlot({
      publicId: SLOT_DONE_ID,
      status: "completed",
      runState: "succeeded",
      startsAt: "2026-12-22T01:00:00.000Z",
      endsAt: "2026-12-22T03:00:00.000Z",
    });
    const scheduledSegment = {
      slot: scheduledSlot,
      dateKey: "2026-12-22",
      startMinute: 60,
      endMinute: 180,
      continuesFromPreviousDay: false,
      continuesToNextDay: false,
      lane: 0,
      laneCount: 1,
      displayState: /** @type {"booked"} */ ("booked"),
    };
    const completedSegment = {
      ...scheduledSegment,
      slot: completedSlot,
      displayState: /** @type {"done"} */ ("done"),
    };

    assert.equal(
      weekCalendarLib.segmentAriaLabel(scheduledSegment, "UTC", { exceedsBatchLane: true }),
      "garimpo mutation, shard 3/7, booked, exceeds worker batch lane, 01:00–03:00 on homelab-2",
    );
    assert.equal(
      weekCalendarLib.segmentAriaLabel(scheduledSegment, "UTC", { exceedsBatchLane: false }),
      "garimpo mutation, shard 3/7, booked, 01:00–03:00 on homelab-2",
    );
    assert.equal(
      weekCalendarLib.segmentAriaLabel(scheduledSegment, "UTC"),
      "garimpo mutation, shard 3/7, booked, 01:00–03:00 on homelab-2",
    );
    assert.equal(
      weekCalendarLib.segmentAriaLabel(completedSegment, "UTC", { exceedsBatchLane: true }),
      "garimpo mutation, shard 3/7, done, 01:00–03:00 on homelab-2",
    );

    const checks = new Map([
      [
        SLOT_INADMISSIBLE_ID,
        /** @type {import("../src/lib/schedule").BatchLaneCheckResult} */ ({
          ok: false,
          exceedingTargetIds: new Set(["t-1"]),
          message: "homelab-2 batch lane (1.0 CPU · 1024 MiB) cannot run 1 enabled target.",
        }),
      ],
      [
        SLOT_DONE_ID,
        /** @type {import("../src/lib/schedule").BatchLaneCheckResult} */ ({
          ok: false,
          exceedingTargetIds: new Set(["t-1"]),
          message: "homelab-2 batch lane (1.0 CPU · 1024 MiB) cannot run 1 enabled target.",
        }),
      ],
    ]);
    assert.equal(weekCalendarLib.isSegmentExceedingBatchLane(scheduledSegment, checks), true);
    assert.equal(weekCalendarLib.isSegmentExceedingBatchLane(completedSegment, checks), false);
    assert.equal(weekCalendarLib.isSegmentExceedingBatchLane(scheduledSegment, undefined), false);
    assert.throws(
      () =>
        weekCalendarLib.isSegmentExceedingBatchLane(
          { ...scheduledSegment, displayState: "failed" },
          checks,
        ),
      /scheduled calendar segment must have displayState 'booked'/,
    );
    assert.throws(
      () => weekCalendarLib.segmentAriaLabel(scheduledSegment, "Not/A_Zone"),
      /valid IANA time zone/,
    );
  });

  it("builds bounded slot batch-lane checks and scopes week legend to displayed week", () => {
    const workers = [
      {
        name: "worker-mini",
        status: /** @type {const} */ ("online"),
        arch: "x86_64",
        fuzzCapable: true,
        paused: false,
        batchLane: { maxCpuMillicores: 2000, maxMemoryMib: 4096 },
      },
    ];
    const projects = [
      {
        publicId: PROJECT_ID,
        slug: "parser-suite",
        enabled: true,
        config: {
          status: /** @type {const} */ ("synced"),
          targets: [
            {
              publicId: "01950000-0000-7000-8000-000000000801",
              name: "mut-heavy",
              kind: "mutation",
              cpuMillicores: 4000,
              memoryMib: 8192,
              defaultDurationSeconds: 7200,
              enabled: true,
            },
          ],
        },
      },
    ];
    const nextWeekInadmissible = makeSlot({
      publicId: SLOT_INADMISSIBLE_ID,
      projectSlug: "parser-suite",
      kind: "mutation",
      capacityUnit: "worker-mini",
      status: "scheduled",
      runId: null,
      runPublicId: null,
      runState: null,
      startsAt: "2026-12-29T03:00:00.000Z",
      endsAt: "2026-12-29T05:00:00.000Z",
      shardIndex: null,
      shardCount: null,
    });
    const prevWeekCrossingIntoDisplayedWeek = makeSlot({
      publicId: SLOT_SHORT_INADMISSIBLE_ID,
      projectSlug: "parser-suite",
      kind: "mutation",
      capacityUnit: "worker-mini",
      status: "scheduled",
      runId: null,
      runPublicId: null,
      runState: null,
      startsAt: "2026-12-20T23:00:00.000Z",
      endsAt: "2026-12-21T01:00:00.000Z",
      shardIndex: null,
      shardCount: null,
    });
    const completedSlot = makeSlot({
      publicId: SLOT_DONE_ID,
      projectSlug: "parser-suite",
      kind: "mutation",
      capacityUnit: "worker-mini",
      status: "completed",
      runState: "succeeded",
      startsAt: "2026-12-22T01:00:00.000Z",
      endsAt: "2026-12-22T03:00:00.000Z",
    });

    const checks = weekCalendarLib.buildSlotBatchLaneChecks(
      [nextWeekInadmissible, prevWeekCrossingIntoDisplayedWeek, completedSlot],
      workers,
      projects,
    );
    assert.equal(checks.size, 2);
    assert.equal(checks.has(SLOT_DONE_ID), false);
    assert.equal(checks.get(SLOT_INADMISSIBLE_ID)?.ok, false);
    assert.equal(
      checks.get(SLOT_INADMISSIBLE_ID),
      checks.get(SLOT_SHORT_INADMISSIBLE_ID),
      "slots with the same worker, project, and kind should share a cached check result",
    );

    assert.equal(
      weekCalendarLib.hasExceedingScheduledSlotInWeek(
        [nextWeekInadmissible, completedSlot],
        checks,
        "2026-12-21",
        "UTC",
      ),
      false,
    );
    assert.equal(
      weekCalendarLib.hasExceedingScheduledSlotInWeek(
        [nextWeekInadmissible, completedSlot],
        checks,
        "2026-12-28",
        "UTC",
      ),
      true,
    );
    assert.equal(
      weekCalendarLib.hasExceedingScheduledSlotInWeek(
        [prevWeekCrossingIntoDisplayedWeek],
        checks,
        "2026-12-21",
        "UTC",
      ),
      true,
    );

    const pastWeekRender = render(schedulePageComponent, {
      props: {
        data: {
          pageTitle: "Schedule",
          problem: null,
          ciSchedules: [],
          ciSchedulesProblem: null,
          ciScheduleRuns: [],
          ciScheduleRunsProblem: null,
          loadedAt: "2026-12-22T01:00:00.000Z",
          weekStart: "2026-12-21",
          machineFilter: null,
          projectFilter: null,
          kindFilter: null,
          selectedSlotId: null,
          queryPrefill: { openBooking: false },
          selectedSlotState: { kind: "none" },
          projects,
          workers,
          schedules: [],
          slots: [completedSlot, nextWeekInadmissible],
        },
        form: null,
      },
    });
    assert.match(pastWeekRender.body, /Next up/);
    assert.equal(
      pastWeekRender.body.match(/Exceeds lane/g)?.length,
      1,
      "only Next up should show Exceeds lane when the displayed week has no exceeding slot",
    );
  });

  it("renders Exceeds lane warnings on desktop, 30-min, and mobile WeekCalendar slots", () => {
    const longInadmissible = makeSlot({
      publicId: SLOT_INADMISSIBLE_ID,
      projectSlug: "parser-suite",
      kind: "mutation",
      capacityUnit: "worker-mini",
      status: "scheduled",
      runId: null,
      runPublicId: null,
      runState: null,
      startsAt: "2026-12-22T03:00:00.000Z",
      endsAt: "2026-12-22T05:00:00.000Z",
      shardIndex: null,
      shardCount: null,
    });
    const shortInadmissible = makeSlot({
      publicId: SLOT_SHORT_INADMISSIBLE_ID,
      projectSlug: "short-suite",
      kind: "fuzz",
      capacityUnit: "worker-mini",
      status: "scheduled",
      runId: null,
      runPublicId: null,
      runState: null,
      startsAt: "2026-12-23T04:00:00.000Z",
      endsAt: "2026-12-23T04:30:00.000Z",
      shardIndex: null,
      shardCount: null,
    });
    const healthyBooked = makeSlot({
      publicId: SLOT_ADMISSIBLE_ID,
      projectSlug: "healthy-suite",
      kind: "fuzz",
      capacityUnit: "worker-large",
      status: "scheduled",
      runId: null,
      runPublicId: null,
      runState: null,
      startsAt: "2026-12-24T02:00:00.000Z",
      endsAt: "2026-12-24T04:00:00.000Z",
      shardIndex: null,
      shardCount: null,
    });
    /** @type {Map<string, import("../src/lib/schedule").BatchLaneCheckResult>} */
    const batchLaneChecks = new Map([
      [
        SLOT_INADMISSIBLE_ID,
        {
          ok: false,
          exceedingTargetIds: new Set(["t-heavy"]),
          message: "worker-mini batch lane (2.0 CPU · 4096 MiB) cannot run 1 enabled target.",
        },
      ],
      [
        SLOT_SHORT_INADMISSIBLE_ID,
        {
          ok: false,
          exceedingTargetIds: new Set(["t-short"]),
          message: "worker-mini batch lane (2.0 CPU · 4096 MiB) cannot run 1 enabled target.",
        },
      ],
      [SLOT_ADMISSIBLE_ID, { ok: true }],
    ]);

    const { body } = render(weekCalendarComponent, {
      props: {
        slots: [longInadmissible, shortInadmissible, healthyBooked],
        ciSchedules: [],
        ciScheduleRuns: [],
        weekStart: "2026-12-21",
        browserTimeZone: "UTC",
        now: new Date("2026-12-22T01:00:00.000Z"),
        selectedSlotId: null,
        batchLaneChecks,
        slotHref: (/** @type {string} */ id) => `/schedule?slot=${id}`,
        onSelectOpenSlot: () => {},
      },
    });

    assert.equal(
      body.match(/aria-label="parser-suite mutation, booked, exceeds worker batch lane,/g)?.length,
      2,
    );
    assert.equal(
      body.match(/aria-label="short-suite fuzz, booked, exceeds worker batch lane,/g)?.length,
      2,
    );
    assert.equal(body.match(/aria-label="healthy-suite fuzz, booked, 02:00–04:00/g)?.length, 2);
    assert.equal(body.match(/>Exceeds lane</g)?.length, 4);
    assert.match(body, /border-status-warning-border bg-status-warning-bg/);
    assert.match(body, /border-status-error-border bg-status-error-bg/);
  });

  it("renders inline Exceeds lane badge and mismatch note on Next up card", () => {
    const runningSlot = makeSlot({
      publicId: SLOT_RUNNING_ID,
      projectSlug: "garimpo-core",
      kind: "fuzz",
      capacityUnit: "worker-large",
      status: "active",
      runId: "9001",
      runPublicId: RUN_PUBLIC_ID,
      runState: "running",
      startsAt: "2026-12-22T00:30:00.000Z",
      endsAt: "2026-12-22T02:30:00.000Z",
      shardIndex: null,
      shardCount: null,
    });
    const upcomingInadmissible = makeSlot({
      publicId: SLOT_INADMISSIBLE_ID,
      projectSlug: "parser-suite",
      kind: "mutation",
      capacityUnit: "worker-mini",
      status: "scheduled",
      runId: null,
      runPublicId: null,
      runState: null,
      startsAt: "2026-12-22T03:30:00.000Z",
      endsAt: "2026-12-22T05:30:00.000Z",
      shardIndex: null,
      shardCount: null,
    });

    const { body } = render(schedulePageComponent, {
      props: {
        data: {
          pageTitle: "Schedule",
          problem: null,
          ciSchedules: [],
          ciSchedulesProblem: null,
          ciScheduleRuns: [],
          ciScheduleRunsProblem: null,
          loadedAt: "2026-12-22T01:00:00.000Z",
          weekStart: "2026-12-21",
          machineFilter: null,
          projectFilter: null,
          kindFilter: null,
          selectedSlotId: null,
          queryPrefill: { openBooking: false },
          selectedSlotState: { kind: "none" },
          projects: [
            {
              publicId: PROJECT_ID,
              slug: "parser-suite",
              enabled: true,
              config: {
                status: "synced",
                targets: [
                  {
                    publicId: "01950000-0000-7000-8000-000000000801",
                    name: "mut-heavy",
                    kind: "mutation",
                    cpuMillicores: 4000,
                    memoryMib: 8192,
                    defaultDurationSeconds: 7200,
                    enabled: true,
                  },
                ],
              },
            },
          ],
          workers: [
            {
              name: "worker-mini",
              status: "online",
              arch: "x86_64",
              fuzzCapable: true,
              paused: false,
              batchLane: { maxCpuMillicores: 2000, maxMemoryMib: 4096 },
            },
            {
              name: "worker-large",
              status: "online",
              arch: "x86_64",
              fuzzCapable: true,
              paused: false,
              batchLane: { maxCpuMillicores: 8000, maxMemoryMib: 16384 },
            },
          ],
          schedules: [],
          slots: [runningSlot, upcomingInadmissible],
        },
        form: null,
      },
    });

    assert.match(body, /border-status-info-dot bg-status-info-bg/);
    assert.match(body, /border-status-error-dot bg-status-error-bg/);
    assert.match(
      body,
      /worker-mini batch lane \(2\.0 CPU · 4096 MiB\) cannot run 1 enabled target: mut-heavy/,
    );
    assert.match(body, />Exceeds lane</);
  });
});
