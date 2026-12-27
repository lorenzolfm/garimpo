import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let FixPlan;

const fixPlanPath = resolve(import.meta.dirname, "../src/lib/components/inbox/FixPlan.svelte");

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

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  FixPlan = (await vite.ssrLoadModule("/src/lib/components/inbox/FixPlan.svelte")).default;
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
    const [toggle] = body.match(/<button\b[^>]*>[\s\S]*?Edit the checks[\s\S]*?<\/button>/) ?? [];
    assert.ok(toggle, "expected Edit the checks button");
    assert.match(toggle, /\baria-expanded="false"/);
    assert.doesNotMatch(toggle, /\baria-pressed=/);
  });

  it("marks the missing-problem warning with role='alert' when no problem check remains", () => {
    const withProblem = render(FixPlan, {
      props: { plan: basePlan, edit: baseEdit, onedit: () => {} },
    });
    assert.doesNotMatch(withProblem.body, /Keep at least one check/);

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

  it("restores focus via await tick() after add() and drop()", () => {
    const source = readFileSync(fixPlanPath, "utf8");
    assert.match(source, /import \{ tick \} from "svelte";/);
    assert.match(source, /bind:element=\{editToggleButton\}/);
    assert.match(source, /bind:element=\{draftNameInput\}/);
    assert.match(source, /bind:element=\{removeButtons\[at\]\}/);
    const addFocusPattern = new RegExp(
      "async function add\\(\\) \\{[\\s\\S]*?await tick\\(\\);[\\s\\S]*?" +
        "draftNameInput\\.focus\\(\\);[\\s\\S]*?editToggleButton\\?\\.focus\\(\\);[\\s\\S]*?\\}",
    );
    const dropFocusPattern = new RegExp(
      "async function drop\\(at: number\\) \\{[\\s\\S]*?await tick\\(\\);[\\s\\S]*?" +
        "Math\\.min\\(at, remaining - 1\\)[\\s\\S]*?" +
        "\\(nextRemove \\?\\? draftNameInput \\?\\? editToggleButton\\)\\?\\.focus\\(\\);" +
        "[\\s\\S]*?\\}",
    );
    assert.match(source, addFocusPattern);
    assert.match(source, dropFocusPattern);
  });
});
