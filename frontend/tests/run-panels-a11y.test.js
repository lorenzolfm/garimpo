import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

const RUN_SUMMARY_PANEL_PATH = new URL(
  "../src/lib/components/RunSummaryPanel.svelte",
  import.meta.url,
);
const RUN_ARTIFACTS_SECTION_PATH = new URL(
  "../src/lib/components/RunArtifactsSection.svelte",
  import.meta.url,
);

const runSummarySource = readFileSync(RUN_SUMMARY_PANEL_PATH, "utf8");
const runArtifactsSource = readFileSync(RUN_ARTIFACTS_SECTION_PATH, "utf8");

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/run-summary")} */
let runSummaryLib;
/** @type {import("svelte").Component<any>} */
let RunSummaryPanel;
/** @type {import("svelte").Component<any>} */
let RunArtifactsSection;
/**
 * @type {typeof import("../src/lib/components/ui/SegmentedToggle.svelte").nextEnabledOptionIndex}
 */
let nextEnabledOptionIndex;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  runSummaryLib = /** @type {typeof runSummaryLib} */ (
    await vite.ssrLoadModule("/src/lib/run-summary.ts")
  );
  RunSummaryPanel = (await vite.ssrLoadModule("/src/lib/components/RunSummaryPanel.svelte"))
    .default;
  RunArtifactsSection = (await vite.ssrLoadModule("/src/lib/components/RunArtifactsSection.svelte"))
    .default;
  ({ nextEnabledOptionIndex } = await vite.ssrLoadModule(
    "/src/lib/components/ui/SegmentedToggle.svelte",
  ));
});

after(async () => {
  if (vite !== undefined) {
    await vite.close();
  }
});

/**
 * @param {string} html
 * @returns {string}
 */
function stripComments(html) {
  return html.replace(/<!--[\s\S]*?-->/g, "");
}

/**
 * @param {string} classAttr
 * @param {string} context
 */
function assertMobileTouchTarget(classAttr, context) {
  assert.match(classAttr, /\bmin-h-11\b/, `${context} must keep 44px mobile touch target`);
  assert.match(classAttr, /\bsm:min-h-9\b/, `${context} must keep compact desktop height`);
  assert.doesNotMatch(
    classAttr,
    /(?:^|\s)min-h-9(?:\s|$)/,
    `${context} must not override mobile height with bare min-h-9`,
  );
}

/**
 * @param {string} tag
 * @returns {string}
 */
function extractClassAttr(tag) {
  const match = /\bclass="([^"]*)"/.exec(tag);
  assert.ok(match, `expected class attribute on ${tag}`);
  return match[1];
}

const sampleJobs = [
  {
    id: "101",
    name: "verify-very-long-integration-test-suite-name",
    kind: "step",
    state: "succeeded",
    attempt: 1,
    maxAttempts: 1,
    workerId: "1",
    exitCode: 0,
    summary: "`step verify` passed.",
    leaseExpiresAt: null,
    createdAt: null,
    updatedAt: null,
    startedAt: null,
    finishedAt: null,
    dependsOn: [],
  },
  {
    id: "102",
    name: "db:migrate-check",
    kind: "step",
    state: "failed",
    attempt: 1,
    maxAttempts: 1,
    workerId: "1",
    exitCode: 1,
    summary: "`step db:migrate-check` failed.",
    leaseExpiresAt: null,
    createdAt: null,
    updatedAt: null,
    startedAt: null,
    finishedAt: null,
    dependsOn: [],
  },
];

/** @type {import("../src/lib/runs").RunAnnotationView[]} */
const sampleAnnotations = [
  {
    id: "1",
    runId: "55",
    jobId: "101",
    context: "coverage-report",
    style: "success",
    markdown: "| Crate | Line % |\n| --- | ---: |\n| `worker` | 88.4% |",
    createdAt: null,
    updatedAt: null,
  },
  {
    id: "2",
    runId: "55",
    jobId: "102",
    context: "migration-drift",
    style: "warning",
    markdown: "Detected **1 unapplied migration** in `migrations/`.",
    createdAt: null,
    updatedAt: null,
  },
];

describe("RunSummaryPanel accessibility, scrolling, and touch targets", () => {
  it("renders focusable scroll region, tooltips, roving filters, and 44px mobile targets", () => {
    const items = runSummaryLib.buildRunSummaryItems(sampleJobs, sampleAnnotations);
    const body = stripComments(
      render(RunSummaryPanel, {
        props: {
          runId: "55",
          items,
          selectedJobId: "101",
          onSelectJob: () => {},
        },
      }).body,
    );

    const scrollRegionMatch = /<div\b[^>]*\bid="run-summary-body"[^>]*>/.exec(body);
    assert.ok(scrollRegionMatch, "expected #run-summary-body scroll region");
    const scrollRegionTag = scrollRegionMatch[0];
    assert.match(scrollRegionTag, /\btabindex="0"/);
    assert.match(scrollRegionTag, /\brole="region"/);
    assert.match(scrollRegionTag, /\baria-label="Run summary annotations"/);
    assert.match(scrollRegionTag, /\bfocus-visible:outline-2\b/);
    assert.match(scrollRegionTag, /\bfocus-visible:-outline-offset-2\b/);
    assert.match(body, /<div class="relative">\s*<div\b[^>]*\bid="run-summary-body"/);

    assert.match(body, /<h3\b[^>]*\btitle="Coverage Report"[^>]*>\s*Coverage Report\s*<\/h3>/);
    assert.match(
      body,
      new RegExp(
        '<span\\b[^>]*\\btitle="verify-very-long-integration-test-suite-name"[^>]*>' +
          "\\s*verify-very-long-integration-test-suite-name\\s*<\\/span>",
      ),
    );
    assert.match(body, /<h3\b[^>]*\btitle="Migration Drift"[^>]*>\s*Migration Drift\s*<\/h3>/);
    assert.match(
      body,
      /<span\b[^>]*\btitle="db:migrate-check"[^>]*>\s*db:migrate-check\s*<\/span>/,
    );

    const filterGroupPattern = new RegExp(
      '<div\\b[^>]*\\brole="group"[^>]*\\baria-label="Filter annotations by style"[^>]*>' +
        "([\\s\\S]*?)<\\/div>",
    );
    const filterGroupMatch = filterGroupPattern.exec(body);
    assert.ok(filterGroupMatch, "expected style filter group");
    const filterButtons = [...filterGroupMatch[1].matchAll(/<button\b[^>]*>[\s\S]*?<\/button>/g)];
    assert.equal(filterButtons.length, 3);
    assert.match(filterButtons[0][0], /\baria-pressed="true"/);
    assert.match(filterButtons[0][0], /\btabindex="0"/);
    assert.match(filterButtons[1][0], /\baria-pressed="false"/);
    assert.match(filterButtons[1][0], /\btabindex="-1"/);
    assert.match(filterButtons[2][0], /\baria-pressed="false"/);
    assert.match(filterButtons[2][0], /\btabindex="-1"/);
    for (const [buttonHtml] of filterButtons) {
      assertMobileTouchTarget(extractClassAttr(buttonHtml), "RunSummaryPanel style filter");
    }

    const allButtons = [...body.matchAll(/<button\b[^>]*>/g)].map((match) => match[0]);
    assert.ok(allButtons.length >= 6);
    for (const buttonTag of allButtons) {
      assertMobileTouchTarget(extractClassAttr(buttonTag), `RunSummaryPanel button ${buttonTag}`);
    }
  });

  it("guards collapsed aria-controls, wires verticalScrollFades, and supports arrow keys", () => {
    assert.match(runSummarySource, /aria-controls=\{!isCardCollapsed \? cardBodyId : undefined\}/);
    assert.match(
      runSummarySource,
      /aria-controls=\{!collapsed \? "run-summary-body" : undefined\}/,
    );
    assert.match(runSummarySource, /\bverticalScrollFades\(bodyElement\)/);
    assert.match(runSummarySource, /\bonscroll=\{updateScrollFades\}/);
    assert.match(runSummarySource, /\bnew ResizeObserver\(/);
    assert.match(runSummarySource, /\bobserver\.disconnect\(\)/);
    assert.match(runSummarySource, /verticalFades = NO_SCROLL_FADES/);
    assert.match(runSummarySource, /data-run-summary-overflow-top="true"/);
    assert.match(runSummarySource, /data-run-summary-overflow-bottom="true"/);
    assert.match(
      runSummarySource,
      /aria-hidden="true"[\s\S]*pointer-events-none absolute inset-x-0 top-0/,
    );
    assert.match(
      runSummarySource,
      /aria-hidden="true"[\s\S]*pointer-events-none absolute inset-x-0 bottom-0/,
    );
    assert.match(runSummarySource, /\bnextEnabledOptionIndex\(styleFilterOptions/);

    const options = [
      { value: "all", label: "All (2)" },
      { value: "warning", label: "Warning (1)" },
      { value: "success", label: "Success (1)" },
    ];
    assert.equal(nextEnabledOptionIndex(options, 0, "ArrowRight"), 1);
    assert.equal(nextEnabledOptionIndex(options, 2, "ArrowRight"), 0);
    assert.equal(nextEnabledOptionIndex(options, 0, "ArrowLeft"), 2);
    assert.equal(nextEnabledOptionIndex(options, 1, "Home"), 0);
    assert.equal(nextEnabledOptionIndex(options, 0, "End"), 2);
    assert.equal(nextEnabledOptionIndex(options, 0, "Enter"), null);
  });
});

describe("RunArtifactsSection accessibility, scrolling, and touch targets", () => {
  const sampleArtifact = {
    publicId: "01950000-0000-7000-8000-000000000001",
    jobId: "101",
    jobPublicId: "01950000-0000-7000-8000-000000000010",
    jobName: "verify-very-long-integration-test-suite-name",
    attempt: 1,
    displayPath: "target/coverage.xml",
    artifactName: "coverage",
    sizeBytes: 2048,
    createdAt: "2026-12-18T12:00:00.000Z",
  };

  it("renders SectionHeading, chevron, focusable scroll region, tooltip, and 44px targets", () => {
    const expandedBody = stripComments(
      render(RunArtifactsSection, {
        props: {
          runId: "42",
          jobs: [sampleJobs[0]],
          selectedJobId: "101",
          hasFailingJobs: false,
          onSelectJob: () => {},
          artifacts: [sampleArtifact],
        },
      }).body,
    );

    assert.match(expandedBody, /<h2\b[^>]*\bid="run-artifacts-heading"[^>]*>\s*Artifacts\s*<\/h2>/);
    const collapseButtonPattern = new RegExp(
      '<button\\b[^>]*\\baria-expanded="true"[^>]*\\baria-controls="run-artifacts-body"[^>]*>' +
        "[\\s\\S]*?<\\/button>",
    );
    const collapseButtonMatch = collapseButtonPattern.exec(expandedBody);
    assert.ok(collapseButtonMatch, "expected expanded artifacts toggle button");
    assert.match(
      collapseButtonMatch[0],
      /<span>Collapse<\/span>\s*<span aria-hidden="true">▴<\/span>/,
    );
    assertMobileTouchTarget(
      extractClassAttr(collapseButtonMatch[0]),
      "RunArtifactsSection collapse button",
    );

    const scrollRegionMatch = /<div\b[^>]*\bid="run-artifacts-body"[^>]*>/.exec(expandedBody);
    assert.ok(scrollRegionMatch, "expected #run-artifacts-body scroll region");
    const scrollRegionTag = scrollRegionMatch[0];
    assert.match(scrollRegionTag, /\btabindex="0"/);
    assert.match(scrollRegionTag, /\brole="region"/);
    assert.match(scrollRegionTag, /\baria-label="Run artifacts"/);
    assert.match(scrollRegionTag, /\bfocus-visible:outline-2\b/);
    assert.match(scrollRegionTag, /\bfocus-visible:-outline-offset-2\b/);
    assert.match(expandedBody, /<div class="relative">\s*<div\b[^>]*\bid="run-artifacts-body"/);

    const jobTriggerMatch =
      /<button\b[^>]*\bdata-artifact-job-trigger[^>]*>[\s\S]*?<\/button>/.exec(expandedBody);
    assert.ok(jobTriggerMatch, "expected job jump button");
    assert.match(
      jobTriggerMatch[0],
      new RegExp(
        '<span class="truncate" title="verify-very-long-integration-test-suite-name">' +
          "verify-very-long-integration-test-suite-name<\\/span>",
      ),
    );
    assertMobileTouchTarget(
      extractClassAttr(jobTriggerMatch[0]),
      "RunArtifactsSection job jump trigger",
    );

    const downloadLinkMatch = /<a\b[^>]*\bdownload[^>]*>[\s\S]*?Download[\s\S]*?<\/a>/.exec(
      expandedBody,
    );
    assert.ok(downloadLinkMatch, "expected download button link");
    assertMobileTouchTarget(
      extractClassAttr(downloadLinkMatch[0]),
      "RunArtifactsSection download link",
    );

    const collapsedBody = stripComments(
      render(RunArtifactsSection, {
        props: {
          runId: "42",
          hasFailingJobs: true,
          artifacts: [sampleArtifact],
        },
      }).body,
    );
    assert.match(collapsedBody, /<span>Expand<\/span>\s*<span aria-hidden="true">▾<\/span>/);
    assert.match(collapsedBody, /<div\b[^>]*\bid="run-artifacts-body"[^>]*\bhidden\b/);
  });

  it("wires SectionHeading, verticalScrollFades, and observer cleanup in source", () => {
    assert.match(
      runArtifactsSource,
      /<SectionHeading id="run-artifacts-heading" title="Artifacts"/,
    );
    assert.match(runArtifactsSource, /\bverticalScrollFades\(bodyElement\)/);
    assert.match(runArtifactsSource, /\bonscroll=\{updateScrollFades\}/);
    assert.match(runArtifactsSource, /\bnew ResizeObserver\(/);
    assert.match(runArtifactsSource, /\bobserver\.disconnect\(\)/);
    assert.match(runArtifactsSource, /verticalFades = NO_SCROLL_FADES/);
    assert.match(runArtifactsSource, /data-run-artifacts-overflow-top="true"/);
    assert.match(runArtifactsSource, /data-run-artifacts-overflow-bottom="true"/);
  });
});
