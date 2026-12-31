import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

const DISABLED = /\sdisabled(?:=""|\s|>)/;

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/analyses")} */
let analysesLib;
/** @type {typeof import("../src/lib/server/analyses")} */
let server;
/** @type {typeof import("../src/lib/proto/garimpo/v1/analyses")} */
let proto;
/** @type {typeof import("../src/lib/proto/garimpo/v1/observability")} */
let observabilityProto;
/** @type {import("svelte").Component<any>} */
let AnalysisPanel;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  analysesLib = /** @type {typeof analysesLib} */ (
    await vite.ssrLoadModule("/src/lib/analyses.ts")
  );
  server = /** @type {typeof server} */ (await vite.ssrLoadModule("/src/lib/server/analyses.ts"));
  proto = /** @type {typeof proto} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/analyses.ts")
  );
  observabilityProto = /** @type {typeof observabilityProto} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/observability.ts")
  );
  AnalysisPanel = (await vite.ssrLoadModule("/src/lib/components/analyses/AnalysisPanel.svelte"))
    .default;
});

after(async () => {
  await vite.close();
});

/** @param {Partial<import("../src/lib/proto/garimpo/v1/analyses").Analysis>} [over] */
function analysis(over = {}) {
  return server.analysisView(
    proto.Analysis.create({
      publicId: "01900000-0000-7000-8000-0000000000b1",
      kind: proto.AnalysisKind.INVESTIGATE,
      trigger: proto.AnalysisTrigger.DAILY,
      state: proto.AnalysisState.COMPLETED,
      attempts: 1,
      attemptsMax: 3,
      harness: "claude",
      model: "sonnet",
      inputTokens: 12345n,
      outputTokens: 678n,
      summary: "Errors follow the deploy.",
      ...over,
    }),
  );
}

/** @param {Partial<import("../src/lib/proto/garimpo/v1/analyses").ProposedProbe>} [over] */
function rawProbe(over = {}) {
  return proto.ProposedProbe.create({
    publicId: "01900000-0000-7000-8000-0000000000d1",
    name: "http-5xx",
    kind: observabilityProto.ProjectProbeKind.METRICS,
    query: "sum(rate(http_5xx[5m]))",
    threshold: { comparator: observabilityProto.ProbeThresholdComparator.GT, value: 5 },
    windowSeconds: 900,
    severity: observabilityProto.ProjectProbeSeverity.WARNING,
    rationale: "Nothing watches errors.",
    pointsEvaluated: 3,
    pointsFired: 1,
    points: [1, 3, 8].map((value, at) => ({ unixSeconds: BigInt(1_790_000_000 + at * 60), value })),
    feedName: "homelab / Mimir",
    exploreUrl: "https://grafana.example/explore?a=1",
    state: proto.ProposedProbeState.OPEN,
    ...over,
  });
}

function probe() {
  return analysis({ proposedProbes: [rawProbe()] }).proposedProbes[0];
}

/** @param {Partial<import("../src/lib/proto/garimpo/v1/analyses").AnalystInsight>} [over] */
function insight(over = {}) {
  const raw = proto.AnalystInsight.create({
    publicId: "01900000-0000-7000-8000-0000000000c1",
    severity: observabilityProto.ProjectProbeSeverity.HIGH,
    title: "Checkout fails",
    summary: "One in ten requests fails.",
    action: "Roll back the deploy.",
    state: proto.AnalystInsightState.OPEN,
    confidence: proto.SolutionLevel.HIGH,
    harness: "claude",
    model: "sonnet",
    ...over,
  });
  return analysis({ insights: [raw] }).insights[0];
}

const budgets = {
  usedToday: 4,
  perDayMax: 20,
  usedTodayByProject: 2,
  perProjectPerDayMax: 5,
  resetsAt: "2026-12-20T00:00:00.000Z",
  spent: null,
};

const EMPTY = {
  enabled: true,
  budgets,
  analyses: [],
  openProbes: [],
  insights: [],
  runnerLastSeenAt: null,
  runnerOnline: true,
};

/**
 * @param {object | null} overview
 * @param {object} [over]
 */
function panel(overview, over = {}) {
  return render(AnalysisPanel, {
    props: {
      slug: "elo",
      analysis: overview === null ? null : { ...EMPTY, ...overview },
      problem: null,
      error: null,
      message: null,
      mapped: true,
      ...over,
    },
  }).body;
}

/**
 * @param {string} body
 * @param {string} label
 */
function button(body, label) {
  const found = (body.match(/<button\b[\s\S]*?<\/button>/g) ?? []).find((tag) =>
    tag.includes(label),
  );
  assert.ok(found, `expected a button "${label}"`);
  return found;
}

describe("analyses read from the server", () => {
  it("refuses a state the page doesn't know", () => {
    assert.throws(
      () => analysis({ state: proto.AnalysisState.UNSPECIFIED }),
      /Unexpected AnalysisState enum value/,
    );
  });

  it("keeps a failure apart from no failure", () => {
    assert.equal(analysis().lastFailure, null);
    assert.equal(analysis({ lastFailure: proto.AnalysisFailure.TIMEOUT }).lastFailure, "timeout");
  });
});

describe("analysis panel", () => {
  it("is off until someone turns it on, and says where the data goes", () => {
    const body = panel({ enabled: false });
    assert.match(body, /goes to the agent's provider/);
    assert.match(body, /Nothing is read or sent while analysis is off/);
    assert.doesNotMatch(button(body, "Turn analysis on"), DISABLED);
    assert.doesNotMatch(body, /Propose probes/);
  });

  it("can't be turned on for a project without a scope", () => {
    const body = panel({ enabled: false }, { mapped: false });
    assert.match(button(body, "Turn analysis on"), DISABLED);
    assert.match(body, /an agent only reads a mapped project/);
  });

  it("says which budget is spent, and stops asking", () => {
    const open = panel({});
    assert.match(open, /2 of 5 for this project, 4 of 20 for all projects/);
    assert.doesNotMatch(button(open, "Propose probes"), DISABLED);

    const project = panel({ budgets: { ...budgets, usedTodayByProject: 5, spent: "project" } });
    assert.match(project, /This project used its 5 analyses of today/);
    assert.match(button(project, "Propose probes"), DISABLED);
    assert.match(button(project, "Review project"), DISABLED);

    const day = panel({ budgets: { ...budgets, usedToday: 20, spent: "day" } });
    assert.match(day, /All projects together used today's 20 analyses/);
  });

  it("lists insights by what they wait for, and links each one", () => {
    const states = proto.AnalystInsightState;
    const body = panel({
      insights: [
        insight({ title: "Checkout <b>fails</b>", similarDismissed: 2 }),
        insight({ title: "Slow quotes", state: states.MEASURING }),
        insight({ title: "Old noise", state: states.DISMISSED }),
      ],
      analyses: [
        analysis({
          rejections: [
            {
              item: proto.AnalysisItem.INSIGHT,
              title: "Disk is full",
              reason: proto.AnalysisRejectionReason.VALUE_NOT_REPRODUCED,
            },
          ],
        }),
      ],
    });
    assert.match(body, /Insights \(1 open\)/);
    assert.match(body, /Checkout &lt;b>fails&lt;\/b>/);
    assert.match(body, /claude with sonnet/);
    assert.match(body, /ranked lower, similar ones were dismissed/);
    const href = "/projects/elo/observability/insights/01900000-0000-7000-8000-0000000000c1";
    assert.ok(body.includes(`href="${href}"`));
    const order = ["Checkout", "Being followed", "Slow quotes", "Finished (1)", "Old noise"];
    const places = order.map((text) => body.indexOf(text));
    assert.ok(places[0] > 0);
    assert.deepEqual(
      places,
      [...places].sort((one, other) => one - other),
    );
    assert.match(body, /Daily review/);
    assert.match(body, /12,345 in, 678 out/);
    assert.match(body, /1 rejected by garimpo/);
    assert.match(body, /“Disk is full”: the cited value no longer holds/);
  });

  it("shows a proposed probe with its chart, its threshold and what it would have done", () => {
    const body = panel({ openProbes: [probe()] });
    assert.match(body, /Proposed probes \(1\)/);
    assert.match(body, /Proposed, not running/);
    assert.match(body, /Nothing watches errors\./);
    assert.match(body, /Would have fired at 1 of\s+3\s+points/);
    assert.match(body, /aria-label="Chart of http-5xx: [^"]*with a line at 5 \(> 5\)\./);
    assert.match(body, /href="https:\/\/grafana\.example\/explore\?a=1"[^>]*>Open in Grafana/);
    for (const action of ["acceptProbe", "rejectProbe", "tryProbe"]) {
      assert.ok(body.includes(`"?/${action}"`), action);
    }
    assert.match(body, /<textarea[^>]*name="reason"[^>]*required/);
  });

  it("shows a refusal beside the probe that it is about", () => {
    const review = {
      proposalPublicId: probe().publicId,
      problem: "The name is taken.",
      tried: null,
    };
    assert.match(panel({ openProbes: [probe()] }, { review }), /The name is taken\./);
    const other = { ...review, proposalPublicId: "01900000-0000-7000-8000-0000000000ff" };
    assert.doesNotMatch(panel({ openProbes: [probe()] }, { review: other }), /The name is taken/);
  });

  it("keeps the answer of a person next to what an analysis proposed", () => {
    const { REJECTED: state } = proto.ProposedProbeState;
    const proposedProbes = [rawProbe({ state, rejectReason: "Too noisy" })];
    const body = panel({ analyses: [analysis({ proposedProbes })] });
    assert.match(body, /http-5xx<\/span>:\s+rejected, as “Too noisy”/);
    assert.doesNotMatch(body, /acceptProbe/);
  });

  it("says when no runner is there to do the work", () => {
    const queued = analysis({ state: proto.AnalysisState.QUEUED });
    const never = panel({ runnerOnline: false, analyses: [queued] });
    assert.match(never, /No runner is online/);
    assert.match(never, /None has asked for work yet\./);
    assert.match(never, /What is queued waits until one runs/);
    const quiet = panel({ runnerOnline: false, runnerLastSeenAt: "2026-12-20T00:00:00.000Z" });
    assert.match(quiet, /The last one asked for work/);
    assert.doesNotMatch(panel({}), /No runner is online/);
    assert.doesNotMatch(panel({ enabled: false, runnerOnline: false }), /No runner is online/);
  });

  it("tells a retry from a failure", () => {
    const lastFailure = proto.AnalysisFailure.TIMEOUT;
    const queued = panel({
      analyses: [analysis({ state: proto.AnalysisState.QUEUED, lastFailure })],
    });
    assert.match(queued, /The last attempt failed: it ran out of time\./);
    const failed = panel({
      analyses: [analysis({ state: proto.AnalysisState.FAILED, lastFailure })],
    });
    assert.doesNotMatch(failed, /The last attempt failed/);
    assert.match(failed, /it ran out of time\./);
  });

  it("keeps the page when the analyses don't load", () => {
    const body = panel(null, { problem: "garimpo didn't answer." });
    assert.match(body, /The analyses didn't load/);
    assert.match(body, /garimpo didn't answer\./);
  });
});

describe("a threshold that a person changes", () => {
  const above = (/** @type {number} */ value) => ({
    comparator: /** @type {const} */ ("gt"),
    value,
  });

  it("is tried on the points that are already there", () => {
    const tried = probe();
    const edited = { query: tried.query, windowSeconds: 900 };
    const fires = (/** @type {any} */ threshold) =>
      analysesLib.firingOf(tried, { ...edited, threshold })?.fired;
    assert.equal(fires(above(5)), 1);
    assert.equal(fires(above(1)), 2);
    assert.equal(fires({ comparator: "gte", value: 1 }), 3);
    assert.equal(fires(above(9)), 0);
  });

  it("needs a new read once the query, the window or the direction changes", () => {
    const tried = probe();
    const same = { query: tried.query, windowSeconds: 900, threshold: above(1) };
    for (const change of [
      { query: "up" },
      { windowSeconds: 600 },
      { threshold: { comparator: /** @type {const} */ ("lt"), value: 1 } },
    ]) {
      assert.equal(analysesLib.firingOf(tried, { ...same, ...change }), null);
    }
    const partly = { ...tried, pointsEvaluated: 4 };
    assert.equal(analysesLib.firingOf(partly, same), null, "a point has no number to compare");
  });
});

describe("solutions and charts", () => {
  /** @type {typeof import("../src/lib/solutions")} */
  let solutions;
  before(async () => {
    solutions = /** @type {typeof solutions} */ (await vite.ssrLoadModule("/src/lib/solutions.ts"));
  });
  it("chooses options by number", () => {
    assert.deepEqual(
      ["1", "2", "3", "a"].map((key) => solutions.optionOfKey(key, 2)),
      [0, 1, null, null],
    );
  });

  it("draws the points of a signal and lists them", async () => {
    const points = [1, 2, 3, 9].map((step) => ({
      unixSeconds: 1_790_000_000n + BigInt(step * 60),
      value: step / 2,
    }));
    const view = points.map(({ unixSeconds, value }) => ({
      at: new Date(Number(unixSeconds) * 1_000).toISOString(),
      value,
    }));
    const chart = solutions.chartOf(view, 80, 90);
    assert.equal(chart?.path, "M0.0 80.0L10.0 70.0L20.0 60.0M80.0 0.0");
    assert.deepEqual([chart?.low, chart?.high, chart?.zeroY], [0, 4.5, 90]);
    assert.equal(chart?.lineY, null);
    const above = solutions.chartOf(view, 80, 90, 9);
    assert.deepEqual([above?.high, above?.lineY], [9, 0], "a line above the points is in view");
    const below = solutions.chartOf(
      view.map((point) => ({ ...point, value: -point.value })),
      80,
      90,
    );
    assert.equal(below?.zeroY, 0);
    assert.equal(solutions.chartOf(view.slice(1, 2), 80, 90), null);
  });

  it("scrubs charts by pointer and keyboard and renders single-point series", async () => {
    const placed = [{ x: 0 }, { x: 200 }, { x: 400 }, { x: 600 }];
    assert.equal(solutions.nearestChartPointIndex(placed, 10, 10, 0, 600), null);
    assert.equal(solutions.nearestChartPointIndex(placed, 10, 10, -5, 600), null);
    assert.equal(solutions.nearestChartPointIndex([], 10, 0, 100, 600), null);
    assert.equal(solutions.nearestChartPointIndex(placed, 10, 10, 300, 600), 0);
    assert.equal(solutions.nearestChartPointIndex(placed, 110, 10, 300, 600), 1);
    assert.equal(solutions.nearestChartPointIndex(placed, 310, 10, 300, 600), 3);
    assert.equal(
      solutions.nearestChartPointIndex(
        [{ x: Number.NaN }, { x: 200 }, { x: 400 }],
        110,
        10,
        300,
        600,
      ),
      1,
    );
    assert.equal(
      solutions.nearestChartPointIndex([{ x: Number.NaN }, { x: Number.NaN }], 110, 10, 300, 600),
      null,
    );
    assert.equal(solutions.nearestChartPointIndex(placed, 1e308, -1e308, 1e-10, 600), null);

    assert.equal(solutions.stepChartPointIndex("ArrowLeft", 3, 4), 2);
    assert.equal(solutions.stepChartPointIndex("ArrowLeft", 0, 4), 0);
    assert.equal(solutions.stepChartPointIndex("ArrowDown", 3, 4), 2);
    assert.equal(solutions.stepChartPointIndex("ArrowRight", 0, 4), 1);
    assert.equal(solutions.stepChartPointIndex("ArrowRight", 3, 4), 3);
    assert.equal(solutions.stepChartPointIndex("ArrowUp", 0, 4), 1);
    assert.equal(solutions.stepChartPointIndex("PageUp", 2, 21), 4);
    assert.equal(solutions.stepChartPointIndex("PageDown", 4, 21), 2);
    assert.equal(solutions.stepChartPointIndex("Home", 2, 4), 0);
    assert.equal(solutions.stepChartPointIndex("End", 1, 4), 3);
    assert.equal(solutions.stepChartPointIndex("Tab", 1, 4), null);
    assert.equal(solutions.stepChartPointIndex("ArrowLeft", 0, 0), null);
    assert.equal(solutions.stepChartPointIndex("ArrowLeft", Number.NaN, 4), null);
    assert.equal(solutions.stepChartPointIndex("ArrowLeft", 1.5, 4), null);
    assert.equal(solutions.stepChartPointIndex("ArrowLeft", 1, 4.5), null);

    assert.deepEqual(
      solutions.formatChartAxisBounds("2026-12-27T08:00:00Z", "2026-12-27T14:00:00Z", "UTC"),
      ["08:00", "14:00"],
    );
    assert.deepEqual(
      solutions.formatChartAxisBounds("2026-12-27T08:00:15Z", "2026-12-27T08:00:45Z", "UTC"),
      ["08:00:15", "08:00:45"],
    );
    assert.deepEqual(
      solutions.formatChartAxisBounds("2026-12-26T08:00:00Z", "2026-12-27T14:00:00Z", "UTC"),
      ["12-26 08:00", "12-27 14:00"],
    );
    assert.deepEqual(
      solutions.formatChartAxisBounds("2025-12-31T23:00:00Z", "2026-01-01T01:00:00Z", "UTC"),
      ["2025-12-31 23:00", "2026-01-01 01:00"],
    );
    assert.deepEqual(solutions.formatChartAxisBounds("invalid", "2026-12-27T14:00:00Z", "UTC"), [
      "—",
      "2026-12-27 14:00",
    ]);

    const SignalChart = (
      await vite.ssrLoadModule("/src/lib/components/analyses/SignalChart.svelte")
    ).default;

    const multi = render(SignalChart, {
      props: {
        label: "p95 latency",
        points: [
          { at: "2026-12-27T08:00:00Z", value: 225 },
          { at: "2026-12-27T11:00:00Z", value: 310 },
          { at: "2026-12-27T14:00:00Z", value: 412 },
        ],
        line: { label: "Baseline", value: 280 },
      },
    });
    assert.match(multi.body, /role="slider"/);
    assert.match(multi.body, /tabindex="0"/);
    assert.match(multi.body, /touch-none/);
    assert.match(multi.body, /cursor-crosshair/);
    assert.match(multi.body, /aria-valuemin="1"/);
    assert.match(multi.body, /aria-valuemax="3"/);
    assert.match(multi.body, /aria-valuenow="3"/);
    assert.match(multi.body, /aria-valuetext="412 at 2026-12-27 14:00:00 UTC, point 3 of 3"/);
    assert.doesNotMatch(multi.body, /aria-live=/);
    assert.match(multi.body, /<time datetime="2026-12-27T08:00:00Z"[^>]*>08:00<\/time>/);
    assert.match(multi.body, /<time datetime="2026-12-27T14:00:00Z"[^>]*>14:00<\/time>/);
    assert.match(multi.body, /<summary[^>]*min-h-7[^>]*>\s*Values \(3\)\s*<\/summary>/);
    assert.match(
      multi.body,
      /tabindex="0"[^>]*role="region"[^>]*aria-label="Values of p95 latency"/,
    );
    assert.match(multi.body, /sticky top-0/);

    const badTime = render(SignalChart, {
      props: {
        label: "bad timestamps",
        points: [
          { at: "invalid", value: 10 },
          { at: "2026-12-27T14:00:00Z", value: 20 },
        ],
      },
    });
    assert.doesNotMatch(badTime.body, /<time datetime="invalid"/);
    assert.match(badTime.body, /<span>—<\/span>/);

    const single = render(SignalChart, {
      props: {
        label: "single sample",
        points: [{ at: "2026-12-27T14:00:00Z", value: 412 }],
        line: { label: "Baseline", value: 280 },
      },
    });
    assert.match(single.body, /<figure/);
    assert.match(single.body, />412</);
    assert.match(single.body, /2026-12-27 14:00:00 UTC/);
    assert.match(single.body, /Baseline \(280\)/);
    assert.match(single.body, /Values \(1\)/);

    const empty = render(SignalChart, {
      props: { label: "empty series", points: [] },
    });
    assert.doesNotMatch(empty.body, /<figure/);
  });
});
