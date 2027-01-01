import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/failures")} */
let failures;
/** @type {import("svelte").Component<any>} */
let chart;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = /** @type {typeof import("svelte/server")} */ (
    await vite.ssrLoadModule("svelte/server")
  ));
  failures = /** @type {typeof import("../src/lib/failures")} */ (
    await vite.ssrLoadModule("/src/lib/failures.ts")
  );
  ({ default: chart } = await vite.ssrLoadModule(
    "/src/lib/components/performance/FailureCauseChart.svelte",
  ));
});

after(async () => {
  await vite?.close();
});

const DAYS = [
  { date: "2026-12-22", finishedRuns: 0, failedRuns: {} },
  { date: "2026-12-23", finishedRuns: 10, failedRuns: { code: 1, network: 2 } },
  { date: "2026-12-24", finishedRuns: 4, failedRuns: { deploy: 1 } },
];

describe("failure trend helpers", () => {
  it("reads and writes the filter in the URL", () => {
    const read = (/** @type {string} */ query) =>
      failures.parseFailureTrendFilter(new URLSearchParams(query));
    assert.deepEqual(read(""), { allProjects: false, runs: "all" });
    assert.deepEqual(read("runs=nonsense&failures=x"), { allProjects: false, runs: "all" });
    assert.deepEqual(read("failures=all-projects&runs=main"), { allProjects: true, runs: "main" });

    const params = new URLSearchParams("project=elo&days=14&runs=main");
    failures.writeFailureTrendFilter(params, { allProjects: true, runs: "pull_requests" });
    assert.equal(params.toString(), "project=elo&days=14&runs=pull_requests&failures=all-projects");
    failures.writeFailureTrendFilter(params, { allProjects: false, runs: "all" });
    assert.equal(params.toString(), "project=elo&days=14");
  });

  it("adds the days up and keeps the order of the causes", () => {
    assert.deepEqual(failures.causesPresent(DAYS), ["code", "deploy", "network"]);
    assert.deepEqual(failures.sumFailureTrend(DAYS), {
      date: "",
      finishedRuns: 14,
      failedRuns: { code: 1, deploy: 1, network: 2 },
    });
    assert.equal(failures.failureShare(0, 0), null);
    assert.equal(failures.failureShareTop(DAYS), 0.4);
    assert.equal(failures.failureShareTop([DAYS[0]]), 0.1);
  });

  it("transitions legend tooltip state across hover, focus, click, and dismiss", () => {
    const closed = failures.CLOSED_LEGEND_TOOLTIP_STATE;
    const hovered = failures.transitionLegendTooltip(closed, {
      kind: "mouse_enter",
      cause: "code",
    });
    assert.deepEqual(hovered, { kind: "open", cause: "code", reason: "hover" });

    const hoverFocus = failures.transitionLegendTooltip(hovered, { kind: "focus", cause: "code" });
    assert.deepEqual(hoverFocus, { kind: "open", cause: "code", reason: "hover-focus" });

    const focusOnly = failures.transitionLegendTooltip(hoverFocus, {
      kind: "mouse_leave",
      cause: "code",
    });
    assert.deepEqual(focusOnly, { kind: "open", cause: "code", reason: "focus" });

    const pinned = failures.transitionLegendTooltip(hovered, { kind: "toggle", cause: "code" });
    assert.deepEqual(pinned, { kind: "open", cause: "code", reason: "pinned" });
    assert.deepEqual(
      failures.transitionLegendTooltip(pinned, { kind: "mouse_leave", cause: "code" }),
      pinned,
    );

    assert.deepEqual(
      failures.transitionLegendTooltip(pinned, { kind: "toggle", cause: "code" }),
      closed,
    );
    assert.deepEqual(
      failures.transitionLegendTooltip(pinned, { kind: "toggle", cause: "network" }),
      { kind: "open", cause: "network", reason: "pinned" },
    );
    assert.deepEqual(failures.transitionLegendTooltip(pinned, { kind: "dismiss" }), closed);

    assert.throws(
      () =>
        failures.transitionLegendTooltip(closed, {
          kind: "mouse_enter",
          cause: /** @type {any} */ ("bogus"),
        }),
      /unknown FailureCauseName/,
    );
    assert.throws(
      () =>
        failures.transitionLegendTooltip(
          closed,
          /** @type {any} */ ({ kind: "unknown_event", cause: "code" }),
        ),
      /FailureLegendTooltipEvent/,
    );
  });

  it("transitions and resolves readout pinning, previewing, keyboard keys, and stale dates", () => {
    const summary = failures.SUMMARY_FAILURE_READOUT_STATE;

    const previewed = failures.transitionFailureReadout(summary, {
      kind: "preview",
      date: "2026-12-23",
    });
    assert.deepEqual(previewed, { kind: "preview", date: "2026-12-23" });
    assert.deepEqual(failures.resolveFailureReadout(DAYS, summary), {
      kind: "summary",
      activeIndex: null,
      activeDay: null,
      activeDate: null,
      pinnedDate: null,
      isPinned: false,
    });
    assert.deepEqual(failures.resolveFailureReadout(DAYS, previewed), {
      kind: "day",
      activeIndex: 1,
      activeDay: DAYS[1],
      activeDate: "2026-12-23",
      pinnedDate: null,
      isPinned: false,
    });

    const pinned = failures.transitionFailureReadout(previewed, {
      kind: "toggle_pin",
      date: "2026-12-23",
      keepPreview: true,
    });
    assert.deepEqual(pinned, { kind: "pinned", date: "2026-12-23" });
    assert.deepEqual(failures.transitionFailureReadout(pinned, { kind: "clear_preview" }), pinned);

    const peeking = failures.transitionFailureReadout(pinned, {
      kind: "preview",
      date: "2026-12-24",
    });
    assert.deepEqual(peeking, {
      kind: "pinned_preview",
      pinnedDate: "2026-12-23",
      previewDate: "2026-12-24",
    });
    assert.deepEqual(failures.resolveFailureReadout(DAYS, peeking), {
      kind: "day",
      activeIndex: 2,
      activeDay: DAYS[2],
      activeDate: "2026-12-24",
      pinnedDate: "2026-12-23",
      isPinned: false,
    });

    assert.deepEqual(
      failures.transitionFailureReadout(peeking, { kind: "preview", date: "2026-12-23" }),
      pinned,
    );
    assert.deepEqual(failures.transitionFailureReadout(peeking, { kind: "clear_preview" }), pinned);

    assert.deepEqual(
      failures.transitionFailureReadout(pinned, {
        kind: "toggle_pin",
        date: "2026-12-23",
        keepPreview: true,
      }),
      previewed,
    );
    assert.deepEqual(
      failures.transitionFailureReadout(pinned, {
        kind: "toggle_pin",
        date: "2026-12-23",
        keepPreview: false,
      }),
      summary,
    );
    assert.deepEqual(failures.transitionFailureReadout(pinned, { kind: "reset" }), summary);

    const stalePinned = failures.resolveFailureReadout(DAYS, {
      kind: "pinned",
      date: "2026-11-01",
    });
    assert.deepEqual(stalePinned, {
      kind: "summary",
      activeIndex: null,
      activeDay: null,
      activeDate: null,
      pinnedDate: null,
      isPinned: false,
    });

    assert.deepEqual(failures.failureReadoutKeyEvent("ArrowLeft", DAYS, null, summary), {
      kind: "preview",
      date: "2026-12-23",
    });
    assert.deepEqual(failures.failureReadoutKeyEvent("Home", DAYS, 2, summary), {
      kind: "preview",
      date: "2026-12-22",
    });
    assert.deepEqual(failures.failureReadoutKeyEvent("End", DAYS, 0, summary), {
      kind: "preview",
      date: "2026-12-24",
    });
    assert.deepEqual(failures.failureReadoutKeyEvent("Enter", DAYS, 1, previewed), {
      kind: "toggle_pin",
      date: "2026-12-23",
      keepPreview: false,
    });
    assert.deepEqual(failures.failureReadoutKeyEvent(" ", DAYS, 1, pinned), {
      kind: "toggle_pin",
      date: "2026-12-23",
      keepPreview: false,
    });
    assert.equal(failures.failureReadoutKeyEvent("Escape", DAYS, null, summary), null);
    assert.deepEqual(failures.failureReadoutKeyEvent("Escape", DAYS, 1, pinned), {
      kind: "reset",
    });
    assert.equal(failures.failureReadoutKeyEvent("toString", DAYS, 1, summary), null);
    assert.equal(failures.failureReadoutKeyEvent("constructor", DAYS, 1, summary), null);

    assert.throws(
      () =>
        failures.resolveFailureReadout(DAYS, {
          kind: "pinned_preview",
          pinnedDate: "2026-12-23",
          previewDate: "2026-12-23",
        }),
      /distinct pinnedDate and previewDate/,
    );
  });

  it("computes clamped X-axis ticks and centers single-day charts", () => {
    assert.deepEqual(failures.failureXAxisTicks([]), []);
    assert.deepEqual(failures.failureXAxisTicks([DAYS[1]]), [
      { index: 0, label: "12-23", wideOnly: false, align: "center", leftPercent: 50 },
    ]);
    assert.deepEqual(failures.failureXAxisTicks(DAYS), [
      { index: 0, label: "12-22", wideOnly: false, align: "left", leftPercent: 0 },
      { index: 1, label: "12-23", wideOnly: false, align: "center", leftPercent: 50 },
      { index: 2, label: "12-24", wideOnly: false, align: "right", leftPercent: 100 },
    ]);

    const fourteenDays = Array.from({ length: 14 }, (_, i) => ({
      date: `2026-12-${String(i + 1).padStart(2, "0")}`,
      finishedRuns: 5,
      failedRuns: { code: 1 },
    }));
    const ticks = failures.failureXAxisTicks(fourteenDays);
    assert.equal(ticks.length, 5);
    assert.equal(ticks[0].align, "left");
    assert.equal(ticks[0].leftPercent, 0);
    assert.equal(ticks[0].wideOnly, false);
    assert.equal(ticks[1].wideOnly, true);
    assert.equal(ticks[2].wideOnly, false);
    assert.equal(ticks[3].wideOnly, true);
    assert.equal(ticks[4].align, "right");
    assert.equal(ticks[4].leftPercent, 100);
    assert.equal(ticks[4].wideOnly, false);

    const tooManyDays = Array.from({ length: failures.FAILURE_TREND_DAYS_MAX + 1 }, (_, i) => ({
      date: `2026-01-${String(i + 1).padStart(2, "0")}`,
      finishedRuns: 1,
      failedRuns: {},
    }));
    assert.throws(() => failures.failureXAxisTicks(tooManyDays), /FAILURE_TREND_DAYS_MAX/);
  });
});

describe("failure cause chart", () => {
  const chartHtml = (/** @type {any} */ trend, /** @type {Record<string, any>} */ extra = {}) =>
    render(chart, { props: { trend, projectSlug: "elo", onFilter: () => {}, ...extra } }).body;

  it("draws each cause's share of a day's finished runs", () => {
    const body = chartHtml({ kind: "ready", allProjects: false, runs: "all", days: DAYS });
    assert.match(body, /4 of 14 runs failed \(28\.6%\): Code 1, Deploy 1, Network 2/);
    const heights = [...body.matchAll(/data-failure-cause="(\w+)" style="height: ([\d.]+)%/g)];
    assert.deepEqual(
      heights.map(([, cause, height]) => [cause, Math.round(Number(height))]),
      [
        ["code", 25],
        ["network", 50],
        ["deploy", 63],
      ],
    );
    assert.match(body, /role="slider"/);
    assert.match(body, /All projects/);
    assert.match(body, /Pull requests/);
  });

  it("renders legend tooltips, view toggle, slider focus, and clamped ticks", () => {
    const fourteenDays = Array.from({ length: 14 }, (_, i) => ({
      date: `2026-12-${String(i + 1).padStart(2, "0")}`,
      finishedRuns: 4,
      failedRuns: i === 0 ? { code: 1, network: 1 } : { deploy: 1 },
    }));
    const body = chartHtml({ kind: "ready", allProjects: false, runs: "all", days: fourteenDays });

    assert.doesNotMatch(body, /<li[^>]*title=/);
    for (const cause of /** @type {const} */ (["code", "deploy", "network"])) {
      assert.match(body, new RegExp(`data-legend-tooltip="${cause}"`));
      assert.match(body, new RegExp(`aria-describedby="[^"]*-legend-tip-${cause}"`));
      assert.match(body, new RegExp(`id="[^"]*-legend-tip-${cause}"[^>]*role="tooltip"`));
      assert.ok(body.includes(failures.failureCauseDescription(cause)));
    }
    assert.match(body, /aria-expanded="false"/);

    assert.match(body, /aria-pressed="true"[^>]*>Chart<\/button>/);
    assert.match(body, /aria-pressed="false"[^>]*>Table<\/button>/);

    assert.match(body, /role="slider"[^>]*focus-visible:outline-2/);
    assert.match(body, /role="slider"[^>]*focus-visible:-outline-offset-2/);
    assert.match(body, /role="slider"[^>]*focus-visible:outline-fg-primary/);

    assert.match(body, /class="[^"]*@container[^"]*"[^>]*data-x-axis/);
    assert.match(body, /<span class="absolute inline" style="left: 0%;">12-01<\/span>/);
    assert.match(
      body,
      /<span class="absolute inline -translate-x-full" style="left: 100%;">12-14<\/span>/,
    );
    assert.match(body, /hidden @min-\[20rem\]:inline/);

    const singleDayBody = chartHtml({
      kind: "ready",
      allProjects: false,
      runs: "all",
      days: [DAYS[1]],
    });
    assert.match(
      singleDayBody,
      /<span class="absolute inline -translate-x-1\/2" style="left: 50%;">12-23<\/span>/,
    );
  });

  it("renders DataTable with right-aligned numeric columns and cause header tooltips", () => {
    const body = chartHtml(
      { kind: "ready", allProjects: false, runs: "all", days: DAYS },
      { initialView: "table" },
    );
    assert.match(body, /aria-pressed="false"[^>]*>Chart<\/button>/);
    assert.match(body, /aria-pressed="true"[^>]*>Table<\/button>/);
    assert.match(body, /data-sticky-header="true"/);
    assert.match(body, /<caption[^>]*>Failed runs by cause for each day<\/caption>/);
    assert.match(body, /<th scope="col"[^>]*>Date<\/th>/);
    assert.match(body, /<th scope="col"[^>]*text-right[^>]*>Finished<\/th>/);
    assert.match(body, /<th scope="col"[^>]*text-right[^>]*>Failed<\/th>/);
    assert.match(body, /<th scope="col"[^>]*text-right[^>]*>Share<\/th>/);
    const headers = body.match(/<th\b[^>]*>[\s\S]*?<\/th>/g) ?? [];
    assert.doesNotMatch(body, /<th\b[^>]*\btitle=/);
    for (const [cause, label] of /** @type {const} */ ([
      ["code", "Code"],
      ["deploy", "Deploy"],
      ["network", "Network"],
    ])) {
      const header = headers.find((cell) => cell.includes(`aria-label="${label} info"`));
      assert.ok(header, `missing ${label} info button`);
      const description = /role="tooltip"[^>]*>[\s\S]*?<span[^>]*>([^<]*)<\/span>/.exec(header);
      assert.equal(description?.[1].trim(), failures.failureCauseDescription(cause));
    }
    assert.match(body, /<td[^>]*text-right[^>]*>10<\/td>/);
    assert.doesNotMatch(body, /role="slider"/);
  });

  it("rejects an invalid initialView at runtime", () => {
    assert.throws(
      () =>
        chartHtml(
          { kind: "ready", allProjects: false, runs: "all", days: DAYS },
          { initialView: "bogus" },
        ),
      /FailureChartViewMode/,
    );
  });

  it("says when there is nothing to show or the trend can't load", () => {
    const filter = { allProjects: true, runs: "main" };
    const empty = chartHtml({ ...filter, kind: "ready", days: [DAYS[0]] });
    assert.match(empty, /No finished runs in this window/);
    assert.doesNotMatch(empty, /role="slider"/);
    const broken = chartHtml({ ...filter, kind: "error", problem: "backend unavailable" });
    assert.match(broken, /Could not load the failure causes: backend unavailable/);
  });
});

describe("performance page load", () => {
  it("asks for the chosen project, runs and window, and survives a failed trend", async (t) => {
    const { load } = await vite.ssrLoadModule("/src/routes/performance/+page.server.ts");
    const { control } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { FailureTrendRuns, GetFailureTrendResponse, GetProjectPerformanceResponse } =
      await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts");
    const { ListProjectsResponse } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/control.ts",
    );
    const { FailureCause } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");
    const project = { id: 7n, slug: "elo", githubOwner: "lorenzolfm", githubRepo: "elo" };

    /** @type {any[]} */
    const asked = [];
    /** @type {any} */
    let trend = [
      null,
      GetFailureTrendResponse.create({
        days: [
          {
            date: "2026-12-24",
            finishedRuns: 3,
            failedRuns: [{ cause: FailureCause.TIMEOUT, runs: 1 }],
          },
        ],
      }),
    ];
    const answer = (/** @type {string} */ method, /** @type {(request: any) => any[]} */ reply) =>
      t.mock.method(control(), method, (/** @type {any[]} */ ...args) => {
        args.at(-1)(...reply(args[0]));
      });
    answer("listProjects", () => [null, ListProjectsResponse.create({ projects: [project] })]);
    answer("getProjectPerformance", () => [
      null,
      GetProjectPerformanceResponse.create({ project }),
    ]);
    answer("getFailureTrend", (request) => {
      asked.push(request);
      return trend;
    });
    const open = (/** @type {string} */ query) =>
      load({ url: new URL(`http://localhost/performance?${query}`), depends: () => {} });

    const one = await open("project=elo&days=14&runs=main");
    assert.deepEqual(one.failures, {
      kind: "ready",
      allProjects: false,
      runs: "main",
      days: [{ date: "2026-12-24", finishedRuns: 3, failedRuns: { timeout: 1 } }],
    });
    await open("project=elo&failures=all-projects");
    assert.deepEqual(
      asked.map(({ projectId, runs, windowDays }) => ({ projectId, runs, windowDays })),
      [
        { projectId: 7n, runs: FailureTrendRuns.DEFAULT_BRANCH, windowDays: 14 },
        { projectId: undefined, runs: FailureTrendRuns.ALL, windowDays: 30 },
      ],
    );

    t.mock.method(console, "error", () => {});
    trend = [{ code: 12, details: "unimplemented" }];
    const broken = await open("project=elo");
    assert.equal(broken.state.kind, "ready");
    assert.equal(broken.failures.kind, "error");
  });
});
