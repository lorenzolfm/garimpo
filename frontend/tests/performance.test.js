import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/performance")} */
let perfLib;
/** @type {typeof import("../src/lib/server/ci")} */
let ciServer;
/** @type {import("svelte").Component<any>} */
let performancePage;
/** @type {import("svelte").Component<any>} */
let performanceDashboardHost;
/** @type {import("svelte").Component<any>} */
let observabilityPage;
/** @type {import("svelte").Component<any>} */
let projectLayout;
/** @type {typeof import("svelte").createRawSnippet} */
let createRawSnippet;
/** @type {import("svelte").Component<any>} */
let trendChart;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ createRawSnippet } = await vite.ssrLoadModule("svelte"));
  perfLib = /** @type {typeof import("../src/lib/performance")} */ (
    await vite.ssrLoadModule("/src/lib/performance.ts")
  );
  ciServer = /** @type {typeof import("../src/lib/server/ci")} */ (
    await vite.ssrLoadModule("/src/lib/server/ci.ts")
  );
  trendChart = (await vite.ssrLoadModule("/src/lib/components/performance/TrendChart.svelte"))
    .default;
  performancePage = (await vite.ssrLoadModule("/src/routes/performance/+page.svelte")).default;
  performanceDashboardHost = (
    await vite.ssrLoadModule("/src/lib/components/performance/PerformanceDashboardHost.svelte")
  ).default;
  observabilityPage = (
    await vite.ssrLoadModule("/src/routes/projects/[slug]/observability/+page.svelte")
  ).default;
  projectLayout = (await vite.ssrLoadModule("/src/routes/projects/[slug]/+layout.svelte")).default;
});

after(async () => {
  await vite.close();
});

describe("performance helpers", () => {
  it("formats durations, percentages, deltas, and scopes cleanly", () => {
    assert.equal(perfLib.formatSeconds(null), "—");
    assert.equal(perfLib.formatSeconds(3.25), "3.3s");
    assert.equal(perfLib.formatSeconds(95), "1m 35s");
    assert.equal(perfLib.formatSeconds(3660), "1h 01m");
    assert.equal(perfLib.formatPercent(0.125), "12.5%");
    assert.equal(perfLib.formatDeltaPercent(100, 75, "job_duration_p95"), "-25.0%");
    assert.equal(perfLib.formatDeltaPercent(100, 120, "job_duration_p95"), "+20.0%");
    assert.equal(perfLib.formatDeltaPercent(0, 0.15, "flaky_rate"), "+15.0pp");
    assert.equal(perfLib.formatDeltaPercent(0, 45, "job_duration_p95"), "+45s");
    assert.equal(perfLib.formatDeltaPercent(0, -1, "flaky_rate"), "—");
    assert.equal(perfLib.formatScope({ kind: "project" }), "project");
    assert.equal(perfLib.formatScope({ kind: "check", name: "clippy" }), "check:clippy");
    assert.equal(perfLib.formatScope({ kind: "machine", name: "homelab-2" }), "machine:homelab-2");
    assert.equal(perfLib.parseWindowDays("7"), 7);
    assert.equal(perfLib.parseWindowDays("90"), 90);
    assert.equal(perfLib.parseWindowDays("999"), 30);
    assert.equal(perfLib.parseCheckName("nix-flake-check"), "nix-flake-check");
    assert.equal(
      perfLib.parseCheckName("checks.x86_64-linux/clippy:v1_0"),
      "checks.x86_64-linux/clippy:v1_0",
    );
    assert.equal(perfLib.parseCheckName("a".repeat(128)), "a".repeat(128));
    assert.equal(perfLib.parseCheckName("a".repeat(129)), null);
    assert.equal(perfLib.parseCheckName(null), null);
    assert.equal(perfLib.parseCheckName(""), null);
    assert.equal(perfLib.parseCheckName(" clippy"), null);
    assert.equal(perfLib.parseCheckName("-leading-dash"), null);
    assert.equal(perfLib.parseCheckName("bad check"), null);
    assert.equal(perfLib.resolveServerSelectedCheck([], "clippy"), "clippy");
    assert.equal(
      perfLib.resolveServerSelectedCheck(
        [
          {
            checkName: "clippy",
            sampleCount: 1,
            p50Seconds: 10,
            p95Seconds: 15,
            infraFailures: 0,
            codeFailures: 0,
            evaluatedCommits: 0,
            flakyCommits: 0,
            daily: [],
          },
        ],
        "missing",
      ),
      null,
    );
    assert.equal(
      perfLib.resolveActiveCheck(
        [
          {
            checkName: "slow",
            sampleCount: 1,
            p50Seconds: 50,
            p95Seconds: 80,
            infraFailures: 0,
            codeFailures: 0,
            evaluatedCommits: 0,
            flakyCommits: 0,
            daily: [],
          },
          {
            checkName: "fast",
            sampleCount: 1,
            p50Seconds: 5,
            p95Seconds: 8,
            infraFailures: 0,
            codeFailures: 0,
            evaluatedCommits: 0,
            flakyCommits: 0,
            daily: [],
          },
        ],
        "fast",
      )?.checkName,
      "fast",
    );
  });

  it("maps tracked insights onto chart date annotations", () => {
    const dates = ["2026-12-10", "2026-12-11", "2026-12-12"];
    const annotations = perfLib.buildAnnotations(
      [
        {
          id: "1",
          projectId: "1",
          metric: "job_duration_p95",
          scope: { kind: "check", name: "nix-flake-check" },
          title: "Cache rust deps",
          action: "Warm binary cache",
          baselineValue: 180,
          baselineWindowStart: "2026-11-10T00:00:00.000Z",
          baselineWindowEnd: "2026-12-10T00:00:00.000Z",
          baselineSampleCount: 40,
          thresholdRatio: 0.1,
          reflectWindowDays: 7,
          reflectMinRuns: 50,
          state: "improved",
          githubIssueNumber: 76,
          trackingStartedAt: "2026-12-11T12:00:00.000Z",
          evaluation: {
            resultValue: 90,
            windowStart: "2026-12-11T12:00:00.000Z",
            windowEnd: "2026-12-18T12:00:00.000Z",
            sampleCount: 55,
            evaluatedAt: "2026-12-18T12:00:00.000Z",
          },
          createdAt: "2026-12-10T00:00:00.000Z",
          updatedAt: "2026-12-18T12:00:00.000Z",
        },
      ],
      dates,
      ["job_duration_p50", "job_duration_p95"],
    );
    assert.equal(annotations.length, 1);
    assert.equal(annotations[0].label, "#76");
    assert.equal(annotations[0].xRatio, 0.5);
    assert.equal(annotations[0].state, "improved");
    assert.equal(annotations[0].title, "Cache rust deps");
    assert.equal(annotations[0].before, "3m 00s");
    assert.deepEqual(annotations[0].evaluation, { after: "1m 30s", delta: "-50.0%" });
  });

  it("clamps edge annotations and staggers or clusters collisions deterministically", () => {
    /** @param {number[]} ratios */
    function layout(ratios, width = 500) {
      return perfLib.layoutAnnotations(
        ratios.map((xRatio, index) => ({
          xRatio,
          insightId: String(index),
          label: `#${index}`,
          title: "Change",
          date: "2026-12-10",
          before: "12s",
          state: "open",
          evaluation: null,
        })),
        width,
      );
    }

    const edges = layout([0, 1]);
    assert.equal(edges.rowCount, 1);
    assert.deepEqual(
      edges.items.map((item) => item.leftRatio),
      [0, 1 - edges.widthRatio],
    );
    assert.equal(layout([14 / 29, 15 / 29]).rowCount, 2);

    const dense = layout([50 / 89, 53 / 89, 55 / 89]);
    assert.equal(dense.rowCount, 2);
    assert.deepEqual(
      dense.items.map((item) => item.annotations.map((ann) => ann.insightId)),
      [["0"], ["1", "2"]],
    );

    for (const width of [64, 256, 500]) {
      const crowded = layout(
        Array.from({ length: 91 }, (_, index) => index / 90),
        width,
      );
      assert.equal(crowded.items.flatMap((item) => item.annotations).length, 91);
      for (let row = 0; row < crowded.rowCount; row++) {
        let end = 0;
        for (const item of crowded.items.filter((item) => item.row === row)) {
          assert.ok(item.leftRatio >= end);
          end = item.leftRatio + crowded.widthRatio;
          assert.ok(end <= 1);
        }
      }
    }
  });

  it("uses every marker and dash combination before repeating a worker style", () => {
    const styles = Array.from({ length: 80 }, (_, index) => perfLib.workerSeriesStyle(index));
    const patterns = styles.slice(0, 16).map((s) => `${s.dashPattern}|${s.markerShape}`);
    assert.equal(new Set(patterns).size, 16);
    assert.equal(new Set(styles.map((s) => JSON.stringify(s))).size, 80);

    assert.equal(perfLib.seriesDashArray("solid"), undefined);
    assert.equal(perfLib.seriesDashArray("dashed"), "6 4");
    assert.equal(perfLib.seriesDashArray("dotted"), "2 3");
    assert.equal(perfLib.seriesDashArray("dash-dot"), "7 3 2 3");
    assert.equal(perfLib.seriesDashArray(undefined, true), "6 4");
  });

  it("shows an isolated duration sample between gaps in a 30-day chart", () => {
    const dates = Array.from(
      { length: 30 },
      (_, index) => `2026-11-${String(index + 1).padStart(2, "0")}`,
    );
    const values = dates.map((_, index) => (index === 3 ? 20 : null));
    const { body } = render(trendChart, {
      props: {
        title: "Run duration",
        subtitle: "",
        dates,
        unit: "seconds",
        series: [{ label: "p50", color: "#38bdf8", values }],
      },
    });
    assert.match(body, /left:10\.34%;top:/);
  });

  it("offers daily rows even when a duration series has no samples", () => {
    const { body } = render(trendChart, {
      props: {
        title: "Run duration",
        subtitle: "",
        dates: ["2026-12-10"],
        unit: "seconds",
        series: [{ label: "p50", color: "#38bdf8", values: [null] }],
      },
    });
    assert.match(body, /No samples in this window yet/);
    assert.match(
      body.replace(/<!--[\s\S]*?-->/g, ""),
      /aria-expanded="false"[^>]*>\s*Table\s*<\/button>/,
    );
    assert.doesNotMatch(body, /role="slider"/);
  });

  it("enforces metric-scope compatibility and builds deduplicated scope options", () => {
    assert.deepEqual(perfLib.allowedScopeKindsForMetric("worker_utilisation"), ["machine"]);
    assert.deepEqual(perfLib.allowedScopeKindsForMetric("run_duration_p50"), ["project"]);
    assert.deepEqual(perfLib.allowedScopeKindsForMetric("run_duration_p95"), ["project"]);
    assert.deepEqual(perfLib.allowedScopeKindsForMetric("job_duration_p95"), [
      "project",
      "check",
      "machine",
    ]);

    assert.equal(perfLib.metricAllowsScopeKind("worker_utilisation", "machine"), true);
    assert.equal(perfLib.metricAllowsScopeKind("worker_utilisation", "check"), false);
    assert.equal(perfLib.metricAllowsScopeKind("run_duration_p95", "project"), true);
    assert.equal(perfLib.metricAllowsScopeKind("run_duration_p95", "check"), false);

    assert.deepEqual(perfLib.parseInsightScope("project"), { kind: "project" });
    assert.deepEqual(perfLib.parseInsightScope("check:workerImage"), {
      kind: "check",
      name: "workerImage",
    });
    assert.deepEqual(perfLib.parseInsightScope("machine:homelab-2"), {
      kind: "machine",
      name: "homelab-2",
    });
    assert.equal(perfLib.parseInsightScope("invalid"), null);
    assert.equal(perfLib.parseInsightScope("check:"), null);

    const workerOpts = perfLib.buildScopeOptions(
      "worker_utilisation",
      "garimpo",
      ["workerImage"],
      ["homelab-2", "homelab-2", "mac-mini"],
    );
    assert.deepEqual(
      workerOpts.map((o) => o.value),
      ["machine:homelab-2", "machine:mac-mini"],
    );

    const runOpts = perfLib.buildScopeOptions(
      "run_duration_p95",
      "garimpo",
      ["workerImage"],
      ["homelab-2"],
    );
    assert.deepEqual(
      runOpts.map((o) => o.value),
      ["project"],
    );
  });

  it("assigns distinct non-color encodings to every insight state", () => {
    const states = perfLib.INSIGHT_STATES;
    assert.equal(states.length, 5);
    const encodings = states.map((state) => perfLib.annotationEncoding(state));
    const dashPatterns = new Set(encodings.map((encoding) => encoding.dashArray));
    const prefixes = new Set(encodings.map((encoding) => encoding.prefix));
    assert.equal(dashPatterns.size, states.length);
    assert.equal(prefixes.size, states.length);
    for (let i = 0; i < states.length; i += 1) {
      assert.equal(perfLib.annotationStroke(states[i]), encodings[i].stroke);
      assert.equal(encodings[i].label, perfLib.insightStateLabel(states[i]));
      assert.ok(Object.isFrozen(encodings[i]));
    }
    assert.throws(
      () => perfLib.annotationEncoding(/** @type {any} */ ("unexpected")),
      /unexpected insight state/,
    );
  });

  it("rejects malformed insight responses at the gRPC boundary", () => {
    assert.throws(
      () =>
        ciServer.insightView(
          /** @type {any} */ ({
            id: 1n,
            projectId: 1n,
            metric: 0,
            scope: { scope: { oneofKind: "project", project: {} } },
            title: "t",
            action: "a",
            baselineValue: 1,
            baselineSampleCount: 1,
            thresholdRatio: 0.1,
            reflectWindowDays: 7,
            reflectMinRuns: 50,
            lifecycle: { oneofKind: "open", open: {} },
          }),
        ),
      /unexpected InsightMetric/,
    );
    assert.throws(
      () =>
        ciServer.insightView(
          /** @type {any} */ ({
            id: 1n,
            projectId: 1n,
            metric: 4,
            scope: { scope: { oneofKind: "project", project: {} } },
            title: "t",
            action: "a",
            baselineValue: 1,
            baselineSampleCount: 1,
            thresholdRatio: 0.1,
            reflectWindowDays: 7,
            reflectMinRuns: 50,
            lifecycle: { oneofKind: undefined },
          }),
        ),
      /missing lifecycle/,
    );
  });
});

describe("insight creation", () => {
  it("rejects invalid fields before writing and normalizes multiline actions", async (t) => {
    const { actions } = await vite.ssrLoadModule("/src/routes/performance/+page.server.ts");
    const { control } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { Insight, InsightMetric } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/types.ts",
    );
    const fields = new URLSearchParams({
      projectSlug: "garimpo",
      metric: "job_duration_p95",
      scope: "check:bad name",
      title: "Track build",
      action: "Split build\r\nRun tests",
      thresholdPercent: "0.01",
      githubIssueNumber: "#142",
    });
    const submit = () =>
      actions.createInsight({
        request: new Request("http://localhost/performance?/createInsight", {
          method: "POST",
          body: fields,
        }),
      });
    /** @import * as Control from "../src/lib/proto/garimpo/v1/control" */
    /**
     * @param {Control.CreateInsightRequest} request
     * @param {unknown} _metadata
     * @param {unknown} _options
     * @param {import("@grpc/grpc-js").requestCallback<Control.CreateInsightResponse>} reply
     */
    function create(request, _metadata, _options, reply) {
      reply(null, {
        insight: Insight.create({
          id: 7n,
          projectId: 1n,
          title: request.title,
          action: request.action,
          metric: InsightMetric.JOB_DURATION_P95,
          scope: request.scope,
          lifecycle: { oneofKind: "open", open: { githubIssueNumber: request.githubIssueNumber } },
        }),
      });
    }
    const rpc = t.mock.method(control(), "createInsight", create);
    const invalid = await submit();
    assert.equal(invalid.status, 400);
    assert.ok(invalid.data.fieldErrors.scope);
    assert.ok(invalid.data.fieldErrors.thresholdPercent);
    fields.set("scope", "machine:bad_name");
    fields.set("thresholdPercent", "0x10");
    const malformed = await submit();
    assert.ok(malformed.data.fieldErrors.scope);
    assert.ok(malformed.data.fieldErrors.thresholdPercent);
    assert.equal(rpc.mock.callCount(), 0);

    fields.set("metric", "worker_utilisation");
    fields.set("scope", "check:build");
    fields.set("thresholdPercent", "100");
    const incompatible = await submit();
    assert.match(incompatible.data.fieldErrors.scope, /not compatible/);
    assert.equal(incompatible.data.fieldErrors.thresholdPercent, undefined);
    assert.equal(rpc.mock.callCount(), 0);

    fields.set("metric", "job_duration_p95");
    fields.set("thresholdPercent", "0.1");
    const result = await submit();
    assert.equal(result.created.id, "7");
    assert.equal(result.created.state, "open");
    assert.equal(rpc.mock.callCount(), 1);
    const [request] = rpc.mock.calls[0].arguments;
    assert.equal(request.action, "Split build\nRun tests");
    assert.equal(request.thresholdRatio, 0.001);
    assert.equal(request.githubIssueNumber, 142);
    assert.equal(request.metric?.metric.oneofKind, "jobDurationP95");
    assert.deepEqual(request.scope?.scope, { oneofKind: "checkName", checkName: "build" });
  });
});

describe("performance page", () => {
  it("renders all CI signals, homelab-2 utilisation, and before/after tracked insights", () => {
    const { body } = render(performancePage, {
      props: {
        data: {
          pageTitle: "Performance",
          windowDays: 30,
          state: {
            kind: "ready",
            selectedSlug: "garimpo",
            selectedCheck: null,
            projects: [{ id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" }],
            performance: {
              project: { id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" },
              windowStart: "2026-11-14T00:00:00.000Z",
              windowEnd: "2026-12-14T00:00:00.000Z",
              summary: {
                totalRuns: 64,
                runP50Seconds: 120,
                runP95Seconds: 420,
                queueWaitP50Seconds: 4.2,
                queueWaitP95Seconds: 18,
                totalTerminalJobs: 128,
                infraFailures: 4,
                codeFailures: 8,
                infraFailureRate: 4 / 128,
                codeFailureRate: 8 / 128,
                flakyPairs: 3,
                evaluatedPairs: 60,
                flakyRate: 0.05,
              },
              runDurationDaily: [
                { date: "2026-12-12", sampleCount: 10, p50Seconds: 140, p95Seconds: 450 },
                { date: "2026-12-13", sampleCount: 12, p50Seconds: 110, p95Seconds: 380 },
              ],
              pushToResult: ["person", "bot"].map((sender) => ({
                sender,
                daily: ["2026-12-12", "2026-12-13"].map((date) => ({
                  date,
                  sampleCount: 5,
                  resultP50Seconds: 150,
                  resultP95Seconds: 300,
                  waitingP50Seconds: 50,
                  runningP50Seconds: 100,
                })),
              })),
              checkDurationSeries: [
                {
                  checkName: "nix-flake-check",
                  sampleCount: 64,
                  p50Seconds: 115,
                  p95Seconds: 410,
                  infraFailures: 3,
                  codeFailures: 6,
                  evaluatedCommits: 40,
                  flakyCommits: 2,
                  daily: [
                    { date: "2026-12-12", sampleCount: 10, p50Seconds: 130, p95Seconds: 430 },
                    { date: "2026-12-13", sampleCount: 12, p50Seconds: 100, p95Seconds: 360 },
                  ],
                },
              ],
              queueWaitDaily: [
                { date: "2026-12-12", sampleCount: 10, p50Seconds: 5, p95Seconds: 20 },
                { date: "2026-12-13", sampleCount: 12, p50Seconds: 3.5, p95Seconds: 15 },
              ],
              workerUtilisation: [
                {
                  workerId: "7",
                  workerName: "homelab-2",
                  status: "online",
                  maxConcurrency: 4,
                  totalBusySeconds: 14400,
                  overallUtilisation: 0.42,
                  daily: [
                    {
                      date: "2026-12-12",
                      busySeconds: 7200,
                      capacitySeconds: 17280,
                      utilisation: 0.416,
                    },
                    {
                      date: "2026-12-13",
                      busySeconds: 7200,
                      capacitySeconds: 17280,
                      utilisation: 0.416,
                    },
                  ],
                },
                {
                  workerId: "2",
                  workerName: "homelab-2",
                  status: "revoked",
                  maxConcurrency: 4,
                  totalBusySeconds: 3600,
                  overallUtilisation: 0.2,
                  daily: [
                    {
                      date: "2026-12-12",
                      busySeconds: 3600,
                      capacitySeconds: 17280,
                      utilisation: 0.2,
                    },
                    {
                      date: "2026-12-13",
                      busySeconds: 0,
                      capacitySeconds: 0,
                      utilisation: 0,
                    },
                  ],
                },
              ],
              failureRateDaily: [
                {
                  date: "2026-12-12",
                  totalJobs: 20,
                  succeededJobs: 18,
                  infraFailures: 1,
                  codeFailures: 1,
                  infraFailureRate: 0.05,
                  codeFailureRate: 0.05,
                },
                {
                  date: "2026-12-13",
                  totalJobs: 20,
                  succeededJobs: 19,
                  infraFailures: 0,
                  codeFailures: 1,
                  infraFailureRate: 0,
                  codeFailureRate: 0.05,
                },
              ],
              flakyRateDaily: [
                { date: "2026-12-12", evaluatedPairs: 10, flakyPairs: 1, flakyRate: 0.1 },
                { date: "2026-12-13", evaluatedPairs: 12, flakyPairs: 0, flakyRate: 0 },
              ],
              flakyChecks: [
                {
                  checkName: "nix-flake-check",
                  evaluatedCommits: 40,
                  flakyCommits: 2,
                  flakyRate: 0.05,
                },
              ],
              insights: [
                {
                  id: "9",
                  projectId: "1",
                  metric: "job_duration_p95",
                  scope: { kind: "check", name: "nix-flake-check" },
                  title: "Split flake check into per-check jobs",
                  action: "Run clippy and nextest in parallel on homelab-2",
                  baselineValue: 410,
                  baselineWindowStart: "2026-11-12T00:00:00.000Z",
                  baselineWindowEnd: "2026-12-12T00:00:00.000Z",
                  baselineSampleCount: 50,
                  thresholdRatio: 0.1,
                  reflectWindowDays: 7,
                  reflectMinRuns: 50,
                  state: "improved",
                  githubIssueNumber: 74,
                  trackingStartedAt: "2026-12-12T10:00:00.000Z",
                  evaluation: {
                    resultValue: 205,
                    windowStart: "2026-12-12T10:00:00.000Z",
                    windowEnd: "2026-12-19T10:00:00.000Z",
                    sampleCount: 55,
                    evaluatedAt: "2026-12-19T10:00:00.000Z",
                  },
                  createdAt: "2026-12-11T00:00:00.000Z",
                  updatedAt: "2026-12-19T10:00:00.000Z",
                },
              ],
            },
          },
        },
      },
    });

    assert.match(body, /Performance/);
    assert.match(body, /Run duration \(p50 \/ p95\)/);
    assert.match(body, /Queue wait \(p50 \/ p95\)/);
    assert.match(body, /Push to result: people/);
    assert.match(body, /Push to result: bots/);
    assert.match(body, /waiting p50/);
    assert.match(body, /Failure rate: infrastructure vs code/);
    assert.match(body, /Flaky checks rate/);
    assert.match(body, /nix-flake-check/);
    assert.match(body, /homelab-2/);
    assert.match(body, /homelab-2 \(revoked #2\)/);
    assert.match(body, /42\.0%/);
    assert.match(body, /Split flake check into per-check jobs/);
    assert.match(body, /improved/);
    assert.match(body, /#74/);
    assert.match(body, /6m 50s/);
    assert.match(body, /3m 25s/);
    assert.match(body, /-50\.0%/);
    assert.match(body, /data-annotation="9"/);
    assert.match(body, /href="\/runs\?project=garimpo"/);
    assert.match(body, /href="\/projects"/);
    assert.match(body, /href="\/machines"/);
    assert.match(body, /New insight/);
    assert.doesNotMatch(body, /garimpo admin insight create/);
    assert.doesNotMatch(body, /role="img"/);
    assert.doesNotMatch(body, /<svg[^>]*>[\s\S]*?<title>/);
    assert.match(body, /aria-hidden="true"/);
    assert.match(body, /aria-live="polite"/);
    assert.match(body, /role="slider"/);
    assert.match(body, /data-y-axis/);
    assert.match(body, /data-x-axis/);
    assert.match(body, /data-chart-readout/);
    assert.match(
      body.replace(/<!--[\s\S]*?-->/g, ""),
      /aria-expanded="false"[^>]*>\s*Table\s*<\/button>/,
    );
    assert.match(body, /IMP #74/);
    assert.match(body, /IMP improved/);
    assert.match(body, /stroke-dasharray="6 2"/);
  });

  it("renders distinct non-color annotation encodings for multiple insight states", () => {
    const { body } = render(trendChart, {
      props: {
        title: "Queue wait (p50 / p95)",
        subtitle: "Daily queue wait",
        dates: ["2026-12-12", "2026-12-13"],
        unit: "seconds",
        series: [
          {
            label: "p50",
            color: "#34d399",
            values: [5, null],
            dashPattern: "solid",
            markerShape: "circle",
          },
          {
            label: "p95",
            color: "#f59e0b",
            values: [20, 15],
            dashPattern: "dashed",
            markerShape: "diamond",
          },
        ],
        annotations: [
          {
            insightId: "1",
            date: "2026-12-12",
            xRatio: 0,
            label: "#10",
            title: "Add warm runner pool",
            before: "20s",
            state: "improved",
            evaluation: { after: "15s", delta: "-25.0%" },
          },
          {
            insightId: "2",
            date: "2026-12-13",
            xRatio: 1,
            label: "#11",
            title: "Increase concurrency",
            before: "5.0s",
            state: "tracking",
            evaluation: null,
          },
        ],
      },
    });

    assert.match(body, /IMP #10/);
    assert.match(body, /TRK #11/);
    assert.match(body, /<span class="sr-only">\(improved\)<\/span>/);
    assert.match(body, /<span class="sr-only">\(tracking\)<\/span>/);
    assert.match(body, /IMP improved/);
    assert.match(body, /TRK tracking/);
    assert.match(body, /stroke-dasharray="6 2"/);
    assert.match(body, /stroke-dasharray="6 2 2 2"/);
  });

  it("renders unknown project fallback banner and all 16 selectable checks", () => {
    const sixteenChecks = Array.from({ length: 16 }, (_, idx) => ({
      checkName: `check-${idx + 1}`,
      sampleCount: 100 - idx,
      p50Seconds: 60 + idx,
      p95Seconds: 120 + idx * 5,
      infraFailures: 0,
      codeFailures: 1,
      evaluatedCommits: 20,
      flakyCommits: 0,
      daily: [{ date: "2026-12-13", sampleCount: 10, p50Seconds: 60, p95Seconds: 120 }],
    }));

    const { body } = render(performancePage, {
      props: {
        data: {
          pageTitle: "Performance",
          windowDays: 30,
          state: {
            kind: "ready",
            selectedSlug: "garimpo",
            unknownRequestedSlug: "nonexistent",
            selectedCheck: null,
            projects: [{ id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" }],
            performance: {
              project: { id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" },
              windowStart: "2026-11-14T00:00:00.000Z",
              windowEnd: "2026-12-14T00:00:00.000Z",
              summary: {
                totalRuns: 10,
                runP50Seconds: 100,
                runP95Seconds: 200,
                queueWaitP50Seconds: 2,
                queueWaitP95Seconds: 8,
                totalTerminalJobs: 160,
                infraFailures: 0,
                codeFailures: 2,
                infraFailureRate: 0,
                codeFailureRate: 2 / 160,
                flakyPairs: 0,
                evaluatedPairs: 10,
                flakyRate: 0,
              },
              runDurationDaily: [],
              checkDurationSeries: sixteenChecks,
              queueWaitDaily: [],
              workerUtilisation: [],
              failureRateDaily: [],
              flakyRateDaily: [],
              flakyChecks: [],
              insights: [],
            },
          },
        },
      },
    });

    assert.match(body, /Project 'nonexistent' not found\. Showing/);
    assert.match(body, /garimpo/);
    assert.match(body, /data-check-row="check-1"/);
    assert.match(body, /data-check-row="check-9"/);
    assert.match(body, /data-check-row="check-16"/);
  });

  it("renders all checks beyond 8 in the selector and activates selectedCheck on SSR", () => {
    const checks = Array.from({ length: 10 }, (_, idx) => ({
      checkName: `check-${idx + 1}`,
      sampleCount: 10,
      p50Seconds: 100 - idx * 5,
      p95Seconds: 200 - idx * 10,
      infraFailures: 0,
      codeFailures: 0,
      evaluatedCommits: 10,
      flakyCommits: 0,
      daily: [{ date: "2026-12-13", sampleCount: 10, p50Seconds: 50, p95Seconds: 90 }],
    }));

    const { body } = render(performancePage, {
      props: {
        data: {
          pageTitle: "Performance",
          windowDays: 30,
          state: {
            kind: "ready",
            selectedSlug: "garimpo",
            selectedCheck: "check-10",
            projects: [{ id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" }],
            performance: {
              project: { id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" },
              windowStart: "2026-11-14T00:00:00.000Z",
              windowEnd: "2026-12-14T00:00:00.000Z",
              summary: {
                totalRuns: 10,
                runP50Seconds: 100,
                runP95Seconds: 200,
                queueWaitP50Seconds: 2,
                queueWaitP95Seconds: 5,
                totalTerminalJobs: 100,
                infraFailures: 0,
                codeFailures: 0,
                infraFailureRate: 0,
                codeFailureRate: 0,
                flakyPairs: 0,
                evaluatedPairs: 10,
                flakyRate: 0,
              },
              runDurationDaily: [],
              checkDurationSeries: checks,
              queueWaitDaily: [],
              workerUtilisation: [],
              failureRateDaily: [],
              flakyRateDaily: [],
              flakyChecks: [],
              insights: [],
            },
          },
        },
      },
    });

    assert.match(body, /aria-label="Check"/);
    assert.match(body, /check-10 \(10 of 10\)/);
    assert.match(body, /Job duration: check-10/);
    const markup = body.replace(/<!--[\s\S]*?-->/g, "");
    assert.match(markup, /aria-pressed="true"[^>]*>check-10</);
    assert.match(markup, /aria-pressed="false"[^>]*>check-1</);
  });

  it("preserves project and window controls on performance_error with alert and Retry", () => {
    const { body } = render(performancePage, {
      props: {
        data: {
          pageTitle: "Performance",
          windowDays: 14,
          state: {
            kind: "performance_error",
            selectedSlug: "42",
            selectedCheck: "clippy",
            projects: [
              { id: "1", slug: "42", repository: "lorenzolfm/garimpo" },
              { id: "2", slug: "lune", repository: "lorenzolfm/lune" },
            ],
            problem: "garimpo is unreachable",
          },
        },
      },
    });

    assert.match(body, /href="\/runs\?project=1"/);
    assert.match(body, /aria-label="Project"/);
    assert.match(body, /aria-label="Time window"/);
    assert.match(body, /role="alert"/);
    assert.match(body, /Could not load performance data: garimpo is unreachable/);
    assert.match(body, /Retry/);
    assert.doesNotMatch(body, /No projects registered yet/);
  });

  it("hides project controls on projects_error and renders empty state on empty", () => {
    const { body: errBody } = render(performancePage, {
      props: {
        data: {
          pageTitle: "Performance",
          windowDays: 30,
          state: {
            kind: "projects_error",
            problem: "control plane down",
          },
        },
      },
    });

    assert.doesNotMatch(errBody, /aria-label="Project"/);
    assert.match(errBody, /role="alert"/);
    assert.match(errBody, /Could not load performance data: control plane down/);
    assert.match(errBody, /Retry/);

    const { body: emptyBody } = render(performancePage, {
      props: {
        data: {
          pageTitle: "Performance",
          windowDays: 30,
          state: { kind: "empty" },
        },
      },
    });

    assert.doesNotMatch(emptyBody, /aria-label="Project"/);
    assert.doesNotMatch(emptyBody, /role="alert"/);
    assert.match(emptyBody, /No projects registered yet/);
  });

  it("formats mutation_cluster_survivors count metrics and deltas", () => {
    assert.equal(perfLib.isCountMetric("mutation_cluster_survivors"), true);
    assert.equal(perfLib.isRatioMetric("mutation_cluster_survivors"), false);
    assert.deepEqual(perfLib.allowedScopeKindsForMetric("mutation_cluster_survivors"), ["project"]);
    assert.equal(perfLib.metricLabel("mutation_cluster_survivors"), "Mutation cluster survivors");
    assert.equal(perfLib.formatMetricValue("mutation_cluster_survivors", 6), "6 survivors");
    assert.equal(perfLib.formatMetricValue("mutation_cluster_survivors", 1), "1 survivor");
    assert.equal(perfLib.formatMetricValue("mutation_cluster_survivors", 0), "0 survivors");
    assert.equal(perfLib.formatDeltaPercent(6, 0, "mutation_cluster_survivors"), "-100.0%");
    assert.equal(perfLib.formatDeltaPercent(0, 3, "mutation_cluster_survivors"), "+3");
  });

  it("renders a Track button on TrendChart only when onTrack is provided", () => {
    const baseProps = {
      title: "Run duration (p50 / p95)",
      subtitle: "Daily completed runs",
      dates: ["2026-12-12", "2026-12-13"],
      unit: "seconds",
      series: [{ label: "p50", color: "#38bdf8", values: [120, 100] }],
    };

    const { body: withoutTrack } = render(trendChart, { props: baseProps });
    assert.doesNotMatch(withoutTrack, /aria-label="Track insight for/);

    const { body: withTrack } = render(trendChart, {
      props: { ...baseProps, onTrack: () => {} },
    });
    assert.match(
      withTrack.replace(/<!--[\s\S]*?-->/g, ""),
      new RegExp(
        '<button[^>]*type="button"[^>]*' +
          'aria-label="Track insight for Run duration \\(p50 / p95\\)"[^>]*>\\s*Track\\s*</button>',
      ),
    );
  });

  it("maps every insight state to a semantic StatusTone", () => {
    assert.equal(perfLib.insightStateTone("improved"), "ok");
    assert.equal(perfLib.insightStateTone("worse"), "error");
    assert.equal(perfLib.insightStateTone("tracking"), "info");
    assert.equal(perfLib.insightStateTone("no_change"), "neutral");
    assert.equal(perfLib.insightStateTone("open"), "warning");
  });

  it("links tracked insights to the inbox and to the page of each one", () => {
    const { body } = render(performancePage, {
      props: {
        data: {
          pageTitle: "Performance",
          windowDays: 30,
          state: {
            kind: "ready",
            selectedSlug: "garimpo",
            selectedCheck: "workerImage",
            projects: [{ id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" }],
            performance: {
              project: { id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" },
              windowStart: "2026-11-14T00:00:00.000Z",
              windowEnd: "2026-12-14T00:00:00.000Z",
              summary: {
                totalRuns: 10,
                runP50Seconds: 100,
                runP95Seconds: 200,
                queueWaitP50Seconds: 2,
                queueWaitP95Seconds: 5,
                totalTerminalJobs: 100,
                infraFailures: 1,
                codeFailures: 2,
                infraFailureRate: 0.01,
                codeFailureRate: 0.02,
                flakyPairs: 1,
                evaluatedPairs: 18,
                flakyRate: 1 / 18,
              },
              runDurationDaily: [],
              checkDurationSeries: [
                {
                  checkName: "workerImage",
                  sampleCount: 42,
                  p50Seconds: 108,
                  p95Seconds: 192,
                  infraFailures: 1,
                  codeFailures: 2,
                  flakyCommits: 1,
                  evaluatedCommits: 18,
                  daily: [],
                },
              ],
              queueWaitDaily: [],
              workerUtilisation: [
                {
                  workerId: "w-1",
                  workerName: "builder-01",
                  status: "online",
                  maxConcurrency: 4,
                  totalBusySeconds: 3600,
                  overallUtilisation: 0.5,
                  daily: [],
                },
              ],
              failureRateDaily: [],
              flakyRateDaily: [],
              flakyChecks: [],
              insights: [
                {
                  id: "42",
                  projectId: "1",
                  metric: "job_duration_p95",
                  scope: { kind: "check", name: "workerImage" },
                  title: "Pre-warm workerImage closure in Attic cache",
                  action: "Push base runtime closure to local binary cache.",
                  baselineValue: 268,
                  baselineWindowStart: "2026-11-01T00:00:00.000Z",
                  baselineWindowEnd: "2026-12-01T00:00:00.000Z",
                  baselineSampleCount: 30,
                  thresholdRatio: 0.1,
                  reflectWindowDays: 7,
                  reflectMinRuns: 50,
                  createdAt: "2026-12-01T00:00:00.000Z",
                  updatedAt: "2026-12-10T00:00:00.000Z",
                  state: "improved",
                  githubIssueNumber: 142,
                  trackingStartedAt: "2026-12-02T00:00:00.000Z",
                  evaluation: {
                    resultValue: 192,
                    sampleCount: 42,
                    evaluatedAt: "2026-12-10T00:00:00.000Z",
                  },
                },
              ],
            },
          },
        },
      },
    });

    assert.match(body, /<caption[^>]*>\s*Check performance summary\s*<\/caption>/);
    assert.match(body, /<caption[^>]*>\s*Worker utilisation summary\s*<\/caption>/);
    assert.match(body, /data-check-row="workerImage"/);
    assert.match(body, /data-selected="true"/);
    assert.match(body, /href="\/inbox\?project=garimpo&amp;kind=insight"/);
    assert.match(body, /View all in the inbox/);
    assert.match(body, /href="\/inbox\/insight\/42"/);
    assert.match(body, /Open in the inbox/);
    assert.match(body, /border-status-ok-border bg-status-ok-bg text-status-ok-text/);
  });

  it("links /machines in CreateInsightDrawer when no workers are enrolled", async () => {
    const { default: CreateInsightDrawer } = await vite.ssrLoadModule(
      "/src/lib/components/performance/CreateInsightDrawer.svelte",
    );
    const { body } = render(CreateInsightDrawer, {
      props: {
        projectSlug: "garimpo",
        checkNames: ["workerImage"],
        machineNames: [],
        initialMetric: "worker_utilisation",
        initialScope: "",
        onclose: () => {},
      },
    });

    assert.match(body, /role="status"/);
    assert.match(
      body,
      /border-status-warning-border bg-status-warning-bg text-status-warning-text/,
    );
    assert.match(body, /<a[^>]*href="\/machines"[^>]*>\/machines<\/a>/);
    const threshold = body.match(/<input[^>]*name="thresholdPercent"[^>]*>/)?.[0];
    assert.ok(threshold);
    assert.match(threshold, /type="number"/);
    assert.match(threshold, /value="10"/);
    assert.match(threshold, /min="0\.1"/);
    assert.match(threshold, /step="any"/);
    assert.match(body, /type="hidden"[^>]*name="projectSlug"[^>]*value="garimpo"/);
  });
});

describe("project observability route and layout", () => {
  it("renders project section tabs and Runs, Schedule, Insights header links", () => {
    const child = createRawSnippet(() => ({ render: () => "<div>child</div>" }));
    const context = new Map([
      ["__request__", { page: { route: { id: "/projects/[slug]/observability" } } }],
    ]);
    const { body } = render(projectLayout, {
      context,
      props: {
        data: {
          project: {
            id: "1",
            publicId: "prj_01",
            slug: "garimpo",
            repository: "lorenzolfm/garimpo",
            defaultBranch: "main",
            visibility: "public",
            enabled: true,
            mode: "gate",
          },
          fuzzTargetCount: 0,
          unacknowledgedCrashCount: 0,
        },
        children: child,
      },
    });

    assert.match(
      body,
      /href="\/runs\?project=garimpo"[^>]*>(?:<!--.*?-->|\s)*Runs(?:<!--.*?-->|\s)*<\/a>/,
    );
    assert.match(
      body,
      new RegExp(
        'href="/schedule\\?project=garimpo&amp;book=0"[^>]*>' +
          "(?:<!--.*?-->|\\s)*Schedule(?:<!--.*?-->|\\s)*</a>",
      ),
    );
    assert.match(
      body,
      /href="\/inbox\?project=garimpo"[^>]*>(?:<!--.*?-->|\s)*Inbox(?:<!--.*?-->|\s)*<\/a>/,
    );
    assert.match(body, /href="\/projects\/garimpo"[^>]*>\s*Overview\s*<\/a>/);
    assert.match(body, /href="\/projects\/garimpo\/fuzzing"[^>]*>[\s\S]*?Fuzzing/);
    assert.match(body, /href="\/projects\/garimpo\/mutants"[^>]*>\s*Mutants\s*<\/a>/);
    assert.match(
      body,
      new RegExp(
        'href="/projects/garimpo/observability"[^>]*' +
          'aria-current="page"[^>]*>\\s*Observability\\s*</a>',
      ),
    );
  });

  it("loads project telemetry via GetProjectPerformance and handles errors", async (t) => {
    const { load } = await vite.ssrLoadModule(
      "/src/routes/projects/[slug]/observability/+page.server.ts",
    );
    const { control, observability } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { GetProjectPerformanceResponse } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/control.ts",
    );
    const { GetObservabilityResponse } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/observability.ts",
    );

    t.mock.method(
      observability(),
      "getObservability",
      (
        /** @type {any} */ _request,
        /** @type {unknown} */ _metadata,
        /** @type {unknown} */ _options,
        /** @type {any} */ reply,
      ) => {
        reply(
          null,
          GetObservabilityResponse.create({
            projectPublicId: "01900000-0000-7000-8000-000000000001",
            projectSlug: "garimpo",
            probes: [],
          }),
        );
      },
    );

    /** @type {any} */
    let capturedRequest = null;
    const rpc = t.mock.method(
      control(),
      "getProjectPerformance",
      (
        /** @type {any} */ request,
        /** @type {unknown} */ _metadata,
        /** @type {unknown} */ _options,
        /** @type {any} */ reply,
      ) => {
        capturedRequest = request;
        reply(
          null,
          GetProjectPerformanceResponse.create({
            project: {
              id: 42n,
              slug: "garimpo",
              githubOwner: "lorenzolfm",
              githubRepo: "garimpo",
            },
            checkDurationSeries: [{ checkName: "clippy", sampleCount: 5 }],
          }),
        );
      },
    );

    /** @type {string[]} */
    const deps = [];
    const result = await load({
      params: { slug: "garimpo" },
      locals: { session: null },
      parent: async () => ({ project: { id: "42", slug: "garimpo" } }),
      url: new URL("http://localhost/projects/garimpo/observability?days=14&check=clippy"),
      depends: (/** @type {string} */ key) => deps.push(key),
    });

    assert.deepEqual(deps, ["garimpo:project-observability"]);
    assert.equal(rpc.mock.callCount(), 1);
    assert.equal(capturedRequest.projectId, 42n);
    assert.equal(capturedRequest.windowDays, 14);
    assert.equal(result.pageTitle, "garimpo · Observability");
    assert.equal(result.canManage, false);
    assert.equal(result.observability, null);
    assert.deepEqual(result.probes, []);
    assert.equal(result.windowDays, 14);
    assert.equal(result.state.kind, "ready");
    assert.equal(result.state.selectedCheck, "clippy");

    t.mock.method(
      control(),
      "getProjectPerformance",
      (
        /** @type {any} */ _request,
        /** @type {unknown} */ _metadata,
        /** @type {unknown} */ _options,
        /** @type {any} */ reply,
      ) => {
        reply({ code: 14, details: "backend unavailable" });
      },
    );

    const errResult = await load({
      params: { slug: "garimpo" },
      locals: { session: null },
      parent: async () => ({ project: { id: "42", slug: "garimpo" } }),
      url: new URL("http://localhost/projects/garimpo/observability?days=7"),
      depends: () => {},
    });

    assert.equal(errResult.state.kind, "performance_error");
    assert.equal(
      errResult.state.problem,
      "Control plane is temporarily unavailable. Please try again.",
    );
  });

  it("shares identical createInsight validation and gRPC errors with /performance", async (t) => {
    const perfServer = await vite.ssrLoadModule("/src/routes/performance/+page.server.ts");
    const obsServer = await vite.ssrLoadModule(
      "/src/routes/projects/[slug]/observability/+page.server.ts",
    );
    const { control } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");

    const invalidFields = new URLSearchParams({
      projectSlug: "garimpo",
      metric: "worker_utilisation",
      scope: "check:clippy",
      title: "",
      action: "",
      thresholdPercent: "0.01",
    });

    const perfInvalid = await perfServer.actions.createInsight({
      request: new Request("http://localhost/performance?/createInsight", {
        method: "POST",
        body: invalidFields,
      }),
    });
    const obsInvalid = await obsServer.actions.createInsight({
      params: { slug: "garimpo" },
      request: new Request("http://localhost/projects/garimpo/observability?/createInsight", {
        method: "POST",
        body: invalidFields,
      }),
    });
    assert.deepEqual(obsInvalid, perfInvalid);

    t.mock.method(
      control(),
      "createInsight",
      (
        /** @type {any} */ _request,
        /** @type {unknown} */ _metadata,
        /** @type {unknown} */ _options,
        /** @type {any} */ reply,
      ) => {
        reply({ code: 3, details: "invalid insight target" });
      },
    );

    const validFields = new URLSearchParams({
      projectSlug: "garimpo",
      metric: "run_duration_p95",
      scope: "project",
      title: "Speed up builds",
      action: "Enable attic cache",
    });

    const perfErr = await perfServer.actions.createInsight({
      request: new Request("http://localhost/performance?/createInsight", {
        method: "POST",
        body: validFields,
      }),
    });
    const obsErr = await obsServer.actions.createInsight({
      params: { slug: "garimpo" },
      request: new Request("http://localhost/projects/garimpo/observability?/createInsight", {
        method: "POST",
        body: validFields,
      }),
    });
    assert.deepEqual(obsErr, perfErr);
    assert.equal(obsErr.status, 400);
    assert.equal(obsErr.data.problem, "Invalid insight target.");
  });

  it("pins createInsight to the route project", async (t) => {
    const { actions } = await vite.ssrLoadModule(
      "/src/routes/projects/[slug]/observability/+page.server.ts",
    );
    const { control } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    /** @type {string[]} */
    const requestedSlugs = [];
    t.mock.method(
      control(),
      "createInsight",
      (
        /** @type {any} */ request,
        /** @type {unknown} */ _metadata,
        /** @type {unknown} */ _options,
        /** @type {any} */ reply,
      ) => {
        requestedSlugs.push(request.projectSlug);
        reply({ code: 3, details: "invalid insight target" });
      },
    );
    const submit = (/** @type {Record<string, string>} */ project) =>
      actions.createInsight({
        params: { slug: "garimpo" },
        request: new Request("http://localhost/projects/garimpo/observability?/createInsight", {
          method: "POST",
          body: new URLSearchParams({
            ...project,
            metric: "run_duration_p95",
            scope: "project",
            title: "Speed up builds",
            action: "Enable the cache",
          }),
        }),
      });

    const mismatch = await submit({ projectSlug: "other" });
    assert.equal(mismatch.status, 400);
    assert.equal(mismatch.data.problem, "Submitted project does not match this page.");
    assert.deepEqual(requestedSlugs, []);

    await submit({});
    assert.deepEqual(requestedSlugs, ["garimpo"]);
  });

  it("renders charts with Track buttons, tables, insights, and error state", () => {
    const project = {
      id: "1",
      publicId: "prj_01",
      slug: "garimpo",
      repository: "lorenzolfm/garimpo",
      defaultBranch: "main",
      visibility: "public",
      enabled: true,
      mode: "gate",
    };

    const { body } = render(observabilityPage, {
      props: {
        data: {
          pageTitle: "garimpo · Observability",
          project,
          canManage: false,
          dataSources: null,
          feeds: [],
          feedsProblem: null,
          observability: null,
          probes: [],
          windowDays: 30,
          state: {
            kind: "ready",
            selectedCheck: "clippy",
            performance: {
              project: { id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" },
              windowStart: "2026-11-14T00:00:00.000Z",
              windowEnd: "2026-12-14T00:00:00.000Z",
              summary: {
                totalRuns: 24,
                runP50Seconds: 90,
                runP95Seconds: 240,
                queueWaitP50Seconds: 3,
                queueWaitP95Seconds: 12,
                totalTerminalJobs: 48,
                infraFailures: 1,
                codeFailures: 2,
                infraFailureRate: 1 / 48,
                codeFailureRate: 2 / 48,
                flakyPairs: 1,
                evaluatedPairs: 20,
                flakyRate: 0.05,
              },
              runDurationDaily: [
                { date: "2026-12-12", sampleCount: 8, p50Seconds: 95, p95Seconds: 250 },
              ],
              checkDurationSeries: [
                {
                  checkName: "clippy",
                  sampleCount: 24,
                  p50Seconds: 45,
                  p95Seconds: 120,
                  infraFailures: 1,
                  codeFailures: 2,
                  evaluatedCommits: 20,
                  flakyCommits: 1,
                  daily: [{ date: "2026-12-12", sampleCount: 8, p50Seconds: 45, p95Seconds: 120 }],
                },
              ],
              queueWaitDaily: [
                { date: "2026-12-12", sampleCount: 8, p50Seconds: 3, p95Seconds: 12 },
              ],
              workerUtilisation: [
                {
                  workerId: "7",
                  workerName: "homelab-2",
                  status: "online",
                  maxConcurrency: 4,
                  totalBusySeconds: 7200,
                  overallUtilisation: 0.35,
                  daily: [
                    {
                      date: "2026-12-12",
                      busySeconds: 7200,
                      capacitySeconds: 20571,
                      utilisation: 0.35,
                    },
                  ],
                },
              ],
              failureRateDaily: [
                {
                  date: "2026-12-12",
                  totalJobs: 16,
                  succeededJobs: 15,
                  infraFailures: 0,
                  codeFailures: 1,
                  infraFailureRate: 0,
                  codeFailureRate: 1 / 16,
                },
              ],
              flakyRateDaily: [
                { date: "2026-12-12", evaluatedPairs: 10, flakyPairs: 1, flakyRate: 0.1 },
              ],
              flakyChecks: [],
              insights: [],
            },
          },
        },
      },
    });

    assert.match(body, /aria-label="Time window"/);
    assert.match(body, /aria-label="Track insight for Run duration \(p50 \/ p95\)"/);
    assert.match(body, /aria-label="Track insight for Queue wait \(p50 \/ p95\)"/);
    assert.match(body, /aria-label="Track insight for Failure rate: infrastructure vs code"/);
    assert.match(body, /aria-label="Track insight for Flaky checks rate"/);
    assert.match(body, /aria-label="Track insight for Job duration: clippy"/);
    assert.match(body, /aria-label="Track insight for Worker utilisation per machine"/);
    assert.match(body, /data-check-row="clippy"/);
    assert.match(body, /homelab-2/);
    assert.match(body, /New insight/);

    const { body: errBody } = render(observabilityPage, {
      props: {
        data: {
          pageTitle: "garimpo · Observability",
          project,
          canManage: false,
          dataSources: null,
          feeds: [],
          feedsProblem: null,
          observability: null,
          probes: [],
          windowDays: 14,
          state: {
            kind: "performance_error",
            selectedCheck: null,
            problem: "timeout",
          },
        },
      },
    });

    assert.match(errBody, /aria-label="Time window"/);
    assert.match(errBody, /role="alert"/);
    assert.match(errBody, /Could not load performance data: timeout/);
    assert.match(errBody, /Retry/);
  });

  it("adopts shared UI primitives, keyboard row actions, and 36px TrendChart controls", () => {
    const stripComments = (/** @type {string} */ html) => html.replace(/<!--[\s\S]*?-->/g, "");
    const { body: emptyProjectsBody } = render(performancePage, {
      props: {
        data: {
          pageTitle: "Performance",
          windowDays: 30,
          state: { kind: "empty" },
        },
      },
    });
    const emptyProjectsHtml = stripComments(emptyProjectsBody);
    assert.match(emptyProjectsHtml, /<h1[^>]*id="page-title"[^>]*>\s*Performance\s*<\/h1>/);
    assert.match(emptyProjectsHtml, /aria-labelledby="page-title"/);
    assert.match(
      emptyProjectsHtml,
      /<section[^>]*surface-card[^>]*>\s*<div[^>]*>\s*<p[^>]*>No projects registered yet/,
    );
    assert.match(
      emptyProjectsHtml,
      /<a[^>]*href="\/projects"[^>]*rounded-control[^>]*>\s*Manage projects\s*<\/a>/,
    );

    const { body: emptySectionsBody } = render(performancePage, {
      props: {
        data: {
          pageTitle: "Performance",
          windowDays: 30,
          state: {
            kind: "ready",
            selectedSlug: "garimpo",
            selectedCheck: null,
            projects: [{ id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" }],
            performance: {
              project: { id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" },
              windowStart: "2026-11-14T00:00:00.000Z",
              windowEnd: "2026-12-14T00:00:00.000Z",
              summary: {
                totalRuns: 0,
                runP50Seconds: null,
                runP95Seconds: null,
                queueWaitP50Seconds: null,
                queueWaitP95Seconds: null,
                totalTerminalJobs: 0,
                infraFailures: 0,
                codeFailures: 0,
                infraFailureRate: 0,
                codeFailureRate: 0,
                flakyPairs: 0,
                evaluatedPairs: 0,
                flakyRate: 0,
              },
              runDurationDaily: [],
              checkDurationSeries: [],
              queueWaitDaily: [],
              workerUtilisation: [],
              failureRateDaily: [],
              flakyRateDaily: [],
              flakyChecks: [],
              insights: [],
            },
          },
        },
      },
    });
    const emptySectionsHtml = stripComments(emptySectionsBody);
    assert.doesNotMatch(emptySectionsHtml, /surface-card[^"]*border-border-default/);
    assert.match(emptySectionsHtml, /<div[^>]*surface-card[^>]*>\s*<p[^>]*>\s*No completed checks/);
    assert.match(
      emptySectionsHtml,
      /<div[^>]*surface-card[^>]*>\s*<p[^>]*>\s*No enrolled machines found\./,
    );
    assert.match(emptySectionsHtml, /<div[^>]*surface-card[^>]*>\s*<p[^>]*>\s*No tracked insights/);

    const { body: readyBody } = render(performancePage, {
      props: {
        data: {
          pageTitle: "Performance",
          windowDays: 30,
          state: {
            kind: "ready",
            selectedSlug: "garimpo",
            selectedCheck: "clippy",
            projects: [{ id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" }],
            performance: {
              project: { id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" },
              windowStart: "2026-11-14T00:00:00.000Z",
              windowEnd: "2026-12-14T00:00:00.000Z",
              summary: {
                totalRuns: 10,
                runP50Seconds: 90,
                runP95Seconds: 180,
                queueWaitP50Seconds: 5,
                queueWaitP95Seconds: 15,
                totalTerminalJobs: 20,
                infraFailures: 0,
                codeFailures: 1,
                infraFailureRate: 0,
                codeFailureRate: 0.05,
                flakyPairs: 0,
                evaluatedPairs: 10,
                flakyRate: 0,
              },
              runDurationDaily: [
                { date: "2026-12-12", sampleCount: 5, p50Seconds: 90, p95Seconds: 180 },
                { date: "2026-12-13", sampleCount: 5, p50Seconds: 85, p95Seconds: 170 },
              ],
              checkDurationSeries: [
                {
                  checkName: "clippy",
                  sampleCount: 10,
                  p50Seconds: 40,
                  p95Seconds: 80,
                  infraFailures: 0,
                  codeFailures: 1,
                  evaluatedCommits: 10,
                  flakyCommits: 0,
                  daily: [
                    { date: "2026-12-12", sampleCount: 5, p50Seconds: 40, p95Seconds: 80 },
                    { date: "2026-12-13", sampleCount: 5, p50Seconds: 38, p95Seconds: 76 },
                  ],
                },
                {
                  checkName: "nextest",
                  sampleCount: 10,
                  p50Seconds: 50,
                  p95Seconds: 100,
                  infraFailures: 0,
                  codeFailures: 0,
                  evaluatedCommits: 10,
                  flakyCommits: 0,
                  daily: [
                    { date: "2026-12-12", sampleCount: 5, p50Seconds: 50, p95Seconds: 100 },
                    { date: "2026-12-13", sampleCount: 5, p50Seconds: 48, p95Seconds: 95 },
                  ],
                },
              ],
              queueWaitDaily: [],
              workerUtilisation: [],
              failureRateDaily: [],
              flakyRateDaily: [],
              flakyChecks: [],
              insights: [],
            },
          },
        },
      },
    });
    const markup = stripComments(readyBody);
    const checkRowTags = markup.match(/<tr[^>]*data-check-row="[^"]+"[^>]*>/g) ?? [];
    assert.equal(checkRowTags.length, 2);
    for (const tag of checkRowTags) {
      assert.doesNotMatch(tag, /cursor-pointer/);
    }
    const dashboard = new URL(
      "../src/lib/components/performance/PerformanceDashboard.svelte",
      import.meta.url,
    );
    assert.doesNotMatch(readFileSync(dashboard, "utf8"), /<tr\b[^>]*\bonclick\s*=/);
    assert.match(
      markup,
      new RegExp(
        '<button[^>]*aria-pressed="true"[^>]*' +
          'aria-label="Inspect clippy"[^>]*>\\s*Inspect\\s*</button>',
      ),
    );
    assert.match(
      markup,
      new RegExp(
        '<button[^>]*aria-pressed="false"[^>]*' +
          'aria-label="Inspect nextest"[^>]*>\\s*Inspect\\s*</button>',
      ),
    );
    assert.match(markup, /<button[^>]*aria-label="Track clippy"[^>]*>\s*Track\s*<\/button>/);

    const { body: chartBody } = render(trendChart, {
      props: {
        title: "Run duration (p50 / p95)",
        subtitle: "Daily runs",
        dates: ["2026-12-12", "2026-12-13"],
        unit: "seconds",
        series: [{ label: "p50", color: "#38bdf8", values: [90, 80] }],
        annotations: [
          {
            insightId: "1",
            date: "2026-12-12",
            xRatio: 0.48,
            label: "#10",
            title: "First change",
            before: "90s",
            state: "improved",
            evaluation: { after: "80s", delta: "-11.1%" },
          },
          {
            insightId: "2",
            date: "2026-12-13",
            xRatio: 0.52,
            label: "#11",
            title: "Second change",
            before: "90s",
            state: "tracking",
            evaluation: null,
          },
        ],
        onTrack: () => {},
      },
    });
    const chartHtml = stripComments(chartBody);
    assert.match(chartHtml, /surface-card rounded-card border border-border-subtle/);
    assert.doesNotMatch(chartHtml, /min-h-6/);
    assert.match(chartHtml, /min-h-9[^>]*>\s*Table\s*<\/button>/);
    assert.match(chartHtml, /min-h-9[^>]*>\s*Track\s*<\/button>/);
    assert.match(chartHtml, /data-annotation="1"[^>]*min-h-9/);
    assert.match(chartHtml, /grid-cols-1 gap-y-1[^>]*data-annotation-rail/);
    assert.match(chartHtml, /grid-row:\s*1[^>]*>\s*<button[^>]*data-annotation="1"/);
    assert.match(chartHtml, /grid-row:\s*2[^>]*>\s*<button[^>]*data-annotation="2"/);
  });

  it("shares PerformanceDashboardHost and AlertBanner error markup across both routes", () => {
    const stripComments = (/** @type {string} */ html) => html.replace(/<!--[\s\S]*?-->/g, "");
    const perfSource = readFileSync(
      new URL("../src/routes/performance/+page.svelte", import.meta.url),
      "utf8",
    );
    const obsSource = readFileSync(
      new URL("../src/routes/projects/[slug]/observability/+page.svelte", import.meta.url),
      "utf8",
    );

    for (const source of [perfSource, obsSource]) {
      assert.match(source, /PerformanceDashboardHost\.svelte/);
      assert.doesNotMatch(source, /\blocalCheckSelection\b/);
      assert.doesNotMatch(source, /\bretryFailure\b/);
      assert.doesNotMatch(source, /\bretrying\b/);
      assert.doesNotMatch(source, /\bfunction selectCheck\b/);
      assert.doesNotMatch(source, /\bfunction retry\b/);
    }

    const { body: perfErrBody } = render(performancePage, {
      props: {
        data: {
          pageTitle: "Performance",
          windowDays: 14,
          state: {
            kind: "performance_error",
            selectedSlug: "garimpo",
            selectedCheck: "clippy",
            projects: [{ id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" }],
            problem: "timeout",
          },
        },
      },
    });
    const { body: obsErrBody } = render(observabilityPage, {
      props: {
        data: {
          pageTitle: "garimpo · Observability",
          project: {
            publicId: "01900000-0000-7000-8000-000000000001",
            slug: "garimpo",
            repository: "lorenzolfm/garimpo",
            defaultBranch: "main",
            visibility: "public",
            enabled: true,
            mode: "gate",
          },
          canManage: false,
          dataSources: null,
          feeds: [],
          feedsProblem: null,
          observability: null,
          probes: [],
          windowDays: 14,
          state: {
            kind: "performance_error",
            selectedCheck: null,
            problem: "timeout",
          },
        },
      },
    });

    const alertPattern = new RegExp(
      '<div role="alert" class="rounded-control border px-4 py-3 text-sm ' +
        "border-status-error-border bg-status-error-bg text-status-error-text " +
        'flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">' +
        "[\\s\\S]*?Could not load performance data: timeout[\\s\\S]*?" +
        'aria-disabled="false"[^>]*>\\s*Retry\\s*</button>',
    );

    for (const raw of [perfErrBody, obsErrBody]) {
      const html = stripComments(raw);
      assert.match(html, /<section class="space-y-8" aria-busy="false">/);
      assert.match(html, /role="status" aria-live="polite"/);
      assert.match(html, /role="group" aria-label="Time window"/);
      assert.match(html, alertPattern);
    }
  });

  it("enforces PerformanceDashboardHost state and boundary invariants", () => {
    const header = createRawSnippet(() => ({
      render: () => "<header>Performance</header>",
    }));
    const emptyContent = createRawSnippet(() => ({
      render: () => "<p>No projects yet</p>",
    }));
    const baseProps = {
      dependency: perfLib.PERFORMANCE_DEPENDENCY,
      dataToken: {},
      windowDays: 30,
      onSelectWindow: () => {},
      header,
    };

    const { body: emptyBody } = render(performanceDashboardHost, {
      props: {
        ...baseProps,
        state: { kind: "empty", content: emptyContent },
      },
    });
    assert.match(emptyBody, /No projects yet/);

    const { body: errorBody } = render(performanceDashboardHost, {
      props: {
        ...baseProps,
        dependency: perfLib.PROJECT_OBSERVABILITY_DEPENDENCY,
        state: { kind: "error", problem: "upstream error", selectedCheck: "clippy" },
      },
    });
    assert.match(errorBody, /Could not load performance data: upstream error/);

    assert.throws(
      () =>
        render(performanceDashboardHost, {
          props: {
            ...baseProps,
            dependency: "garimpo:unknown",
            state: { kind: "empty", content: emptyContent },
          },
        }).body,
      /Invariant violation: unknown performance dependency/,
    );
    assert.throws(
      () =>
        render(performanceDashboardHost, {
          props: {
            ...baseProps,
            windowDays: 45,
            state: { kind: "empty", content: emptyContent },
          },
        }).body,
      /Invariant violation: invalid windowDays/,
    );
    assert.throws(
      () =>
        render(performanceDashboardHost, {
          props: {
            ...baseProps,
            state: { kind: "error", problem: "   ", selectedCheck: null },
          },
        }).body,
      /Invariant violation: error host state requires a non-empty problem message/,
    );
    assert.throws(
      () =>
        render(performanceDashboardHost, {
          props: {
            ...baseProps,
            state: { kind: "error", problem: "timeout", selectedCheck: "   " },
          },
        }).body,
      /Invariant violation: selectedCheck must be null or a non-empty string/,
    );
    assert.throws(
      () =>
        render(performanceDashboardHost, {
          props: {
            ...baseProps,
            state: { kind: "bogus" },
          },
        }).body,
      /Invariant violation: unexpected PerformanceDashboardHostState/,
    );
  });
});
