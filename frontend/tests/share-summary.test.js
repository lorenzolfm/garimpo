import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/shareSummary")} */
let shareSummary;
/** @type {import("svelte").Component<any>} */
let crashDetailPage;
/** @type {import("svelte").Component<any>} */
let mutationReportComponent;
/** @type {import("svelte").Component<any>} */
let projectMutantsPage;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  shareSummary = /** @type {typeof shareSummary} */ (
    await vite.ssrLoadModule("/src/lib/shareSummary.ts")
  );
  crashDetailPage = (
    await vite.ssrLoadModule("/src/routes/projects/[slug]/crashes/[artifactId]/+page.svelte")
  ).default;
  mutationReportComponent = (await vite.ssrLoadModule("/src/lib/components/MutationReport.svelte"))
    .default;
  projectMutantsPage = (
    await vite.ssrLoadModule("/src/routes/projects/[slug]/mutants/+page.svelte")
  ).default;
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

describe("shareSummary unit formatting", () => {
  it("formats a public crash summary in Markdown and plain text", () => {
    const markdown = shareSummary.formatCrashShareSummary({
      visibility: "public",
      repository: "lorenzolfm/garimpo",
      targetName: "cbor_reader",
      kind: "panic",
      commitSha: "05ad1983590598ab802aa941133d5ca4a2bb9cb2",
    });
    assert.equal(
      markdown,
      "Fuzz crash caught on `lorenzolfm/garimpo`: `cbor_reader` (`panic`) " +
        "at commit `05ad19835905`.\n— garimpo.lorenzo.sh",
    );

    const text = shareSummary.formatCrashShareSummary({
      visibility: "public",
      repository: "lorenzolfm/garimpo",
      targetName: "cbor_reader",
      kind: "panic",
      commitSha: "05ad1983590598ab802aa941133d5ca4a2bb9cb2",
      format: "text",
    });
    assert.equal(
      text,
      "Fuzz crash caught on lorenzolfm/garimpo: cbor_reader (panic) " +
        "at commit 05ad19835905.\n— garimpo.lorenzo.sh",
    );
  });

  it("formats a public mutation report summary with and without total", () => {
    const markdownWithTotal = shareSummary.formatMutationShareSummary({
      visibility: "public",
      repository: "lorenzolfm/garimpo",
      target: "mutants-workspace",
      toolLabel: "cargo-mutants",
      caught: 42n,
      missed: 3n,
      timeout: 1n,
      unviable: 2n,
      total: 50n,
    });
    assert.equal(
      markdownWithTotal,
      "Mutation testing on `lorenzolfm/garimpo` (`mutants-workspace`, cargo-mutants): " +
        "42 killed / 48 tested (50 total).\n— garimpo.lorenzo.sh",
    );

    const textWithoutTotal = shareSummary.formatMutationShareSummary({
      visibility: "public",
      repository: "lorenzolfm/garimpo",
      target: "frontend-unit",
      toolLabel: "stryker",
      caught: 1200,
      missed: 50,
      timeout: 0,
      unviable: 10,
      format: "text",
    });
    assert.equal(
      textWithoutTotal,
      "Mutation testing on lorenzolfm/garimpo (frontend-unit, stryker): " +
        "1,200 killed / 1,260 tested.\n— garimpo.lorenzo.sh",
    );
  });

  it("returns null for private or non-public projects", () => {
    for (const visibility of ["private", "", "internal", null, undefined]) {
      assert.equal(
        shareSummary.formatCrashShareSummary({
          visibility,
          repository: "lorenzolfm/secret-repo",
          targetName: "cbor_reader",
          kind: "panic",
          commitSha: "05ad19835905",
        }),
        null,
      );
      assert.equal(
        shareSummary.formatMutationShareSummary({
          visibility,
          repository: "lorenzolfm/secret-repo",
          target: "mutants-workspace",
          toolLabel: "cargo-mutants",
          caught: 10n,
          missed: 0n,
          timeout: 0n,
          unviable: 0n,
          total: 10n,
        }),
        null,
      );
    }
  });

  it("strips non-newline control characters and rejects unsafe strings", () => {
    const stripped = shareSummary.formatCrashShareSummary({
      visibility: "public",
      repository: "lorenzolfm/garimpo",
      targetName: "cbor_\u0000reader\u0007",
      kind: "panic",
      commitSha: "05AD19835905",
      format: "text",
    });
    assert.equal(
      stripped,
      "Fuzz crash caught on lorenzolfm/garimpo: cbor_reader (panic) " +
        "at commit 05ad19835905.\n— garimpo.lorenzo.sh",
    );

    const unsafeTargets = [
      "https://garimpo.tail1234.ts.net/runs/42",
      "garimpo.tail1234.ts.net",
      "http://localhost:8080/runs/1",
      "worker.internal",
      "/runs/42",
      "Bearer super-secret-token",
      "token=abc123",
      "ghp_1234567890abcdef",
      "cbor_reader\n0: panic::trace",
      "[click](https://evil.example)",
      "target`injected`",
      "\u0000\u0007",
    ];
    for (const unsafe of unsafeTargets) {
      assert.equal(
        shareSummary.formatCrashShareSummary({
          visibility: "public",
          repository: "lorenzolfm/garimpo",
          targetName: unsafe,
          kind: "panic",
          commitSha: "05ad19835905",
        }),
        null,
        `expected unsafe crash target to be rejected: ${JSON.stringify(unsafe)}`,
      );
      assert.equal(
        shareSummary.formatMutationShareSummary({
          visibility: "public",
          repository: "lorenzolfm/garimpo",
          target: unsafe,
          toolLabel: "cargo-mutants",
          caught: 5,
          missed: 1,
          timeout: 0,
          unviable: 0,
        }),
        null,
        `expected unsafe mutation target to be rejected: ${JSON.stringify(unsafe)}`,
      );
    }

    assert.equal(
      shareSummary.formatCrashShareSummary({
        visibility: "public",
        repository: "https://garimpo.tail1234.ts.net/lorenzolfm/garimpo",
        targetName: "cbor_reader",
        kind: "panic",
        commitSha: "05ad19835905",
      }),
      null,
    );
    assert.equal(
      shareSummary.formatCrashShareSummary({
        visibility: "public",
        repository: "lorenzolfm/garimpo",
        targetName: "cbor_reader",
        kind: "panic",
        commitSha: "not-a-sha",
      }),
      null,
    );
    assert.equal(
      shareSummary.formatMutationShareSummary({
        visibility: "public",
        repository: "lorenzolfm/garimpo",
        target: "mutants-workspace",
        toolLabel: "cargo-mutants",
        caught: -1,
        missed: 0,
        timeout: 0,
        unviable: 0,
      }),
      null,
    );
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
        projectVisibility: "public",
        projectRepository: "lorenzolfm/garimpo",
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
        projectVisibility: "public",
        projectRepository: "lorenzolfm/garimpo",
      },
    }).body;
    assert.doesNotMatch(publicUnloadedHtml, /Copy shareable summary/);

    const privateLoadedHtml = render(mutationReportComponent, {
      props: {
        report: sampleMutationReport(true),
        projectPage: true,
        projectVisibility: "private",
        projectRepository: "lorenzolfm/garimpo",
      },
    }).body;
    assert.doesNotMatch(privateLoadedHtml, /Copy shareable summary/);

    const omittedVisibilityHtml = render(mutationReportComponent, {
      props: {
        report: sampleMutationReport(true),
      },
    }).body;
    assert.doesNotMatch(omittedVisibilityHtml, /Copy shareable summary/);
  });

  it("wires project visibility and repository through the project mutants page", () => {
    const publicPageHtml = render(projectMutantsPage, {
      props: {
        data: {
          project: sampleProject("public"),
          fuzzTargetCount: 0,
          unacknowledgedCrashCount: 0,
          pageTitle: "garimpo · Mutants",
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
          reports: [sampleMutationReport(true)],
          schedules: [],
        },
        form: null,
      },
    }).body;
    assert.doesNotMatch(privatePageHtml, /Copy shareable summary/);
  });
});
