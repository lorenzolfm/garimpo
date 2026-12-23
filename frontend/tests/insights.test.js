import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/insights")} */
let insightsLib;
/** @type {import("svelte").Component<any>} */
let insightsPage;
/** @type {import("svelte").Component<any>} */
let insightCard;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  insightsLib = /** @type {typeof insightsLib} */ (
    await vite.ssrLoadModule("/src/lib/insights.ts")
  );
  insightsPage = (await vite.ssrLoadModule("/src/routes/insights/+page.svelte")).default;
  insightCard = (await vite.ssrLoadModule("/src/lib/components/insights/InsightCard.svelte"))
    .default;
});

after(async () => {
  await vite.close();
});

/** @returns {import("../src/lib/insights").InsightCardView[]} */
function sampleInsights() {
  return [
    {
      id: "101",
      projectId: "1",
      signalKind: "fuzz",
      fingerprint: "fuzz:crash:cbor:oob",
      metric: "failure_rate",
      scope: { kind: "check", name: "fuzz:cbor_reader" },
      title: "Fix crash in fuzz target cbor_reader",
      summary: "Fuzzing found 4 unacknowledged crash occurrences in cbor_reader.",
      action: "Reproduce and fix crash cbor:oob in cbor_reader and commit a regression test.",
      evidence: {
        summary: "Unacknowledged crash in fuzz target cbor_reader (4 occurrences).",
        metricName: "fuzz_unacknowledged_crashes",
        query: 'fuzz_target="cbor_reader"',
        link: "/projects/garimpo/crashes/01945000-0000-7000-8000-000000000001",
        linkLabel: "Inspect crash report",
        sampleCount: 4,
        details: ["target: cbor_reader", "occurrences: 4"],
      },
      options: [
        {
          title: "Fix root cause and lock reproducer as a regression test",
          tradeoffs: "Eliminates the crash permanently; requires debugging and review.",
          effort: "medium",
          recommended: true,
        },
        {
          title: "Add strict input boundary guard",
          tradeoffs: "Fast mitigation, but may mask deeper invariant violations.",
          effort: "low",
          recommended: false,
        },
        {
          title: "Minimize crash input into corpus",
          tradeoffs: "Speeds local reproduction, does not resolve crash alone.",
          effort: "low",
          recommended: false,
        },
      ],
      expectedImpact: "Eliminate 4 recurring fuzz crashes",
      confidence: 0.85,
      rankScore: 98.0,
      chosenOption: null,
      baselineValue: 1.0,
      baselineWindowStart: "2026-11-17T00:00:00.000Z",
      baselineWindowEnd: "2026-12-17T00:00:00.000Z",
      baselineSampleCount: 4,
      thresholdRatio: 0.1,
      reflectWindowDays: 7,
      reflectMinRuns: 50,
      createdAt: "2026-12-17T00:00:00.000Z",
      updatedAt: "2026-12-17T00:00:00.000Z",
      state: "open",
      githubIssueNumber: null,
    },
    {
      id: "102",
      projectId: "1",
      signalKind: "mutation",
      fingerprint: "mutation:cluster:database/src/queries/insights.rs",
      metric: "code_failure_rate",
      scope: { kind: "project" },
      title: "Kill 6 surviving mutants in database/src/queries/insights.rs",
      summary: "Offline mutation testing found 6 surviving mutants.",
      action: "Add behavioural tests covering surviving mutants in database.",
      evidence: {
        summary: "6 surviving mutants clustered in database/src/queries/insights.rs.",
        metricName: "surviving_mutants",
        query: 'file="database/src/queries/insights.rs"',
        link: "/projects/garimpo/mutants",
        linkLabel: "Inspect surviving mutants",
        sampleCount: 18,
        details: ["package: database"],
      },
      options: [
        {
          title: "Add targeted unit tests",
          tradeoffs: "Directly kills weak assertions with minimal production risk.",
          effort: "medium",
          recommended: true,
        },
        {
          title: "Exclude equivalent mutants in mutants.toml",
          tradeoffs: "Fast noise cleanup; must review carefully.",
          effort: "low",
          recommended: false,
        },
      ],
      expectedImpact: "Kill 6 surviving mutants in database",
      confidence: 0.82,
      rankScore: 84.0,
      chosenOption: "Add targeted unit tests",
      baselineValue: 0.33,
      baselineWindowStart: "2026-11-17T00:00:00.000Z",
      baselineWindowEnd: "2026-12-17T00:00:00.000Z",
      baselineSampleCount: 18,
      thresholdRatio: 0.1,
      reflectWindowDays: 7,
      reflectMinRuns: 50,
      createdAt: "2026-12-17T00:00:00.000Z",
      updatedAt: "2026-12-17T00:00:00.000Z",
      state: "tracking",
      githubIssueNumber: 412,
      trackingStartedAt: "2026-12-17T01:00:00.000Z",
    },
    {
      id: "103",
      projectId: "1",
      signalKind: "metrics",
      fingerprint: "metrics:slowest-check:nix-flake-check",
      metric: "job_duration_p95",
      scope: { kind: "check", name: "nix-flake-check" },
      title: "Speed up slowest check nix-flake-check (p95 15.0m)",
      summary: "nix-flake-check dominates CI latency.",
      action: "Split nix-flake-check into per-check parallel jobs.",
      evidence: {
        summary: "Check nix-flake-check has p95 duration 15.0m across 12 runs.",
        metricName: "job_duration_p95",
        query: 'project="garimpo" check="nix-flake-check"',
        link: "/performance?project=garimpo&check=nix-flake-check",
        linkLabel: "View check duration trend",
        sampleCount: 12,
        details: ["p95: 15.0m"],
      },
      options: [
        {
          title: "Split nix-flake-check into parallel jobs",
          tradeoffs: "Cuts wall-clock critical path immediately; uses more worker slots.",
          effort: "medium",
          recommended: true,
        },
        {
          title: "Cache shared build intermediates",
          tradeoffs: "Keeps job graph unchanged; needs cache key hygiene.",
          effort: "medium",
          recommended: false,
        },
      ],
      expectedImpact: "Save ~5.3 min/run",
      confidence: 0.8,
      rankScore: 78.0,
      chosenOption: "Split nix-flake-check into parallel jobs",
      baselineValue: 900,
      baselineWindowStart: "2026-11-17T00:00:00.000Z",
      baselineWindowEnd: "2026-12-17T00:00:00.000Z",
      baselineSampleCount: 12,
      thresholdRatio: 0.1,
      reflectWindowDays: 7,
      reflectMinRuns: 50,
      createdAt: "2026-12-10T00:00:00.000Z",
      updatedAt: "2026-12-17T00:00:00.000Z",
      state: "improved",
      githubIssueNumber: 401,
      trackingStartedAt: "2026-12-11T00:00:00.000Z",
      evaluation: {
        resultValue: 450,
        windowStart: "2026-12-11T00:00:00.000Z",
        windowEnd: "2026-12-17T00:00:00.000Z",
        sampleCount: 60,
        evaluatedAt: "2026-12-17T00:00:00.000Z",
      },
    },
    {
      id: "104",
      projectId: "1",
      signalKind: "logs",
      fingerprint: "logs:sentinel:a1b2c3d4e5f60708",
      metric: "failure_rate",
      scope: { kind: "project" },
      title: "Address log burst: DB pool timeout burst",
      summary: "Loki detected a warning error log pattern on garimpo.",
      action: "Eliminate repeated error log burst on garimpo.",
      evidence: {
        summary: "Log error burst on garimpo (current 120 vs baseline 4).",
        metricName: "loki_error_log_burst",
        query: '{service="garimpo"} |= "ERROR"',
        link: "/sentinel/a1b2c3d4e5f60708",
        linkLabel: "Inspect Loki finding",
        sampleCount: 50,
        details: ["(42x) pool timed out"],
      },
      options: [
        {
          title: "Fix root cause of repeated error pattern",
          tradeoffs: "Eliminates underlying error burst; requires code fix.",
          effort: "medium",
          recommended: true,
        },
        {
          title: "Add bounded backoff for transient errors",
          tradeoffs: "Prevents log storms; does not fix upstream faults.",
          effort: "low",
          recommended: false,
        },
      ],
      expectedImpact: "Return garimpo error logs to baseline (4)",
      confidence: 0.76,
      rankScore: 66.0,
      chosenOption: null,
      baselineValue: 0.96,
      baselineWindowStart: "2026-11-17T00:00:00.000Z",
      baselineWindowEnd: "2026-12-17T00:00:00.000Z",
      baselineSampleCount: 50,
      thresholdRatio: 0.1,
      reflectWindowDays: 7,
      reflectMinRuns: 50,
      createdAt: "2026-12-17T00:00:00.000Z",
      updatedAt: "2026-12-17T00:00:00.000Z",
      state: "open",
      githubIssueNumber: null,
    },
    {
      id: "105",
      projectId: "1",
      signalKind: "traces",
      fingerprint: "traces:sentinel:99aabbccddeeff00",
      metric: "run_duration_p95",
      scope: { kind: "project" },
      title: "Resolve trace anomaly: Slow gRPC GetRun span",
      summary: "Tempo reported a slow span anomaly on ControlService/GetRun.",
      action: "Optimize slow span ControlService/GetRun.",
      evidence: {
        summary: "Trace anomaly on ControlService/GetRun (1450ms p95).",
        metricName: "trace_span_anomaly",
        query: "traces_spanmetrics_latency_bucket",
        link: "/sentinel/99aabbccddeeff00",
        linkLabel: "Inspect trace finding",
        sampleCount: 5,
        details: ["probe: tempo-slow-spans"],
      },
      options: [
        {
          title: "Optimize or cache slow span",
          tradeoffs: "Directly reduces tail latency; requires profiling.",
          effort: "medium",
          recommended: true,
        },
        {
          title: "Add bounded timeout at span boundary",
          tradeoffs: "Contains cascading latency spikes quickly.",
          effort: "low",
          recommended: false,
        },
      ],
      expectedImpact: "Eliminate tail latency on ControlService/GetRun",
      confidence: 0.75,
      rankScore: 60.0,
      chosenOption: null,
      baselineValue: 1.45,
      baselineWindowStart: "2026-11-17T00:00:00.000Z",
      baselineWindowEnd: "2026-12-17T00:00:00.000Z",
      baselineSampleCount: 5,
      thresholdRatio: 0.1,
      reflectWindowDays: 7,
      reflectMinRuns: 50,
      createdAt: "2026-12-17T00:00:00.000Z",
      updatedAt: "2026-12-17T00:00:00.000Z",
      state: "dismissed",
      githubIssueNumber: null,
    },
  ];
}

describe("insights domain helpers", () => {
  it("counts and filters insights across All, Fuzzing, Mutation, Metrics, Logs, and Traces", () => {
    const items = sampleInsights();
    const counts = insightsLib.countBySignalTab(items);
    assert.deepEqual(counts, {
      all: 5,
      fuzz: 1,
      mutation: 1,
      metrics: 1,
      logs: 1,
      traces: 1,
    });

    assert.equal(insightsLib.matchesSignalFilter("ci", "metrics"), true);
    assert.equal(insightsLib.filterAndRankInsights(items, "fuzz").length, 1);
    assert.equal(insightsLib.filterAndRankInsights(items, "all")[0].id, "101");
    assert.equal(insightsLib.parseSignalFilter("TRACES"), "traces");
    assert.equal(insightsLib.parseSignalFilter("invalid"), "all");

    const tied = [
      { ...items[0], id: "99", rankScore: 50, confidence: 0.8 },
      { ...items[0], id: "100", rankScore: 50, confidence: 0.8 },
    ];
    assert.deepEqual(
      insightsLib.filterAndRankInsights(tied, "all").map((item) => item.id),
      ["100", "99"],
    );
  });

  it("derives insight stages, default recommended options, reflect pills, and safe links", () => {
    const [openCard, trackingCard, improvedCard, , dismissedCard] = sampleInsights();
    assert.equal(insightsLib.insightStage(openCard), "open");
    assert.equal(insightsLib.insightStage({ ...openCard, githubIssueNumber: 77 }), "issue_filed");
    assert.equal(insightsLib.insightStage(trackingCard), "tracking");
    assert.equal(insightsLib.insightStage(improvedCard), "improved");
    assert.equal(insightsLib.insightStage(dismissedCard), "dismissed");

    assert.equal(insightsLib.defaultOptionIndex(openCard.options), 0);
    assert.match(
      insightsLib.formatReflectSummary(improvedCard) ?? "",
      /Improved: 15m 00s → 7m 30s \(-50\.0%\)/,
    );
    assert.match(insightsLib.formatReflectSummary(trackingCard) ?? "", /Tracking baseline 33\.0%/);
    assert.equal(insightsLib.formatReflectSummary(openCard), null);

    assert.equal(
      insightsLib.safeEvidenceHref("/performance?project=garimpo"),
      "/performance?project=garimpo",
    );
    assert.equal(
      insightsLib.safeEvidenceHref("https://grafana.local/explore"),
      "https://grafana.local/explore",
    );
    assert.equal(insightsLib.safeEvidenceHref("javascript:alert(1)"), null);
    assert.equal(insightsLib.safeEvidenceHref("//evil.example/path"), null);
  });

  it("parses, counts, and filters insights by stage while preserving ranking", () => {
    const base = sampleInsights();
    const issueFiled = { ...base[0], id: "106", rankScore: 90, githubIssueNumber: 55 };
    const noChange = /** @type {import("../src/lib/insights").InsightCardView} */ ({
      ...base[2],
      id: "107",
      rankScore: 70,
      state: "no_change",
    });
    const worse = /** @type {import("../src/lib/insights").InsightCardView} */ ({
      ...base[2],
      id: "108",
      rankScore: 65,
      state: "worse",
    });
    const items = [...base, issueFiled, noChange, worse];

    assert.equal(insightsLib.parseStageFilter(null), "all");
    assert.equal(insightsLib.parseStageFilter("  ISSUE_FILED "), "issue_filed");
    assert.equal(insightsLib.parseStageFilter("no_change"), "no_change");
    assert.equal(insightsLib.parseStageFilter("worse"), "worse");
    assert.equal(insightsLib.parseStageFilter("dismissed"), "all");
    assert.equal(insightsLib.parseStageFilter("unknown"), "all");

    assert.equal(insightsLib.matchesStageFilter("dismissed", "all"), true);
    assert.equal(insightsLib.matchesStageFilter("dismissed", "open"), false);
    assert.equal(insightsLib.matchesStageFilter("issue_filed", "issue_filed"), true);

    assert.deepEqual(insightsLib.countByStage(items), {
      all: 8,
      open: 2,
      issue_filed: 1,
      tracking: 1,
      improved: 1,
      no_change: 1,
      worse: 1,
    });

    assert.deepEqual(
      insightsLib.filterAndRankInsights(items, "all", "open").map((item) => item.id),
      ["101", "104"],
    );
    assert.deepEqual(
      insightsLib.filterAndRankInsights(items, "all", "issue_filed").map((item) => item.id),
      ["106"],
    );
    assert.deepEqual(
      insightsLib.filterAndRankInsights(items, "fuzz", "issue_filed").map((item) => item.id),
      ["106"],
    );
    assert.equal(
      insightsLib
        .filterAndRankInsights(items, "all", "open")
        .some((item) => item.state === "dismissed"),
      false,
    );
  });

  it("enforces stage action predicates and CardSelection invariants across transitions", () => {
    const [openCard, trackingCard, improvedCard, secondOpenCard, dismissedCard] = sampleInsights();
    const issueFiledCard = { ...openCard, id: "106", githubIssueNumber: 77 };
    const list = [openCard, issueFiledCard, trackingCard, secondOpenCard];

    assert.equal(insightsLib.canHandoffStage("open"), true);
    assert.equal(insightsLib.canHandoffStage("issue_filed"), false);
    assert.equal(insightsLib.canHandoffStage("tracking"), false);
    assert.equal(insightsLib.canHandoffStage("dismissed"), false);

    assert.equal(insightsLib.canDismissStage("open"), true);
    assert.equal(insightsLib.canDismissStage("issue_filed"), true);
    assert.equal(insightsLib.canDismissStage("tracking"), false);
    assert.equal(insightsLib.canDismissStage("improved"), false);
    assert.equal(insightsLib.canDismissStage("no_change"), false);
    assert.equal(insightsLib.canDismissStage("worse"), false);
    assert.equal(insightsLib.canDismissStage("dismissed"), false);

    assert.deepEqual(insightsLib.stepCardSelection({ kind: "none" }, [], "next"), { kind: "none" });
    const first = insightsLib.stepCardSelection({ kind: "none" }, list, "next");
    assert.deepEqual(first, { kind: "focused", insightId: "101" });

    const armed = insightsLib.armCard(openCard, "dismiss");
    assert.deepEqual(armed, { kind: "armed", action: "dismiss", insightId: "101" });

    assert.deepEqual(insightsLib.stepCardSelection(armed, list, "prev"), armed);
    assert.deepEqual(insightsLib.stepCardSelection(armed, list, "next"), {
      kind: "focused",
      insightId: "106",
    });

    assert.deepEqual(insightsLib.armCard(trackingCard, "dismiss"), {
      kind: "focused",
      insightId: "102",
    });
    assert.deepEqual(insightsLib.armCard(improvedCard, "dismiss"), {
      kind: "focused",
      insightId: "103",
    });
    assert.deepEqual(insightsLib.armCard(dismissedCard, "dismiss"), {
      kind: "focused",
      insightId: "105",
    });

    assert.deepEqual(
      insightsLib.cancelCardConfirmation(armed, { insightId: "999", action: "dismiss" }),
      armed,
    );
    assert.deepEqual(
      insightsLib.cancelCardConfirmation(armed, { insightId: "101", action: "dismiss" }),
      {
        kind: "focused",
        insightId: "101",
      },
    );

    const reordered = [secondOpenCard, openCard, issueFiledCard];
    assert.deepEqual(insightsLib.reconcileCardSelection(armed, reordered), armed);
    assert.deepEqual(insightsLib.reconcileCardSelection(armed, [secondOpenCard]), {
      kind: "none",
    });

    const dismissedSameId = /** @type {import("../src/lib/insights").InsightCardView} */ ({
      ...openCard,
      state: "dismissed",
      githubIssueNumber: null,
    });
    assert.deepEqual(insightsLib.reconcileCardSelection(armed, [dismissedSameId]), {
      kind: "focused",
      insightId: "101",
    });

    const armedHandoff = insightsLib.armCard(openCard, "handoff");
    assert.deepEqual(armedHandoff, { kind: "armed", action: "handoff", insightId: "101" });
    assert.deepEqual(insightsLib.armCard(issueFiledCard, "handoff"), {
      kind: "focused",
      insightId: "106",
    });
    assert.deepEqual(insightsLib.armCard(trackingCard, "handoff"), {
      kind: "focused",
      insightId: "102",
    });
    assert.deepEqual(insightsLib.stepCardSelection(armedHandoff, list, "next"), {
      kind: "focused",
      insightId: "106",
    });
    assert.deepEqual(
      insightsLib.cancelCardConfirmation(armedHandoff, { insightId: "999", action: "handoff" }),
      armedHandoff,
    );
    assert.deepEqual(
      insightsLib.cancelCardConfirmation(armedHandoff, { insightId: "101", action: "handoff" }),
      {
        kind: "focused",
        insightId: "101",
      },
    );
    assert.deepEqual(insightsLib.cancelCardConfirmation(armedHandoff), {
      kind: "focused",
      insightId: "101",
    });
    assert.deepEqual(
      insightsLib.reconcileCardSelection(armedHandoff, [{ ...openCard, githubIssueNumber: 88 }]),
      { kind: "focused", insightId: "101" },
    );

    assert.deepEqual(
      insightsLib.cancelCardConfirmation(armedHandoff, { insightId: "101", action: "dismiss" }),
      armedHandoff,
    );
    assert.equal(insightsLib.selectCard(armedHandoff, "101"), armedHandoff);
    assert.deepEqual(insightsLib.selectCard(armedHandoff, "106"), {
      kind: "focused",
      insightId: "106",
    });
    assert.deepEqual(insightsLib.selectCard({ kind: "none" }, "106"), {
      kind: "focused",
      insightId: "106",
    });

    assert.equal(insightsLib.chosenOptionIndex(openCard.options, undefined), 0);
    assert.equal(insightsLib.chosenOptionIndex(openCard.options, 2), 2);
    assert.equal(insightsLib.chosenOptionIndex(openCard.options, 3), 0);
    assert.equal(insightsLib.chosenOptionIndex(openCard.options, -1), 0);

    const projectMap = new Map([
      ["1", { id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" }],
    ]);
    assert.equal(insightsLib.formatSelectionAnnouncement({ kind: "none" }, list, projectMap), "");
    assert.equal(
      insightsLib.formatSelectionAnnouncement(
        { kind: "focused", insightId: "101" },
        list,
        projectMap,
      ),
      "Insight 1 of 4: Fix crash in fuzz target cbor_reader",
    );
    assert.match(
      insightsLib.formatSelectionAnnouncement(armedHandoff, list, projectMap, 1),
      /Confirm filing GitHub issue in lorenzolfm\/garimpo using 'Add strict input boundary guard'/,
    );
    assert.match(
      insightsLib.formatSelectionAnnouncement(armed, list, projectMap),
      /Confirm dismissing Insight 1 of 4: Fix crash in fuzz target cbor_reader/,
    );

    assert.deepEqual(insightsLib.initialCardSelection("102", list), {
      kind: "focused",
      insightId: "102",
    });
    assert.deepEqual(insightsLib.initialCardSelection("999", list), { kind: "none" });
    assert.deepEqual(insightsLib.initialCardSelection(null, list), { kind: "none" });
    assert.deepEqual(insightsLib.initialCardSelection(undefined, list), { kind: "none" });
  });

  it("builds recurrence links preserving project and signal while clearing stage", () => {
    assert.equal(
      insightsLib.recurrenceHref("92"),
      "/insights?dismissed=1&focus=92#insight-card-92",
    );
    assert.equal(
      insightsLib.recurrenceHref("92", "project=alpha&signal=metrics&stage=open"),
      "/insights?project=alpha&signal=metrics&dismissed=1&focus=92#insight-card-92",
    );
    assert.equal(
      insightsLib.recurrenceHref("92", "signal=all&stage=issue_filed&focus=50&dismissed=1"),
      "/insights?dismissed=1&focus=92#insight-card-92",
    );
  });
});

describe("/insights page rendering", () => {
  it("renders signal filter tabs, cards, options, hand-off, dismiss, and Reflect outcomes", () => {
    const items = sampleInsights();
    const { body } = render(insightsPage, {
      props: {
        data: {
          projects: [{ id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" }],
          selectedProjectSlug: "garimpo",
          selectedSignal: "all",
          selectedStage: "all",
          showDismissed: true,
          tabCounts: insightsLib.countBySignalTab(items),
          stageCounts: insightsLib.countByStage(items),
          insights: items,
          problem: null,
        },
        form: null,
      },
    });

    for (const tabLabel of ["All", "Fuzzing", "Mutation", "Metrics", "Logs", "Traces"]) {
      assert.match(body, new RegExp(tabLabel));
    }
    assert.match(body, /aria-current="page"/);
    assert.match(body, /Fix crash in fuzz target cbor_reader/);
    assert.match(body, /Inspect crash report/);
    assert.match(body, /Fix root cause and lock reproducer as a regression test/);
    assert.match(body, /Recommended/);
    assert.match(body, /action="\?\/handoff/);
    assert.match(body, /action="\?\/dismiss/);
    assert.match(body, /File Issue/);
    assert.match(body, /Dismiss/);
    assert.match(body, /Improved: 15m 00s → 7m 30s \(-50\.0%\)/);
    assert.match(body, /Issue #401/);
    assert.match(body, /Tracking baseline 33\.0%/);
    assert.match(body, /garimpo never edits code or\s+opens PRs/);
  });

  it("renders hand-off confirmation banner with filed GitHub issue link", () => {
    const { body } = render(insightsPage, {
      props: {
        data: {
          projects: [{ id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" }],
          selectedProjectSlug: "garimpo",
          selectedSignal: "metrics",
          selectedStage: "all",
          showDismissed: false,
          tabCounts: { all: 0, fuzz: 0, mutation: 0, metrics: 0, logs: 0, traces: 0 },
          stageCounts: insightsLib.countByStage([]),
          insights: [],
          problem: null,
        },
        form: {
          action: "handoff",
          insightId: "101",
          githubIssueNumber: 456,
          issueUrl: "https://github.com/lorenzolfm/garimpo/issues/456",
        },
      },
    });

    assert.match(body, /Filed GitHub issue/);
    assert.match(body, /#456/);
    assert.match(body, /https:\/\/github\.com\/lorenzolfm\/garimpo\/issues\/456/);
    assert.match(body, /No Metrics insights found\./);
  });

  it("renders non-zero recommended option index during SSR and drops unsafe banner URLs", () => {
    const items = sampleInsights();
    const cardWithSecondRecommended = {
      ...items[0],
      options: [
        { ...items[0].options[0], recommended: false },
        { ...items[0].options[1], recommended: true },
      ],
    };
    const { body } = render(insightsPage, {
      props: {
        data: {
          projects: [{ id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" }],
          selectedProjectSlug: "garimpo",
          selectedSignal: "all",
          selectedStage: "all",
          showDismissed: false,
          tabCounts: insightsLib.countBySignalTab([cardWithSecondRecommended]),
          stageCounts: insightsLib.countByStage([cardWithSecondRecommended]),
          insights: [cardWithSecondRecommended],
          problem: null,
        },
        form: {
          action: "handoff",
          insightId: "101",
          githubIssueNumber: 789,
          issueUrl: "javascript:alert(1)",
        },
      },
    });

    assert.match(body, /name="optionIndex"[^>]*value="1"/);
    assert.doesNotMatch(body, /javascript:alert/);
    assert.match(body, /#789/);
  });

  it("renders unified filter controls with SelectFields and past-insights toggle", () => {
    const items = sampleInsights();
    const { body } = render(insightsPage, {
      props: {
        data: {
          projects: [
            { id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" },
            { id: "2", slug: "sentinel", repository: "lorenzolfm/sentinel" },
          ],
          selectedProjectSlug: "garimpo",
          selectedSignal: "all",
          selectedStage: "open",
          showDismissed: false,
          tabCounts: insightsLib.countBySignalTab(items),
          stageCounts: insightsLib.countByStage(items),
          insights: insightsLib.filterAndRankInsights(items, "all", "open"),
          problem: null,
        },
        form: null,
      },
    });

    assert.match(body, /<select[^>]*id="insights-stage"/);
    assert.match(body, /<select[^>]*id="insights-project"/);
    assert.doesNotMatch(body, />Apply</);
    assert.match(body, /aria-label="Insight stages"/);
    for (const stageLabel of [
      "All stages",
      "Open",
      "Issue filed",
      "Tracking",
      "Improved",
      "No change",
      "Worse",
    ]) {
      assert.match(body, new RegExp(stageLabel));
    }
    assert.match(body, /aria-pressed="false"[^>]*>.*Include past insights/s);
    assert.doesNotMatch(body, /Show resolved, expired and dismissed/);
    assert.match(body, /confirm file/);
    assert.match(body, /confirm dismiss/);
    assert.match(body, /Esc/);
    assert.match(body, /href="\/projects\/garimpo"[^>]*>\s*garimpo\s*<\/a>/);
    assert.match(body, /action="\?\/dismiss&amp;project=garimpo&amp;stage=open"/);
  });

  it("renders handoff confirmation, focus-within option rings, and mobile disclosure", () => {
    const [openCard, trackingCard] = sampleInsights();
    const project = { id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" };
    const noop = () => {};

    const disarmed = render(insightCard, {
      props: {
        insight: openCard,
        project,
        focused: false,
        armedAction: null,
        onArm: noop,
        onCancel: noop,
      },
    });
    assert.match(
      disarmed.body,
      /type="button"[^>]*>(?:<!---->|\s)*File Issue(?:<!---->|\s)*<\/button>/,
    );
    assert.doesNotMatch(disarmed.body, /Confirm file issue/);
    assert.match(
      disarmed.body,
      /focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-accent/,
    );
    assert.match(disarmed.body, /<details[^>]*class="[^"]*md:hidden/);
    assert.match(disarmed.body, /<summary[^>]*>\s*Tradeoffs\s*<\/summary>/);

    const armed = render(insightCard, {
      props: {
        insight: openCard,
        project,
        focused: true,
        armedAction: "handoff",
        onArm: noop,
        onCancel: noop,
      },
    });
    assert.match(armed.body, /data-handoff-confirm/);
    assert.match(armed.body, /lorenzolfm\/garimpo/);
    assert.match(armed.body, /Fix root cause and lock reproducer as a regression test/);
    assert.match(
      armed.body,
      /type="submit"[^>]*>(?:<!---->|\s)*Confirm file issue(?:<!---->|\s)*<\/button>/,
    );
    assert.match(armed.body, /type="button"[^>]*>(?:<!---->|\s)*Cancel(?:<!---->|\s)*<\/button>/);

    const withSecondOption = render(insightCard, {
      props: {
        insight: openCard,
        project,
        selectedOptionIndex: 1,
        armedAction: "handoff",
        onArm: noop,
        onCancel: noop,
      },
    });
    assert.match(withSecondOption.body, /using <span[^>]*>'Add strict input boundary guard'/);
    assert.match(withSecondOption.body, /name="optionIndex" value="1"/);
    assert.doesNotMatch(withSecondOption.body, /Confirm dismiss/);

    const nonHandoffable = render(insightCard, {
      props: {
        insight: trackingCard,
        project,
        focused: true,
        armedAction: "handoff",
        onArm: noop,
        onCancel: noop,
      },
    });
    assert.doesNotMatch(nonHandoffable.body, /Confirm file issue/);
    assert.doesNotMatch(nonHandoffable.body, /data-action="handoff"/);
  });

  it("uses plain language copy without internal workflow jargon", () => {
    const items = sampleInsights();
    items[0] = { ...items[0], recheckNote: "No recent runs." };
    const commonData = {
      projects: [{ id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" }],
      selectedProjectSlug: "garimpo",
      selectedSignal: "all",
      selectedStage: "all",
      showDismissed: true,
      tabCounts: insightsLib.countBySignalTab(items),
      stageCounts: insightsLib.countByStage(items),
      insights: items,
      problem: null,
    };

    const swept = render(insightsPage, {
      props: {
        data: commonData,
        form: {
          action: "sweep",
          summary: {
            projectsScanned: 2,
            suggestionsGenerated: 3,
            created: 1,
            updated: 1,
            skipped: 1,
          },
        },
      },
    });
    const sweptText = swept.body.replace(/<[^>]*>/g, " ");
    assert.match(sweptText, /CI Triage · Review, choose a fix, and track impact/);
    assert.match(sweptText, /Checked 2\s+projects/);
    assert.match(sweptText, /Impact tracking/);
    assert.match(sweptText, /Recheck pending/);
    assert.match(sweptText, /Creates a tracked GitHub issue/);

    const handedOff = render(insightsPage, {
      props: {
        data: commonData,
        form: {
          action: "handoff",
          insightId: "101",
          githubIssueNumber: 456,
          issueUrl: "https://github.com/lorenzolfm/garimpo/issues/456",
        },
      },
    });
    const handedOffText = handedOff.body.replace(/<[^>]*>/g, " ");
    assert.match(handedOffText, /automatic impact tracking/);

    for (const visible of [sweptText, handedOffText]) {
      for (const banned of [
        /Stitch Loop/i,
        /Hand-off/i,
        /\bReflect\b/,
        /Not rechecked/i,
        /\bSwept\b/,
      ]) {
        assert.doesNotMatch(visible, banned);
      }
    }
  });

  it("renders two-step inline dismiss confirmation on InsightCard", () => {
    const [openCard, trackingCard] = sampleInsights();
    const project = { id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" };
    const noop = () => {};

    const disarmed = render(insightCard, {
      props: {
        insight: openCard,
        project,
        focused: false,
        armedAction: null,
        onArm: noop,
        onCancel: noop,
      },
    });
    assert.match(
      disarmed.body,
      /type="button"[^>]*>(?:<!---->|\s)*Dismiss(?:<!---->|\s)*<\/button>/,
    );
    assert.doesNotMatch(disarmed.body, /Confirm dismiss/);
    assert.doesNotMatch(disarmed.body, />(?:<!---->|\s)*Cancel(?:<!---->|\s)*</);

    const armed = render(insightCard, {
      props: {
        insight: openCard,
        project,
        focused: true,
        armedAction: "dismiss",
        onArm: noop,
        onCancel: noop,
      },
    });
    assert.match(armed.body, /border-accent/);
    assert.match(
      armed.body,
      /type="submit"[^>]*>(?:<!---->|\s)*Confirm dismiss(?:<!---->|\s)*<\/button>/,
    );
    assert.match(armed.body, /type="button"[^>]*>(?:<!---->|\s)*Cancel(?:<!---->|\s)*<\/button>/);

    const nonDismissable = render(insightCard, {
      props: {
        insight: trackingCard,
        project,
        focused: true,
        armedAction: "dismiss",
        onArm: noop,
        onCancel: noop,
      },
    });
    assert.doesNotMatch(nonDismissable.body, /Confirm dismiss/);
    assert.doesNotMatch(nonDismissable.body, /data-action="dismiss"/);
  });

  it("focuses the matching card from focusId and renders the weekly ranking cue", () => {
    const items = sampleInsights();
    const data = {
      projects: [{ id: "1", slug: "garimpo", repository: "lorenzolfm/garimpo" }],
      selectedProjectSlug: null,
      selectedSignal: "all",
      selectedStage: "all",
      showDismissed: true,
      focusId: "102",
      tabCounts: insightsLib.countBySignalTab(items),
      stageCounts: insightsLib.countByStage(items),
      insights: items,
      problem: null,
    };
    const { body } = render(insightsPage, { props: { data, form: null } });
    assert.doesNotMatch(body, /outside the current results/);
    const missing = render(insightsPage, {
      props: {
        data: {
          ...data,
          selectedProjectSlug: "garimpo",
          selectedSignal: "metrics",
          focusId: "999",
        },
        form: null,
      },
    });
    assert.match(
      missing.body,
      /href="\/insights\?signal=metrics&amp;dismissed=1&amp;focus=999#insight-card-999"/,
    );
    assert.doesNotMatch(missing.body, /<article[^>]*class="[^"]*border-accent/);

    assert.match(body, /CI suggestions are ranked by estimated minutes lost per week/);
    assert.match(body, /Estimates\s+can overlap across cards\./);
    assert.match(
      body,
      new RegExp(
        '<article[^>]*id="insight-card-102"[^>]*tabindex="0"[^>]*' +
          'class="[^"]*border-accent[^"]*outline-2',
      ),
    );
    assert.match(body, /<article[^>]*id="insight-card-101"[^>]*tabindex="-1"/);
    assert.doesNotMatch(body, /<article[^>]*id="insight-card-101"[^>]*class="[^"]*border-accent/);
    assert.match(
      body,
      new RegExp(
        'aria-live="polite"[^>]*>[^<]*Insight 2 of 5: ' +
          "Kill 6 surviving mutants in database/src/queries/insights\\.rs",
      ),
    );
  });
});

it("shows affected projects, weekly cost and recurrence history on a fleet card", () => {
  const base = sampleInsights()[0];
  const insight = {
    ...base,
    signalKind: "ci",
    metric: "queue_wait_p95",
    title: "Fleet CI queue wait",
    expectedImpact: "~42.0 min lost/week",
    evidence: {
      ...base.evidence,
      link: "/machines",
      linkLabel: "View machines",
      affectedProjects: ["alpha", "beta"],
    },
    previousInsightId: "92",
  };
  const card = render(insightCard, { props: { insight } });
  assert.match(
    card.body,
    /<a[^>]*href="\/projects\/alpha"[^>]*class="[^"]*rounded-control border border-border-subtle/,
  );
  assert.match(
    card.body,
    /<a[^>]*href="\/projects\/beta"[^>]*class="[^"]*rounded-control border border-border-subtle/,
  );
  assert.match(card.body, /42.0 min lost\/week/);
  assert.match(card.body, /href="\/machines"[^>]*>\s*View machines\s*<\/a>/);
  assert.match(card.body, /href="\/insights\?dismissed=1&amp;focus=92#insight-card-92"/);

  const legacy = render(insightCard, {
    props: {
      insight: {
        ...insight,
        evidence: { ...insight.evidence, link: "/performance", linkLabel: "View performance" },
      },
    },
  });
  assert.match(legacy.body, /href="\/machines"[^>]*>\s*View machines\s*<\/a>/);
  assert.doesNotMatch(legacy.body, /View performance/);

  const filteredCard = render(insightCard, {
    props: { insight, actionQuery: "project=alpha&signal=metrics&stage=open" },
  });
  const expectedFilteredHref =
    'href="/insights?project=alpha&amp;signal=metrics&amp;dismissed=1&amp;focus=92' +
    '#insight-card-92"';
  assert.ok(filteredCard.body.includes(expectedFilteredHref));

  const expired = render(insightCard, {
    props: {
      insight: {
        ...insight,
        state: "dismissed",
        expiryReason: "No longer confirmed by the CI sweep.",
      },
    },
  });
  assert.match(expired.body, /Expired/);
  assert.match(expired.body, /No longer confirmed by the CI sweep/);
  assert.doesNotMatch(expired.body, /data-action="dismiss"/);
});

it("shows when and why a filed card was resolved, next to its follow-up result", () => {
  const filed = {
    ...sampleInsights()[0],
    state: "open",
    githubIssueNumber: 12,
    resolvedAt: "2026-12-20T07:00:00.000Z",
    resolvedReason: "Recent runs no longer confirm this suggestion.",
  };
  const open = render(insightCard, { props: { insight: filed } });
  assert.match(open.body, /Resolved/);
  assert.doesNotMatch(open.body, /Issue filed/);
  assert.match(
    open.body.replace(/<[^>]*>/g, ""),
    /Resolved 2026-12-20 07:00:00 UTC\. Recent runs no longer confirm this suggestion\./,
  );

  const tracking = { ...filed, state: "tracking", trackingStartedAt: "2026-12-20T06:00:00.000Z" };
  assert.match(render(insightCard, { props: { insight: tracking } }).body, /Resolved · Tracking/);

  const listed = { ...filed, resolvedAt: undefined, resolvedReason: undefined };
  const current = render(insightCard, { props: { insight: listed } });
  assert.match(current.body, /Issue filed/);
  assert.doesNotMatch(current.body, /Resolved/);
});

it("marks a card without recent runs and dates the number it was raised on", () => {
  const insight = {
    ...sampleInsights()[0],
    fingerprint: "metrics:slowest-check:release",
    metric: "job_duration_p95",
    baselineValue: 660,
    baselineWindowStart: "2026-12-12T07:00:00.000Z",
    baselineWindowEnd: "2026-12-19T07:00:00.000Z",
  };
  const note = "No recent runs. The last 7 days have nothing to check this card against.";
  const quiet = render(insightCard, { props: { insight: { ...insight, recheckNote: note } } });
  assert.match(quiet.body, /Recheck pending/);
  assert.match(quiet.body, /No recent runs\. The last 7 days have nothing/);
  assert.match(quiet.body, /12 Dec 2026 to 19 Dec 2026 UTC/);

  const confirmed = render(insightCard, { props: { insight } });
  assert.doesNotMatch(confirmed.body, /Recheck pending/);

  const crash = { ...insight, fingerprint: "fuzz:crash:abc" };
  assert.doesNotMatch(render(insightCard, { props: { insight: crash } }).body, /12 Dec 2026/);
});
