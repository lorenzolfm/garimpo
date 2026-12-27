import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

const EXTRACTED_BUTTONS_MAX = 64;

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let FixPlan;
/** @type {typeof import("../src/lib/fix-check")} */
let fixCheck;

/** @type {import("../src/lib/fix-check").PlanView} */
const basePlan = {
  digest: "digest-1",
  checks: [
    {
      title: "API 5xx rate",
      role: "problem",
      source: "metrics",
      query: "sum(rate(http_5xx[5m]))",
      comparison: "above",
      threshold: 0.01,
      windowMinutes: 10,
      before: 0.05,
    },
    {
      title: "Request volume",
      role: "traffic",
      source: "metrics",
      query: "sum(rate(http_requests[5m]))",
      comparison: "below",
      threshold: 10,
      windowMinutes: 10,
      before: 50,
    },
  ],
  watchHours: 24,
  watchHoursMin: 1,
  watchHoursMax: 72,
  checksMax: 4,
  starts: "Starts after the fix is deployed.",
  notes: [],
};

/** @type {import("../src/lib/fix-check").PlanEdit} */
const baseEdit = {
  digest: "digest-1",
  watchHours: 24,
  kept: [
    { position: 0, comparison: "above", threshold: 0.01 },
    { position: 1, comparison: "below", threshold: 10 },
  ],
  added: [
    {
      title: "Queue lag",
      source: "metrics",
      query: "max(job_queue_lag_seconds)",
      comparison: "above",
      threshold: 30,
    },
  ],
};

/** @param {string} html */
function extractButtons(html) {
  assert.ok(html.length > 0, "expected non-empty HTML when extracting buttons");
  const buttons = [...html.matchAll(/<button\b[^>]*>[\s\S]*?<\/button>/g)].map((match) => match[0]);
  assert.ok(
    buttons.length <= EXTRACTED_BUTTONS_MAX,
    `extracted button count ${buttons.length} exceeded ${EXTRACTED_BUTTONS_MAX}`,
  );
  return buttons;
}

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  FixPlan = (await vite.ssrLoadModule("/src/lib/components/inbox/FixPlan.svelte")).default;
  fixCheck = /** @type {typeof import("../src/lib/fix-check")} */ (
    await vite.ssrLoadModule("/src/lib/fix-check.ts")
  );
});

after(async () => {
  if (vite !== undefined) {
    await vite.close();
  }
});

describe("FixPlan", () => {
  it("hides Remove on custom checks outside edit mode while keeping summary content", () => {
    const { body } = render(FixPlan, {
      props: { plan: basePlan, edit: baseEdit, onedit: () => {} },
    });
    assert.match(body, /Queue lag/);
    assert.match(body, /Still a problem while the value is > 30\./);
    assert.match(body, /max\(job_queue_lag_seconds\)/);
    assert.doesNotMatch(body, /aria-label="Remove: Queue lag"/);
    assert.doesNotMatch(body, />\s*Remove\s*</);
  });

  it("exposes aria-expanded without aria-pressed on the edit disclosure toggle", () => {
    const { body } = render(FixPlan, {
      props: { plan: basePlan, edit: baseEdit, onedit: () => {} },
    });
    const matches = extractButtons(body).filter((button) => /Edit the checks/.test(button));
    assert.equal(matches.length, 1, "expected exactly one Edit the checks button");
    assert.match(matches[0], /\baria-expanded="false"/);
    assert.doesNotMatch(matches[0], /\baria-pressed=/);
  });

  it("marks missing-problem warning with role='alert' only when no problem check remains", () => {
    const withKeptProblem = render(FixPlan, {
      props: { plan: basePlan, edit: baseEdit, onedit: () => {} },
    });
    assert.doesNotMatch(withKeptProblem.body, /Keep at least one check/);

    const withAddedProblemOnly = render(FixPlan, {
      props: {
        plan: basePlan,
        edit: {
          ...baseEdit,
          kept: [{ position: 1, comparison: "below", threshold: 10 }],
        },
        onedit: () => {},
      },
    });
    assert.doesNotMatch(withAddedProblemOnly.body, /Keep at least one check/);

    const withoutProblem = render(FixPlan, {
      props: {
        plan: basePlan,
        edit: {
          ...baseEdit,
          kept: [{ position: 1, comparison: "below", threshold: 10 }],
          added: [],
        },
        onedit: () => {},
      },
    });
    const warningPattern = new RegExp(
      '<p\\b[^>]*\\brole="alert"[^>]*>[\\s\\S]*?' +
        "Keep at least one check that says if the problem is gone\\.[\\s\\S]*?<\\/p>",
    );
    assert.match(withoutProblem.body, warningPattern);
  });

  it("validates custom check additions and removals without mutating the source edit", () => {
    /** @type {import("../src/lib/fix-check").ProposalView} */
    const validDraft = {
      title: "  Error spike  ",
      source: "metrics",
      query: "rate(http_errors[5m])",
      comparison: "above",
      threshold: 2,
    };

    const added = fixCheck.addCustomCheck(baseEdit, validDraft, basePlan.checksMax);
    assert.ok(added !== null);
    assert.equal(added.added.length, 2);
    assert.equal(added.added[1].title, "Error spike");
    assert.equal(baseEdit.added.length, 1);

    assert.equal(
      fixCheck.addCustomCheck(baseEdit, { ...validDraft, title: "   " }, basePlan.checksMax),
      null,
    );
    assert.equal(
      fixCheck.addCustomCheck(baseEdit, { ...validDraft, query: "   " }, basePlan.checksMax),
      null,
    );
    assert.equal(fixCheck.addCustomCheck(added, validDraft, basePlan.checksMax), null);

    const droppedFirst = fixCheck.dropCustomCheck(added, 0);
    assert.ok(droppedFirst !== null);
    assert.deepEqual(
      droppedFirst.added.map((check) => check.title),
      ["Error spike"],
    );

    const droppedLast = fixCheck.dropCustomCheck(added, 1);
    assert.ok(droppedLast !== null);
    assert.deepEqual(
      droppedLast.added.map((check) => check.title),
      ["Queue lag"],
    );

    assert.equal(fixCheck.dropCustomCheck(baseEdit, -1), null);
    assert.equal(fixCheck.dropCustomCheck(baseEdit, 1), null);

    assert.throws(() => fixCheck.addCustomCheck(baseEdit, validDraft, -1), /Invariant violation/);
    assert.throws(() => fixCheck.dropCustomCheck(baseEdit, 0.5), /Invariant violation/);
  });

  it("resolves focus targets after adding and dropping custom checks", () => {
    assert.deepEqual(fixCheck.focusTargetAfterAdd({ isEditing: true, count: 3, checksMax: 4 }), {
      kind: "draft-name",
    });
    assert.deepEqual(fixCheck.focusTargetAfterAdd({ isEditing: true, count: 4, checksMax: 4 }), {
      kind: "edit-toggle",
    });
    assert.deepEqual(fixCheck.focusTargetAfterAdd({ isEditing: false, count: 3, checksMax: 4 }), {
      kind: "none",
    });

    assert.deepEqual(
      fixCheck.focusTargetAfterDrop({
        isEditing: true,
        removedIndex: 0,
        remainingAddedCount: 2,
        count: 3,
        checksMax: 4,
      }),
      { kind: "remove", index: 0 },
    );
    assert.deepEqual(
      fixCheck.focusTargetAfterDrop({
        isEditing: true,
        removedIndex: 1,
        remainingAddedCount: 2,
        count: 3,
        checksMax: 4,
      }),
      { kind: "remove", index: 1 },
    );
    assert.deepEqual(
      fixCheck.focusTargetAfterDrop({
        isEditing: true,
        removedIndex: 2,
        remainingAddedCount: 2,
        count: 3,
        checksMax: 4,
      }),
      { kind: "remove", index: 1 },
    );
    assert.deepEqual(
      fixCheck.focusTargetAfterDrop({
        isEditing: true,
        removedIndex: 0,
        remainingAddedCount: 0,
        count: 3,
        checksMax: 4,
      }),
      { kind: "draft-name" },
    );
    assert.deepEqual(
      fixCheck.focusTargetAfterDrop({
        isEditing: true,
        removedIndex: 0,
        remainingAddedCount: 0,
        count: 4,
        checksMax: 4,
      }),
      { kind: "edit-toggle" },
    );
    assert.deepEqual(
      fixCheck.focusTargetAfterDrop({
        isEditing: false,
        removedIndex: 0,
        remainingAddedCount: 1,
        count: 2,
        checksMax: 4,
      }),
      { kind: "none" },
    );

    assert.throws(
      () =>
        fixCheck.focusTargetAfterDrop({
          isEditing: true,
          removedIndex: -1,
          remainingAddedCount: 0,
          count: 1,
          checksMax: 4,
        }),
      /Invariant violation/,
    );
    assert.throws(
      () =>
        fixCheck.focusTargetAfterDrop({
          isEditing: true,
          removedIndex: 0,
          remainingAddedCount: 3,
          count: 2,
          checksMax: 4,
        }),
      /Invariant violation/,
    );
  });
});
