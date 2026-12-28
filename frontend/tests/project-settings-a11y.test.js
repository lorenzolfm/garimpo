import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

const OBSERVABILITY_PAGE_PATH = new URL(
  "../src/routes/projects/[slug]/observability/+page.svelte",
  import.meta.url,
);
const SECRETS_PAGE_PATH = new URL(
  "../src/routes/projects/[slug]/secrets/+page.svelte",
  import.meta.url,
);

const observabilitySource = readFileSync(OBSERVABILITY_PAGE_PATH, "utf8");
const secretsSource = readFileSync(SECRETS_PAGE_PATH, "utf8");

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let observabilityPage;
/** @type {import("svelte").Component<any>} */
let secretsPage;
/** @type {typeof import("../src/lib/list-focus")} */
let listFocus;
/** @type {typeof import("../src/lib/observability")} */
let observabilityLib;
/** @type {typeof import("../src/lib/secrets")} */
let secretsLib;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  observabilityPage = (
    await vite.ssrLoadModule("/src/routes/projects/[slug]/observability/+page.svelte")
  ).default;
  secretsPage = (await vite.ssrLoadModule("/src/routes/projects/[slug]/secrets/+page.svelte"))
    .default;
  listFocus = /** @type {typeof listFocus} */ (await vite.ssrLoadModule("/src/lib/list-focus.ts"));
  observabilityLib = /** @type {typeof observabilityLib} */ (
    await vite.ssrLoadModule("/src/lib/observability.ts")
  );
  secretsLib = /** @type {typeof secretsLib} */ (await vite.ssrLoadModule("/src/lib/secrets.ts"));
});

after(async () => {
  if (vite !== undefined) {
    await vite.close();
  }
});

/**
 * @param {string} value
 */
function escapeRegExp(value) {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/**
 * @param {string} html
 * @param {string} id
 */
function findElementOpenTagById(html, id) {
  const match = new RegExp(`<([a-z]+)\\b([^>]*\\bid="${escapeRegExp(id)}"[^>]*)>`).exec(html);
  assert.ok(match, `expected element with id="${id}"`);
  return { tag: match[1], attrs: match[2] };
}

/**
 * @param {string} html
 * @param {string} expectedText
 */
function findSubmitButton(html, expectedText) {
  const buttons = [...html.matchAll(/<button\b([^>]*)>([\s\S]*?)<\/button>/g)];
  const matching = buttons.filter(([, attrs, inner]) => {
    const text = inner
      .replace(/<!--[\s\S]*?-->/g, "")
      .replace(/<[^>]+>/g, "")
      .replace(/\s+/g, " ")
      .trim();
    return /\btype="submit"/.test(attrs) && text === expectedText;
  });
  assert.equal(matching.length, 1, `expected 1 submit button with text "${expectedText}"`);
  return matching[0][1];
}

/** @type {import("../src/lib/observability").ProbeFeedView} */
const prometheusFeed = {
  publicId: "01900000-0000-7000-8000-0000000000a1",
  uid: "mimir",
  name: "mimir",
  type: "prometheus",
  dataSourceName: "homelab",
  usable: true,
};

const baseObservabilityData = {
  dataSources: 1,
  feeds: [prometheusFeed],
  feedsProblem: null,
  analysis: null,
  analysisProblem: null,
  pageTitle: "garimpo · Observability",
  canManage: true,
  project: {
    publicId: "01900000-0000-7000-8000-000000000001",
    slug: "garimpo",
    repository: "lorenzolfm/garimpo",
    defaultBranch: "main",
    visibility: "public",
    enabled: true,
    mode: "gate",
  },
  fuzzTargetCount: 0,
  unacknowledgedCrashCount: 0,
  windowDays: 30,
  state: { kind: "performance_error", selectedCheck: null, problem: "timeout" },
  observability: {
    projectPublicId: "01900000-0000-7000-8000-000000000001",
    projectSlug: "garimpo",
    namespace: "prod-ci",
    serviceNames: ["garimpo"],
    lokiSelector: null,
    effectiveLokiSelector: '{namespace="prod-ci", service_name=~"garimpo"}',
    tempoService: "garimpo",
    enabled: true,
    createdAt: "2026-12-17T00:00:00.000Z",
    updatedAt: "2026-12-17T00:00:00.000Z",
  },
  probes: [
    {
      publicId: "01900000-0000-7000-8000-000000000091",
      projectPublicId: "01900000-0000-7000-8000-000000000001",
      name: "outbox-dead",
      kind: "metrics",
      feed: prometheusFeed,
      query: 'garimpo_outbox{message_state="dead"}',
      threshold: { comparator: "gt", value: 0 },
      windowSeconds: 900,
      severity: "critical",
      enabled: true,
      createdAt: "2026-12-17T00:00:00.000Z",
      updatedAt: "2026-12-17T00:00:00.000Z",
    },
    {
      publicId: "01900000-0000-7000-8000-000000000092",
      projectPublicId: "01900000-0000-7000-8000-000000000001",
      name: "http-5xx-rate",
      kind: "metrics",
      feed: prometheusFeed,
      query: 'sum(rate(http_requests_total{status=~"5.."}[5m]))',
      threshold: { comparator: "gt", value: 0.05 },
      windowSeconds: 300,
      severity: "warning",
      enabled: false,
      createdAt: "2026-12-17T00:00:00.000Z",
      updatedAt: "2026-12-17T00:00:00.000Z",
    },
  ],
};

const baseSecretsData = {
  pageTitle: "demo · Secrets",
  project: {
    id: "7",
    publicId: "019c1234-5678-7abc-8def-aaaaaaaaaaaa",
    slug: "demo",
    repository: "lorenzolfm/demo",
    defaultBranch: "main",
    visibility: "private",
    enabled: true,
    mode: "gate",
  },
  secretLimit: 32,
  secretsState: {
    kind: "loaded",
    secrets: [
      {
        id: "101",
        projectId: "7",
        name: "DEPLOY_TOKEN",
        branchPattern: "refs/heads/main",
        createdAt: "2026-12-17T00:00:00.000Z",
        updatedAt: "2026-12-17T00:00:00.000Z",
      },
      {
        id: "102",
        projectId: "7",
        name: "RELEASE_KEY",
        branchPattern: "refs/tags/v*",
        createdAt: "2026-12-17T00:00:00.000Z",
        updatedAt: "2026-12-17T00:00:00.000Z",
      },
    ],
  },
};

describe("shared list delete-focus resolution", () => {
  it("captures neighbors and orders delete-focus candidates for outcomes", () => {
    const middle = listFocus.captureDeleteFocusNeighbors(["a", "b", "c", "d"], "b");
    assert.deepEqual(middle, { deletingId: "b", nextId: "c", prevId: "a" });
    assert.deepEqual(listFocus.deleteFocusCandidateIds(middle, "deleted", "d"), ["c", "a", "d"]);
    assert.deepEqual(listFocus.deleteFocusCandidateIds(middle, "retained", "d"), [
      "b",
      "c",
      "a",
      "d",
    ]);

    const first = listFocus.captureDeleteFocusNeighbors(["a", "b"], "a");
    assert.deepEqual(first, { deletingId: "a", nextId: "b", prevId: null });
    assert.deepEqual(listFocus.deleteFocusCandidateIds(first, "deleted", "b"), ["b"]);

    const last = listFocus.captureDeleteFocusNeighbors(["a", "b"], "b");
    assert.deepEqual(last, { deletingId: "b", nextId: null, prevId: "a" });
    assert.deepEqual(listFocus.deleteFocusCandidateIds(last, "deleted", "a"), ["a"]);

    const single = listFocus.captureDeleteFocusNeighbors(["only"], "only");
    assert.deepEqual(single, { deletingId: "only", nextId: null, prevId: null });
    assert.deepEqual(listFocus.deleteFocusCandidateIds(single, "deleted", "only"), []);
    assert.deepEqual(listFocus.deleteFocusCandidateIds(single, "deleted", null), []);
    assert.deepEqual(listFocus.deleteFocusCandidateIds(single, "retained", null), ["only"]);

    const missing = listFocus.captureDeleteFocusNeighbors(["a", "b"], "z");
    assert.deepEqual(missing, { deletingId: "z", nextId: null, prevId: null });
    assert.deepEqual(listFocus.deleteFocusCandidateIds(missing, "deleted", "a"), ["a"]);
  });

  it("rejects empty IDs, oversized lists, and unknown outcomes via invariants", () => {
    assert.throws(() => listFocus.captureDeleteFocusNeighbors(["a"], ""), /Invariant violation/);
    assert.throws(
      () => listFocus.captureDeleteFocusNeighbors(["a", " "], "a"),
      /Invariant violation/,
    );
    assert.throws(
      () =>
        listFocus.captureDeleteFocusNeighbors(
          Array.from({ length: 1025 }, (_, index) => `id-${index}`),
          "id-0",
        ),
      /Invariant violation/,
    );
    assert.throws(
      () =>
        listFocus.deleteFocusCandidateIds(
          { deletingId: "a", nextId: null, prevId: null },
          /** @type {any} */ ("unknown"),
        ),
      /Invariant violation/,
    );
    assert.throws(
      () =>
        listFocus.deleteFocusCandidateIds(
          { deletingId: "a", nextId: null, prevId: null },
          "deleted",
          "   ",
        ),
      /Invariant violation/,
    );
  });
});

describe("observability project settings accessibility and guards", () => {
  it("pins the probe table Actions column only when canManage is true", () => {
    const manageable = render(observabilityPage, {
      props: { data: baseObservabilityData, form: null },
    }).body;
    assert.match(manageable, /data-sticky-last-column="true"/);

    const readOnly = render(observabilityPage, {
      props: { data: { ...baseObservabilityData, canManage: false }, form: null },
    }).body;
    assert.doesNotMatch(readOnly, /data-sticky-last-column="true"/);
  });

  it("renders edit trigger IDs, polite live validation summary, and aria-describedby links", () => {
    const { body } = render(observabilityPage, {
      props: { data: baseObservabilityData, form: null },
    });

    const editTrigger1 = findElementOpenTagById(
      body,
      "edit-probe-trigger-01900000-0000-7000-8000-000000000091",
    );
    assert.equal(editTrigger1.tag, "button");
    const editTrigger2 = findElementOpenTagById(
      body,
      "edit-probe-trigger-01900000-0000-7000-8000-000000000092",
    );
    assert.equal(editTrigger2.tag, "button");

    const summary = findElementOpenTagById(body, "probe-validation-summary");
    assert.match(summary.attrs, /\brole="status"/);
    assert.match(summary.attrs, /\baria-live="polite"/);

    const linkedControlIds = [
      "probe-name",
      "probe-kind",
      "probe-feed",
      "probe-query",
      "probe-comparator",
      "probe-threshold-value",
      "probe-window-seconds",
      "probe-severity",
    ];
    for (const controlId of linkedControlIds) {
      const control = findElementOpenTagById(body, controlId);
      assert.match(
        control.attrs,
        /\baria-describedby="probe-validation-summary"/,
        `expected #${controlId} to reference probe-validation-summary`,
      );
    }
  });

  it("disables probe submit when draft is invalid and enables it when valid", () => {
    const invalidBody = render(observabilityPage, {
      props: { data: baseObservabilityData, form: null },
    }).body;
    const invalidSubmitAttrs = findSubmitButton(invalidBody, "Save probe");
    assert.match(invalidSubmitAttrs, /\bdisabled(?=[\s=/>]|$)/);

    const validBody = render(observabilityPage, {
      props: {
        data: baseObservabilityData,
        form: {
          probeValues: {
            probePublicId: "",
            name: "http-5xx-rate",
            kind: "metrics",
            feedPublicId: prometheusFeed.publicId,
            query: 'sum(rate(http_requests_total{status=~"5.."}[5m]))',
            thresholdComparator: "gt",
            thresholdValue: "0.05",
            windowSeconds: "900",
            severity: "warning",
            enabled: true,
          },
        },
      },
    }).body;
    const validSubmitAttrs = findSubmitButton(validBody, "Save probe");
    assert.doesNotMatch(validSubmitAttrs, /\bdisabled(?=[\s=/>]|$)/);
  });

  it("enforces observability mutation guard and CRLF query parity with server", () => {
    assert.equal(observabilityLib.canSubmitObservabilityMutation("saveProbe", null, true), true);
    assert.equal(observabilityLib.canSubmitObservabilityMutation("saveProbe", null, false), false);
    assert.equal(
      observabilityLib.canSubmitObservabilityMutation("saveProbe", "saveProbe", true),
      false,
    );
    assert.equal(observabilityLib.canSubmitObservabilityMutation("saveScope", null, false), true);
    assert.equal(
      observabilityLib.canSubmitObservabilityMutation("suggestScope", "deleteProbe", true),
      false,
    );
    assert.throws(
      () =>
        observabilityLib.canSubmitObservabilityMutation(
          /** @type {any} */ ("deleteProbe"),
          null,
          true,
        ),
      /Invariant violation/,
    );
    assert.throws(
      () => observabilityLib.canSubmitObservabilityMutation("saveProbe", "  ", true),
      /Invariant violation/,
    );

    const crlfDraft = observabilityLib.validateProbeDraft({
      name: "http-5xx-rate",
      kind: "metrics",
      feed: prometheusFeed,
      query: "sum(\r\n  rate(http_5xx[5m])\r\n)",
      thresholdComparator: "gt",
      thresholdValue: "0.05",
      windowSeconds: "900",
      severity: "warning",
      enabled: true,
    });
    assert.equal(crlfDraft.valid, true);
    assert.deepEqual(crlfDraft.errors, []);
  });

  it("wires submit guard, cancelEditProbe focus restoration, and delete focus helpers", () => {
    assert.match(observabilitySource, /canSubmitObservabilityMutation\(/);
    assert.match(observabilitySource, /async function cancelEditProbe\(\)/);
    assert.match(observabilitySource, /edit-probe-trigger-\$\{editedId\}/);
    assert.match(observabilitySource, /onclick=\{\(\) => void cancelEditProbe\(\)\}/);
    assert.match(observabilitySource, /captureDeleteFocusNeighbors\(/);
    assert.match(observabilitySource, /deleteFocusCandidateIds\(/);
    assert.match(observabilitySource, /result\.type === "redirect"/);
  });
});

describe("secrets project settings accessibility and form guards", () => {
  it("renders sticky last column, row trigger IDs, and preserves draft metadata on error", () => {
    const { body } = render(secretsPage, {
      props: {
        data: baseSecretsData,
        form: {
          intent: "save",
          projectId: "7",
          name: "DEPLOY_TOKEN",
          branchPattern: "refs/heads/release/*",
          target: { mode: "create" },
          problem: "Secret value is required.",
        },
      },
    });

    assert.match(body, /data-sticky-last-column="true"/);
    assert.equal(findElementOpenTagById(body, "rotate-secret-101").tag, "button");
    assert.equal(findElementOpenTagById(body, "delete-secret-trigger-101").tag, "button");
    assert.equal(findElementOpenTagById(body, "delete-secret-trigger-102").tag, "button");

    const nameInput = findElementOpenTagById(body, "secret-name");
    assert.match(nameInput.attrs, /\bvalue="DEPLOY_TOKEN"/);
    const branchInput = findElementOpenTagById(body, "secret-branch-pattern");
    assert.match(branchInput.attrs, /\bvalue="refs\/heads\/release\/\*"/);
    assert.match(body, /<textarea\b[^>]*id="secret-value"[^>]*><\/textarea>/);
  });

  it("enforces secret save submit guard across pending, byte limit, and load error states", () => {
    assert.equal(
      secretsLib.canSubmitSecretSave({ pending: null, valueTooLarge: false, secretsProblem: null }),
      true,
    );
    assert.equal(
      secretsLib.canSubmitSecretSave({
        pending: "save",
        valueTooLarge: false,
        secretsProblem: null,
      }),
      false,
    );
    assert.equal(
      secretsLib.canSubmitSecretSave({
        pending: "delete",
        valueTooLarge: false,
        secretsProblem: null,
      }),
      false,
    );
    assert.equal(
      secretsLib.canSubmitSecretSave({ pending: null, valueTooLarge: true, secretsProblem: null }),
      false,
    );
    assert.equal(
      secretsLib.canSubmitSecretSave({
        pending: null,
        valueTooLarge: false,
        secretsProblem: "unavailable",
      }),
      false,
    );
    assert.throws(
      () =>
        secretsLib.canSubmitSecretSave({
          pending: /** @type {any} */ ("bogus"),
          valueTooLarge: false,
          secretsProblem: null,
        }),
      /Invariant violation/,
    );
  });

  it("gates Escape dismissal on panel mode, idle state, modal dialogs, and delete focus", () => {
    const base = {
      panelMode: /** @type {const} */ ("create"),
      pending: null,
      key: "Escape",
      isComposing: false,
      defaultPrevented: false,
      externalDialogOpen: false,
      focusInsideDeleteControls: false,
    };

    assert.equal(secretsLib.shouldDismissSecretPanelOnEscape(base), true);
    assert.equal(
      secretsLib.shouldDismissSecretPanelOnEscape({ ...base, panelMode: "rotate" }),
      true,
    );
    assert.equal(
      secretsLib.shouldDismissSecretPanelOnEscape({ ...base, panelMode: "closed" }),
      false,
    );
    assert.equal(
      secretsLib.shouldDismissSecretPanelOnEscape({
        ...base,
        panelMode: "delete",
        focusInsideDeleteControls: true,
      }),
      true,
    );
    assert.equal(
      secretsLib.shouldDismissSecretPanelOnEscape({
        ...base,
        panelMode: "delete",
        focusInsideDeleteControls: false,
      }),
      false,
    );
    assert.equal(
      secretsLib.shouldDismissSecretPanelOnEscape({ ...base, externalDialogOpen: true }),
      false,
    );
    assert.equal(
      secretsLib.shouldDismissSecretPanelOnEscape({
        ...base,
        panelMode: "delete",
        focusInsideDeleteControls: true,
        externalDialogOpen: true,
      }),
      false,
    );
    assert.equal(secretsLib.shouldDismissSecretPanelOnEscape({ ...base, pending: "save" }), false);
    assert.equal(
      secretsLib.shouldDismissSecretPanelOnEscape({ ...base, isComposing: true }),
      false,
    );
    assert.equal(
      secretsLib.shouldDismissSecretPanelOnEscape({ ...base, defaultPrevented: true }),
      false,
    );
    assert.equal(secretsLib.shouldDismissSecretPanelOnEscape({ ...base, key: "Enter" }), false);
    assert.throws(
      () =>
        secretsLib.shouldDismissSecretPanelOnEscape({
          ...base,
          panelMode: /** @type {any} */ ("edit"),
        }),
      /Invariant violation/,
    );
  });

  it("wires navigation guards, plaintext clearing, modal-safe Escape, and delete focus", () => {
    assert.match(secretsSource, /afterNavigate\(/);
    assert.match(secretsSource, /hasExternalOpenDialog\(document, null\)/);
    assert.match(secretsSource, /shouldDismissSecretPanelOnEscape\(/);
    assert.match(secretsSource, /canSubmitSecretSave\(/);
    assert.match(secretsSource, /bind:value=\{secretValue\}/);
    assert.match(secretsSource, /captureDeleteFocusNeighbors\(/);
    assert.match(secretsSource, /deleteFocusCandidateIds\(/);

    const saveIdx = secretsSource.indexOf('action="?/save"');
    assert.ok(saveIdx >= 0, "expected ?/save form");
    const saveEnd = secretsSource.indexOf("</form>", saveIdx);
    const saveBlock = secretsSource.slice(saveIdx, saveEnd);
    const clearBeforeUpdateIdx = saveBlock.indexOf('secretValue = ""');
    const updateIdx = saveBlock.indexOf("await update({ reset: false })");
    const successCheckIdx = saveBlock.indexOf('result.type === "success"');
    const resetIdx = saveBlock.indexOf("formElement.reset()");
    const finallyIdx = saveBlock.indexOf("finally {");
    const clearInFinallyIdx = saveBlock.indexOf('secretValue = ""', finallyIdx);

    assert.ok(
      clearBeforeUpdateIdx > 0 && clearBeforeUpdateIdx < updateIdx,
      "clear write-only secretValue immediately upon submit",
    );
    assert.ok(successCheckIdx > updateIdx, "check result.type === success after update()");
    assert.ok(resetIdx > successCheckIdx, "only reset form after result.type === success");
    assert.ok(clearInFinallyIdx > finallyIdx, "clear secretValue defensively in finally");
  });
});
