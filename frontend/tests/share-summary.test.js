import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/share-summary")} */
let shareSummary;
/** @type {import("svelte").Component<any>} */
let crashDetailPage;
/** @type {import("svelte").Component<any>} */
let mutationReportComponent;
/** @type {import("svelte").Component<any>} */
let projectMutantsPage;
/** @type {import("svelte").Component<any>} */
let performancePage;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  shareSummary = /** @type {typeof shareSummary} */ (
    await vite.ssrLoadModule("/src/lib/share-summary.ts")
  );
  crashDetailPage = (
    await vite.ssrLoadModule("/src/routes/projects/[slug]/crashes/[artifactId]/+page.svelte")
  ).default;
  mutationReportComponent = (await vite.ssrLoadModule("/src/lib/components/MutationReport.svelte"))
    .default;
  projectMutantsPage = (
    await vite.ssrLoadModule("/src/routes/projects/[slug]/mutants/+page.svelte")
  ).default;
  performancePage = (await vite.ssrLoadModule("/src/routes/performance/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

/** @param {"public" | "private"} visibility */
function sampleProject(visibility) {
  return {
    id: "7",
    publicId: "019c1234-5678-7abc-8def-aaaaaaaaaaaa",
    slug: "garimpo",
    repository: "lorenzolfm/garimpo",
    defaultBranch: "main",
    visibility,
    mode: /** @type {const} */ ("gate"),
    enabled: true,
    appVisible: true,
    managedInGit: true,
    holdBotPullRequests: false,
    configSyncError: null,
    configSyncErrorAt: null,
    badgeToken: "secret-badge-token-do-not-leak",
  };
}

/** @param {"public" | "private"} visibility */
function sampleCrashPageData(visibility) {
  const project = sampleProject(visibility);
  return {
    project,
    fuzzTargetCount: 1,
    unacknowledgedCrashCount: 1,
    pageTitle: "cbor_reader (panic) · garimpo",
    report: {
      project,
      artifactPublicId: "019c1234-5678-7abc-8def-0123456789ab",
      relativePath: "crashes/cbor_reader-panic",
      sizeBytes: 6,
      acknowledgedAt: null,
      createdAt: "2026-12-30T10:00:00.000Z",
      runId: "99",
      runPublicId: "019c1234-5678-7abc-8def-cccccccccccc",
      jobId: "42",
      jobPublicId: "019c1234-5678-7abc-8def-dddddddddddd",
      targetName: "cbor_reader",
      commitSha: "05ad1983590598ab802aa941133d5ca4a2bb9cb2",
      commitUrl: "https://github.com/lorenzolfm/garimpo/commit/05ad1983590598ab802aa941133d5ca4",
      kind: /** @type {const} */ ("panic"),
      filename: "cbor_reader-05ad1983-panic",
      sha256Hex: "deadbeef".repeat(8),
      signature: "cbor_reader-panic-a1b2c3d4e5f60718",
      errorSummary: "thread panicked at src/cbor.rs:42",
      stackLines: ["0: cbor_reader::parse", "1: libfuzzer_sys::main"],
      reproducerCommand: "cargo fuzz run cbor_reader cbor_reader-05ad1983-panic",
      inlineReproducerScript: null,
      regressionTest: "#[test] fn repro() {}",
      payloadPreview: null,
      groupAcknowledgedAt: null,
      occurrences: [],
      totalOccurrenceCount: 1,
    },
  };
}

/** @param {boolean} withDetails */
function sampleMutationReport(withDetails) {
  return {
    jobId: "42",
    runId: "99",
    target: "mutants-workspace",
    tool: /** @type {const} */ ("cargo_mutants"),
    incomplete: false,
    shardIndex: null,
    shardCount: null,
    offset: 0,
    details: withDetails
      ? {
          caught: 42n,
          missed: 3n,
          timeout: 1n,
          unviable: 2n,
          total: 50n,
          survivorsTruncated: false,
          newlyMissed: 1n,
          previousRunId: undefined,
          nextOffset: undefined,
          survivors: [],
          clusters: [],
          tool: 1,
        }
      : undefined,
  };
}

const PUBLIC_PROJECT = Object.freeze({
  repository: "lorenzolfm/garimpo",
  visibility: /** @type {const} */ ("public"),
});
const COMMIT_SHA = "05ad1983590598ab802aa941133d5ca4a2bb9cb2";

/**
 * @param {Partial<import("../src/lib/share-summary").CrashShareSummaryInput>} [overrides]
 */
function crashSummary(overrides = {}) {
  return shareSummary.formatCrashShareSummary({
    project: PUBLIC_PROJECT,
    targetName: "cbor_reader",
    kind: "panic",
    commitSha: COMMIT_SHA,
    ...overrides,
  });
}

/**
 * @param {Partial<import("../src/lib/share-summary").MutationShareSummaryInput>} [overrides]
 */
function mutationSummary(overrides = {}) {
  return shareSummary.formatMutationShareSummary({
    project: PUBLIC_PROJECT,
    target: "mutants-workspace",
    tool: "cargo_mutants",
    shardIndex: null,
    shardCount: null,
    incomplete: false,
    caught: 42n,
    missed: 3n,
    timeout: 1n,
    unviable: 2n,
    total: 50n,
    ...overrides,
  });
}

/**
 * @param {Partial<import("../src/lib/share-summary").PerformanceShareSummaryInput>} [overrides]
 */
function performanceSummary(overrides = {}) {
  return shareSummary.formatPerformanceShareSummary({
    project: PUBLIC_PROJECT,
    windowDays: 30,
    totalRuns: 64,
    runP50Seconds: 120,
    runP95Seconds: 420,
    queueWaitP50Seconds: 4.2,
    ...overrides,
  });
}

/**
 * @param {"public" | "private"} visibility
 * @param {Partial<import("../src/lib/performance").PerformanceSummaryView>} [summaryOverrides]
 */
function samplePerformancePageData(visibility, summaryOverrides = {}) {
  const project = {
    id: "1",
    slug: "garimpo",
    repository: "lorenzolfm/garimpo",
    visibility,
  };
  return {
    pageTitle: "Performance",
    windowDays: 30,
    state: {
      kind: /** @type {const} */ ("ready"),
      selectedSlug: "garimpo",
      selectedCheck: null,
      projects: [project],
      performance: {
        project,
        windowStart: "2026-11-14T00:00:00.000Z",
        windowEnd: "2026-12-14T00:00:00.000Z",
        summary: {
          totalRuns: 64,
          runP50Seconds: 120,
          runP95Seconds: 420,
          queueWaitP50Seconds: 4.2,
          queueWaitP95Seconds: 18,
          totalTerminalJobs: 128,
          infraFailures: 0,
          codeFailures: 0,
          infraFailureRate: 0,
          codeFailureRate: 0,
          flakyPairs: 0,
          evaluatedPairs: 60,
          flakyRate: 0,
          ...summaryOverrides,
        },
        runDurationDaily: [],
        pushToResult: [],
        checkDurationSeries: [],
        queueWaitDaily: [],
        workerUtilisation: [],
        failureRateDaily: [],
        flakyRateDaily: [],
        flakyChecks: [],
        insights: [],
      },
    },
  };
}

describe("shareSummary unit formatting", () => {
  it("formats a public crash summary in Markdown and plain text", () => {
    assert.equal(
      crashSummary(),
      "Fuzz crash caught on `lorenzolfm/garimpo`: `cbor_reader` (`panic`) " +
        "at commit `05ad19835905`.\n— garimpo.lorenzo.sh",
    );
    assert.equal(
      crashSummary({ format: "text" }),
      "Fuzz crash caught on lorenzolfm/garimpo: cbor_reader (panic) " +
        "at commit 05ad19835905.\n— garimpo.lorenzo.sh",
    );
  });

  it("formats a public mutation report summary with and without total", () => {
    assert.equal(
      mutationSummary(),
      "Mutation testing on `lorenzolfm/garimpo` (`mutants-workspace`, cargo-mutants): " +
        "42 killed / 48 tested (50 total).\n— garimpo.lorenzo.sh",
    );
    assert.equal(
      mutationSummary({
        target: "frontend-unit",
        tool: "stryker",
        caught: 1200n,
        missed: 50n,
        timeout: 0n,
        unviable: 10n,
        total: undefined,
        format: "text",
      }),
      "Mutation testing on lorenzolfm/garimpo (frontend-unit, stryker): " +
        "1,200 killed / 1,260 tested.\n— garimpo.lorenzo.sh",
    );
  });

  it("says when the counts cover one shard or an incomplete run", () => {
    assert.equal(
      mutationSummary({ shardIndex: 0, shardCount: 7 }),
      "Mutation testing on `lorenzolfm/garimpo` " +
        "(`mutants-workspace`, cargo-mutants, shard 0/7): " +
        "42 killed / 48 tested (50 total).\n— garimpo.lorenzo.sh",
    );
    assert.equal(
      mutationSummary({ shardIndex: 6, shardCount: 7, incomplete: true, total: undefined }),
      "Mutation testing on `lorenzolfm/garimpo` " +
        "(`mutants-workspace`, cargo-mutants, shard 6/7, incomplete run): " +
        "42 killed / 48 tested.\n— garimpo.lorenzo.sh",
    );
  });

  it("formats a public CI performance summary in Markdown and plain text", () => {
    assert.equal(
      performanceSummary(),
      "CI performance on `lorenzolfm/garimpo` (30d, 64 runs): " +
        "p50 2m 00s, p95 7m 00s, queue wait p50 4.2s.\n— garimpo.lorenzo.sh",
    );
    assert.equal(
      performanceSummary({
        windowDays: 7,
        totalRuns: 1200,
        runP50Seconds: 90,
        runP95Seconds: 240,
        queueWaitP50Seconds: 2.5,
        format: "text",
      }),
      "CI performance on lorenzolfm/garimpo (7d, 1,200 runs): " +
        "p50 1m 30s, p95 4m 00s, queue wait p50 2.5s.\n— garimpo.lorenzo.sh",
    );
  });

  it("omits null latency fields and singularizes one run in performance summaries", () => {
    assert.equal(
      performanceSummary({
        windowDays: 7,
        totalRuns: 1,
        runP50Seconds: 45,
        runP95Seconds: null,
        queueWaitP50Seconds: null,
      }),
      "CI performance on `lorenzolfm/garimpo` (7d, 1 run): p50 45s.\n— garimpo.lorenzo.sh",
    );
    assert.equal(
      performanceSummary({
        runP50Seconds: null,
        runP95Seconds: Number.NaN,
        queueWaitP50Seconds: 0,
      }),
      "CI performance on `lorenzolfm/garimpo` (30d, 64 runs): " +
        "queue wait p50 0.0s.\n— garimpo.lorenzo.sh",
    );
  });

  it("returns null for invalid performance windows, runs, or latencies", () => {
    for (const totalRuns of [
      0,
      -1,
      1.5,
      0xffff_ffff + 1,
      1e21,
      Number.NaN,
      Number.POSITIVE_INFINITY,
    ]) {
      assert.equal(performanceSummary({ totalRuns }), null, `totalRuns ${String(totalRuns)}`);
    }
    for (const windowDays of [0, -7, 3, 7.5, 365, 1e25, Number.NaN, Number.POSITIVE_INFINITY]) {
      assert.equal(
        performanceSummary({ windowDays: /** @type {any} */ (windowDays) }),
        null,
        `windowDays ${String(windowDays)}`,
      );
    }
    assert.equal(
      performanceSummary({
        runP50Seconds: null,
        runP95Seconds: null,
        queueWaitP50Seconds: null,
      }),
      null,
    );
    assert.equal(
      performanceSummary({
        runP50Seconds: Number.NaN,
        runP95Seconds: Number.POSITIVE_INFINITY,
        queueWaitP50Seconds: -1,
      }),
      null,
    );
    assert.equal(
      performanceSummary({
        runP50Seconds: 1e25,
        runP95Seconds: null,
        queueWaitP50Seconds: null,
      }),
      null,
    );
    assert.equal(
      performanceSummary({
        runP50Seconds: 420,
        runP95Seconds: 120,
      }),
      null,
    );
  });

  it("returns null for private projects", () => {
    const project = { ...PUBLIC_PROJECT, visibility: /** @type {const} */ ("private") };
    assert.equal(crashSummary({ project }), null);
    assert.equal(mutationSummary({ project }), null);
    assert.equal(performanceSummary({ project }), null);
  });

  it("accepts every repository and target name that the database accepts", () => {
    for (const repository of ["octo/dotfiles.local", "octo/site.home", "o-1/.github", "o/a..b"]) {
      const project = { ...PUBLIC_PROJECT, repository };
      assert.ok(crashSummary({ project })?.includes(`\`${repository}\``), repository);
      assert.ok(mutationSummary({ project })?.includes(`\`${repository}\``), repository);
      assert.ok(performanceSummary({ project })?.includes(`\`${repository}\``), repository);
    }
    for (const name of ["a", "localhost-proxy", "runs_1", "a".repeat(64)]) {
      assert.ok(crashSummary({ targetName: name })?.includes(`\`${name}\``), name);
      assert.ok(mutationSummary({ target: name })?.includes(`\`${name}\``), name);
    }
  });

  it("refuses text that is not a repository, target name or commit", () => {
    const unsafeTargets = [
      "",
      "a".repeat(65),
      "https://garimpo.tail1234.ts.net/runs/42",
      "https:\u200b//garimpo.tail1234.ts\u200b.net",
      "garimpo.tail1234.ts.net",
      "http://localhost:8080/runs/1",
      "worker.internal",
      "10.0.0.5",
      "/runs/42",
      "/var/lib/garimpo",
      "Bearer super-secret-token",
      "token=abc123",
      "ghp_16C7e42F292c6912E7710c838347Ae178B4a",
      "@everyone",
      "<img src=x>",
      "cbor_reader\n0: panic::trace",
      "cbor_reader\n",
      "cbor_\u0000reader",
      "cbor_\u202ereader",
      "[click](https://evil.example)",
      "target`injected`",
    ];
    for (const unsafe of unsafeTargets) {
      const label = JSON.stringify(unsafe);
      assert.equal(crashSummary({ targetName: unsafe }), null, `crash target ${label}`);
      assert.equal(mutationSummary({ target: unsafe }), null, `mutation target ${label}`);
    }

    const unsafeRepositories = [
      "",
      "garimpo",
      "lorenzolfm/..",
      "../garimpo",
      "lorenzolfm/garimpo/runs",
      "lorenzolfm/garimpo\n",
      "https://garimpo.tail1234.ts.net/lorenzolfm/garimpo",
    ];
    for (const repository of unsafeRepositories) {
      const label = JSON.stringify(repository);
      const project = { ...PUBLIC_PROJECT, repository };
      assert.equal(crashSummary({ project }), null, `crash repository ${label}`);
      assert.equal(mutationSummary({ project }), null, `mutation repository ${label}`);
      assert.equal(performanceSummary({ project }), null, `performance repository ${label}`);
    }

    for (const commitSha of ["", "not-a-sha", "05ad19835905", `${COMMIT_SHA}\n`]) {
      assert.equal(crashSummary({ commitSha }), null, `commit ${JSON.stringify(commitSha)}`);
    }
  });
});

describe("shareSummary SSR rendering", () => {
  it("renders Copy shareable summary on public crash pages and hides it on private ones", () => {
    const publicHtml = render(crashDetailPage, {
      props: { data: sampleCrashPageData("public"), form: null },
    }).body;
    assert.match(publicHtml, /Copy shareable summary/);
    assert.match(publicHtml, /aria-label="Copy shareable summary for cbor_reader crash"/);
    assert.match(publicHtml, /role="status"[^>]*aria-live="polite"/);

    const privateHtml = render(crashDetailPage, {
      props: { data: sampleCrashPageData("private"), form: null },
    }).body;
    assert.doesNotMatch(privateHtml, /Copy shareable summary/);
  });

  it("renders Copy shareable summary on public loaded MutationReport only", () => {
    const publicLoadedHtml = render(mutationReportComponent, {
      props: {
        report: sampleMutationReport(true),
        projectPage: true,
        project: sampleProject("public"),
      },
    }).body;
    assert.match(publicLoadedHtml, /Copy shareable summary/);
    assert.match(
      publicLoadedHtml,
      /aria-label="Copy shareable summary for mutants-workspace mutation report"/,
    );
    assert.match(publicLoadedHtml, /role="status"[^>]*aria-live="polite"/);

    const publicUnloadedHtml = render(mutationReportComponent, {
      props: {
        report: sampleMutationReport(false),
        projectPage: true,
        project: sampleProject("public"),
      },
    }).body;
    assert.doesNotMatch(publicUnloadedHtml, /Copy shareable summary/);

    const privateLoadedHtml = render(mutationReportComponent, {
      props: {
        report: sampleMutationReport(true),
        projectPage: true,
        project: sampleProject("private"),
      },
    }).body;
    assert.doesNotMatch(privateLoadedHtml, /Copy shareable summary/);

    const omittedProjectHtml = render(mutationReportComponent, {
      props: {
        report: sampleMutationReport(true),
      },
    }).body;
    assert.doesNotMatch(omittedProjectHtml, /Copy shareable summary/);
  });

  it("passes the project through the project mutants page", () => {
    const publicPageHtml = render(projectMutantsPage, {
      props: {
        data: {
          project: sampleProject("public"),
          fuzzTargetCount: 0,
          unacknowledgedCrashCount: 0,
          pageTitle: "garimpo · Mutants",
          targets: [],
          reports: [sampleMutationReport(true)],
          schedules: [],
        },
        form: null,
      },
    }).body;
    assert.match(publicPageHtml, /Copy shareable summary/);

    const privatePageHtml = render(projectMutantsPage, {
      props: {
        data: {
          project: sampleProject("private"),
          fuzzTargetCount: 0,
          unacknowledgedCrashCount: 0,
          pageTitle: "garimpo · Mutants",
          targets: [],
          reports: [sampleMutationReport(true)],
          schedules: [],
        },
        form: null,
      },
    }).body;
    assert.doesNotMatch(privatePageHtml, /Copy shareable summary/);
  });

  it("renders Copy shareable summary on public performance pages with runs only", () => {
    const publicHtml = render(performancePage, {
      props: { data: samplePerformancePageData("public") },
    }).body;
    assert.match(publicHtml, /Copy shareable summary/);
    assert.match(
      publicHtml,
      /aria-label="Copy shareable summary for lorenzolfm\/garimpo performance"/,
    );
    assert.match(publicHtml, /role="status"[^>]*aria-live="polite"/);

    const privateHtml = render(performancePage, {
      props: { data: samplePerformancePageData("private") },
    }).body;
    assert.doesNotMatch(privateHtml, /Copy shareable summary/);

    const stalePublicListData = samplePerformancePageData("public");
    stalePublicListData.state.performance.project = {
      ...stalePublicListData.state.performance.project,
      visibility: "private",
    };
    const stalePublicListHtml = render(performancePage, {
      props: { data: stalePublicListData },
    }).body;
    assert.doesNotMatch(stalePublicListHtml, /Copy shareable summary/);

    const zeroRunsHtml = render(performancePage, {
      props: { data: samplePerformancePageData("public", { totalRuns: 0 }) },
    }).body;
    assert.doesNotMatch(zeroRunsHtml, /Copy shareable summary/);

    const errorHtml = render(performancePage, {
      props: {
        data: {
          pageTitle: "Performance",
          windowDays: 30,
          state: {
            kind: "performance_error",
            selectedSlug: "garimpo",
            selectedCheck: null,
            projects: [
              {
                id: "1",
                slug: "garimpo",
                repository: "lorenzolfm/garimpo",
                visibility: "public",
              },
            ],
            problem: "upstream error",
          },
        },
      },
    }).body;
    assert.doesNotMatch(errorHtml, /Copy shareable summary/);
  });
});
