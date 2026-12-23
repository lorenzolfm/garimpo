import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

const DISABLED = /\sdisabled(?:=""|\s|>)/;

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/analyses")} */
let analysesLib;
/** @type {typeof import("../src/lib/server/analyses")} */
let server;
/** @type {typeof import("../src/lib/proto/garimpo/v1/analyses")} */
let proto;
/** @type {typeof import("../src/lib/proto/garimpo/v1/observability")} */
let observabilityProto;
/** @type {import("svelte").Component<any>} */
let AnalysisPanel;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  analysesLib = /** @type {typeof analysesLib} */ (
    await vite.ssrLoadModule("/src/lib/analyses.ts")
  );
  server = /** @type {typeof server} */ (await vite.ssrLoadModule("/src/lib/server/analyses.ts"));
  proto = /** @type {typeof proto} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/analyses.ts")
  );
  observabilityProto = /** @type {typeof observabilityProto} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/observability.ts")
  );
  AnalysisPanel = (await vite.ssrLoadModule("/src/lib/components/analyses/AnalysisPanel.svelte"))
    .default;
});

after(async () => {
  await vite.close();
});

/** @param {Partial<import("../src/lib/proto/garimpo/v1/analyses").Analysis>} [over] */
function analysis(over = {}) {
  return server.analysisView(
    proto.Analysis.create({
      publicId: "01900000-0000-7000-8000-0000000000b1",
      kind: proto.AnalysisKind.INVESTIGATE,
      trigger: proto.AnalysisTrigger.DAILY,
      state: proto.AnalysisState.COMPLETED,
      attempts: 1,
      attemptsMax: 3,
      harness: "claude",
      model: "sonnet",
      inputTokens: 12345n,
      outputTokens: 678n,
      summary: "Errors follow the deploy.",
      ...over,
    }),
  );
}

const budgets = {
  usedToday: 4,
  perDayMax: 20,
  usedTodayByProject: 2,
  perProjectPerDayMax: 5,
  resetsAt: "2026-12-20T00:00:00.000Z",
  spent: null,
};

/**
 * @param {object | null} overview
 * @param {object} [over]
 */
function panel(overview, over = {}) {
  return render(AnalysisPanel, {
    props: {
      slug: "elo",
      analysis: overview === null ? null : { enabled: true, budgets, analyses: [], ...overview },
      problem: null,
      error: null,
      message: null,
      mapped: true,
      ...over,
    },
  }).body;
}

/**
 * @param {string} body
 * @param {string} label
 */
function button(body, label) {
  const found = (body.match(/<button\b[\s\S]*?<\/button>/g) ?? []).find((tag) =>
    tag.includes(label),
  );
  assert.ok(found, `expected a button "${label}"`);
  return found;
}

describe("analyses read from the server", () => {
  it("refuses a state the page doesn't know", () => {
    assert.throws(
      () => analysis({ state: proto.AnalysisState.UNSPECIFIED }),
      /Unexpected AnalysisState enum value/,
    );
  });

  it("keeps a failure apart from no failure", () => {
    assert.equal(analysis().lastFailure, null);
    assert.equal(analysis({ lastFailure: proto.AnalysisFailure.TIMEOUT }).lastFailure, "timeout");
  });
});

describe("analysis panel", () => {
  it("is off until someone turns it on, and says where the data goes", () => {
    const body = panel({ enabled: false });
    assert.match(body, /goes to the agent's provider/);
    assert.match(body, /Nothing is read or sent while analysis is off/);
    assert.doesNotMatch(button(body, "Turn analysis on"), DISABLED);
    assert.doesNotMatch(body, /Propose probes/);
  });

  it("can't be turned on for a project without a scope", () => {
    const body = panel({ enabled: false }, { mapped: false });
    assert.match(button(body, "Turn analysis on"), DISABLED);
    assert.match(body, /an agent only reads a mapped project/);
  });

  it("says which budget is spent, and stops asking", () => {
    const open = panel({});
    assert.match(open, /2 of 5 for this project, 4 of 20 for all projects/);
    assert.doesNotMatch(button(open, "Propose probes"), DISABLED);

    const project = panel({ budgets: { ...budgets, usedTodayByProject: 5, spent: "project" } });
    assert.match(project, /This project used its 5 analyses of today/);
    assert.match(button(project, "Propose probes"), DISABLED);
    assert.match(button(project, "Review project"), DISABLED);

    const day = panel({ budgets: { ...budgets, usedToday: 20, spent: "day" } });
    assert.match(day, /All projects together used today's 20 analyses/);
  });

  it("shows insights with their evidence, and what garimpo rejected", () => {
    const body = panel({
      analyses: [
        analysis({
          insights: [
            proto.AnalystInsight.create({
              publicId: "01900000-0000-7000-8000-0000000000c1",
              severity: observabilityProto.ProjectProbeSeverity.HIGH,
              title: "Checkout <b>fails</b>",
              summary: "One in ten requests fails.",
              action: "Roll back the deploy.",
              evidence: [
                {
                  resultId: "r1",
                  query: "sum(rate(http_5xx[5m]))",
                  measure: "last",
                  citedValue: 0.1,
                  observedValue: 0.104,
                },
              ],
              databaseEvidence: [
                {
                  resultId: "r2",
                  savedQuery: "stuck-quotes",
                  query: "SELECT count(*) AS stuck FROM quotes",
                  column: "stuck",
                  citedValue: 4,
                  observedValue: 5,
                },
                {
                  resultId: "r3",
                  query: "SELECT id FROM quotes",
                  citedValue: 7,
                  observedValue: 7,
                },
              ],
            }),
          ],
          rejections: [
            {
              item: proto.AnalysisItem.INSIGHT,
              title: "Disk is full",
              reason: proto.AnalysisRejectionReason.VALUE_NOT_REPRODUCED,
            },
          ],
        }),
      ],
    });
    assert.match(body, /Daily review/);
    assert.match(body, /12,345 in, 678 out/);
    assert.match(body, /Checkout &lt;b>fails&lt;\/b>/);
    assert.match(body, /0\.104, cited as\s+0\.1/);
    assert.match(body, /stuck = 5, cited as\s+4:\s+stuck-quotes: SELECT count/);
    assert.match(body, /rows = 7, cited as\s+7:\s+SELECT id/);
    assert.match(body, /1 rejected by garimpo/);
    assert.match(body, /“Disk is full”: the cited value no longer holds/);
  });

  it("shows a proposed probe as not running, with no way to accept it yet", () => {
    const body = panel({
      analyses: [
        analysis({
          kind: proto.AnalysisKind.OBSERVE,
          trigger: proto.AnalysisTrigger.MANUAL,
          proposedProbes: [
            proto.ProposedProbe.create({
              publicId: "01900000-0000-7000-8000-0000000000d1",
              name: "http-5xx",
              kind: observabilityProto.ProjectProbeKind.METRICS,
              query: "sum(rate(http_5xx[5m]))",
              windowSeconds: 900,
              severity: observabilityProto.ProjectProbeSeverity.WARNING,
              rationale: "Nothing watches errors.",
              pointsEvaluated: 168,
              pointsFired: 3,
            }),
          ],
        }),
      ],
    });
    assert.match(body, /Proposed, not running/);
    assert.match(body, /3 of 168 points in 7 days/);
    assert.doesNotMatch(body, /Accept|Reject/);
  });

  it("tells a retry from a failure", () => {
    const lastFailure = proto.AnalysisFailure.TIMEOUT;
    const queued = panel({
      analyses: [analysis({ state: proto.AnalysisState.QUEUED, lastFailure })],
    });
    assert.match(queued, /The last attempt failed: it ran out of time\./);
    const failed = panel({
      analyses: [analysis({ state: proto.AnalysisState.FAILED, lastFailure })],
    });
    assert.doesNotMatch(failed, /The last attempt failed/);
    assert.match(failed, /it ran out of time\./);
  });

  it("keeps the page when the analyses don't load", () => {
    const body = panel(null, { problem: "garimpo didn't answer." });
    assert.match(body, /The analyses didn't load/);
    assert.match(body, /garimpo didn't answer\./);
  });

  it("renders probe prefill, query copy, insight hand-off, and project insights links", () => {
    const body = panel(
      {
        analyses: [
          analysis({
            kind: proto.AnalysisKind.OBSERVE,
            trigger: proto.AnalysisTrigger.MANUAL,
            proposedProbes: [
              proto.ProposedProbe.create({
                publicId: "01900000-0000-7000-8000-0000000000d2",
                name: "http-5xx-rate",
                kind: observabilityProto.ProjectProbeKind.METRICS,
                query: 'sum(rate(http_requests_total{status=~"5.."}[5m]))',
                windowSeconds: 300,
                severity: observabilityProto.ProjectProbeSeverity.WARNING,
                rationale: "Catches sustained 5xx spikes.",
                pointsEvaluated: 168,
                pointsFired: 3,
              }),
            ],
            insights: [
              proto.AnalystInsight.create({
                publicId: "01900000-0000-7000-8000-0000000000c2",
                severity: observabilityProto.ProjectProbeSeverity.HIGH,
                title: "Elevated 5xx on ingest worker",
                summary: "Three 5-minute windows exceeded 6%.",
                action: "Raise DB_POOL_MAX_CONNS from 16 to 32.",
                evidence: [],
              }),
            ],
          }),
        ],
      },
      {
        onLoadProbe: () => {},
        onTrackInsight: () => {},
      },
    );
    assert.match(body, /href="\/insights\?project=elo"/);
    assert.match(body, /Project insights →/);
    assert.match(body, /Load into probe editor/);
    assert.match(body, /Copy query/);
    assert.match(body, /Track in Insights/);
    assert.match(body, /View project insights →/);

    const busyBody = panel(
      {
        analyses: [
          analysis({
            kind: proto.AnalysisKind.OBSERVE,
            trigger: proto.AnalysisTrigger.MANUAL,
            proposedProbes: [
              proto.ProposedProbe.create({
                publicId: "01900000-0000-7000-8000-0000000000d3",
                name: "http-5xx-rate",
                kind: observabilityProto.ProjectProbeKind.METRICS,
                query: 'sum(rate(http_requests_total{status=~"5.."}[5m]))',
                windowSeconds: 300,
                severity: observabilityProto.ProjectProbeSeverity.WARNING,
                rationale: "Catches sustained 5xx spikes.",
                pointsEvaluated: 168,
                pointsFired: 3,
              }),
            ],
          }),
        ],
      },
      {
        loadProbeDisabled: true,
        onLoadProbe: () => {},
      },
    );
    assert.match(button(busyBody, "Load into probe editor"), DISABLED);
  });

  it("sanitizes and truncates long UTF-8 analyst insight drafts to the insight limits", () => {
    const encoder = new TextEncoder();
    const longTitle = `${"é".repeat(120)}\n\twith\u0007control`;
    const longAction = `${"€".repeat(450)}\r\nnext\u0007line\tkept`;
    const draft = analysesLib.buildAnalysisInsightDraft({
      title: longTitle,
      action: longAction,
    });

    assert.equal(draft.metric, "failure_rate");
    assert.equal(draft.scope, "project");
    assert.ok(encoder.encode(draft.title).length <= 200);
    assert.ok(draft.title.endsWith("…"));
    assert.doesNotMatch(draft.title, /[\u0000-\u001f\u007f]/);

    assert.ok(encoder.encode(draft.action).length <= 1024);
    assert.ok(draft.action.endsWith("…"));
    assert.doesNotMatch(draft.action, /[\u0000-\u0008\u000b-\u001f\u007f]/);

    const short = analysesLib.buildAnalysisInsightDraft({
      title: "  Pool\nexhaustion\u0007 ",
      action: "  Line 1\r\n\tLine 2\u0007  ",
    });
    assert.equal(short.title, "Pool exhaustion");
    assert.equal(short.action, "Line 1\n\tLine 2");
  });
});
