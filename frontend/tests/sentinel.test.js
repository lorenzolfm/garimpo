import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, beforeEach, describe, it } from "node:test";
import { Server, ServerCredentials, status } from "@grpc/grpc-js";
import { UnknownFieldHandler, WireType } from "@protobuf-ts/runtime";
import { createServer } from "vite";

const fingerprint = "1234567890abcdef";
const findingPath = `/sentinel/${fingerprint}`;
const token = "test-admin-token";
const password = "test-admin-password";
const issueUrl = "https://github.com/acme/ops/issues/42";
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
let adminDown = false;
let passkeyListMode = "empty";
let verified = 0;
let filed = 0;
/** @type {import("../src/lib/proto/garimpo/v1/sentinel").SentinelSuggestion | undefined} */
let suggestion;
/** @type {import("../src/lib/proto/garimpo/v1/sentinel").SentinelPause | undefined} */
let pause;
/** @type {string | undefined} */
let filedSuggestion;
/** @type {number | undefined} */
let snoozedHours;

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
      if (adminDown) throw Object.assign(new Error("down"), { code: status.UNAVAILABLE });
      assert.deepEqual(metadata.get("authorization"), [`Bearer ${token}`]);
      return { publicId: "admin", totpEnabled: true };
    },
    ListPasskeys: ({ metadata }) => {
      assert.deepEqual(metadata.get("authorization"), [`Bearer ${token}`]);
      if (passkeyListMode === "error") {
        throw Object.assign(new Error("passkey service unavailable"), {
          code: status.UNAVAILABLE,
        });
      }
      if (passkeyListMode === "present") {
        return {
          passkeys: [
            {
              name: "YubiKey",
              credentialId: Uint8Array.of(1, 2, 3, 4),
              addedAt: { seconds: 1_700_000_000n, nanos: 0 },
            },
          ],
        };
      }
      return { passkeys: [] };
    },
    VerifyStepUp: ({ request, metadata }) => {
      verified++;
      assert.deepEqual(metadata.get("authorization"), [`Bearer ${token}`]);
      if (request.proof.by.password?.password !== password) {
        throw Object.assign(new Error("Verify your credentials."), {
          code: status.PERMISSION_DENIED,
        });
      }
      return {};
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
    GetFilingStatus: ({ request }) => {
      assert.equal(request.fingerprint, fingerprint);
      if (request.actionId !== undefined) assert.equal(request.actionId, action.id);
      if (!filed) return { finding, suggestion, filing: { oneofKind: "idle", idle: {} } };
      if (action.status === 2) {
        return { finding, filing: { oneofKind: "queuedActionId", queuedActionId: action.id } };
      }
      if (action.status === 4)
        return { finding, suggestion, filing: { oneofKind: "failed", failed: {} } };
      const filedIssue = { label: "acme/ops#42", url: action.issueUrl };
      return { finding, filing: { oneofKind: "filedIssue", filedIssue } };
    },
    FileIssue: ({ request, metadata }) => {
      assert.equal(request.fingerprint, fingerprint);
      assert.deepEqual(metadata.get("authorization"), []);
      filed++;
      filedSuggestion = request.suggestionDigest;
      return { action, finding };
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
  moreFindings = emptyFindings = adminDown = false;
  passkeyListMode = "empty";
  verified = filed = 0;
  suggestion = pause = filedSuggestion = snoozedHours = undefined;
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
    assert.ok(html.includes(`href="${findingPath}#file-issue"`));
    assert.ok(!html.includes(token));
    assert.doesNotMatch(html, /<script>bad\(\)<\/script>|href="data:/);
    assert.deepEqual(listed?.state?.state, { oneofKind: "held", held: {} });
    assert.deepEqual(listed?.minSeverity?.severity, { oneofKind: "warning", warning: {} });
  });

  it("keeps raw log examples out of inbox and detail page data", async () => {
    const evidence = {
      kind: "logs",
      templates: [
        { template: "masked request failed", count: 7, example: "request 123456 failed" },
      ],
    };
    finding = { ...finding, kind: 2, evidenceJson: JSON.stringify(evidence) };
    for (const path of ["/sentinel", findingPath]) {
      const response = await visit(path);
      assert.equal(response.status, 200);
      const html = await response.text();
      assert.match(html, /masked request failed/);
      assert.doesNotMatch(html, /123456 failed/);
    }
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

  it("requires a signed-in admin and fresh proof before dispatching FileIssue", async () => {
    const anonymous = await fetch(origin + findingPath, {
      method: "POST",
      headers: { origin, accept: "text/html" },
      body: new URLSearchParams({ password }),
      redirect: "manual",
    });
    assert.equal(anonymous.status, 303);
    assert.match(anonymous.headers.get("location") ?? "", /^\/login/);
    assert.equal((await visit(findingPath, {})).status, 400);
    assert.equal(verified, 0);
    const refused = await visit(findingPath, { password: "incorrect" });
    assert.equal(refused.status, 403);
    assert.equal(verified, 1);
    assert.equal(filed, 0);

    const filedResponse = await visit(findingPath, { password });
    assert.equal(filedResponse.status, 303);
    assert.equal(verified, 2);
    assert.equal(filed, 1);
    const location = filedResponse.headers.get("location");
    assert.equal(location, `${findingPath}?action=99`);
    const pending = await (await visit(location)).text();
    assert.match(pending, /Queued for GitHub/);
    assert.ok(!pending.includes(password));

    action = { ...action, status: 3, issueUrl };
    finding = { ...finding, state: 2, issueRepo: "acme/ops", issueNumber: 42n, issueUrl };
    const done = await (await visit(location)).text();
    assert.ok(done.includes(`href="${issueUrl}"`));
    assert.doesNotMatch(done, /Queued for GitHub/);
    const inbox = await (await visit("/sentinel")).text();
    assert.ok(inbox.includes("acme/ops#42"));
    assert.doesNotMatch(inbox, /#file-issue/);
  });

  it("reads every filing response as a redirect or a visible problem", async () => {
    const { readFilingOutcome } = await vite.ssrLoadModule("/src/lib/sentinel.ts");
    const submit = async (/** @type {string} */ attempt, cookie = `garimpo_session=${token}`) => {
      const response = await fetch(origin + findingPath, {
        method: "POST",
        headers: { origin, accept: "application/json", "x-sveltekit-action": "true", cookie },
        body: new URLSearchParams({ password: attempt }),
      });
      return readFilingOutcome(await response.json());
    };
    assert.deepEqual(await submit(password), {
      kind: "redirect",
      location: `${findingPath}?action=99`,
    });
    assert.deepEqual(await submit(password, ""), {
      kind: "redirect",
      location: `/login?next=${encodeURIComponent(findingPath)}`,
    });
    adminDown = true;
    assert.deepEqual(await submit(password), {
      kind: "failed",
      problem: "An unexpected error occurred.",
    });
    assert.equal(filed, 1);
    const problem = "Verify your credentials.";
    assert.deepEqual(readFilingOutcome({ type: "failure", data: { problem } }), {
      kind: "failed",
      problem,
    });
    assert.deepEqual(readFilingOutcome({ type: "error", error: { message: problem } }), {
      kind: "failed",
      problem,
    });
    for (const result of [null, undefined, "", { type: "success" }, { type: "redirect" }]) {
      assert.deepEqual(readFilingOutcome(result), {
        kind: "failed",
        problem: "Could not file GitHub issue.",
      });
    }
  });

  it("shows a queued sweep filing and offers a verified retry after failure", async () => {
    filed = 1;
    action = { ...action, kind: 1 };
    const queued = await (await visit(findingPath)).text();
    assert.match(queued, /Queued for GitHub/);
    assert.doesNotMatch(queued, /id="file-issue"/);
    action = { ...action, status: 4 };
    const failed = await (await visit(findingPath)).text();
    assert.match(failed, /GitHub issue filing failed/);
    assert.match(failed, /id="file-issue"/);
    assert.match(failed, /<span aria-hidden="true"[^>]*>▶<\/span>\s*File issue/);
    assert.doesNotMatch(failed, /Queued for GitHub/);
  });

  it("renders StatusBadge chips, accessible mute triggers, and CopyButton on detail", async () => {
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
    assert.match(inbox, /href="\/sentinel\/1234567890abcdef#file-issue"[^>]*bg-accent/);
    assert.match(
      inbox,
      /href="\/sentinel"[^>]*border-border-default[^>]*>(?:<!--[^>]*-->|\s)*Clear filters/,
    );
    assert.doesNotMatch(inbox, new RegExp(`id="mute-finding-panel-${fingerprint}"`));

    const detail = await (await visit(findingPath)).text();
    assert.match(detail, /border-status-error-border[^>]*>[\s\S]*?>Critical</);
    assert.match(detail, /border-status-warning-border[^>]*>[\s\S]*?>Held</);
    assert.match(detail, /Copy evidence/);
    assert.match(detail, /role="status"[^>]*aria-live="polite"/);
    assert.match(detail, /<span aria-hidden="true"[^>]*>▶<\/span>\s*File issue/);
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

  it("shows the exact suggested text and files that suggestion", async () => {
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
    const detail = await (await visit(findingPath)).text();
    assert.match(detail, /acme\/ops#42/);
    assert.match(detail, /\*\*Still happening\.\*\* &lt;b/);
    assert.match(detail, /<span aria-hidden="true"[^>]*>▶<\/span>\s*Comment on #42/);
    assert.equal(
      (await visit(findingPath, { password, suggestionDigest: suggestion.digest })).status,
      303,
    );
    assert.equal(filedSuggestion, "5e1ec7ed");

    const inbox = await (await visit("/sentinel?state=suggested")).text();
    assert.equal(listed?.suggestedOnly, true);
    assert.equal(listed?.state, undefined);
    assert.match(inbox, /1 waiting for you/);
    assert.match(inbox, /2 of 5 suggestions this hour/);
    assert.match(inbox, /aria-label="Review suggestion for Missed jobs"/);
  });

  it("names what each suggestion does to the issue", async () => {
    const { suggestionLabel } = await vite.ssrLoadModule("/src/lib/sentinel.ts");
    const issueNumber = "42";
    const label = (/** @type {string} */ kind, closesIssue = false) =>
      suggestionLabel({ kind, issueNumber, closesIssue });
    assert.equal(suggestionLabel({ kind: "open", closesIssue: false }), "File issue");
    assert.equal(label("comment"), "Comment on #42");
    assert.equal(label("reopen"), "Reopen #42");
    assert.equal(label("quiet"), "Report recovery on #42");
    assert.equal(label("quiet", true), "Close #42");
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

  it("loads passkeyEnrollment and totpEnabled with finding status on Sentinel detail", async () => {
    const { load } = await vite.ssrLoadModule("/src/routes/sentinel/[fingerprint]/+page.server.ts");
    const callLoad = () =>
      load({
        params: { fingerprint },
        url: new URL(`https://garimpo.local${findingPath}`),
        locals: {
          session: { status: "authenticated", token, publicId: "admin", totpEnabled: true },
        },
        depends: () => {},
      });

    passkeyListMode = "empty";
    const empty = await callLoad();
    assert.equal(empty.passkeyEnrollment, "none");
    assert.equal(empty.totpEnabled, true);

    passkeyListMode = "present";
    assert.equal((await callLoad()).passkeyEnrollment, "registered");

    passkeyListMode = "error";
    assert.equal((await callLoad()).passkeyEnrollment, "unknown");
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
