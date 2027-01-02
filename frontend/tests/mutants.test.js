import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/mutants")} */
let mutantsLib;
/** @type {typeof import("../src/lib/proto/garimpo/v1/runs")} */
let runsProto;
/** @type {typeof import("../src/lib/server/insights")} */
let insightsServer;
/** @type {import("svelte").Component<any>} */
let mutationReportComponent;
/** @type {import("svelte").Component<any>} */
let createInsightDrawerComponent;
/** @type {import("svelte").Component<any>} */
let projectMutantsPage;
/** @type {import("svelte").Component<any>} */
let runDetailPage;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  mutantsLib = /** @type {typeof mutantsLib} */ (await vite.ssrLoadModule("/src/lib/mutants.ts"));
  runsProto = /** @type {typeof runsProto} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/runs.ts")
  );
  insightsServer = /** @type {typeof insightsServer} */ (
    await vite.ssrLoadModule("/src/lib/server/insights.ts")
  );
  mutationReportComponent = (await vite.ssrLoadModule("/src/lib/components/MutationReport.svelte"))
    .default;
  createInsightDrawerComponent = (
    await vite.ssrLoadModule("/src/lib/components/performance/CreateInsightDrawer.svelte")
  ).default;
  projectMutantsPage = (
    await vite.ssrLoadModule("/src/routes/projects/[slug]/mutants/+page.svelte")
  ).default;
  runDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

/**
 * @param {Partial<import("../src/lib/mutants").MutantClusterView>} overrides
 * @returns {import("../src/lib/mutants").MutantClusterView}
 */
function sampleCluster(overrides = {}) {
  const file = overrides.file ?? "auth/src/verify.rs";
  const functionName =
    overrides.functionName === undefined ? "verify_token" : overrides.functionName;
  return {
    id: overrides.id ?? "actionable-0-auth-auth/src/verify.rs-verify_token",
    packageName: overrides.packageName ?? "auth",
    file,
    functionName,
    survivorCount: overrides.survivorCount ?? 2,
    newlyMissedCount: overrides.newlyMissedCount ?? 1,
    priorityTier: overrides.priorityTier ?? "security",
    priorityScore: overrides.priorityScore ?? 90,
    cosmetic: overrides.cosmetic ?? false,
    cosmeticReasons: overrides.cosmeticReasons ?? [],
    mutantKinds: overrides.mutantKinds ?? [
      { kind: "ReturnValue", count: 1 },
      { kind: "Negation", count: 1 },
    ],
    sampleDiffs: overrides.sampleDiffs ?? [
      [
        "--- a/auth/src/verify.rs",
        "+++ b/auth/src/verify.rs",
        "@@ -42,1 +42,1 @@",
        "-  if !sig.is_valid() {",
        "+  if sig.is_valid() {",
      ].join("\n"),
    ],
    exclusion: overrides.exclusion ?? {
      excludeRe: "^auth/src/verify\\.rs:.*verify_token",
      mutantsTomlSnippet: "exclude_re = [\n  '^auth/src/verify\\.rs:.*verify_token',\n]",
      skipAttributeSnippet: "#[mutants::skip]",
    },
    mutants: overrides.mutants ?? [
      {
        file,
        line: 42,
        column: 8,
        functionName,
        replacement: "delete ! in verify_token",
        diff: [
          "--- a/auth/src/verify.rs",
          "+++ b/auth/src/verify.rs",
          "-  if !sig.is_valid() {",
          "+  if sig.is_valid() {",
        ].join("\n"),
        newlyMissed: true,
        packageName: "auth",
        kind: "Negation",
        cosmeticReason: null,
        excludeRe: "^auth/src/verify\\.rs:42:8:",
        mutantsTomlSnippet: "exclude_re = [\n  '^auth/src/verify\\.rs:42:8:',\n]",
      },
    ],
  };
}

function sampleReportView() {
  return {
    jobId: "42",
    runId: "99",
    target: "mutants-workspace",
    incomplete: false,
    offset: 0,
    shardIndex: 0,
    shardCount: 4,
    details: {
      caught: 120n,
      survivorsTruncated: false,
      missed: 3n,
      timeout: 0n,
      unviable: 4n,
      total: 127n,
      newlyMissed: 1n,
      previousRunId: 98n,
      actionableSurvivors: 2n,
      cosmeticSurvivors: 1n,
      survivors: [],
      actionableClusters: [
        {
          package: "auth",
          file: "auth/src/verify.rs",
          functionName: "verify_token",
          survivorCount: 2,
          newlyMissedCount: 1,
          priorityTier: 3,
          priorityScore: 95,
          cosmetic: false,
          cosmeticReasons: [],
          mutantKinds: [{ kind: "Negation", count: 2 }],
          sampleDiffs: ["-  if !sig.is_valid() {\n+  if sig.is_valid() {"],
          exclusion: {
            excludeRe: "^auth/src/verify\\.rs:.*verify_token",
            mutantsTomlSnippet: "exclude_re = [\n  '^auth/src/verify\\.rs:.*verify_token',\n]",
            skipAttributeSnippet: "#[mutants::skip]",
          },
          mutants: [
            {
              file: "auth/src/verify.rs",
              line: 42,
              column: 8,
              functionName: "verify_token",
              replacement: "delete !",
              diff: "-  if !sig.is_valid() {\n+  if sig.is_valid() {",
              newlyMissed: true,
              package: "auth",
              kind: "Negation",
              excludeRe: "^auth/src/verify\\.rs:42:8:",
              mutantsTomlSnippet: "exclude_re = [\n  '^auth/src/verify\\.rs:42:8:',\n]",
            },
          ],
        },
      ],
      cosmeticClusters: [
        {
          package: "telemetry",
          file: "telemetry/src/fmt.rs",
          functionName: "fmt",
          survivorCount: 1,
          newlyMissedCount: 0,
          priorityTier: 1,
          priorityScore: 5,
          cosmetic: true,
          cosmeticReasons: ["Display/Debug"],
          mutantKinds: [{ kind: "ReturnValue", count: 1 }],
          sampleDiffs: ['-  write!(f, "ok")\n+  Ok(())'],
          exclusion: {
            excludeRe: "^telemetry/src/fmt\\.rs:.*fmt",
            mutantsTomlSnippet: "exclude_re = [\n  '^telemetry/src/fmt\\.rs:.*fmt',\n]",
            skipAttributeSnippet: "#[mutants::skip]",
          },
          mutants: [
            {
              file: "telemetry/src/fmt.rs",
              line: 12,
              column: 5,
              functionName: "fmt",
              replacement: "replace fmt -> Ok(())",
              diff: '-  write!(f, "ok")\n+  Ok(())',
              newlyMissed: false,
              package: "telemetry",
              kind: "ReturnValue",
              cosmeticReason: "Display/Debug",
              excludeRe: "^telemetry/src/fmt\\.rs:12:5:",
              mutantsTomlSnippet: "exclude_re = [\n  '^telemetry/src/fmt\\.rs:12:5:',\n]",
            },
          ],
        },
      ],
    },
  };
}

describe("priorityTierName", () => {
  it("maps every MutationPriorityTier member, undefined, and unknown values", () => {
    const { MutationPriorityTier } = runsProto;
    /**
     * @type {ReadonlyArray<[
     *   import("../src/lib/proto/garimpo/v1/runs").MutationPriorityTier,
     *   import("../src/lib/mutants").PriorityTierName,
     * ]>}
     */
    const cases = [
      [MutationPriorityTier.UNSPECIFIED, "standard"],
      [MutationPriorityTier.STANDARD, "standard"],
      [MutationPriorityTier.CORE, "core"],
      [MutationPriorityTier.SECURITY, "security"],
      [MutationPriorityTier.CONFIGURED, "configured"],
    ];

    const numericValues = Object.values(MutationPriorityTier).filter(
      (value) => typeof value === "number",
    );
    assert.deepEqual(
      cases.map(([tier]) => tier).sort((a, b) => a - b),
      numericValues.sort((a, b) => a - b),
    );

    for (const [tier, expected] of cases) {
      assert.equal(mutantsLib.priorityTierName(tier), expected);
    }
    assert.equal(mutantsLib.priorityTierName(undefined), "standard");
    assert.equal(
      mutantsLib.priorityTierName(
        /** @type {import("../src/lib/proto/garimpo/v1/runs").MutationPriorityTier} */ (99),
      ),
      "standard",
    );
  });
});

describe("mutant cluster filter helpers", () => {
  it("filters clusters by priority tier and newly-missed toggle", () => {
    const configuredNew = sampleCluster({
      id: "c1",
      priorityTier: "configured",
      newlyMissedCount: 2,
    });
    const securityOld = sampleCluster({
      id: "c2",
      priorityTier: "security",
      newlyMissedCount: 0,
    });
    const coreNew = sampleCluster({
      id: "c3",
      priorityTier: "core",
      newlyMissedCount: 1,
    });
    const cosmeticStandard = sampleCluster({
      id: "c4",
      priorityTier: "standard",
      newlyMissedCount: 0,
      cosmetic: true,
    });

    const resolved = {
      actionable: [configuredNew, securityOld, coreNew],
      cosmetic: [cosmeticStandard],
      actionableCount: 6,
      cosmeticCount: 2,
    };

    assert.equal(mutantsLib.priorityTierFilterLabel("all"), "All priorities");
    assert.equal(mutantsLib.priorityTierFilterLabel("configured"), "Configured priority");
    assert.equal(mutantsLib.priorityTierFilterLabel("security"), "Security");

    const all = mutantsLib.filterMutationClusters(
      resolved,
      mutantsLib.DEFAULT_MUTANT_CLUSTER_FILTER,
    );
    assert.equal(all.visibleClusterCount, 4);
    assert.equal(all.totalClusterCount, 4);
    assert.equal(all.hasActiveFilter, false);

    const securityOnly = mutantsLib.filterMutationClusters(resolved, {
      priorityTier: "security",
      newlyMissedOnly: false,
    });
    assert.deepEqual(
      securityOnly.actionable.map((c) => c.id),
      ["c2"],
    );
    assert.equal(securityOnly.cosmetic.length, 0);
    assert.equal(securityOnly.visibleClusterCount, 1);
    assert.equal(securityOnly.totalClusterCount, 4);
    assert.equal(securityOnly.hasActiveFilter, true);

    const newlyMissedOnly = mutantsLib.filterMutationClusters(resolved, {
      priorityTier: "all",
      newlyMissedOnly: true,
    });
    assert.deepEqual(
      newlyMissedOnly.actionable.map((c) => c.id),
      ["c1", "c3"],
    );
    assert.equal(newlyMissedOnly.visibleClusterCount, 2);

    const emptyMatch = mutantsLib.filterMutationClusters(resolved, {
      priorityTier: "security",
      newlyMissedOnly: true,
    });
    assert.equal(emptyMatch.visibleClusterCount, 0);
    assert.equal(emptyMatch.totalClusterCount, 4);
    assert.equal(emptyMatch.hasActiveFilter, true);
  });
});

describe("buildClusterInsightDraft", () => {
  it("formats a project-scoped mutation_cluster_survivors draft with diff and counts", () => {
    const cluster = sampleCluster();
    const draft = mutantsLib.buildClusterInsightDraft(cluster, "mutants-workspace");

    assert.equal(draft.metric, "mutation_cluster_survivors");
    assert.equal(draft.scope, "project");
    assert.equal(draft.title, "Kill 2 survivors in auth/src/verify.rs::verify_token");
    assert.match(draft.action, /Package: auth/);
    assert.match(draft.action, /Target: mutants-workspace/);
    assert.match(draft.action, /Priority: Security/);
    assert.match(draft.action, /1 newly missed/);
    assert.match(draft.action, /Sample diff:/);
    assert.match(draft.action, /if sig\.is_valid\(\)/);
  });

  it("clamps long UTF-8 titles and actions to server byte limits", () => {
    const longFile = `pkg/${"é".repeat(120)}.rs`;
    const longDiff = `-${"λ".repeat(700)}\n+${"λ".repeat(700)}`;
    const cluster = sampleCluster({
      file: longFile,
      functionName: "very_long_function_name",
      survivorCount: 1,
      sampleDiffs: [longDiff],
    });
    const draft = mutantsLib.buildClusterInsightDraft(cluster);

    assert.ok(Buffer.byteLength(draft.title, "utf8") <= 200);
    assert.ok(Buffer.byteLength(draft.action, "utf8") <= 1024);
    assert.ok(draft.title.endsWith("…"));
    assert.ok(draft.action.endsWith("…"));
  });

  it("sanitizes control chars and falls back to mutant diffs when sampleDiffs is empty", () => {
    const cluster = sampleCluster({
      file: "auth/src/\tverify.rs",
      functionName: "verify_\ntoken",
      sampleDiffs: [],
      mutants: [
        {
          file: "auth/src/verify.rs",
          line: 42,
          column: 8,
          functionName: "verify_token",
          replacement: "delete !",
          diff: "-  if !ok {\r\n+  if ok {\r\x1b[31m}",
          newlyMissed: true,
          packageName: "auth",
          kind: "Negation",
          cosmeticReason: null,
          excludeRe: "^auth/src/verify\\.rs:42:8:",
          mutantsTomlSnippet: "exclude_re = [\n  '^auth/src/verify\\.rs:42:8:',\n]",
        },
      ],
    });
    const draft = mutantsLib.buildClusterInsightDraft(cluster, "mutants\tworkspace");

    assert.doesNotMatch(draft.title, /[\u0000-\u001f\u007f]/);
    assert.doesNotMatch(draft.action, /[\u0000-\u0008\u000b-\u001f\u007f]/);
    assert.match(draft.action, /Sample diff:\n- {2}if !ok \{\n\+ {2}if ok \{/);

    const form = new FormData();
    form.set("projectSlug", "garimpo");
    form.set("metric", draft.metric);
    form.set("scope", draft.scope);
    form.set("title", draft.title);
    form.set("action", draft.action);
    const parsed = insightsServer.parseCreateInsightForm(form, { pinnedProjectSlug: "garimpo" });
    assert.equal(parsed.ok, true);
  });
});

describe("parseCreateInsightForm", () => {
  it("accepts mutation_cluster_survivors with project scope and pinnedProjectSlug", () => {
    const form = new FormData();
    form.set("metric", "mutation_cluster_survivors");
    form.set("scope", "project");
    form.set("title", "Kill 2 survivors in auth/src/verify.rs::verify_token");
    form.set("action", "Add regression tests for verify_token.");

    const parsed = insightsServer.parseCreateInsightForm(form, { pinnedProjectSlug: "garimpo" });
    assert.equal(parsed.ok, true);
    if (parsed.ok) {
      assert.equal(parsed.input.projectSlug, "garimpo");
      assert.equal(parsed.input.target.metric, "mutation_cluster_survivors");
      assert.deepEqual(parsed.input.target.scope, { kind: "project" });
      assert.equal(parsed.input.baselineDays, 30);
      assert.equal(parsed.input.thresholdRatio, 0.1);
    }
  });

  it("rejects projectSlug tampering when pinnedProjectSlug is set", () => {
    const form = new FormData();
    form.set("projectSlug", "other-project");
    form.set("metric", "mutation_cluster_survivors");
    form.set("scope", "project");
    form.set("title", "Kill survivors");
    form.set("action", "Add tests");

    const parsed = insightsServer.parseCreateInsightForm(form, { pinnedProjectSlug: "garimpo" });
    assert.equal(parsed.ok, false);
    if (!parsed.ok) {
      assert.equal(parsed.problem, "Submitted project does not match this page.");
    }
  });

  it("rejects disallowed control characters in title and action", () => {
    const form = new FormData();
    form.set("projectSlug", "garimpo");
    form.set("metric", "mutation_cluster_survivors");
    form.set("scope", "project");
    form.set("title", "Kill\tsurvivors");
    form.set("action", "Add tests\x1b[31m");

    const parsed = insightsServer.parseCreateInsightForm(form);
    assert.equal(parsed.ok, false);
    if (!parsed.ok) {
      assert.equal(parsed.fieldErrors.title, "Title must not contain control characters.");
      assert.equal(
        parsed.fieldErrors.action,
        "Planned action contains disallowed control characters.",
      );
    }
  });

  it("rejects incompatible scope for mutation_cluster_survivors", () => {
    const form = new FormData();
    form.set("projectSlug", "garimpo");
    form.set("metric", "mutation_cluster_survivors");
    form.set("scope", "check:clippy");
    form.set("title", "Kill survivors");
    form.set("action", "Add tests");

    const parsed = insightsServer.parseCreateInsightForm(form);
    assert.equal(parsed.ok, false);
    if (!parsed.ok) {
      assert.equal(parsed.fieldErrors.scope, "Selected scope is not compatible with this metric.");
    }
  });
});

describe("MutationReport and project mutants page SSR", () => {
  it("shows survivors from earlier shards even if this job missed none", () => {
    const report = sampleReportView();
    report.details.missed = 0n;
    report.details.newlyMissed = 0n;
    report.details.total = 124n;
    report.details.survivorsTruncated = true;
    const { body } = render(mutationReportComponent, { props: { report, projectPage: true } });
    assert.match(body, /124 \/ 124 tested/);
    assert.match(body, /also include survivors from earlier shards/);
    assert.match(body, /report reached its limit/);
    assert.match(body, /verify_token/);
    assert.doesNotMatch(body, /No survivors/);
  });

  it("renders inline diffs, flat disclosures, header copy actions, and filters", () => {
    const report = sampleReportView();
    const { body } = render(mutationReportComponent, {
      props: { report, projectPage: true },
    });

    assert.match(body, /Sample diff preview/);
    assert.match(body, /if sig\.is_valid\(\)/);
    assert.match(body, /border-category-border/);
    assert.match(body, /bg-category-bg/);
    assert.match(body, /text-category-text/);
    assert.match(body, /All priorities/);
    assert.match(body, /Configured priority/);
    assert.match(body, /role="group"[^>]*aria-labelledby="[^"]+-label"/);
    assert.match(body, /role="group"[^>]*class="[^"]*\bflex-wrap\b[^"]*"/);
    assert.doesNotMatch(body, /\bgrid-cols-5\b/);
    assert.match(body, /Filter clusters by priority tier/);
    assert.match(body, /<button[^>]*aria-pressed="false"[^>]*>[\s\S]*?Newly missed only/);
    assert.match(body, /Showing 2 of 2\s+clusters/);

    const detailsOpenCount = (body.match(/<details\b/g) ?? []).length;
    assert.equal(detailsOpenCount, 2, "expected exactly one <details> per cluster with no nesting");

    const copyTomlButtons = (
      body.match(/>(?:<!---->)?Copy \.cargo\/mutants\.toml(?:<!---->)?<\/button>/g) ?? []
    ).length;
    const copySkipButtons = (
      body.match(/>(?:<!---->)?Copy #\[mutants::skip\](?:<!---->)?<\/button>/g) ?? []
    ).length;
    assert.equal(copyTomlButtons, 2);
    assert.equal(copySkipButtons, 2);

    assert.doesNotMatch(
      body,
      /Create insight/,
      "MutationReport stays backward-compatible when onCreateInsight is omitted",
    );
  });

  it("renders Create insight button when onCreateInsight callback is passed", () => {
    const report = sampleReportView();
    const { body } = render(mutationReportComponent, {
      props: {
        report,
        projectPage: true,
        onCreateInsight: () => {},
      },
    });
    assert.match(body, /Create insight/);
  });

  it("prefills CreateInsightDrawer with initial values, allowedMetrics, and formAction", () => {
    const { body } = render(createInsightDrawerComponent, {
      props: {
        projectSlug: "garimpo",
        checkNames: [],
        machineNames: [],
        allowedMetrics: ["mutation_cluster_survivors"],
        initialMetric: "mutation_cluster_survivors",
        initialScope: "project",
        initialTitle: "Kill 2 survivors in auth/src/verify.rs::verify_token",
        initialAction: "Add unit tests for signature verification.",
        formAction: "?/createInsight",
        onclose: () => {},
      },
    });
    assert.match(body, /action="\?\/createInsight"/);
    assert.match(body, /Kill 2 survivors in auth\/src\/verify\.rs::verify_token/);
    assert.match(body, /Add unit tests for signature verification\./);
    assert.match(body, /Mutation cluster survivors/);
    assert.doesNotMatch(body, /Worker utilisation/);
  });

  it("renders mutation insights header link and success banner on project mutants page", () => {
    const report = sampleReportView();
    const { body } = render(projectMutantsPage, {
      props: {
        data: {
          project: {
            id: "1",
            publicId: "proj_1",
            slug: "garimpo",
            repository: "lorenzolfm/garimpo",
            visibility: "public",
            defaultBranch: "main",
            enabled: true,
            mode: "active",
          },
          fuzzTargetCount: 0,
          unacknowledgedCrashCount: 0,
          pageTitle: "garimpo · Mutants",
          targets: [
            {
              publicId: "tgt_1",
              name: "mutants-paused",
              enabled: false,
              cpuMillicores: 2000,
              memoryMib: 4096,
              timeoutSeconds: 1800,
              admissibility: {
                status: "inadmissible",
                reason: "Requires 8192 MiB RAM, exceeding batch lane limit.",
              },
            },
          ],
          reports: [report],
          schedules: [],
        },
        form: {
          action: "createInsight",
          created: {
            id: "501",
            projectId: "1",
            metric: "mutation_cluster_survivors",
            scope: { kind: "project" },
            title: "Kill 2 survivors in auth/src/verify.rs::verify_token",
            action: "Add regression tests.",
            baselineValue: 2,
            baselineWindowStart: null,
            baselineWindowEnd: null,
            baselineSampleCount: 1,
            thresholdRatio: 0.1,
            reflectWindowDays: 7,
            reflectMinRuns: 50,
            createdAt: "2026-12-17T00:00:00.000Z",
            updatedAt: "2026-12-17T00:00:00.000Z",
            state: "open",
            githubIssueNumber: null,
          },
        },
      },
    });

    assert.match(
      body,
      new RegExp(
        '<span[^>]*class="[^"]*\\brounded-full\\b[^"]*\\bbg-status-neutral-bg\\b[^"]*"[^>]*>' +
          "[\\s\\S]*?>disabled</span></span>",
      ),
    );
    assert.match(body, />not admissible<\/span>/);
    assert.doesNotMatch(body, /title="Requires 8192 MiB RAM/);
    assert.match(body, /Requires 8192 MiB RAM, exceeding batch lane limit\./);
    assert.match(
      body,
      new RegExp(
        '<a[^>]*href="/inbox\\?project=garimpo&amp;kind=insight"[^>]*' +
          'class="(?!(?:[^"]*\\s)?min-h-9(?:\\s|"))[^"]*\\brounded-control\\b' +
          '[^"]*\\bbg-surface-subtle\\b[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-9\\b[^"]*"[^>]*>' +
          "(?:<!--.*?-->|\\s)*CI insights in the inbox →(?:<!--.*?-->|\\s)*</a>",
      ),
    );
    assert.match(
      body,
      new RegExp(
        '<a[^>]*href="/schedule\\?project=garimpo&amp;kind=mutation"[^>]*' +
          'class="(?!(?:[^"]*\\s)?min-h-9(?:\\s|"))[^"]*\\brounded-control\\b' +
          '[^"]*\\bbg-accent\\b[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-9\\b[^"]*"[^>]*>' +
          "[\\s\\S]*?Book a mutation slot",
      ),
    );
    assert.match(body, /Insight added/);
    assert.match(body, /href="\/inbox\/insight\/501"[^>]*>[\s\S]*?Open the insight →/);
    assert.match(body, /Create insight/);
  });

  it("renders item-specific aria-labels and dynamic heading levels", () => {
    const report = sampleReportView();

    const projectBody = render(mutationReportComponent, {
      props: {
        report,
        projectPage: true,
        onCreateInsight: () => {},
      },
    }).body;
    assert.match(projectBody, /<h3[^>]*>\s*mutants-workspace\s*(?:<!---->)?<\/h3>/);
    assert.match(projectBody, /<h4[^>]*>\s*Surviving mutant clusters\s*(?:<!---->)?<\/h4>/);
    assert.match(
      projectBody,
      /<h5[^>]*>\s*Likely cosmetic \/ review for exclusion \(1\)\s*(?:<!---->)?<\/h5>/,
    );
    assert.match(
      projectBody,
      /aria-label="Copy \.cargo\/mutants\.toml exclusion for auth\/src\/verify\.rs::verify_token"/,
    );
    assert.match(
      projectBody,
      /aria-label="Copy #\[mutants::skip\] attribute for auth\/src\/verify\.rs::verify_token"/,
    );
    assert.match(
      projectBody,
      /aria-label="Create insight for auth\/src\/verify\.rs::verify_token"/,
    );
    assert.match(projectBody, /aria-label="Copy mutant exclude_re for auth\/src\/verify\.rs:42:8"/);
    assert.match(
      projectBody,
      /aria-label="Copy mutant exclude_re for telemetry\/src\/fmt\.rs:12:5"/,
    );

    const runBody = render(mutationReportComponent, {
      props: {
        report,
        projectPage: false,
      },
    }).body;
    assert.match(runBody, /<h2[^>]*>\s*mutants-workspace\s*(?:<!---->)?<\/h2>/);
    assert.match(runBody, /<h3[^>]*>\s*Surviving mutant clusters\s*(?:<!---->)?<\/h3>/);
    assert.match(
      runBody,
      /<h4[^>]*>\s*Likely cosmetic \/ review for exclusion \(1\)\s*(?:<!---->)?<\/h4>/,
    );
  });

  it("formats cluster headings, mutant locations, and unique scroll region labels", () => {
    assert.equal(
      mutantsLib.formatClusterHeading("auth/src/verify.rs", "verify_token"),
      "auth/src/verify.rs::verify_token",
    );
    assert.equal(
      mutantsLib.formatClusterHeading("telemetry/src/fmt.rs", ""),
      "telemetry/src/fmt.rs",
    );
    assert.equal(mutantsLib.formatClusterHeading("   ", "verify_token"), "verify_token");
    assert.equal(mutantsLib.formatClusterHeading(" \n\t ", "  "), "");

    assert.equal(
      mutantsLib.formatMutantLocation("auth/src/verify.rs", 42, 8),
      "auth/src/verify.rs:42:8",
    );
    assert.equal(mutantsLib.formatMutantLocation("  ", 42, 8), "line 42, column 8");
    assert.throws(
      () => mutantsLib.formatMutantLocation("auth/src/verify.rs", -1, 8),
      /invalid mutant line/,
    );
    assert.throws(
      () => mutantsLib.formatMutantLocation("auth/src/verify.rs", 42, Number.NaN),
      /invalid mutant column/,
    );

    assert.equal(
      mutantsLib.formatMutationScrollRegionLabel({
        kind: "sample_diff",
        clusterLabel: "auth/src/verify.rs::verify_token",
        cosmetic: false,
      }),
      "Sample diff preview for auth/src/verify.rs::verify_token",
    );
    assert.equal(
      mutantsLib.formatMutationScrollRegionLabel({
        kind: "sample_diff",
        clusterLabel: "auth/src/verify.rs::verify_token",
        cosmetic: true,
      }),
      "Sample diff preview for auth/src/verify.rs::verify_token (likely cosmetic)",
    );
    assert.equal(
      mutantsLib.formatMutationScrollRegionLabel({
        kind: "sample_diff",
        clusterLabel: "  \t ",
        cosmetic: false,
      }),
      "Sample diff preview",
    );
    assert.equal(
      mutantsLib.formatMutationScrollRegionLabel({
        kind: "exclusion_preview",
        clusterLabel: "",
        cosmetic: true,
      }),
      ".cargo/mutants.toml exclusion preview (likely cosmetic)",
    );
    assert.equal(
      mutantsLib.formatMutationScrollRegionLabel({
        kind: "mutant_diff",
        location: "auth/src/verify.rs:42:8",
        disambiguator: "delete\n!",
      }),
      "Mutant diff for auth/src/verify.rs:42:8 (delete !)",
    );
    assert.throws(
      () =>
        mutantsLib.formatMutationScrollRegionLabel(/** @type {any} */ ({ kind: "unknown_region" })),
      /MutationScrollRegion/,
    );

    assert.deepEqual(
      mutantsLib.resolveMutantDiffLabels([
        { file: "auth/src/verify.rs", line: 42, column: 8, replacement: "delete !" },
        { file: "auth/src/verify.rs", line: 42, column: 8, replacement: "replace with true" },
        { file: "auth/src/verify.rs", line: 50, column: 3, replacement: "delete !" },
      ]),
      [
        "Mutant diff for auth/src/verify.rs:42:8 (delete !)",
        "Mutant diff for auth/src/verify.rs:42:8 (replace with true)",
        "Mutant diff for auth/src/verify.rs:50:3",
      ],
    );
    assert.deepEqual(
      mutantsLib.resolveMutantDiffLabels([
        { file: "auth/src/verify.rs", line: 42, column: 8, replacement: "delete !" },
        { file: "auth/src/verify.rs", line: 42, column: 8, replacement: "delete !" },
        { file: "auth/src/verify.rs", line: 42, column: 8, replacement: "" },
      ]),
      [
        "Mutant diff for auth/src/verify.rs:42:8 (delete !, #1)",
        "Mutant diff for auth/src/verify.rs:42:8 (delete !, #2)",
        "Mutant diff for auth/src/verify.rs:42:8 (#3)",
      ],
    );
    assert.throws(
      () =>
        mutantsLib.resolveMutantDiffLabels(
          Array.from({ length: mutantsLib.CLUSTER_MUTANTS_DISPLAY_MAX + 1 }, (_, i) => ({
            file: "a.rs",
            line: i,
            column: 1,
            replacement: "",
          })),
        ),
      /exceeds/,
    );
  });

  it("renders focusable scroll regions, 44px mobile touch targets, and tabular-nums", () => {
    const base = sampleReportView();
    const report = {
      ...base,
      offset: 10,
      details: {
        ...base.details,
        nextOffset: 20,
        actionableClusters: [
          {
            ...base.details.actionableClusters[0],
            mutants: [
              base.details.actionableClusters[0].mutants[0],
              {
                ...base.details.actionableClusters[0].mutants[0],
                replacement: "replace with true",
                diff: "-  if !sig.is_valid() {\n+  if true {",
              },
            ],
          },
        ],
        cosmeticClusters: [
          {
            ...base.details.cosmeticClusters[0],
            functionName: "",
          },
        ],
      },
    };

    const { body } = render(mutationReportComponent, {
      props: { report, projectPage: true },
    });

    const preTags = [...body.matchAll(/<pre\b[^>]*>/g)].map((match) => match[0]);
    assert.equal(
      preTags.length,
      7,
      "expected 7 scrollable <pre> blocks across actionable (2 mutants) and cosmetic (1 mutant)",
    );
    const ariaLabels = [];
    for (const tag of preTags) {
      assert.match(tag, /\btabindex="0"/);
      assert.match(tag, /\brole="region"/);
      assert.match(tag, /\bfocus-visible:-outline-offset-2\b/);
      const labelMatch = tag.match(/\baria-label="([^"]+)"/);
      assert.ok(
        labelMatch && labelMatch[1].trim().length > 0,
        `expected non-empty aria-label: ${tag}`,
      );
      ariaLabels.push(labelMatch[1]);
    }
    assert.equal(
      new Set(ariaLabels).size,
      ariaLabels.length,
      `expected distinct aria-labels across all <pre> regions, got: ${ariaLabels.join(", ")}`,
    );
    assert.ok(ariaLabels.includes("Sample diff preview for auth/src/verify.rs::verify_token"));
    assert.ok(ariaLabels.includes("Mutant diff for auth/src/verify.rs:42:8 (delete !)"));
    assert.ok(ariaLabels.includes("Mutant diff for auth/src/verify.rs:42:8 (replace with true)"));
    assert.ok(
      ariaLabels.includes(
        ".cargo/mutants.toml exclusion preview for auth/src/verify.rs::verify_token",
      ),
    );
    assert.ok(
      ariaLabels.includes("Sample diff preview for telemetry/src/fmt.rs (likely cosmetic)"),
    );
    assert.ok(ariaLabels.includes("Mutant diff for telemetry/src/fmt.rs:12:5"));
    assert.ok(
      ariaLabels.includes(
        ".cargo/mutants.toml exclusion preview for telemetry/src/fmt.rs (likely cosmetic)",
      ),
    );

    const summaryBlocks = [...body.matchAll(/<summary\b([^>]*)>([\s\S]*?)<\/summary>/g)];
    assert.equal(summaryBlocks.length, 2);
    for (const [, attrs, innerHtml] of summaryBlocks) {
      const classMatch = attrs.match(/\bclass="([^"]*)"/);
      assert.ok(classMatch !== null, `expected class attribute on <summary>: ${attrs}`);
      const decodedClasses = classMatch[1].replaceAll("&amp;", "&");
      const tokens = new Set(decodedClasses.trim().split(/\s+/));
      for (const requiredClass of [
        "flex",
        "min-h-11",
        "list-none",
        "items-center",
        "justify-between",
        "rounded-control",
        "focus-visible:-outline-offset-2",
        "sm:min-h-9",
        "[&::-webkit-details-marker]:hidden",
      ]) {
        assert.ok(
          tokens.has(requiredClass),
          `expected <summary> class ${requiredClass} in "${decodedClasses}"`,
        );
      }
      assert.equal(
        tokens.has("focus-visible:outline-fg-primary"),
        false,
        "<summary> must not override app.css forced-colors Highlight focus outline",
      );
      assert.match(innerHtml, /<span\b[^>]*class="[^"]*\btabular-nums\b[^"]*"[^>]*>/);
      assert.match(innerHtml, /<svg\b[\s\S]*?aria-hidden="true"/);
      assert.match(innerHtml, /in-\[details\[open\](?:>|&gt;)summary\]:rotate-180/);
    }

    /**
     * @param {string} html
     * @param {string} expectedHref
     * @param {string} expectedText
     * @param {readonly string[]} expectedClasses
     */
    function assertTouchLink(html, expectedHref, expectedText, expectedClasses) {
      const links = [...html.matchAll(/<a\b([^>]*)>([\s\S]*?)<\/a>/g)];
      const matching = links.filter(([, attrs, inner]) => {
        const hrefMatch = attrs.match(/\bhref="([^"]*)"/);
        const text = inner
          .replace(/<!--[\s\S]*?-->/g, "")
          .replace(/<[^>]+>/g, "")
          .replace(/\s+/g, " ")
          .trim();
        return hrefMatch?.[1] === expectedHref && text === expectedText;
      });
      assert.equal(
        matching.length,
        1,
        `expected 1 link with href="${expectedHref}" and text "${expectedText}", ` +
          `found ${matching.length}`,
      );
      const classMatch = matching[0][1].match(/\bclass="([^"]*)"/);
      assert.ok(classMatch !== null, `expected class attribute on link "${expectedText}"`);
      const tokens = new Set(classMatch[1].trim().split(/\s+/));
      for (const token of expectedClasses) {
        assert.ok(
          tokens.has(token),
          `expected class "${token}" on link "${expectedText}", got "${classMatch[1]}"`,
        );
      }
    }

    const baseTouchClasses = ["inline-flex", "min-h-11", "items-center", "sm:min-h-0"];
    assertTouchLink(body, "/runs/99?mutants=42#mutants-42", "Run #99", [
      ...baseTouchClasses,
      "min-w-11",
      "sm:min-w-0",
      "tabular-nums",
    ]);
    assertTouchLink(body, "/runs/98", "1 new since run #98", [...baseTouchClasses, "tabular-nums"]);
    assertTouchLink(body, "?mutants=42#mutants-42", "First page", baseTouchClasses);
    assertTouchLink(body, "?mutants=42&amp;offset=20#mutants-42", "Next survivors →", [
      ...baseTouchClasses,
    ]);

    const collapsedBody = render(mutationReportComponent, {
      props: {
        report: { ...sampleReportView(), details: undefined },
        projectPage: true,
      },
    }).body;
    assertTouchLink(collapsedBody, "?mutants=42#mutants-42", "Show report", baseTouchClasses);

    assert.match(body, /<p\b[^>]*class="[^"]*\btabular-nums\b[^"]*"[^>]*>127 \/ 127 tested<\/p>/);
    const kpiDds = [...body.matchAll(/<dd\b[^>]*class="([^"]*)"[^>]*>/g)];
    assert.equal(kpiDds.length, 4);
    for (const match of kpiDds) {
      assert.match(match[1], /\btabular-nums\b/);
    }
    assert.match(
      body,
      new RegExp(
        '<span\\b[^>]*class="[^"]*\\btabular-nums\\b[^"]*"[^>]*>' +
          "\\s*2 actionable · 1 likely cosmetic\\s*</span>",
      ),
    );
    assert.match(
      body,
      new RegExp(
        '<span\\b[^>]*class="[^"]*\\btabular-nums\\b[^"]*"[^>]*aria-live="polite"[^>]*>' +
          "\\s*Showing 2 of 2\\s+clusters\\s*</span>",
      ),
    );
    assert.match(
      body,
      /<span\b[^>]*class="[^"]*\btabular-nums\b[^"]*"[^>]*>\s*2\s+survivors\s*<\/span>/,
    );
    assert.match(body, /<span\b[^>]*class="[^"]*\btabular-nums\b[^"]*"[^>]*>\s*1 new\s*<\/span>/);
    assert.match(
      body,
      /<span\b[^>]*class="[^"]*\btabular-nums\b[^"]*"[^>]*>\s*Negation ×2\s*<\/span>/,
    );
    assert.match(
      body,
      new RegExp(
        '<h5\\b[^>]*class="[^"]*\\btabular-nums\\b[^"]*"[^>]*>' +
          "\\s*Likely cosmetic / review for exclusion \\(1\\)\\s*(?:<!---->)?</h5>",
      ),
    );

    const truncatedClusterBody = render(mutationReportComponent, {
      props: { report: sampleReportView(), projectPage: true },
    }).body;
    assert.match(
      truncatedClusterBody,
      new RegExp(
        '<p\\b[^>]*class="[^"]*\\btabular-nums\\b[^"]*"[^>]*>' +
          "\\s*Showing 1 of 2 survivors in this cluster\\.\\s*</p>",
      ),
    );
  });

  it("pre-fills /schedule links with project and kind=mutation on project mutants page", () => {
    const project = {
      id: "1",
      publicId: "proj_1",
      slug: "garimpo",
      repository: "lorenzolfm/garimpo",
      visibility: "public",
      defaultBranch: "main",
      enabled: true,
      mode: "active",
    };
    const { body } = render(projectMutantsPage, {
      props: {
        data: {
          project,
          fuzzTargetCount: 0,
          unacknowledgedCrashCount: 0,
          pageTitle: "garimpo · Mutants",
          targets: [],
          reports: [],
          schedules: [
            {
              publicId: "sched_1",
              capacityUnit: "builder-1",
              daysOfWeek: [1, 3, 5],
              startMinuteOfDay: 120,
              timeZone: "UTC",
              durationSeconds: 3600,
              enabled: true,
              shardCoverage: null,
            },
          ],
        },
        form: null,
      },
    });

    assert.match(
      body,
      new RegExp(
        'href="/schedule\\?project=garimpo&amp;kind=mutation&amp;book=0"[^>]*>' +
          "\\s*Manage schedule →\\s*</a>",
      ),
    );
    assert.match(
      body,
      /href="\/schedule\?project=garimpo&amp;kind=mutation"[^>]*>Book a mutation slot<\/a>/,
    );
  });

  it("wires Create insight and confirmation banner on /runs/[id] only when project exists", () => {
    const report = sampleReportView();
    const baseData = {
      pageTitle: "Run #99",
      initialJobId: "42",
      mutations: [report],
      stepArtifacts: [],
      mcpActions: [],
      workerNames: {},
      fuzzSummaries: {},
      run: {
        id: "99",
        projectId: "1",
        state: "succeeded",
        refName: "refs/heads/main",
        headSha: "a1b2c3d4e5f60000000000000000000000000000",
        trigger: "push",
        actor: "lorenzo",
        createdAt: "2026-12-17T00:00:00.000Z",
        startedAt: "2026-12-17T00:00:02.000Z",
        finishedAt: "2026-12-17T00:05:00.000Z",
        cancelReason: null,
      },
      jobs: [
        {
          id: "42",
          name: "mutants-workspace",
          kind: "mutation",
          state: "succeeded",
          attempt: 1,
          maxAttempts: 1,
          workerId: null,
          createdAt: "2026-12-17T00:00:00.000Z",
          startedAt: "2026-12-17T00:00:02.000Z",
          finishedAt: "2026-12-17T00:05:00.000Z",
          summary: null,
        },
      ],
    };

    const withProject = render(runDetailPage, {
      props: {
        data: {
          ...baseData,
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
        },
        form: {
          action: "createInsight",
          created: {
            id: "502",
            projectId: "1",
            metric: "mutation_cluster_survivors",
            scope: { kind: "project" },
            title: "Kill 2 survivors in auth/src/verify.rs::verify_token",
            action: "Add regression tests.",
            baselineValue: 2,
            baselineWindowStart: null,
            baselineWindowEnd: null,
            baselineSampleCount: 1,
            thresholdRatio: 0.1,
            reflectWindowDays: 7,
            reflectMinRuns: 50,
            createdAt: "2026-12-17T00:00:00.000Z",
            updatedAt: "2026-12-17T00:00:00.000Z",
            state: "open",
            githubIssueNumber: null,
          },
        },
      },
    }).body;
    assert.match(withProject, /Create insight/);
    assert.match(withProject, /Insight added/);
    assert.match(withProject, /href="\/inbox\/insight\/[1-9][0-9]*"/);

    const withoutProject = render(runDetailPage, {
      props: {
        data: { ...baseData, project: null },
        form: null,
      },
    }).body;
    assert.doesNotMatch(withoutProject, /Create insight/);

    const createdWithoutProject = render(runDetailPage, {
      props: {
        data: { ...baseData, project: null },
        form: {
          action: "createInsight",
          created: {
            id: "504",
            projectId: "1",
            metric: "mutation_cluster_survivors",
            scope: { kind: "project" },
            title: "Kill 2 survivors in auth/src/verify.rs::verify_token",
            action: "Add regression tests.",
            baselineValue: 2,
            baselineWindowStart: null,
            baselineWindowEnd: null,
            baselineSampleCount: 1,
            thresholdRatio: 0.1,
            reflectWindowDays: 7,
            reflectMinRuns: 50,
            createdAt: "2026-12-17T00:00:00.000Z",
            updatedAt: "2026-12-17T00:00:00.000Z",
            state: "open",
            githubIssueNumber: null,
          },
        },
      },
    }).body;
    assert.match(createdWithoutProject, /Insight added/);
    assert.match(createdWithoutProject, /href="\/inbox\/insight\/504"/);
  });

  it("pins /runs/[id] createInsight to run project and rejects invalid responses", async (t) => {
    const { actions } = await vite.ssrLoadModule("/src/routes/runs/[id]/+page.server.ts");
    const { control, GrpcStatus } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { Insight, InsightMetric } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/types.ts",
    );

    /** @type {"ok" | "missing_run" | "wrong_run" | "not_found"} */
    let runMode = "ok";
    /** @type {"ok" | "missing" | "blank_slug"} */
    let projectMode = "ok";
    t.mock.method(
      control(),
      "getRun",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        if (runMode === "not_found") {
          const err = Object.assign(new Error("run not found"), {
            code: GrpcStatus.NOT_FOUND,
            details: "run not found",
          });
          reply(err);
          return;
        }
        if (runMode === "missing_run") {
          reply(null, { jobs: [], mcpActions: [] });
          return;
        }
        const id = runMode === "wrong_run" ? 100n : 99n;
        reply(null, { run: { id, projectId: 7n }, jobs: [], mcpActions: [] });
      },
    );
    t.mock.method(
      control(),
      "listProjects",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        const projects =
          projectMode === "ok"
            ? [{ id: 7n, slug: "garimpo" }]
            : projectMode === "blank_slug"
              ? [{ id: 7n, slug: "   " }]
              : [];
        reply(null, { projects });
      },
    );
    const createRpc = t.mock.method(
      control(),
      "createInsight",
      /** @param {unknown[]} args */ (...args) => {
        const request = /** @type {any} */ (args[0]);
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        reply(null, {
          insight: Insight.create({
            id: 503n,
            projectId: 7n,
            metric: InsightMetric.MUTATION_CLUSTER_SURVIVORS,
            scope: request.scope,
            title: request.title,
            action: request.action,
            lifecycle: { oneofKind: "open", open: {} },
          }),
        });
      },
    );

    const buildRequest = (projectSlug = "garimpo") => {
      const form = new URLSearchParams();
      form.set("projectSlug", projectSlug);
      form.set("metric", "mutation_cluster_survivors");
      form.set("scope", "project");
      form.set("title", "Kill survivors");
      form.set("action", "Add unit tests.");
      return new Request("http://localhost/runs/99?/createInsight", {
        method: "POST",
        body: form,
      });
    };

    const badId = await actions.createInsight({
      params: { id: "not-a-number" },
      request: buildRequest(),
    });
    assert.equal(badId.status, 404);

    const tampered = await actions.createInsight({
      params: { id: "99" },
      request: buildRequest("other-project"),
    });
    assert.equal(tampered.status, 400);
    assert.equal(createRpc.mock.callCount(), 0);

    const ok = await actions.createInsight({
      params: { id: "99" },
      request: buildRequest("garimpo"),
    });
    assert.equal(ok.action, "createInsight");
    assert.equal(ok.created.id, "503");
    assert.equal(createRpc.mock.callCount(), 1);
    assert.equal(createRpc.mock.calls[0].arguments[0].projectSlug, "garimpo");

    projectMode = "missing";
    const deletedProject = await actions.createInsight({
      params: { id: "99" },
      request: buildRequest("garimpo"),
    });
    assert.equal(deletedProject.status, 404);
    assert.equal(createRpc.mock.callCount(), 1);

    projectMode = "blank_slug";
    const blankSlug = await actions.createInsight({
      params: { id: "99" },
      request: buildRequest("attacker-project"),
    });
    assert.equal(blankSlug.status, 502);
    assert.equal(createRpc.mock.callCount(), 1);

    projectMode = "ok";
    runMode = "wrong_run";
    const wrongRun = await actions.createInsight({
      params: { id: "99" },
      request: buildRequest("garimpo"),
    });
    assert.equal(wrongRun.status, 502);
    assert.equal(createRpc.mock.callCount(), 1);

    runMode = "missing_run";
    const missingRun = await actions.createInsight({
      params: { id: "99" },
      request: buildRequest("garimpo"),
    });
    assert.equal(missingRun.status, 502);
    assert.equal(createRpc.mock.callCount(), 1);

    runMode = "not_found";
    const notFound = await actions.createInsight({
      params: { id: "99" },
      request: buildRequest("garimpo"),
    });
    assert.equal(notFound.status, 404);
    assert.equal(createRpc.mock.callCount(), 1);
  });

  it("renders failed last-run reason on the mutation schedule card", () => {
    const report = sampleReportView();
    const refusal =
      "mutation target `garimpo-mutants` batch Job was refused by the cluster " +
      "(HTTP 403 Forbidden): exceeded quota batch-jobs";
    const { body } = render(projectMutantsPage, {
      props: {
        data: {
          project: {
            id: "1",
            publicId: "proj_1",
            slug: "garimpo",
            repository: "lorenzolfm/garimpo",
            visibility: "public",
            defaultBranch: "main",
            enabled: true,
            mode: "active",
          },
          fuzzing: { unacknowledgedCrashes: [] },
          pageTitle: "garimpo · Mutants",
          targets: [],
          reports: [report],
          schedules: [
            {
              publicId: "sched-1",
              projectPublicId: "proj_1",
              projectSlug: "garimpo",
              kind: "mutation",
              capacityUnit: "builder-1",
              daysOfWeek: 127,
              startMinuteOfDay: 120,
              timeZone: "UTC",
              durationSeconds: 3600,
              enabled: true,
              createdAt: null,
              updatedAt: null,
              shardCount: 7,
              nextShard: 1,
              shardCoverage: {
                shardCount: 7,
                nextShard: 1,
                recentSlotsCount: 1,
                coveredShards: [0],
              },
              lastRun: {
                runId: "517",
                runPublicId: "01950000-0000-7000-8000-000000000517",
                state: "failed",
                finishedAt: "2026-12-21T03:00:00.000Z",
                failureReason: refusal,
              },
            },
          ],
        },
        form: null,
      },
    });
    assert.match(body, /href="\/runs\/517"/);
    assert.match(body, /Last scheduled run failed/);
    assert.match(body, /Run #517/);
    assert.match(body, /exceeded quota batch-jobs/);
  });
});

describe("mutationReports server loader", () => {
  it("dispatches visible getMutationReport RPCs concurrently and preserves order", async (t) => {
    const { mutationReports } = await vite.ssrLoadModule("/src/lib/server/mutants.ts");
    const { runs } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { JobState } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");

    const jobs = [101n, 102n, 103n, 104n, 105n, 106n].map((jobId, idx) => ({
      jobId,
      runId: 99n,
      target: `target-${idx + 1}`,
      state: idx === 0 ? JobState.INCOMPLETE : JobState.SUCCEEDED,
      shardIndex: idx,
      shardCount: 6,
    }));

    t.mock.method(
      runs(),
      "listMutationJobs",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        reply(null, { jobs });
      },
    );

    /** @type {Array<{ jobId: bigint; offset: number; reply: (err: null, res: any) => void }>} */
    const pending = [];
    t.mock.method(
      runs(),
      "getMutationReport",
      /** @param {unknown[]} args */ (...args) => {
        const request = /** @type {{ jobId: bigint; offset: number }} */ (args[0]);
        const reply = /** @type {(err: null, res: any) => void} */ (args.at(-1));
        assert.ok(typeof reply === "function");
        pending.push({ jobId: request.jobId, offset: request.offset, reply });
      },
    );

    const url = new URL("http://localhost/projects/garimpo/mutants?mutants=102&offset=25");
    const reportsPromise = mutationReports({ oneofKind: "projectId", projectId: 1n }, url);

    await new Promise((resolve) => setImmediate(resolve));
    assert.equal(
      pending.length,
      4,
      "all 4 visible getMutationReport RPCs must be dispatched concurrently",
    );
    assert.deepEqual(
      pending.map((item) => ({ jobId: item.jobId, offset: item.offset })),
      [
        { jobId: 101n, offset: 0 },
        { jobId: 102n, offset: 25 },
        { jobId: 103n, offset: 0 },
        { jobId: 104n, offset: 0 },
      ],
    );

    for (const item of [...pending].reverse()) {
      item.reply(null, {
        caught: item.jobId,
        missed: 0n,
        timeout: 0n,
        unviable: 0n,
        total: item.jobId,
        newlyMissed: 0n,
        actionableSurvivors: 0n,
        cosmeticSurvivors: 0n,
        survivors: [],
        actionableClusters: [],
        cosmeticClusters: [],
      });
    }

    const reports = await reportsPromise;
    assert.deepEqual(
      reports.map(/** @param {{ jobId: string }} report */ (report) => report.jobId),
      ["101", "102", "103", "104", "105", "106"],
    );
    assert.equal(reports[0].incomplete, true);
    assert.equal(reports[1].offset, 25);
    assert.equal(reports[0].details?.caught, 101n);
    assert.equal(reports[1].details?.caught, 102n);
    assert.equal(reports[2].details?.caught, 103n);
    assert.equal(reports[3].details?.caught, 104n);
    assert.equal(reports[4].details, undefined);
    assert.equal(reports[5].details, undefined);
  });

  it("marks failed mutation reports incomplete when fewer than total ran", async (t) => {
    const { mutationReports } = await vite.ssrLoadModule("/src/lib/server/mutants.ts");
    const { runs } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { JobState } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");

    t.mock.method(
      runs(),
      "listMutationJobs",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        reply(null, {
          jobs: [
            { jobId: 201n, runId: 99n, target: "oom-partial", state: JobState.FAILED },
            { jobId: 202n, runId: 99n, target: "diff-complete", state: JobState.FAILED },
          ],
        });
      },
    );
    t.mock.method(
      runs(),
      "getMutationReport",
      /** @param {unknown[]} args */ (...args) => {
        const request = /** @type {{ jobId: bigint }} */ (args[0]);
        const reply = /** @type {(err: null, res: any) => void} */ (args.at(-1));
        assert.ok(typeof reply === "function");
        if (request.jobId === 201n) {
          reply(null, {
            caught: 0n,
            missed: 42n,
            timeout: 0n,
            unviable: 0n,
            total: 874n,
            newlyMissed: 42n,
            actionableSurvivors: 42n,
            cosmeticSurvivors: 0n,
            survivors: [],
            actionableClusters: [],
            cosmeticClusters: [],
          });
        } else {
          reply(null, {
            caught: 8n,
            missed: 2n,
            timeout: 0n,
            unviable: 0n,
            total: 10n,
            newlyMissed: 2n,
            actionableSurvivors: 2n,
            cosmeticSurvivors: 0n,
            survivors: [],
            actionableClusters: [],
            cosmeticClusters: [],
          });
        }
      },
    );

    const reports = await mutationReports(
      { oneofKind: "projectId", projectId: 1n },
      new URL("http://localhost/projects/garimpo/mutants"),
    );
    assert.equal(reports[0].incomplete, true);
    assert.equal(reports[1].incomplete, false);
  });

  it("validates all job shards before dispatching any getMutationReport RPC", async (t) => {
    const { mutationReports } = await vite.ssrLoadModule("/src/lib/server/mutants.ts");
    const { InvalidResponseError, runs } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { JobState } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");

    t.mock.method(
      runs(),
      "listMutationJobs",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        reply(null, {
          jobs: [
            {
              jobId: 1n,
              runId: 99n,
              target: "target-1",
              state: JobState.SUCCEEDED,
              shardIndex: 0,
              shardCount: 2,
            },
            {
              jobId: 2n,
              runId: 99n,
              target: "target-2",
              state: JobState.SUCCEEDED,
              shardIndex: 2,
              shardCount: 2,
            },
          ],
        });
      },
    );
    const reportRpc = t.mock.method(runs(), "getMutationReport", () => {
      assert.fail("getMutationReport must not be called when shard metadata is invalid");
    });

    await assert.rejects(
      () =>
        mutationReports({ oneofKind: "runId", runId: 99n }, new URL("http://localhost/runs/99")),
      (caught) => caught instanceof InvalidResponseError,
    );
    assert.equal(reportRpc.mock.callCount(), 0);
  });

  it("isolates a failing getMutationReport call without affecting sibling reports", async (t) => {
    const { mutationReports } = await vite.ssrLoadModule("/src/lib/server/mutants.ts");
    const { GrpcStatus, runs } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { JobState } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");

    const consoleError = t.mock.method(console, "error", () => {});
    t.mock.method(
      runs(),
      "listMutationJobs",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        reply(null, {
          jobs: [201n, 202n, 203n].map((jobId, idx) => ({
            jobId,
            runId: 99n,
            target: `target-${idx + 1}`,
            state: JobState.SUCCEEDED,
          })),
        });
      },
    );
    t.mock.method(
      runs(),
      "getMutationReport",
      /** @param {unknown[]} args */ (...args) => {
        const request = /** @type {{ jobId: bigint }} */ (args[0]);
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        if (request.jobId === 202n) {
          reply(
            Object.assign(new Error("report not found"), {
              code: GrpcStatus.NOT_FOUND,
              details: "report not found",
            }),
          );
          return;
        }
        reply(null, {
          caught: request.jobId,
          missed: 0n,
          timeout: 0n,
          unviable: 0n,
          total: request.jobId,
          newlyMissed: 0n,
          actionableSurvivors: 0n,
          cosmeticSurvivors: 0n,
          survivors: [],
          actionableClusters: [],
          cosmeticClusters: [],
        });
      },
    );

    const reports = await mutationReports(
      { oneofKind: "runId", runId: 99n },
      new URL("http://localhost/runs/99"),
    );
    assert.equal(reports.length, 3);
    assert.equal(reports[0].details?.caught, 201n);
    assert.equal(reports[1].details, null);
    assert.equal(reports[2].details?.caught, 203n);
    assert.equal(consoleError.mock.callCount(), 1);
    assert.equal(consoleError.mock.calls[0].arguments[0], "GetMutationReport failed");
    assert.equal(consoleError.mock.calls[0].arguments[1], "202");
  });
});

describe("/runs/[id] server load concurrency", () => {
  it("dispatches mutationReports and listRunStepArtifacts concurrently after getRun", async (t) => {
    const { load } = await vite.ssrLoadModule("/src/routes/runs/[id]/+page.server.ts");
    const { control, runs } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { JobKind, JobState, RunState } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/types.ts",
    );

    t.mock.method(
      control(),
      "getRun",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        reply(null, {
          run: {
            id: 99n,
            publicId: "01950000-0000-7000-8000-000000000099",
            projectId: 7n,
            state: RunState.SUCCEEDED,
            failureCause: 0,
            refName: "refs/heads/main",
            headSha: "a1b2c3d4e5f60000000000000000000000000000",
            actor: "lorenzo",
          },
          jobs: [
            {
              id: 301n,
              publicId: "01950000-0000-7000-8000-000000000301",
              name: "mutants-a",
              kind: JobKind.MUTATION,
              state: JobState.SUCCEEDED,
              failureCause: 0,
              attempt: 1,
              maxAttempts: 1,
              dependsOn: [],
            },
            {
              id: 302n,
              publicId: "01950000-0000-7000-8000-000000000302",
              name: "mutants-b",
              kind: JobKind.MUTATION,
              state: JobState.SUCCEEDED,
              failureCause: 0,
              attempt: 1,
              maxAttempts: 1,
              dependsOn: [],
            },
          ],
          mcpActions: [],
          annotations: [],
        });
      },
    );
    t.mock.method(
      control(),
      "listProjects",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        reply(null, { projects: [] });
      },
    );
    t.mock.method(
      control(),
      "listWorkers",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        reply(null, { workers: [] });
      },
    );
    t.mock.method(
      runs(),
      "getRunFuzzSummary",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        reply(null, { jobs: [] });
      },
    );

    /** @type {Array<(err: null, res: any) => void>} */
    const pendingMutationJobs = [];
    /** @type {Array<(err: null, res: any) => void>} */
    const pendingArtifacts = [];
    /** @type {Array<{ jobId: bigint; reply: (err: null, res: any) => void }>} */
    const pendingReports = [];

    t.mock.method(
      runs(),
      "listMutationJobs",
      /** @param {unknown[]} args */ (...args) => {
        const reply = /** @type {(err: null, res: any) => void} */ (args.at(-1));
        assert.ok(typeof reply === "function");
        pendingMutationJobs.push(reply);
      },
    );
    t.mock.method(
      runs(),
      "listArtifacts",
      /** @param {unknown[]} args */ (...args) => {
        const reply = /** @type {(err: null, res: any) => void} */ (args.at(-1));
        assert.ok(typeof reply === "function");
        pendingArtifacts.push(reply);
      },
    );
    t.mock.method(
      runs(),
      "getMutationReport",
      /** @param {unknown[]} args */ (...args) => {
        const request = /** @type {{ jobId: bigint }} */ (args[0]);
        const reply = /** @type {(err: null, res: any) => void} */ (args.at(-1));
        assert.ok(typeof reply === "function");
        pendingReports.push({ jobId: request.jobId, reply });
      },
    );

    const loadPromise = load({
      params: { id: "99" },
      url: new URL("http://localhost/runs/99"),
    });

    await new Promise((resolve) => setImmediate(resolve));
    assert.equal(pendingMutationJobs.length, 1);
    assert.equal(
      pendingArtifacts.length,
      1,
      "listRunStepArtifacts must start concurrently with mutationReports",
    );

    pendingArtifacts[0](null, {
      artifacts: [
        {
          publicId: "01950000-0000-7000-8000-000000000401",
          jobPublicId: "01950000-0000-7000-8000-000000000301",
          relativePath: "step-artifacts/attempt-1/files/summary.txt",
          metadataJson: "{}",
          sizeBytes: 64n,
          createdAt: undefined,
        },
      ],
    });
    pendingMutationJobs[0](null, {
      jobs: [
        { jobId: 301n, runId: 99n, target: "mutants-a", state: JobState.SUCCEEDED },
        { jobId: 302n, runId: 99n, target: "mutants-b", state: JobState.SUCCEEDED },
      ],
    });

    await new Promise((resolve) => setImmediate(resolve));
    assert.equal(pendingReports.length, 2);
    for (const item of [...pendingReports].reverse()) {
      item.reply(null, {
        caught: item.jobId,
        missed: 0n,
        timeout: 0n,
        unviable: 0n,
        total: item.jobId,
        newlyMissed: 0n,
        actionableSurvivors: 0n,
        cosmeticSurvivors: 0n,
        survivors: [],
        actionableClusters: [],
        cosmeticClusters: [],
      });
    }

    const result = await loadPromise;
    assert.deepEqual(
      result.mutations.map(/** @param {{ jobId: string }} report */ (report) => report.jobId),
      ["301", "302"],
    );
    assert.equal(result.stepArtifacts.length, 1);
    assert.equal(result.stepArtifacts[0].displayPath, "summary.txt");
  });

  it("enforces guards and isolates errors between mutationReports and stepArtifacts", async (t) => {
    const { load } = await vite.ssrLoadModule("/src/routes/runs/[id]/+page.server.ts");
    const { GrpcStatus, control, runs } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { JobKind, JobState, RunState } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/types.ts",
    );

    const consoleError = t.mock.method(console, "error", () => {});

    let hasMutationJob = false;
    let runPublicId = "";
    let failMutations = false;
    let failArtifacts = false;

    t.mock.method(
      control(),
      "getRun",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        reply(null, {
          run: {
            id: 99n,
            publicId: runPublicId,
            projectId: 7n,
            state: RunState.SUCCEEDED,
            failureCause: 0,
            refName: "refs/heads/main",
            headSha: "a1b2c3d4e5f60000000000000000000000000000",
            actor: "lorenzo",
          },
          jobs: [
            {
              id: 401n,
              publicId: "01950000-0000-7000-8000-000000000401",
              name: hasMutationJob ? "mutants" : "build",
              kind: hasMutationJob ? JobKind.MUTATION : JobKind.STEP,
              state: JobState.SUCCEEDED,
              failureCause: 0,
              attempt: 1,
              maxAttempts: 1,
              dependsOn: [],
            },
          ],
          mcpActions: [],
          annotations: [],
        });
      },
    );
    t.mock.method(
      control(),
      "listProjects",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        reply(null, { projects: [] });
      },
    );
    t.mock.method(
      control(),
      "listWorkers",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        reply(null, { workers: [] });
      },
    );
    t.mock.method(
      runs(),
      "getRunFuzzSummary",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        reply(null, { jobs: [] });
      },
    );

    const listMutationJobsMock = t.mock.method(
      runs(),
      "listMutationJobs",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        if (failMutations) {
          reply(
            Object.assign(new Error("mutants unavailable"), {
              code: GrpcStatus.UNAVAILABLE,
              details: "mutants unavailable",
            }),
          );
          return;
        }
        reply(null, {
          jobs: [{ jobId: 401n, runId: 99n, target: "mutants", state: JobState.SUCCEEDED }],
        });
      },
    );
    t.mock.method(
      runs(),
      "getMutationReport",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        reply(null, {
          caught: 5n,
          missed: 0n,
          timeout: 0n,
          unviable: 0n,
          total: 5n,
          newlyMissed: 0n,
          actionableSurvivors: 0n,
          cosmeticSurvivors: 0n,
          survivors: [],
          actionableClusters: [],
          cosmeticClusters: [],
        });
      },
    );
    const listArtifactsMock = t.mock.method(
      runs(),
      "listArtifacts",
      /** @param {unknown[]} args */ (...args) => {
        const reply = args.at(-1);
        assert.ok(typeof reply === "function");
        if (failArtifacts) {
          reply(
            Object.assign(new Error("artifacts unavailable"), {
              code: GrpcStatus.UNAVAILABLE,
              details: "artifacts unavailable",
            }),
          );
          return;
        }
        reply(null, {
          artifacts: [
            {
              publicId: "01950000-0000-7000-8000-000000000501",
              jobPublicId: "01950000-0000-7000-8000-000000000401",
              relativePath: "step-artifacts/attempt-1/files/out.log",
              metadataJson: "{}",
              sizeBytes: 32n,
              createdAt: undefined,
            },
          ],
        });
      },
    );

    const skipped = await load({
      params: { id: "99" },
      url: new URL("http://localhost/runs/99"),
    });
    assert.deepEqual(skipped.mutations, []);
    assert.deepEqual(skipped.stepArtifacts, []);
    assert.equal(listMutationJobsMock.mock.callCount(), 0);
    assert.equal(listArtifactsMock.mock.callCount(), 0);

    hasMutationJob = true;
    runPublicId = "01950000-0000-7000-8000-000000000099";
    failMutations = true;
    failArtifacts = false;
    const mutationsFailed = await load({
      params: { id: "99" },
      url: new URL("http://localhost/runs/99"),
    });
    assert.deepEqual(mutationsFailed.mutations, []);
    assert.equal(mutationsFailed.stepArtifacts.length, 1);

    failMutations = false;
    failArtifacts = true;
    const artifactsFailed = await load({
      params: { id: "99" },
      url: new URL("http://localhost/runs/99"),
    });
    assert.equal(artifactsFailed.mutations.length, 1);
    assert.deepEqual(artifactsFailed.stepArtifacts, []);
    assert.equal(consoleError.mock.callCount(), 2);
    assert.equal(consoleError.mock.calls[0].arguments[0], "ListMutationJobs failed");
    assert.equal(consoleError.mock.calls[1].arguments[0], "ListArtifacts(step_artifact) failed:");
  });
});

describe("Stryker mutation report rendering", () => {
  it("shows stryker badge and hides cargo-mutants exclusion helpers", () => {
    const report = {
      jobId: "77",
      runId: "105",
      target: "frontend-stryker",
      tool: /** @type {const} */ ("stryker"),
      incomplete: false,
      offset: 0,
      shardIndex: null,
      shardCount: null,
      details: {
        tool: runsProto.MutationTool.STRYKER,
        caught: 18n,
        missed: 2n,
        timeout: 0n,
        unviable: 1n,
        total: 21n,
        newlyMissed: 1n,
        actionableSurvivors: 2n,
        cosmeticSurvivors: 0n,
        survivors: [],
        actionableClusters: [
          {
            package: "frontend",
            file: "frontend/src/lib/mutants.ts",
            survivorCount: 2,
            newlyMissedCount: 1,
            priorityTier: 2,
            priorityScore: 16,
            cosmetic: false,
            cosmeticReasons: [],
            mutantKinds: [{ kind: "ArithmeticOperator", count: 2 }],
            sampleDiffs: ["-a + b\n+a - b"],
            mutants: [
              {
                file: "frontend/src/lib/mutants.ts",
                line: 12,
                column: 5,
                replacement: "ArithmeticOperator: replace with -",
                diff: "-a + b\n+a - b",
                newlyMissed: true,
                package: "frontend",
                kind: "ArithmeticOperator",
              },
            ],
          },
        ],
        cosmeticClusters: [],
      },
    };

    const resolved = mutantsLib.resolveMutationClusters(report.details, report.tool);
    assert.equal(resolved.actionable.length, 1);
    assert.equal(resolved.actionable[0].exclusion, null);
    assert.equal(resolved.actionable[0].mutants[0].excludeRe, null);
    assert.equal(resolved.actionable[0].mutants[0].mutantsTomlSnippet, null);

    const unspecifiedDetails = {
      ...report.details,
      tool: runsProto.MutationTool.UNSPECIFIED,
    };
    const resolvedFallback = mutantsLib.resolveMutationClusters(unspecifiedDetails, "stryker");
    assert.equal(resolvedFallback.actionable[0].exclusion, null);

    const { body } = render(mutationReportComponent, { props: { report } });
    assert.match(body, /stryker/);
    assert.doesNotMatch(body, /\.cargo\/mutants\.toml/);
    assert.doesNotMatch(body, /#\[mutants::skip\]/);
    assert.doesNotMatch(body, /Copy mutant exclude_re/);
  });
});
