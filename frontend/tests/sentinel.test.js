import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, beforeEach, describe, it } from "node:test";
import { Server, ServerCredentials, status } from "@grpc/grpc-js";
import { UnknownFieldHandler, WireType } from "@protobuf-ts/runtime";
import { createServer } from "vite";

const fingerprint = "1234567890abcdef";
const findingPath = `/inbox/finding/${fingerprint}`;
const token = "test-admin-token";
const grafanaUrl = "https://grafana.example/explore";
const rpc = new Server();
/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {import("node:http").Server} */
let http;
/** @type {string} */
let origin;
/** @type {import("../src/lib/proto/garimpo/v1/sentinel").SentinelFinding} */
let finding;
/** @type {import("../src/lib/proto/garimpo/v1/sentinel").SentinelAction} */
let action;
/** @type {import("../src/lib/proto/garimpo/v1/sentinel").ListFindingsRequest | undefined} */
let listed;
const pageToken = "1700000000000000:1234567890abcdef";
let moreFindings = false;
let emptyFindings = false;
/** @type {import("../src/lib/proto/garimpo/v1/sentinel").SentinelSuggestion | undefined} */
let suggestion;
/** @type {import("../src/lib/proto/garimpo/v1/sentinel").SentinelPause | undefined} */
let pause;
/** @type {number | undefined} */
let snoozedHours;
/** @type {import("../src/lib/proto/garimpo/v1/sentinel").SentinelScorecard | undefined} */
let scorecard;
/** @type {import("../src/lib/proto/garimpo/v1/sentinel").SentinelChange} */
let change;
/** @type {import("../src/lib/proto/garimpo/v1/sentinel").DecideChangeRequest | undefined} */
let decided;
const lastDecided = () => decided;

/** @typedef {import("@grpc/grpc-js").ServerUnaryCall<any, any>} UnaryCall */

/**
 * @param {import("@protobuf-ts/runtime-rpc").ServiceType} service
 * @param {Record<string, (call: UnaryCall) => object>} handlers
 */
function register(service, handlers) {
  /** @type {import("@grpc/grpc-js").ServiceDefinition} */
  const definition = {};
  /** @type {import("@grpc/grpc-js").UntypedServiceImplementation} */
  const implementation = {};
  for (const method of service.methods) {
    const handle = handlers[method.name];
    if (!handle) continue;
    Object.assign(definition, {
      [method.name]: {
        path: `/${service.typeName}/${method.name}`,
        requestStream: false,
        responseStream: false,
        requestDeserialize: (/** @type {Buffer} */ data) => method.I.fromBinary(data),
        responseSerialize: (/** @type {object} */ data) => Buffer.from(method.O.toBinary(data)),
      },
    });
    Object.assign(implementation, {
      [method.name]: (
        /** @type {import("@grpc/grpc-js").ServerUnaryCall<any, any>} */ call,
        /** @type {import("@grpc/grpc-js").sendUnaryData<any>} */ reply,
      ) => {
        try {
          reply(null, handle(call));
        } catch (error) {
          reply(/** @type {Error} */ (error));
        }
      },
    });
  }
  rpc.addService(definition, implementation);
}

before(async () => {
  const port = await new Promise((resolve, reject) => {
    rpc.bindAsync("127.0.0.1:0", ServerCredentials.createInsecure(), (error, port) => {
      if (error) reject(error);
      else resolve(port);
    });
  });
  process.env.GARIMPO_GRPC_URL = process.env.GARIMPO_ADMIN_GRPC_URL = `127.0.0.1:${port}`;
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
  });
  const { AdminService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/admin/v1/admin.ts");
  const { SentinelService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/sentinel.ts");
  register(AdminService, {
    WhoAmI: ({ metadata }) => {
      assert.deepEqual(metadata.get("authorization"), [`Bearer ${token}`]);
      return { publicId: "admin", totpEnabled: true };
    },
  });
  register(SentinelService, {
    ListFindings: ({ request }) => {
      listed = request;
      if (emptyFindings) {
        return { findings: [] };
      }
      if (request.pageToken) {
        assert.equal(request.pageToken, pageToken);
        return { findings: [{ ...finding, title: "Older incident" }] };
      }
      return { findings: [finding], nextPageToken: moreFindings ? pageToken : undefined };
    },
    Mute: ({ request }) => {
      assert.equal(request.fingerprint, fingerprint);
      finding = { ...finding, state: 6, muteReason: request.reason };
      return { finding };
    },
    Snooze: ({ request }) => {
      assert.equal(request.fingerprint, fingerprint);
      snoozedHours = request.hours;
      return { finding };
    },
    GetSentinelStatus: () => ({
      pause,
      sweptAt: { seconds: 1_700_000_000n, nanos: 0 },
      waiting: suggestion ? 1 : 0,
      budget: { suggestedLastHour: 2, maxPerHour: 5, suggestedLastDay: 4, maxPerDay: 20 },
    }),
    GetLearning: () => ({ scorecard, changes: [change] }),
    DecideChange: ({ request }) => {
      if (request.digest !== change.digest) {
        throw Object.assign(new Error("the suggested change is different now: read it again"), {
          code: status.ABORTED,
        });
      }
      decided = request;
      change = { ...change, status: [0, 2, 3, 4][request.decision] };
      return { change };
    },
    SweepNow: () => {
      const tally = {
        held: 1,
        kept: 1,
        opened: 0,
        commented: 0,
        reopened: 0,
        quieted: 0,
        waiting: 0,
      };
      UnknownFieldHandler.onRead(
        "garimpo.v1.SentinelTally",
        tally,
        8,
        WireType.Varint,
        Uint8Array.of(1),
      );
      return {
        findingsObserved: 2,
        probeFailures: 1,
        tally,
        actions: [{ ...action, kind: 6, status: 1, reason: "Daily budget reached" }],
      };
    },
  });
  http = createHttpServer(vite.middlewares);
  http.listen(0, "127.0.0.1");
  await once(http, "listening");
  const address = /** @type {import("node:net").AddressInfo} */ (http.address());
  origin = `http://127.0.0.1:${address.port}`;
});

beforeEach(() => {
  moreFindings = emptyFindings = false;
  suggestion = pause = snoozedHours = undefined;
  scorecard = decided = undefined;
  change = {
    id: 5n,
    title: "Change threshold of api-errors from 5 to 9",
    status: 1,
    evidence: ["Nobody acted on api: <b>errors</b> (measured 7)"],
    affected: 6,
    fileText: '[[metric_probe]]\nname = "api-errors"\nthreshold = 9\n',
    fingerprints: [fingerprint],
    digest: "ab".repeat(32),
    suggestedAt: { seconds: 1_700_000_000n, nanos: 0 },
  };
  finding = {
    fingerprint,
    subject: "scheduler",
    title: "Missed jobs",
    severity: 3,
    state: 1,
    kind: 1,
    probe: "jobs",
    evidenceJson: '{"count":7,"message":"<script>bad()</script>"}',
    links: [
      { label: "Grafana Explore", url: grafanaUrl },
      { label: "Bad link", url: "data:,bad" },
    ],
    lastSeen: { seconds: 1_700_000_000n, nanos: 0 },
    absentSweeps: 0,
  };
  action = { id: 99n, fingerprint, kind: 7, status: 2 };
});

after(async () => {
  http?.closeAllConnections();
  http?.close();
  await vite?.close();
  rpc.forceShutdown();
});

/** @param {string} path @param {Record<string, string>} [form] */
function visit(path, form) {
  return fetch(origin + path, {
    method: form ? "POST" : "GET",
    body: form && new URLSearchParams(form),
    redirect: "manual",
    headers: { origin, accept: "text/html", cookie: `garimpo_session=${token}` },
  });
}

describe("Sentinel inbox", () => {
  it("renders filtered findings, escaped evidence and Grafana links on the server", async () => {
    const response = await visit("/sentinel?state=held&severity=warning");
    const html = await response.text();
    assert.equal(response.status, 200);
    assert.match(html, /Missed jobs/);
    assert.match(html, /scheduler/);
    assert.match(html, /2023-11-14 22:13:20 UTC/);
    assert.ok(html.includes(`href="${grafanaUrl}"`));
    assert.ok(html.includes(`href="${findingPath}#solutions"`));
    assert.ok(!html.includes(token));
    assert.doesNotMatch(html, /<script>bad\(\)<\/script>|href="data:/);
    assert.deepEqual(listed?.state?.state, { oneofKind: "held", held: {} });
    assert.deepEqual(listed?.minSeverity?.severity, { oneofKind: "warning", warning: {} });
  });

  it("keeps raw log examples out of the page data", async () => {
    const evidence = {
      kind: "logs",
      templates: [
        { template: "masked request failed", count: 7, example: "request 123456 failed" },
      ],
    };
    finding = { ...finding, kind: 2, evidenceJson: JSON.stringify(evidence) };
    const response = await visit("/sentinel");
    assert.equal(response.status, 200);
    const html = await response.text();
    assert.match(html, /masked request failed/);
    assert.doesNotMatch(html, /123456 failed/);
  });

  it("paginates matching findings while preserving filters in links and actions", async () => {
    moreFindings = true;
    const filters = "state=held&severity=warning";
    const first = await (await visit(`/sentinel?${filters}`)).text();
    const older = first.match(/href="([^"]+)"[^>]*>(?:<!--[^>]*-->|\s)*Older findings/);
    assert.ok(older);
    const next = older[1].replaceAll("&amp;", "&");
    assert.equal(next, `/sentinel?${filters}&after=${encodeURIComponent(pageToken)}`);
    const second = await (await visit(next)).text();
    assert.match(second, /Older incident/);
    assert.doesNotMatch(second, /Older findings|Missed jobs/);
    assert.ok(
      second.includes(`action="?/sweep&amp;${next.split("?")[1].replaceAll("&", "&amp;")}"`),
    );
    assert.match(
      second,
      new RegExp(
        `href="/sentinel\\?${filters.replaceAll("&", "&amp;")}"[^>]*>(?:<!--[^>]*-->|\\s)*` +
          `Most recent findings`,
      ),
    );
    assert.deepEqual(listed?.state?.state, { oneofKind: "held", held: {} });
    assert.deepEqual(listed?.minSeverity?.severity, { oneofKind: "warning", warning: {} });
  });

  it("renders StatusBadge chips and accessible mute triggers", async () => {
    const inbox = await (await visit("/sentinel?state=held")).text();
    assert.match(inbox, /border-status-error-border[^>]*>[\s\S]*?>Critical</);
    assert.match(inbox, /border-status-warning-border[^>]*>[\s\S]*?>Held</);
    assert.match(inbox, /aria-label="Evidence for Missed jobs"/);
    assert.match(
      inbox,
      new RegExp(
        `id="mute-finding-trigger-${fingerprint}"[^>]*` +
          `aria-expanded="false"[^>]*` +
          `aria-controls="mute-finding-panel-${fingerprint}"[^>]*` +
          `aria-label="Mute Missed jobs"`,
      ),
    );
    assert.match(inbox, new RegExp(`href="${findingPath}#solutions"[^>]*bg-accent`));
    assert.match(
      inbox,
      /href="\/sentinel"[^>]*border-border-default[^>]*>(?:<!--[^>]*-->|\s)*Clear filters/,
    );
    assert.doesNotMatch(inbox, new RegExp(`id="mute-finding-panel-${fingerprint}"`));
  });

  it("renders empty states inside SurfaceCard with inline Clear filters", async () => {
    emptyFindings = true;
    const unfiltered = await (await visit("/sentinel")).text();
    assert.match(unfiltered, /class="surface-card[^>]*>[\s\S]*No findings yet\./);
    assert.doesNotMatch(unfiltered, /Clear filters/);

    const filtered = await (await visit("/sentinel?state=held&severity=warning")).text();
    assert.match(filtered, /class="surface-card[^>]*>[\s\S]*No findings match these filters\./);
    const clearButtons = filtered.match(
      /href="\/sentinel"[^>]*border-border-default[^>]*>(?:<!--[^>]*-->|\s)*Clear filters/g,
    );
    assert.equal(clearButtons?.length, 2);
  });

  it("counts the suggestions that wait and links to each", async () => {
    suggestion = {
      id: 77n,
      kind: 2,
      createdAt: { seconds: 1_700_000_000n, nanos: 0 },
      repo: "acme/ops",
      issueNumber: 42n,
      body: "**Still happening.** <b>7</b> jobs were missed.",
      labels: [],
      closesIssue: false,
      digest: "5e1ec7ed",
    };
    finding = { ...finding, state: 2, suggested: 2 };
    const inbox = await (await visit("/sentinel?state=suggested")).text();
    assert.equal(listed?.suggestedOnly, true);
    assert.equal(listed?.state, undefined);
    assert.match(inbox, /1 waiting for you/);
    assert.match(inbox, /2 of 5 suggestions this hour/);
    assert.match(inbox, /aria-label="Review suggestion for Missed jobs"/);
    assert.ok(inbox.includes(`href="${findingPath}#solutions"`));
  });

  it("shows why Sentinel is paused and stops new sweeps", async () => {
    pause = { pausedAt: { seconds: 1_700_000_000n, nanos: 0 }, reason: "Noisy <deploy>" };
    const inbox = await (await visit("/sentinel")).text();
    assert.match(inbox, /Sentinel is paused since/);
    assert.match(inbox, /Noisy &lt;deploy/);
    assert.match(inbox, /<button[^>]*disabled[^>]*>[^<]*(<!--[^>]*-->)*Sweep now/);
  });

  it("snoozes a finding only for an offered time", async () => {
    for (const hours of ["", "0", "25", "1e9"]) {
      assert.equal((await visit("/sentinel?/snooze", { fingerprint, hours })).status, 400);
    }
    assert.equal(snoozedHours, undefined);
    const snoozed = await visit("/sentinel?/snooze", { fingerprint, hours: "168" });
    assert.equal(snoozed.status, 200);
    assert.equal(snoozedHours, 168);
    assert.match(await snoozed.text(), /Snoozed finding/);
  });

  it("requires a mute reason and shows the updated finding", async () => {
    assert.equal((await visit("/sentinel?/mute", { fingerprint, reason: "  " })).status, 400);
    const muted = await visit("/sentinel?/mute", { fingerprint, reason: "  Planned maintenance " });
    assert.equal(muted.status, 200);
    assert.equal(finding.muteReason, "Planned maintenance");
    assert.match(await muted.text(), /Planned maintenance/);
  });

  it("accepts 256 Unicode characters in a mute reason", async () => {
    const reason = "🛠".repeat(256);
    assert.equal(
      (await visit("/sentinel?/mute", { fingerprint, reason: reason + "x" })).status,
      400,
    );
    assert.equal((await visit("/sentinel?/mute", { fingerprint, reason })).status, 200);
    assert.equal(finding.muteReason, reason);
  });

  it("maps Sentinel severity, state, and query helpers consistently", async () => {
    const helpers = await vite.ssrLoadModule("/src/lib/sentinel.ts");
    assert.deepEqual(helpers.severityBadge("critical"), { tone: "error", label: "Critical" });
    assert.deepEqual(helpers.severityBadge("warning"), { tone: "warning", label: "Warning" });
    assert.deepEqual(helpers.severityBadge("info"), { tone: "info", label: "Info" });
    assert.deepEqual(helpers.stateBadge("held"), { tone: "warning", label: "Held" });
    assert.deepEqual(helpers.stateBadge("open"), { tone: "info", label: "Open" });
    assert.deepEqual(helpers.stateBadge("closed completed"), {
      tone: "ok",
      label: "Closed as completed",
    });
    assert.deepEqual(helpers.stateBadge("muted"), { tone: "neutral", label: "Muted" });
    assert.equal(helpers.buildSentinelUrl({}), "/sentinel");
    assert.equal(
      helpers.buildSentinelUrl({ state: "held", severity: "warning" }),
      "/sentinel?state=held&severity=warning",
    );
    assert.equal(helpers.countCodePoints("🛠".repeat(3)), 3);
  });

  it("shows the sweep tally, probe failures and individual plan actions", async () => {
    const result = await visit("/sentinel?/sweep", {});
    assert.equal(result.status, 200);
    const html = await result.text();
    assert.match(html, /Sweep plan/);
    const summary = html.match(/<p>([^<]*findings observed[^<]*)<\/p>/)?.[1];
    assert.equal(summary?.replace(/\s+/g, " "), "2 findings observed · 1 probe failure");
    assert.match(html, /Daily budget reached/);
  });
});

describe("Sentinel learning", () => {
  const path = "/sentinel/learning";
  const digest = "ab".repeat(32);

  it("requires a signed-in admin", async () => {
    const anonymous = await fetch(origin + path, { redirect: "manual" });
    assert.equal(anonymous.status, 303);
    assert.match(anonymous.headers.get("location") ?? "", /^\/login/);
  });

  it("shows how useful the findings were", async () => {
    assert.match(await (await visit(path)).text(), /No numbers yet/);
    const tallies = { raised: 9, acted: 2, dismissed: 3, ignored: 3, undecided: 1 };
    scorecard = {
      since: { seconds: 1_697_580_800n, nanos: 0 },
      until: { seconds: 1_700_000_000n, nanos: 0 },
      total: { ...tallies, precision: 0.25, minutesToAction: 90 },
      fixes: { gone: 4, reduced: 0, unchanged: 1, tooEarly: 0, unknown: 0 },
      regrades: { up: 6, down: 7 },
      opinions: { useful: 11, notWorthIt: 12, expected: 13, wrong: 14 },
      probes: [
        {
          probe: "api-errors",
          project: "shop",
          kind: 1,
          tallies,
          regrades: { up: 2, down: 1 },
          opinions: { useful: 0, notWorthIt: 3, expected: 0, wrong: 1 },
        },
      ],
    };
    const html = await (await visit(path)).text();
    assert.match(html, /25%/);
    assert.match(html, />2 h</);
    assert.match(html, /api-errors/);
    assert.match(html, /metric[^<]*· shop/);
    assert.match(html, /Grade raised by a person<\/dt>\s*<dd[^>]*>6</);
    assert.match(html, /Grade lowered by a person<\/dt>\s*<dd[^>]*>7</);
    assert.match(html, /2 up, 1 down/);
    assert.match(html, /Expected<\/dt>\s*<dd[^>]*>13</);
    assert.match(html, /3 not worth it, 1 wrong/);
  });

  it("offers a suggested change with its evidence and applies nothing by itself", async () => {
    const html = await (await visit(path)).text();
    assert.match(html, /Change threshold of api-errors from 5 to 9/);
    assert.match(html, /Nobody acted on api: &lt;b/);
    assert.match(html, /threshold = 9/);
    assert.ok(html.includes(`href="${findingPath}"`));
    assert.match(html, /aria-label="Accept: Change threshold/);
    assert.match(html, /aria-label="Reject: Change threshold/);
    assert.doesNotMatch(html, /aria-label="Revert:/);
    assert.equal(decided, undefined);
  });

  it("accepts the change that was shown, and reverts it", async () => {
    for (const form of [
      { id: "x", digest },
      { id: "5", digest: "" },
    ]) {
      assert.equal((await visit(`${path}?/accept`, form)).status, 400);
    }
    assert.equal(decided, undefined);
    const stale = await visit(`${path}?/accept`, { id: "5", digest: "cd".repeat(32) });
    assert.equal(stale.status, 409);
    assert.match(await stale.text(), /read it again/);

    const accepted = await visit(`${path}?/accept`, { id: "5", digest });
    assert.equal(accepted.status, 200);
    assert.deepEqual([lastDecided()?.id, lastDecided()?.decision], [5n, 1]);
    const html = await accepted.text();
    assert.match(html, /It counts from the next sweep/);
    assert.match(html, /aria-label="Revert: Change threshold/);
    assert.doesNotMatch(html, /aria-label="Accept:/);

    assert.equal((await visit(`${path}?/revert`, { id: "5", digest })).status, 200);
    assert.equal(lastDecided()?.decision, 3);
    assert.match(await (await visit(path)).text(), /Rejected and reverted/);
  });

  it("rejects a change", async () => {
    assert.equal((await visit(`${path}?/reject`, { id: "5", digest })).status, 200);
    assert.equal(lastDecided()?.decision, 2);
  });

  it("reads ratios and times aloud", async () => {
    const { percent, timeToAction } = await vite.ssrLoadModule("/src/lib/sentinel.ts");
    assert.deepEqual([percent(null), percent(0), percent(0.257)], ["—", "0%", "26%"]);
    assert.deepEqual([null, 0, 59, 60, 2_879, 4_320].map(timeToAction), [
      "—",
      "0 min",
      "59 min",
      "1 h",
      "2 days",
      "3 days",
    ]);
  });
});
