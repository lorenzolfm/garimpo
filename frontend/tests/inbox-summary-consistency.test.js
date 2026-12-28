import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, describe, it } from "node:test";
import { Server, ServerCredentials } from "@grpc/grpc-js";
import { createServer } from "vite";

const token = "consistency-admin-token";
const fingerprint = "b".repeat(16);
const inFlightFingerprint = "c".repeat(16);
const rpc = new Server();

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {import("node:http").Server} */
let http;
/** @type {string} */
let origin;
/** @type {string[]} */
let rpcCalls = [];

/** @type {boolean} */
let includeInFlightActNow = false;

/** @type {{
 *   actNow: number;
 *   needsYou: number;
 *   inFlight: number;
 *   snoozed: number;
 *   done: number;
 *   findings: number;
 *   insights: number;
 *   suggestions: number;
 * }} */
let summaryState = {
  actNow: 3,
  needsYou: 23,
  inFlight: 4,
  snoozed: 2,
  done: 9,
  findings: 20,
  insights: 2,
  suggestions: 1,
};

/**
 * @param {import("@protobuf-ts/runtime-rpc").ServiceType} service
 * @param {(name: string, request: any) => object} answer
 * @param {boolean} requireAuth
 */
function register(service, answer, requireAuth = true) {
  /** @type {Record<string, import("@grpc/grpc-js").MethodDefinition<any, any>>} */
  const definition = {};
  /** @type {import("@grpc/grpc-js").UntypedServiceImplementation} */
  const implementation = {};
  for (const method of service.methods) {
    definition[method.name] = {
      path: `/${service.typeName}/${method.name}`,
      requestStream: false,
      responseStream: false,
      requestSerialize: (data) => Buffer.from(method.I.toBinary(data)),
      requestDeserialize: (data) => method.I.fromBinary(data),
      responseSerialize: (data) => Buffer.from(method.O.toBinary(data)),
      responseDeserialize: (data) => method.O.fromBinary(data),
    };
    /**
     * @param {{ request: unknown; metadata: { get(key: string): unknown[] } }} call
     * @param {(err: Error | null, res?: unknown) => void} reply
     */
    implementation[method.name] = (call, reply) => {
      try {
        if (requireAuth) {
          assert.deepEqual(call.metadata.get("authorization"), [`Bearer ${token}`]);
        }
        rpcCalls.push(`${service.typeName}/${method.name}`);
        reply(null, method.O.create(answer(method.name, call.request)));
      } catch (error) {
        reply(/** @type {Error} */ (error));
      }
    };
  }
  rpc.addService(definition, implementation);
}

before(async () => {
  const port = await new Promise((resolve, reject) => {
    rpc.bindAsync("127.0.0.1:0", ServerCredentials.createInsecure(), (error, bound) => {
      if (error) reject(error);
      else resolve(bound);
    });
  });
  process.env.GARIMPO_GRPC_URL = process.env.GARIMPO_ADMIN_GRPC_URL = `127.0.0.1:${port}`;
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
  });
  const { AdminService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/admin/v1/admin.ts");
  const { GarimpoService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/garimpo.ts");
  const { ControlService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts");
  const { ProjectsService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/projects.ts");
  const { RunsService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/runs.ts");
  const { SchedulesService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/schedules.ts");
  const { SentinelService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/sentinel.ts");
  const loops = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/loops.ts");

  register(AdminService, () => ({ publicId: "admin", totpEnabled: true }));
  register(GarimpoService, () => ({ message: "pong" }), false);
  register(ControlService, () => ({ workers: [], runs: [], insights: [] }), false);
  register(ProjectsService, () => ({ projects: [] }), false);
  register(RunsService, () => ({ runs: [] }), false);
  register(SchedulesService, () => ({ slots: [] }), false);
  register(
    SentinelService,
    (method) => {
      throw new Error(`Unexpected SentinelService/${method} call from Home/Inbox/Nav`);
    },
    false,
  );
  register(loops.LoopsService, (method) => {
    if (method === "GetInboxSummary") {
      return {
        actNow: summaryState.actNow,
        needsYou: summaryState.needsYou,
        inFlight: summaryState.inFlight,
        snoozed: summaryState.snoozed,
        done: summaryState.done,
        pendingByKind: {
          findings: summaryState.findings,
          insights: summaryState.insights,
          suggestions: summaryState.suggestions,
        },
        isPartial: false,
        missing: [],
        isCut: false,
        sentinelPaused: false,
      };
    }
    if (method === "ListInbox") {
      const actNowRows = includeInFlightActNow
        ? [
            {
              title: "Critical in-flight finding",
              sharesCause: false,
              grade: loops.InboxGrade.CRITICAL,
              reason: "already filed",
              startedAt: { seconds: BigInt(Math.floor(Date.now() / 1000) - 600), nanos: 0 },
              problems: 1,
              members: [
                {
                  item: { kind: loops.InboxKind.FINDING, id: inFlightFingerprint },
                  title: "Critical in-flight finding",
                  subject: "api",
                  probe: "http-errors",
                  projectSlug: "garimpo",
                  loopName: "",
                  state: loops.InboxState.FILED,
                  note: "",
                  grade: loops.InboxGrade.CRITICAL,
                  reason: "already filed",
                  ruledGrade: loops.InboxGrade.CRITICAL,
                  chosenGrade: loops.InboxGrade.UNSPECIFIED,
                  startedAt: { seconds: BigInt(Math.floor(Date.now() / 1000) - 600), nanos: 0 },
                  changedAt: { seconds: BigInt(Math.floor(Date.now() / 1000) - 60), nanos: 0 },
                  issueUrl: "",
                  comebacks: 0,
                  recommendedFix: "",
                },
              ],
              recommendedFix: "",
              note: "",
              isEvent: false,
            },
          ]
        : [];
      return {
        needsYou: summaryState.needsYou,
        inFlight: summaryState.inFlight,
        snoozed: summaryState.snoozed,
        done: summaryState.done,
        actNow: actNowRows,
        actNowTotal: summaryState.actNow,
        stopped: [],
        stoppedTotal: 0,
        groups: [
          {
            key: "reliability",
            name: "Reliability",
            suggested: 2,
            held: 18,
            inProgress: 0,
            readyForReview: 0,
            newByDay: new Array(14).fill(0),
            rowsTotal: 20,
            rows: [
              {
                title: "Held finding waiting for review",
                sharesCause: false,
                grade: loops.InboxGrade.MEDIUM,
                reason: "held by policy",
                startedAt: { seconds: BigInt(Math.floor(Date.now() / 1000) - 600), nanos: 0 },
                problems: 1,
                members: [
                  {
                    item: { kind: loops.InboxKind.FINDING, id: fingerprint },
                    title: "Held finding waiting for review",
                    subject: "api",
                    probe: "http-errors",
                    projectSlug: "garimpo",
                    loopName: "",
                    state: loops.InboxState.HELD,
                    note: "",
                    grade: loops.InboxGrade.MEDIUM,
                    reason: "held by policy",
                    ruledGrade: loops.InboxGrade.MEDIUM,
                    chosenGrade: loops.InboxGrade.UNSPECIFIED,
                    startedAt: { seconds: BigInt(Math.floor(Date.now() / 1000) - 600), nanos: 0 },
                    changedAt: { seconds: BigInt(Math.floor(Date.now() / 1000) - 60), nanos: 0 },
                    issueUrl: "",
                    comebacks: 0,
                    recommendedFix: "",
                  },
                ],
                recommendedFix: "",
                note: "",
                isEvent: false,
              },
            ],
          },
        ],
        projectSlugs: ["garimpo"],
        missing: [],
        isCut: false,
        sentinelPaused: false,
        checks: [],
      };
    }
    throw new Error(`Unexpected LoopsService/${method} call`);
  });

  http = createHttpServer((request, response) => {
    vite.middlewares(request, response);
  });
  http.listen(0, "127.0.0.1");
  await once(http, "listening");
  const address = /** @type {import("node:net").AddressInfo} */ (http.address());
  origin = `http://127.0.0.1:${address.port}`;
});

after(async () => {
  http.closeAllConnections();
  http.close();
  await vite.close();
  rpc.forceShutdown();
});

/** @param {string} path */
async function visit(path) {
  const response = await fetch(`${origin}${path}`, {
    headers: { cookie: `garimpo_session=${token}` },
  });
  return { status: response.status, body: await response.text(), headers: response.headers };
}

describe("GetInboxSummary consistency across Home, Inbox, and nav badge", () => {
  it("drives Home, Inbox, and the nav badge from one GetInboxSummary response", async () => {
    rpcCalls = [];
    const { load: loadHome } = await vite.ssrLoadModule("/src/routes/+page.server.ts");
    const homeResult = loadHome({
      depends: () => {},
      locals: {
        session: {
          status: "authenticated",
          token,
          publicId: "admin",
          totpEnabled: true,
          withoutLogin: false,
        },
      },
    });
    const briefing = await homeResult.briefing;
    assert.equal(briefing.alerts.findings.status, "ok");
    assert.equal(
      briefing.alerts.findings.data.openCount,
      summaryState.findings,
      "Home pending findings count must match GetInboxSummary.pendingByKind.findings",
    );
    assert.equal(
      briefing.alerts.findings.data.hasMore,
      false,
      "Home must not append '+' when summary.isCut is false",
    );
    assert.equal(
      briefing.alerts.findings.data.items[0]?.href,
      `/inbox/finding/${fingerprint}`,
      "Home finding link must point to /inbox/finding/<fingerprint>",
    );

    rpcCalls = [];
    const inboxPage = await visit("/inbox");
    assert.equal(inboxPage.status, 200);
    assert.equal(
      rpcCalls.filter((name) => name === "garimpo.v1.LoopsService/GetInboxSummary").length,
      1,
      "Inbox navigation must reuse layout GetInboxSummary instead of calling it twice",
    );

    assert.match(
      inboxPage.body,
      new RegExp(`data-act-now[\\s\\S]{0,400}\\(${summaryState.actNow} to act on now\\)`),
      "Nav badge must match GetInboxSummary.actNow",
    );
    assert.match(
      inboxPage.body,
      new RegExp(`Needs you[\\s\\S]{0,120}>${summaryState.needsYou}<`),
      "Inbox Needs you tray must match GetInboxSummary.needsYou",
    );
    assert.match(
      inboxPage.body,
      /Held\s*<b[^>]*>18<\/b>/,
      "Inbox card header must surface held count",
    );
    assert.doesNotMatch(
      inboxPage.body,
      /Nothing to act on now\./,
      "Inbox must not render empty-state message while Needs you > 0",
    );
    assert.match(
      inboxPage.body,
      /Nothing critical\./,
      "Inbox shows non-contradictory quiet line when no critical items exist",
    );

    const snoozedWithNeedsYou = await visit("/inbox?tray=snoozed");
    assert.equal(snoozedWithNeedsYou.status, 200);
    assert.match(
      snoozedWithNeedsYou.body,
      /Nothing critical\./,
      "Quiet Act now line checks Needs you count even when viewing another tray",
    );

    assert.ok(
      rpcCalls.includes("garimpo.v1.LoopsService/GetInboxSummary"),
      "GetInboxSummary must be called",
    );
    assert.ok(
      !rpcCalls.includes("garimpo.v1.LoopsService/CountActNow"),
      "CountActNow must not be called by layout/home/inbox",
    );
    assert.ok(
      !rpcCalls.includes("garimpo.v1.SentinelService/ListFindings"),
      "ListFindings must not be called by Home",
    );
  });

  it("ignores in-flight critical actNow findings on Home", async () => {
    const previous = { ...summaryState };
    includeInFlightActNow = true;
    summaryState = {
      ...summaryState,
      actNow: 1,
      needsYou: 1,
      inFlight: 1,
      findings: 1,
      insights: 0,
      suggestions: 0,
    };
    try {
      const { load: loadHome } = await vite.ssrLoadModule("/src/routes/+page.server.ts");
      const homeResult = loadHome({
        depends: () => {},
        locals: {
          session: {
            status: "authenticated",
            token,
            publicId: "admin",
            totpEnabled: true,
            withoutLogin: false,
          },
        },
      });
      const briefing = await homeResult.briefing;
      assert.equal(briefing.alerts.findings.status, "ok");
      assert.equal(briefing.alerts.findings.data.openCount, 1);
      assert.deepEqual(
        briefing.alerts.findings.data.items.map(
          (/** @type {{ fingerprint: string }} */ item) => item.fingerprint,
        ),
        [fingerprint],
      );
    } finally {
      includeInFlightActNow = false;
      summaryState = previous;
    }
  });
});
