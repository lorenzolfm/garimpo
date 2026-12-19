import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, beforeEach, describe, it } from "node:test";
import { Server, ServerCredentials, status } from "@grpc/grpc-js";
import { parse } from "devalue";
import { createServer } from "vite";

const session = "test-admin-token";
const secret = "glsa_do-not-show-me";
const sourceId = "01900000-0000-7000-8000-000000000001";
const projectId = "01900000-0000-7000-8000-000000000002";
const feedId = "01900000-0000-7000-8000-000000000003";
const rpc = new Server();
/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {import("node:http").Server} */
let http;
/** @type {string} */
let origin;
/** @type {any[]} */
let sources = [];
/** @type {{ rpc: string, request: any }[]} */
let calls = [];
/** @type {{ code: number, message: string } | null} */
let refusal = null;
/** @type {string | undefined} */
let checkFailure;
const found = {
  serviceNames: ["elo", "elo-signet"],
  namespaces: ["prod", "staging"],
  tempoServices: ["elo"],
};
let suggested = found;

function source(over = {}) {
  return {
    publicId: sourceId,
    name: "homelab",
    kind: 1,
    baseUrl: "https://grafana.example",
    enabled: true,
    tokenAccess: 1,
    lastCheckedAt: { seconds: 1797600000n, nanos: 0 },
    lastCheckOutcome: 1,
    feeds: [{ publicId: feedId, uid: "loki", name: "Loki", type: 2 }],
    ...over,
  };
}

/**
 * @param {import("@protobuf-ts/runtime-rpc").ServiceType} service
 * @param {Record<string, (request: any) => object>} handlers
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
        if (service.typeName !== "garimpo.v1.ObservabilityService") {
          assert.deepEqual(call.metadata.get("authorization"), [`Bearer ${session}`]);
        }
        calls.push({ rpc: method.name, request: call.request });
        if (refusal && method.name !== "List" && method.name !== "WhoAmI") {
          reply(Object.assign(new Error(refusal.message), refusal));
        } else {
          reply(null, handle(call.request));
        }
      },
    });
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
  const { DataSourcesService } = await vite.ssrLoadModule(
    "/src/lib/proto/garimpo/v1/data_sources.ts",
  );
  const { ObservabilityService } = await vite.ssrLoadModule(
    "/src/lib/proto/garimpo/v1/observability.ts",
  );
  register(ObservabilityService, {
    GetObservability: () => ({ projectPublicId: projectId, projectSlug: "elo", probes: [] }),
  });
  register(AdminService, { WhoAmI: () => ({ publicId: "admin" }) });
  register(DataSourcesService, {
    List: () => ({ dataSources: sources }),
    Connect: () => ({ dataSource: source() }),
    Check: () => ({ dataSource: source(), failure: checkFailure }),
    Update: () => ({ dataSource: source() }),
    Disconnect: () => ({}),
    SuggestMapping: () => suggested,
  });
  http = createHttpServer(vite.middlewares);
  http.listen(0, "127.0.0.1");
  await once(http, "listening");
  const address = http.address();
  assert.ok(address && typeof address === "object");
  origin = `http://127.0.0.1:${address.port}`;
});

after(async () => {
  http.close();
  await vite.close();
  rpc.forceShutdown();
});

beforeEach(() => {
  sources = [];
  calls = [];
  refusal = null;
  suggested = found;
  checkFailure = undefined;
});

const cookie = `garimpo_session=${session}`;

async function open() {
  const response = await fetch(`${origin}/data-sources`, {
    headers: { accept: "text/html", cookie },
  });
  assert.equal(response.status, 200);
  return response.text();
}

/**
 * @param {string} action
 * @param {Record<string, string>} fields
 */
async function submit(action, fields) {
  const response = await fetch(`${origin}/data-sources?/${action}`, {
    method: "POST",
    headers: { accept: "text/html", cookie, origin },
    body: new URLSearchParams(fields),
  });
  const body = await response.text();
  assert.ok(!body.includes(secret), "the token came back in the page");
  return { status: response.status, body };
}

const filled = { name: "homelab", transport: "https", token: secret };
const connecting = { ...filled, baseUrl: "https://grafana.example" };

/** @param {string} name */
function requestsTo(name) {
  return calls.filter((call) => call.rpc === name).map((call) => call.request);
}

describe("/data-sources", () => {
  it("needs a signed-in admin", async () => {
    const response = await fetch(`${origin}/data-sources`, { redirect: "manual" });
    assert.notEqual(response.status, 200);
    assert.deepEqual(requestsTo("List"), []);
  });

  it("says what to do first, and then shows the feeds and the last check", async () => {
    assert.match(await open(), /No data source connected yet/);
    sources = [source({ tokenAccess: 2, lastCheckOutcome: 5 })];
    const body = await open();
    assert.match(body, /https:\/\/grafana\.example/);
    assert.match(body, /Loki/);
    assert.match(body, /Viewer/);
    assert.match(body, /Token refused/);
  });

  it("connects with the pasted token and never shows it again", async () => {
    const { status: code } = await submit("connect", connecting);
    assert.equal(code, 200);
    assert.deepEqual(
      requestsTo("Connect").map(({ token, allowPlainHttp }) => ({ token, allowPlainHttp })),
      [{ token: secret, allowPlainHttp: false }],
    );
  });

  it("keeps the URL but not the token when Grafana refuses it", async () => {
    refusal = { code: status.FAILED_PRECONDITION, message: "Grafana refused the token" };
    const { body } = await submit("connect", connecting);
    assert.match(body, /Grafana refused the token/);
    assert.match(body, /value="https:\/\/grafana\.example"/);
  });

  it("sends plain http only when it was asked for", async () => {
    const plain = { ...filled, baseUrl: "http://grafana.monitoring.svc" };
    assert.equal((await submit("connect", plain)).status, 400);
    assert.deepEqual(requestsTo("Connect"), []);
    await submit("connect", { ...plain, transport: "private-http" });
    assert.equal(requestsTo("Connect")[0].allowPlainHttp, true);
  });

  it("shows what a check found", async () => {
    sources = [source()];
    checkFailure = "Grafana is unreachable";
    const checked = await submit("check", { publicId: sourceId });
    assert.equal(checked.status, 200, "a failed action leaves the old outcome on the page");
    assert.match(checked.body, /homelab: Grafana is unreachable\./);
  });

  it("replaces a token only when one is given", async () => {
    sources = [source()];
    const fields = { publicId: sourceId, name: "homelab", enabled: "true" };
    await submit("update", { ...fields, token: "" });
    await submit("update", { ...fields, token: secret });
    assert.deepEqual(
      requestsTo("Update").map((request) => request.token),
      [undefined, secret],
    );
  });

  it("names the probes that keep a data source connected", async () => {
    sources = [source()];
    refusal = { code: status.FAILED_PRECONDITION, message: "probes use it: elo/errors" };
    const { body } = await submit("disconnect", { publicId: sourceId });
    assert.match(body, /elo\/errors/);
  });
});

describe("suggesting a project's scope", () => {
  /** @param {Record<string, string>} fields */
  async function suggest(fields) {
    const response = await fetch(`${origin}/projects/elo/observability?/suggestScope`, {
      method: "POST",
      headers: { accept: "application/json", "x-sveltekit-action": "true", cookie, origin },
      body: new URLSearchParams(fields),
    });
    const result = await response.json();
    return { ...result, data: parse(result.data) };
  }

  it("fills the form from the chosen feeds and saves nothing", async () => {
    const result = await suggest({ serviceFeed: feedId, traceFeed: "" });
    assert.equal(result.type, "success");
    assert.deepEqual(result.data.scopeValues, {
      namespace: "prod",
      serviceNames: "elo, elo-signet",
      lokiSelector: "",
      tempoService: "elo",
      enabled: true,
    });
    assert.match(result.data.scopeSuggestion, /Nothing is saved until .* also run in staging\./);
    const [asked] = requestsTo("SuggestMapping");
    assert.equal(asked.projectPublicId, projectId);
    assert.deepEqual(asked.feedPublicIds, [feedId]);
    assert.ok(!calls.some((call) => call.rpc.startsWith("Set")));
  });

  it("says when no service matches, and when no feed was chosen", async () => {
    suggested = { serviceNames: [], namespaces: [], tempoServices: [] };
    const nothing = await suggest({ serviceFeed: feedId, traceFeed: "" });
    assert.equal(nothing.status, 404);
    assert.match(nothing.data.scopeError, /is named elo or starts with elo-/);
    const unchosen = await suggest({ serviceFeed: "", traceFeed: "" });
    assert.equal(unchosen.status, 400);
    assert.equal(requestsTo("SuggestMapping").length, 1);
  });
});
