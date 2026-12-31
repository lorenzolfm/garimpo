import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

const TEST_REPORT_SOURCE_PATH = new URL("../src/lib/components/TestReport.svelte", import.meta.url);
const testReportSource = readFileSync(TEST_REPORT_SOURCE_PATH, "utf8");

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let TestReport;
/** @type {typeof import("../src/lib/components/TestReport.svelte").formatFailureTraceAriaLabel} */
let formatFailureTraceAriaLabel;
/** @type {typeof import("../src/lib/components/TestReport.svelte").handleFailureFilterKeydown} */
let handleFailureFilterKeydown;
/** @type {typeof import("../src/lib/proto/garimpo/v1/control")} */
let controlProto;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  const testReportModule = await vite.ssrLoadModule("/src/lib/components/TestReport.svelte");
  TestReport = testReportModule.default;
  formatFailureTraceAriaLabel = testReportModule.formatFailureTraceAriaLabel;
  handleFailureFilterKeydown = testReportModule.handleFailureFilterKeydown;
  controlProto = /** @type {typeof import("../src/lib/proto/garimpo/v1/control")} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts")
  );
});

after(async () => {
  if (vite !== undefined) {
    await vite.close();
  }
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

describe("TestReport accessibility and mobile layout", () => {
  it("omits aria-controls on collapsed failure rows and enforces mobile touch target size", () => {
    const report = makeReport({
      passed: 10,
      failed: 2,
      durationMs: 2500,
      failures: [
        makeFailure({
          classname: "auth::session",
          name: "rejects_expired_token",
          message: "expected 401",
          trace: "panic at src/auth.rs:88",
        }),
        makeFailure({
          classname: "billing",
          name: "rounds_cents",
          message: "expected 100",
        }),
      ],
    });

    const { body } = render(TestReport, { props: { report } });
    const collapsedButtons = [...body.matchAll(/<button\b([^>]*aria-expanded="false"[^>]*)>/g)];
    assert.equal(collapsedButtons.length, 2, "expected two collapsed failure disclosure buttons");

    for (const [, attrs] of collapsedButtons) {
      assert.doesNotMatch(
        attrs,
        /\baria-controls=/,
        "collapsed disclosure button must omit aria-controls when panel is unmounted",
      );
      assert.match(attrs, /\bmin-h-11\b/, "failure trigger must enforce 44px mobile touch target");
      assert.match(attrs, /\bsm:min-h-9\b/, "failure trigger must enforce 36px desktop height");
    }

    assert.match(
      testReportSource,
      /aria-controls=\{isExpanded \? panelId : undefined\}/,
      "disclosure trigger must bind aria-controls only while expanded",
    );
  });

  it("renders role=status on the failing tests count heading and empty-filter state", () => {
    const report = makeReport({
      failed: 1,
      failures: [makeFailure({ name: "test_timeout", message: "timed out" })],
    });

    const { body } = render(TestReport, { props: { report } });
    const headingMatch = body.match(/<h4\b([^>]*)>[\s\S]*?Failing tests \(1\)[\s\S]*?<\/h4>/);
    assert.ok(headingMatch, "expected failing tests count heading");
    assert.match(
      headingMatch[1],
      /\brole="status"/,
      "failing tests count heading must expose role=status",
    );

    assert.match(
      testReportSource,
      /<p\b[^>]*role="status"[^>]*>\s*\{emptyFilterPrefix\} match "\{trimmedFailureQuery\}"\./,
      "empty-filter message must expose role=status",
    );
  });

  it("applies responsive width via TextInput wrapperClass instead of class", () => {
    const report = makeReport({
      failed: 1,
      failures: [makeFailure({ name: "test_layout", message: "overflow" })],
    });

    const { body } = render(TestReport, { props: { report } });
    const wrapperPattern = new RegExp(
      "<div\\b([^>]*\\bw-full\\b[^>]*\\bsm:w-56\\b[^>]*)>" +
        '\\s*(?:<!--[\\s\\S]*?-->\\s*)*<input\\b([^>]*type="search"[^>]*)>',
    );
    const wrappedInputMatch = body.match(wrapperPattern);
    assert.ok(
      wrappedInputMatch,
      "expected FormControlWrapper div with w-full sm:w-56 wrapping the search input",
    );
    assert.doesNotMatch(
      wrappedInputMatch[2],
      /\bsm:w-56\b/,
      "responsive width should live on wrapperClass rather than the inner input",
    );
  });

  it("handles Escape by clearing a non-empty query or blurring an empty input", () => {
    let stopped = 0;
    let blurred = 0;
    const input = {
      blur() {
        blurred += 1;
      },
    };

    const ignored = handleFailureFilterKeydown(
      {
        key: "Enter",
        stopPropagation() {
          stopped += 1;
        },
      },
      "auth",
      input,
    );
    assert.equal(ignored, "auth");
    assert.equal(stopped, 0);
    assert.equal(blurred, 0);

    const cleared = handleFailureFilterKeydown(
      {
        key: "Escape",
        stopPropagation() {
          stopped += 1;
        },
      },
      "auth",
      input,
    );
    assert.equal(cleared, "");
    assert.equal(stopped, 1, "clearing a non-empty filter query must stop Escape propagation");
    assert.equal(blurred, 0, "clearing a non-empty filter query must keep focus in the input");

    const keptEmpty = handleFailureFilterKeydown(
      {
        key: "Escape",
        stopPropagation() {
          stopped += 1;
        },
      },
      "",
      input,
    );
    assert.equal(keptEmpty, "");
    assert.equal(stopped, 1, "Escape on an empty input must not stop propagation");
    assert.equal(blurred, 1, "Escape on an empty input must blur the input");

    assert.match(testReportSource, /bind:element=\{filterInputElement\}/);
    assert.match(testReportSource, /onkeydown=\{onFilterKeydown\}/);
  });

  it("makes expanded failure trace <pre> keyboard-focusable with region role and label", () => {
    assert.equal(
      formatFailureTraceAriaLabel("auth::session::rejects_expired_token"),
      "Failure trace for auth::session::rejects_expired_token",
    );
    assert.equal(formatFailureTraceAriaLabel(""), "Failure trace");

    const preMatch = testReportSource.match(/<pre\b([\s\S]*?)>\{failure\.trace\}<\/pre>/);
    assert.ok(preMatch, "expected scrollable failure trace <pre> element");
    assert.match(preMatch[1], /\brole="region"/);
    assert.match(preMatch[1], /\btabindex="0"/);
    assert.match(preMatch[1], /\baria-label=\{formatFailureTraceAriaLabel\(displayName\)\}/);
  });

  it("shows total duration in Suites disclosure meta without repeating suite count", () => {
    const suites = [
      { name: "cargo-nextest", passed: 8, failed: 0, errored: 0, skipped: 0, durationMs: 1200 },
      { name: "pytest", passed: 4, failed: 0, errored: 0, skipped: 0, durationMs: 800 },
    ];

    const withDuration = render(TestReport, {
      props: { report: makeReport({ passed: 12, durationMs: 2000, suites }) },
    }).body;
    const summaryWithDur = withDuration.match(/<summary\b[^>]*>([\s\S]*?)<\/summary>/)?.[1];
    assert.ok(summaryWithDur, "expected Suites disclosure <summary>");
    assert.match(summaryWithDur, /Suites \(2\)/);
    assert.match(summaryWithDur, /2\.00s total/);
    assert.doesNotMatch(summaryWithDur, /\b2 suites\b/);

    const withoutDuration = render(TestReport, {
      props: { report: makeReport({ passed: 12, durationMs: undefined, suites }) },
    }).body;
    const summaryWithoutDur = withoutDuration.match(/<summary\b[^>]*>([\s\S]*?)<\/summary>/)?.[1];
    assert.ok(summaryWithoutDur, "expected Suites disclosure <summary> without duration");
    assert.match(summaryWithoutDur, /Suites \(2\)/);
    assert.doesNotMatch(summaryWithoutDur, /\btotal\b/);
    assert.doesNotMatch(summaryWithoutDur, /\b2 suites\b/);
  });
});
