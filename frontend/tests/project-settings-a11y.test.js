import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

const SECRETS_PAGE_PATH = new URL(
  "../src/routes/projects/[slug]/secrets/+page.svelte",
  import.meta.url,
);

const secretsSource = readFileSync(SECRETS_PAGE_PATH, "utf8");

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
/** @type {import("svelte").Component<any>} */
let secretsPage;
/** @type {typeof import("../src/lib/list-focus")} */
let listFocus;
/** @type {typeof import("../src/lib/secrets")} */
let secretsLib;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  secretsPage = (await vite.ssrLoadModule("/src/routes/projects/[slug]/secrets/+page.svelte"))
    .default;
  listFocus = /** @type {typeof listFocus} */ (await vite.ssrLoadModule("/src/lib/list-focus.ts"));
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
