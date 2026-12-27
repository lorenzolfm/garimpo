import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("../src/lib/junit-report")} */
let testReport;
/** @type {typeof import("../src/lib/proto/garimpo/v1/control")} */
let controlProto;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  testReport = /** @type {typeof import("../src/lib/junit-report")} */ (
    await vite.ssrLoadModule("/src/lib/junit-report.ts")
  );
  controlProto = /** @type {typeof import("../src/lib/proto/garimpo/v1/control")} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts")
  );
});

after(async () => {
  await vite.close();
});

/**
 * @param {Partial<import("../src/lib/proto/garimpo/v1/control").JunitTestFailure>} [overrides]
 * @returns {import("../src/lib/proto/garimpo/v1/control").JunitTestFailure}
 */
function makeFailure(overrides = {}) {
  return {
    suite: "unit",
    name: "test_checkout",
    kind: controlProto.JunitFailureKind.FAILURE,
    traceTruncated: false,
    ...overrides,
  };
}

/**
 * @param {Partial<import("../src/lib/proto/garimpo/v1/control").JunitTestReport>} [overrides]
 * @returns {import("../src/lib/proto/garimpo/v1/control").JunitTestReport}
 */
function makeReport(overrides = {}) {
  return {
    passed: 0,
    failed: 0,
    errored: 0,
    skipped: 0,
    suites: [],
    failures: [],
    truncatedFailures: 0,
    warnings: [],
    ...overrides,
  };
}

describe("test-report helpers", () => {
  it("formats durations across millisecond, second, and minute scales", () => {
    assert.equal(testReport.formatTestDuration(undefined), null);
    assert.equal(testReport.formatTestDuration(-1), null);
    assert.equal(testReport.formatTestDuration(0), "0ms");
    assert.equal(testReport.formatTestDuration(42), "42ms");
    assert.equal(testReport.formatTestDuration(1250), "1.25s");
    assert.equal(testReport.formatTestDuration(65_400), "1m 5.4s");
  });

  it("formats failure display names without duplicating classname prefixes", () => {
    assert.equal(
      testReport.formatFailureDisplayName(
        makeFailure({ classname: "auth::tests", name: "rejects" }),
      ),
      "auth::tests::rejects",
    );
    assert.equal(
      testReport.formatFailureDisplayName(
        makeFailure({ classname: "auth::tests", name: "auth::tests::rejects" }),
      ),
      "auth::tests::rejects",
    );
    assert.equal(
      testReport.formatFailureDisplayName(makeFailure({ classname: "setup", name: "setup" })),
      "setup",
    );
    assert.equal(
      testReport.formatFailureDisplayName(makeFailure({ classname: undefined, name: "bare_test" })),
      "bare_test",
    );
  });

  it("maps failure kind labels", () => {
    assert.equal(testReport.failureKindLabel(controlProto.JunitFailureKind.ERROR), "Error");
    assert.equal(testReport.failureKindLabel(controlProto.JunitFailureKind.FAILURE), "Failure");
    assert.equal(testReport.failureKindLabel(controlProto.JunitFailureKind.UNSPECIFIED), "Failure");
    assert.equal(
      testReport.failureKindLabel(
        /** @type {import("../src/lib/proto/garimpo/v1/control").JunitFailureKind} */ (99),
      ),
      "Failure",
    );
  });

  it("computes total test count and detects non-empty reports", () => {
    assert.equal(testReport.reportHasContent(undefined), false);
    assert.equal(testReport.reportHasContent(makeReport()), false);

    const passing = makeReport({ passed: 10, skipped: 2 });
    assert.equal(testReport.totalTestCount(passing), 12);
    assert.equal(testReport.reportHasContent(passing), true);

    const warningOnly = makeReport({ warnings: ["Skipped malformed JUnit XML"] });
    assert.equal(testReport.reportHasContent(warningOnly), true);
  });

  it("filters failures case-insensitively across display name, suite, and message", () => {
    const failures = [
      makeFailure({
        suite: "cargo-nextest",
        classname: "auth::session",
        name: "rejects_expired_token",
        message: "expected 401, got 200",
      }),
      makeFailure({
        suite: "pytest",
        classname: "tests.test_billing",
        name: "test_invoice_rounding",
        message: "ZeroDivisionError: division by zero",
      }),
      makeFailure({
        suite: "cargo-nextest",
        classname: undefined,
        name: "bare_test",
        message: undefined,
      }),
    ];

    assert.deepEqual(
      testReport.filterJunitFailures(failures, "   ").map((entry) => entry.index),
      [0, 1, 2],
    );
    assert.deepEqual(
      testReport.filterJunitFailures(failures, "AUTH::SESSION").map((entry) => entry.index),
      [0],
    );
    assert.deepEqual(
      testReport.filterJunitFailures(failures, "  pytest ").map((entry) => entry.index),
      [1],
    );
    assert.deepEqual(
      testReport.filterJunitFailures(failures, "division by zero").map((entry) => entry.index),
      [1],
    );
    assert.deepEqual(
      testReport.filterJunitFailures(failures, "cargo-nextest").map((entry) => entry.index),
      [0, 2],
    );
    assert.deepEqual(testReport.filterJunitFailures(failures, "nonexistent"), []);

    const oversized = Array.from({ length: testReport.JUNIT_FAILURES_PER_JOB_MAX + 1 }, () =>
      makeFailure(),
    );
    assert.throws(
      () => testReport.filterJunitFailures(oversized, ""),
      /JUNIT_FAILURES_PER_JOB_MAX/,
    );
  });

  it("formats failure count summaries across filtered and truncated states", () => {
    assert.equal(testReport.formatFailureCountSummary(3, 3, 0, false), "3");
    assert.equal(testReport.formatFailureCountSummary(3, 3, 5, false), "3 of 8");
    assert.equal(testReport.formatFailureCountSummary(1, 3, 0, true), "1 of 3");
    assert.equal(testReport.formatFailureCountSummary(1, 3, 5, true), "1 of 3 shown; 8 total");
    assert.equal(testReport.formatFailureCountSummary(0, 3, 5, true), "0 of 3 shown; 8 total");
    assert.throws(() => testReport.formatFailureCountSummary(4, 3, 0, true), /cannot exceed/);
    assert.throws(() => testReport.formatFailureCountSummary(-1, 3, 0, true), /shownCount/);
  });
});

describe("TestReport component SSR", () => {
  it("renders counts, failures, warnings, and truncation details", async () => {
    const { render } = await vite.ssrLoadModule("svelte/server");
    const { default: TestReport } = await vite.ssrLoadModule(
      "/src/lib/components/TestReport.svelte",
    );
    const report = makeReport({
      passed: 18,
      failed: 2,
      errored: 1,
      skipped: 3,
      durationMs: 4180,
      suites: [
        { name: "cargo-nextest", passed: 14, failed: 1, errored: 0, skipped: 2, durationMs: 2800 },
        { name: "pytest", passed: 4, failed: 1, errored: 1, skipped: 1, durationMs: 1380 },
      ],
      failures: [
        makeFailure({
          suite: "cargo-nextest",
          classname: "auth::session",
          name: "rejects_expired_token",
          kind: controlProto.JunitFailureKind.FAILURE,
          durationMs: 42,
          message: "assertion `left == right` failed: expected 401, got 200",
          trace: "thread 'auth::session::rejects_expired_token' panicked at src/auth.rs:88:9",
          traceTruncated: true,
          artifactPublicId: "art_01JUNIT",
        }),
        makeFailure({
          suite: "pytest",
          classname: "tests.test_billing",
          name: "test_invoice_rounding",
          kind: controlProto.JunitFailureKind.ERROR,
          durationMs: 1250,
          message: "ZeroDivisionError: division by zero",
        }),
      ],
      truncatedFailures: 4,
      warnings: ["Skipped malformed JUnit XML `broken.xml`: unexpected end of file"],
    });

    const { body } = render(TestReport, { props: { report } });
    assert.match(body, /Test Report/);
    assert.match(body, /24\s+tests/);
    assert.match(body, /4\.18s/);
    assert.match(body, /auth::session::rejects_expired_token/);
    assert.match(body, /tests\.test_billing::test_invoice_rounding/);
    assert.match(body, /Suites \(2\)/);
    assert.match(body, /<caption[^>]*>\s*Test suite breakdown\s*<\/caption>/);
    assert.match(body, /\boverflow-x-auto\b/);
    assert.match(body, /18 passed/);
    assert.match(body, /2 failed/);
    assert.match(body, /1 errored/);
    assert.match(body, /3 skipped/);
    const statusSpans = [...body.matchAll(/<span\b[^>]*role="status"[^>]*>/g)].map((m) => m[0]);
    assert.equal(statusSpans.length, 2, "expected one sr-only status span per CopyButton");
    for (const span of statusSpans) {
      assert.match(span, /\bsr-only\b/);
    }
    const searchInput = body.match(/<input\b[^>]*type="search"[^>]*>/)?.[0];
    assert.ok(searchInput, "expected failing tests search input");
    assert.match(searchInput, /placeholder="Filter failing tests\.\.\."/);
    assert.match(searchInput, /aria-label="Filter failing tests"/);
    assert.match(body, /aria-label="Copy test name auth::session::rejects_expired_token"/);
    assert.match(body, /aria-label="Copy test name tests\.test_billing::test_invoice_rounding"/);
    const disclosureButtons = [
      ...body.matchAll(/<button\b[^>]*aria-expanded="false"[^>]*aria-controls="([^"]+)"[^>]*>/g),
    ];
    assert.equal(
      disclosureButtons.length,
      2,
      "expected one non-nested disclosure button per failing test",
    );
    for (const [, summaryHtml] of body.matchAll(/<summary\b[^>]*>([\s\S]*?)<\/summary>/g)) {
      assert.doesNotMatch(
        summaryHtml,
        /<button\b/,
        "interactive button must not be nested inside a <summary>",
      );
    }
    for (const [, buttonHtml] of body.matchAll(/<button\b[^>]*>([\s\S]*?)<\/button>/g)) {
      assert.doesNotMatch(
        buttonHtml,
        /<button\b/,
        "interactive button must not be nested inside a <button>",
      );
    }
    assert.match(body, /Failing tests \(2 of 6\)/);
    assert.match(body, /\+4 more failing/);
    assert.match(body, /Skipped malformed JUnit XML/);
  });

  it("omits Copy name button when a failing test has an empty display name", async () => {
    const { render } = await vite.ssrLoadModule("svelte/server");
    const { default: TestReport } = await vite.ssrLoadModule(
      "/src/lib/components/TestReport.svelte",
    );
    const report = makeReport({
      failed: 1,
      failures: [makeFailure({ classname: undefined, name: "   ", message: "boom" })],
    });
    const { body } = render(TestReport, { props: { report } });
    assert.doesNotMatch(body, /Copy name/);
    assert.doesNotMatch(body, /Copy test name/);
  });

  it("renders all-passing confirmation without a failing tests section", async () => {
    const { render } = await vite.ssrLoadModule("svelte/server");
    const { default: TestReport } = await vite.ssrLoadModule(
      "/src/lib/components/TestReport.svelte",
    );
    const report = makeReport({ passed: 12, skipped: 1, durationMs: 850 });
    const { body } = render(TestReport, { props: { report } });
    assert.match(body, /All 12\s+tests passed/);
    assert.doesNotMatch(body, /Failing tests/);
  });
});
