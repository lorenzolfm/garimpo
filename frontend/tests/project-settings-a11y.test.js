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

  it("guards invalid saveProbe submits and restores focus after cancel editing and delete", () => {
    assert.match(
      observabilitySource,
      new RegExp(
        String.raw`if\s*\(\s*pendingMutation !== null \|\| ` +
          String.raw`\(action === "saveProbe" && !probeValidation\.valid\)\s*\)\s*\{` +
          String.raw`\s*cancel\(\);\s*return;\s*\}`,
      ),
    );

    assert.match(observabilitySource, /async function cancelEditProbe\(\)/);
    assert.match(observabilitySource, /edit-probe-trigger-\$\{editedId\}/);
    assert.match(observabilitySource, /onclick=\{\(\) => void cancelEditProbe\(\)\}/);

    const deleteFormIdx = observabilitySource.indexOf('action="?/deleteProbe"');
    assert.ok(deleteFormIdx >= 0, "expected ?/deleteProbe form");
    const deleteFormEnd = observabilitySource.indexOf("</form>", deleteFormIdx);
    const deleteBlock = observabilitySource.slice(deleteFormIdx, deleteFormEnd);
    const neighborIdx = deleteBlock.indexOf("probes.map((item) => item.publicId)");
    const updateIdx = deleteBlock.indexOf("await update({ reset: false, navigate: false })");
    const tickIdx = deleteBlock.indexOf("await tick()");
    const triggerFocusIdx = deleteBlock.indexOf("delete-probe-trigger-${candidateId}");
    const fallbackFocusIdx = deleteBlock.indexOf('document.getElementById("probe-name")?.focus()');

    assert.ok(neighborIdx > 0 && neighborIdx < updateIdx, "capture neighbors before update()");
    assert.ok(tickIdx > updateIdx, "await tick() after update() and clearing confirmation");
    assert.ok(triggerFocusIdx > tickIdx, "focus remaining delete trigger after tick()");
    assert.ok(fallbackFocusIdx > triggerFocusIdx, "fallback focus to #probe-name when empty");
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

  it("guards ?/save and ?/delete against double submit and defers form reset until success", () => {
    const saveIdx = secretsSource.indexOf('action="?/save"');
    assert.ok(saveIdx >= 0, "expected ?/save form");
    const saveEnd = secretsSource.indexOf("</form>", saveIdx);
    const saveBlock = secretsSource.slice(saveIdx, saveEnd);
    assert.match(saveBlock, /if\s*\(\s*pending !== null\s*\)\s*\{\s*cancel\(\);\s*return;\s*\}/);

    const updateIdx = saveBlock.indexOf("await update({ reset: false })");
    const resetIdx = saveBlock.indexOf("formElement.reset()");
    const successCheckIdx = saveBlock.indexOf('result.type === "success"');
    const clearValueIdx = saveBlock.indexOf('secretValueInput.value = ""');

    assert.ok(updateIdx > 0, "expected await update in ?/save");
    assert.ok(successCheckIdx > updateIdx, "check result.type === success after update()");
    assert.ok(resetIdx > successCheckIdx, "only reset form after result.type === success");
    assert.ok(clearValueIdx > resetIdx, "clear only write-only secret value on failure");

    const deleteIdx = secretsSource.indexOf('action="?/delete"');
    assert.ok(deleteIdx >= 0, "expected ?/delete form");
    const deleteEnd = secretsSource.indexOf("</form>", deleteIdx);
    const deleteBlock = secretsSource.slice(deleteIdx, deleteEnd);
    assert.match(deleteBlock, /if\s*\(\s*pending !== null\s*\)\s*\{\s*cancel\(\);\s*return;\s*\}/);
  });

  it("supports Escape dismissal and restores focus after delete", () => {
    assert.match(secretsSource, /<svelte:window onkeydown=\{handleWindowKeydown\} \/>/);
    assert.match(
      secretsSource,
      new RegExp(
        String.raw`panel\.mode === "closed" \|\|\s*pending !== null \|\|` +
          String.raw`\s*event\.key !== "Escape" \|\|\s*event\.isComposing \|\|` +
          String.raw`\s*event\.defaultPrevented`,
      ),
    );
    assert.match(secretsSource, /event\.preventDefault\(\);\s*void closeForm\(\);/);

    const deleteIdx = secretsSource.indexOf('action="?/delete"');
    assert.ok(deleteIdx >= 0, "expected ?/delete form");
    const deleteEnd = secretsSource.indexOf("</form>", deleteIdx);
    const deleteBlock = secretsSource.slice(deleteIdx, deleteEnd);
    const neighborIdx = deleteBlock.indexOf("secrets.map((item) => item.id)");
    const updateIdx = deleteBlock.indexOf("await update({ reset: false })");
    const tickIdx = deleteBlock.indexOf("await tick()");
    const triggerFocusIdx = deleteBlock.indexOf("delete-secret-trigger-${candidateId}");
    const fallbackIdx = deleteBlock.indexOf("(addFirstSecretButton ?? addSecretButton)?.focus()");

    assert.ok(neighborIdx > 0 && neighborIdx < updateIdx, "capture neighbor secret IDs first");
    assert.ok(tickIdx > updateIdx, "await tick() after update() and pending clear");
    assert.ok(triggerFocusIdx > tickIdx, "focus remaining delete-secret-trigger after tick()");
    assert.ok(fallbackIdx > triggerFocusIdx, "fallback to addFirstSecretButton or addSecretButton");
  });
});
