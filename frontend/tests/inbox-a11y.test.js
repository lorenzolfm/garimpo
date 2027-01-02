import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let InboxPage;
/** @type {import("svelte").Component<any>} */
let StoppedGroup;
/** @type {import("svelte").Component<any>} */
let InboxCard;
/** @type {import("svelte").Component<any>} */
let SignalChart;
/** @type {import("svelte").Component<any>} */
let InboxRow;
/** @type {import("svelte").Component<any>} */
let ItemActivity;
/** @type {import("svelte").Component<any>} */
let ItemEvidence;
/**
 * @type {typeof import("../src/lib/components/ui/SegmentedToggle.svelte").nextEnabledOptionIndex}
 */
let nextEnabledOptionIndex;
/** @type {typeof import("../src/lib/inbox")} */
let inboxLib;

const NOW = Date.parse("2026-12-28T12:00:00.000Z");

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  InboxPage = (await vite.ssrLoadModule("/src/routes/inbox/+page.svelte")).default;
  StoppedGroup = (await vite.ssrLoadModule("/src/lib/components/inbox/StoppedGroup.svelte"))
    .default;
  InboxCard = (await vite.ssrLoadModule("/src/lib/components/inbox/InboxCard.svelte")).default;
  SignalChart = (await vite.ssrLoadModule("/src/lib/components/inbox/SignalChart.svelte")).default;
  InboxRow = (await vite.ssrLoadModule("/src/lib/components/inbox/InboxRow.svelte")).default;
  ItemActivity = (await vite.ssrLoadModule("/src/lib/components/inbox/ItemActivity.svelte"))
    .default;
  ItemEvidence = (await vite.ssrLoadModule("/src/lib/components/inbox/ItemEvidence.svelte"))
    .default;
  ({ nextEnabledOptionIndex } = await vite.ssrLoadModule(
    "/src/lib/components/ui/SegmentedToggle.svelte",
  ));
  inboxLib = /** @type {typeof inboxLib} */ (await vite.ssrLoadModule("/src/lib/inbox.ts"));
});

after(async () => {
  if (vite) {
    await vite.close();
  }
});

/**
 * @param {Partial<import("../src/lib/inbox").InboxMemberView>} [overrides]
 * @returns {import("../src/lib/inbox").InboxMemberView}
 */
function sampleMember(overrides = {}) {
  return {
    kind: "insight",
    id: "13",
    title: "Flaky checkout integration test on main",
    projectSlug: "garimpo/frontend-long-service-name",
    state: "suggested",
    note: null,
    grade: "high",
    reason: "Fails across recent main runs.",
    ruledGrade: "high",
    chosenGrade: null,
    startedAt: "2026-12-26T12:00:00.000Z",
    changedAt: "2026-12-28T10:00:00.000Z",
    stoppedAt: null,
    issueUrl: "https://github.com/lorenzolfm/garimpo/issues/42",
    recommendedFix: "Stabilize checkout fixtures.",
    ...overrides,
  };
}

/**
 * @param {Partial<import("../src/lib/inbox").InboxRowView>} [overrides]
 * @returns {import("../src/lib/inbox").InboxRowView}
 */
function sampleRow(overrides = {}) {
  const member = sampleMember();
  return {
    title: member.title,
    grade: member.grade,
    reason: member.reason,
    startedAt: member.startedAt,
    problems: 1,
    members: [member],
    recommendedFix: member.recommendedFix,
    ...overrides,
  };
}

/**
 * @param {Partial<import("../src/lib/inbox").InboxGroupView>} [overrides]
 * @returns {import("../src/lib/inbox").InboxGroupView}
 */
function sampleGroup(overrides = {}) {
  return {
    key: "reliability",
    name: "Reliability",
    suggested: 2,
    inProgress: 1,
    newByDay: [0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 1],
    rowsTotal: 24,
    rows: [sampleRow()],
    ...overrides,
  };
}

/**
 * @param {Record<string, unknown>} [overrides]
 */
function sampleInboxPageData(overrides = {}) {
  return {
    now: NOW,
    query: {
      tray: "needs-you",
      search: "",
      project: null,
      kind: null,
      grade: null,
      state: null,
      group: "reliability",
      skip: 50,
    },
    grouping: "goal",
    counts: { "needs-you": 12, "in-flight": 4, snoozed: 1, done: 3 },
    summary: null,
    projectSlugs: ["garimpo/frontend"],
    missing: [],
    isCut: false,
    actNow: [],
    actNowTotal: 0,
    groups: [sampleGroup({ rowsTotal: 120 })],
    stopped: [
      sampleRow({
        title: "Pool was empty",
        members: [
          sampleMember({
            state: "stopped",
            stoppedAt: "2026-12-28T11:00:00.000Z",
          }),
        ],
      }),
    ],
    stoppedTotal: 3,
    checks: [],
    ...overrides,
  };
}

/** @param {string} html */
function stripComments(html) {
  return html.replaceAll(/<!--[^>]*-->/g, "");
}

/** @param {string} value */
function escapeRegExp(value) {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

describe("inbox accessibility regressions", () => {
  it("renders Group by with SegmentedToggle roving tabindex and hidden by input", () => {
    const body = stripComments(
      render(InboxPage, {
        props: { data: sampleInboxPageData({ grouping: "goal" }), form: null },
      }).body,
    );

    assert.match(body, /<form[^>]*action="\?\/group[^"]*"[^>]*>/);
    assert.match(body, /<input[^>]*type="hidden"[^>]*name="by"[^>]*value="goal"/);
    assert.match(body, /role="group"[^>]*aria-labelledby="[^"]+-label"/);
    assert.match(
      body,
      new RegExp(
        '<button[^>]*aria-pressed="true"[^>]*tabindex="0"[^>]*' +
          'class="[^"]*\\bmin-h-11\\b[^"]*"[^>]*>\\s*Goal\\s*</button>',
      ),
    );
    assert.match(
      body,
      new RegExp(
        '<button[^>]*aria-pressed="false"[^>]*tabindex="-1"[^>]*' +
          'class="[^"]*\\bmin-h-11\\b[^"]*"[^>]*>\\s*Project\\s*</button>',
      ),
    );

    const options = [
      { value: "goal", label: "Goal" },
      { value: "project", label: "Project" },
    ];
    assert.equal(nextEnabledOptionIndex(options, 0, "ArrowRight"), 1);
    assert.equal(nextEnabledOptionIndex(options, 1, "ArrowLeft"), 0);
    assert.equal(nextEnabledOptionIndex(options, 1, "Home"), 0);
    assert.equal(nextEnabledOptionIndex(options, 0, "End"), 1);
  });

  it("guards grouping submit transitions, rejects races, and rolls back on failure", async () => {
    const {
      IDLE_GROUPING_SUBMIT,
      activeGrouping,
      beginGroupingSubmit,
      queueGroupingSubmit,
      settleGroupingSubmit,
    } = inboxLib;

    assert.equal(activeGrouping("goal", IDLE_GROUPING_SUBMIT), "goal");
    assert.equal(queueGroupingSubmit(IDLE_GROUPING_SUBMIT, "goal", "goal"), IDLE_GROUPING_SUBMIT);

    const queued = queueGroupingSubmit(IDLE_GROUPING_SUBMIT, "goal", "project");
    assert.deepEqual(queued, { kind: "queued", target: "project" });
    assert.equal(activeGrouping("goal", queued), "project");

    assert.equal(queueGroupingSubmit(queued, "goal", "goal"), queued);

    const mismatched = beginGroupingSubmit(queued, "goal", "goal");
    assert.deepEqual(mismatched, { accept: false, state: IDLE_GROUPING_SUBMIT });

    const started = beginGroupingSubmit(queued, "goal", "project");
    assert.deepEqual(started, {
      accept: true,
      state: { kind: "submitting", target: "project" },
    });
    assert.equal(activeGrouping("goal", started.state), "project");

    const duplicate = beginGroupingSubmit(started.state, "goal", "project");
    assert.deepEqual(duplicate, { accept: false, state: started.state });

    const directNoop = beginGroupingSubmit(IDLE_GROUPING_SUBMIT, "goal", "goal");
    assert.deepEqual(directNoop, { accept: false, state: IDLE_GROUPING_SUBMIT });

    const directInvalid = beginGroupingSubmit(IDLE_GROUPING_SUBMIT, "goal", null);
    assert.deepEqual(directInvalid, { accept: false, state: IDLE_GROUPING_SUBMIT });

    const directStart = beginGroupingSubmit(IDLE_GROUPING_SUBMIT, "goal", "project");
    assert.deepEqual(directStart, {
      accept: true,
      state: { kind: "submitting", target: "project" },
    });

    const settled = settleGroupingSubmit(started.state);
    assert.equal(settled, IDLE_GROUPING_SUBMIT);
    assert.equal(activeGrouping("goal", settled), "goal");
    assert.equal(activeGrouping("project", settled), "project");

    assert.throws(() => settleGroupingSubmit(IDLE_GROUPING_SUBMIT), /in-flight grouping/);
    assert.throws(() => settleGroupingSubmit(queued), /in-flight grouping/);
    assert.throws(
      () => queueGroupingSubmit(IDLE_GROUPING_SUBMIT, "goal", /** @type {any} */ ("invalid")),
      /valid inbox grouping/,
    );

    const pageSource = await readFile(
      new URL("../src/routes/inbox/+page.svelte", import.meta.url),
      "utf8",
    );
    assert.match(pageSource, /use:enhance=\{submittingGrouping\}/);
    assert.match(pageSource, /disabled=\{isChangingGrouping\}/);
  });

  it("gives Every group, Previous, and Next links 44px mobile targets", () => {
    const body = stripComments(
      render(InboxPage, {
        props: { data: sampleInboxPageData(), form: null },
      }).body,
    );

    assert.match(
      body,
      new RegExp(
        '<a[^>]*class="[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-8\\b[^"]*"[^>]*' +
          'href="[^"]*"[^>]*>\\s*← Every group\\s*</a>',
      ),
    );
    assert.match(
      body,
      new RegExp(
        '<a[^>]*class="[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-8\\b[^"]*"[^>]*' +
          'href="[^"]*"[^>]*>Previous</a>',
      ),
    );
    assert.match(
      body,
      new RegExp(
        '<a[^>]*class="[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-8\\b[^"]*"[^>]*' +
          'href="[^"]*"[^>]*>Next</a>',
      ),
    );
  });

  it("renders StoppedGroup as section with h2 button, 44px targets, and tabular-nums", () => {
    const body = stripComments(
      render(StoppedGroup, {
        props: {
          rows: [
            sampleRow({
              title: "Pool was empty",
              members: [
                sampleMember({
                  state: "stopped",
                  stoppedAt: "2026-12-28T11:00:00.000Z",
                }),
              ],
            }),
          ],
          total: 3,
          now: NOW,
          allHref: "/inbox?tray=done&state=stopped",
        },
      }).body,
    );

    assert.doesNotMatch(body, /<details\b/);
    assert.doesNotMatch(body, /<summary\b/);
    assert.match(body, /<section[^>]*data-group="stopped"/);
    const controlsMatch = new RegExp(
      '<h2[^>]*>\\s*<button[^>]*aria-expanded="false"[^>]*aria-controls="([^"]+)"[^>]*' +
        'class="[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-10\\b[^"]*"',
    ).exec(body);
    assert.ok(controlsMatch !== null, "expected h2 wrapping disclosure button with min-h-11");
    assert.match(body, new RegExp(`<div[^>]*id="${escapeRegExp(controlsMatch[1])}"[^>]*hidden`));
    assert.match(body, /class="[^"]*\btabular-nums\b[^"]*"[^>]*>3<\/span>/);
    assert.match(
      body,
      new RegExp(
        '<a[^>]*class="[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-8\\b[^"]*"[^>]*' +
          'href="/inbox\\?tray=done&amp;state=stopped"[^>]*>' +
          "\\s*See everything that stopped\\s*</a>",
      ),
    );
  });

  it("gives InboxCard 44px disclosure, sr-only 14-day trend, and tabular-nums counts", () => {
    const body = stripComments(
      render(InboxCard, {
        props: {
          group: sampleGroup(),
          now: NOW,
          gradeAction: "?/grade",
          showAllHref: "/inbox?group=reliability",
          isOpen: true,
          ontoggle: () => {},
        },
      }).body,
    );

    assert.match(
      body,
      new RegExp(
        '<h2[^>]*>\\s*<button[^>]*aria-expanded="true"[^>]*' +
          'class="[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-10\\b[^"]*"',
      ),
    );
    assert.doesNotMatch(body, /title="New items on each of the last 14 days"/);
    assert.match(body, /<span class="sr-only">14-day trend:<\/span>/);
    assert.match(body, /<span class="[^"]*\btabular-nums\b[^"]*">3 new this week<\/span>/);
    assert.match(body, /Suggested <b class="[^"]*\btabular-nums\b[^"]*">2<\/b>/);
    assert.match(body, /In progress <b class="[^"]*\btabular-nums\b[^"]*">1<\/b>/);
  });

  it("sizes SignalChart Values summary to min-h-11 on mobile without hiding its marker", () => {
    const body = stripComments(
      render(SignalChart, {
        props: {
          label: "Error rate",
          points: [
            { at: "2026-12-27T12:00:00.000Z", value: 1.2 },
            { at: "2026-12-28T12:00:00.000Z", value: 2.4 },
          ],
        },
      }).body,
    );

    assert.match(
      body,
      new RegExp(
        '<summary[^>]*class="[^"]*\\bmin-h-11\\b[^"]*\\bpy-3\\.5\\b[^"]*' +
          '\\bsm:min-h-7\\b[^"]*\\bsm:py-1\\.5\\b[^"]*"[^>]*>\\s*Values \\(2\\)\\s*</summary>',
      ),
    );
    assert.doesNotMatch(body, /<summary[^>]*class="[^"]*\bflex\b/);
  });

  it("updates InboxRow Open the issue link and removes hover-only title on primaryChip", () => {
    const body = stripComments(
      render(InboxRow, {
        props: {
          row: sampleRow(),
          now: NOW,
          gradeAction: "?/grade",
          open: true,
        },
      }).body,
    );

    assert.match(
      body,
      new RegExp(
        '<a[^>]*class="[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-7\\b[^"]*"[^>]*' +
          'href="https://github\\.com/lorenzolfm/garimpo/issues/42"[^>]*' +
          'target="_blank"[^>]*rel="noopener noreferrer"[^>]*>' +
          '\\s*Open the issue<span class="sr-only"> \\(opens in new tab\\)</span>\\s*</a>',
      ),
    );
    assert.doesNotMatch(body, /title="garimpo\/frontend-long-service-name"/);
    assert.match(
      body,
      new RegExp(
        '<span[^>]*class="[^"]*\\bwrap-anywhere\\b[^"]*\\bsm:max-w-32\\b[^"]*' +
          '\\bsm:truncate\\b[^"]*"[^>]*>\\s*garimpo/frontend-long-service-name\\s*</span>',
      ),
    );
  });

  it("gives ItemActivity and ItemEvidence links 44px targets and external attrs", () => {
    const activityBody = stripComments(
      render(ItemActivity, {
        props: {
          summary: "Seen across two sweeps.",
          now: NOW,
          events: [
            {
              at: "2026-12-28T11:00:00.000Z",
              title: "Issue filed on GitHub",
              text: "",
              points: [],
              url: "https://github.com/lorenzolfm/garimpo/issues/42",
              isByPerson: false,
              email: null,
            },
            {
              at: "2026-12-28T10:00:00.000Z",
              title: "Failed workflow run",
              text: "",
              points: [],
              url: "/runs/99",
              isByPerson: false,
              email: null,
            },
          ],
        },
      }).body,
    );

    assert.match(
      activityBody,
      new RegExp(
        '<a[^>]*class="[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-7\\b[^"]*"[^>]*' +
          'href="https://github\\.com/lorenzolfm/garimpo/issues/42"[^>]*' +
          'aria-label="Open it: Issue filed on GitHub \\(opens in new tab\\)"[^>]*' +
          'target="_blank"[^>]*rel="noopener noreferrer"[^>]*>Open it</a>',
      ),
    );
    assert.match(
      activityBody,
      new RegExp(
        '<a[^>]*class="[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-7\\b[^"]*"[^>]*' +
          'href="/runs/99"[^>]*aria-label="Open it: Failed workflow run"[^>]*>Open it</a>',
      ),
    );
    assert.doesNotMatch(activityBody, /href="\/runs\/99"[^>]*target="_blank"/);

    const evidenceBody = stripComments(
      render(ItemEvidence, {
        props: {
          chart: null,
          now: NOW,
          sources: [
            {
              id: "e1",
              label: "Grafana dashboard",
              text: "p95 latency rose",
              technicalDetail: null,
              url: "https://grafana.example/d/1",
              at: "2026-12-28T11:00:00.000Z",
            },
            {
              id: "e2",
              label: "Failed run",
              text: "Run 42",
              technicalDetail: null,
              url: "/runs/42",
              at: "2026-12-28T10:00:00.000Z",
            },
          ],
        },
      }).body,
    );

    assert.match(
      evidenceBody,
      new RegExp(
        '<a[^>]*class="[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-7\\b[^"]*"[^>]*' +
          'href="https://grafana\\.example/d/1"[^>]*' +
          'aria-label="Open the source: Grafana dashboard \\(opens in new tab\\)"[^>]*' +
          'target="_blank"[^>]*rel="noopener noreferrer"[^>]*>Open</a>',
      ),
    );
    assert.match(
      evidenceBody,
      new RegExp(
        '<a[^>]*class="[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-7\\b[^"]*"[^>]*' +
          'href="/runs/42"[^>]*aria-label="Open the source: Failed run"[^>]*>Open</a>',
      ),
    );
    assert.doesNotMatch(evidenceBody, /href="\/runs\/42"[^>]*target="_blank"/);
  });
});
