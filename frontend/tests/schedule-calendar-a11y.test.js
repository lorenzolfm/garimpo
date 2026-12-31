import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

const PROJECT_ID = "01950000-0000-7000-8000-000000000001";
const SCHEDULE_ID = "01950000-0000-7000-8000-000000000101";
const SLOT_ACTIVE_ID = "01950000-0000-7000-8000-000000000201";
const SLOT_COMPLETED_ID = "01950000-0000-7000-8000-000000000202";
const SLOT_FAILED_ID = "01950000-0000-7000-8000-000000000203";
const RUN_PUBLIC_ID = "01950000-0000-7000-8000-000000000301";
const JOB_PUBLIC_ID = "01950000-0000-7000-8000-000000000401";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/schedule")} */
let scheduleLib;
/** @type {import("svelte").Component<any>} */
let SlotDetailPanel;
/** @type {import("svelte").Component<any>} */
let SlotOverflow;
/** @typedef {import("../src/lib/components/schedule/SlotOverflow.svelte")} SlotOverflowModule */
/** @type {SlotOverflowModule["shouldCloseOverflowOnFocusOut"]} */
let shouldCloseOverflowOnFocusOut;
/** @type {import("svelte").Component<any>} */
let CiScheduleEntry;
/** @type {import("svelte").Component<any>} */
let WeekCalendar;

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
  SlotDetailPanel = (
    await vite.ssrLoadModule("/src/lib/components/schedule/SlotDetailPanel.svelte")
  ).default;
  const overflowModule = await vite.ssrLoadModule(
    "/src/lib/components/schedule/SlotOverflow.svelte",
  );
  SlotOverflow = overflowModule.default;
  shouldCloseOverflowOnFocusOut = overflowModule.shouldCloseOverflowOnFocusOut;
  CiScheduleEntry = (
    await vite.ssrLoadModule("/src/lib/components/schedule/CiScheduleEntry.svelte")
  ).default;
  WeekCalendar = (await vite.ssrLoadModule("/src/lib/components/schedule/WeekCalendar.svelte"))
    .default;
});

after(async () => {
  if (vite) {
    await vite.close();
  }
});

/**
 * @param {string} value
 * @returns {string}
 */
function escapeRegExp(value) {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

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
 * @param {Partial<import("../src/lib/schedule").SlotView>} overrides
 * @returns {import("../src/lib/schedule").SlotView}
 */
function makeSlot(overrides = {}) {
  return {
    publicId: SLOT_COMPLETED_ID,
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
    runState: "succeeded",
    hasCrashedJob: false,
    failureReason: null,
    createdAt: "2026-12-21T00:00:00.000Z",
    updatedAt: "2026-12-22T05:00:01.000Z",
    shardIndex: null,
    shardCount: null,
    ...overrides,
  };
}

/**
 * @param {Partial<import("../src/lib/schedule").SlotView>} slotOverrides
 * @param {Partial<import("../src/lib/schedule").SlotRunView>} [runOverrides]
 * @returns {import("../src/lib/schedule").SlotDetailView}
 */
function makeDetail(slotOverrides = {}, runOverrides = {}) {
  const slot = makeSlot(slotOverrides);
  return {
    slot,
    schedule: null,
    run: {
      id: slot.runId ?? "8412",
      publicId: RUN_PUBLIC_ID,
      state: slot.runState ?? "succeeded",
      cancelReason: null,
      refName: "refs/heads/main",
      headSha: "abcdef1234567890",
      actor: "garimpo[bot]",
      createdAt: "2026-12-22T01:00:00.000Z",
      startedAt: "2026-12-22T01:00:00.000Z",
      finishedAt: slot.status === "active" ? null : "2026-12-22T05:00:00.000Z",
      ...runOverrides,
    },
    jobs: [
      {
        id: "9001",
        publicId: JOB_PUBLIC_ID,
        name: `${slot.kind}:parser-mutants`,
        targetName: "parser-mutants",
        kind: slot.kind,
        state: slot.status === "active" ? "running" : "succeeded",
        attempt: 1,
        maxAttempts: 1,
        startedAt: "2026-12-22T01:00:05.000Z",
        stoppingAt: null,
        finishedAt: slot.status === "active" ? null : "2026-12-22T02:00:05.000Z",
        budgetSeconds: 7200,
        exitCode: slot.status === "active" ? null : 0,
        shard: null,
      },
    ],
  };
}

describe("SlotDetailPanel job log link accessibility", () => {
  it("matches aria-label to visible 'Live log' text for active slots", () => {
    const detail = makeDetail({
      publicId: SLOT_ACTIVE_ID,
      status: "active",
      runState: "running",
    });
    const { body } = render(SlotDetailPanel, {
      props: {
        detail,
        projects: [],
        browserTimeZone: "UTC",
        now: new Date("2026-12-22T02:00:00.000Z"),
        closeHref: "/schedule",
        onEditSchedule: () => {},
        onEditSlot: () => {},
        onActionCompleted: () => {},
      },
    });

    const match = body.match(/<a\b[^>]*href="\/runs\/8412#job-9001"[^>]*>([\s\S]*?)<\/a>/);
    assert.ok(match, "expected job log link for active slot");
    assert.match(match[0], /\baria-label="Live log for parser-mutants"/);
    assert.equal(stripHtml(match[1]), "Live log");
  });

  it("matches aria-label to visible 'View log' text for completed and cancelled slots", () => {
    for (const status of /** @type {const} */ (["completed", "cancelled"])) {
      const detail = makeDetail({
        publicId: status === "completed" ? SLOT_COMPLETED_ID : SLOT_FAILED_ID,
        status,
        runState: status === "completed" ? "succeeded" : "cancelled",
      });
      const { body } = render(SlotDetailPanel, {
        props: {
          detail,
          projects: [],
          browserTimeZone: "UTC",
          now: new Date("2026-12-22T06:00:00.000Z"),
          closeHref: "/schedule",
          onEditSchedule: () => {},
          onEditSlot: () => {},
          onActionCompleted: () => {},
        },
      });

      const match = body.match(/<a\b[^>]*href="\/runs\/8412#job-9001"[^>]*>([\s\S]*?)<\/a>/);
      assert.ok(match, `expected job log link for ${status} slot`);
      assert.match(match[0], /\baria-label="View log for parser-mutants"/);
      assert.doesNotMatch(match[0], /\baria-label="Live log/);
      assert.equal(stripHtml(match[1]), "View log");
    }
  });
});

describe("SlotOverflow dialog focus management", () => {
  it("renders trigger dialog semantics in closed SSR state", () => {
    const slotA = makeSlot({ publicId: SLOT_ACTIVE_ID });
    const slotB = makeSlot({ publicId: SLOT_COMPLETED_ID });
    /** @type {import("../src/lib/week-calendar").OverflowGroup} */
    const group = {
      id: "2026-12-22-overflow-0",
      startMinute: 60,
      endMinute: 300,
      hiddenCount: 2,
      segments: [
        {
          slot: slotA,
          dateKey: "2026-12-22",
          startMinute: 60,
          endMinute: 300,
          continuesFromPreviousDay: false,
          continuesToNextDay: false,
          lane: 0,
          laneCount: 2,
          displayState: "done",
        },
        {
          slot: slotB,
          dateKey: "2026-12-22",
          startMinute: 60,
          endMinute: 300,
          continuesFromPreviousDay: false,
          continuesToNextDay: false,
          lane: 1,
          laneCount: 2,
          displayState: "done",
        },
      ],
    };

    const { body } = render(SlotOverflow, {
      props: {
        group,
        dateKey: "2026-12-22",
        browserTimeZone: "UTC",
        selectedSlotId: null,
        slotHref: (/** @type {string} */ id) => `/schedule?slot=${id}`,
        topPx: 40,
        opens: "down",
        align: "left",
      },
    });

    assert.match(body, /\baria-expanded="false"/);
    assert.match(body, /\baria-controls="2026-12-22-overflow-0-popover"/);
    assert.match(body, /\baria-haspopup="dialog"/);
    assert.doesNotMatch(body, /\brole="dialog"/);
  });

  it("dismisses on focusout only when focus moves to a node outside root", () => {
    const insideClose = { id: "close" };
    const insideLink = { id: "slot-link" };
    const outsideControl = { id: "next-day-slot" };
    const insideNodes = new Set([insideClose, insideLink]);
    const root = {
      /** @param {{ id: string }} node */
      contains: (node) => insideNodes.has(node),
    };

    assert.equal(
      shouldCloseOverflowOnFocusOut(false, root, outsideControl),
      false,
      "closed popover should not react to focusout",
    );
    assert.equal(
      shouldCloseOverflowOnFocusOut(true, undefined, outsideControl),
      false,
      "unmounted root must not close popover",
    );
    assert.equal(
      shouldCloseOverflowOnFocusOut(true, root, null),
      false,
      "null relatedTarget (in-popover non-focusable click) must not close popover",
    );
    assert.equal(
      shouldCloseOverflowOnFocusOut(true, root, insideClose),
      false,
      "focus moving to Close button inside root must keep popover open",
    );
    assert.equal(
      shouldCloseOverflowOnFocusOut(true, root, insideLink),
      false,
      "focus moving to a slot link inside root must keep popover open",
    );
    assert.equal(
      shouldCloseOverflowOnFocusOut(true, root, outsideControl),
      true,
      "focus moving outside root via Tab or Shift+Tab must close popover",
    );
  });

  it("moves focus to Close on open and avoids stealing focus on focusout", () => {
    const source = readFileSync(
      new URL("../src/lib/components/schedule/SlotOverflow.svelte", import.meta.url),
      "utf8",
    );

    assert.match(source, /import\s*\{\s*tick\s*\}\s*from\s*"svelte"/);
    assert.match(source, /bind:element=\{closeButton\}/);
    assert.match(source, /await\s+tick\(\);[\s\S]*closeButton\?\.focus\(\)/);
    assert.match(source, /<div[\s\S]*bind:this=\{root\}[\s\S]*onfocusout=\{handleFocusOut\}/);
    const focusOutBody = source.match(/function\s+handleFocusOut[\s\S]*?\n  \}/);
    assert.ok(focusOutBody, "expected handleFocusOut function");
    assert.doesNotMatch(
      focusOutBody[0],
      /trigger\?\.focus\(\)/,
      "handleFocusOut must not restore focus to trigger so Tab/Shift+Tab moves naturally",
    );
    assert.match(source, /function\s+closeAndRestoreFocus[\s\S]*trigger\?\.focus\(\)/);
    assert.match(source, /function\s+selectSlot[\s\S]*onSelectSlot\?\.\(trigger\)/);
  });
});

describe("CiScheduleEntry metadata and non-link accessibility", () => {
  it("exposes cron and cross-timezone scheduleTime in aria-label and non-compact content", () => {
    /** @type {import("../src/lib/schedule").CiCalendarRun} */
    const entry = {
      kind: "run",
      key: "ci-run-1",
      projectSlug: "elo",
      label: "batch-images",
      cronExpression: "0 1 * * *",
      timeZone: "America/New_York",
      readiness: "ready",
      scheduledAt: "2026-12-15T06:00:00.000Z",
      minuteOfDay: 360,
      outcome: {
        kind: "started",
        runId: "4711",
        state: "succeeded",
      },
    };
    const formattedTz = scheduleLib.formatDateTimeInZone(entry.scheduledAt, "America/New_York");
    const expectedTzText = `${formattedTz} America/New_York`;
    const expectedAriaLabel =
      `CI schedule batch-images, elo, 06:00 on Tue, Dec 15: ` +
      `Succeeded, 0 1 * * *, ${expectedTzText}`;

    const full = render(CiScheduleEntry, {
      props: {
        entry,
        dayLabel: "Tue, Dec 15",
        browserTimeZone: "UTC",
        compact: false,
      },
    }).body;

    const anchorMatch = full.match(/<a\b[^>]*>([\s\S]*?)<\/a>/);
    assert.ok(anchorMatch, "expected linked CI schedule entry to render an anchor");
    assert.match(anchorMatch[0], new RegExp(`aria-label="${escapeRegExp(expectedAriaLabel)}"`));
    assert.match(anchorMatch[0], /title="batch-images · elo · 0 1 \* \* \* · /);
    const visibleText = stripHtml(anchorMatch[1]);
    assert.ok(visibleText.includes("0 1 * * *"), "expected cron visible when compact is false");
    assert.ok(
      visibleText.includes(expectedTzText),
      "expected cross-timezone scheduleTime visible when compact is false",
    );

    const compact = render(CiScheduleEntry, {
      props: {
        entry,
        dayLabel: "Tue, Dec 15",
        browserTimeZone: "UTC",
        compact: true,
      },
    }).body;
    const compactAnchor = compact.match(/<a\b[^>]*>([\s\S]*?)<\/a>/);
    assert.ok(compactAnchor, "expected compact linked CI schedule entry to render an anchor");
    assert.match(compactAnchor[0], new RegExp(`aria-label="${escapeRegExp(expectedAriaLabel)}"`));
    assert.match(
      compactAnchor[0],
      /\bmin-h-11\b/,
      "expected compact CI schedule entry to enforce 44px minimum touch target",
    );
    assert.doesNotMatch(compactAnchor[0], /\btext-\[(?:10|11)px\]/);
    const compactVisibleText = stripHtml(compactAnchor[1]);
    assert.ok(
      compactVisibleText.includes("0 1 * * *"),
      "expected cron visible in compact layout without hover",
    );
    assert.ok(
      compactVisibleText.includes(expectedTzText),
      "expected cross-timezone scheduleTime visible in compact layout without hover",
    );
    for (const detail of ["0 1 * * *", expectedTzText]) {
      assert.match(
        compactAnchor[1],
        new RegExp(`<span class="min-w-0 wrap-anywhere[^"]*">${escapeRegExp(detail)}</span>`),
        "expected compact schedule details to wrap, because a day column cuts off one line",
      );
    }
  });

  it("gives non-link CI entries role='group' and aria-label with cron and timezone", () => {
    /** @type {import("../src/lib/schedule").CiCalendarRun} */
    const entry = {
      kind: "run",
      key: "ci-run-upcoming",
      projectSlug: "garimpo",
      label: "nightly-audit",
      cronExpression: "30 2 * * *",
      timeZone: "Europe/Berlin",
      readiness: "ready",
      scheduledAt: "2026-12-16T01:30:00.000Z",
      minuteOfDay: 90,
      outcome: { kind: "upcoming" },
    };
    const formattedTz = scheduleLib.formatDateTimeInZone(entry.scheduledAt, "Europe/Berlin");
    const expectedTzText = `${formattedTz} Europe/Berlin`;
    const expectedAriaLabel =
      `CI schedule nightly-audit, garimpo, 01:30 on Wed, Dec 16: ` +
      `Upcoming, 30 2 * * *, ${expectedTzText}`;

    const { body } = render(CiScheduleEntry, {
      props: {
        entry,
        dayLabel: "Wed, Dec 16",
        browserTimeZone: "UTC",
        compact: false,
      },
    });

    assert.doesNotMatch(body, /<a\b/);
    const groupMatch = body.match(/<div\b[^>]*>([\s\S]*?)<\/div>/);
    assert.ok(groupMatch, "expected non-link CI entry to render a div");
    assert.match(groupMatch[0], /\brole="group"/);
    assert.match(groupMatch[0], new RegExp(`aria-label="${escapeRegExp(expectedAriaLabel)}"`));
    assert.match(groupMatch[0], /title="nightly-audit · garimpo · 30 2 \* \* \* · /);
    const visibleText = stripHtml(groupMatch[1]);
    assert.ok(visibleText.includes("30 2 * * *"));
    assert.ok(visibleText.includes(expectedTzText));
  });

  it("omits duplicate cron for unnamed runs and canonicalizes equivalent IANA aliases", () => {
    /** @type {import("../src/lib/schedule").CiCalendarRun} */
    const unnamedCrossTz = {
      kind: "run",
      key: "ci-run-unnamed",
      projectSlug: "garimpo",
      label: "30 2 * * *",
      cronExpression: "30 2 * * *",
      timeZone: "Europe/Berlin",
      readiness: "ready",
      scheduledAt: "2026-12-16T01:30:00.000Z",
      minuteOfDay: 90,
      outcome: { kind: "upcoming" },
    };
    const formattedTz = scheduleLib.formatDateTimeInZone(
      unnamedCrossTz.scheduledAt,
      "Europe/Berlin",
    );
    const expectedTzText = `${formattedTz} Europe/Berlin`;
    const expectedAriaLabel =
      "CI schedule 30 2 * * *, garimpo, 01:30 on Wed, Dec 16: " + `Upcoming, ${expectedTzText}`;

    const unnamed = render(CiScheduleEntry, {
      props: {
        entry: unnamedCrossTz,
        dayLabel: "Wed, Dec 16",
        browserTimeZone: "UTC",
        compact: false,
      },
    }).body;
    assert.match(unnamed, new RegExp(`aria-label="${escapeRegExp(expectedAriaLabel)}"`));
    assert.equal(stripHtml(unnamed).split("30 2 * * *").length - 1, 1);
    assert.ok(stripHtml(unnamed).includes(expectedTzText));

    const unnamedCompact = render(CiScheduleEntry, {
      props: {
        entry: unnamedCrossTz,
        dayLabel: "Wed, Dec 16",
        browserTimeZone: "UTC",
        compact: true,
      },
    }).body;
    assert.equal(stripHtml(unnamedCompact).split("30 2 * * *").length - 1, 1);
    assert.ok(stripHtml(unnamedCompact).includes(expectedTzText));

    /** @type {import("../src/lib/schedule").CiCalendarRun} */
    const aliasSameTz = {
      ...unnamedCrossTz,
      key: "ci-run-utc-alias",
      timeZone: "Etc/UTC",
    };
    const aliasBody = render(CiScheduleEntry, {
      props: {
        entry: aliasSameTz,
        dayLabel: "Wed, Dec 16",
        browserTimeZone: "UTC",
        compact: false,
      },
    }).body;
    assert.match(
      aliasBody,
      /aria-label="CI schedule 30 2 \* \* \*, garimpo, 01:30 on Wed, Dec 16: Upcoming"/,
    );
    assert.ok(!stripHtml(aliasBody).includes("Etc/UTC"));

    const aliasCompactBody = render(CiScheduleEntry, {
      props: {
        entry: aliasSameTz,
        dayLabel: "Wed, Dec 16",
        browserTimeZone: "UTC",
        compact: true,
      },
    }).body;
    assert.equal(stripHtml(aliasCompactBody).split("30 2 * * *").length - 1, 1);
    assert.ok(!stripHtml(aliasCompactBody).includes("Etc/UTC"));
  });

  it("avoids duplicating cron in accessibleLabel for frequent schedules", () => {
    /** @type {import("../src/lib/schedule").CiCalendarFrequentRuns} */
    const namedFrequent = {
      kind: "frequent",
      key: "ci-freq-named",
      projectSlug: "elo",
      label: "heartbeat",
      cronExpression: "*/5 * * * *",
      timeZone: "UTC",
      readiness: "ready",
      counts: { upcoming: 288, started: 0, skipped: 0, missed: 0 },
    };

    const { body } = render(CiScheduleEntry, {
      props: {
        entry: namedFrequent,
        dayLabel: "Thu, Dec 17",
        browserTimeZone: "UTC",
        compact: false,
      },
    });

    const anchorMatch = body.match(/<a\b[^>]*>([\s\S]*?)<\/a>/);
    assert.ok(anchorMatch, "expected frequent schedule to render an anchor");
    assert.match(
      anchorMatch[0],
      /aria-label="CI schedule heartbeat, elo, \*\/5 \* \* \* \* on Thu, Dec 17: 288 upcoming"/,
    );
    assert.ok(stripHtml(anchorMatch[1]).includes("*/5 * * * *"));
  });
});

describe("WeekCalendar typography, visible CI note, and mobile touch targets", () => {
  it("renders desktop text-xs slots, visible CI note, and min-h-11 mobile + Book buttons", () => {
    const shortSlot = makeSlot({
      publicId: SLOT_ACTIVE_ID,
      projectSlug: "short-proj",
      startsAt: "2026-12-22T09:00:00.000Z",
      endsAt: "2026-12-22T09:30:00.000Z",
      status: "active",
      runState: "running",
      shardIndex: 0,
      shardCount: 2,
    });
    const longCrossTzSlot = makeSlot({
      publicId: SLOT_COMPLETED_ID,
      projectSlug: "long-proj",
      scheduleTimeZone: "America/New_York",
      startsAt: "2026-12-22T09:00:00.000Z",
      endsAt: "2026-12-22T12:00:00.000Z",
      status: "completed",
      runState: "succeeded",
      capacityUnit: "homelab-2",
    });
    /** @type {import("../src/lib/schedule").CiScheduleView[]} */
    const ciSchedules = [
      {
        publicId: "01950000-0000-7000-8000-000000000501",
        projectPublicId: PROJECT_ID,
        projectSlug: "elo",
        name: "batch-images",
        cronExpression: "0 1 * * *",
        refName: "refs/heads/main",
        branch: "main",
        timeZone: "America/New_York",
        nextRunAt: "2026-12-22T06:00:00.000Z",
        lastFiredAt: null,
        lastRun: null,
        readiness: "ready",
        createdAt: "2026-12-01T00:00:00.000Z",
        updatedAt: "2026-12-01T00:00:00.000Z",
      },
    ];
    /** @type {import("../src/lib/schedule").CiScheduleRunsView[]} */
    const ciScheduleRuns = [
      {
        schedulePublicId: "01950000-0000-7000-8000-000000000501",
        projectPublicId: PROJECT_ID,
        projectSlug: "elo",
        name: "batch-images",
        cronExpression: "0 1 * * *",
        branch: "main",
        timeZone: "America/New_York",
        runs: {
          kind: "each",
          occurrences: [
            {
              scheduledAt: "2026-12-22T06:00:00.000Z",
              outcome: { kind: "started", runId: "4711", state: "succeeded" },
            },
          ],
        },
      },
    ];

    const { body } = render(WeekCalendar, {
      props: {
        slots: [shortSlot, longCrossTzSlot],
        ciSchedules,
        ciScheduleRuns,
        weekStart: "2026-12-21",
        browserTimeZone: "UTC",
        now: new Date("2026-12-22T09:15:00.000Z"),
        selectedSlotId: null,
        slotHref: (/** @type {string} */ id) => `/schedule?slot=${id}`,
        onSelectOpenSlot: () => {},
      },
    });

    assert.doesNotMatch(
      body,
      /\btext-\[10px\]/,
      "expected no text-[10px] metadata labels in WeekCalendar",
    );
    assert.match(
      body,
      /style="top: \d+\.\dpx; height: 36\.0px;/,
      "expected short desktop slot to enforce 36px minimum block height",
    );
    assert.match(
      body,
      /style="top: 0px; height: 44px;"/,
      "expected desktop hour cells to use 44px hour height",
    );
    assert.match(
      body,
      /text-xs font-medium uppercase leading-tight/,
      "expected desktop slot kind metadata to use text-xs leading-tight",
    );

    assert.doesNotMatch(
      body,
      /title="CI schedules reserve no machine"/,
      "expected CI reservation note not to be hidden in a hover-only title attribute",
    );
    assert.ok(
      stripHtml(body).includes("CI schedules reserve no machine"),
      "expected CI reservation note to be visible in desktop CI strip header",
    );

    const mobileBookButtons = [
      ...body.matchAll(/<button\b[^>]*aria-label="Book slot on [^"]+"[^>]*>([\s\S]*?)<\/button>/g),
    ].filter((match) => stripHtml(match[1]) === "+ Book");
    assert.equal(mobileBookButtons.length, 7, "expected one mobile + Book button per weekday");
    for (const [buttonHtml] of mobileBookButtons) {
      assert.match(
        buttonHtml,
        /\bmin-h-11\b/,
        "expected mobile + Book button to have min-h-11 touch target",
      );
      assert.doesNotMatch(
        buttonHtml,
        /\b(?:sm:)?min-h-9\b/,
        "expected mobile + Book button not to shrink to min-h-9",
      );
    }
  });
});
