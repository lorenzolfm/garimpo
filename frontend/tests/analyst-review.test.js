import assert from "node:assert/strict";
import { after, before, beforeEach, describe, it } from "node:test";
import { status } from "@grpc/grpc-js";
import { refused, startFakeGarimpo } from "./fake-garimpo.js";

const insightId = "01900000-0000-7000-8000-0000000000c1";
const proposalId = "01900000-0000-7000-8000-0000000000d1";
const observabilityPath = "/projects/elo/observability";
const insightPath = `${observabilityPath}/insights/${insightId}`;
const issueUrl = "https://github.com/acme/elo/issues/7";
const at = { seconds: 1_790_000_000n, nanos: 0 };

/** @type {Awaited<ReturnType<typeof startFakeGarimpo>>} */
let app;
/** @type {typeof import("../src/lib/proto/garimpo/v1/analyses")} */
let proto;
/** @type {typeof import("../src/lib/proto/garimpo/v1/observability")} */
let observability;
/** @type {{ method: string; request: any }[]} */
let calls;
/** @type {{ code: number; message: string } | null} */
let refusal;
/** @type {import("../src/lib/proto/garimpo/v1/analyses").GetAnalystInsightResponse} */
let detail;

/** @param {number[]} values */
function points(values) {
  return values.map((value, index) => ({
    unixSeconds: 1_790_000_000n + BigInt(index * 60),
    value,
  }));
}

before(async () => {
  app = await startFakeGarimpo();
  const { register, vite } = app;
  const { AdminService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/admin/v1/admin.ts");
  const { RunsService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/runs.ts");
  proto = /** @type {typeof proto} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/analyses.ts")
  );
  observability = /** @type {typeof observability} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/observability.ts")
  );
  register(AdminService, () => ({ publicId: "admin", totpEnabled: true }));
  const project = {
    id: 7n,
    publicId: "01900000-0000-7000-8000-000000000001",
    slug: "elo",
    githubOwner: "acme",
    githubRepo: "elo",
    githubRepoId: 90256n,
    installationId: 42n,
    defaultBranch: "main",
    visibility: 1,
    enabled: true,
    createdAt: at,
    updatedAt: at,
    mode: 1,
  };
  register(RunsService, () => ({ project }), false);
  register(proto.ProjectAnalysisService, (method, request) => {
    calls.push({ method, request });
    if (refusal && method !== "GetAnalystInsight") {
      throw refused(refusal);
    }
    switch (method) {
      case "GetAnalystInsight":
        return detail;
      case "FileAnalystInsight":
        return { issueNumber: 7, issueUrl };
      case "TryProbe":
        return { pointsEvaluated: 3, pointsFired: 1, points: points([1, 2, 9]) };
      case "AcceptProbe":
        return { probePublicId: proposalId, probeName: request.name };
      default:
        return {};
    }
  });
});

after(async () => {
  await app.stop();
});

/**
 * @param {string} title
 * @param {string} issueBody
 */
function option(title, issueBody) {
  return proto.SuggestionOption.create({
    title,
    summary: "Go back.",
    impact: "Requests answer.",
    scope: "One deploy.",
    risk: "Little.",
    riskLevel: proto.SuggestionLevel.LOW,
    issueTitle: "Checkout fails",
    issueBody,
  });
}

beforeEach(() => {
  calls = [];
  refusal = null;
  detail = proto.GetAnalystInsightResponse.create({
    insight: {
      publicId: insightId,
      severity: observability.ProjectProbeSeverity.HIGH,
      title: "Checkout <b>fails</b>",
      summary: "One in ten requests fails.",
      importance: "People can't pay.",
      action: "Go back.",
      confidence: proto.SuggestionLevel.MEDIUM,
      state: proto.AnalystInsightState.OPEN,
      harness: "claude",
      model: "sonnet",
      createdAt: at,
      evidence: [
        {
          resultId: "r1",
          kind: observability.ProjectProbeKind.METRICS,
          query: "sum(rate(http_5xx[5m]))",
          measure: "max",
          citedValue: 4.4,
          observedValue: 4.5,
          windowStart: at,
          windowEnd: at,
          points: points([1, 2, 4.5]),
          exploreUrl: "https://grafana.example/explore?a=1",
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
          askedAt: at,
        },
      ],
    },
    projectSlug: "elo",
    options: [option("Roll back", "Body one"), option("Fix it", "Body two")],
    recommendedOption: 1,
    issueFooter: "Filed by a person.",
    repository: "acme/elo",
    isPublic: true,
    canFile: true,
  });
});

/** @param {string} method */
function requestOf(method) {
  return calls.find((call) => call.method === method)?.request;
}

describe("an insight of the analyst", () => {
  it("says what happens, why it matters, who wrote it, and draws its evidence", async () => {
    const { status: code, body } = await app.page(insightPath);
    assert.equal(code, 200);
    assert.match(body, /Checkout &lt;b>fails&lt;\/b>/);
    assert.match(body, /One in ten requests fails\./);
    assert.match(body, /People can't pay\./);
    assert.match(body, /Written by claude with sonnet/);
    assert.match(body, /medium confidence/);
    assert.match(body, /aria-label="Chart of sum\(rate\(http_5xx\[5m\]\)\): from 1 to 4\.5, 3/);
    assert.match(body, /href="https:\/\/grafana\.example\/explore\?a=1"[^>]*>\s*Open in Grafana/);
    assert.match(body, /by the saved query stuck-quotes/);
    assert.equal(body.match(/type="radio"/g)?.length, 2);
    assert.match(body, /aria-current="page"[^>]*>\s*Observability/);
  });

  it("shows the exact text before it files, and says that the repository is public", async () => {
    const { body } = await app.page(insightPath);
    assert.match(body, /<textarea[^>]*name="body"[^>]*>\s*Body two<\/textarea>/);
    assert.match(body, /<input[^>]*type="hidden"[^>]*name="option"[^>]*value="1"/);
    assert.match(body, /Filed by a person\./);
    assert.match(body, /acme\/elo is public/);
    detail.isPublic = false;
    assert.doesNotMatch((await app.page(insightPath)).body, /is public/);
  });

  it("files exactly the text that the person sends", async () => {
    const fields = /** @type {[string, string][]} */ ([
      ["option", "0"],
      ["title", "Mine"],
      ["body", "Edited"],
    ]);
    const { status: code, body } = await app.submit(`${insightPath}?/file`, fields);
    assert.equal(code, 200);
    assert.match(body, /Filed as issue #7\./);
    assert.deepEqual(
      { ...requestOf("FileAnalystInsight") },
      { insightPublicId: insightId, option: 0, issueTitle: "Mine", issueBody: "Edited" },
    );
    calls = [];
    const empty = await app.submit(`${insightPath}?/file`, [["option", "0"]]);
    assert.equal(empty.status, 400);
    assert.equal(requestOf("FileAnalystInsight"), undefined);
  });

  it("keeps the address of an issue that wasn't recorded in front of the person", async () => {
    refusal = { code: status.ABORTED, message: `GitHub has the issue: ${issueUrl}` };
    const sent = await app.submit(`${insightPath}?/file`, [
      ["option", ""],
      ["title", "Mine"],
      ["body", "Edited"],
    ]);
    assert.equal(sent.status, 409);
    assert.equal(requestOf("FileAnalystInsight").option, undefined);
    assert.ok(sent.body.includes(issueUrl));
  });

  it("asks why it is dismissed", async () => {
    const unsaid = await app.submit(`${insightPath}?/dismiss`, [["dismissal", ""]]);
    assert.equal(unsaid.status, 400);
    assert.equal(requestOf("DismissAnalystInsight"), undefined);
    await app.submit(`${insightPath}?/dismiss`, [
      ["dismissal", "not_worth_it"],
      ["note", " Only on Sundays "],
    ]);
    const { dismissal, note } = requestOf("DismissAnalystInsight");
    assert.deepEqual([dismissal, note], [proto.InsightDismissal.NOT_WORTH_IT, "Only on Sundays"]);
  });

  it("compares the tracked number once it was measured, and offers nothing more", async () => {
    assert.ok(detail.insight);
    Object.assign(detail.insight, {
      state: proto.AnalystInsightState.IMPROVED,
      issueNumber: 7,
      issueUrl,
      filedAt: at,
      issueClosedAt: at,
    });
    detail.chosenOption = 1;
    detail.measurement = proto.InsightMeasurement.create({
      evidence: 0,
      better: proto.BetterDirection.LOWER,
      value: 0.5,
      measuredAt: at,
      windowStart: at,
      windowEnd: at,
      points: points([0.5, 0.25]),
    });
    const { body } = await app.page(insightPath);
    assert.match(body, /Did it help\?/);
    assert.match(body, /<strong>4\.5<\/strong> to\s+<strong>0\.5<\/strong>/);
    assert.match(body, /Lower is better/);
    assert.match(body, /Chart of the tracked query after/);
    assert.match(body, /Issue #7/);
    assert.doesNotMatch(body, /\?\/file|\?\/dismiss|type="radio"/);
  });

  it("belongs to one project, and needs a session", async () => {
    detail.projectSlug = "hello";
    assert.equal((await app.page(insightPath)).status, 404);
    const anonymous = await fetch(`${app.origin}${insightPath}`, { redirect: "manual" });
    assert.equal(anonymous.status, 303);
  });
});

describe("a proposed probe", () => {
  /** @type {[string, string][]} */
  const fields = [
    ["proposalPublicId", proposalId],
    ["kind", "metrics"],
    ["name", "http-5xx"],
    ["query", "sum(rate(http_5xx[5m]))"],
    ["thresholdComparator", "gt"],
    ["thresholdValue", "2.5"],
    ["windowSeconds", "600"],
    ["severity", "high"],
  ];

  /**
   * @param {string} action
   * @param {Record<string, string>} [changed]
   */
  function send(action, changed = {}) {
    const all = new Map([...fields, ...Object.entries(changed)]);
    return app.act(`${observabilityPath}?/${action}`, [...all]);
  }

  it("is tried and accepted as it was edited", async () => {
    const tried = await send("tryProbe");
    assert.equal(tried.type, "success");
    const threshold = { comparator: observability.ProbeThresholdComparator.GT, value: 2.5 };
    const sent = { query: "sum(rate(http_5xx[5m]))", threshold, windowSeconds: 600 };
    const { proposalPublicId, ...edited } = requestOf("TryProbe");
    assert.equal(proposalPublicId, proposalId);
    assert.deepEqual({ ...edited, threshold: { ...edited.threshold } }, sent);
    assert.match(tried.data, /pointsFired/);

    const accepted = await send("acceptProbe");
    assert.match(accepted.data, /Accepted\. The probe http-5xx runs/);
    const { name, severity } = requestOf("AcceptProbe");
    assert.deepEqual([name, severity], ["http-5xx", observability.ProjectProbeSeverity.HIGH]);
  });

  it("is refused before it reaches the server when a field is wrong", async () => {
    for (const [changed, expected] of /** @type {[Record<string, string>, RegExp][]} */ ([
      [{ name: "Not A Name" }, /Probe name must start/],
      [{ windowSeconds: "5" }, /Window must be between/],
      [{ thresholdValue: "" }, /Provide both threshold/],
      [{ thresholdValue: "many" }, /finite number/],
      [{ kind: "logs" }, /Log probes do not accept/],
      [{ query: " " }, /Query must be/],
      [{ severity: "loud" }, /Priority must be Low, Medium/],
      [{ proposalPublicId: "1" }, /No such proposed probe/],
    ])) {
      const answer = await send("acceptProbe", changed);
      assert.equal(answer.type, "failure", JSON.stringify(changed));
      assert.match(answer.data, expected);
    }
    assert.equal(requestOf("AcceptProbe"), undefined);
  });

  it("keeps the reason of a rejection, which it needs", async () => {
    assert.equal((await send("rejectProbe", { reason: " " })).type, "failure");
    assert.equal(requestOf("RejectProbe"), undefined);
    assert.equal((await send("rejectProbe", { reason: "Too noisy" })).type, "success");
    assert.equal(requestOf("RejectProbe").reason, "Too noisy");
  });

  it("says what garimpo refused beside the probe", async () => {
    refusal = { code: status.ALREADY_EXISTS, message: "a probe has this name" };
    const answer = await send("acceptProbe");
    assert.equal(answer.type, "failure");
    assert.ok(answer.data.includes("A probe has this name") && answer.data.includes(proposalId));
  });
});
