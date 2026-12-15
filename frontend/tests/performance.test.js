import assert from "node:assert/strict";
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

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  perfLib = /** @type {typeof import("../src/lib/performance")} */ (
    await vite.ssrLoadModule("/src/lib/performance.ts")
  );
  ciServer = /** @type {typeof import("../src/lib/server/ci")} */ (
    await vite.ssrLoadModule("/src/lib/server/ci.ts")
  );
  performancePage = (await vite.ssrLoadModule("/src/routes/performance/+page.svelte")).default;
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
          action: "Warm attic cache",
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
    assert.equal(annotations[0].after, "1m 30s");
    assert.equal(annotations[0].delta, "-50.0%");
  });

  it("clamps edge annotations and staggers or clusters collisions deterministically", () => {
    const startAndEnd = perfLib.layoutAnnotations([
      {
        insightId: "1",
        date: "2026-11-20",
        xRatio: 0,
        label: "#10",
        tooltip: "Start",
        state: "open",
      },
      {
        insightId: "2",
        date: "2026-12-19",
        xRatio: 1,
        label: "#51",
        tooltip: "End",
        state: "improved",
      },
    ]);
    assert.equal(startAndEnd.rowCount, 1);
    assert.equal(startAndEnd.items[0].align, "left");
    assert.equal(startAndEnd.items[0].xPct, 0);
    assert.equal(startAndEnd.items[1].align, "right");
    assert.equal(startAndEnd.items[1].xPct, 100);

    const nearby30d = perfLib.layoutAnnotations([
      {
        insightId: "10",
        date: "2026-12-09",
        xRatio: 14 / 29,
        label: "#42",
        tooltip: "A",
        state: "improved",
      },
      {
        insightId: "11",
        date: "2026-12-10",
        xRatio: 15 / 29,
        label: "#43",
        tooltip: "B",
        state: "tracking",
      },
    ]);
    assert.equal(nearby30d.rowCount, 2);
    assert.equal(nearby30d.items.length, 2);
    assert.equal(nearby30d.items[0].row, 0);
    assert.equal(nearby30d.items[1].row, 1);

    const dense90d = perfLib.layoutAnnotations([
      {
        insightId: "20",
        date: "2026-12-01",
        xRatio: 50 / 89,
        label: "#60",
        tooltip: "A",
        state: "improved",
      },
      {
        insightId: "21",
        date: "2026-12-04",
        xRatio: 53 / 89,
        label: "#61",
        tooltip: "B",
        state: "worse",
      },
      {
        insightId: "22",
        date: "2026-12-06",
        xRatio: 55 / 89,
        label: "#62",
        tooltip: "C",
        state: "tracking",
      },
    ]);
    assert.equal(dense90d.rowCount, 2);
    assert.equal(dense90d.items.length, 2);
    const clustered = dense90d.items.find((item) => item.annotations.length === 2);
    assert.ok(clustered);
    assert.match(clustered.label, /\+1$/);
  });

  it("assigns distinct dash and marker patterns when worker fleets exceed five machines", () => {
    const styles = Array.from({ length: 10 }, (_, idx) => perfLib.workerSeriesStyle(idx));
    assert.equal(styles[0].color, styles[5].color);
    assert.notEqual(styles[0].dashPattern, styles[5].dashPattern);
    assert.notEqual(styles[0].markerShape, styles[5].markerShape);

    const tuples = new Set(styles.map((s) => `${s.color}|${s.dashPattern}|${s.markerShape}`));
    assert.equal(tuples.size, 10);

    assert.equal(perfLib.seriesDashArray("solid"), undefined);
    assert.equal(perfLib.seriesDashArray("dashed"), "6 4");
    assert.equal(perfLib.seriesDashArray("dotted"), "2 3");
    assert.equal(perfLib.seriesDashArray("dash-dot"), "7 3 2 3");
    assert.equal(perfLib.seriesDashArray(undefined, true), "6 4");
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
    assert.doesNotMatch(body, /role="img"/);
    assert.doesNotMatch(body, /<svg[^>]*>[\s\S]*?<title>/);
    assert.match(body, /aria-hidden="true"/);
    assert.match(body, /aria-live="polite"/);
    assert.match(body, /role="slider"/);
    assert.match(body, /data-y-axis/);
    assert.match(body, /data-x-axis/);
    assert.match(body, /data-chart-readout/);
    assert.match(body, /aria-expanded="false"[^>]*>\s*Table\s*<\/button>/);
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
    assert.match(body, /aria-pressed="true"[^>]*>check-10</);
    assert.match(body, /aria-pressed="false"[^>]*>check-1</);
  });

  it("preserves project and window controls on performance_error with alert and Retry", () => {
    const { body } = render(performancePage, {
      props: {
        data: {
          pageTitle: "Performance",
          windowDays: 14,
          state: {
            kind: "performance_error",
            selectedSlug: "garimpo",
            selectedCheck: "clippy",
            projects: [
              { id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" },
              { id: "2", slug: "lune", repository: "lorenzolfm/lune" },
            ],
            problem: "garimpo is unreachable",
          },
        },
      },
    });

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
});
