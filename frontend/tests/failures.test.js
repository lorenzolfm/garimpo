import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/failures")} */
let failures;
/** @type {import("svelte").Component<any>} */
let chart;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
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
});

describe("failure cause chart", () => {
  const chartHtml = (/** @type {any} */ trend) =>
    render(chart, { props: { trend, projectSlug: "elo", onFilter: () => {} } }).body;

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
    const locals = { session: { status: "authenticated", token: "test-token" } };
    const open = (/** @type {string} */ query) =>
      load({ locals, url: new URL(`http://localhost/performance?${query}`), depends: () => {} });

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
