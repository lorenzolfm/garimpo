import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

const MACHINES_PAGE_PATH = new URL("../src/routes/machines/+page.svelte", import.meta.url);
const machinesSource = readFileSync(MACHINES_PAGE_PATH, "utf8");

const NO_PUBLISHERS = {
  kind: /** @type {const} */ ("loaded"),
  inventory: { machines: [], machinesMax: 64, usedBytes: "0", maxBytes: "10737418240" },
};

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let machinesPage;
/** @type {typeof import("../src/lib/machine-focus").rowFailureFocusTargetId} */
let rowFailureFocusTargetId;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  machinesPage = (await vite.ssrLoadModule("/src/routes/machines/+page.svelte")).default;
  ({ rowFailureFocusTargetId } = await vite.ssrLoadModule("/src/lib/machine-focus.ts"));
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
function findElementById(html, id) {
  const match = new RegExp(`<([a-z]+)\\b([^>]*\\bid="${escapeRegExp(id)}"[^>]*)>`).exec(html);
  assert.ok(match, `expected element with id="${id}"`);
  return { tag: match[1], attrs: match[2] };
}

/**
 * @param {string} html
 * @param {string} id
 */
function findButtonById(html, id) {
  const match = new RegExp(
    `<button\\b([^>]*\\bid="${escapeRegExp(id)}"[^>]*)>([\\s\\S]*?)<\\/button>`,
  ).exec(html);
  assert.ok(match, `expected button with id="${id}"`);
  const text = match[2]
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(/<[^>]+>/g, "")
    .replace(/\s+/g, " ")
    .trim();
  return { attrs: match[1], text };
}

/**
 * @param {Record<string, unknown>} [overrides]
 */
function makeWorker(overrides = {}) {
  return {
    id: "1",
    name: "builder-01",
    status: "online",
    os: "linux",
    arch: "x86_64",
    cpuCores: 8,
    memoryMib: 16384,
    diskFreeMib: "204800",
    capabilities: ["nix"],
    labels: ["builder"],
    maxConcurrency: 4,
    paused: false,
    acceptingWork: true,
    lastHeartbeatAt: "2026-12-29T15:00:00.000Z",
    revokedAt: null,
    codeRule: { kind: "named-projects", projects: ["garimpo"] },
    budgetLeasing: true,
    budget: {
      coresMillicores: 8000,
      memoryMib: 16384,
      maxJobs: 4,
      memoryFloorMib: 1024,
    },
    ownerBudget: null,
    fallback: false,
    ...overrides,
  };
}

/**
 * @param {Record<string, unknown>} [overrides]
 */
function makeFailedUpdateForm(overrides = {}) {
  const baseValues = {
    maxConcurrency: "4",
    originalSlots: "4",
    labels: "builder, deploy",
    originalLabels: "builder",
    codeRule: "named-projects",
    codeProjects: "garimpo",
    originalCodeRule: "named-projects",
    originalCodeProjects: "garimpo",
    schedulingMode: "budget",
    originalSchedulingMode: "budget",
    budgetCoresMillicores: "8000",
    budgetMemoryMib: "16384",
    budgetMaxJobs: "4",
    budgetMemoryFloorMib: "1024",
    originalBudgetCoresMillicores: "8000",
    originalBudgetMemoryMib: "16384",
    originalBudgetMaxJobs: "4",
    originalBudgetMemoryFloorMib: "1024",
    fallback: false,
    originalFallback: false,
  };
  return {
    action: "update",
    ok: false,
    workerId: "1",
    problem: "Check the worker settings below.",
    fieldErrors: {},
    ...overrides,
    values: {
      ...baseValues,
      .../** @type {Record<string, unknown>} */ (overrides.values ?? {}),
    },
  };
}

describe("machines inline editor deploy scheduling", () => {
  it("coerces schedulingMode to fixed and explains saved budget clearing", () => {
    const worker = makeWorker();
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [worker],
        },
        form: makeFailedUpdateForm({
          values: { labels: "builder, deploy", schedulingMode: "budget" },
        }),
      },
    });

    assert.match(
      body,
      /<input[^>]*type="hidden"[^>]*name="schedulingMode"[^>]*value="fixed"[^>]*>/,
      "deploy worker hidden schedulingMode input must coerce stale budget mode to fixed",
    );
    assert.match(
      body,
      /<button[^>]*aria-pressed="true"[^>]*>[\s\S]*?Fixed slots[\s\S]*?<\/button>/,
      "Fixed slots option must be selected for deploy workers",
    );
    assert.match(
      body,
      new RegExp(
        '<button[^>]*aria-pressed="false"[^>]*disabled=""[^>]*>' +
          "[\\s\\S]*?Budget leasing[\\s\\S]*?<\\/button>",
      ),
      "Budget leasing option must be disabled for deploy workers",
    );
    assert.match(body, /Deploy workers use fixed slots\. Clear the saved budget before saving\./);
  });

  it("explains fixed slots without saved-budget notice when no saved budget exists", () => {
    const worker = makeWorker({ budget: null, budgetLeasing: false });
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [worker],
        },
        form: makeFailedUpdateForm({
          values: {
            labels: "deploy",
            schedulingMode: "budget",
            originalSchedulingMode: "fixed",
            budgetCoresMillicores: "",
            budgetMemoryMib: "",
            budgetMaxJobs: "",
            budgetMemoryFloorMib: "",
            originalBudgetCoresMillicores: "",
            originalBudgetMemoryMib: "",
            originalBudgetMaxJobs: "",
            originalBudgetMemoryFloorMib: "",
          },
        }),
      },
    });

    assert.match(
      body,
      /<input[^>]*type="hidden"[^>]*name="schedulingMode"[^>]*value="fixed"[^>]*>/,
    );
    assert.match(body, /Deploy workers use fixed slots and cannot use budget leasing\./);
    assert.doesNotMatch(body, /Clear the saved budget before saving\./);
  });

  it("tells owner-managed workstations to remove owner budgets before becoming deploy", () => {
    const worker = makeWorker({ ownerBudget: "away" });
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [worker],
        },
        form: makeFailedUpdateForm(),
      },
    });

    assert.match(body, /Remove the owner budgets there, then\s+clear the saved budget here/);
    assert.doesNotMatch(body, /You can still switch between fixed slots and budget leasing/);
    assert.doesNotMatch(body, /action="\?\/clearBudget"/);
  });

  it("keeps budget mode selectable for non-deploy budget-leased workers", () => {
    const worker = makeWorker();
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [worker],
          controls: { edit: "1" },
        },
        form: null,
      },
    });

    assert.match(
      body,
      /<input[^>]*type="hidden"[^>]*name="schedulingMode"[^>]*value="budget"[^>]*>/,
    );
    assert.match(
      body,
      /<button[^>]*aria-pressed="true"[^>]*>[\s\S]*?Budget leasing[\s\S]*?<\/button>/,
    );
  });
});

describe("machines inline editor accessibility", () => {
  it("links all seven aria-invalid inputs to deterministic error ids inside role=alert", () => {
    const worker = makeWorker({ labels: ["builder"] });
    const fieldErrors = {
      maxConcurrency: "Enter a whole number between 1 and 64.",
      labels: "Labels must be lowercase letters, numbers, or dashes.",
      codeRule: "Unknown project slug.",
      schedulingMode: "Deploy workers cannot use budget leasing.",
      budgetCoresMillicores: "Cores must be a positive integer.",
      budgetMemoryMib: "Memory must be a positive integer.",
      budgetMaxJobs: "Max jobs must be a positive integer.",
      budgetMemoryFloorMib: "Memory floor must be a positive integer.",
    };
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [worker],
        },
        form: makeFailedUpdateForm({
          fieldErrors,
          values: {
            labels: "BAD_LABEL",
            codeRule: "named-projects",
            codeProjects: "missing-repo",
          },
        }),
      },
    });

    const expectedLinks = [
      ["edit-slots-1", "edit-slots-error-1", fieldErrors.maxConcurrency],
      ["edit-labels-1", "edit-labels-error-1", fieldErrors.labels],
      ["edit-code-projects-1", "edit-code-rule-error-1", fieldErrors.codeRule],
      ["edit-budget-cores-1", "edit-budget-cores-error-1", fieldErrors.budgetCoresMillicores],
      ["edit-budget-memory-1", "edit-budget-memory-error-1", fieldErrors.budgetMemoryMib],
      ["edit-budget-max-jobs-1", "edit-budget-max-jobs-error-1", fieldErrors.budgetMaxJobs],
      ["edit-budget-floor-1", "edit-budget-floor-error-1", fieldErrors.budgetMemoryFloorMib],
    ];

    const alertMatch = /<div\b[^>]*role="alert"[^>]*>([\s\S]*?)<\/div>/.exec(body);
    assert.ok(alertMatch, 'expected <div role="alert"> for inline edit errors');
    const alertHtml = alertMatch[1];

    for (const [inputId, errorId, message] of expectedLinks) {
      const input = findElementById(body, inputId);
      assert.match(
        input.attrs,
        /\baria-invalid="true"/,
        `expected ${inputId} to have aria-invalid="true"`,
      );
      assert.match(
        input.attrs,
        new RegExp(`\\baria-describedby="${escapeRegExp(errorId)}"`),
        `expected ${inputId} to reference ${errorId} via aria-describedby`,
      );
      assert.match(
        alertHtml,
        new RegExp(`<p\\b[^>]*id="${escapeRegExp(errorId)}"[^>]*>${escapeRegExp(message)}<\\/p>`),
        `expected error paragraph id="${errorId}" inside role="alert"`,
      );
    }

    const modeErr = escapeRegExp(fieldErrors.schedulingMode);
    assert.match(
      alertHtml,
      new RegExp(`<p\\b[^>]*id="edit-scheduling-mode-error-1"[^>]*>${modeErr}<\\/p>`),
    );
  });

  it("omits aria-describedby when fields are valid and gives generic edit errors an id", () => {
    const worker = makeWorker();
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [worker],
        },
        form: makeFailedUpdateForm({
          problem: "Worker update timed out.",
          fieldErrors: {},
        }),
      },
    });

    for (const inputId of [
      "edit-slots-1",
      "edit-labels-1",
      "edit-code-projects-1",
      "edit-budget-cores-1",
      "edit-budget-memory-1",
      "edit-budget-max-jobs-1",
      "edit-budget-floor-1",
    ]) {
      const input = findElementById(body, inputId);
      assert.doesNotMatch(input.attrs, /\baria-invalid=/);
      assert.doesNotMatch(input.attrs, /\baria-describedby=/);
    }

    assert.match(body, /<p\b[^>]*id="edit-error-1"[^>]*>Worker update timed out\.<\/p>/);
  });

  it("displays Cancel edit label and aria-label on the active edit toggle button", () => {
    const workers = [
      makeWorker({ id: "1", name: "builder-01" }),
      makeWorker({ id: "2", name: "workstation-alpha", budgetLeasing: false, budget: null }),
    ];
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers,
          controls: { edit: "1" },
        },
        form: null,
      },
    });

    const activeBtn = findButtonById(body, "edit-btn-1");
    assert.equal(activeBtn.text, "Cancel edit");
    assert.match(activeBtn.attrs, /\baria-label="Cancel edit for builder-01"/);
    assert.match(activeBtn.attrs, /\baria-expanded="true"/);

    const inactiveBtn = findButtonById(body, "edit-btn-2");
    assert.equal(inactiveBtn.text, "Edit");
    assert.match(inactiveBtn.attrs, /\baria-label="Edit workstation-alpha"/);
    assert.match(inactiveBtn.attrs, /\baria-expanded="false"/);
  });

  it("shows a dismissible banner for a failed row action", () => {
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [makeWorker()],
        },
        form: {
          action: "togglePause",
          ok: false,
          workerId: "1",
          problem: "Worker is offline.",
        },
      },
    });

    assert.match(body, /Worker is offline\./);
    assert.match(body, /<button\b[^>]*>(?:<!--[\s\S]*?-->|\s)*Dismiss/);
  });

  it("returns focus to a control that the page renders after a dismissed row failure", () => {
    /** @type {[import("../src/lib/machine-focus").WorkerRowFailure["action"], string, string][]} */
    const cases = [
      ["togglePause", "online", "pause-btn-1"],
      ["drain", "online", "drain-btn-1"],
      ["drain", "draining", "undrain-btn-1"],
      ["undrain", "draining", "undrain-btn-1"],
      ["undrain", "offline", "drain-btn-1"],
      ["revoke", "gated", "revoke-btn-1"],
      ["update", "online", "edit-btn-1"],
      ["clearBudget", "online", "edit-btn-1"],
      ["update", "revoked", "details-btn-1"],
    ];
    for (const [action, status, expectedId] of cases) {
      const worker = /** @type {import("../src/lib/machines").WorkerView} */ (
        /** @type {unknown} */ (makeWorker({ status }))
      );
      const targetId = rowFailureFocusTargetId({ action, workerId: "1" }, [worker]);
      assert.equal(targetId, expectedId, `${action} on a ${status} worker`);
      const { body } = render(machinesPage, {
        props: {
          data: {
            cacheMachinesState: NO_PUBLISHERS,
            pageTitle: "Machines",
            problem: null,
            workers: [worker],
          },
          form: null,
        },
      });
      assert.equal(findElementById(body, targetId).tag, "button");
    }

    const missingId = rowFailureFocusTargetId({ action: "update", workerId: "1" }, []);
    assert.equal(missingId, "toggle-pairing-btn");
  });

  it("makes all 11 horizontally scrollable command pre blocks keyboard-focusable regions", () => {
    const preTags = [...machinesSource.matchAll(/<pre\b([^>]*)>/g)];
    assert.equal(preTags.length, 11, "expected 11 scrollable <pre> command blocks");
    for (const [, attrs] of preTags) {
      assert.match(attrs, /\btabindex="0"/, `expected tabindex="0" on <pre${attrs}>`);
      assert.match(attrs, /\brole="region"/, `expected role="region" on <pre${attrs}>`);
      assert.match(attrs, /\baria-label=/, `expected aria-label on <pre${attrs}>`);
    }

    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [],
          controls: { pair: true },
        },
        form: {
          action: "pair",
          ok: true,
          pairing: {
            token: "tok_test_123",
            machineName: "builder-01",
            labels: ["builder"],
            codeRule: { kind: "any-run", projects: [] },
            expiresAt: "2027-01-01T00:00:00.000Z",
          },
        },
      },
    });

    const renderedPreTags = [...body.matchAll(/<pre\b([^>]*)>/g)];
    assert.equal(renderedPreTags.length, 11, "expected all 11 <pre> blocks in rendered HTML");
    for (const [, attrs] of renderedPreTags) {
      assert.match(attrs, /\btabindex="0"/);
      assert.match(attrs, /\brole="region"/);
      assert.match(attrs, /\baria-label="[^"]+"/);
    }
  });
});
