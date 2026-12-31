import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";
import {
  formatDurationDeltaMs,
  formatDurationMs,
  formatDurationSeconds,
  MISSING_DURATION_LABEL,
  MISSING_DURATION_SYMBOL,
} from "../src/lib/diagnostic-duration.ts";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("svelte").createRawSnippet} */
let createRawSnippet;
/** @type {import("svelte").Component<any>} */
let DiagnosticSection;
/** @type {import("svelte").Component<any>} */
let DataTable;
/** @type {import("svelte").Component<any>} */
let TestTimings;
/** @type {import("svelte").Component<any>} */
let CargoTimings;
/** @type {import("svelte").Component<any>} */
let TestReport;
/** @type {import("svelte").Component<any>} */
let RunArtifactsSection;
/** @type {typeof import("../src/lib/proto/garimpo/v1/control")} */
let controlProto;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ createRawSnippet } = await vite.ssrLoadModule("svelte"));
  DiagnosticSection = (await vite.ssrLoadModule("/src/lib/components/ui/DiagnosticSection.svelte"))
    .default;
  DataTable = (await vite.ssrLoadModule("/src/lib/components/ui/DataTable.svelte")).default;
  TestTimings = (await vite.ssrLoadModule("/src/lib/components/TestTimings.svelte")).default;
  CargoTimings = (await vite.ssrLoadModule("/src/lib/components/CargoTimings.svelte")).default;
  TestReport = (await vite.ssrLoadModule("/src/lib/components/TestReport.svelte")).default;
  RunArtifactsSection = (await vite.ssrLoadModule("/src/lib/components/RunArtifactsSection.svelte"))
    .default;
  controlProto = /** @type {typeof import("../src/lib/proto/garimpo/v1/control")} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts")
  );
});

after(async () => {
  await vite.close();
});

describe("diagnostic duration formatter", () => {
  it("formats milliseconds with fixed precision and clean unit rollover", () => {
    assert.equal(formatDurationMs(undefined), null);
    assert.equal(formatDurationMs(null), null);
    assert.equal(formatDurationMs(-5), null);
    assert.equal(formatDurationMs(Number.NaN), null);
    assert.equal(formatDurationMs(Number.POSITIVE_INFINITY), null);
    assert.equal(formatDurationMs(-0), "0ms");
    assert.equal(formatDurationMs(0), "0ms");
    assert.equal(formatDurationMs(42.4), "42ms");
    assert.equal(formatDurationMs(840), "840ms");
    assert.equal(formatDurationMs(999.6), "1.00s");
    assert.equal(formatDurationMs(1000), "1.00s");
    assert.equal(formatDurationMs(9400), "9.40s");
    assert.equal(formatDurationMs(14_820), "14.82s");
    assert.equal(formatDurationMs(59_999), "1m 0.0s");
    assert.equal(formatDurationMs(74_200), "1m 14.2s");
    assert.equal(formatDurationMs(119_990), "2m 0.0s");
  });

  it("formats seconds using the same fixed-precision scale", () => {
    assert.equal(formatDurationSeconds(undefined), null);
    assert.equal(formatDurationSeconds(null), null);
    assert.equal(formatDurationSeconds(-0.1), null);
    assert.equal(formatDurationSeconds(Number.MAX_VALUE), null);
    assert.equal(formatDurationSeconds(0), "0ms");
    assert.equal(formatDurationSeconds(0.03), "30ms");
    assert.equal(formatDurationSeconds(9), "9.00s");
    assert.equal(formatDurationSeconds(24.1), "24.10s");
    assert.equal(formatDurationSeconds(184.5), "3m 4.5s");
  });

  it("formats signed millisecond deltas with explicit signs and unsigned zero", () => {
    assert.equal(formatDurationDeltaMs(undefined), null);
    assert.equal(formatDurationDeltaMs(null), null);
    assert.equal(formatDurationDeltaMs(Number.NaN), null);
    assert.equal(formatDurationDeltaMs(Number.POSITIVE_INFINITY), null);
    assert.equal(formatDurationDeltaMs(Number.NEGATIVE_INFINITY), null);
    assert.equal(formatDurationDeltaMs(0), "0ms");
    assert.equal(formatDurationDeltaMs(-0), "0ms");
    assert.equal(formatDurationDeltaMs(0.2), "0ms");
    assert.equal(formatDurationDeltaMs(-0.2), "0ms");
    assert.equal(formatDurationDeltaMs(0.49), "0ms");
    assert.equal(formatDurationDeltaMs(-0.49), "0ms");
    assert.equal(formatDurationDeltaMs(0.5), "+1ms");
    assert.equal(formatDurationDeltaMs(-0.5), "-1ms");
    assert.equal(formatDurationDeltaMs(2150), "+2.15s");
    assert.equal(formatDurationDeltaMs(-300), "-300ms");
    assert.equal(formatDurationDeltaMs(-1250), "-1.25s");
    assert.equal(formatDurationDeltaMs(65_400), "+1m 5.4s");
    assert.equal(MISSING_DURATION_SYMBOL, "—");
    assert.equal(MISSING_DURATION_LABEL, "Duration unavailable");
  });
});

describe("DiagnosticSection and DataTable chrome", () => {
  it("renders uppercase monospace h3, tabular metadata, and bordered disclosure", () => {
    const disclosureContent = createRawSnippet(() => ({
      render: () => "<p>Hidden table</p>",
    }));
    const { body } = render(DiagnosticSection, {
      props: {
        title: "Cargo Commands",
        meta: "3 commands · 38.45s",
        disclosure: {
          label: "Cargo commands (3)",
          meta: "38.45s total",
          open: true,
          content: disclosureContent,
        },
      },
    });
    assert.match(body, /<section\b[^>]*class="[^"]*\bspace-y-3\b[^"]*\bpx-5\b[^"]*\bpy-4\b[^"]*"/);
    assert.match(
      body,
      /<h3\b[^>]*class="[^"]*\bfont-mono\b[^"]*\buppercase\b[^"]*"[^>]*>\s*Cargo Commands\s*<\/h3>/,
    );
    assert.match(body, /\btabular-nums\b[^>]*>3 commands · 38\.45s/);
    assert.match(
      body,
      new RegExp(
        '<details\\b[^>]*\\bopen(?:=""|\\s|>)[^>]*' +
          'class="[^"]*\\bborder\\b[^"]*\\bborder-border-subtle\\b[^"]*"',
      ),
    );
    assert.doesNotMatch(body, /<details\b[^>]*class="[^"]*\boverflow-hidden\b[^"]*"/);
    assert.match(
      body,
      new RegExp(
        '<summary\\b[^>]*class="[^"]*\\bmin-h-11\\b[^"]*\\brounded-control\\b[^"]*' +
          '\\bgroup-open:rounded-b-none\\b[^"]*\\bsm:min-h-9\\b[^"]*"',
      ),
    );
    assert.match(
      body,
      /<div[^>]*class="[^"]*\boverflow-hidden\b[^"]*\brounded-b-control\b[^"]*\bborder-t\b[^"]*"/,
    );
    assert.match(body, /Cargo commands \(3\)/);
    assert.match(body, /38\.45s total/);

    const relaxed = render(DiagnosticSection, {
      props: {
        title: "Test Report",
        spacing: "relaxed",
      },
    }).body;
    assert.match(relaxed, /<section\b[^>]*class="[^"]*\bspace-y-4\b[^"]*"/);
    assert.doesNotMatch(relaxed, /<section\b[^>]*class="[^"]*\bspace-y-3\b[^"]*"/);

    assert.throws(
      () => render(DiagnosticSection, { props: { title: "   " } }).body,
      /title must be non-empty/,
    );
    assert.throws(
      () => render(DiagnosticSection, { props: { title: "Valid", ariaLabel: "   " } }).body,
      /ariaLabel must be non-empty/,
    );
    assert.throws(
      () => render(DiagnosticSection, { props: { title: "Valid", meta: "   " } }).body,
      /meta must be non-empty/,
    );
    assert.throws(
      () => render(DiagnosticSection, { props: { title: "Valid", spacing: "wide" } }).body,
      /unknown DiagnosticSectionSpacing/,
    );
    assert.throws(
      () =>
        render(DiagnosticSection, {
          props: {
            title: "Valid",
            disclosure: { label: "   ", content: disclosureContent },
          },
        }).body,
      /disclosure label must be non-empty/,
    );
    assert.throws(
      () =>
        render(DiagnosticSection, {
          props: {
            title: "Valid",
            disclosure: { label: "Rows", meta: "   ", content: disclosureContent },
          },
        }).body,
      /disclosure meta must be non-empty/,
    );
    assert.throws(
      () =>
        render(DiagnosticSection, {
          props: {
            title: "Valid",
            disclosure: { label: "Rows", content: null },
          },
        }).body,
      /disclosure content must be a snippet/,
    );
  });

  it("enables tabular-nums on DataTable by default", () => {
    const children = createRawSnippet(() => ({
      render: () => "<tr><td>row</td><td>1.25s</td></tr>",
    }));
    const { body } = render(DataTable, {
      props: {
        caption: "Sample timings",
        columns: [{ label: "Item" }, { label: "Duration", align: "right" }],
        children,
      },
    });
    assert.match(body, /<table\b[^>]*class="[^"]*\btabular-nums\b[^"]*"/);
  });
});

describe("Unified diagnostic viewers SSR", () => {
  it("numbers repeated nextest suites and formats durations and deltas in TestTimings", () => {
    const { body } = render(TestTimings, {
      props: {
        suites: [
          {
            testCount: 42,
            totalMs: 74_200,
            last: { name: "ci_runs::queue_timeout", aloneMs: 8400 },
            slowest: [
              { name: "ci_runs::queue_timeout", ms: 14_820, mainMs: 12_670 },
              { name: "worker::lease_renew", ms: 9400, mainMs: 9700 },
              { name: "github::webhook_verify", ms: 840 },
            ],
          },
          {
            testCount: 15,
            totalMs: 26_000,
            slowest: [{ name: "unit::fast", ms: 120, mainMs: 120 }],
          },
        ],
      },
    });
    assert.match(body, /<h3\b[^>]*>\s*Slowest tests \(Suite 1 of 2\)\s*<\/h3>/);
    assert.match(body, /<caption[^>]*>\s*Slowest tests \(Suite 1 of 2\)\s*<\/caption>/);
    assert.match(body, /<h3\b[^>]*>\s*Slowest tests \(Suite 2 of 2\)\s*<\/h3>/);
    assert.match(body, /<caption[^>]*>\s*Slowest tests \(Suite 2 of 2\)\s*<\/caption>/);
    assert.match(body, /42 tests in 1m 14\.2s/);
    assert.match(body, /15 tests in 26\.00s/);
    assert.match(body, /8\.40s/);
    assert.match(body, /14\.82s/);
    assert.match(body, /\+2\.15s/);
    assert.match(body, /9\.40s/);
    assert.match(body, /-300ms/);
    assert.match(body, /840ms/);
    assert.match(body, /aria-label="No main baseline">—/);
    assert.match(body, /120ms/);
    assert.match(body, /\b0ms\b/);
    const tabularMatches = body.match(/\btabular-nums\b/g) ?? [];
    assert.ok(
      tabularMatches.length >= 10,
      `expected tabular-nums across cells, got ${tabularMatches.length}`,
    );

    const edge = render(TestTimings, {
      props: {
        suites: [
          {
            testCount: 2,
            totalMs: 1000,
            slowest: [
              { name: "rounded_zero", ms: 100.2, mainMs: 100 },
              { name: "invalid_duration", ms: Number.NaN, mainMs: 100 },
            ],
          },
        ],
      },
    }).body;
    assert.doesNotMatch(edge, /\btext-status-warning-text\b/);
    assert.match(edge, /\b0ms\b/);
    assert.match(edge, /aria-label="Duration unavailable">—/);
    assert.doesNotMatch(edge, /No main baseline/);
  });

  it("wraps CargoTimings in DiagnosticSection with shared formatter and missing label", () => {
    const { body } = render(CargoTimings, {
      props: {
        timings: [
          {
            derivation: "garimpo-test",
            command: "cargo test --workspace",
            seconds: 24.1,
            external: 11,
            restoreId: 1,
            status: "finished",
            crates: ["serde", "tokio"],
          },
          {
            derivation: "garimpo-build",
            command: "cargo build --release",
            seconds: null,
            external: 3,
            restoreId: 1,
            status: "failed",
            crates: ["hyper"],
          },
        ],
      },
    });
    assert.match(
      body,
      /<h3\b[^>]*class="[^"]*\bfont-mono\b[^"]*\buppercase\b[^"]*"[^>]*>\s*Cargo Commands\s*<\/h3>/,
    );
    assert.match(body, /14 cache misses/);
    assert.match(body, /24\.10s/);
    assert.match(body, /aria-label="Duration unavailable">—/);
    assert.match(body, /<details\b[^>]*class="[^"]*\bborder\b[^"]*\bborder-border-subtle\b[^"]*"/);
    assert.match(body, /\btabular-nums\b/);

    const clean = render(CargoTimings, {
      props: {
        timings: [
          {
            derivation: "garimpo-test",
            command: "cargo test --workspace",
            seconds: 12.5,
            external: 0,
            restoreId: 1,
            status: "finished",
            crates: [],
          },
        ],
      },
    }).body;
    assert.doesNotMatch(clean, /cache miss/);
    assert.doesNotMatch(clean, /<div class="flex flex-wrap items-center gap-2">\s*<\/div>/);
  });

  it("renders TestReport with DiagnosticSection, tabular-nums, and missing duration", () => {
    const { body } = render(TestReport, {
      props: {
        report: {
          passed: 39,
          failed: 2,
          errored: 0,
          skipped: 1,
          durationMs: 74_200,
          suites: [
            {
              name: "integration",
              passed: 24,
              failed: 2,
              errored: 0,
              skipped: 1,
              durationMs: 48_200,
            },
            { name: "unit", passed: 15, failed: 0, errored: 0, skipped: 0 },
          ],
          failures: [
            {
              suite: "integration",
              classname: "ci_runs",
              name: "queue_timeout",
              kind: controlProto.JunitFailureKind.FAILURE,
              durationMs: 14_820,
              message: "timed out",
              traceTruncated: false,
            },
          ],
          truncatedFailures: 0,
          warnings: [],
        },
      },
    });
    assert.match(
      body,
      /<h3\b[^>]*class="[^"]*\bfont-mono\b[^"]*\buppercase\b[^"]*"[^>]*>\s*Test Report\s*<\/h3>/,
    );
    assert.match(body, /42 tests · 1m 14\.2s/);
    assert.match(body, /48\.20s/);
    assert.match(body, /14\.82s/);
    assert.match(body, /aria-label="Duration unavailable">—/);
    assert.match(body, /1m 14\.2s total/);
    assert.match(body, /<section\b[^>]*class="[^"]*\bspace-y-4\b[^"]*"/);
    assert.doesNotMatch(body, /<section\b[^>]*class="[^"]*\bspace-y-3\b[^"]*"/);
    const tabularMatches = body.match(/\btabular-nums\b/g) ?? [];
    assert.ok(
      tabularMatches.length >= 12,
      `expected tabular-nums across report, got ${tabularMatches.length}`,
    );

    const singleSuite = render(TestReport, {
      props: {
        report: {
          passed: 5,
          failed: 0,
          errored: 0,
          skipped: 0,
          durationMs: 1200,
          suites: [
            { name: "unit", passed: 5, failed: 0, errored: 0, skipped: 0, durationMs: 1200 },
          ],
          failures: [],
          truncatedFailures: 0,
          warnings: [],
        },
      },
    }).body;
    assert.doesNotMatch(singleSuite, /<details\b/);
  });

  it("applies tabular-nums to counts and byte sizes in RunArtifactsSection", () => {
    const { body } = render(RunArtifactsSection, {
      props: {
        runId: "42",
        artifacts: [
          {
            publicId: "01950000-0000-7000-8000-000000000001",
            jobId: "10",
            jobPublicId: "01950000-0000-7000-8000-000000000010",
            jobName: "build",
            attempt: 2,
            displayPath: "dist.tar.zst",
            artifactName: "dist",
            sizeBytes: 4096,
            createdAt: "2026-12-18T12:00:00.000Z",
          },
        ],
      },
    });
    assert.match(body, /tabular-nums[^>]*>\s*1 file\s*</);
    assert.match(body, /tabular-nums[^>]*>\s*1 artifact\s*</);
    assert.match(body, /tabular-nums[^>]*>\s*attempt 2\s*</);
    assert.match(body, /tabular-nums[^>]*>\s*4\.0 KiB\s*</);
  });
});
