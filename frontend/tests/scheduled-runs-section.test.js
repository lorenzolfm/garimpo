import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

const PROJECT_ID = "01950000-0000-7000-8000-000000000001";
const SCHEDULE_ID_1 = "01950000-0000-7000-8000-000000000101";
const SCHEDULE_ID_2 = "01950000-0000-7000-8000-000000000102";
const RUN_PUBLIC_ID = "01950000-0000-7000-8000-000000000301";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("svelte").createRawSnippet} */
let createRawSnippet;
/** @type {import("svelte").Component<any>} */
let scheduledRunsSection;
/** @type {typeof import("../src/lib/schedule")} */
let scheduleLib;
/** @type {typeof import("../src/lib/components/schedule/scheduled-runs-section")} */
let sectionLib;

/**
 * @param {Partial<import("../src/lib/schedule").ScheduleView>} overrides
 * @returns {import("../src/lib/schedule").ScheduleView}
 */
function makeSchedule(overrides = {}) {
  return {
    publicId: SCHEDULE_ID_1,
    projectPublicId: PROJECT_ID,
    projectSlug: "garimpo",
    kind: "fuzz",
    capacityUnit: "homelab-2",
    daysOfWeek: scheduleLib.everyNightDays(),
    startMinuteOfDay: 90,
    timeZone: "UTC",
    durationSeconds: 7200,
    enabled: true,
    createdAt: "2026-12-01T00:00:00.000Z",
    updatedAt: "2026-12-22T00:00:00.000Z",
    shardCount: null,
    nextShard: null,
    shardCoverage: null,
    lastRun: null,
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
  ({ createRawSnippet } = await vite.ssrLoadModule("svelte"));
  scheduledRunsSection = (
    await vite.ssrLoadModule("/src/lib/components/schedule/ScheduledRunsSection.svelte")
  ).default;
  scheduleLib = /** @type {typeof scheduleLib} */ (
    await vite.ssrLoadModule("/src/lib/schedule.ts")
  );
  sectionLib = /** @type {typeof sectionLib} */ (
    await vite.ssrLoadModule("/src/lib/components/schedule/scheduled-runs-section.ts")
  );
});

after(async () => {
  await vite.close();
});

describe("ScheduledRunsSection", () => {
  it("renders nothing when schedules is empty and still validates section props", () => {
    const empty = render(scheduledRunsSection, {
      props: {
        schedules: [],
        heading: "Scheduled fuzz runs",
        headingId: "fuzz-schedules-heading",
        manageHref: "/schedule?project=garimpo&kind=fuzz&book=0",
      },
    });
    assert.doesNotMatch(empty.body, /<section/);

    assert.throws(
      () =>
        render(scheduledRunsSection, {
          props: {
            schedules: [],
            heading: "   ",
            headingId: "fuzz-schedules-heading",
            manageHref: "/schedule?project=garimpo&kind=fuzz&book=0",
          },
        }).body,
      /heading must be non-empty/,
    );
  });

  it("renders active/paused cards, optional cardBody snippet, and failed lastRun banner", () => {
    const cardBody = createRawSnippet(
      /** @param {() => import("../src/lib/schedule").ScheduleView} getSchedule */
      (getSchedule) => ({
        render: () => `<div data-card-body="${getSchedule().publicId}">custom body</div>`,
      }),
    );

    const { body } = render(scheduledRunsSection, {
      props: {
        schedules: [
          makeSchedule({
            publicId: SCHEDULE_ID_1,
            capacityUnit: "worker-mini",
            enabled: true,
            lastRun: {
              runId: "88",
              runPublicId: RUN_PUBLIC_ID,
              state: "failed",
              startedAt: "2026-12-22T01:30:00.000Z",
              finishedAt: "2026-12-22T01:31:00.000Z",
              failureReason: "  batch limit exceeded  ",
            },
          }),
          makeSchedule({
            publicId: SCHEDULE_ID_2,
            capacityUnit: "worker-large",
            enabled: false,
            lastRun: {
              runId: "89",
              runPublicId: RUN_PUBLIC_ID,
              state: "succeeded",
              startedAt: "2026-12-22T01:30:00.000Z",
              finishedAt: "2026-12-22T02:30:00.000Z",
              failureReason: null,
            },
          }),
        ],
        heading: "Scheduled fuzz runs",
        headingId: "fuzz-schedules-heading",
        manageHref: "/schedule?project=garimpo&kind=fuzz&book=0",
        cardBody,
      },
    });

    assert.match(body, /<section aria-labelledby="fuzz-schedules-heading"/);
    assert.match(
      body,
      new RegExp(
        '<h2 id="fuzz-schedules-heading" ' +
          'class="text-lg font-semibold tracking-tight text-fg-primary">',
      ),
    );
    assert.match(body, /href="\/schedule\?project=garimpo&amp;kind=fuzz&amp;book=0"/);
    assert.match(body, /worker-mini/);
    assert.match(body, /worker-large/);
    assert.match(body, /Every night/);
    assert.match(body, /at 01:30 \(UTC\)/);
    assert.match(body, />Active</);
    assert.match(body, />Paused</);
    assert.doesNotMatch(body, /role="status"/);
    assert.match(body, new RegExp(`data-card-body="${SCHEDULE_ID_1}"`));
    assert.match(body, new RegExp(`data-card-body="${SCHEDULE_ID_2}"`));
    assert.match(body, /Last scheduled run failed/);
    assert.match(body, /href="\/runs\/88"/);
    assert.match(body, /Run #88 →/);
    assert.match(body, />batch limit exceeded</);
    assert.match(body, />Succeeded</);
    assert.match(body, /href="\/runs\/89"/);
    assert.match(body, /Run #89 →/);
  });

  it("resolves failed, cancelled-with-reason, and healthy runs in resolveScheduleLastRun", () => {
    assert.equal(sectionLib.resolveScheduleLastRun(null), null);
    assert.equal(sectionLib.resolveScheduleLastRun(undefined), null);

    assert.deepEqual(
      sectionLib.resolveScheduleLastRun({
        runId: "101",
        runPublicId: RUN_PUBLIC_ID,
        state: "failed",
        startedAt: null,
        finishedAt: null,
        failureReason: "  oom killed  ",
      }),
      {
        kind: "problem",
        runId: "101",
        state: "failed",
        href: "/runs/101",
        failureReason: "oom killed",
      },
    );

    assert.deepEqual(
      sectionLib.resolveScheduleLastRun({
        runId: "102",
        runPublicId: RUN_PUBLIC_ID,
        state: "cancelled",
        startedAt: null,
        finishedAt: null,
        failureReason: "Not started before its slot ended: worker offline",
      }),
      {
        kind: "problem",
        runId: "102",
        state: "cancelled",
        href: "/runs/102",
        failureReason: "Not started before its slot ended: worker offline",
      },
    );

    assert.deepEqual(
      sectionLib.resolveScheduleLastRun({
        runId: "103",
        runPublicId: RUN_PUBLIC_ID,
        state: "cancelled",
        startedAt: null,
        finishedAt: null,
        failureReason: "   ",
      }),
      {
        kind: "status",
        runId: "103",
        state: "cancelled",
        href: "/runs/103",
      },
    );

    for (const state of /** @type {const} */ ([
      "held",
      "pending",
      "waiting",
      "running",
      "succeeded",
    ])) {
      assert.deepEqual(
        sectionLib.resolveScheduleLastRun({
          runId: "104",
          runPublicId: RUN_PUBLIC_ID,
          state,
          startedAt: null,
          finishedAt: null,
          failureReason: null,
        }),
        {
          kind: "status",
          runId: "104",
          state,
          href: "/runs/104",
        },
      );
      assert.throws(
        () =>
          sectionLib.resolveScheduleLastRun({
            runId: "104",
            runPublicId: RUN_PUBLIC_ID,
            state,
            startedAt: null,
            finishedAt: null,
            failureReason: "unexpected reason",
          }),
        new RegExp(`lastRun\\.failureReason is invalid on state '${state}'`),
      );
    }

    assert.throws(
      () =>
        sectionLib.resolveScheduleLastRun({
          runId: "105",
          runPublicId: RUN_PUBLIC_ID,
          state: /** @type {any} */ ("bogus"),
          startedAt: null,
          finishedAt: null,
          failureReason: null,
        }),
      /lastRun\.state is invalid/,
    );
  });

  it("renders error callout for cancelled runs with failureReason and compact link without", () => {
    const { body } = render(scheduledRunsSection, {
      props: {
        schedules: [
          makeSchedule({
            publicId: SCHEDULE_ID_1,
            lastRun: {
              runId: "201",
              runPublicId: RUN_PUBLIC_ID,
              state: "cancelled",
              startedAt: "2026-12-22T01:30:00.000Z",
              finishedAt: "2026-12-22T01:31:00.000Z",
              failureReason: "Not started before its slot ended: homelab-2 offline",
            },
          }),
          makeSchedule({
            publicId: SCHEDULE_ID_2,
            lastRun: {
              runId: "202",
              runPublicId: RUN_PUBLIC_ID,
              state: "cancelled",
              startedAt: "2026-12-22T01:30:00.000Z",
              finishedAt: "2026-12-22T01:31:00.000Z",
              failureReason: null,
            },
          }),
        ],
        heading: "Scheduled mutation runs",
        headingId: "mutation-schedules-heading",
        manageHref: "/schedule?project=garimpo&kind=mutation&book=0",
      },
    });

    assert.match(body, /Last scheduled run cancelled/);
    assert.match(body, /Not started before its slot ended: homelab-2 offline/);
    assert.match(body, /href="\/runs\/201"/);
    assert.match(body, /Run #201 →/);
    assert.match(body, />Cancelled</);
    assert.match(body, /href="\/runs\/202"/);
    assert.match(body, /Run #202 →/);
  });

  it("renders browser-local schedule window when browserTimeZone differs from schedule", () => {
    const fixedNow = new Date("2026-12-22T12:00:00.000Z");
    const differing = render(scheduledRunsSection, {
      props: {
        schedules: [makeSchedule({ startMinuteOfDay: 90, durationSeconds: 7200, timeZone: "UTC" })],
        heading: "Scheduled fuzz runs",
        headingId: "fuzz-schedules-heading",
        manageHref: "/schedule?project=garimpo&kind=fuzz&book=0",
        browserTimeZone: "America/Los_Angeles",
        now: fixedNow,
      },
    });
    assert.match(differing.body, /at 01:30 \(UTC\)/);
    assert.match(differing.body, /17:30–19:30 \(America\/Los_Angeles\)/);

    const matching = render(scheduledRunsSection, {
      props: {
        schedules: [makeSchedule({ startMinuteOfDay: 90, durationSeconds: 7200, timeZone: "UTC" })],
        heading: "Scheduled fuzz runs",
        headingId: "fuzz-schedules-heading",
        manageHref: "/schedule?project=garimpo&kind=fuzz&book=0",
        browserTimeZone: "UTC",
        now: fixedNow,
      },
    });
    assert.match(matching.body, /at 01:30 \(UTC\)/);
    assert.doesNotMatch(matching.body, /America\/Los_Angeles/);
    assert.doesNotMatch(matching.body, /01:30–03:30 \(UTC\)/);

    const schedule = makeSchedule({ startMinuteOfDay: 90, durationSeconds: 7200, timeZone: "UTC" });
    assert.equal(
      scheduleLib.formatScheduleWindowInTimeZone(schedule, "America/Los_Angeles", fixedNow),
      "17:30–19:30",
    );
    assert.equal(scheduleLib.formatScheduleWindowInTimeZone(schedule, "Etc/UTC", fixedNow), null);
    assert.equal(
      scheduleLib.formatScheduleWindowInTimeZone(schedule, "Not/A_Zone", fixedNow),
      null,
    );
    assert.throws(
      () =>
        scheduleLib.formatScheduleWindowInTimeZone(
          schedule,
          "America/Los_Angeles",
          new Date("not-a-date"),
        ),
      /referenceDate must be a valid Date/,
    );
    assert.throws(
      () =>
        scheduleLib.formatScheduleWindowInTimeZone(
          { ...schedule, startMinuteOfDay: 1440 },
          "America/Los_Angeles",
          fixedNow,
        ),
      /startMinuteOfDay must be within 0\.\.1439/,
    );
    assert.throws(
      () =>
        scheduleLib.formatScheduleWindowInTimeZone(
          { ...schedule, durationSeconds: 0 },
          "America/Los_Angeles",
          fixedNow,
        ),
      /durationSeconds must be within 1\.\.86400/,
    );
  });

  it("omits failure reason paragraph when failed lastRun has blank or null failureReason", () => {
    for (const failureReason of [null, "", "   "]) {
      const { body } = render(scheduledRunsSection, {
        props: {
          schedules: [
            makeSchedule({
              lastRun: {
                runId: "91",
                runPublicId: RUN_PUBLIC_ID,
                state: "failed",
                startedAt: "2026-12-22T01:30:00.000Z",
                finishedAt: "2026-12-22T01:31:00.000Z",
                failureReason,
              },
            }),
          ],
          heading: "Scheduled fuzz runs",
          headingId: "fuzz-schedules-heading",
          manageHref: "/schedule?project=garimpo&kind=fuzz&book=0",
        },
      });
      assert.match(body, /Last scheduled run failed/);
      assert.match(body, /href="\/runs\/91"/);
      assert.doesNotMatch(body, /<p\b/);
    }
  });

  it("rejects unsafe manageHref, invalid headingId, and invalid cardBody", () => {
    for (const badHref of [
      "",
      "   ",
      "javascript:alert(1)",
      "https://evil.example/schedule",
      "//evil.example/schedule",
      "/\\evil.example",
      "/schedule?project=garimpo\n",
      "/schedule with spaces",
    ]) {
      assert.throws(
        () =>
          render(scheduledRunsSection, {
            props: {
              schedules: [],
              heading: "Scheduled fuzz runs",
              headingId: "fuzz-schedules-heading",
              manageHref: badHref,
            },
          }).body,
        /Invariant violation: ScheduledRunsSection manageHref/,
      );
    }

    for (const badHeadingId of ["", "   ", "has space", "has\ttab"]) {
      assert.throws(
        () =>
          render(scheduledRunsSection, {
            props: {
              schedules: [],
              heading: "Scheduled fuzz runs",
              headingId: badHeadingId,
              manageHref: "/schedule",
            },
          }).body,
        /Invariant violation: ScheduledRunsSection headingId/,
      );
    }

    assert.throws(
      () =>
        render(scheduledRunsSection, {
          props: {
            schedules: [],
            heading: "Scheduled fuzz runs",
            headingId: "fuzz-schedules-heading",
            manageHref: "/schedule",
            cardBody: "not-a-snippet",
          },
        }).body,
      /cardBody must be a snippet function/,
    );
  });

  it("rejects duplicate publicId, over-limit schedules, and invalid failed runId", () => {
    assert.throws(
      () =>
        render(scheduledRunsSection, {
          props: {
            schedules: [
              makeSchedule({ publicId: SCHEDULE_ID_1 }),
              makeSchedule({ publicId: SCHEDULE_ID_1 }),
            ],
            heading: "Scheduled fuzz runs",
            headingId: "fuzz-schedules-heading",
            manageHref: "/schedule",
          },
        }).body,
      /duplicate schedule\.publicId/,
    );

    const tooMany = Array.from({ length: sectionLib.SCHEDULED_RUNS_MAX + 1 }, (_, index) =>
      makeSchedule({ publicId: `sched-${index}` }),
    );
    assert.throws(
      () =>
        render(scheduledRunsSection, {
          props: {
            schedules: tooMany,
            heading: "Scheduled fuzz runs",
            headingId: "fuzz-schedules-heading",
            manageHref: "/schedule",
          },
        }).body,
      /exceeds 256/,
    );

    for (const badRunId of ["", "0", "-5", "../admin", "42/evil", "abc"]) {
      assert.throws(
        () =>
          render(scheduledRunsSection, {
            props: {
              schedules: [
                makeSchedule({
                  lastRun: {
                    runId: badRunId,
                    runPublicId: RUN_PUBLIC_ID,
                    state: "failed",
                    startedAt: null,
                    finishedAt: null,
                    failureReason: null,
                  },
                }),
              ],
              heading: "Scheduled fuzz runs",
              headingId: "fuzz-schedules-heading",
              manageHref: "/schedule",
            },
          }).body,
        /lastRun\.runId must be a positive integer/,
      );
    }

    for (const badSchedule of [
      makeSchedule({ publicId: "   " }),
      makeSchedule({ capacityUnit: "   " }),
      makeSchedule({ timeZone: "" }),
      makeSchedule({ enabled: /** @type {any} */ ("yes") }),
    ]) {
      assert.throws(
        () =>
          render(scheduledRunsSection, {
            props: {
              schedules: [badSchedule],
              heading: "Scheduled fuzz runs",
              headingId: "fuzz-schedules-heading",
              manageHref: "/schedule",
            },
          }).body,
        /Invariant violation: ScheduledRunsSection schedule\./,
      );
    }
  });
});
