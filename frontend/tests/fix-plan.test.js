import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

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
      comparison: "above",
      threshold: 0.01,
      windowMinutes: 10,
      before: 0.05,
    },
    {
      title: "Request volume",
      role: "problem",
      source: "metrics",
      comparison: "below",
      threshold: 10,
      windowMinutes: 10,
      before: 50,
    },
  ],
  watchHours: 24,
  watchHoursMin: 1,
  watchHoursMax: 72,
  starts: "Starts after the fix is merged.",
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
  vite = await createTestViteServer({ appType: "custom" });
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
  it("rejects a stale form that would silently drop a custom check", () => {
    const parse = fixCheck.parsePlanEdit;
    assert.deepEqual(parse(JSON.stringify(baseEdit)), baseEdit);
    assert.deepEqual(parse(JSON.stringify({ ...baseEdit, added: [] })), baseEdit);
    assert.equal(parse(JSON.stringify({ ...baseEdit, added: [{ source: "logs" }] })), null);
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

    const withoutProblem = render(FixPlan, {
      props: {
        plan: basePlan,
        edit: {
          ...baseEdit,
          kept: [],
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
});
