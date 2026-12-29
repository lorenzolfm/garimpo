import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { after, before, describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const SRC_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../src");
const ITEM_DETAIL = path.join(SRC_DIR, "lib", "components", "inbox", "ItemDetail.svelte");
const SOLUTION_CARD = path.join(SRC_DIR, "lib", "components", "inbox", "SolutionCard.svelte");
const INBOX_DETAIL_PAGE = path.join(SRC_DIR, "routes", "inbox", "[kind]", "[id]", "+page.svelte");
const INBOX_DETAIL_LOAD = path.join(SRC_DIR, "routes", "inbox", "[kind]", "[id]", "+page.ts");
const INBOX_SSR_PANELS = path.join(SRC_DIR, "lib", "inbox-ssr-panels.ts");
const LAZY_DIALOG_FALLBACK = path.join(SRC_DIR, "lib", "components", "LazyDialogFallback.svelte");
const ADMIN_PERMISSIONS_PAGE = path.join(SRC_DIR, "routes", "admin", "permissions", "+page.svelte");

const MATCHES_PER_FILE_MAX = 64;

const INBOX_SPLIT_SPECIFIERS = [
  "$lib/components/StepUpModal.svelte",
  "$lib/components/loops/DesignCanvas.svelte",
  "$lib/components/loops/DesignSystem.svelte",
  "$lib/components/loops/SuggestionEvidence.svelte",
  "$lib/components/inbox/FixPlan.svelte",
  "$lib/components/inbox/FixResult.svelte",
  "$lib/components/inbox/ItemActivity.svelte",
  "$lib/components/inbox/ItemEvidence.svelte",
  "$lib/components/inbox/Runbook.svelte",
  "./FixPlan.svelte",
  "./FixResult.svelte",
  "./ItemActivity.svelte",
  "./ItemEvidence.svelte",
  "./Runbook.svelte",
];

const ITEM_DETAIL_DYNAMIC_IMPORTS = [
  "$lib/components/StepUpModal.svelte",
  "$lib/components/loops/DesignCanvas.svelte",
  "$lib/components/loops/DesignSystem.svelte",
  "$lib/components/loops/SuggestionEvidence.svelte",
  "./FixPlan.svelte",
  "./FixResult.svelte",
  "./ItemActivity.svelte",
  "./ItemEvidence.svelte",
  "./Runbook.svelte",
];

/**
 * Finds static value import or re-export statements targeting any of the given module specifiers,
 * while allowing `import type` and `export type` declarations that TypeScript erases at build time.
 *
 * @param {string} content
 * @param {readonly string[]} specifiers
 * @returns {string[]}
 */
function findStaticValueImports(content, specifiers) {
  assert.equal(typeof content, "string", "content must be a string");
  assert.ok(specifiers.length > 0, "specifiers must be non-empty");

  const escaped = specifiers.map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|");
  const importBindings = "(?:[\\w$]+|\\*\\s*as\\s+[\\w$]+|\\{[^}]*\\})";
  const exportBindings = "(?:\\*(?:\\s*as\\s+[\\w$]+)?|\\{[^}]*\\})";
  const patterns = [
    new RegExp(
      `\\bimport\\s+(?!type\\b)(?:[\\w$]+\\s*,\\s*)?${importBindings}` +
        `\\s*from\\s*["'](${escaped})["']`,
      "g",
    ),
    new RegExp(`\\bimport\\s*["'](${escaped})["']`, "g"),
    new RegExp(`\\bexport\\s+(?!type\\b)${exportBindings}\\s*from\\s*["'](${escaped})["']`, "g"),
  ];
  /** @type {string[]} */
  const matches = [];
  for (const pattern of patterns) {
    for (const match of content.matchAll(pattern)) {
      assert.ok(
        matches.length < MATCHES_PER_FILE_MAX,
        `static import match count exceeded MATCHES_PER_FILE_MAX (${MATCHES_PER_FILE_MAX})`,
      );
      matches.push(match[0]);
    }
  }
  return matches;
}

/**
 * @template T
 */
function createDeferred() {
  /** @type {((value: T) => void) | undefined} */
  let resolve;
  /** @type {((reason?: unknown) => void) | undefined} */
  let reject;
  /** @type {Promise<T>} */
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  assert.ok(resolve !== undefined, "Promise executor must initialize resolve");
  assert.ok(reject !== undefined, "Promise executor must initialize reject");
  return { promise, resolve, reject };
}

function makeBaseItem(overrides = {}) {
  return {
    member: {
      kind: "finding",
      id: "1234567890abcdef",
      title: "Pool exhausted",
      subject: "payroll",
      probe: "db-pool",
      projectSlug: null,
      loopName: null,
      state: "suggested",
      note: null,
      grade: "high",
      reason: "impacts checkout",
      ruledGrade: "high",
      chosenGrade: null,
      startedAt: "2026-12-28T00:00:00.000Z",
      changedAt: "2026-12-28T00:00:00.000Z",
      stoppedAt: null,
      comebacks: 0,
      issueUrl: null,
      recommendedFix: null,
    },
    goal: "Reliability",
    whatIsWrong: null,
    whyItMatters: null,
    noRecommendation: null,
    claims: [],
    sources: [],
    solutions: [
      {
        option: 0,
        title: "Increase pool size",
        summary: "Add 10 connections.",
        isRunbook: false,
        impact: { level: "high", note: "" },
        scope: { level: "low", note: "" },
        risk: { level: "low", note: "" },
        issueTitle: "Increase pool size",
        issueBody: "Details",
        checks: [],
      },
    ],
    chosen: null,
    recommended: 0,
    origin: "model",
    start: {
      kind: "ready",
      ready: {
        verb: "open",
        repository: "acme/ops",
        issueNumber: null,
        labels: ["sentinel"],
        ending: "Filed by garimpo.",
        digest: "5e1ec7ed",
        warning: null,
        fixedText: null,
      },
    },
    sameProblem: [],
    chart: null,
    plan: null,
    fix: null,
    activity: "Seen once.",
    events: [],
    isHearted: false,
    canUnmute: false,
    previous: null,
    next: null,
    coveringFinding: null,
    ...overrides,
  };
}

describe("inbox/[kind]/[id] and admin/permissions code-splitting guards", () => {
  /** @type {import("vite").ViteDevServer | undefined} */
  let vite;
  /** @type {typeof import("svelte/server").render} */
  let render;
  /** @type {typeof import("../src/lib/step-up")} */
  let stepUpLib;
  /** @type {typeof import("../src/lib/components/StepUpModal.svelte")} */
  let stepUpModalMod;
  /** @type {typeof import("../src/lib/lazy-component")} */
  let lazyComponentLib;
  /** @type {typeof import("../src/routes/inbox/[kind]/[id]/+page")} */
  let inboxDetailLoadModule;
  /** @type {import("svelte").Component<any>} */
  let ItemDetail;
  /** @type {import("svelte").Component<any>} */
  let LazyDialogFallback;
  /** @type {import("svelte").Component<any>} */
  let AdminPermissionsPage;

  before(async () => {
    vite = await createServer({
      logLevel: "error",
      server: { middlewareMode: true, hmr: false, ws: false },
      appType: "custom",
    });
    ({ render } = await vite.ssrLoadModule("svelte/server"));
    stepUpLib = /** @type {typeof stepUpLib} */ (await vite.ssrLoadModule("/src/lib/step-up.ts"));
    stepUpModalMod = /** @type {typeof stepUpModalMod} */ (
      await vite.ssrLoadModule("/src/lib/components/StepUpModal.svelte")
    );
    lazyComponentLib = /** @type {typeof lazyComponentLib} */ (
      await vite.ssrLoadModule("/src/lib/lazy-component.ts")
    );
    inboxDetailLoadModule = /** @type {typeof inboxDetailLoadModule} */ (
      await vite.ssrLoadModule("/src/routes/inbox/[kind]/[id]/+page.ts")
    );
    ItemDetail = (await vite.ssrLoadModule("/src/lib/components/inbox/ItemDetail.svelte")).default;
    LazyDialogFallback = (await vite.ssrLoadModule("/src/lib/components/LazyDialogFallback.svelte"))
      .default;
    AdminPermissionsPage = (await vite.ssrLoadModule("/src/routes/admin/permissions/+page.svelte"))
      .default;
  });

  after(async () => {
    if (vite !== undefined) {
      await vite.close();
    }
  });

  it("blocks static value imports of split components in inbox and admin routes", async () => {
    const itemDetailContent = await readFile(ITEM_DETAIL, "utf8");
    const itemDetailViolations = findStaticValueImports(itemDetailContent, INBOX_SPLIT_SPECIFIERS);
    assert.deepEqual(
      itemDetailViolations,
      [],
      "Expected no static value imports of split components in ItemDetail.svelte:\n" +
        itemDetailViolations.join("\n"),
    );
    for (const specifier of ITEM_DETAIL_DYNAMIC_IMPORTS) {
      assert.ok(
        itemDetailContent.includes(`import("${specifier}")`) ||
          itemDetailContent.includes(`import('${specifier}')`),
        `Expected dynamic import() for ${specifier} in ItemDetail.svelte`,
      );
    }
    assert.match(
      itemDetailContent,
      /import\s*\{[^}]*\bStepUpActionError\b[^}]*\}\s*from\s*["']\$lib\/step-up["']/,
      "ItemDetail.svelte must import StepUpActionError from $lib/step-up",
    );
    assert.match(
      itemDetailContent,
      /onDestroy\s*\([\s\S]*?\.dispose\s*\(\s*\)/,
      "ItemDetail.svelte must dispose lazy loaders on unmount",
    );

    const solutionCardContent = await readFile(SOLUTION_CARD, "utf8");
    assert.deepEqual(
      findStaticValueImports(solutionCardContent, INBOX_SPLIT_SPECIFIERS),
      [],
      "SolutionCard.svelte must not statically import Runbook or other split components",
    );

    const inboxPageContent = await readFile(INBOX_DETAIL_PAGE, "utf8");
    assert.deepEqual(
      findStaticValueImports(inboxPageContent, INBOX_SPLIT_SPECIFIERS),
      [],
      "inbox/[kind]/[id]/+page.svelte must not statically import split components",
    );

    const inboxLoadContent = await readFile(INBOX_DETAIL_LOAD, "utf8");
    assert.deepEqual(
      findStaticValueImports(inboxLoadContent, INBOX_SPLIT_SPECIFIERS),
      [],
      "inbox/[kind]/[id]/+page.ts must only dynamically import initial panels",
    );

    const ssrPanelsContent = await readFile(INBOX_SSR_PANELS, "utf8");
    assert.deepEqual(
      findStaticValueImports(ssrPanelsContent, INBOX_SPLIT_SPECIFIERS),
      [],
      "inbox-ssr-panels.ts must not statically import split components",
    );
    assert.match(
      ssrPanelsContent,
      /import\.meta\.env\.SSR/,
      "inbox-ssr-panels.ts must guard SSR preloads behind import.meta.env.SSR",
    );

    const fallbackContent = await readFile(LAZY_DIALOG_FALLBACK, "utf8");
    assert.deepEqual(
      findStaticValueImports(fallbackContent, ["$lib/components/StepUpModal.svelte"]),
      [],
      "LazyDialogFallback.svelte must not statically import StepUpModal.svelte",
    );
    assert.match(
      fallbackContent,
      /\btrapDialogTabKey\b/,
      "LazyDialogFallback.svelte must trap Tab focus inside the modal dialog",
    );

    const adminPageContent = await readFile(ADMIN_PERMISSIONS_PAGE, "utf8");
    assert.deepEqual(
      findStaticValueImports(adminPageContent, ["$lib/components/StepUpModal.svelte"]),
      [],
      "admin/permissions/+page.svelte must not statically import StepUpModal.svelte",
    );
    assert.ok(
      adminPageContent.includes('import("$lib/components/StepUpModal.svelte")'),
      "admin/permissions/+page.svelte must dynamically import StepUpModal.svelte",
    );
    assert.match(
      adminPageContent,
      /import\s*\{[^}]*\bStepUpActionError\b[^}]*\}\s*from\s*["']\$lib\/step-up["']/,
      "admin/permissions/+page.svelte must import StepUpActionError from $lib/step-up",
    );
    assert.doesNotMatch(
      adminPageContent,
      /inbox-ssr-panels/,
      "admin/permissions/+page.svelte must not depend on inbox-ssr-panels",
    );
    assert.match(
      adminPageContent,
      /createLazyComponentController/,
      "admin/permissions/+page.svelte must use createLazyComponentController",
    );
    assert.match(
      adminPageContent,
      /onDestroy\s*\([\s\S]*?stepUpModalLoader\.dispose\s*\(\s*\)/,
      "admin/permissions/+page.svelte must dispose stepUpModalLoader on unmount",
    );
  });

  it("exports StepUpActionError from step-up.ts and re-exports it from StepUpModal", () => {
    assert.equal(stepUpModalMod.StepUpActionError, stepUpLib.StepUpActionError);
    const err = new stepUpLib.StepUpActionError("Denied", "/garimpo.admin.v1.AdminService/Grant");
    assert.ok(err instanceof Error);
    assert.ok(err instanceof stepUpLib.StepUpActionError);
    assert.ok(err instanceof stepUpModalMod.StepUpActionError);
    assert.equal(err.name, "StepUpActionError");
    assert.equal(err.message, "Denied");
    assert.equal(err.requiredPermission, "/garimpo.admin.v1.AdminService/Grant");
  });

  it("preloads only the initially visible inbox panels required by route data", async () => {
    const plainResult = await inboxDetailLoadModule.load(
      /** @type {any} */ ({
        data: {
          item: {
            member: { kind: "finding", id: "1234567890abcdef" },
            plan: null,
            fix: null,
            sources: [],
          },
          suggestion: null,
        },
      }),
    );
    assert.ok(plainResult && "preloadedPanels" in plainResult);
    assert.deepEqual(plainResult.preloadedPanels, {
      designCanvas: null,
      designSystem: null,
      fixPlan: null,
      fixResult: null,
      runbook: null,
    });

    const suggestionWithoutDesign = await inboxDetailLoadModule.load(
      /** @type {any} */ ({
        data: {
          item: {
            member: { kind: "suggestion", id: "01900000-0000-7000-8000-000000000003" },
            plan: null,
            fix: null,
            sources: [],
          },
          suggestion: { design: null },
        },
      }),
    );
    assert.ok(suggestionWithoutDesign && "preloadedPanels" in suggestionWithoutDesign);
    assert.deepEqual(suggestionWithoutDesign.preloadedPanels, {
      designCanvas: null,
      designSystem: null,
      fixPlan: null,
      fixResult: null,
      runbook: null,
    });

    const designResult = await inboxDetailLoadModule.load(
      /** @type {any} */ ({
        data: {
          item: {
            member: { kind: "suggestion", id: "01900000-0000-7000-8000-000000000003" },
            plan: null,
            fix: null,
            sources: [],
          },
          suggestion: { design: { system: {}, versions: [] } },
        },
      }),
    );
    assert.ok(designResult && "preloadedPanels" in designResult);
    assert.equal(typeof designResult.preloadedPanels.designCanvas, "function");
    assert.equal(typeof designResult.preloadedPanels.designSystem, "function");
    assert.equal(designResult.preloadedPanels.fixPlan, null);
    assert.equal(designResult.preloadedPanels.fixResult, null);
    assert.equal(designResult.preloadedPanels.runbook, null);

    const findingWithPanels = await inboxDetailLoadModule.load(
      /** @type {any} */ ({
        data: {
          item: {
            member: { kind: "finding", id: "1234567890abcdef" },
            plan: { digest: "abc", checks: [] },
            fix: { stage: "watching", rows: [], tried: [] },
            sources: [{ id: "runbook", label: "Runbook", text: "1. Check logs." }],
          },
          suggestion: null,
        },
      }),
    );
    assert.ok(findingWithPanels && "preloadedPanels" in findingWithPanels);
    assert.equal(findingWithPanels.preloadedPanels.designCanvas, null);
    assert.equal(findingWithPanels.preloadedPanels.designSystem, null);
    assert.equal(typeof findingWithPanels.preloadedPanels.fixPlan, "function");
    assert.equal(typeof findingWithPanels.preloadedPanels.fixResult, "function");
    assert.equal(typeof findingWithPanels.preloadedPanels.runbook, "function");
  });

  it("renders initial SSR without StepUpModal and preloads visible panels", async () => {
    const emptyPanels = {
      designCanvas: null,
      designSystem: null,
      fixPlan: null,
      fixResult: null,
      runbook: null,
    };

    const { body: inboxBody } = render(ItemDetail, {
      props: {
        item: makeBaseItem(),
        suggestion: null,
        hasFailed: false,
        now: Date.parse("2026-12-28T01:00:00.000Z"),
        passkeyEnrollment: "registered",
        totpEnabled: true,
        preloadedPanels: emptyPanels,
      },
    });

    assert.match(inboxBody, /Pool exhausted/);
    assert.doesNotMatch(inboxBody, /role="dialog"/);
    assert.doesNotMatch(inboxBody, /Verify your identity/);

    const itemWithRunbookAndPlan = makeBaseItem({
      sources: [
        {
          id: "runbook",
          label: "Runbook",
          text: "1. Check pool metrics.",
          technicalDetail: null,
          url: null,
          at: null,
        },
      ],
      plan: {
        digest: "plan-1",
        starts: "After the merge.",
        watchHours: 24,
        watchHoursMin: 1,
        watchHoursMax: 168,
        checksMax: 5,
        checks: [
          {
            title: "Pool saturation",
            role: "problem",
            source: "metrics",
            query: "pool_wait > 5",
            comparison: "above",
            threshold: 5,
            windowMinutes: 15,
            before: null,
          },
        ],
        notes: [],
      },
    });
    const preloaded = await inboxDetailLoadModule.load(
      /** @type {any} */ ({
        data: { item: itemWithRunbookAndPlan, suggestion: null },
      }),
    );
    assert.ok(preloaded && "preloadedPanels" in preloaded);
    const { body: preloadedBody } = render(ItemDetail, {
      props: {
        item: itemWithRunbookAndPlan,
        suggestion: null,
        hasFailed: false,
        now: Date.parse("2026-12-28T01:00:00.000Z"),
        passkeyEnrollment: "registered",
        totpEnabled: true,
        preloadedPanels: preloaded.preloadedPanels,
      },
    });

    assert.match(preloadedBody, /How garimpo checks the fix/);
    assert.match(preloadedBody, /Check pool metrics\./);
    assert.doesNotMatch(preloadedBody, /Loading fix plan/);
    assert.doesNotMatch(preloadedBody, /Loading runbook/);

    const { body: adminBody } = render(AdminPermissionsPage, {
      props: {
        data: {
          selfPublicId: "0195a100-0000-7000-8000-000000000001",
          targetPublicId: "0195a100-0000-7000-8000-000000000001",
          targetValid: true,
          isSelf: true,
          permissions: { status: "ok", items: [], truncated: false },
          passkeyEnrollment: "registered",
          totpEnabled: true,
        },
      },
    });
    assert.doesNotMatch(adminBody, /role="dialog"/);
    assert.doesNotMatch(adminBody, /Confirm Permission Grant/);
  });

  it("renders accessible loading and failed states in LazyDialogFallback", () => {
    const { body: loadingBody } = render(LazyDialogFallback, {
      props: {
        label: "verification dialog",
        mode: "loading",
        onClose: () => {},
        onRetry: () => {},
      },
    });
    assert.match(loadingBody, /role="dialog"/);
    assert.match(loadingBody, /aria-modal="true"/);
    assert.match(loadingBody, /bg-surface-overlay/);
    assert.match(loadingBody, /Loading verification dialog/);
    assert.match(loadingBody, /role="status"/);

    const { body: failedBody } = render(LazyDialogFallback, {
      props: {
        label: "verification dialog",
        mode: "failed",
        onClose: () => {},
        onRetry: () => {},
      },
    });
    assert.match(failedBody, /Could not load verification dialog/);
    assert.match(failedBody, /Retry/);
    assert.match(failedBody, /Close/);
  });

  it("defers openSource focus until ItemEvidence loads and recovers StepUpModal", async () => {
    const itemDetailContent = await readFile(ITEM_DETAIL, "utf8");
    assert.match(
      itemDetailContent,
      /if\s*\(\s*tab\s*===\s*"activity"\s*\)\s*\{\s*itemActivityLoader\.ensure\(\);/,
    );
    assert.match(
      itemDetailContent,
      /if\s*\(\s*tab\s*===\s*"evidence"\s*\)\s*\{\s*itemEvidenceLoader\.ensure\(\);/,
    );
    assert.match(
      itemDetailContent,
      /pendingSourceFocusId\s*=\s*id;[\s\S]*?itemEvidenceLoader\.ensure\(\);/,
    );
    assert.match(
      itemDetailContent,
      /if\s*\(\s*itemEvidenceLoader\.state\.kind\s*!==\s*"loaded"\s*\)\s*\{\s*return;\s*\}/,
    );
    assert.match(itemDetailContent, /onRetry=\{stepUpModalLoader\.retry\}/);
    assert.match(itemDetailContent, /stepUpModalLoader\.resetFailed\(\)/);

    const adminPageContent = await readFile(ADMIN_PERMISSIONS_PAGE, "utf8");
    assert.match(adminPageContent, /onRetry=\{stepUpModalLoader\.retry\}/);
    assert.match(adminPageContent, /stepUpModalLoader\.resetFailed\(\)/);

    const evidenceDeferred = createDeferred();
    /** @type {string[]} */
    const focused = [];
    let pendingSourceFocusId = /** @type {string | null} */ (null);
    const EvidenceStub = () => null;
    const evidenceLoader = lazyComponentLib.createLazyComponentController({
      label: "evidence",
      load: () => evidenceDeferred.promise,
      onStateChange: (next) => {
        if (next.kind === "loaded" && pendingSourceFocusId !== null) {
          focused.push(`source-${pendingSourceFocusId}`);
          pendingSourceFocusId = null;
        }
      },
      onError: () => {},
    });

    pendingSourceFocusId = "e1";
    evidenceLoader.ensure();
    assert.deepEqual(focused, [], "must not focus before ItemEvidence finishes loading");

    evidenceDeferred.resolve({ default: EvidenceStub });
    await new Promise((resolve) => setTimeout(resolve, 0));
    assert.deepEqual(focused, ["source-e1"]);
    evidenceLoader.dispose();

    const failDeferred = createDeferred();
    const retryDeferred = createDeferred();
    let modalAttempts = 0;
    let isModalOpen = true;
    const ModalStub = () => null;
    const modalLoader = lazyComponentLib.createLazyComponentController({
      label: "verification dialog",
      load: () => {
        modalAttempts += 1;
        return modalAttempts === 1 ? failDeferred.promise : retryDeferred.promise;
      },
      onStateChange: (next) => {
        if (!isModalOpen && next.kind === "failed") {
          modalLoader.resetFailed();
        }
      },
      onError: () => {},
    });

    modalLoader.ensure();
    assert.equal(modalLoader.getState().kind, "loading");
    isModalOpen = false;
    failDeferred.reject(new Error("chunk failed while closed"));
    await new Promise((resolve) => setTimeout(resolve, 0));
    assert.equal(modalLoader.getState().kind, "idle");

    isModalOpen = true;
    modalLoader.ensure();
    assert.equal(modalLoader.getState().kind, "loading");
    retryDeferred.resolve({ default: ModalStub });
    await new Promise((resolve) => setTimeout(resolve, 0));
    assert.equal(modalLoader.getState().kind, "loaded");
    modalLoader.dispose();
  });
});
