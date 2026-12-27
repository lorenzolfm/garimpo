import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";
import {
  PROBE_SORT_OPTIONS,
  decisionCancelId,
  decisionConfirmPrompt,
  decisionSubmitLabel,
  decisionTriggerId,
  openDecision,
  precisionTone,
  sortProbes,
  transitionDecision,
} from "../src/lib/sentinel-learning.ts";

/** @typedef {import("../src/lib/sentinel-learning").DecisionFlow} DecisionFlow */

const rejectFive = { changeId: "5", action: /** @type {const} */ ("reject") };
const acceptSix = { changeId: "6", action: /** @type {const} */ ("accept") };
/** @type {DecisionFlow} */
const idle = { phase: "idle" };
/** @type {DecisionFlow} */
const confirming = { phase: "confirming", target: rejectFive };
/** @type {DecisionFlow} */
const submitting = { phase: "submitting", target: rejectFive };

describe("sentinel-learning decision flow", () => {
  it("asks, switches, dismisses, submits and settles", () => {
    assert.deepEqual(transitionDecision(idle, { kind: "request", target: rejectFive }), confirming);
    assert.deepEqual(transitionDecision(confirming, { kind: "request", target: acceptSix }), {
      phase: "confirming",
      target: acceptSix,
    });
    assert.deepEqual(transitionDecision(confirming, { kind: "dismiss" }), idle);
    assert.deepEqual(transitionDecision(confirming, { kind: "submit" }), submitting);
    assert.deepEqual(transitionDecision(submitting, { kind: "settled" }), idle);
  });

  it("submits only what was asked, and keeps a submission until it settles", () => {
    assert.equal(transitionDecision(idle, { kind: "submit" }), idle);
    assert.equal(transitionDecision(idle, { kind: "dismiss" }), idle);
    assert.equal(transitionDecision(confirming, { kind: "settled" }), confirming);
    assert.equal(
      transitionDecision(submitting, { kind: "request", target: acceptSix }),
      submitting,
    );
    assert.equal(transitionDecision(submitting, { kind: "dismiss" }), submitting);
    assert.equal(transitionDecision(submitting, { kind: "submit" }), submitting);
  });

  it("opens only on the change it is about, while that change still offers the action", () => {
    const suggested = [
      { action: /** @type {const} */ ("accept"), text: "Accept" },
      { action: /** @type {const} */ ("reject"), text: "Reject" },
    ];
    const accepted = [{ action: /** @type {const} */ ("revert"), text: "Revert" }];

    assert.equal(openDecision(idle, "5", suggested), null);
    assert.equal(openDecision(confirming, "6", suggested), null);
    assert.deepEqual(openDecision(confirming, "5", suggested), {
      action: "reject",
      isSubmitting: false,
    });
    assert.deepEqual(openDecision(submitting, "5", suggested), {
      action: "reject",
      isSubmitting: true,
    });
    assert.equal(openDecision({ phase: "submitting", target: acceptSix }, "6", accepted), null);
  });

  it("builds deterministic focus IDs, prompts, and pending labels", () => {
    assert.equal(decisionTriggerId(rejectFive), "learning-trigger-reject-5");
    assert.equal(decisionCancelId(rejectFive), "learning-cancel-reject-5");

    /** @param {import("../src/lib/server/sentinel").SentinelDecision} action */
    const labels = (action) =>
      [false, true].map((isSubmitting) => decisionSubmitLabel({ action, isSubmitting }));
    assert.deepEqual(labels("accept"), ["Confirm accept", "Accepting…"]);
    assert.deepEqual(labels("reject"), ["Confirm reject", "Rejecting…"]);
    assert.deepEqual(labels("revert"), ["Confirm revert", "Reverting…"]);
  });

  it("says what each decision does, and which ones can't be undone", () => {
    assert.match(decisionConfirmPrompt("accept"), /from the next sweep\. You can revert it/);
    assert.doesNotMatch(decisionConfirmPrompt("accept"), /snooze/);
    assert.match(decisionConfirmPrompt("reject"), /can't be undone.*again for 90 days/);
    assert.match(decisionConfirmPrompt("revert"), /ends any snooze it made.*can't be undone/);
    assert.match(decisionConfirmPrompt("revert"), /again for 90 days/);
  });
});

describe("sentinel-learning probe triage helpers", () => {
  it("maps probe precision ratios to semantic StatusBadge tones", () => {
    assert.equal(precisionTone(null), "neutral");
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

    const byPrecision = sortProbes(probes, "precision");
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

describe("sentinel-learning probe ties", () => {
  it("breaks ties by most dismissed, lowest precision, most raised, then the given order", () => {
    const probes = [
      { probe: "z-first", precision: 0.5, dismissed: 2, raised: 9 },
      { probe: "a-second", precision: 0.5, dismissed: 2, raised: 9 },
      { probe: "imprecise", precision: 0.25, dismissed: 2, raised: 9 },
      { probe: "dismissed", precision: 0.5, dismissed: 3, raised: 9 },
      { probe: "raised", precision: 0.5, dismissed: 2, raised: 10 },
      { probe: "no-data", precision: null, dismissed: 2, raised: 9 },
    ];
    /** @param {import("../src/lib/sentinel-learning").ProbeSortKey} sortBy */
    const sorted = (sortBy) => sortProbes(probes, sortBy).map((p) => p.probe);
    const tied = ["z-first", "a-second"];
    assert.deepEqual(sorted("precision"), ["imprecise", "dismissed", "raised", ...tied, "no-data"]);
    assert.deepEqual(sorted("dismissed"), ["dismissed", "imprecise", "raised", ...tied, "no-data"]);
    assert.deepEqual(sorted("raised"), ["raised", "dismissed", "imprecise", ...tied, "no-data"]);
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
    assert.match(plain, /<h3 id="outcomes-by-check"[^>]*>Outcomes by check<\/h3>/);
    assert.match(plain, /<h3 id="suggested"[^>]*>Suggested changes<\/h3>/);
    assert.match(plain, /<h3 id="accepted"[^>]*>Accepted changes<\/h3>/);
    assert.match(plain, /<h3 id="past"[^>]*>Rejected and reverted<\/h3>/);

    assert.match(plain, /Suggested <time[^>]*datetime="2026-12-24T10:00:00\.000Z"/);
    assert.match(plain, /Affected findings \(2\)/);
    assert.match(plain, /<span title="stale-lockfile">Stale lockfile<\/span>/);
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
