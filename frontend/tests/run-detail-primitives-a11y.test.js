import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

const RUN_PAGE_PATH = new URL("../src/routes/runs/[id]/+page.svelte", import.meta.url);
const SPLIT_VIEW_PATH = new URL(
  "../src/lib/components/RunPipelineSplitView.svelte",
  import.meta.url,
);
const RERUN_ACTIONS_PATH = new URL("../src/lib/components/JobRerunActions.svelte", import.meta.url);

const runPageSource = readFileSync(RUN_PAGE_PATH, "utf8");
const splitViewSource = readFileSync(SPLIT_VIEW_PATH, "utf8");
const rerunActionsSource = readFileSync(RERUN_ACTIONS_PATH, "utf8");

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let RunDetailPage;
/** @type {import("svelte").Component<any>} */
let RunPipelineSplitView;
/** @type {import("svelte").Component<any>} */
let JobRerunActions;
/** @type {typeof import("../src/lib/failures")} */
let failuresLib;
/** @type {typeof import("../src/lib/run-waterfall")} */
let waterfallLib;
/**
 * @type {typeof import("../src/lib/components/ui/SegmentedToggle.svelte").nextEnabledOptionIndex}
 */
let nextEnabledOptionIndex;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  RunDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
  RunPipelineSplitView = (
    await vite.ssrLoadModule("/src/lib/components/RunPipelineSplitView.svelte")
  ).default;
  JobRerunActions = (await vite.ssrLoadModule("/src/lib/components/JobRerunActions.svelte"))
    .default;
  failuresLib = /** @type {typeof failuresLib} */ (
    await vite.ssrLoadModule("/src/lib/failures.ts")
  );
  waterfallLib = /** @type {typeof waterfallLib} */ (
    await vite.ssrLoadModule("/src/lib/run-waterfall.ts")
  );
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
  assert.equal(typeof html, "string", "stripComments expects HTML string");
  return html.replace(/<!--[\s\S]*?-->/g, "");
}

/**
 * @param {string} tag
 * @returns {string}
 */
function extractClassAttr(tag) {
  assert.equal(typeof tag, "string", "extractClassAttr expects tag string");
  const match = /\bclass="([^"]*)"/.exec(tag);
  assert.ok(match, `expected class attribute on ${tag}`);
  return match[1];
}

/**
 * @param {string} classAttr
 * @param {string} context
 */
function assertResponsiveTouchTarget(classAttr, context) {
  assert.match(classAttr, /\bmin-h-11\b/, `${context} must keep 44px mobile touch target`);
  assert.match(classAttr, /\bsm:min-h-9\b/, `${context} must keep compact desktop height`);
  assert.doesNotMatch(
    classAttr,
    /(?:^|\s)min-h-(?:8|9|10)(?:\s|$)/,
    `${context} must not override mobile height below min-h-11`,
  );
}

/**
 * @param {Partial<import("../src/lib/runs").JobView> & {
 *   id: string;
 *   name: string;
 *   state: string;
 * }} overrides
 * @returns {import("../src/lib/runs").JobView}
 */
function makeJob(overrides) {
  assert.ok(overrides.id.trim().length > 0, "makeJob id must be non-empty");
  assert.ok(overrides.name.trim().length > 0, "makeJob name must be non-empty");
  assert.ok(overrides.state.trim().length > 0, "makeJob state must be non-empty");
  return {
    kind: "step",
    attempt: 1,
    maxAttempts: 3,
    workerId: "7",
    exitCode: overrides.state === "succeeded" ? 0 : overrides.state === "failed" ? 1 : null,
    summary: null,
    leaseExpiresAt: null,
    createdAt: "2026-12-16T10:00:00.000Z",
    updatedAt: null,
    dependsOn: [],
    startedAt: "2026-12-16T10:00:05.000Z",
    finishedAt:
      overrides.state === "running" || overrides.state === "queued"
        ? null
        : "2026-12-16T10:01:25.000Z",
    ...overrides,
  };
}

/** @type {import("../src/lib/runs").RunView} */
const baseRun = {
  id: "1842",
  projectId: "1",
  trigger: "schedule",
  ciSchedule: { name: "nightly-ci", cronExpression: "0 4 * * *" },
  priority: "normal",
  priorityReason: "human_sender",
  refName: "refs/heads/main",
  headSha: "c93d3447abcdef1234567890abcdef1234567890",
  actor: "scheduler",
  state: "failed",
  failureCause: "infrastructure",
  cancelReason: null,
  supersededByRunId: null,
  createdAt: "2026-12-16T10:00:00.000Z",
  startedAt: "2026-12-16T10:00:02.000Z",
  finishedAt: "2026-12-16T10:05:10.000Z",
};

describe("run detail primitives, unclipped cards, and inline metadata", () => {
  it("forbids bare min-h-8/9/10 overrides and overflow-hidden SurfaceCards", () => {
    for (const [name, source] of [
      ["routes/runs/[id]/+page.svelte", runPageSource],
      ["RunPipelineSplitView.svelte", splitViewSource],
      ["JobRerunActions.svelte", rerunActionsSource],
    ]) {
      assert.doesNotMatch(
        source,
        /(?:^|["'`\s])min-h-(?:8|9|10)(?=["'`\s])/,
        `${name} must not override mobile height below min-h-11`,
      );
      assert.doesNotMatch(
        source,
        /<SurfaceCard\b[^>]*\boverflow-hidden\b/,
        `${name} must not apply overflow-hidden to SurfaceCard wrappers`,
      );
    }
  });

  it("renders 44px mobile touch targets and unclipped card in RunPipelineSplitView", () => {
    const jobs = [
      makeJob({ id: "1", name: "lint-fmt", state: "succeeded", exitCode: 0 }),
      makeJob({
        id: "2",
        name: "cargo-test-linux",
        state: "failed",
        exitCode: 1,
        dependsOn: ["lint-fmt"],
      }),
      makeJob({
        id: "3",
        name: "package-release",
        state: "queued",
        exitCode: null,
        dependsOn: ["cargo-test-linux"],
      }),
    ];
    const waterfallStatic = waterfallLib.buildWaterfallStaticModel(baseRun, jobs);
    const liveTimings = waterfallLib.evaluateRunTimings(
      waterfallStatic,
      new Date("2026-12-16T10:06:00.000Z"),
    );
    const waterfallOverlay = waterfallLib.buildWaterfallLiveOverlay(waterfallStatic, liveTimings);

    const body = stripComments(
      render(RunPipelineSplitView, {
        props: {
          run: baseRun,
          jobs,
          waterfallStatic,
          liveTimings,
          waterfallOverlay,
          failedJob: jobs[1],
          selectedJobId: "2",
          rerunning: null,
          submitRerun: () => () => {},
          onSelectJob: () => {},
          onJumpToJob: () => {},
        },
      }).body,
    );

    const sectionTag = /<section\b[^>]*aria-labelledby="run-pipeline-heading"[^>]*>/.exec(body);
    assert.ok(sectionTag, "expected pipeline SurfaceCard section");
    assert.doesNotMatch(extractClassAttr(sectionTag[0]), /\boverflow-hidden\b/);
    assert.match(body, /\brounded-t-card\b/);
    assert.match(body, /data-split-view-action-bar[^>]*\brounded-b-card\b/);

    const criticalPathBtn = /<button\b[^>]*data-critical-path-toggle[^>]*>/.exec(body);
    assert.ok(criticalPathBtn, "expected critical path toggle button");
    assertResponsiveTouchTarget(extractClassAttr(criticalPathBtn[0]), "critical path toggle");

    const jumpFailureBtn = /<button\b[^>]*aria-keyshortcuts="f"[^>]*>/.exec(body);
    assert.ok(jumpFailureBtn, "expected Jump to first failure button");
    assertResponsiveTouchTarget(extractClassAttr(jumpFailureBtn[0]), "Jump to first failure");

    const jumpLogsBtn = /<button\b[^>]*>\s*Jump to logs\s*<\/button>/.exec(body);
    assert.ok(jumpLogsBtn, "expected Jump to logs button");
    assertResponsiveTouchTarget(extractClassAttr(jumpLogsBtn[0]), "Jump to logs");

    const rerunJobBtn = /<button\b[^>]*aria-label="Rerun job cargo-test-linux"[^>]*>/.exec(body);
    assert.ok(rerunJobBtn, "expected Rerun job button");
    assertResponsiveTouchTarget(extractClassAttr(rerunJobBtn[0]), "Rerun job");

    const rerunDownstreamBtn =
      /<button\b[^>]*aria-label="Rerun cargo-test-linux with downstream"[^>]*>/.exec(body);
    assert.ok(rerunDownstreamBtn, "expected Rerun with downstream button");
    assertResponsiveTouchTarget(extractClassAttr(rerunDownstreamBtn[0]), "Rerun with downstream");

    const unselectedBody = stripComments(
      render(RunPipelineSplitView, {
        props: {
          run: baseRun,
          jobs,
          waterfallStatic,
          liveTimings,
          waterfallOverlay,
          failedJob: jobs[1],
          selectedJobId: null,
          rerunning: null,
          submitRerun: () => () => {},
          onSelectJob: () => {},
          onJumpToJob: () => {},
        },
      }).body,
    );
    assert.doesNotMatch(unselectedBody, /data-split-view-action-bar/);
    assert.match(unselectedBody, /<div\b[^>]*class="[^"]*\bgrid\b[^"]*\brounded-b-card\b[^"]*"/);
  });

  it("renders responsive 44px mobile touch targets in JobRerunActions", () => {
    const job = makeJob({ id: "2", name: "cargo-test-linux", state: "failed" });
    const body = stripComments(
      render(JobRerunActions, {
        props: {
          job,
          hasDownstream: true,
          rerunning: null,
          submitRerun: () => () => {},
        },
      }).body,
    );

    const buttons = [...body.matchAll(/<button\b[^>]*>/g)];
    assert.equal(buttons.length, 2);
    for (const [buttonTag] of buttons) {
      assertResponsiveTouchTarget(extractClassAttr(buttonTag), "JobRerunActions button");
    }
  });

  it("uses SegmentedToggle with grid layout and arrow-key navigation for the job filter", () => {
    const jobs = [
      makeJob({ id: "1", name: "lint-fmt", state: "succeeded", exitCode: 0 }),
      makeJob({ id: "2", name: "cargo-test-linux", state: "failed", exitCode: 1 }),
    ];

    const body = stripComments(
      render(RunDetailPage, {
        props: {
          data: {
            pageTitle: "Run #1842",
            run: baseRun,
            jobs,
            project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
            workerNames: { 7: "worker-07" },
            mcpActions: [],
            mutations: [],
            fuzzSummaries: {},
          },
          form: null,
        },
      }).body,
    );

    const labelMatch =
      /<span\b[^>]*id="([^"]+)"[^>]*class="sr-only"[^>]*>\s*Filter jobs by status\s*<\/span>/.exec(
        body,
      );
    assert.ok(labelMatch, "expected screen-reader label for job filter SegmentedToggle");
    const labelId = labelMatch[1];

    const groupMatch = new RegExp(
      `<div\\b[^>]*role="group"[^>]*aria-labelledby="${labelId}"[^>]*>([\\s\\S]*?)<\\/div>`,
    ).exec(body);
    assert.ok(groupMatch, "expected SegmentedToggle role=group linked to screen-reader label");
    assert.match(extractClassAttr(groupMatch[0]), /\bgrid\b/);
    assert.match(extractClassAttr(groupMatch[0]), /\bgrid-cols-2\b/);

    const buttons = [...groupMatch[1].matchAll(/<button\b[^>]*>[\s\S]*?<\/button>/g)];
    assert.equal(buttons.length, 2);
    assert.match(buttons[0][0], /\baria-pressed="true"/);
    assert.match(buttons[0][0], /\btabindex="0"/);
    assert.match(buttons[0][0], /All \(2\)/);
    assertResponsiveTouchTarget(extractClassAttr(buttons[0][0]), "SegmentedToggle All option");

    assert.match(buttons[1][0], /\baria-pressed="false"/);
    assert.match(buttons[1][0], /\btabindex="-1"/);
    assert.match(buttons[1][0], /Failed \(1\)/);
    assertResponsiveTouchTarget(extractClassAttr(buttons[1][0]), "SegmentedToggle Failed option");

    const options = [
      { value: "all", label: "All (2)" },
      { value: "failed", label: "Failed (1)" },
    ];
    assert.equal(nextEnabledOptionIndex(options, 0, "ArrowRight"), 1);
    assert.equal(nextEnabledOptionIndex(options, 1, "ArrowLeft"), 0);
    assert.equal(nextEnabledOptionIndex(options, 0, "End"), 1);
    assert.equal(nextEnabledOptionIndex(options, 1, "Home"), 0);
  });

  it("renders inline metadata, unclipped cards, inset row focus, and safe commit link", () => {
    const jobs = [
      makeJob({
        id: "1",
        name: "test/linux",
        state: "failed",
        exitCode: 1,
        attempt: 2,
        failureCause: "infrastructure",
        earlierAttempts: [
          {
            attempt: 1,
            cause: "network",
            line: "Could not resolve host",
            workerName: "worker-03",
            retry: "automatic",
            retriedAt: "2026-12-16T10:01:00.000Z",
          },
        ],
      }),
      makeJob({
        id: "2",
        name: "test/darwin",
        state: "queued",
        workerId: null,
        exitCode: null,
        lostOnWorkers: ["worker-03", "worker-07"],
      }),
    ];

    const body = stripComments(
      render(RunDetailPage, {
        props: {
          data: {
            pageTitle: "Run #1842",
            run: baseRun,
            jobs,
            project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
            workerNames: { 7: "worker-07" },
            mcpActions: [],
            mutations: [],
            fuzzSummaries: {},
            stepArtifacts: [
              {
                publicId: "art-900",
                runId: "1842",
                jobId: "1",
                jobName: "test/linux",
                displayPath: "report.xml",
                sizeBytes: 512,
                contentType: "application/xml",
                createdAt: "2026-12-16T10:02:00.000Z",
              },
            ],
          },
          form: null,
        },
      }).body,
    );

    const backLink = /<a\b[^>]*href="\/runs"[^>]*>/.exec(body);
    assert.ok(backLink, "expected ← Runs back link");
    assertResponsiveTouchTarget(extractClassAttr(backLink[0]), "← Runs back link");

    const commitUrl =
      "https://github\\.com/lorenzolfm/garimpo/commit/c93d3447abcdef1234567890abcdef1234567890";
    const commitLink = new RegExp(`<a\\b[^>]*href="${commitUrl}"[^>]*>[\\s\\S]*?<\\/a>`).exec(body);
    assert.ok(commitLink, "expected external GitHub commit link");
    assert.match(commitLink[0], /\brel="noopener noreferrer"/);
    assert.match(commitLink[0], /\btarget="_blank"/);
    assert.match(commitLink[0], /<span class="sr-only">\s*\(opens in a new tab\)\s*<\/span>/);

    assert.match(body, /\(0 4 \* \* \*\)/);
    assert.doesNotMatch(body, /title="0 4 \* \* \*"/);

    const runCauseDescription = failuresLib.failureCauseDescription("infrastructure");
    assert.ok(body.includes(runCauseDescription), "expected inline run failureCauseDescription");
    assert.doesNotMatch(
      body,
      new RegExp(`title="${runCauseDescription.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}"`),
    );

    const earlierCauseDescription = failuresLib.failureCauseDescription("network");
    assert.ok(
      body.includes(earlierCauseDescription),
      "expected inline earlier-attempt failureCauseDescription",
    );
    assert.doesNotMatch(
      body,
      new RegExp(`title="${earlierCauseDescription.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}"`),
    );

    assert.match(body, /Lost lease on worker-03, worker-07 · fallback preferred/);
    assert.doesNotMatch(body, /title="Lost lease on worker-03, worker-07 · fallback preferred"/);
    assert.match(
      body,
      new RegExp(
        '<p class="[^"]*\\bwrap-anywhere\\b[^"]*">' +
          "\\s*Lost lease on worker-03, worker-07 · fallback preferred\\s*<\\/p>",
      ),
    );

    const matrixToggle = /<button\b[^>]*aria-expanded="true"[^>]*data-job-item="true"[^>]*>/.exec(
      body,
    );
    assert.ok(matrixToggle, "expected matrix group toggle button");
    assertResponsiveTouchTarget(extractClassAttr(matrixToggle[0]), "matrix group toggle");
    assert.match(extractClassAttr(matrixToggle[0]), /\bfocus-visible:-outline-offset-2\b/);

    const jobRowButtons = [...body.matchAll(/<button\b[^>]*data-job-item="true"[^>]*>/g)];
    assert.equal(jobRowButtons.length, 3, "expected 1 matrix toggle and 2 job row buttons");
    for (const [btn] of jobRowButtons) {
      assert.match(extractClassAttr(btn), /\bmin-h-11\b/);
      assert.match(extractClassAttr(btn), /\bfocus-visible:-outline-offset-2\b/);
    }

    const searchInput = /<input\b[^>]*type="search"[^>]*>/.exec(body);
    assert.ok(searchInput, "expected job search input");
    assertResponsiveTouchTarget(extractClassAttr(searchInput[0]), "job search input");

    const artifactsBtn = /<button\b[^>]*aria-label="Jump to 1 artifact for test\/linux"[^>]*>/.exec(
      body,
    );
    assert.ok(artifactsBtn, "expected artifacts jump button");
    assertResponsiveTouchTarget(extractClassAttr(artifactsBtn[0]), "artifacts jump button");

    const pipelineCard = /<section\b[^>]*aria-labelledby="run-pipeline-heading"[^>]*>/.exec(body);
    assert.ok(pipelineCard, "expected pipeline SurfaceCard");
    assert.doesNotMatch(extractClassAttr(pipelineCard[0]), /\boverflow-hidden\b/);

    const mobileDrawerCard = /<div class="lg:hidden">\s*<article\b[^>]*surface-card[^>]*>/.exec(
      body,
    );
    assert.ok(mobileDrawerCard, "expected mobile drawer SurfaceCard");
    assert.doesNotMatch(mobileDrawerCard[0], /\boverflow-hidden\b/);
    const mobileTrigger = /<button\b[^>]*aria-controls="mobile-job-drawer"[^>]*>/.exec(body);
    assert.ok(mobileTrigger, "expected collapsed mobile drawer trigger");
    assert.match(extractClassAttr(mobileTrigger[0]), /\brounded-card\b/);

    const desktopSidebarCard =
      /<aside\b[^>]*aria-label="Run jobs"[^>]*>\s*<article\b[^>]*surface-card[^>]*>/.exec(body);
    assert.ok(desktopSidebarCard, "expected desktop sidebar SurfaceCard");
    assert.doesNotMatch(desktopSidebarCard[0], /\boverflow-hidden\b/);

    const selectedJobCard = /<article\b[^>]*id="job-1"[^>]*>/.exec(body);
    assert.ok(selectedJobCard, "expected selected job SurfaceCard");
    assert.doesNotMatch(extractClassAttr(selectedJobCard[0]), /\boverflow-hidden\b/);
    assert.match(body, /<article\b[^>]*id="job-1"[^>]*>\s*<header\b[^>]*\brounded-t-card\b/);
    assert.match(body, /class="\[&amp;_pre\]:rounded-b-card"|class="\[&_pre\]:rounded-b-card"/);
  });

  it("avoids duplicate or blank schedule cron text for null or whitespace schedule names", () => {
    const jobs = [makeJob({ id: "1", name: "lint-fmt", state: "succeeded", exitCode: 0 })];

    for (const scheduleName of [null, "", "   "]) {
      const body = stripComments(
        render(RunDetailPage, {
          props: {
            data: {
              pageTitle: "Run #1842",
              run: {
                ...baseRun,
                ciSchedule: { name: scheduleName, cronExpression: "0 4 * * *" },
              },
              jobs,
              project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
              workerNames: { 7: "worker-07" },
              mcpActions: [],
              mutations: [],
              fuzzSummaries: {},
            },
            form: null,
          },
        }).body,
      );

      assert.match(body, />0 4 \* \* \*<\/span>/);
      assert.doesNotMatch(body, /\(0 4 \* \* \*\)/);
    }
  });
});
