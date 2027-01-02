import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";
import { CargoLog } from "../src/lib/cargo-log.ts";
import { resolveHorizontalLogNav, resolveRovingNavKey } from "../src/lib/log-keyboard-nav.ts";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/runs")} */
let runs;
/** @type {typeof import("../src/lib/run-log")} */
let runLog;
/** @type {import("svelte").Component<any>} */
let runDetailPage;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  runs = /** @type {typeof import("../src/lib/runs")} */ (
    await vite.ssrLoadModule("/src/lib/runs.ts")
  );
  runLog = /** @type {typeof import("../src/lib/run-log")} */ (
    await vite.ssrLoadModule("/src/lib/run-log.ts")
  );
  runDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
});

after(async () => {
  if (vite !== undefined) {
    await vite.close();
  }
});

const baseRun = {
  id: "42",
  projectId: "1",
  trigger: "push",
  refName: "refs/heads/main",
  headSha: "a1b2c3d4e5f67890abcdef1234567890abcdef12",
  actor: "lorenzo",
  state: "running",
  cancelReason: null,
  createdAt: "2026-12-13T19:05:00.000Z",
  startedAt: "2026-12-13T19:05:02.000Z",
  finishedAt: null,
};

const baseJob = {
  id: "101",
  name: "build-and-test",
  kind: "ci",
  state: "running",
  attempt: 1,
  maxAttempts: 3,
  workerId: "worker-01",
  exitCode: null,
  summary: null,
  leaseExpiresAt: null,
  startedAt: "2026-12-13T19:05:04.000Z",
  finishedAt: null,
};

describe("stream badges", () => {
  it("returns typed badges and labels for stderr and system and null for stdout", () => {
    assert.deepEqual(runs.streamBadge("stderr"), { stream: "stderr", label: "[stderr]" });
    assert.deepEqual(runs.streamBadge("system"), { stream: "system", label: "[system]" });
    assert.equal(runs.streamBadge("stdout"), null);

    assert.throws(
      () => runs.streamBadge(/** @type {any} */ ("unknown")),
      /unexpected LogStreamName/,
    );
  });

  it("styles badged streams with non-wrapping badges and rejects non-badged streams", () => {
    const stderrClass = runs.streamBadgeClass("stderr");
    const systemClass = runs.streamBadgeClass("system");

    assert.match(stderrClass, /\bwhitespace-nowrap\b/);
    assert.match(stderrClass, /\bborder-status-neutral-border\b/);
    assert.match(stderrClass, /\bbg-status-neutral-bg\b/);
    assert.match(stderrClass, /\btext-status-neutral-text\b/);
    assert.match(systemClass, /\bwhitespace-nowrap\b/);
    assert.match(systemClass, /\bborder-status-warning-border\b/);
    assert.match(systemClass, /\bbg-status-warning-bg\b/);
    assert.match(systemClass, /\btext-status-warning-text\b/);

    assert.throws(
      () => runs.streamBadgeClass(/** @type {any} */ ("stdout")),
      /unexpected LogStreamName/,
    );
    assert.throws(
      () => runs.streamBadgeClass(/** @type {any} */ ("toString")),
      /unexpected LogStreamName/,
    );
  });

  it("suppresses repeated badges across bounded same-stream segments", () => {
    /** @type {import("../src/lib/run-log").LogSegment[]} */
    const segments = [];
    runLog.appendSegment(segments, "stderr", "aaaa", 4);
    runLog.appendSegment(segments, "stderr", "bbbb", 4);
    runLog.appendSegment(segments, "system", "cccc", 4);
    runLog.appendSegment(segments, "system", "dddd", 4);
    runLog.appendSegment(segments, "stdout", "eeee", 4);
    runLog.appendSegment(segments, "stdout", "ffff", 4);
    runLog.appendSegment(segments, "stderr", "gggg", 4);

    assert.equal(segments.length, 7);
    const badges = segments.map((_, index) => runLog.segmentStreamBadge(segments, index));
    assert.deepEqual(badges, [
      { stream: "stderr", label: "[stderr]" },
      null,
      { stream: "system", label: "[system]" },
      null,
      null,
      null,
      { stream: "stderr", label: "[stderr]" },
    ]);
  });

  it("rejects out-of-bounds, non-integer, and corrupt segment badge lookups", () => {
    /** @type {import("../src/lib/run-log").LogSegment[]} */
    const segments = [{ stream: "stderr", text: "boom\n" }];
    assert.throws(() => runLog.segmentStreamBadge(segments, -1), /out of bounds/);
    assert.throws(() => runLog.segmentStreamBadge(segments, 1), /out of bounds/);
    assert.throws(() => runLog.segmentStreamBadge(segments, 0.5), /out of bounds/);
    assert.throws(() => runLog.segmentStreamBadge([], 0), /out of bounds/);

    const corrupt = [
      { stream: /** @type {any} */ ("bogus"), text: "a" },
      { stream: /** @type {any} */ ("bogus"), text: "b" },
    ];
    assert.throws(() => runLog.segmentStreamBadge(corrupt, 1), /unexpected LogStreamName/);
  });
});

describe("run log viewer", () => {
  it("shows each Cargo time and warns only about builds after a cache restore", async () => {
    assert.ok(vite);
    const component = (await vite.ssrLoadModule("/src/lib/components/CargoTimings.svelte")).default;
    const parser = new CargoLog();
    const timings = parser.append({
      stream: "stderr",
      text: `garimpo-checked-deps> cargoArtifacts not set, will not reuse any cargo artifacts
garimpo-checked-deps> +++ command cargo check --release --locked --all-targets --workspace
garimpo-checked-deps>    Compiling libc v0.2.191
garimpo-checked-deps>     Finished \`release\` profile [optimized] target(s) in 2m 00s
garimpo-clippy> decompressing cargo artifacts from /nix/store/garimpo-deps/target.tar.zst to target
garimpo-clippy> +++ command cargo clippy --all-targets --workspace
garimpo-clippy>     Checking keytext v0.1.0 (/build/source/keytext)
garimpo-clippy>     Finished \`release\` profile [optimized] target(s) in 63s
`,
    });
    const normal = render(component, { props: { timings } }).body;
    assert.doesNotMatch(normal, /cache miss/);
    assert.match(normal, /2m 0\.0s/);
    assert.match(normal, /1m 3\.0s/);

    const external = "garimpo-clippy>     Checking zeroize v1.9.1\n";
    const finished = "garimpo-clippy>     Finished `release` profile [optimized] target(s) in ";
    const text = `garimpo-clippy> +++ command cargo clippy -p fuzz --features libfuzzer --lib --bins
${external.repeat(70)}${finished}51s
garimpo-clippy> +++ command cargo clippy -p artifacts --lib
${external.repeat(95)}${finished}20.5s
garimpo-clippy> +++ command cargo clippy -p keytext --lib
garimpo-clippy>     Checking keytext v0.1.0 (/build/source/keytext)
${finished}1s
garimpo-clippy> +++ command cargo clippy -p database --lib
${external.repeat(200)}${finished}3m 04.5s
`;
    timings.push(...parser.append({ stream: "stderr", text }));
    const body = render(component, { props: { timings } }).body.replace(/\s+/g, " ");
    assert.match(body, /cache miss/);
    assert.match(body, /365 external crate builds or checks/);
    assert.match(body, /4m 16\.0s in total/);
    assert.match(body, /295 external crate builds or checks/);
    assert.match(body, /3m 26\.0s across all 3 per-crate commands/);
    assert.match(body, /cargo clippy -p database --lib/);
    assert.match(body, /20\.50s/);
    assert.match(body, /3m 4\.5s/);
  });

  it("includes multi-package checks in the warning without a per-crate subtotal", async () => {
    assert.ok(vite);
    const component = (await vite.ssrLoadModule("/src/lib/components/CargoTimings.svelte")).default;
    const timings = new CargoLog().append({
      stream: "stderr",
      text: `copying cargo artifacts from /nix/store/project-deps/target to target
cargo check -p api -pshared
    Checking serde v1.0.230
    Finished \`dev\` profile [unoptimized] target(s) in 2s
cargo check -p worker -pshared
    Checking libc v0.2.191
    Finished \`dev\` profile [unoptimized] target(s) in 3s
`,
    });
    const body = render(component, { props: { timings } }).body.replace(/\s+/g, " ");
    assert.match(body, /2 external crate builds or checks/);
    assert.match(body, /5\.00s in total/);
    assert.doesNotMatch(body, /per-crate commands/);
    assert.match(body, /cargo check -p api -pshared/);
    assert.match(body, /cargo check -p worker -pshared/);
  });

  it("renders the final test and the slowdown from main", async () => {
    assert.ok(vite);
    const component = (await vite.ssrLoadModule("/src/lib/components/TestTimings.svelte")).default;
    const { body } = render(component, {
      props: {
        suites: [
          {
            testCount: 2,
            totalMs: 12_100,
            slowest: [
              { name: "suite <slow>", ms: 12_000, mainMs: 8300 },
              { name: "suite last", ms: 500 },
            ],
            last: { name: "suite last", aloneMs: 400 },
          },
        ],
      },
    });
    assert.match(body, /12\.10s/);
    assert.match(body, /ran alone for about/);
    assert.match(body, /400ms/);
    assert.match(body, /\+3\.70s/);
    assert.match(body, /suite &lt;slow/);
    assert.doesNotMatch(body, /<slow>/);
    assert.match(body, /No main baseline/);
    assert.match(body, /<caption[^>]*>\s*Slowest tests\s*<\/caption>/);
    assert.match(body, /\boverflow-x-auto\b/);
    assert.doesNotMatch(body, /<th\b[^>]*\btitle=/);
    assert.match(body, /aria-label="Change from main median info"/);
    assert.match(
      body,
      /role="tooltip"[^>]*>\s*<span[^>]*>\s*Median of up to three earlier main runs\s*<\/span>/,
    );
    assert.match(body, /text-status-warning-text/);
    assert.doesNotMatch(body, /\bsurface-card\b/);
    assert.doesNotMatch(render(component, { props: { suites: [] } }).body, /Slowest tests/);
  });

  it("renders a keyboard-focusable region with inset focus ring and aria-label", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #42",
          run: baseRun,
          jobs: [baseJob],
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo" },
          workerNames: {},
        },
        form: null,
      },
    });
    const pre = body.match(/<pre\b[^>]*>/);
    assert.ok(pre, "renders a <pre> log container");
    assert.match(pre[0], /\brole="region"/);
    assert.match(pre[0], /\btabindex="0"/);
    assert.match(pre[0], /\baria-label="log of build-and-test"/);
    assert.match(pre[0], /focus-visible:-outline-offset-2/);
    assert.match(body, /No output yet\./);
    assert.doesNotMatch(body, /\[stderr\]|\[system\]/);
  });

  it("renders queued placeholder text without stream badges", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #42",
          run: { ...baseRun, state: "queued", startedAt: null },
          jobs: [{ ...baseJob, state: "queued", workerId: null, startedAt: null }],
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo" },
          workerNames: {},
        },
        form: null,
      },
    });
    assert.match(body, /Waiting for a worker…/);
    assert.doesNotMatch(body, /\[stderr\]|\[system\]/);
  });

  it("renders line links, error stepper, and shortcut hints", async () => {
    assert.ok(vite);
    const viewer = (await vite.ssrLoadModule("/src/lib/components/JobLogViewer.svelte")).default;
    const { body } = render(viewer, {
      props: {
        runId: "42",
        job: baseJob,
        log: {
          segments: [
            { stream: "stdout", text: "building crate\n" },
            { stream: "stderr", text: "error[E0308]: mismatched types\n" },
            { stream: "stderr", text: "error[E0425]: cannot find value\n" },
          ],
          bytes: 78,
        },
        connection: "live",
        pinnedPage: null,
        selectedLines: { jobId: "101", startLine: 2, endLine: 2 },
        onPinnedPageChange: () => {},
      },
    });
    assert.match(body, /id="job-101-L1"/);
    assert.match(body, /href="#job-101-L1"/);
    assert.match(body, /id="job-101-L2"/);
    assert.match(body, /href="#job-101-L2"/);
    assert.match(body, /aria-current="location"/);
    assert.match(body, /data-error-line="true"/);
    assert.match(body, /data-error-stepper/);
    assert.doesNotMatch(body, /role="status"[^>]*data-error-stepper-status/);
    assert.match(body, /1 of 2 errors/);
    assert.match(body, /aria-keyshortcuts="\/"/);
    assert.match(body, /aria-keyshortcuts="Shift\+N"/);
    assert.match(body, /aria-keyshortcuts="n"/);
    assert.match(body, /aria-keyshortcuts="Shift\+E"/);
    assert.match(body, /aria-keyshortcuts="e"/);
    assert.match(body, /Previous error in build-and-test \(2 total, first at line 2\)/);
    assert.match(body, /Next error in build-and-test \(2 total, first at line 2\)/);
  });

  it("offers times only for timed logs and leaves them hidden by default", async () => {
    assert.ok(vite);
    const viewer = (await vite.ssrLoadModule("/src/lib/components/JobLogViewer.svelte")).default;
    for (const receivedAt of [undefined, "2026-12-13T19:05:06.000Z"]) {
      const { body } = render(viewer, {
        props: {
          runId: "42",
          job: baseJob,
          log: { segments: [{ stream: "stdout", text: "ok\n", receivedAt }], bytes: 3 },
          connection: "ended",
          pinnedPage: null,
          onPinnedPageChange: () => {},
        },
      });
      assert.equal(body.includes("Show times"), receivedAt !== undefined);
      assert.doesNotMatch(body, /19:05:06/);
      assert.match(body, /href="#job-101-L1"/);
    }
  });

  it("omits the error stepper when no error lines are present", async () => {
    assert.ok(vite);
    const viewer = (await vite.ssrLoadModule("/src/lib/components/JobLogViewer.svelte")).default;
    const { body } = render(viewer, {
      props: {
        runId: "42",
        job: baseJob,
        log: {
          segments: [{ stream: "stdout", text: "all checks passed\n" }],
          bytes: 18,
        },
        connection: "ended",
        pinnedPage: null,
        onPinnedPageChange: () => {},
      },
    });
    assert.match(body, /href="#job-101-L1"/);
    assert.doesNotMatch(body, /data-error-stepper/);
  });

  it("limits mounted rows and keeps the first error reachable from the tail", async () => {
    assert.ok(vite);
    const viewer = (await vite.ssrLoadModule("/src/lib/components/JobLogViewer.svelte")).default;
    const text = "error: first\n" + "\n".repeat(65_534) + "<script>last</script>\n";
    const { body } = render(viewer, {
      props: {
        runId: "42",
        job: baseJob,
        log: { segments: [{ stream: "stdout", text }], bytes: text.length },
        connection: "live",
        pinnedPage: null,
        onPinnedPageChange: () => {},
      },
    });
    assert.match(body, /1 error/);
    assert.match(body, /Next error in build-and-test \(1 total, first at line 1\)/);
    assert.match(body, /Previous lines/);
    assert.match(body, /href="#job-101-L65536"/);
    assert.match(body, /&lt;script>last/);
    assert.ok((body.match(/data-line-number=/g) ?? []).length <= 1_000);
  });

  it("hides follow actions until the stream can follow again", async () => {
    assert.ok(vite);
    const viewer = (await vite.ssrLoadModule("/src/lib/components/JobLogViewer.svelte")).default;
    for (const connection of ["paused", "disconnected", "live"]) {
      const { body } = render(viewer, {
        props: {
          runId: "42",
          job: baseJob,
          log: {
            segments: [{ stream: "stdout", text: "first\n" + "\n".repeat(1_000) }],
            bytes: 1_006,
          },
          connection,
          pinnedPage: 0,
          onPinnedPageChange: () => {},
        },
      });
      assert.equal(body.includes("Follow live logs"), connection === "live");
      assert.match(body, /href="#job-101-L1"/);
      assert.doesNotMatch(body, /href="#job-101-L1001"/);
      assert.equal((body.match(/tabindex="0"/g) ?? []).length, 2);
    }
  });

  it("renders collapsible groups, toolbar controls, and hides ::endgroup::", async () => {
    assert.ok(vite);
    const viewer = (await vite.ssrLoadModule("/src/lib/components/JobLogViewer.svelte")).default;
    const text = [
      "::group::Restore Nix cargo cache",
      "copying store paths",
      "::endgroup::",
      "--- Run cargo clippy --all-targets",
      "Checking garimpo-worker",
      "error[E0308]: mismatched types",
      "+++ Upload build artifacts",
      "uploaded report.xml",
    ].join("\n");
    const { body } = render(viewer, {
      props: {
        runId: "42",
        job: baseJob,
        log: { segments: [{ stream: "stdout", text: `${text}\n` }], bytes: text.length + 1 },
        connection: "ended",
        pinnedPage: null,
        onPinnedPageChange: () => {},
      },
    });

    assert.match(body, /Expand all/);
    assert.match(body, /Collapse all/);
    assert.match(body, /Restore Nix cargo cache/);
    assert.match(body, /1 line</);
    assert.match(body, /data-group-id="group-1"[^>]*aria-expanded="false"/);
    assert.doesNotMatch(body, /copying store paths/);
    assert.doesNotMatch(body, /::endgroup::/);
    assert.match(
      body,
      /data-group-id="group-4"[^>]*data-group-error="true"[^>]*aria-expanded="true"/,
    );
    assert.match(body, /href="#job-101-L4"/);
    assert.match(body, /href="#job-101-L6"/);
    assert.match(body, /mismatched types/);
    assert.match(body, /data-group-id="group-7"[^>]*aria-expanded="true"/);
    assert.match(body, /uploaded report\.xml/);
  });

  it("omits Expand all and Collapse all for mid-line +++ prefixes and diff headers", async () => {
    assert.ok(vite);
    const viewer = (await vite.ssrLoadModule("/src/lib/components/JobLogViewer.svelte")).default;
    const text = [
      "garimpo-clippy> +++ command cargo clippy --all-targets --workspace",
      "--- a/src/lib.rs",
      "+++ b/src/lib.rs",
      "ok",
    ].join("\n");
    const { body } = render(viewer, {
      props: {
        runId: "42",
        job: baseJob,
        log: { segments: [{ stream: "stderr", text: `${text}\n` }], bytes: text.length + 1 },
        connection: "ended",
        pinnedPage: null,
        onPinnedPageChange: () => {},
      },
    });

    assert.doesNotMatch(body, /Expand all/);
    assert.doesNotMatch(body, /Collapse all/);
    assert.doesNotMatch(body, /data-group-header="true"/);
    assert.match(body, /garimpo-clippy> \+\+\+ command cargo clippy/);
  });

  it("renders a continuation header when an open group spans into the next page", async () => {
    assert.ok(vite);
    const viewer = (await vite.ssrLoadModule("/src/lib/components/JobLogViewer.svelte")).default;
    const text =
      `::group::Compile workspace\n${"compiling crate\n".repeat(999)}` +
      "error[E0308]: mismatched types\n::endgroup::\n";
    const { body } = render(viewer, {
      props: {
        runId: "42",
        job: baseJob,
        log: { segments: [{ stream: "stdout", text }], bytes: text.length },
        connection: "ended",
        pinnedPage: 1,
        onPinnedPageChange: () => {},
      },
    });

    assert.match(body, /data-group-continuation="true"/);
    assert.match(body, /Compile workspace/);
    assert.match(body, /id="job-101-L1002"[^>]*data-line-number="1002"/);
    assert.match(body, /\(continued\)/);
    assert.match(body, /href="#job-101-L1001"/);
    assert.match(body, /mismatched types/);
    assert.doesNotMatch(body, /::endgroup::/);
    assert.equal((body.match(/tabindex="0"/g) ?? []).length, 2);
  });

  it("maintains a single roving tabindex stop across grouped logs and leading groups", async () => {
    assert.ok(vite);
    const viewer = (await vite.ssrLoadModule("/src/lib/components/JobLogViewer.svelte")).default;
    const text = [
      "::group::Restore Nix cargo cache",
      "copying store paths",
      "::endgroup::",
      "--- Run cargo clippy --all-targets",
      "Checking garimpo-worker",
      "error[E0308]: mismatched types",
      "+++ Upload build artifacts",
      "uploaded report.xml",
    ].join("\n");
    const log = { segments: [{ stream: "stdout", text: `${text}\n` }], bytes: text.length + 1 };

    const defaultRender = render(viewer, {
      props: {
        runId: "42",
        job: baseJob,
        log,
        connection: "ended",
        pinnedPage: null,
        onPinnedPageChange: () => {},
      },
    }).body;
    assert.equal((defaultRender.match(/tabindex="0"/g) ?? []).length, 2);
    assert.match(defaultRender, /href="#job-101-L1"[^>]*tabindex="-1"/);
    assert.match(defaultRender, /tabindex="0"[^>]*data-group-id="group-1"/);
    assert.match(defaultRender, /tabindex="-1"[^>]*data-group-id="group-4"/);
    assert.match(defaultRender, /tabindex="-1"[^>]*data-group-id="group-7"/);
    assert.equal((defaultRender.match(/aria-keyshortcuts="F2"/g) ?? []).length, 3);
    assert.match(defaultRender, /data-group-content="group-4"/);
    assert.match(defaultRender, /data-group-content="group-7"/);
    assert.doesNotMatch(defaultRender, /data-group-content="group-1"/);

    const selectedGroupStart = render(viewer, {
      props: {
        runId: "42",
        job: baseJob,
        log,
        connection: "ended",
        pinnedPage: null,
        selectedLines: { jobId: "101", startLine: 4, endLine: 4 },
        onPinnedPageChange: () => {},
      },
    }).body;
    assert.equal((selectedGroupStart.match(/tabindex="0"/g) ?? []).length, 2);
    assert.match(selectedGroupStart, /href="#job-101-L4"[^>]*tabindex="-1"/);
    assert.match(selectedGroupStart, /tabindex="0"[^>]*data-group-id="group-4"/);
    assert.match(selectedGroupStart, /tabindex="-1"[^>]*data-group-id="group-1"/);

    const selectedChildLine = render(viewer, {
      props: {
        runId: "42",
        job: baseJob,
        log,
        connection: "ended",
        pinnedPage: null,
        selectedLines: { jobId: "101", startLine: 6, endLine: 6 },
        onPinnedPageChange: () => {},
      },
    }).body;
    assert.equal((selectedChildLine.match(/tabindex="0"/g) ?? []).length, 2);
    assert.match(selectedChildLine, /href="#job-101-L6"[^>]*tabindex="0"/);
    assert.match(selectedChildLine, /tabindex="-1"[^>]*data-group-id="group-1"/);
    assert.match(selectedChildLine, /tabindex="-1"[^>]*data-group-id="group-4"/);
  });

  it("keeps one roving stop for ::endgroup:: lines and collapsed continuations", async () => {
    assert.ok(vite);
    const viewer = (await vite.ssrLoadModule("/src/lib/components/JobLogViewer.svelte")).default;

    const endGroupText =
      `::group::Step\n${"step line\n".repeat(999)}` + "::endgroup::\nafter group\nsecond line\n";
    const endGroupBody = render(viewer, {
      props: {
        runId: "42",
        job: baseJob,
        log: {
          segments: [{ stream: "stdout", text: endGroupText }],
          bytes: endGroupText.length,
        },
        connection: "ended",
        pinnedPage: 1,
        selectedLines: { jobId: "101", startLine: 1001, endLine: 1001 },
        onPinnedPageChange: () => {},
      },
    }).body;
    assert.equal((endGroupBody.match(/tabindex="0"/g) ?? []).length, 2);
    assert.doesNotMatch(endGroupBody, /::endgroup::/);
    assert.match(
      endGroupBody,
      /tabindex="0"[^>]*data-group-id="group-1"[^>]*data-group-continuation="true"/,
    );
    assert.match(endGroupBody, /href="#job-101-L1002"[^>]*tabindex="-1"/);

    const collapsedContinuationText =
      `::group::Long step\n${"step output\n".repeat(999)}` + "more output\n::endgroup::\n";
    const collapsedContinuationBody = render(viewer, {
      props: {
        runId: "42",
        job: baseJob,
        log: {
          segments: [{ stream: "stdout", text: collapsedContinuationText }],
          bytes: collapsedContinuationText.length,
        },
        connection: "ended",
        pinnedPage: 1,
        onPinnedPageChange: () => {},
      },
    }).body;
    assert.equal((collapsedContinuationBody.match(/tabindex="0"/g) ?? []).length, 2);
    assert.match(
      collapsedContinuationBody,
      /tabindex="0"[^>]*data-group-id="group-1"[^>]*data-group-continuation="true"/,
    );
    assert.doesNotMatch(collapsedContinuationBody, /aria-keyshortcuts="F2"/);
    assert.match(collapsedContinuationBody, /data-group-id="group-1"[^>]*aria-expanded="false"/);
  });

  it("renders compact aligned timestamps, toolbar zone, and full UTC metadata", async () => {
    assert.ok(vite);
    const viewer = (await vite.ssrLoadModule("/src/lib/components/JobLogViewer.svelte")).default;
    const t0 = "2026-12-13T19:05:04.000Z";
    const t1 = "2026-12-13T19:05:04.400Z";
    const t2 = "2026-12-13T19:05:16.345Z";
    const { body } = render(viewer, {
      props: {
        runId: "42",
        job: { ...baseJob, startedAt: t0 },
        log: {
          segments: [
            { stream: "stdout", text: "::group::Compile workspace\n", receivedAt: t0 },
            { stream: "stdout", text: "compiling crate\n".repeat(999), receivedAt: t1 },
            { stream: "stdout", text: "error: timed failure\n", receivedAt: t2 },
            { stream: "system", text: "untimed notice\n" },
            { stream: "stdout", text: "::endgroup::\n" },
          ],
          bytes: 16_000,
        },
        connection: "ended",
        pinnedPage: 1,
        showTimes: true,
        onPinnedPageChange: () => {},
      },
    });

    assert.match(body, /Hide times \(UTC\)/);
    assert.match(body, /aria-pressed="true"/);
    assert.doesNotMatch(body, /min-w-\[32ch\]/);
    assert.match(body, /sm:grid-cols-\[17ch_var\(--log-line-col\)_minmax\(0,1fr\)\]/);
    assert.match(body, />19:05:16 \+12\.3s<\/time>/);
    assert.match(body, /title="2026-12-13 19:05:16\.345 UTC"/);
    assert.match(body, /<time\b[^>]*aria-hidden="true"/);
    assert.doesNotMatch(body, /<time\b[^>]*aria-label=/);
    assert.match(body, /col-start-2 row-start-1/);
    assert.match(body, /data-group-continuation="true"/);
    assert.equal((body.match(/tabindex="0"/g) ?? []).length, 2);
  });

  it("uses responsive min-h-11 sm:min-h-9 heights, touch steppers, and F2 cues", async () => {
    assert.ok(vite);
    const viewer = (await vite.ssrLoadModule("/src/lib/components/JobLogViewer.svelte")).default;

    /**
     * @param {string} html
     * @param {string} label
     */
    const isButtonDisabled = (html, label) => {
      const match = html.match(new RegExp(`<button\\b[^>]*aria-label="${label}"[^>]*>`));
      assert.ok(match, `expected button with aria-label="${label}"`);
      return /\sdisabled(?:=""|\s|>)/.test(match[0]);
    };

    /**
     * @param {string} tag
     * @returns {Set<string>}
     */
    const classTokens = (tag) => {
      assert.ok(tag.length > 0, "expected non-empty element tag");
      const match = /\bclass="([^"]*)"/.exec(tag);
      assert.ok(match, `expected class attribute on ${tag}`);
      const tokens = new Set(match[1].trim().split(/\s+/).filter(Boolean));
      assert.ok(tokens.size > 0, `expected non-empty class tokens on ${tag}`);
      return tokens;
    };

    /**
     * @param {string} tag
     * @param {readonly string[]} required
     * @param {string} context
     */
    const assertHasClasses = (tag, required, context) => {
      assert.ok(required.length > 0, "expected at least one required class token");
      assert.ok(context.trim().length > 0, "expected non-empty assertion context");
      const tokens = classTokens(tag);
      for (const token of required) {
        assert.ok(tokens.has(token), `${context} missing class "${token}" in ${tag}`);
      }
      assert.ok(!tokens.has("min-h-9"), `${context} must not set bare min-h-9 on mobile in ${tag}`);
    };

    const allCollapsedText = [
      "::group::Alpha",
      "line a",
      "::endgroup::",
      "::group::Beta",
      "line b",
      "::endgroup::",
      "error: assertion failed",
    ].join("\n");
    const t0 = "2026-12-13T19:05:04.000Z";
    const collapsedBody = render(viewer, {
      props: {
        runId: "42",
        job: { ...baseJob, startedAt: t0 },
        log: {
          segments: [{ stream: "stdout", text: `${allCollapsedText}\n`, receivedAt: t0 }],
          bytes: allCollapsedText.length + 1,
        },
        connection: "live",
        pinnedPage: 0,
        showTimes: true,
        onPinnedPageChange: () => {},
      },
    }).body;

    const classAttrs = [...collapsedBody.matchAll(/\bclass="([^"]*)"/g)].map((match) => match[1]);
    assert.ok(classAttrs.length > 0, "expected rendered class attributes");
    assert.ok(classAttrs.length <= 256, `unexpected class attribute count ${classAttrs.length}`);
    for (const classAttr of classAttrs) {
      const tokens = classAttr.trim().split(/\s+/).filter(Boolean);
      assert.ok(!tokens.includes("min-h-9"), `unexpected bare min-h-9 in class="${classAttr}"`);
    }

    const interactiveTags = [...collapsedBody.matchAll(/<(?:button|input)\b[^>]*>/g)].map(
      (match) => match[0],
    );
    assert.equal(interactiveTags.length, 12);
    for (const tag of interactiveTags) {
      assertHasClasses(tag, ["min-h-11", "sm:min-h-9"], "interactive log viewer control");
      assert.doesNotMatch(tag, /\btitle=/);
    }

    const groupHeaderTags = interactiveTags.filter((tag) =>
      tag.includes('data-group-header="true"'),
    );
    assert.equal(groupHeaderTags.length, 2);
    for (const tag of groupHeaderTags) {
      assertHasClasses(tag, ["group", "min-h-11", "sm:min-h-9"], "group header button");
    }

    const errorStepperMatch = /<div\b[^>]*\bdata-error-stepper\b[^>]*>/.exec(collapsedBody);
    assert.ok(errorStepperMatch, "expected data-error-stepper container");
    assertHasClasses(errorStepperMatch[0], ["min-h-11", "sm:min-h-9"], "error stepper container");
    assert.match(collapsedBody, /data-error-stepper[\s\S]*?class="flex items-center gap-1\.5"/);

    for (const labelPrefix of [
      "Previous error in build-and-test",
      "Next error in build-and-test",
    ]) {
      const tag = interactiveTags.find((candidate) =>
        candidate.includes(`aria-label="${labelPrefix}`),
      );
      assert.ok(tag, `expected error stepper button "${labelPrefix}"`);
      assertHasClasses(
        tag,
        ["min-h-11", "min-w-11", "sm:min-h-9", "sm:min-w-9", "px-2.5", "sm:px-2"],
        labelPrefix,
      );
    }

    assert.match(collapsedBody, /<time\b[^>]*title="2026-12-13 19:05:04\.000 UTC"/);
    const f2Cues = [...collapsedBody.matchAll(/<kbd\b[^>]*>F2 line<\/kbd>/g)].map(
      (match) => match[0],
    );
    assert.equal(f2Cues.length, 2);
    for (const cue of f2Cues) {
      assert.match(cue, /\baria-hidden="true"/);
      assertHasClasses(
        cue,
        ["hidden", "whitespace-nowrap", "group-focus-visible:inline-flex"],
        "F2 line shortcut cue",
      );
    }
    assert.equal(
      isButtonDisabled(collapsedBody, "Collapse all log groups in build-and-test"),
      true,
    );
    assert.equal(isButtonDisabled(collapsedBody, "Expand all log groups in build-and-test"), false);

    const continuationSegments = [
      { stream: "stdout", text: "::group::Long group\n" },
      { stream: "stdout", text: "line\n".repeat(1001) },
      { stream: "stdout", text: "::endgroup::\n" },
    ];
    const continuationBody = render(viewer, {
      props: {
        runId: "42",
        job: baseJob,
        log: {
          segments: continuationSegments,
          bytes: continuationSegments.reduce((total, segment) => total + segment.text.length, 0),
        },
        connection: "ended",
        pinnedPage: 1,
        onPinnedPageChange: () => {},
      },
    }).body;
    assert.match(continuationBody, /data-group-continuation="true"/);
    assert.doesNotMatch(continuationBody, />F2 line<\/kbd>/);
    assert.doesNotMatch(continuationBody, /aria-keyshortcuts="F2"/);
    assert.doesNotMatch(continuationBody, /<(?:button|input)\b[^>]*\btitle=/);

    const allExpandedText = "+++ Alpha\nline a\n+++ Beta\nline b\n";
    const expandedBody = render(viewer, {
      props: {
        runId: "42",
        job: baseJob,
        log: {
          segments: [{ stream: "stdout", text: allExpandedText }],
          bytes: allExpandedText.length,
        },
        connection: "ended",
        pinnedPage: null,
        onPinnedPageChange: () => {},
      },
    }).body;
    assert.equal(isButtonDisabled(expandedBody, "Expand all log groups in build-and-test"), true);
    assert.equal(
      isButtonDisabled(expandedBody, "Collapse all log groups in build-and-test"),
      false,
    );

    const mixedText = "::group::Alpha\nline a\n::endgroup::\n+++ Beta\nline b\n";
    const mixedBody = render(viewer, {
      props: {
        runId: "42",
        job: baseJob,
        log: {
          segments: [{ stream: "stdout", text: mixedText }],
          bytes: mixedText.length,
        },
        connection: "ended",
        pinnedPage: null,
        onPinnedPageChange: () => {},
      },
    }).body;
    assert.equal(isButtonDisabled(mixedBody, "Expand all log groups in build-and-test"), false);
    assert.equal(isButtonDisabled(mixedBody, "Collapse all log groups in build-and-test"), false);
  });
});

describe("log keyboard navigation", () => {
  it("resolves roving nav keys and falls back when a focused or selected line collapses", () => {
    assert.equal(
      resolveRovingNavKey({
        visibleKeys: new Set(["G-group-1-s", "L-2", "L-3"]),
        focusedKey: "L-3",
        preferredKeys: ["L-2"],
      }),
      "L-3",
    );
    assert.equal(
      resolveRovingNavKey({
        visibleKeys: new Set(["G-group-1-s", "G-group-4-s"]),
        focusedKey: "L-3",
        preferredKeys: ["L-3", "G-group-1-s"],
      }),
      "G-group-1-s",
    );
    assert.equal(
      resolveRovingNavKey({
        visibleKeys: new Set(["G-group-1-s", "G-group-4-s"]),
        focusedKey: "L-99",
        preferredKeys: ["L-50"],
      }),
      "G-group-1-s",
    );
    assert.equal(
      resolveRovingNavKey({
        visibleKeys: new Set([]),
        focusedKey: "L-1",
        preferredKeys: ["L-1"],
      }),
      null,
    );
  });

  it("expands groups before entering their first visible child", () => {
    const child = {};
    const groupId = "group-1";
    assert.deepEqual(resolveHorizontalLogNav("ArrowRight", { kind: "collapsed", groupId }, null), {
      type: "expand",
      groupId,
    });
    assert.deepEqual(
      resolveHorizontalLogNav("ArrowRight", { kind: "expanded", groupId, firstChild: child }, null),
      { type: "focus", target: child },
    );
    assert.deepEqual(
      resolveHorizontalLogNav("ArrowRight", { kind: "expanded", groupId, firstChild: null }, null),
      { type: "none" },
    );
    assert.deepEqual(resolveHorizontalLogNav("ArrowRight", { kind: "line" }, {}), { type: "none" });
  });

  it("collapses expanded groups before moving to a parent", () => {
    const parent = { id: "group-1" };
    const groupId = "group-2";
    const expanded = /** @type {const} */ ({ kind: "expanded", groupId, firstChild: {} });
    const collapsed = /** @type {const} */ ({ kind: "collapsed", groupId });
    assert.deepEqual(resolveHorizontalLogNav("ArrowLeft", expanded, null), {
      type: "collapse",
      groupId,
    });
    assert.deepEqual(resolveHorizontalLogNav("ArrowLeft", expanded, parent), {
      type: "collapse",
      groupId,
    });
    assert.deepEqual(resolveHorizontalLogNav("ArrowLeft", collapsed, parent), {
      type: "focus",
      target: parent,
    });
    assert.deepEqual(resolveHorizontalLogNav("ArrowLeft", { kind: "line" }, parent), {
      type: "focus",
      target: parent,
    });
    assert.deepEqual(resolveHorizontalLogNav("ArrowLeft", collapsed, null), { type: "none" });
    assert.deepEqual(resolveHorizontalLogNav("ArrowLeft", { kind: "line" }, null), {
      type: "none",
    });
  });

  it("aligns continuation headers and untimed lines when showTimes is true", async () => {
    assert.ok(vite);
    const viewer = (await vite.ssrLoadModule("/src/lib/components/JobLogViewer.svelte")).default;
    const t1 = "2026-12-13T19:05:06.000Z";
    const t2 = "2026-12-13T19:05:07.500Z";
    const stripComments = (/** @type {string} */ html) => html.replace(/<!--[\s\S]*?-->/g, "");

    const mixed = stripComments(
      render(viewer, {
        props: {
          runId: "42",
          job: baseJob,
          log: {
            segments: [
              { stream: "stdout", text: "timed line\n", receivedAt: t1 },
              { stream: "stderr", text: "untimed line\n" },
            ],
            bytes: 24,
          },
          connection: "ended",
          pinnedPage: null,
          showTimes: true,
          onPinnedPageChange: () => {},
        },
      }).body,
    );
    assert.match(mixed, /Hide times \(UTC\)/);
    assert.match(mixed, /aria-pressed="true"/);
    assert.match(mixed, />19:05:06 \+2\.0s<\/time>/);
    assert.match(mixed, /aria-label="Line 1 of build-and-test, 19:05:06\.000 UTC \+2\.000s"/);
    assert.match(mixed, /aria-label="Line 2 of build-and-test"/);
    assert.match(mixed, /<a\b[^>]*\bsm:col-start-2 sm:row-start-1\b[^>]*>2<\/a>/);

    const continuedText = `::group::Compile workspace\n${"compiling crate\n".repeat(999)}`;
    const continued = stripComments(
      render(viewer, {
        props: {
          runId: "42",
          job: baseJob,
          log: {
            segments: [
              { stream: "stdout", text: continuedText, receivedAt: t1 },
              {
                stream: "stderr",
                text: "error[E0308]: mismatched types\n::endgroup::\n",
                receivedAt: t2,
              },
            ],
            bytes: continuedText.length + 44,
          },
          connection: "ended",
          pinnedPage: 1,
          showTimes: true,
          onPinnedPageChange: () => {},
        },
      }).body,
    );
    assert.match(continued, /data-group-continuation="true"/);
    assert.match(continued, /<span\b[^>]*\bsm:col-start-2 sm:row-start-1\b[^>]*>…<\/span>/);
    assert.match(continued, />19:05:07 \+3\.5s<\/time>/);

    const untimed = render(viewer, {
      props: {
        runId: "42",
        job: baseJob,
        log: {
          segments: [{ stream: "stdout", text: "legacy output\n" }],
          bytes: 14,
        },
        connection: "ended",
        pinnedPage: null,
        showTimes: true,
        onPinnedPageChange: () => {},
      },
    }).body;
    assert.doesNotMatch(untimed, /Show times|Hide times/);
    assert.doesNotMatch(untimed, /sm:grid-cols-\[17ch_var\(--log-line-col\)_minmax\(0,1fr\)\]/);
    assert.doesNotMatch(untimed, /<time\b/);
  });
});
