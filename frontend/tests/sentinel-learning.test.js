import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";
import {
  PROBE_SORT_OPTIONS,
  cancelDecisionConfirm,
  decisionCancelId,
  decisionConfirmPrompt,
  decisionSubmitLabel,
  decisionTriggerId,
  isConfirmingAction,
  isConfirmingChange,
  isPendingAction,
  openDecisionConfirm,
  precisionTone,
  sortProbes,
} from "../src/lib/sentinel-learning.ts";

describe("sentinel-learning confirmation helpers", () => {
  it("opens, switches, and cancels confirmation targets when idle", () => {
    const first = openDecisionConfirm(null, null, { changeId: "5", action: "reject" });
    assert.deepEqual(first, { changeId: "5", action: "reject" });
    assert.equal(isConfirmingChange(first, "5"), true);
    assert.equal(isConfirmingChange(first, "6"), false);
    assert.equal(isConfirmingAction(first, "5", "reject"), true);
    assert.equal(isConfirmingAction(first, "5", "accept"), false);

    const switched = openDecisionConfirm(first, null, { changeId: "6", action: "accept" });
    assert.deepEqual(switched, { changeId: "6", action: "accept" });

    assert.equal(cancelDecisionConfirm(switched, null), null);
    assert.equal(isConfirmingChange(null, "6"), false);
  });

  it("ignores open and cancel transitions while a decision is pending", () => {
    const current = { changeId: "5", action: /** @type {const} */ ("reject") };
    const pending = { changeId: "5", action: /** @type {const} */ ("reject") };

    assert.deepEqual(
      openDecisionConfirm(current, pending, { changeId: "6", action: "accept" }),
      current,
    );
    assert.deepEqual(cancelDecisionConfirm(current, pending), current);
    assert.equal(isPendingAction(pending, "5", "reject"), true);
    assert.equal(isPendingAction(pending, "5", "accept"), false);
    assert.equal(isPendingAction(null, "5", "reject"), false);
  });

  it("builds deterministic focus IDs, prompts, and pending labels", () => {
    assert.equal(decisionTriggerId("42", "reject"), "learning-trigger-reject-42");
    assert.equal(decisionCancelId("42", "reject"), "learning-cancel-reject-42");

    assert.equal(decisionSubmitLabel("accept", false), "Confirm accept");
    assert.equal(decisionSubmitLabel("reject", false), "Confirm reject");
    assert.equal(decisionSubmitLabel("revert", false), "Confirm revert");

    assert.equal(decisionSubmitLabel("accept", true), "Accepting...");
    assert.equal(decisionSubmitLabel("reject", true), "Rejecting...");
    assert.equal(decisionSubmitLabel("revert", true), "Reverting...");

    assert.match(decisionConfirmPrompt("accept"), /next sweep/i);
    assert.match(decisionConfirmPrompt("reject"), /permanently discards/i);
    assert.match(decisionConfirmPrompt("revert"), /permanently marks/i);
  });
});

describe("sentinel-learning probe triage helpers", () => {
  it("maps probe precision ratios to semantic StatusBadge tones", () => {
    assert.equal(precisionTone(null), "neutral");
    assert.equal(precisionTone(Number.NaN), "neutral");
    assert.equal(precisionTone(0), "error");
    assert.equal(precisionTone(0.25), "error");
    assert.equal(precisionTone(0.49), "error");
    assert.equal(precisionTone(0.5), "warning");
    assert.equal(precisionTone(0.71), "warning");
    assert.equal(precisionTone(0.79), "warning");
    assert.equal(precisionTone(0.8), "ok");
    assert.equal(precisionTone(1), "ok");
  });

  it("sorts probes by lowest precision first with null last and dismissed tie-breaker", () => {
    const probes = [
      { probe: "healthy", project: "garimpo", precision: 1, dismissed: 0, raised: 11 },
      { probe: "no-data", project: "garimpo", precision: null, dismissed: 4, raised: 4 },
      { probe: "noisy-a", project: "homelab", precision: 0.25, dismissed: 2, raised: 8 },
      { probe: "noisy-b", project: "garimpo", precision: 0.25, dismissed: 6, raised: 12 },
      { probe: "medium", project: "homelab", precision: 0.71, dismissed: 2, raised: 9 },
    ];
    const originalOrder = probes.map((p) => p.probe);

    const byPrecision = sortProbes(probes);
    assert.deepEqual(
      byPrecision.map((p) => p.probe),
      ["noisy-b", "noisy-a", "medium", "healthy", "no-data"],
    );
    assert.deepEqual(
      probes.map((p) => p.probe),
      originalOrder,
    );

    const byDismissed = sortProbes(probes, "dismissed");
    assert.deepEqual(
      byDismissed.map((p) => p.probe),
      ["noisy-b", "no-data", "noisy-a", "medium", "healthy"],
    );

    const byRaised = sortProbes(probes, "raised");
    assert.deepEqual(
      byRaised.map((p) => p.probe),
      ["noisy-b", "healthy", "medium", "noisy-a", "no-data"],
    );

    assert.deepEqual(
      PROBE_SORT_OPTIONS.map((o) => o.value),
      ["precision", "dismissed", "raised"],
    );
  });
});

describe("Learning.svelte SSR rendering", () => {
  /** @type {import("vite").ViteDevServer} */
  let vite;
  /** @type {typeof import("svelte/server").render} */
  let render;
  /** @type {import("svelte").Component<any>} */
  let Learning;

  before(async () => {
    vite = await createServer({
      logLevel: "error",
      server: { middlewareMode: true, hmr: false },
      appType: "custom",
    });
    ({ render } = await vite.ssrLoadModule("svelte/server"));
    Learning = (await vite.ssrLoadModule("/src/lib/components/inbox/Learning.svelte")).default;
  });

  after(async () => {
    await vite.close();
  });

  it("renders SectionHeading, suggestedAt, CopyButton, sorted probes, and button triggers", () => {
    const emptyOpinions = { useful: 0, notWorthIt: 0, expected: 0, wrong: 0 };
    const learning = {
      scorecard: {
        since: "2026-12-01T00:00:00.000Z",
        until: "2026-12-24T00:00:00.000Z",
        total: {
          raised: 38,
          acted: 21,
          dismissed: 7,
          ignored: 6,
          undecided: 4,
          precision: 0.74,
          minutesToAction: 42,
        },
        fixes: { gone: 4, reduced: 1, unchanged: 1, tooEarly: 0, unknown: 0 },
        regrades: { up: 1, down: 2 },
        opinions: emptyOpinions,
        probes: [
          {
            probe: "cargo-audit-cve",
            project: "garimpo",
            kind: "security",
            raised: 11,
            acted: 10,
            dismissed: 0,
            ignored: 1,
            undecided: 0,
            precision: 1,
            minutesToAction: 18,
            regrades: { up: 0, down: 0 },
            opinions: emptyOpinions,
          },
          {
            probe: "stale-lockfile",
            project: "garimpo",
            kind: "ci",
            raised: 12,
            acted: 2,
            dismissed: 6,
            ignored: 4,
            undecided: 0,
            precision: 0.25,
            minutesToAction: 180,
            regrades: { up: 0, down: 1 },
            opinions: emptyOpinions,
          },
          {
            probe: "flaky-nix-cache",
            project: "homelab",
            kind: "ci",
            raised: 9,
            acted: 5,
            dismissed: 2,
            ignored: 2,
            undecided: 0,
            precision: 0.71,
            minutesToAction: 45,
            regrades: { up: 0, down: 0 },
            opinions: emptyOpinions,
          },
        ],
      },
      suggested: [
        {
          id: "7",
          title: "Raise threshold for stale-lockfile on garimpo",
          status: "suggested",
          evidence: ["6 of 12 findings were dismissed."],
          fileText: "[probes.stale-lockfile.projects.garimpo]\nstale_days = 14\n",
          fingerprints: ["8a3f9c21", "4e1b7d04"],
          digest: "ab".repeat(32),
          suggestedAt: "2026-12-24T10:00:00.000Z",
          decidedAt: null,
          revertedAt: null,
        },
      ],
      accepted: [
        {
          id: "8",
          title: "Ignore flaky cache timeout on homelab",
          status: "accepted",
          evidence: ["Dismissed 4 times."],
          fileText: null,
          fingerprints: [],
          digest: "cd".repeat(32),
          suggestedAt: "2026-12-20T10:00:00.000Z",
          decidedAt: "2026-12-21T10:00:00.000Z",
          revertedAt: null,
        },
      ],
      past: [
        {
          id: "9",
          title: "Old proposal",
          status: "rejected",
          evidence: [],
          fileText: null,
          fingerprints: [],
          digest: "ef".repeat(32),
          suggestedAt: "2026-12-10T10:00:00.000Z",
          decidedAt: "2026-12-11T10:00:00.000Z",
          revertedAt: null,
        },
      ],
    };

    const { body } = render(Learning, { props: { learning } });
    const plain = body.replaceAll(/<!--[^>]*-->/g, "").replaceAll(/\s+/g, " ");

    assert.match(plain, /<h3 id="scorecard"[^>]*>Is Sentinel worth your attention\?<\/h3>/);
    assert.match(plain, /<h3 id="outcomes-by-probe"[^>]*>Outcomes by probe<\/h3>/);
    assert.match(plain, /<h3 id="suggested"[^>]*>Suggested changes<\/h3>/);
    assert.match(plain, /<h3 id="accepted"[^>]*>Accepted changes<\/h3>/);
    assert.match(plain, /<h3 id="past"[^>]*>Rejected and reverted<\/h3>/);

    assert.match(plain, /Suggested <time[^>]*datetime="2026-12-24T10:00:00\.000Z"/);
    assert.match(plain, /Affected findings \(2\)/);
    assert.match(plain, /Copy config/);
    assert.match(plain, /role="status"[^>]*aria-live="polite"/);

    assert.ok(plain.indexOf("stale-lockfile") < plain.indexOf("flaky-nix-cache"));
    assert.ok(plain.indexOf("flaky-nix-cache") < plain.indexOf("cargo-audit-cve"));
    assert.match(plain, /href="\/projects\/garimpo"[^>]*>garimpo<\/a>/);
    assert.match(plain, /href="\/projects\/homelab"[^>]*>homelab<\/a>/);
    assert.match(plain, /text-status-error-text[^>]*>.*25%/);
    assert.match(plain, /text-status-warning-text[^>]*>.*71%/);
    assert.match(plain, /text-status-ok-text[^>]*>.*100%/);

    assert.doesNotMatch(plain, /<form[^>]*action="\?\/(?:accept|reject|revert)"/);
    assert.match(plain, /<button[^>]*type="button"[^>]*id="learning-trigger-accept-7"/);
    assert.match(plain, /<button[^>]*type="button"[^>]*id="learning-trigger-reject-7"/);
    assert.match(plain, /<button[^>]*type="button"[^>]*id="learning-trigger-revert-8"/);
  });
});
