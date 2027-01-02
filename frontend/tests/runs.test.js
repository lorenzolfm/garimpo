import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/runs")} */
let runsLib;
/** @type {typeof import("../src/lib/markdown")} */
let markdownLib;
/** @type {typeof import("../src/lib/log-search")} */
let logSearchLib;
/** @type {import("svelte").Component<any>} */
let runsPage;
/** @type {import("svelte").Component<any>} */
let runDetailPage;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  runsLib = /** @type {typeof runsLib} */ (await vite.ssrLoadModule("/src/lib/runs.ts"));
  markdownLib = /** @type {typeof markdownLib} */ (
    await vite.ssrLoadModule("/src/lib/markdown.ts")
  );
  logSearchLib = /** @type {typeof logSearchLib} */ (
    await vite.ssrLoadModule("/src/lib/log-search.ts")
  );
  runsPage = (await vite.ssrLoadModule("/src/routes/runs/+page.svelte")).default;
  runDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

describe("runs helpers", () => {
  it("parses supported run state filters", () => {
    assert.equal(runsLib.parseRunStateFilter("failed"), "failed");
    assert.equal(runsLib.parseRunStateFilter("RUNNING"), "running");
    assert.equal(runsLib.parseRunStateFilter("pending"), "pending");
    assert.equal(runsLib.parseRunStateFilter("held"), "held");
    assert.equal(runsLib.parseRunStateFilter("waiting"), "waiting");
    assert.equal(runsLib.parseRunStateFilter("unknown"), null);
    assert.equal(runsLib.parseRunStateFilter(""), null);
    assert.equal(runsLib.parseRunStateFilter(null), null);
  });

  it("parses and validates trigger, branch, actor, and commit SHA filters and URLs", () => {
    assert.equal(runsLib.parseRunTriggerFilter("pull_request"), "pull_request");
    assert.equal(runsLib.parseRunTriggerFilter("pull-request"), "pull_request");
    assert.equal(runsLib.parseRunTriggerFilter("PUSH"), "push");
    assert.equal(runsLib.parseRunTriggerFilter("bogus"), null);

    assert.equal(runsLib.isValidBranchFilter("main"), true);
    assert.equal(runsLib.isValidBranchFilter("refs/heads/main"), true);
    assert.equal(runsLib.isValidBranchFilter("refs/tags/v1.0.0"), true);
    assert.equal(runsLib.isValidBranchFilter("main..other"), false);
    assert.equal(runsLib.isValidBranchFilter("bad ref"), false);

    assert.equal(runsLib.isValidActorFilter("lorenzolfm"), true);
    assert.equal(runsLib.isValidActorFilter("dependabot[bot]"), true);
    assert.equal(runsLib.isValidActorFilter("-bad"), false);
    assert.equal(runsLib.isValidActorFilter("bad--login"), false);

    assert.equal(runsLib.normalizeShaFilter(" A1B2C3D "), "a1b2c3d");
    assert.equal(runsLib.isValidShaFilter("a1b2c3d"), true);
    assert.equal(runsLib.isValidShaFilter("a".repeat(40)), true);
    assert.equal(runsLib.isValidShaFilter("abc"), false);
    assert.equal(runsLib.isValidShaFilter("zzzz"), false);
    assert.equal(runsLib.isValidShaFilter("a".repeat(41)), false);

    assert.equal(
      runsLib.buildRunsUrl({
        projectId: "42",
        state: "failed",
        branch: "main",
        trigger: "pull_request",
        actor: "alice",
        sha: "deadbeef",
      }),
      "/runs?project=42&state=failed&branch=main&trigger=pull-request&actor=alice&sha=deadbeef",
    );
    assert.equal(runsLib.buildRunsUrl({}), "/runs");
  });

  it("detects text filter drafts that differ from the applied filters", () => {
    const initialApplied = { branch: null, actor: null, sha: null };
    const drafts = { branch: "release/v2.4", actor: "lorenzo", sha: "9f3a" };

    assert.deepEqual(runsLib.pendingTextFilterFields(drafts, initialApplied), {
      branch: true,
      actor: true,
      sha: true,
      any: true,
    });
    assert.deepEqual(
      runsLib.pendingTextFilterFields(
        { branch: " main ", actor: " lorenzo ", sha: " A1B2C3D " },
        { branch: "main", actor: "lorenzo", sha: "a1b2c3d" },
      ),
      { branch: false, actor: false, sha: false, any: false },
    );
    assert.deepEqual(
      runsLib.pendingTextFilterFields(
        { branch: "", actor: "", sha: "" },
        { branch: "main", actor: null, sha: null },
      ),
      { branch: true, actor: false, sha: false, any: true },
    );
  });

  it("merges valid pending text filter drafts into preset and table filter link URLs", () => {
    const current = {
      projectId: "42",
      state: /** @type {import("../src/lib/runs").RunStateFilter | null} */ (null),
      branch: null,
      trigger: /** @type {import("../src/lib/runs").RunTriggerFilter | null} */ ("push"),
      actor: null,
      sha: null,
    };

    assert.equal(
      runsLib.buildRunsFilterLinkUrl(
        current,
        { branch: " main ", actor: " lorenzolfm ", sha: " A1B2C3D " },
        { state: "failed" },
      ),
      "/runs?project=42&state=failed&branch=main&trigger=push&actor=lorenzolfm&sha=a1b2c3d",
    );

    assert.equal(
      runsLib.buildRunsFilterLinkUrl(
        { ...current, branch: "release", actor: "alice", sha: "deadbeef" },
        { branch: "bad ref", actor: "-bad", sha: "abc" },
        { state: "running" },
      ),
      "/runs?project=42&state=running&branch=release&trigger=push&actor=alice&sha=deadbeef",
    );

    assert.equal(
      runsLib.buildRunsFilterLinkUrl(
        { ...current, branch: "release", actor: "alice", sha: "deadbeef" },
        { branch: "   ", actor: "", sha: "" },
        { state: "succeeded" },
      ),
      "/runs?project=42&state=succeeded&trigger=push",
    );

    assert.equal(
      runsLib.buildRunsFilterLinkUrl(
        current,
        { branch: "feature/draft", actor: "bob", sha: "1234abcd" },
        { branch: "main" },
      ),
      "/runs?project=42&branch=main&trigger=push&actor=bob&sha=1234abcd",
    );

    const partial = /** @type {import("../src/lib/runs").RunsFilters} */ (
      /** @type {unknown} */ ({ projectId: null, state: null })
    );
    assert.deepEqual(
      runsLib.mergeValidTextFilterDrafts(partial, {
        branch: "bad ref",
        actor: "-bad",
        sha: "abc",
      }),
      { projectId: null, state: null, branch: null, actor: null, sha: null },
    );

    assert.throws(
      () =>
        runsLib.mergeValidTextFilterDrafts(
          current,
          /** @type {any} */ ({ branch: 123, actor: "", sha: "" }),
        ),
      /text filter draft must be a string/,
    );
  });

  it("preserves valid text filter drafts across project and trigger dropdown changes", () => {
    const current = {
      projectId: "42",
      state: /** @type {import("../src/lib/runs").RunStateFilter | null} */ ("held"),
      branch: "release",
      trigger: /** @type {import("../src/lib/runs").RunTriggerFilter | null} */ ("push"),
      actor: "alice",
      sha: "deadbeef",
    };

    assert.equal(
      runsLib.buildRunsFilterLinkUrl(
        current,
        { branch: " main ", actor: " bob ", sha: " A1B2C3D " },
        { projectId: "7" },
      ),
      "/runs?project=7&state=held&branch=main&trigger=push&actor=bob&sha=a1b2c3d",
    );

    assert.equal(
      runsLib.buildRunsFilterLinkUrl(
        current,
        { branch: " main ", actor: " bob ", sha: " A1B2C3D " },
        { trigger: "pull_request" },
      ),
      "/runs?project=42&state=held&branch=main&trigger=pull-request&actor=bob&sha=a1b2c3d",
    );

    assert.equal(
      runsLib.buildRunsFilterLinkUrl(
        current,
        { branch: "bad ref", actor: "-bad", sha: "abc" },
        { projectId: null },
      ),
      "/runs?state=held&branch=release&trigger=push&actor=alice&sha=deadbeef",
    );

    assert.equal(
      runsLib.buildRunsFilterLinkUrl(
        current,
        { branch: "feature/draft", actor: "bob", sha: "1234abcd" },
        {
          projectId: null,
          state: null,
          branch: null,
          trigger: null,
          actor: null,
          sha: null,
        },
      ),
      "/runs",
    );

    assert.equal(
      runsLib.buildRunsFilterLinkUrl(
        current,
        { branch: "feature/draft", actor: "bob", sha: "abc" },
        { branch: "feature/draft", actor: "bob", sha: "abc" },
      ),
      "/runs?project=42&state=held&branch=feature%2Fdraft&trigger=push&actor=bob&sha=abc",
    );
  });

  it("builds deterministic focus candidates for held-run release and banner dismissal", () => {
    assert.equal(runsLib.releaseRunButtonId("4821"), "release-run-4821");
    assert.equal(runsLib.runRowLinkId("4821"), "run-link-4821");
    assert.throws(() => runsLib.releaseRunButtonId("  "), /Invariant violation/);
    assert.throws(() => runsLib.runRowLinkId(""), /Invariant violation/);

    const middle = runsLib.captureHeldRunFocusNeighbors(["10", "20", "30"], "20");
    assert.deepEqual(runsLib.releaseRunFocusCandidateIds(middle, "deleted", "10"), [
      "release-run-30",
      "release-run-10",
      "run-link-20",
      runsLib.RUNS_RELEASE_BANNER_LINK_ID,
      runsLib.RUNS_FILTER_FALLBACK_ID,
    ]);
    assert.deepEqual(runsLib.releaseRunFocusCandidateIds(middle, "retained", "10"), [
      "release-run-20",
      "release-run-30",
      "release-run-10",
      "run-link-20",
      runsLib.RUNS_RELEASE_BANNER_LINK_ID,
      runsLib.RUNS_FILTER_FALLBACK_ID,
    ]);

    const onlyHeld = runsLib.captureHeldRunFocusNeighbors(["4821"], "4821");
    assert.deepEqual(runsLib.releaseRunFocusCandidateIds(onlyHeld, "deleted", null), [
      "run-link-4821",
      runsLib.RUNS_RELEASE_BANNER_LINK_ID,
      runsLib.RUNS_FILTER_FALLBACK_ID,
    ]);

    const manyHeld = Array.from({ length: 1100 }, (_, index) => String(index + 1));
    for (const [releasing, nextId, prevId] of [
      ["1", "2", null],
      ["500", "501", "499"],
      ["1100", null, "1099"],
      ["2000", null, null],
    ]) {
      assert.ok(releasing !== null);
      assert.deepEqual(runsLib.captureHeldRunFocusNeighbors(manyHeld, releasing), {
        deletingId: releasing,
        nextId,
        prevId,
      });
    }

    assert.deepEqual(
      runsLib.dismissReleaseBannerFocusCandidateIds(
        { kind: "started_another", runId: "4820", startedRunId: "4822" },
        "4821",
      ),
      ["run-link-4820", "run-link-4822", "run-link-4821", runsLib.RUNS_FILTER_FALLBACK_ID],
    );
    assert.deepEqual(
      runsLib.dismissReleaseBannerFocusCandidateIds({ kind: "released", runId: "4820" }, "4820"),
      ["run-link-4820", runsLib.RUNS_FILTER_FALLBACK_ID],
    );
    assert.deepEqual(runsLib.dismissReleaseBannerFocusCandidateIds(null, null), [
      runsLib.RUNS_FILTER_FALLBACK_ID,
    ]);
  });

  it("identifies rerunnable job states", () => {
    for (const state of ["failed", "cancelled", "timed_out", "worker_lost"]) {
      assert.equal(runsLib.isRerunnableJob(state), true, `${state} should be rerunnable`);
    }
    for (const state of ["queued", "leased", "running", "succeeded", "skipped"]) {
      assert.equal(runsLib.isRerunnableJob(state), false, `${state} should not be rerunnable`);
    }
  });

  it("resolves worker names safely without prototype leaks", () => {
    const names = { 7: "builder-nix-01", 8: "   " };
    assert.equal(runsLib.formatWorkerLabel("7", names), "builder-nix-01");
    assert.equal(runsLib.formatWorkerLabel("8", names), "worker #8");
    assert.equal(runsLib.formatWorkerLabel("99", names), "worker #99");
    assert.equal(runsLib.formatWorkerLabel("constructor", names), "worker #constructor");
    assert.equal(runsLib.formatWorkerLabel("toString", names), "worker #toString");
    assert.equal(runsLib.formatWorkerLabel(null, names), null);
    assert.throws(() => runsLib.formatWorkerLabel("", names), /Invariant violation/);
  });

  it("formats plain-language measured and expected sizing and omits unknown fields", () => {
    assert.equal(runsLib.formatJobMeasuredSize(null), null);
    assert.equal(
      runsLib.formatJobMeasuredSize({
        peakMemoryMib: 2048,
        cpuTimeMs: null,
        cpuCoresMillicores: 1000,
        wallTimeMs: "35000",
      }),
      "2.0 GiB peak memory, 1.0 core, 35.0s wall time",
    );
    assert.equal(
      runsLib.formatJobMeasuredSummary({
        peakMemoryMib: 1536,
        cpuTimeMs: "70000",
        cpuCoresMillicores: 2000,
        wallTimeMs: "35000",
      }),
      "1.5 GiB peak memory, 2.0 cores",
    );
    assert.equal(
      runsLib.formatJobExpectedSize({
        memoryMib: 2048,
        coresMillicores: 2500,
        memorySampleCount: 12,
        coresSampleCount: 12,
        memorySource: "measured",
        coresSource: "measured",
      }),
      "2.0 GiB memory, 2.5 cores (90th percentile from 12 runs)",
    );
    assert.equal(
      runsLib.formatJobExpectedSize({
        memoryMib: 1024,
        coresMillicores: 1000,
        memorySampleCount: 1,
        coresSampleCount: 0,
        memorySource: "measured",
        coresSource: "default",
      }),
      "1.0 GiB memory (90th percentile from 1 run), 1.0 core (default estimate)",
    );
    assert.equal(
      runsLib.formatJobExpectedSize({
        memoryMib: 0,
        coresMillicores: 0,
        memorySampleCount: 0,
        coresSampleCount: 0,
        memorySource: "unknown",
        coresSource: "unknown",
      }),
      null,
    );
    assert.equal(
      runsLib.formatJobExpectedSummary({
        memoryMib: 2048,
        coresMillicores: 2500,
        memorySampleCount: 12,
        coresSampleCount: 12,
        memorySource: "measured",
        coresSource: "measured",
      }),
      "2.0 GiB memory, 2.5 cores",
    );
  });

  it("classifies held, released, and gated wait reasons for banners and indicators", () => {
    const baseJob = {
      id: "1",
      name: "clippy",
      kind: "step",
      state: "queued",
      attempt: 1,
      maxAttempts: 1,
      workerId: null,
      exitCode: null,
      summary: null,
      leaseExpiresAt: null,
      createdAt: null,
      updatedAt: null,
      startedAt: null,
      finishedAt: null,
      dependsOn: [],
    };
    assert.equal(
      runsLib.waitBannerTitle([{ ...baseJob, waitReason: "held from macbook for 2 more min" }]),
      "Job clippy is held from a worker",
    );
    assert.equal(
      runsLib.waitBannerTitle([{ ...baseJob, waitReason: "released by macbook: owner active" }]),
      "Job clippy was released back to the queue",
    );
    assert.equal(
      runsLib.waitBannerTitle([{ ...baseJob, waitReason: "waiting for macbook: disk full" }]),
      "Job clippy is waiting for a gated worker",
    );
    assert.equal(
      runsLib.waitBannerTitle([
        { ...baseJob, waitReason: "held from macbook for 2 more min" },
        { ...baseJob, id: "2", name: "test", waitReason: "released by macbook: owner active" },
      ]),
      "2 queued jobs are waiting for a worker",
    );
    assert.throws(() => runsLib.waitBannerTitle([]), /Invariant violation/);
    assert.equal(runsLib.jobWaitLabel("held from macbook"), "Held from worker");
    assert.equal(runsLib.jobWaitLabel("released by macbook: busy"), "Released back to queue");
    assert.equal(runsLib.jobWaitLabel("waiting for macbook: idle"), "Waiting for gated worker");
    assert.equal(
      runsLib.jobWaitLabel("waiting for 3.0 GiB of the Nix daemon's memory on ci-server"),
      "Waiting for worker",
    );
  });

  it("raises no alarm while a job waits for its turn", () => {
    /** @param {string} waitReason */
    const queued = (waitReason) => ({
      id: "1",
      name: "deploy",
      kind: "step",
      state: "queued",
      attempt: 1,
      maxAttempts: 1,
      workerId: null,
      exitCode: null,
      summary: null,
      leaseExpiresAt: null,
      createdAt: null,
      updatedAt: null,
      startedAt: null,
      finishedAt: null,
      dependsOn: [],
      waitReason,
    });
    const routine = [
      "run is held — waiting for a person to release it",
      "waiting for job build",
      "waiting for jobs build, lint and 3 more",
      "waiting for upstream dependencies",
      "waiting for next worker poll on ci-server",
      "waiting with 3 other ready jobs of the same or higher priority for ci-server",
      "waiting behind 2 ready CI jobs for ci-server",
    ];
    assert.deepEqual(runsLib.queuedWaitJobs(routine.map(queued)), []);

    const blocked = [
      "secrets are not allowed for this run",
      "no x86_64 deploy worker is configured",
      "no free build slot on ci-server",
      "waiting for jobs: disk full",
    ];
    assert.equal(runsLib.queuedWaitJobs(blocked.map(queued)).length, blocked.length);

    const lost = { ...queued(routine[5]), lostOnWorkers: ["ci-server"] };
    assert.deepEqual(runsLib.jobWait(lost), { kind: "lost_lease" });
  });

  it("formats compact priority badges and ranks", () => {
    const badge = (/** @type {import("../src/lib/runs").RunPriority | null} */ priority) =>
      runsLib.runPriorityBadge({ priority, priorityReason: null });
    assert.deepEqual(badge("high"), { tone: "warning", label: "High", title: "high priority" });
    assert.deepEqual(badge("normal"), {
      tone: "neutral",
      label: "Normal",
      title: "normal priority",
    });
    assert.deepEqual(badge("low"), { tone: "neutral", label: "Low", title: "low priority" });
    assert.equal(badge(null), null);

    assert.equal(runsLib.runPriorityRank("high"), 3);
    assert.equal(runsLib.runPriorityRank("normal"), 2);
    assert.equal(runsLib.runPriorityRank("low"), 1);
    assert.equal(runsLib.runPriorityRank(null), 0);
  });

  it("resolves unified job status badges for replaced, deploy-wait, and regular states", () => {
    assert.deepEqual(runsLib.jobStatusBadge({ state: "skipped", replacedByRunId: "4824" }), {
      tone: "neutral",
      label: "Replaced",
    });
    assert.deepEqual(
      runsLib.jobStatusBadge({
        state: "queued",
        replacedByRunId: "4824",
        waitsForDeployWorker: true,
      }),
      { tone: "neutral", label: "Replaced" },
    );
    assert.deepEqual(runsLib.jobStatusBadge({ state: "queued", waitsForDeployWorker: true }), {
      tone: "warning",
      label: "Waiting for a deploy worker",
    });
    assert.deepEqual(runsLib.jobStatusBadge({ state: "skipped" }), {
      tone: "neutral",
      label: "Skipped",
    });
    assert.deepEqual(runsLib.jobStatusBadge({ state: "running" }), {
      tone: "info",
      label: "Running",
    });
    assert.deepEqual(runsLib.jobStatusBadge({ state: "succeeded", reusedFromRunId: "4824" }), {
      tone: "ok",
      label: "Reused",
    });
  });

  it("identifies and summarizes network-only failures among failing jobs", () => {
    assert.equal(
      runsLib.isNetworkOnlyFailure({ state: "worker_lost", networkFailure: true }),
      true,
    );
    assert.equal(
      runsLib.isNetworkOnlyFailure({ state: "worker_lost", networkFailure: false }),
      false,
    );
    assert.equal(
      runsLib.isNetworkOnlyFailure({
        state: "worker_lost",
        networkFailure: true,
        lostLeaseTerminal: true,
      }),
      false,
    );
    for (const nonFailing of ["succeeded", "queued", "running", "skipped", "cancelled"]) {
      assert.equal(
        runsLib.isNetworkOnlyFailure({ state: nonFailing, networkFailure: true }),
        false,
        `${nonFailing} must not count as a network-only failure`,
      );
    }
    assert.throws(
      () => runsLib.isNetworkOnlyFailure({ state: "   ", networkFailure: true }),
      /Invariant violation/,
    );

    assert.deepEqual(runsLib.summarizeNetworkFailures([]), { kind: "none" });
    assert.deepEqual(
      runsLib.summarizeNetworkFailures([
        { state: "failed", networkFailure: false },
        { state: "worker_lost", networkFailure: undefined },
        { state: "worker_lost", networkFailure: true, lostLeaseTerminal: true },
        { state: "timed_out" },
      ]),
      { kind: "none" },
    );
    assert.deepEqual(
      runsLib.summarizeNetworkFailures([
        { state: "failed", networkFailure: false },
        { state: "worker_lost", networkFailure: true },
        { state: "worker_lost", networkFailure: true },
      ]),
      {
        kind: "partial",
        networkOnlyCount: 2,
        failingCount: 3,
      },
    );
    assert.deepEqual(
      runsLib.summarizeNetworkFailures([
        { state: "worker_lost", networkFailure: true },
        { state: "worker_lost", networkFailure: true },
      ]),
      {
        kind: "all",
        networkOnlyCount: 2,
      },
    );
    assert.throws(
      () => runsLib.summarizeNetworkFailures([{ state: "succeeded", networkFailure: false }]),
      /Invariant violation/,
    );
    const oversized = Array.from({ length: runsLib.RUN_JOBS_MAX + 1 }, () => ({
      state: "worker_lost",
      networkFailure: true,
    }));
    assert.throws(() => runsLib.summarizeNetworkFailures(oversized), /RUN_JOBS_MAX/);

    assert.equal(runsLib.networkFailureBannerGuidance({ kind: "none" }, "failed"), null);
    assert.equal(
      runsLib.networkFailureBannerGuidance(
        { kind: "partial", networkOnlyCount: 1, failingCount: 2 },
        "failed",
      ),
      null,
    );
    assert.equal(
      runsLib.networkFailureBannerGuidance({ kind: "all", networkOnlyCount: 1 }, "failed"),
      "This failing job hit a transient network fetch — safe to rerun failed jobs",
    );
    assert.equal(
      runsLib.networkFailureBannerGuidance({ kind: "all", networkOnlyCount: 2 }, "cancelled"),
      "All failing jobs hit transient network fetches — safe to rerun failed jobs",
    );
    assert.equal(
      runsLib.networkFailureBannerGuidance({ kind: "all", networkOnlyCount: 1 }, "running"),
      "This failing job hit a transient network fetch",
    );
    assert.equal(
      runsLib.networkFailureBannerGuidance({ kind: "all", networkOnlyCount: 2 }, "running"),
      "All failing jobs so far hit transient network fetches",
    );
    assert.throws(
      () => runsLib.networkFailureBannerGuidance({ kind: "all", networkOnlyCount: 0 }, "failed"),
      /Invariant violation/,
    );
  });
});

describe("markdown parser", () => {
  it("parses worker check-run summaries with headings, bold lists, inline code, and fences", () => {
    const input = [
      "### `flake-check`",
      "",
      "- **Status:** failed (exit 1)",
      "- **System:** `x86_64-linux`",
      "- **Duration:** 222.40s",
      "- **Derivation:** `/nix/store/8x2k-flake-check.drv`",
      "",
      "#### Failure Logs",
      "",
      "````text",
      "error[E0308]: mismatched types",
      "```nested```",
      "````",
    ].join("\n");

    const blocks = markdownLib.parseMarkdown(input);
    assert.equal(blocks.length, 4);
    assert.equal(blocks[0].type, "heading");
    assert.equal(blocks[0].level, 3);
    assert.deepEqual(blocks[0].children, [{ type: "code", text: "flake-check" }]);

    assert.equal(blocks[1].type, "list");
    assert.equal(blocks[1].items.length, 4);
    assert.deepEqual(blocks[1].items[0], [
      { type: "strong", children: [{ type: "text", text: "Status:" }] },
      { type: "text", text: " failed (exit 1)" },
    ]);

    assert.equal(blocks[2].type, "heading");
    assert.equal(blocks[2].level, 4);

    assert.equal(blocks[3].type, "code_block");
    assert.equal(blocks[3].language, "text");
    assert.equal(blocks[3].code, "error[E0308]: mismatched types\n```nested```");
  });

  it("treats untrusted HTML and javascript links as inert text", () => {
    const blocks = markdownLib.parseMarkdown(
      "<script>alert(1)</script> [click](javascript:alert(1)) <img src=x onerror=alert(1)>",
    );
    assert.equal(blocks.length, 1);
    assert.equal(blocks[0].type, "paragraph");
    assert.deepEqual(blocks[0].children, [
      {
        type: "text",
        text: "<script>alert(1)</script> [click](javascript:alert(1)) <img src=x onerror=alert(1)>",
      },
    ]);
  });

  it("does not misparse inline triple-backtick code as a code fence", () => {
    const blocks = markdownLib.parseMarkdown("```inline```\n\n**Bold `code`**");
    assert.equal(blocks.length, 2);
    assert.equal(blocks[0].type, "paragraph");
    assert.deepEqual(blocks[0].children, [{ type: "code", text: "inline" }]);
    assert.equal(blocks[1].type, "paragraph");
    assert.deepEqual(blocks[1].children, [
      {
        type: "strong",
        children: [
          { type: "text", text: "Bold " },
          { type: "code", text: "code" },
        ],
      },
    ]);
  });
});

describe("log search", () => {
  it("finds case-insensitive matches across segments and caps highlights cleanly", () => {
    const segments = [
      { stream: /** @type {const} */ ("stdout"), text: "Error: first\nok\n" },
      { stream: /** @type {const} */ ("stderr"), text: "ERROR: second error" },
    ];
    const result = logSearchLib.searchLogSegments(segments, "error");
    assert.equal(result.totalMatches, 3);
    assert.equal(result.highlightedMatches, 3);
    assert.equal(result.capped, false);

    const capped = logSearchLib.searchLogSegments(segments, "error", 2);
    assert.equal(capped.totalMatches, 3);
    assert.equal(capped.highlightedMatches, 2);
    assert.equal(capped.capped, true);
  });

  it("preserves text alignment when case folding changes UTF-16 length", () => {
    const segments = [{ stream: /** @type {const} */ ("stdout"), text: "\u0130 error tail" }];
    const result = logSearchLib.searchLogSegments(segments, "error");
    assert.equal(result.totalMatches, 1);
    assert.deepEqual(result.segments[0].parts, [
      { text: "\u0130 ", matchIndex: null },
      { text: "error", matchIndex: 0 },
      { text: " tail", matchIndex: null },
    ]);
  });

  it("rejects invalid highlight bounds", () => {
    const segments = [{ stream: /** @type {const} */ ("stdout"), text: "error" }];
    assert.throws(() => logSearchLib.searchLogSegments(segments, "error", -1), /Invariant/);
    assert.throws(() => logSearchLib.searchLogSegments(segments, "error", 1.5), /Invariant/);
    assert.throws(() => logSearchLib.searchLogSegments(segments, "error", NaN), /Invariant/);
  });

  it("sanitizes and bounds log download filenames", () => {
    assert.equal(
      logSearchLib.logDownloadFilename("142", "flake-check / x86_64"),
      "run-142-flake-check-x86_64.log",
    );
    const bounded = logSearchLib.logDownloadFilename("142", "a".repeat(200));
    assert.ok(bounded.length <= 135, `expected bounded filename, got length ${bounded.length}`);
    assert.throws(() => logSearchLib.logDownloadFilename("///", "check"), /Invariant/);
  });
});

describe("runs list page", () => {
  const sampleRuns = [
    {
      id: "142",
      projectId: "1",
      trigger: "push",
      refName: "refs/heads/main",
      headSha: "a1b2c3d4e5f60000000000000000000000000000",
      actor: "lorenzolfm",
      state: "failed",
      priority: "normal",
      priorityReason: "default",
      cancelReason: null,
      createdAt: "2026-12-13T10:00:00.000Z",
      startedAt: "2026-12-13T10:00:02.000Z",
      finishedAt: "2026-12-13T10:04:20.000Z",
    },
    {
      id: "141",
      projectId: "2",
      trigger: "manual",
      refName: "refs/heads/main",
      headSha: "f0e1d2c3b4a50000000000000000000000000000",
      actor: "lorenzolfm",
      state: "succeeded",
      priority: "normal",
      priorityReason: "default",
      cancelReason: null,
      createdAt: "2026-12-13T09:00:00.000Z",
      startedAt: "2026-12-13T09:00:01.000Z",
      finishedAt: "2026-12-13T09:01:00.000Z",
    },
  ];

  it("renders all server-side filter controls and server-returned rows without hiding", () => {
    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          runs: [sampleRuns[0]],
          projectSummaries: {
            1: { slug: "garimpo", mode: "gate" },
            2: { slug: "elo", mode: "gate" },
          },
          projects: [
            { id: "2", slug: "elo" },
            { id: "1", slug: "garimpo" },
          ],
          filters: {
            projectId: null,
            state: "failed",
            branch: "main",
            trigger: "push",
            actor: "lorenzolfm",
            sha: "a1b2c3d",
          },
          show: 100,
          paging: { state: "more", nextShow: 200 },
          problem: null,
        },
      },
    });
    assert.match(body, /<form[^>]*method="get"[^>]*action="\/runs"/);
    for (const name of ["project", "trigger", "branch", "actor", "sha"]) {
      assert.ok(body.includes(`name="${name}"`), name);
    }
    assert.match(body, /<input type="hidden" name="state" value="failed"/);
    assert.doesNotMatch(body, /<select[^>]*name="state"/);
    assert.doesNotMatch(body, /Filter by state/);
    assert.match(body, /Filter by project/);
    assert.match(body, /Filter by trigger/);
    assert.match(body, /Filter by branch or ref/);
    assert.match(body, /Filter by actor/);
    assert.match(body, /Filter by commit SHA/);
    assert.match(body, /Clear filters/);
    assert.doesNotMatch(body, /runs loaded/);
    assert.match(body, /Load older runs/);
    assert.match(body, /#142/);
    assert.doesNotMatch(body, /#141/);
  });

  it("renders held duration, Bot PRs held pill, inline Run now button, and release banner", () => {
    const heldRun = {
      id: "4821",
      projectId: "1",
      trigger: "pull_request",
      priority: "low",
      priorityReason: "bot_sender",
      prSenderIsBot: true,
      refName: "refs/heads/renovate/rust-1.88",
      headSha: "a4f91c2000000000000000000000000000000000",
      actor: "renovate[bot]",
      state: "held",
      cancelReason: null,
      createdAt: "2026-12-13T10:00:00.000Z",
      startedAt: null,
      finishedAt: null,
      activity: {
        heldSeconds: 2530,
        waitingSeconds: 0,
        runningSeconds: 0,
        stateSince: null,
        releasedAt: null,
      },
    };
    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          runs: [heldRun, sampleRuns[1]],
          projectSummaries: {
            1: { slug: "garimpo", mode: "gate", holdBotPullRequests: true },
            2: { slug: "elo", mode: "gate", holdBotPullRequests: false },
          },
          projects: [
            { id: "2", slug: "elo" },
            { id: "1", slug: "garimpo" },
          ],
          filters: {
            projectId: null,
            state: "held",
            branch: null,
            trigger: null,
            actor: null,
            sha: null,
          },
          show: 100,
          paging: { state: "done" },
          problem: null,
        },
        form: { release: { kind: "started_another", runId: "4820", startedRunId: "4822" } },
      },
    });
    assert.match(body, />held</);
    assert.match(body, />actions</);
    assert.match(body, /42m 10s/);
    assert.match(body, /Bot PRs held/);
    assert.match(body, /action="\?\/release"/);
    assert.match(body, /name="runId" value="4821"/);
    assert.match(body, /Run now/);
    assert.match(body, /was no longer held:[\s\S]*?#4820[\s\S]*?View run #4822/);
    assert.match(body, /href="\/runs\/4822"/);
    assert.match(body, /id="runs-filter-project"/);
    assert.match(body, /id="runs-release-banner-link"/);
    assert.match(body, /id="run-link-4821"/);
    assert.match(body, /id="run-link-141"/);
    assert.match(body, /<button[^>]*id="release-run-4821"[^>]*aria-describedby="run-link-4821"/);
    assert.equal((body.match(/Run now/g) ?? []).length, 1);
  });

  it("releases a held run inline on /runs and returns 409 on conflict", async (t) => {
    const { actions } = await vite.ssrLoadModule("/src/routes/runs/+page.server.ts");
    const { control } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { RunState } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");
    const run = {
      id: 4820n,
      projectId: 7n,
      refName: "refs/pull/12/head",
      headSha: "b".repeat(40),
      state: RunState.HELD,
    };
    let startedRunId = run.id;
    const respond =
      (/** @type {() => unknown} */ make) =>
      (/** @type {unknown[]} */ ...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        reply(null, make());
      };
    t.mock.method(
      control(),
      "getRun",
      respond(() => ({ run })),
    );
    t.mock.method(
      control(),
      "listProjects",
      respond(() => ({ projects: [{ id: 7n, slug: "garimpo", defaultLabels: [] }] })),
    );
    const triggerRpc = t.mock.method(
      control(),
      "triggerRun",
      respond(() => ({ run: { id: startedRunId } })),
    );
    const submit = (/** @type {string} */ body) =>
      actions.release({
        request: new Request("http://localhost/runs?/release", {
          method: "POST",
          body: new URLSearchParams(body),
        }),
      });

    assert.equal((await submit("runId=bad")).status, 400);
    assert.equal(triggerRpc.mock.callCount(), 0);

    assert.deepEqual(await submit("runId=4820"), {
      release: { kind: "released", runId: "4820" },
    });
    startedRunId = 4822n;
    assert.deepEqual(await submit("runId=4820"), {
      release: { kind: "started_another", runId: "4820", startedRunId: "4822" },
    });
    assert.equal(triggerRpc.mock.callCount(), 2);

    run.state = RunState.RUNNING;
    const conflict = await submit("runId=4820");
    assert.equal(conflict.status, 409);
    assert.equal(triggerRpc.mock.callCount(), 2);
  });

  it("counts held runs past the recent runs and keeps those when the count fails", async (t) => {
    const { load } = await vite.ssrLoadModule("/src/routes/projects/[slug]/+page.server.ts");
    const { control } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { Run, RunPriority, RunState, RunTriggerEvent } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/types.ts",
    );
    const makeRun = (/** @type {number} */ id, /** @type {number} */ state) =>
      Run.create({
        id: BigInt(id),
        projectId: 7n,
        version: 1n,
        priority: RunPriority.LOW,
        triggerEvent: RunTriggerEvent.PULL_REQUEST,
        refName: "refs/pull/12/head",
        headSha: "b".repeat(40),
        actor: "renovate[bot]",
        state,
      });
    let heldFails = false;
    t.mock.method(control(), "listRuns", (/** @type {any[]} */ ...args) => {
      const reply = args.at(-1);
      if (args[0].state !== RunState.HELD) {
        reply(null, { runs: [makeRun(100, RunState.SUCCEEDED)] });
      } else if (heldFails) {
        reply(new Error("held listing failed"));
      } else {
        const runs = Array.from({ length: 20 }, (_, index) => makeRun(50 - index, RunState.HELD));
        reply(null, { runs });
      }
    });
    const visit = () =>
      load({
        parent: async () => ({ project: { id: "7", publicId: "", slug: "garimpo" } }),
        url: new URL("http://localhost/projects/garimpo"),
      });

    const counted = await visit();
    assert.deepEqual(counted.heldRuns, { count: 20, hasMore: false });
    assert.equal(counted.heldRunsProblem, null);

    heldFails = true;
    const failed = await visit();
    assert.equal(failed.heldRuns, null);
    assert.ok(failed.heldRunsProblem);
    assert.equal(failed.runsProblem, null);
    assert.equal(failed.recentRuns.length, 1);
  });

  it("renders a clear empty state when active metadata filters match zero runs", () => {
    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          runs: [],
          projectSummaries: { 1: { slug: "garimpo", mode: "gate" } },
          projects: [{ id: "1", slug: "garimpo" }],
          filters: {
            projectId: "1",
            state: "failed",
            branch: "main",
            trigger: null,
            actor: null,
            sha: null,
          },
          show: 100,
          paging: { state: "complete" },
          problem: null,
        },
      },
    });
    assert.match(body, /No runs match the current filters\./);
  });

  it("renders a fallback project option when filtering by an unlisted project id", () => {
    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          runs: [],
          projectSummaries: { 1: { slug: "garimpo", mode: "gate" } },
          projects: [{ id: "1", slug: "garimpo" }],
          filters: { projectId: "999", state: null },
          show: 100,
          paging: { state: "complete" },
          problem: null,
        },
      },
    });
    assert.match(body, /<option[^>]*value="999"[^>]*>project #999<\/option>/);
    assert.match(body, /No runs for this project yet\./);
  });

  it("renders state preset chips and clickable filter links that preserve active filters", () => {
    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          runs: [sampleRuns[0]],
          projectSummaries: {
            1: { slug: "garimpo", mode: "gate" },
          },
          projects: [{ id: "1", slug: "garimpo" }],
          filters: {
            projectId: null,
            state: "failed",
            branch: null,
            trigger: null,
            actor: null,
            sha: null,
          },
          show: 100,
          paging: { state: "complete" },
          problem: null,
        },
      },
    });

    assert.match(body, /aria-label="State presets"/);
    assert.doesNotMatch(body, /<select[^>]*name="state"/);
    assert.match(body, /<a[^>]*href="\/runs"[^>]*>[\s\S]*?All[\s\S]*?<\/a>/);
    assert.match(
      body,
      /<a[^>]*href="\/runs"[^>]*aria-current="page"[^>]*>[\s\S]*?Failed[\s\S]*?<\/a>/,
    );
    const presets = body.match(/<nav aria-label="State presets"[\s\S]*?<\/nav>/)?.[0] ?? "";
    assert.equal(presets.match(/<a\b/g)?.length, runsLib.RUN_STATES.length + 1);
    for (const state of runsLib.RUN_STATES.filter((state) => state !== "failed")) {
      assert.match(presets, new RegExp(`<a[^>]*href="/runs\\?state=${state}"`), state);
    }

    assert.match(
      body,
      /<a[^>]*href="\/runs\?project=1&amp;state=failed"[^>]*>[\s\S]*?garimpo[\s\S]*?<\/a>/,
    );
    assert.match(
      body,
      /<a[^>]*href="\/runs\?state=failed&amp;branch=main"[^>]*>[\s\S]*?main[\s\S]*?<\/a>/,
    );
    assert.match(
      body,
      new RegExp(
        '<a[^>]*href="/runs\\?state=failed&amp;sha=a1b2c3d4e5f6"[^>]*>[\\s\\S]*?' +
          "a1b2c3d4e5f6[\\s\\S]*?</a>",
      ),
    );
    assert.match(
      body,
      /<a[^>]*href="\/runs\?state=failed&amp;trigger=push"[^>]*>[\s\S]*?Push[\s\S]*?<\/a>/,
    );
    assert.match(
      body,
      new RegExp(
        '<a[^>]*href="/runs\\?state=failed&amp;actor=lorenzolfm"[^>]*>[\\s\\S]*?' +
          "lorenzolfm[\\s\\S]*?</a>",
      ),
    );
  });

  it("renders held duration, em-dash waited/ran times, and inline release action", () => {
    const heldRun = {
      id: "1842",
      projectId: "1",
      trigger: "pull_request",
      refName: "refs/heads/dependabot/cargo/tokio",
      headSha: "9f3a2c10e4b10000000000000000000000000000",
      actor: "dependabot[bot]",
      state: "held",
      priority: "low",
      priorityReason: "bot_sender",
      prSenderIsBot: true,
      cancelReason: null,
      createdAt: "2026-12-13T10:00:00.000Z",
      startedAt: null,
      finishedAt: null,
      activity: {
        heldSeconds: 840,
        waitingSeconds: 0,
        runningSeconds: 0,
        stateSince: null,
        releasedAt: null,
      },
    };
    const releasedRun = {
      id: "1841",
      projectId: "1",
      trigger: "pull_request",
      refName: "refs/heads/dependabot/cargo/serde",
      headSha: "4c8d1f2a7e900000000000000000000000000000",
      actor: "dependabot[bot]",
      state: "succeeded",
      priority: "normal",
      priorityReason: "started_by_person",
      prSenderIsBot: true,
      cancelReason: null,
      createdAt: "2026-12-13T09:00:00.000Z",
      startedAt: "2026-12-13T09:05:00.000Z",
      finishedAt: "2026-12-13T09:08:00.000Z",
      activity: {
        heldSeconds: 300,
        waitingSeconds: 12,
        runningSeconds: 171,
        stateSince: null,
        releasedAt: "2026-12-13T09:05:00.000Z",
      },
    };

    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          runs: [heldRun, releasedRun],
          projectSummaries: { 1: { slug: "acme/api", mode: "gate", holdBotPullRequests: true } },
          projects: [{ id: "1", slug: "acme/api" }],
          filters: {
            projectId: null,
            state: null,
            branch: null,
            trigger: null,
            actor: null,
            sha: null,
          },
          show: 100,
          paging: { state: "complete" },
          problem: null,
        },
      },
    });

    const rows = body.match(/<tr\b[^>]*>[\s\S]*?<\/tr>/g) ?? [];
    const heldRow = rows.find((row) => row.includes("#1842"));
    const releasedRow = rows.find((row) => row.includes("#1841"));
    assert.ok(heldRow, "expected held row #1842");
    assert.ok(releasedRow, "expected previously held row #1841");

    const heldCells = heldRow.match(/<td\b[^>]*>[\s\S]*?<\/td>/g) ?? [];
    assert.equal(heldCells.length, 12);
    assert.match(heldCells[8], /14m/);
    assert.match(heldCells[9], /—/);
    assert.doesNotMatch(heldCells[9], /\b0s\b/);
    assert.match(heldCells[10], /—/);
    assert.doesNotMatch(heldCells[10], /\b0s\b/);
    assert.match(heldCells[11], /action="\?\/release"/);
    assert.match(heldCells[11], /name="runId" value="1842"/);
    assert.match(heldCells[11], /Run now/);

    const releasedCells = releasedRow.match(/<td\b[^>]*>[\s\S]*?<\/td>/g) ?? [];
    assert.equal(releasedCells.length, 12);
    assert.match(releasedCells[8], /5m/);
    assert.match(releasedCells[9], /12s/);
    assert.match(releasedCells[10], /2m 51s/);
    assert.doesNotMatch(releasedCells[11], /Run now/);
  });

  it("renders priority column badges, tooltips, bot indicator, and null fallback", () => {
    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          runs: [
            {
              ...sampleRuns[0],
              id: "418",
              trigger: "push",
              priority: "high",
              priorityReason: "push",
              state: "pending",
            },
            {
              ...sampleRuns[0],
              id: "417",
              trigger: "pull_request",
              priority: "high",
              priorityReason: "project_setting",
              prSenderIsBot: false,
              state: "pending",
            },
            {
              ...sampleRuns[0],
              id: "416",
              trigger: "pull_request",
              priority: "normal",
              priorityReason: "human_sender",
              prSenderIsBot: false,
              state: "pending",
            },
            {
              ...sampleRuns[0],
              id: "415",
              trigger: "pull_request",
              priority: "low",
              priorityReason: "bot_sender",
              prSenderIsBot: true,
              actor: "dependabot[bot]",
              state: "pending",
            },
            {
              ...sampleRuns[1],
              id: "414",
              priority: null,
            },
          ],
          projectSummaries: {
            1: { slug: "garimpo", mode: "gate" },
            2: { slug: "lune", mode: "gate" },
          },
          projects: [
            { id: "1", slug: "garimpo" },
            { id: "2", slug: "lune" },
          ],
          filters: {
            projectId: null,
            state: null,
            branch: null,
            trigger: null,
            actor: null,
            sha: null,
          },
          show: 100,
          paging: { state: "complete" },
          problem: null,
        },
      },
    });

    assert.match(body, /<th[^>]*>[\s\S]*?priority[\s\S]*?<\/th>/);
    assert.match(body, /title="high priority \(push\)"[^>]*>[\s\S]*?High/);
    assert.match(body, /title="high priority \(project setting\)"[^>]*>[\s\S]*?High/);
    assert.match(body, /title="normal priority \(human sender\)"[^>]*>[\s\S]*?Normal/);
    assert.match(body, /title="low priority \(bot sender\)"[^>]*>[\s\S]*?Low/);
    assert.match(body, /title="Pull request event sent by a bot"[^>]*>\s*bot\s*<\/span>/);
  });

  it("exposes mobile targets, filter link cues, tabular run IDs, and hint disclosures", () => {
    const failedShadowRun = {
      ...sampleRuns[0],
      id: "142",
      projectId: "1",
      state: "failed",
      failureCause: "network",
    };
    const heldBotRun = {
      ...sampleRuns[1],
      id: "4821",
      projectId: "2",
      trigger: "pull_request",
      refName: "refs/heads/renovate/rust-1.88",
      headSha: "a4f91c2000000000000000000000000000000000",
      actor: "renovate[bot]",
      state: "held",
    };
    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          runs: [failedShadowRun, heldBotRun],
          projectSummaries: {
            1: { slug: "garimpo", mode: "shadow", holdBotPullRequests: false },
            2: { slug: "elo", mode: "gate", holdBotPullRequests: true },
          },
          projects: [
            { id: "1", slug: "garimpo" },
            { id: "2", slug: "elo" },
          ],
          filters: {
            projectId: "1",
            state: null,
            branch: null,
            trigger: null,
            actor: null,
            sha: null,
          },
          show: 100,
          paging: { state: "complete" },
          problem: null,
        },
      },
    });

    const assertMobileControlTarget = (/** @type {string} */ tag, /** @type {string} */ label) => {
      assert.match(tag, /\bmin-h-11\b/, `${label} should use min-h-11 on mobile`);
      assert.match(tag, /\bsm:min-h-9\b/, `${label} should use sm:min-h-9 on desktop`);
      assert.doesNotMatch(
        tag,
        /(?:^|[\s"])min-h-9(?=$|[\s"])/,
        `${label} must not override mobile height with bare min-h-9`,
      );
    };

    const performanceLink = body.match(/<a\b[^>]*href="\/performance\?project=garimpo"[^>]*>/)?.[0];
    assert.ok(performanceLink, "expected Performance header link");
    assertMobileControlTarget(performanceLink, "Performance header link");

    const runProjectLink = body.match(/<a\b[^>]*href="\/projects"[^>]*>/)?.[0];
    assert.ok(runProjectLink, "expected Run a project header link");
    assertMobileControlTarget(runProjectLink, "Run a project header link");

    const presetsNav = body.match(/<nav aria-label="State presets"[\s\S]*?<\/nav>/)?.[0] ?? "";
    const presetLinks = presetsNav.match(/<a\b[^>]*>/g) ?? [];
    assert.equal(presetLinks.length, runsLib.RUN_STATES.length + 1);
    for (const presetLink of presetLinks) {
      assertMobileControlTarget(presetLink, "state preset link");
    }

    for (const field of ["project", "trigger"]) {
      const selectTag = body.match(new RegExp(`<select\\b[^>]*name="${field}"[^>]*>`))?.[0];
      assert.ok(selectTag, `expected ${field} select`);
      assertMobileControlTarget(selectTag, `${field} select`);
    }
    for (const field of ["branch", "actor", "sha"]) {
      const inputTag = body.match(new RegExp(`<input\\b[^>]*name="${field}"[^>]*>`))?.[0];
      assert.ok(inputTag, `expected ${field} input`);
      assertMobileControlTarget(inputTag, `${field} input`);
    }

    const applyButton = body.match(
      /<button\b[^>]*type="submit"[^>]*data-pending="false"[^>]*>/,
    )?.[0];
    assert.ok(applyButton, "expected Apply button");
    assertMobileControlTarget(applyButton, "Apply button");

    const clearButton = body.match(
      /<button\b[^>]*>(?:(?!<\/button>)[\s\S])*?Clear filters(?:(?!<\/button>)[\s\S])*?<\/button>/,
    )?.[0];
    assert.ok(clearButton, "expected Clear filters button");
    assertMobileControlTarget(clearButton, "Clear filters button");

    const runIdCell = body.match(
      /<td\b[^>]*>(?:(?!<\/td>)[\s\S])*?id="run-link-142"(?:(?!<\/td>)[\s\S])*?<\/td>/,
    )?.[0];
    assert.ok(runIdCell, "expected run #142 ID cell");
    assert.match(runIdCell, /^<td\b[^>]*\btabular-nums\b/);

    const runIdLink = body.match(/<a\b[^>]*id="run-link-142"[^>]*>/)?.[0];
    assert.ok(runIdLink, "expected run #142 link");
    assert.match(runIdLink, /\bmin-h-11\b/);
    assert.match(runIdLink, /\bmin-w-11\b/);
    assert.match(runIdLink, /\bsm:min-h-7\b/);
    assert.match(runIdLink, /\bsm:min-w-7\b/);
    assert.match(runIdLink, /\bunderline\b/);

    const tableBody = body.match(/<tbody\b[^>]*>[\s\S]*?<\/tbody>/)?.[0] ?? "";
    assert.ok(tableBody, "expected runs table body");

    const filterLinkHrefs = [
      "/runs?project=1",
      "/runs?project=1&amp;branch=main",
      "/runs?project=1&amp;sha=a1b2c3d4e5f6",
      "/runs?project=1&amp;trigger=push",
      "/runs?project=1&amp;actor=lorenzolfm",
    ];
    for (const href of filterLinkHrefs) {
      const escapedHref = href.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      const linkTag = tableBody.match(new RegExp(`<a\\b[^>]*href="${escapedHref}"[^>]*>`))?.[0];
      assert.ok(linkTag, `expected inline filter link for ${href}`);
      assert.match(linkTag, /\binline-flex\b/);
      assert.match(linkTag, /\bmin-h-11\b/);
      assert.match(linkTag, /\bitems-center\b/);
      assert.match(linkTag, /\bsm:min-h-7\b/);
      assert.match(linkTag, /\bunderline\b/);
      assert.match(linkTag, /\bdecoration-dotted\b/);
    }

    const hintChecks = [
      {
        id: "run-failure-cause-hint-142",
        buttonText: "Network",
        noteText: "A download or a request to another service failed.",
      },
      {
        id: "run-shadow-hint-142",
        buttonText: "shadow",
        noteText:
          "Shadow mode: posts neutral GitHub checks immediately and yields worker priority to " +
          "gating projects.",
      },
      {
        id: "run-bot-prs-held-hint-4821",
        buttonText: "Bot PRs held",
        noteText: "Bot pull requests are held until an operator releases them manually.",
      },
    ];
    for (const { id, buttonText, noteText } of hintChecks) {
      const buttonMatch = body.match(
        new RegExp(`<button\\b[^>]*aria-controls="${id}"[^>]*>[\\s\\S]*?<\\/button>`),
      )?.[0];
      assert.ok(buttonMatch, `expected disclosure toggle button for ${id}`);
      assert.match(buttonMatch, /type="button"/);
      assert.match(buttonMatch, /aria-expanded="false"/);
      assert.doesNotMatch(buttonMatch, /\btitle="/);
      if (id === "run-failure-cause-hint-142") {
        assert.match(buttonMatch, /\bflex\b/);
        assert.match(buttonMatch, /\bw-fit\b/);
      }
      assert.ok(buttonMatch.includes(buttonText), `expected ${buttonText} inside ${id} button`);

      const noteMatch = body.match(new RegExp(`<p\\b[^>]*id="${id}"[^>]*>[\\s\\S]*?<\\/p>`))?.[0];
      assert.ok(noteMatch, `expected inline disclosure note ${id}`);
      assert.match(noteMatch, /\bhidden\b/);
      assert.ok(noteMatch.includes(noteText), `expected hint text in ${id}`);
    }
  });

  it("manages run hint disclosure state, stale reconciliation, and Escape guards", () => {
    const {
      CLOSED_RUN_HINT_STATE,
      isRunHintOpen,
      resolveRunHintState,
      runHintNoteId,
      shouldDismissRunHintOnKeydown,
      toggleRunHintState,
    } = runsLib;

    assert.equal(runHintNoteId("142", "failure-cause"), "run-failure-cause-hint-142");
    assert.equal(runHintNoteId("142", "shadow"), "run-shadow-hint-142");
    assert.equal(runHintNoteId("4821", "bot-prs-held"), "run-bot-prs-held-hint-4821");
    assert.throws(() => runHintNoteId("", "shadow"), /runId/);
    assert.throws(() => runHintNoteId("142 143", "shadow"), /runId/);
    assert.throws(() => runHintNoteId("142", /** @type {any} */ ("invalid")), /RunHintKind/);

    const opened = toggleRunHintState(CLOSED_RUN_HINT_STATE, "142", "shadow");
    assert.deepEqual(opened, { kind: "open", runId: "142", hintKind: "shadow" });
    assert.equal(isRunHintOpen(opened, "142", "shadow"), true);
    assert.equal(isRunHintOpen(opened, "142", "failure-cause"), false);
    assert.equal(isRunHintOpen(opened, "4821", "shadow"), false);

    const switched = toggleRunHintState(opened, "4821", "bot-prs-held");
    assert.deepEqual(switched, { kind: "open", runId: "4821", hintKind: "bot-prs-held" });
    assert.equal(toggleRunHintState(switched, "4821", "bot-prs-held"), CLOSED_RUN_HINT_STATE);

    const summaries = {
      1: { mode: "shadow", holdBotPullRequests: false },
      2: { mode: "gate", holdBotPullRequests: true },
    };
    const runs = [
      {
        id: "142",
        projectId: "1",
        state: "failed",
        failureCause: /** @type {const} */ ("network"),
      },
      { id: "4821", projectId: "2", state: "held", failureCause: null },
    ];
    assert.deepEqual(resolveRunHintState(opened, runs, summaries), opened);
    assert.deepEqual(resolveRunHintState(switched, runs, summaries), switched);
    const failureOpened = toggleRunHintState(CLOSED_RUN_HINT_STATE, "142", "failure-cause");
    assert.deepEqual(resolveRunHintState(failureOpened, runs, summaries), failureOpened);
    assert.equal(
      resolveRunHintState(
        failureOpened,
        [{ id: "142", projectId: "1", state: "failed", failureCause: null }],
        summaries,
      ),
      CLOSED_RUN_HINT_STATE,
    );
    assert.equal(
      resolveRunHintState(
        switched,
        [{ id: "4821", projectId: "2", state: "running", failureCause: null }],
        summaries,
      ),
      CLOSED_RUN_HINT_STATE,
    );
    assert.equal(
      resolveRunHintState(opened, runs, { 1: { mode: "gate", holdBotPullRequests: false } }),
      CLOSED_RUN_HINT_STATE,
    );
    assert.equal(resolveRunHintState(opened, [], summaries), CLOSED_RUN_HINT_STATE);

    const baseEscape = {
      key: "Escape",
      altKey: false,
      ctrlKey: false,
      metaKey: false,
      shiftKey: false,
      isComposing: false,
      defaultPrevented: false,
    };
    assert.equal(shouldDismissRunHintOnKeydown(baseEscape, opened, false), true);
    assert.equal(shouldDismissRunHintOnKeydown(baseEscape, CLOSED_RUN_HINT_STATE, false), false);
    assert.equal(shouldDismissRunHintOnKeydown(baseEscape, opened, true), false);
    assert.equal(
      shouldDismissRunHintOnKeydown({ ...baseEscape, defaultPrevented: true }, opened, false),
      false,
    );
    assert.equal(
      shouldDismissRunHintOnKeydown({ ...baseEscape, isComposing: true }, opened, false),
      false,
    );
    assert.equal(
      shouldDismissRunHintOnKeydown({ ...baseEscape, ctrlKey: true }, opened, false),
      false,
    );
    assert.equal(
      shouldDismissRunHintOnKeydown({ ...baseEscape, altKey: true }, opened, false),
      false,
    );
    assert.equal(
      shouldDismissRunHintOnKeydown({ ...baseEscape, metaKey: true }, opened, false),
      false,
    );
    assert.equal(
      shouldDismissRunHintOnKeydown({ ...baseEscape, shiftKey: true }, opened, false),
      false,
    );
    assert.equal(
      shouldDismissRunHintOnKeydown({ ...baseEscape, key: "Enter" }, opened, false),
      false,
    );
  });
});

describe("run detail page", () => {
  const baseRun = {
    id: "142",
    projectId: "1",
    trigger: "push",
    priority: "high",
    priorityReason: /** @type {const} */ ("push"),
    refName: "refs/heads/main",
    headSha: "a1b2c3d4e5f60000000000000000000000000000",
    actor: "lorenzolfm",
    state: "failed",
    cancelReason: null,
    createdAt: "2026-12-13T10:00:00.000Z",
    startedAt: "2026-12-13T10:00:02.000Z",
    finishedAt: "2026-12-13T10:04:20.000Z",
  };

  it("splits a run's time by state and adds the time since the last change", () => {
    const run = {
      ...baseRun,
      priority: /** @type {const} */ ("high"),
      supersededByRunId: null,
      finishedAt: null,
      activity: {
        heldSeconds: 30,
        waitingSeconds: 5,
        runningSeconds: 60,
        stateSince: "2026-12-13T10:02:00.000Z",
        releasedAt: null,
      },
    };
    const now = new Date("2026-12-13T10:02:10.000Z");
    const times = (/** @type {string} */ state) => runsLib.runTimes({ ...run, state }, now);
    assert.deepEqual(times("held"), { held: 40, waiting: 5, running: 60 });
    assert.deepEqual(times("pending"), { held: 30, waiting: 15, running: 60 });
    assert.deepEqual(times("waiting"), { held: 30, waiting: 15, running: 60 });
    assert.deepEqual(times("running"), { held: 30, waiting: 5, running: 70 });
    assert.deepEqual(times("succeeded"), { held: 30, waiting: 5, running: 60 });
    assert.equal(runsLib.runTimes({ ...run, activity: null }, now), null);
  });

  it("offers Run now only for a held run", () => {
    const page = (/** @type {string} */ state) =>
      render(runDetailPage, {
        props: {
          data: {
            pageTitle: "Run #142",
            run: { ...baseRun, state, startedAt: null, finishedAt: null },
            jobs: [],
            project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
            workerNames: {},
            mcpActions: [],
          },
          form: null,
        },
      }).body;
    assert.match(page("held"), /action="\?\/release"/);
    assert.match(page("held"), /waits for a person to ask for it/);
    assert.doesNotMatch(page("pending"), /action="\?\/release"/);
  });

  it("says what decided the priority, and nothing when the server gave no reason", () => {
    const label = (
      /** @type {import("../src/lib/runs").RunPriority} */ priority,
      /** @type {import("../src/lib/runs").RunPriorityReason | null} */ priorityReason,
    ) => runsLib.runPriorityLabel({ ...baseRun, priority, priorityReason });
    assert.equal(label("high", "push"), "high priority (push)");
    assert.equal(label("high", "project_setting"), "high priority (project setting)");
    assert.equal(label("normal", "human_sender"), "normal priority (human sender)");
    assert.equal(
      label("normal", "earlier_human_push"),
      "normal priority (earlier push by a person)",
    );
    assert.equal(label("normal", "started_by_person"), "normal priority (started by a person)");
    assert.equal(label("low", "bot_sender"), "low priority (bot sender)");
    assert.equal(label("low", "sender_type_unavailable"), "low priority (sender type unavailable)");
    assert.equal(label("low", "bot_actor"), "low priority");
    assert.equal(label("normal", "default"), "normal priority");
    assert.equal(label("normal", null), "normal priority");

    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #143",
          run: {
            ...baseRun,
            id: "143",
            trigger: "pull_request",
            actor: "example-bot[bot]",
            priority: "high",
            priorityReason: "project_setting",
            prSenderIsBot: true,
          },
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: {},
          jobs: [],
          canOperate: false,
          canAdmin: false,
        },
      },
    });
    assert.match(body, /high priority \(project setting\)/);
  });

  it("renders worker names, rerun action, escaped markdown summary, and log toolbar", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #142",
          run: baseRun,
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: { 7: "builder-nix-01" },
          jobs: [
            {
              id: "501",
              name: "flake-check",
              kind: "nix_build",
              state: "failed",
              attempt: 1,
              maxAttempts: 3,
              workerId: "7",
              exitCode: 1,
              summary: [
                "### `flake-check`",
                "",
                "- **Status:** failed (exit 1)",
                "",
                "```text",
                "<script>alert(1)</script>",
                "```",
              ].join("\n"),
              leaseExpiresAt: null,
              startedAt: "2026-12-13T10:00:05.000Z",
              finishedAt: "2026-12-13T10:03:47.000Z",
            },
            {
              id: "502",
              name: "cargo-clippy",
              kind: "step",
              state: "succeeded",
              attempt: 1,
              maxAttempts: 3,
              workerId: "99",
              exitCode: 0,
              summary: null,
              leaseExpiresAt: null,
              startedAt: "2026-12-13T10:00:05.000Z",
              finishedAt: "2026-12-13T10:00:41.000Z",
            },
          ],
        },
        form: { problem: "cannot rerun job while a dependency is failed or cancelled" },
      },
    });

    assert.match(body, /high priority \(push\)/);
    assert.match(body, /builder-nix-01/);
    assert.match(body, /worker #99/);
    assert.match(body, /Rerun job/);
    const buttons = body.match(/<button\b[^>]*>[\s\S]*?<\/button>/g) ?? [];
    const rerunJobButton = buttons.find((markup) => markup.includes("Rerun job"));
    assert.ok(rerunJobButton, "missing button Rerun job");
    assert.match(rerunJobButton, /\bbg-surface-subtle\b/);
    const rerunFailedButton = buttons.find((markup) => markup.includes("Rerun failed jobs"));
    assert.ok(rerunFailedButton, "missing button Rerun failed jobs");
    assert.match(rerunFailedButton, /\bbg-status-warning-bg\b/);
    assert.doesNotMatch(rerunFailedButton, /\bbg-surface-subtle\b/);
    assert.match(body, /value="501"/);
    assert.doesNotMatch(body, /value="502"/);
    assert.match(body, /cannot rerun job while a dependency is failed or cancelled/);
    assert.match(body, /<strong[^>]*>[\s\S]*Status:[\s\S]*<\/strong>/);
    assert.match(body, /<code[^>]*>flake-check<\/code>/);
    assert.match(body, /&lt;script(?:&gt;|>)alert\(1\)&lt;\/script(?:&gt;|>)/);
    assert.doesNotMatch(body, /<script>alert\(1\)<\/script>/);
    assert.match(body, /Rerun failed jobs/);
    assert.match(body, /Rerun all jobs/);
    assert.match(body, /action="\?\/rerunRun"/);
    assert.match(body, /name="mode" value="failed_only"/);
    assert.match(body, /name="mode" value="all"/);
    assert.match(body, /Search logs of flake-check/);
    assert.match(body, /Copy/);
    assert.match(body, /Download/);
  });

  it("submits exactly one rerun mode and requires the requested run back", async (t) => {
    const { actions } = await vite.ssrLoadModule("/src/routes/runs/[id]/+page.server.ts");
    const { control } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { RerunRunMode } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts");
    let omitRun = false;
    /** @param {unknown[]} args */
    function respond(...args) {
      const reply = args.at(-1);
      assert.ok(typeof reply === "function");
      reply(null, omitRun ? {} : { run: { id: 142n } });
    }
    const rpc = t.mock.method(control(), "rerunRun", respond);
    /** @param {string} body */
    const submit = (body) =>
      actions.rerunRun({
        params: { id: "142" },
        request: new Request("http://localhost/runs/142?/rerunRun", {
          method: "POST",
          body: new URLSearchParams(body),
        }),
      });
    for (const body of ["", "mode=invalid", "mode=all&mode=failed_only"]) {
      assert.equal((await submit(body)).status, 400);
    }
    assert.equal(rpc.mock.callCount(), 0);
    assert.equal((await submit("mode=failed_only")).rerunMode, "failed_only");
    assert.equal((await submit("mode=all")).rerunMode, "all");
    assert.deepEqual(rpc.mock.calls[0].arguments[0], {
      runId: 142n,
      mode: RerunRunMode.FAILED_ONLY,
    });
    assert.deepEqual(rpc.mock.calls[1].arguments[0], { runId: 142n, mode: RerunRunMode.ALL });
    t.mock.method(console, "error", () => {});
    omitRun = true;
    assert.equal((await submit("mode=all")).status, 502);
  });

  it("starts a held run through TriggerRun and refuses a run that is no longer held", async (t) => {
    const { actions } = await vite.ssrLoadModule("/src/routes/runs/[id]/+page.server.ts");
    const { control } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { RunState } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");
    const run = {
      id: 142n,
      projectId: 7n,
      refName: "refs/heads/topic",
      headSha: "a".repeat(40),
      state: RunState.HELD,
    };
    let startedRunId = 142n;
    const respond =
      (/** @type {() => unknown} */ body) =>
      (/** @type {unknown[]} */ ...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        reply(null, body());
      };
    t.mock.method(
      control(),
      "getRun",
      respond(() => ({ run, jobs: [] })),
    );
    t.mock.method(
      control(),
      "listProjects",
      respond(() => ({ projects: [{ id: 7n, defaultLabels: ["nix"] }] })),
    );
    const trigger = t.mock.method(
      control(),
      "triggerRun",
      respond(() => ({ run: { ...run, id: startedRunId } })),
    );
    const release = () => actions.release({ params: { id: "142" } });
    assert.deepEqual(await release(), { released: true });
    const request = trigger.mock.calls[0].arguments[0];
    assert.equal(request.headSha, run.headSha);
    assert.deepEqual(request.trigger, { oneofKind: "manual", manual: { inputs: {} } });
    assert.deepEqual(request.jobs[0].requiredLabels, ["nix"]);
    assert.equal(request.jobs[0].kind.kind.oneofKind, "nixEval");
    startedRunId = 143n;
    await assert.rejects(release(), { status: 303, location: "/runs/143" });
    run.state = RunState.PENDING;
    assert.equal((await release()).status, 409);
    assert.equal(trigger.mock.callCount(), 2);
  });

  it("validates includeDownstream on job rerun and forwards exact scope to RerunJob", async (t) => {
    const { actions } = await vite.ssrLoadModule("/src/routes/runs/[id]/+page.server.ts");
    const { control } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { JobKind, JobState, RunPriority, RunState, RunTriggerEvent } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/types.ts",
    );
    const protoRun = {
      id: 142n,
      projectId: 7n,
      triggerEvent: RunTriggerEvent.PUSH,
      priority: RunPriority.NORMAL,
      refName: "refs/heads/main",
      headSha: "a".repeat(40),
      actor: "lorenzolfm",
      state: RunState.RUNNING,
      failureCause: 0,
    };
    const protoJob = {
      id: 10n,
      runId: 142n,
      name: "build-worker",
      kind: JobKind.STEP,
      state: JobState.QUEUED,
      failureCause: 0,
      attempt: 1,
      maxAttempts: 2,
      dependsOn: [],
    };
    /** @param {unknown[]} args */
    function respondGetRun(...args) {
      const reply = args.at(-1);
      assert.ok(typeof reply === "function");
      reply(null, { run: protoRun, jobs: [protoJob] });
    }
    /** @param {unknown[]} args */
    function respondRerunJob(...args) {
      const reply = args.at(-1);
      assert.ok(typeof reply === "function");
      reply(null, { run: protoRun, job: protoJob, requeuedDependents: [] });
    }
    t.mock.method(control(), "getRun", respondGetRun);
    const rpc = t.mock.method(control(), "rerunJob", respondRerunJob);
    /** @param {string} body */
    const submit = (body) =>
      actions.rerun({
        params: { id: "142" },
        request: new Request("http://localhost/runs/142?/rerun", {
          method: "POST",
          body: new URLSearchParams(body),
        }),
      });
    for (const body of [
      "jobId=10",
      "jobId=10&includeDownstream=yes",
      "jobId=10&includeDownstream=true&includeDownstream=false",
    ]) {
      assert.equal((await submit(body)).status, 400);
    }
    assert.equal(rpc.mock.callCount(), 0);
    assert.equal((await submit("jobId=10&includeDownstream=false")).includeDownstream, false);
    assert.equal((await submit("jobId=10&includeDownstream=true")).includeDownstream, true);
    assert.deepEqual(rpc.mock.calls[0].arguments[0], { jobId: 10n, includeDownstream: false });
    assert.deepEqual(rpc.mock.calls[1].arguments[0], { jobId: 10n, includeDownstream: true });
  });

  it("renders Rerun failed jobs and Rerun all jobs for cancelled runs", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #142",
          run: { ...baseRun, state: "cancelled", cancelReason: "user_requested" },
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: {},
          jobs: [],
        },
        form: null,
      },
    });
    assert.match(body, /Rerun failed jobs/);
    assert.match(body, /Rerun all jobs/);
    assert.doesNotMatch(body, /Cancel run/);
  });

  it("names the CI schedule that started a run", () => {
    /** @param {import("../src/lib/runs.ts").RunView["ciSchedule"]} ciSchedule */
    const summary = (ciSchedule) => {
      const { body } = render(runDetailPage, {
        props: {
          data: {
            pageTitle: "Run #142",
            run: { ...baseRun, trigger: "schedule", ciSchedule },
            project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
            workerNames: {},
            jobs: [],
          },
          form: null,
        },
      });
      return body
        .replaceAll(/<!--.*?-->/g, "")
        .replaceAll(/<[^>]*>/g, "")
        .replaceAll(/\s+/g, " ");
    };
    const cronExpression = "0 6 * * 1";
    assert.match(
      summary({ name: "weekly-checks", cronExpression }),
      /schedule weekly-checks by lorenzolfm/i,
    );
    assert.match(summary({ name: null, cronExpression }), /schedule 0 6 \* \* 1 by lorenzolfm/i);
    assert.match(summary(null), /schedule by lorenzolfm/i);
  });

  it("renders only Rerun all jobs for succeeded runs", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #142",
          run: { ...baseRun, state: "succeeded" },
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: {},
          jobs: [],
        },
        form: null,
      },
    });
    assert.doesNotMatch(body, /Rerun failed jobs/);
    assert.match(body, /Rerun all jobs/);
    assert.doesNotMatch(body, /Cancel run/);
  });

  it("hides run-level rerun buttons while a run is active", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #142",
          run: { ...baseRun, state: "running", finishedAt: null },
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: {},
          jobs: [],
        },
        form: null,
      },
    });
    assert.doesNotMatch(body, /Rerun failed jobs/);
    assert.doesNotMatch(body, /Rerun all jobs/);
    assert.match(body, /Cancel run/);
  });

  it("renders a direct replacement link for superseded runs with supersededByRunId", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #4821",
          run: {
            ...baseRun,
            id: "4821",
            state: "cancelled",
            cancelReason: "superseded",
            supersededByRunId: "4824",
          },
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: {},
          jobs: [],
        },
        form: null,
      },
    });
    assert.match(
      body,
      /<a[^>]*href="\/runs\/4824"[^>]*>[\s\S]*?Superseded by #4824 →[\s\S]*?<\/a>/,
    );
  });

  it("falls back to a filtered /runs link when a superseded run has no replacement id", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #4821",
          run: {
            ...baseRun,
            id: "4821",
            projectId: "7",
            refName: "refs/heads/main",
            state: "cancelled",
            cancelReason: "superseded",
            supersededByRunId: null,
          },
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: {},
          jobs: [],
        },
        form: null,
      },
    });
    assert.match(
      body,
      new RegExp(
        '<a[^>]*href="/runs\\?project=7&amp;branch=main"[^>]*>[\\s\\S]*?' +
          "View newer runs on main →[\\s\\S]*?</a>",
      ),
    );
  });

  it("maps optional supersededByRunId in server runView", async () => {
    const { runView } = await vite.ssrLoadModule("/src/lib/server/ci.ts");
    const { RunCancelReason, RunPriority, RunState, RunTriggerEvent } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/types.ts",
    );
    const baseProto = {
      id: 4821n,
      projectId: 7n,
      triggerEvent: RunTriggerEvent.PUSH,
      refName: "refs/heads/main",
      headSha: "a".repeat(40),
      actor: "lorenzolfm",
      state: RunState.CANCELLED,
      failureCause: 0,
      cancelReason: RunCancelReason.SUPERSEDED,
      version: 1n,
      priority: RunPriority.NORMAL,
    };
    assert.equal(runView({ ...baseProto, supersededByRunId: 4824n }).supersededByRunId, "4824");
    assert.equal(runView(baseProto).supersededByRunId, null);
  });

  it("renders a refused batch job summary directly on the run page without opening logs", () => {
    const refusal =
      "mutation target `garimpo-mutants` batch Job was refused by the cluster " +
      "(HTTP 422 Invalid): memory limit 8Gi exceeds batch-jobs limit 4Gi";
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #517",
          run: {
            ...baseRun,
            id: "517",
            state: "failed",
            triggerEvent: "schedule",
          },
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: { 1: "builder-1" },
          jobs: [
            {
              id: "901",
              name: "mutation:garimpo-mutants",
              kind: "mutation",
              state: "failed",
              attempt: 1,
              maxAttempts: 1,
              workerId: "1",
              exitCode: null,
              summary: refusal,
              leaseExpiresAt: null,
              createdAt: "2026-12-21T03:00:00.000Z",
              updatedAt: "2026-12-21T03:00:05.000Z",
              startedAt: "2026-12-21T03:00:01.000Z",
              finishedAt: "2026-12-21T03:00:05.000Z",
              dependsOn: [],
            },
          ],
        },
        form: null,
      },
    });
    assert.match(body, /1 failing job/);
    assert.match(body, /mutation:garimpo-mutants/);
    assert.match(body, /memory limit 8Gi exceeds batch-jobs limit 4Gi/);
  });

  it("formats retry countdowns, waiting banner titles, and job placeholders", () => {
    const now = new Date("2026-12-21T03:00:00.000Z");
    assert.equal(runsLib.formatRetryCountdown("2026-12-21T03:00:42.000Z", now), "00:42");
    assert.equal(runsLib.formatRetryCountdown("2026-12-21T03:05:00.000Z", now), "05:00");
    assert.equal(runsLib.formatRetryCountdown("2026-12-21T02:59:59.000Z", now), null);
    assert.equal(runsLib.formatRetryCountdown(null, now), null);

    const retryJob = {
      id: "1",
      name: "cargo-test",
      kind: "step",
      state: "queued",
      attempt: 2,
      maxAttempts: 3,
      workerId: null,
      retryAt: "2026-12-21T03:00:42.000Z",
      lostOnWorkers: ["builder-02"],
      lostLeaseTerminal: false,
      exitCode: null,
      summary: null,
      leaseExpiresAt: null,
      createdAt: "2026-12-21T02:59:00.000Z",
      updatedAt: "2026-12-21T03:00:00.000Z",
      startedAt: null,
      finishedAt: null,
      dependsOn: [],
    };
    const lostLeaseJob = {
      ...retryJob,
      id: "2",
      name: "integration-db",
      retryAt: null,
      lostOnWorkers: ["builder-02"],
    };
    const gatedJob = {
      ...retryJob,
      id: "3",
      name: "nix-build",
      retryAt: null,
      lostOnWorkers: [],
      waitReason: "waiting for builder-1: disk low",
    };

    assert.equal(
      runsLib.waitBannerTitle([retryJob, lostLeaseJob], now),
      "2 queued jobs waiting on recovery",
    );
    assert.equal(
      runsLib.waitBannerTitle([retryJob, gatedJob], now),
      "2 queued jobs waiting on recovery or workers",
    );
    assert.equal(
      runsLib.waitBannerTitle([gatedJob], now),
      "Job nix-build is waiting for a gated worker",
    );
    assert.equal(runsLib.waitBannerTitle([retryJob], now), "Job cargo-test is waiting on recovery");
    assert.equal(
      runsLib.waitBannerTitle([{ ...retryJob, lostOnWorkers: [] }], now),
      "Job cargo-test is waiting on retry backoff",
    );
    assert.equal(
      runsLib.jobPlaceholderText(retryJob, now),
      "Waiting for retry backoff — eligible for lease in 00:42 (attempt 3 of 3). " +
        "Previous lease lost on builder-02; preferring online fallback workers.",
    );
    assert.equal(
      runsLib.jobPlaceholderText(lostLeaseJob, now),
      "Waiting for worker after lost lease on builder-02 (requeued 1 of 2); " +
        "preferring online fallback workers.",
    );
  });

  it("shows the most specific wait reason and never a stale countdown", () => {
    const now = new Date("2026-12-21T03:00:00.000Z");
    const job = {
      id: "1",
      name: "cargo-test",
      kind: "step",
      state: "queued",
      attempt: 1,
      maxAttempts: 3,
      workerId: null,
      exitCode: null,
      summary: null,
      leaseExpiresAt: null,
      createdAt: null,
      updatedAt: null,
      startedAt: null,
      finishedAt: null,
      dependsOn: [],
    };
    const lost = { ...job, lostOnWorkers: ["builder-02"] };
    const serverLost = "lost lease on builder-02 — requeued 1/2, preferring fallback worker";
    const refused = "builder-02 does not accept this commit: a bot pushed it";
    const backoff = {
      ...job,
      retryAt: "2026-12-21T03:00:42.000Z",
      waitReason: "retry backoff — next attempt in 42s",
    };
    const later = new Date("2026-12-21T03:00:42.000Z");

    assert.deepEqual(runsLib.jobWait(backoff, now), { kind: "backoff", countdown: "00:42" });
    assert.equal(runsLib.jobWait(backoff, later), null);
    assert.deepEqual(runsLib.queuedWaitJobs([backoff], later), []);
    assert.equal(runsLib.jobPlaceholderText(backoff, later), "Waiting for a worker…");
    assert.deepEqual(runsLib.jobWait({ ...lost, waitReason: serverLost }, now), {
      kind: "lost_lease",
    });
    assert.deepEqual(runsLib.jobWait({ ...lost, waitReason: refused }, now), {
      kind: "worker",
      reason: refused,
    });
    assert.equal(runsLib.jobWait({ ...lost, waitsForDeployWorker: true }, now), null);
    assert.equal(runsLib.jobWait({ ...lost, state: "running" }, now), null);
    assert.equal(runsLib.jobWait(job, now), null);

    const refusedJob = { ...lost, name: "lint", waitReason: refused };
    assert.equal(runsLib.hasCodeRuleWaitReason([refusedJob]), true);
    assert.deepEqual(runsLib.groupWaitReasons([backoff, lost, refusedJob], now), [
      {
        reason: "retry backoff — next attempt in 00:42 (attempt 2/3)",
        names: ["cargo-test"],
      },
      { reason: serverLost, names: ["cargo-test"] },
      { reason: refused, names: ["lint"] },
    ]);

    const names = ["builder-01", "builder-02", "builder-03"];
    const ended = { ...job, state: "worker_lost", lostOnWorkers: names, lostLeaseTerminal: true };
    assert.equal(runsLib.lostLeaseRequeues(ended), runsLib.LOST_LEASE_REQUEUES_MAX);
    assert.equal(runsLib.lostLeaseRequeues({ ...ended, lostOnWorkers: [] }), 0);
    assert.equal(runsLib.lostLeaseRequeues(lost), 1);
  });

  it("maps retryAt, lostOnWorkers, and lostLeaseTerminal in server jobView", async () => {
    const { jobView } = await vite.ssrLoadModule("/src/lib/server/ci.ts");
    const { FailureCause, JobKind, JobState, WorkerArch } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/types.ts",
    );
    const mapped = jobView({
      id: 42n,
      runId: 1482n,
      name: "cargo-test",
      kind: JobKind.STEP,
      dependsOn: [],
      requiredArch: WorkerArch.X86_64,
      requiredLabels: [],
      specJson: "{}",
      state: JobState.QUEUED,
      attempt: 2,
      maxAttempts: 3,
      leaseId: 5n,
      networkFailure: false,
      failureCause: FailureCause.UNSPECIFIED,
      retryAt: { seconds: 1700000060n, nanos: 0 },
      lostOnWorkers: ["builder-02"],
      lostLeaseTerminal: false,
    });
    assert.equal(mapped.retryAt, "2023-11-14T22:14:20.000Z");
    assert.deepEqual(mapped.lostOnWorkers, ["builder-02"]);
    assert.equal(mapped.lostLeaseTerminal, false);
  });

  it("renders retry countdown, lost-lease strip, and generalized banner on /runs/[id]", () => {
    const futureRetry = new Date(Date.now() + 45_000).toISOString();
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #1482",
          run: {
            ...baseRun,
            id: "1482",
            state: "running",
          },
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: { 2: "builder-02" },
          initialJobId: "101",
          jobs: [
            {
              id: "101",
              name: "cargo-test",
              kind: "step",
              state: "queued",
              attempt: 2,
              maxAttempts: 3,
              workerId: null,
              retryAt: futureRetry,
              lostOnWorkers: ["builder-02"],
              lostLeaseTerminal: false,
              exitCode: null,
              summary: null,
              leaseExpiresAt: null,
              createdAt: "2026-12-21T03:00:00.000Z",
              updatedAt: "2026-12-21T03:00:10.000Z",
              startedAt: null,
              finishedAt: null,
              dependsOn: [],
            },
            {
              id: "102",
              name: "integration-db",
              kind: "step",
              state: "queued",
              attempt: 1,
              maxAttempts: 3,
              workerId: null,
              retryAt: null,
              lostOnWorkers: ["builder-02"],
              lostLeaseTerminal: false,
              exitCode: null,
              summary: null,
              leaseExpiresAt: null,
              createdAt: "2026-12-21T03:00:00.000Z",
              updatedAt: "2026-12-21T03:00:10.000Z",
              startedAt: null,
              finishedAt: null,
              dependsOn: [],
            },
          ],
        },
        form: null,
      },
    });
    assert.match(body, /2 queued jobs waiting on recovery/);
    assert.match(body, /retry backoff/);
    assert.match(body, /Next retry:/);
    assert.match(body, /Prior lost leases:/);
    assert.match(body, /builder-02\s+\(requeued 1\/2\)/);
    assert.match(body, /<ul aria-live="off"/);
    assert.doesNotMatch(body, /schedule 1m/);
    assert.match(body, /fallback workers preferred/);
    assert.match(body, /Waiting for retry backoff — eligible for lease in 00:4/);
  });

  it("counts requeues, not losses, for a job that a lost lease ended", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #1483",
          run: { ...baseRun, id: "1483", state: "failed" },
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: { 2: "builder-02" },
          initialJobId: "103",
          jobs: [
            {
              id: "103",
              name: "cargo-test",
              kind: "step",
              state: "worker_lost",
              attempt: 3,
              maxAttempts: 5,
              workerId: "2",
              retryAt: null,
              lostOnWorkers: ["builder-01", "desktop", "builder-02"],
              lostLeaseTerminal: true,
              exitCode: null,
              summary: "Lost its worker lease 3 times.",
              leaseExpiresAt: null,
              createdAt: "2026-12-21T03:00:00.000Z",
              updatedAt: "2026-12-21T03:10:00.000Z",
              startedAt: "2026-12-21T03:05:00.000Z",
              finishedAt: "2026-12-21T03:10:00.000Z",
              dependsOn: [],
            },
          ],
        },
        form: null,
      },
    });
    assert.match(body, /builder-01, desktop, builder-02\s+\(requeued 2\/2\)/);
    assert.doesNotMatch(body, /3\/2/);
    assert.match(body, /ended by a lost lease/);
    assert.doesNotMatch(body, /limit reached/);
    assert.doesNotMatch(body, /fallback workers preferred/);
  });
});
