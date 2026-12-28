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
/** @type {typeof import("../src/lib/server/schedule")} */
let serverScheduleLib;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let weekCalendarComponent;
/** @type {import("svelte").Component<any>} */
let slotDetailPanelComponent;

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
