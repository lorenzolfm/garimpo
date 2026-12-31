import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/run-job-selection")} */
let jobSelection;
/** @type {typeof import("../src/lib/runs")} */
let runsLib;
/** @type {import("svelte").Component<any>} */
let runDetailPage;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  jobSelection = /** @type {typeof import("../src/lib/run-job-selection")} */ (
    await vite.ssrLoadModule("/src/lib/run-job-selection.ts")
  );
  runsLib = /** @type {typeof import("../src/lib/runs")} */ (
    await vite.ssrLoadModule("/src/lib/runs.ts")
  );
  runDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
});

after(async () => {
  if (vite !== undefined) {
    await vite.close();
  }
});

/**
 * @param {Partial<import("../src/lib/runs").JobView> & {
 *   id: string;
 *   name: string;
 *   state: string;
 * }} overrides
 * @returns {import("../src/lib/runs").JobView}
 */
function makeJob(overrides) {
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

const sampleRun = {
  id: "240",
  projectId: "1",
  trigger: "pull_request",
  priority: "normal",
  priorityReason: "human_sender",
  refName: "refs/heads/feat/master-detail",
  headSha: "a1b2c3d4e5f67890abcdef1234567890abcdef12",
  actor: "lorenzolfm",
  state: "failed",
  cancelReason: null,
  createdAt: "2026-12-16T10:00:00.000Z",
  startedAt: "2026-12-16T10:00:02.000Z",
  finishedAt: "2026-12-16T10:05:10.000Z",
};

describe("run-job-selection helpers", () => {
  it("classifies error states, incomplete, and active running states accurately", () => {
    for (const state of ["failed", "crashed", "timed_out", "worker_lost", "incomplete"]) {
      assert.equal(jobSelection.isFailingJobState(state), true, `${state} should be failing`);
    }
    for (const state of [
      "succeeded",
      "running",
      "leased",
      "stopping",
      "queued",
      "cancelled",
      "preempted",
    ]) {
      assert.equal(jobSelection.isFailingJobState(state), false, `${state} should not be failing`);
    }
    for (const state of ["running", "leased", "stopping"]) {
      assert.equal(jobSelection.isRunningJobState(state), true, `${state} should be active`);
    }
    for (const state of ["queued", "succeeded", "failed", "cancelled", "preempted"]) {
      assert.equal(jobSelection.isRunningJobState(state), false, `${state} should not be active`);
    }
  });

  it("parses query parameter and legacy #job-<id> hashes and rejects malformed inputs", () => {
    assert.equal(jobSelection.parseJobQueryParam("?job=502"), "502");
    assert.equal(jobSelection.parseJobQueryParam("?foo=1&job=job-9"), "job-9");
    assert.equal(jobSelection.parseJobQueryParam("?job=   "), null);
    assert.equal(jobSelection.parseJobQueryParam(`?job=${"a".repeat(257)}`), null);
    assert.equal(jobSelection.parseJobQueryParam(""), null);

    assert.equal(jobSelection.parseJobHash("#job-502"), "502");
    assert.equal(jobSelection.parseJobHash("#job-abc%201"), "abc 1");
    assert.equal(jobSelection.parseJobHash("#job-%E0%A4%A"), null);
    assert.equal(jobSelection.parseJobHash("#job-"), null);
    assert.equal(jobSelection.parseJobHash("#main-content"), null);
    assert.equal(jobSelection.parseJobHash("#other-502"), null);
    assert.equal(jobSelection.parseJobHash(""), null);
  });

  it("selects initial job with deterministic priority", () => {
    const jobs = [
      makeJob({ id: "1", name: "fmt", state: "succeeded" }),
      makeJob({ id: "2", name: "clippy", state: "running" }),
      makeJob({ id: "3", name: "test-unit", state: "failed" }),
      makeJob({ id: "4", name: "fuzz-smoke", state: "incomplete" }),
    ];

    assert.equal(jobSelection.selectInitialJobId(jobs, "1", "2"), "1");
    assert.equal(jobSelection.selectInitialJobId(jobs, null, "2"), "2");
    assert.equal(jobSelection.selectInitialJobId(jobs, "missing", "4"), "4");
    assert.equal(jobSelection.selectInitialJobId(jobs, "missing", "also-missing"), "3");
    assert.equal(jobSelection.selectInitialJobId(jobs, null, null), "3");

    const runningOnly = [
      makeJob({ id: "1", name: "fmt", state: "succeeded" }),
      makeJob({ id: "2", name: "clippy", state: "leased" }),
      makeJob({ id: "3", name: "test", state: "queued" }),
    ];
    assert.equal(jobSelection.selectInitialJobId(runningOnly, null, null), "2");

    const stoppingOnly = [
      makeJob({ id: "1", name: "fmt", state: "succeeded" }),
      makeJob({ id: "2", name: "fuzz", state: "stopping" }),
      makeJob({ id: "3", name: "test", state: "queued" }),
    ];
    assert.equal(jobSelection.selectInitialJobId(stoppingOnly, null, null), "2");

    const allPassing = [
      makeJob({ id: "10", name: "fmt", state: "succeeded" }),
      makeJob({ id: "11", name: "clippy", state: "succeeded" }),
    ];
    assert.equal(jobSelection.selectInitialJobId(allPassing, null, null), "10");
    assert.equal(jobSelection.selectInitialJobId([], "10", "10"), null);
    assert.throws(
      () =>
        jobSelection.selectInitialJobId([makeJob({ id: "", name: "bad", state: "failed" })], null),
      /invalid jobId/,
    );
  });

  it("couples selected job and zero-based index without a sentinel", () => {
    const jobs = [
      makeJob({ id: "10", name: "fmt", state: "succeeded" }),
      makeJob({ id: "20", name: "test", state: "failed" }),
    ];
    assert.deepEqual(jobSelection.resolveSelectedJob(jobs, "20"), { job: jobs[1], index: 1 });
    assert.equal(jobSelection.resolveSelectedJob(jobs, "999"), null);
    assert.equal(jobSelection.resolveSelectedJob(jobs, null), null);
    assert.equal(jobSelection.resolveSelectedJob([], "10"), null);
  });

  it("filters jobs and reconciles active selection when toggling Failed filter", () => {
    const jobs = [
      makeJob({ id: "1", name: "fmt", state: "succeeded" }),
      makeJob({ id: "2", name: "clippy", state: "failed" }),
      makeJob({ id: "3", name: "fuzz", state: "timed_out" }),
    ];

    assert.deepEqual(
      jobSelection.filterJobs(jobs, "all").map((job) => job.id),
      ["1", "2", "3"],
    );
    assert.deepEqual(
      jobSelection.filterJobs(jobs, "failed").map((job) => job.id),
      ["2", "3"],
    );
    assert.equal(jobSelection.reconcileSelectedJobId(jobs, "1", "failed"), "2");
    assert.equal(jobSelection.reconcileSelectedJobId(jobs, "3", "failed"), "3");
    assert.equal(jobSelection.reconcileSelectedJobId(jobs, "1", "all"), "1");

    const passingOnly = [makeJob({ id: "1", name: "fmt", state: "succeeded" })];
    assert.equal(jobSelection.reconcileSelectedJobId(passingOnly, "1", "failed"), "1");
    assert.equal(jobSelection.reconcileSelectedJobId([], null, "failed"), null);
    assert.throws(
      () => jobSelection.filterJobs(jobs, /** @type {any} */ ("invalid")),
      /unexpected JobListFilter/,
    );
    assert.throws(
      () => jobSelection.reconcileSelectedJobId([], null, /** @type {any} */ ("invalid")),
      /unexpected JobListFilter/,
    );
  });

  it("filters jobs with tokenized search and reconciles selection", () => {
    const jobs = [
      makeJob({ id: "1", name: "test/x86_64-linux/dev", state: "failed" }),
      makeJob({ id: "2", name: "test/aarch64-darwin/dev", state: "succeeded" }),
      makeJob({ id: "3", name: "build/aarch64-darwin/release", state: "failed" }),
      makeJob({ id: "4", name: "lint", state: "succeeded" }),
    ];

    assert.deepEqual(jobSelection.tokenizeJobQuery("  AARCH64   Dev "), ["aarch64", "dev"]);
    assert.deepEqual(jobSelection.tokenizeJobQuery("   "), []);
    assert.equal(jobSelection.matchesJobQuery(jobs[0], "TEST dev"), true);
    assert.equal(jobSelection.matchesJobQuery(jobs[2], "TEST dev"), false);
    assert.equal(jobSelection.matchesJobQuery(jobs[3], "   "), true);

    assert.deepEqual(
      jobSelection.filterJobs(jobs, "all", "aarch64-darwin").map((job) => job.id),
      ["2", "3"],
    );
    assert.deepEqual(
      jobSelection.filterJobs(jobs, "all", "TEST  dev").map((job) => job.id),
      ["1", "2"],
    );
    assert.deepEqual(
      jobSelection.filterJobs(jobs, "failed", "aarch64").map((job) => job.id),
      ["3"],
    );
    assert.deepEqual(jobSelection.filterJobs(jobs, "all", "nonexistent"), []);

    assert.equal(jobSelection.reconcileSelectedJobId(jobs, "1", "all", "aarch64"), "3");
    assert.equal(jobSelection.reconcileSelectedJobId(jobs, "2", "all", "aarch64"), "2");
    assert.equal(jobSelection.reconcileSelectedJobId(jobs, "1", "failed", "aarch64"), "3");
    assert.equal(jobSelection.reconcileSelectedJobId(jobs, "2", "all", "nonexistent"), "2");
  });

  it("resolves popstate and hashchange locations without clobbering on #main-content", () => {
    const jobs = [
      makeJob({ id: "1", name: "fmt", state: "succeeded" }),
      makeJob({ id: "2", name: "clippy", state: "failed" }),
    ];

    for (const hashOnly of [false, true]) {
      assert.deepEqual(jobSelection.resolvePopStateJobId(jobs, "?job=1", "#job-2-L3", hashOnly), {
        kind: "line",
        jobId: "2",
        line: 3,
      });
    }
    assert.deepEqual(jobSelection.resolvePopStateJobId(jobs, "?job=1", "#job-99-L3"), {
      kind: "select",
      jobId: "1",
    });
    assert.equal(jobSelection.resolveHashChangeJobId(jobs, "#main-content"), null);
    assert.equal(jobSelection.resolveHashChangeJobId(jobs, "#job-999"), null);
    assert.equal(jobSelection.resolveHashChangeJobId(jobs, "#job-1"), "1");

    assert.deepEqual(jobSelection.resolvePopStateJobId(jobs, "", "#main-content"), {
      kind: "keep",
    });
    assert.deepEqual(jobSelection.resolvePopStateJobId(jobs, "?job=1", "#main-content"), {
      kind: "select",
      jobId: "1",
    });
    assert.deepEqual(jobSelection.resolvePopStateJobId(jobs, "?job=missing", "#job-1"), {
      kind: "select",
      jobId: "1",
    });
    assert.deepEqual(jobSelection.resolvePopStateJobId(jobs, "", ""), {
      kind: "select",
      jobId: "2",
    });
    assert.deepEqual(jobSelection.resolvePopStateJobId([], "", ""), { kind: "none" });
  });

  it("steps within filtered jobs without escaping an empty filter", () => {
    const first = makeJob({ id: "1", name: "fmt", state: "failed" });
    const last = makeJob({ id: "2", name: "test", state: "failed" });
    const jobs = [first, last];
    assert.equal(jobSelection.stepVisibleJob([], "1", "next_job"), null);
    assert.equal(jobSelection.stepVisibleJob(jobs, null, "next_job"), first);
    assert.equal(jobSelection.stepVisibleJob(jobs, "hidden", "prev_job"), last);
    assert.equal(jobSelection.stepVisibleJob(jobs, "1", "prev_job"), last);
    assert.equal(jobSelection.stepVisibleJob(jobs, "2", "next_job"), first);
  });

  it("computes bounded keyboard navigation indices for the job list", () => {
    assert.equal(jobSelection.nextJobListIndex(0, 3, "ArrowDown"), 1);
    assert.equal(jobSelection.nextJobListIndex(2, 3, "ArrowDown"), 0);
    assert.equal(jobSelection.nextJobListIndex(0, 3, "ArrowUp"), 2);
    assert.equal(jobSelection.nextJobListIndex(1, 3, "Home"), 0);
    assert.equal(jobSelection.nextJobListIndex(0, 3, "End"), 2);
    assert.equal(jobSelection.nextJobListIndex(0, 3, "Enter"), null);

    assert.throws(() => jobSelection.nextJobListIndex(0, 0, "ArrowDown"), /positive integer/);
    assert.throws(() => jobSelection.nextJobListIndex(-1, 3, "ArrowDown"), /out of bounds/);
    assert.throws(() => jobSelection.nextJobListIndex(3, 3, "ArrowDown"), /out of bounds/);
  });

  it("builds shareable job selection URLs and strips legacy #job- hashes", () => {
    assert.equal(
      jobSelection.buildJobSelectionUrl("https://ci.example/runs/240#job-1", "3"),
      "/runs/240?job=3",
    );
    assert.equal(
      jobSelection.buildJobSelectionUrl("https://ci.example/runs/240?job=1&tab=logs", "2"),
      "/runs/240?job=2&tab=logs",
    );
    assert.equal(
      jobSelection.buildJobSelectionUrl("https://ci.example/runs/240#main-content", "2"),
      "/runs/240?job=2#main-content",
    );
    assert.throws(
      () => jobSelection.buildJobSelectionUrl("https://ci.example/runs/240", "   "),
      /jobId must be non-empty/,
    );
    assert.throws(
      () => jobSelection.buildJobSelectionUrl("javascript:alert(1)", "2"),
      /unsupported URL protocol/,
    );
    assert.throws(
      () => jobSelection.buildJobSelectionUrl("https://ci.example//evil.example/runs/240", "2"),
      /same-origin path/,
    );
  });
});

describe("run detail master-detail SSR layout", () => {
  it("shows failure summary banner, sidebar, and auto-selects first failing job", () => {
    const jobs = [
      makeJob({ id: "101", name: "fmt", state: "succeeded", exitCode: 0 }),
      makeJob({ id: "102", name: "clippy", state: "succeeded", exitCode: 0 }),
      makeJob({ id: "103", name: "test-postgres", state: "failed", exitCode: 101 }),
      makeJob({ id: "104", name: "mutants-shard-2", state: "timed_out", exitCode: 124 }),
    ];

    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #240",
          run: sampleRun,
          jobs,
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: { 7: "homelab-nix-01" },
          mcpActions: [],
          mutations: [],
          fuzzSummaries: {},
        },
        form: null,
      },
    });

    assert.match(body, /aria-label="Failing jobs summary"/);
    assert.match(body, /2 failing jobs/);
    assert.match(body, /aria-label="Run jobs"/);
    assert.match(body, /aria-label="Filter jobs"/);
    assert.match(body, /All \(4\)/);
    assert.match(body, /Failed \(2\)/);
    assert.match(body, /<h2\b[^>]*>\s*test-postgres\s*<\/h2>/);
    assert.match(body, /aria-label="log of test-postgres"/);
    assert.doesNotMatch(body, /aria-label="log of fmt"/);
    assert.doesNotMatch(body, /aria-label="log of clippy"/);
    assert.doesNotMatch(body, /aria-label="log of mutants-shard-2"/);
    assert.match(body, /id="job-103"/);
    assert.match(body, /aria-current="true"/);
    assert.match(body, /Job 3 of 4/);
  });

  it("honors initialJobId deep link over automatic failure selection", () => {
    const jobs = [
      makeJob({ id: "101", name: "fmt", state: "succeeded", exitCode: 0 }),
      makeJob({ id: "102", name: "test-unit", state: "failed", exitCode: 1 }),
    ];

    const { body } = render(runDetailPage, {
      props: {
        data: {
          initialJobId: "101",
          pageTitle: "Run #240",
          run: sampleRun,
          jobs,
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: {},
          mcpActions: [],
          mutations: [],
          fuzzSummaries: {},
        },
        form: null,
      },
    });

    assert.match(body, /aria-label="Failing jobs summary"/);
    assert.match(body, /1 failing job/);
    assert.match(body, /<h2\b[^>]*>\s*fmt\s*<\/h2>/);
    assert.match(body, /aria-label="log of fmt"/);
    assert.doesNotMatch(body, /aria-label="log of test-unit"/);
    assert.match(body, /id="job-101"/);
  });

  it("says which step waits for a deploy worker", () => {
    const page = (/** @type {import("../src/lib/runs").JobView[]} */ jobs) =>
      render(runDetailPage, {
        props: {
          data: {
            initialJobId: "302",
            pageTitle: "Run #240",
            run: { ...sampleRun, state: "running", finishedAt: null },
            jobs,
            project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
            workerNames: {},
            mcpActions: [],
            mutations: [],
            fuzzSummaries: {},
          },
          form: null,
        },
      }).body;
    const build = makeJob({ id: "301", name: "build", state: "succeeded" });
    const deploy = makeJob({ id: "302", name: "deploy", state: "queued", workerId: null });

    const waiting = page([build, { ...deploy, waitsForDeployWorker: true }]);
    assert.match(waiting, /Step deploy waits for a deploy worker\./);
    assert.match(waiting, /Waiting for a deploy worker…/);
    assert.equal(
      (waiting.match(/Waiting for a deploy worker(?=<\/span>)/g) ?? []).length,
      4,
      "expected deploy-wait badge in action bar, sidebar, mobile selector, and job header",
    );

    const replaced = page([build, { ...deploy, state: "skipped", replacedByRunId: "4824" }]);
    assert.match(replaced, /href="\/runs\/4824"/);
    assert.match(replaced, /Replaced by run #4824/);
    assert.match(replaced, /· replaced by #4824/);
    assert.equal(
      (replaced.match(/tracking-tight">Replaced<\/span>/g) ?? []).length,
      4,
      "expected Replaced badge in action bar, sidebar, mobile selector, and job header",
    );
    assert.doesNotMatch(replaced, /Skipped/);
    assert.match(replaced, /aria-label="deploy, Replaced, wait /);

    const reused = page([{ ...build, workerId: null, reusedFromRunId: "4823" }]);
    assert.match(reused, /href="\/runs\/4823"/);
    assert.match(reused, /Reused from run #4823, which passed on the same tree/);
    assert.match(reused, /· reused from #4823/);
    assert.match(reused, /tracking-tight">Reused<\/span>/);

    const queued = page([build, { ...deploy, waitsForDeployWorker: false }]);
    assert.doesNotMatch(queued, /deploy worker/);
    assert.match(queued, /Waiting for a worker…/);

    const gatedReason = "waiting for macbook: root disk at 85%, limit 85%";
    const gated = page([
      build,
      {
        ...deploy,
        name: "ios-build",
        waitReason: gatedReason,
      },
    ]);
    assert.equal(
      gated.split(gatedReason).length - 1,
      1,
      "waitReason should appear exactly once in the selected job header",
    );
    assert.match(gated, /Job ios-build is waiting for a gated worker/);
    assert.match(gated, /Waiting for gated worker/);
    assert.match(gated, /Waiting for a worker…/);

    const heldReason = "held from macbook for 4 more min after it was shed (owner active)";
    const held = page([{ ...deploy, name: "ios-build", waitReason: heldReason }]);
    assert.match(held, /Job ios-build is held from a worker/);
    assert.equal(held.split(heldReason).length - 1, 1);

    const releasedReason = "released by macbook: owner active";
    const released = page([{ ...deploy, name: "ios-build", waitReason: releasedReason }]);
    assert.match(released, /Job ios-build was released back to the queue/);
    assert.equal(released.split(releasedReason).length - 1, 1);

    const busy = "no able worker has 6.0 GiB and 2.0 cores free";
    const shared = page([
      { ...deploy, waitReason: busy },
      { ...deploy, id: "303", name: "clippy", waitReason: busy },
    ]);
    assert.match(shared, /2 queued jobs are waiting for a worker/);
    assert.match(shared, /deploy, clippy/);
    assert.equal(shared.split(busy).length - 1, 1);

    const placement = "best score: 11.2 job slots; next is desktop with 3.4 job slots";
    assert.match(page([{ ...build, placement }]), /Placement:[^]*best score: 11\.2 job slots/);

    const networkNote = /This job failed only on a network fetch/;
    assert.match(
      page([{ ...build, state: "worker_lost", networkFailure: true, failureCause: "network" }]),
      networkNote,
    );
    assert.doesNotMatch(page([{ ...build, state: "worker_lost" }]), networkNote);

    assert.doesNotMatch(page([build]), /Earlier attempts/);
    const retried = page([
      {
        ...build,
        attempt: 4,
        earlierAttempts: [
          {
            attempt: 1,
            cause: "network",
            line: "Could not resolve host: github.com",
            workerName: "desktop",
            retry: "automatic",
            retriedAt: "2026-12-16T10:00:45.000Z",
          },
          {
            attempt: 2,
            cause: "infrastructure",
            line: null,
            workerName: "ci-server",
            retry: "manual",
            retriedAt: "2026-12-16T10:03:00.000Z",
          },
          {
            attempt: 3,
            cause: "infrastructure",
            line: "The worker stopped this step before it ended.",
            workerName: "nixos",
            retry: "given_back",
            retriedAt: "2026-12-16T10:04:00.000Z",
          },
        ],
      },
    ]);
    assert.match(retried, /Earlier attempts/);
    assert.match(retried, /Attempt 1 on[^]*desktop[^]*network\.[^]*Retried automatically/);
    assert.match(retried, /Could not resolve host: github\.com/);
    assert.match(retried, /Attempt 2 on[^]*ci-server[^]*infrastructure\.[^]*Rerun by hand/);
    assert.match(retried, /Attempt 3 on[^]*nixos[^]*infrastructure\.[^]*Given back by the worker/);
    assert.match(retried, /· attempt 4/);
  });

  it("omits failure banner on all-passing runs and picks running or first job", () => {
    const jobs = [
      makeJob({ id: "201", name: "fmt", state: "succeeded", exitCode: 0 }),
      makeJob({ id: "202", name: "test-integration", state: "running", exitCode: null }),
    ];

    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #240",
          run: { ...sampleRun, state: "running", finishedAt: null },
          jobs,
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: {},
          mcpActions: [],
          mutations: [],
          fuzzSummaries: {},
        },
        form: null,
      },
    });

    assert.doesNotMatch(body, /aria-label="Failing jobs summary"/);
    assert.match(body, /<h2\b[^>]*>\s*test-integration\s*<\/h2>/);
    assert.match(body, /aria-label="log of test-integration"/);
    assert.match(body, /Failed \(0\)/);
    assert.doesNotMatch(body, /data-matrix-group=/);
    assert.match(body, /aria-label="Search jobs by name or matrix axis"/);
  });

  it("groups matrix families in sidebar and expands failing families by default", () => {
    const jobs = [
      makeJob({ id: "1", name: "test/x86_64-linux/dev", state: "failed", exitCode: 101 }),
      makeJob({ id: "2", name: "test/aarch64-darwin/dev", state: "succeeded", exitCode: 0 }),
      makeJob({ id: "3", name: "build/x86_64-linux", state: "succeeded", exitCode: 0 }),
      makeJob({ id: "4", name: "build/aarch64-darwin", state: "succeeded", exitCode: 0 }),
      makeJob({ id: "5", name: "lint", state: "succeeded", exitCode: 0 }),
    ];

    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #240",
          run: sampleRun,
          jobs,
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: {},
          mcpActions: [],
          mutations: [],
          fuzzSummaries: {},
        },
        form: null,
      },
    });

    assert.match(body, /data-matrix-group="test"/);
    assert.match(body, /data-matrix-group="build"/);
    assert.match(body, /1\/2 failed/);
    assert.match(body, /2 passed/);
    assert.match(body, /id="desktop-group-test"/);
    assert.doesNotMatch(body, /id="desktop-group-build"/);
    assert.match(body, /x86_64-linux\/dev/);
  });

  it("auto-expands the matrix family owning initialJobId deep link", () => {
    const jobs = [
      makeJob({ id: "1", name: "test/x86_64-linux/dev", state: "failed", exitCode: 101 }),
      makeJob({ id: "2", name: "test/aarch64-darwin/dev", state: "succeeded", exitCode: 0 }),
      makeJob({ id: "3", name: "build/x86_64-linux", state: "succeeded", exitCode: 0 }),
      makeJob({ id: "4", name: "build/aarch64-darwin", state: "succeeded", exitCode: 0 }),
    ];

    const { body } = render(runDetailPage, {
      props: {
        data: {
          initialJobId: "4",
          pageTitle: "Run #240",
          run: sampleRun,
          jobs,
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: {},
          mcpActions: [],
          mutations: [],
          fuzzSummaries: {},
        },
        form: null,
      },
    });

    assert.match(body, /id="desktop-group-test"/);
    assert.match(body, /id="desktop-group-build"/);
  });

  it("groups failing jobs by family in the summary banner when more than six jobs fail", () => {
    const jobs = [
      makeJob({ id: "1", name: "test/linux/dev", state: "failed", exitCode: 101 }),
      makeJob({ id: "2", name: "test/linux/release", state: "failed", exitCode: 101 }),
      makeJob({ id: "3", name: "test/darwin/dev", state: "failed", exitCode: 101 }),
      makeJob({ id: "4", name: "test/darwin/release", state: "failed", exitCode: 101 }),
      makeJob({ id: "5", name: "build/linux", state: "failed", exitCode: 1 }),
      makeJob({ id: "6", name: "build/darwin", state: "failed", exitCode: 1 }),
      makeJob({ id: "7", name: "lint", state: "failed", exitCode: 2 }),
    ];

    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #240",
          run: sampleRun,
          jobs,
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: {},
          mcpActions: [],
          mutations: [],
          fuzzSummaries: {},
        },
        form: null,
      },
    });

    assert.match(body, /7 failing jobs/);
    assert.match(body, /data-failing-groups/);
    assert.match(body, /4 failed/);
    assert.match(body, /2 failed/);
  });

  it("collapses artifacts when failing jobs exist and shows selected job artifact badge", () => {
    const jobs = [
      makeJob({ id: "301", name: "build-linux", state: "succeeded", exitCode: 0 }),
      makeJob({ id: "302", name: "test-unit", state: "failed", exitCode: 1 }),
    ];
    const stepArtifacts = [
      {
        publicId: "01950000-0000-7000-8000-000000000001",
        jobId: "302",
        jobPublicId: "01950000-0000-7000-8000-000000000302",
        jobName: "test-unit",
        attempt: 1,
        displayPath: "target/coverage/lcov.info",
        artifactName: "coverage-report",
        sizeBytes: 4096,
        createdAt: "2026-12-18T12:00:00.000Z",
      },
      {
        publicId: "01950000-0000-7000-8000-000000000002",
        jobId: "302",
        jobPublicId: "01950000-0000-7000-8000-000000000302",
        jobName: "test-unit",
        attempt: 1,
        displayPath: "target/test-results/junit.xml",
        artifactName: null,
        sizeBytes: 1024,
        createdAt: "2026-12-18T12:00:01.000Z",
      },
    ];

    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #240",
          run: sampleRun,
          jobs,
          stepArtifacts,
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: {},
          mcpActions: [],
          mutations: [],
          fuzzSummaries: {},
        },
        form: null,
      },
    });

    assert.match(body, /aria-expanded="false"[^>]*aria-controls="run-artifacts-body"/);
    assert.match(body, /id="run-artifacts-body"[^>]*hidden/);
    assert.match(body, /aria-label="Jump to 2 artifacts for test-unit"/);
    assert.match(body, /2 artifacts\s*<span aria-hidden="true">↑<\/span>/);
    assert.match(body, /aria-label="Download target\/coverage\/lcov\.info from test-unit"/);

    const noArtifactJobRender = render(runDetailPage, {
      props: {
        data: {
          initialJobId: "301",
          pageTitle: "Run #240",
          run: sampleRun,
          jobs,
          stepArtifacts,
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: {},
          mcpActions: [],
          mutations: [],
          fuzzSummaries: {},
        },
        form: null,
      },
    }).body;
    assert.doesNotMatch(noArtifactJobRender, /aria-label="Jump to .* for build-linux"/);
  });

  it("renders job measured size and expected size on the run detail page", () => {
    const sizedJobs = [
      {
        id: "401",
        name: "clippy",
        kind: "nix_build",
        state: "succeeded",
        attempt: 1,
        maxAttempts: 2,
        workerId: "7",
        exitCode: 0,
        summary: null,
        leaseExpiresAt: null,
        createdAt: "2026-12-21T12:00:00.000Z",
        updatedAt: "2026-12-21T12:00:40.000Z",
        startedAt: "2026-12-21T12:00:05.000Z",
        finishedAt: "2026-12-21T12:00:40.000Z",
        dependsOn: [],
        measuredSize: {
          peakMemoryMib: 1536,
          cpuTimeMs: "70000",
          cpuCoresMillicores: 2000,
          wallTimeMs: "35000",
        },
        expectedSize: {
          memoryMib: 2048,
          coresMillicores: 2500,
          memorySampleCount: 12,
          coresSampleCount: 12,
          memorySource: "measured",
          coresSource: "measured",
        },
      },
    ];
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #241",
          run: sampleRun,
          jobs: sizedJobs,
          stepArtifacts: [],
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: { 7: "ci-server" },
          mcpActions: [],
          mutations: [],
          fuzzSummaries: {},
        },
        form: null,
      },
    });
    assert.match(body, /1\.5 GiB peak memory, 2\.0 cores/);
    assert.match(body, /2\.0 GiB memory, 2\.5 cores/);
    assert.match(body, /aria-expanded="false"[^>]*aria-controls="selected-job-resource-details"/);
    assert.match(body, /Resource details/);
    assert.match(
      body,
      new RegExp(
        'id="selected-job-resource-details"[^>]*hidden[\\s\\S]*' +
          "1\\.5 GiB peak memory, 2\\.0 cores, 1m 10s CPU time, 35\\.0s wall time",
      ),
    );
    assert.match(body, /2\.0 GiB memory, 2\.5 cores \(90th percentile from 12 runs\)/);
    assert.doesNotMatch(body, /mem unknown|cpu unknown|cores unknown|p90 of 12/);

    const rounded = runsLib.formatJobMeasuredSize({
      peakMemoryMib: 512,
      cpuTimeMs: "119600",
      cpuCoresMillicores: 1000,
      wallTimeMs: "59960",
    });
    assert.equal(rounded, "512 MiB peak memory, 1.0 core, 2m 0s CPU time, 1m 0s wall time");

    const partial = runsLib.formatJobMeasuredSize({
      peakMemoryMib: 512,
      cpuTimeMs: null,
      cpuCoresMillicores: null,
      wallTimeMs: null,
    });
    assert.equal(partial, "512 MiB peak memory");
    assert.equal(
      runsLib.formatJobMeasuredSize({
        peakMemoryMib: null,
        cpuTimeMs: null,
        cpuCoresMillicores: null,
        wallTimeMs: null,
      }),
      null,
    );
  });

  it("surfaces network-only failure badges, counts, and callout strip", () => {
    /**
     * @param {import("../src/lib/runs").JobView[]} jobs
     * @param {string | null} [initialJobId]
     * @param {Partial<import("../src/lib/runs").RunView>} [runOverrides]
     */
    const renderRun = (jobs, initialJobId = null, runOverrides = {}) =>
      render(runDetailPage, {
        props: {
          data: {
            initialJobId,
            pageTitle: "Run #418",
            run: { ...sampleRun, ...runOverrides },
            jobs,
            stepArtifacts: [],
            project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
            workerNames: { 7: "ci-server" },
            mcpActions: [],
            mutations: [],
            fuzzSummaries: {},
          },
          form: null,
        },
      }).body;

    const mixedJobs = [
      makeJob({
        id: "1",
        name: "cargo-test",
        state: "failed",
        exitCode: 101,
        networkFailure: false,
        failureCause: "network",
        failureLine: "net/http: TLS handshake timeout",
      }),
      makeJob({
        id: "2",
        name: "docker-fetch",
        state: "worker_lost",
        exitCode: null,
        summary: "Network failure: could not fetch flake input",
        networkFailure: true,
        failureCause: null,
      }),
      makeJob({
        id: "3",
        name: "web-build",
        state: "worker_lost",
        exitCode: null,
        summary: "Network failure: binary cache returned HTTP 502",
        networkFailure: true,
        failureCause: "network",
      }),
      makeJob({ id: "4", name: "lint-fmt", state: "succeeded", exitCode: 0 }),
    ];

    const withoutCause = renderRun(mixedJobs, "2");
    assert.match(withoutCause, /3 failing jobs[\s\S]*· 2 network only/);
    assert.match(withoutCause, /Select a job to inspect its logs/);
    assert.match(withoutCause, /border-status-warning-border[\s\S]*>network<\/span>/);
    assert.match(withoutCause, /tracking-tight">network fetch<\/span>/);
    assert.match(withoutCause, /data-network-failure-callout/);
    assert.match(
      withoutCause,
      /Network-only failure:[\s\S]*This job failed only on a network fetch\./,
    );
    assert.doesNotMatch(withoutCause, /data-failure-cause=/);

    const withCause = renderRun(mixedJobs, "3");
    assert.match(withCause, /tracking-tight">network fetch<\/span>/);
    assert.match(withCause, /data-network-failure-callout/);
    assert.match(withCause, /data-failure-cause="network"/);
    assert.match(withCause, /A download or a request to another service failed\./);
    assert.equal(
      withCause.split("This job failed only on a network fetch.").length - 1,
      1,
      "network-only failure sentence should not be duplicated when failureCause is set",
    );

    const failedBuildNetworkCause = renderRun(mixedJobs, "1");
    assert.doesNotMatch(failedBuildNetworkCause, /tracking-tight">network fetch<\/span>/);
    assert.doesNotMatch(failedBuildNetworkCause, /data-network-failure-callout/);
    assert.match(failedBuildNetworkCause, /data-failure-cause="network"/);
    assert.match(failedBuildNetworkCause, /net\/http: TLS handshake timeout/);

    const allNetworkJobs = [
      makeJob({
        id: "1",
        name: "docker-fetch",
        state: "worker_lost",
        exitCode: null,
        summary: "Network failure: git fetch timed out",
        networkFailure: true,
        failureCause: "network",
      }),
      makeJob({
        id: "2",
        name: "web-build",
        state: "worker_lost",
        exitCode: null,
        summary: "Network failure: binary cache returned HTTP 503",
        networkFailure: true,
        failureCause: "network",
      }),
    ];
    const allNetworkBody = renderRun(allNetworkJobs, "1");
    assert.match(allNetworkBody, /2 failing jobs[\s\S]*· 2 network only/);
    assert.match(
      allNetworkBody,
      /All failing jobs hit transient network fetches — safe to rerun failed jobs/,
    );

    const singleNetworkBody = renderRun([allNetworkJobs[0]], "1");
    assert.match(singleNetworkBody, /1 failing job[\s\S]*· 1 network only/);
    assert.match(
      singleNetworkBody,
      /This failing job hit a transient network fetch — safe to rerun failed jobs/,
    );

    const activeRunBody = renderRun(
      [allNetworkJobs[0], makeJob({ id: "3", name: "cargo-test", state: "running" })],
      "1",
      { state: "running", finishedAt: null },
    );
    assert.match(activeRunBody, /This failing job hit a transient network fetch/);
    assert.doesNotMatch(activeRunBody, /safe to rerun failed jobs/);

    const nonFailingAndLostLeaseBody = renderRun(
      [
        makeJob({
          id: "20",
          name: "lease-lost",
          state: "worker_lost",
          exitCode: null,
          lostLeaseTerminal: true,
          networkFailure: true,
        }),
        makeJob({
          id: "21",
          name: "already-green",
          state: "succeeded",
          exitCode: 0,
          networkFailure: true,
        }),
      ],
      "20",
    );
    assert.doesNotMatch(nonFailingAndLostLeaseBody, /network only/);
    assert.doesNotMatch(nonFailingAndLostLeaseBody, /tracking-tight">network fetch<\/span>/);
    assert.doesNotMatch(nonFailingAndLostLeaseBody, /data-network-failure-callout/);
    assert.doesNotMatch(nonFailingAndLostLeaseBody, />network<\/span>/);

    const groupedNetworkJobs = [
      makeJob({ id: "11", name: "test/linux-a", state: "worker_lost", networkFailure: true }),
      makeJob({ id: "12", name: "test/linux-b", state: "failed", networkFailure: false }),
      makeJob({ id: "13", name: "test/darwin-a", state: "worker_lost", networkFailure: true }),
      makeJob({ id: "14", name: "build/linux-a", state: "failed", networkFailure: false }),
      makeJob({ id: "15", name: "build/linux-b", state: "worker_lost", networkFailure: true }),
      makeJob({ id: "16", name: "build/darwin-a", state: "failed", networkFailure: false }),
      makeJob({ id: "17", name: "docker-fetch", state: "worker_lost", networkFailure: true }),
    ];
    const groupedBody = renderRun(groupedNetworkJobs, "11");
    assert.match(groupedBody, /data-failing-groups/);
    assert.match(groupedBody, /7 failing jobs[\s\S]*· 4 network only/);
    const summarySection = groupedBody.match(
      /<section[^>]*aria-label="Failing jobs summary"[\s\S]*?<\/section>/,
    );
    assert.ok(summarySection !== null, "expected failing jobs summary section");
    assert.equal(
      (summarySection[0].match(/>network<\/span>/g) ?? []).length,
      4,
      "each network-failing job in grouped and ungrouped summary chips should show network badge",
    );
  });
});
