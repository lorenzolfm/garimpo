import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, beforeEach, describe, it } from "node:test";
import { Server, ServerCredentials, status } from "@grpc/grpc-js";
import { parse } from "devalue";
import { createServer } from "vite";

const session = "test-admin-token";
const homelabId = "01900000-0000-7000-8000-000000000011";
const stagingId = "01900000-0000-7000-8000-000000000012";
const feedId = "01900000-0000-7000-8000-000000000013";
const rpc = new Server();

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {import("node:http").Server} */
let http;
/** @type {string} */
let origin;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let dataSourcesPage;
/** @type {{ code: number, message: string } | null} */
let refusal = null;

/**
 * @param {string} value
 */
function escapeRegExp(value) {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/**
 * @param {string} html
 * @param {Record<string, string>} expectedAttrs
 * @param {string} expectedText
 */
function assertSingleButton(html, expectedAttrs, expectedText) {
  const buttons = [...html.matchAll(/<button\b([^>]*)>([\s\S]*?)<\/button>/g)];
  const matching = buttons.filter(([, openAttrs, innerHtml]) => {
    const text = innerHtml
      .replace(/<!--[\s\S]*?-->/g, "")
      .replace(/<[^>]+>/g, "")
      .replace(/\s+/g, " ")
      .trim();
    if (text !== expectedText) {
      return false;
    }
    return Object.entries(expectedAttrs).every(([name, value]) =>
      new RegExp(`\\b${escapeRegExp(name)}="${escapeRegExp(value)}"`).test(openAttrs),
    );
  });
  assert.equal(
    matching.length,
    1,
    `expected 1 button with text "${expectedText}" and attrs ${JSON.stringify(expectedAttrs)}, ` +
      `found ${matching.length}`,
  );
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
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  dataSourcesPage = (await vite.ssrLoadModule("/src/routes/data-sources/+page.svelte")).default;
  const { AdminService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/admin/v1/admin.ts");
  const { DataSourcesService } = await vite.ssrLoadModule(
    "/src/lib/proto/garimpo/v1/data_sources.ts",
  );
  register(AdminService, { WhoAmI: () => ({ publicId: "admin" }) });
  register(DataSourcesService, {
    List: () => ({ dataSources: [] }),
    Update: () => ({
      dataSource: {
        publicId: homelabId,
        name: "homelab",
        kind: 1,
        baseUrl: "https://grafana.example",
        enabled: true,
        tokenAccess: 1,
        lastCheckedAt: { seconds: 1797600000n, nanos: 0 },
        lastCheckOutcome: 1,
        feeds: [{ publicId: feedId, uid: "loki", name: "Loki", type: 2 }],
      },
    }),
    Disconnect: () => ({}),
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
  refusal = null;
});

/**
 * @param {string} action
 * @param {Record<string, string>} fields
 */
async function submitAction(action, fields) {
  const response = await fetch(`${origin}/data-sources?/${action}`, {
    method: "POST",
    headers: {
      accept: "application/json",
      "x-sveltekit-action": "true",
      cookie: `garimpo_session=${session}`,
      origin,
    },
    body: new URLSearchParams(fields),
  });
  const result = await response.json();
  return { ...result, data: parse(result.data) };
}

const sampleSources = [
  {
    publicId: homelabId,
    name: "homelab",
    baseUrl: "https://grafana.example",
    enabled: true,
    tokenAccess: "viewer",
    lastCheckedAt: "2026-12-13T15:00:00.000Z",
    lastCheckOutcome: "healthy",
    feeds: [{ publicId: feedId, uid: "loki", name: "Loki", type: "loki", missingSince: null }],
  },
  {
    publicId: stagingId,
    name: "staging",
    baseUrl: "https://staging-grafana.example",
    enabled: false,
    tokenAccess: "viewer",
    lastCheckedAt: "2026-12-13T14:00:00.000Z",
    lastCheckOutcome: "healthy",
    feeds: [],
  },
];

describe("/data-sources accessibility", () => {
  it("renders source-scoped labels, card/trigger/panel IDs, and disclosure wiring", () => {
    const { body } = render(dataSourcesPage, {
      props: { data: { sources: sampleSources }, form: null },
    });

    assert.match(body, new RegExp(`<section[^>]*id="source-card-${homelabId}"`));
    assert.match(body, new RegExp(`<section[^>]*id="source-card-${stagingId}"`));
    assert.match(body, new RegExp(`<div[^>]*id="edit-${homelabId}"`));
    assert.match(body, new RegExp(`<div[^>]*id="disconnect-${homelabId}"`));
    assert.match(body, new RegExp(`<div[^>]*id="edit-${stagingId}"`));
    assert.match(body, new RegExp(`<div[^>]*id="disconnect-${stagingId}"`));

    assertSingleButton(body, { "aria-label": "Check homelab again" }, "Check again");
    assertSingleButton(body, { "aria-label": "Pause homelab" }, "Pause");
    assertSingleButton(
      body,
      {
        id: `edit-trigger-${homelabId}`,
        "aria-expanded": "false",
        "aria-controls": `edit-${homelabId}`,
        "aria-label": "Replace token or rename homelab",
      },
      "Replace token or rename",
    );
    assertSingleButton(
      body,
      {
        id: `disconnect-trigger-${homelabId}`,
        "aria-expanded": "false",
        "aria-controls": `disconnect-${homelabId}`,
        "aria-label": "Disconnect homelab",
      },
      "Disconnect",
    );

    assertSingleButton(body, { "aria-label": "Check staging again" }, "Check again");
    assertSingleButton(body, { "aria-label": "Resume staging" }, "Resume");
    assertSingleButton(
      body,
      {
        id: `edit-trigger-${stagingId}`,
        "aria-expanded": "false",
        "aria-controls": `edit-${stagingId}`,
        "aria-label": "Replace token or rename staging",
      },
      "Replace token or rename",
    );
    assertSingleButton(
      body,
      {
        id: `disconnect-trigger-${stagingId}`,
        "aria-expanded": "false",
        "aria-controls": `disconnect-${stagingId}`,
        "aria-label": "Disconnect staging",
      },
      "Disconnect",
    );
  });

  it("keeps top-of-page error banner visible on SSR when no disclosure panel is open", () => {
    const { body } = render(dataSourcesPage, {
      props: {
        data: { sources: sampleSources },
        form: {
          problem: "probes use it: elo/errors",
          problemSourceId: homelabId,
        },
      },
    });

    assert.match(body, /role="alert"[^>]*>[\s\S]*probes use it: elo\/errors/);
  });

  it("returns problemSourceId from update and disconnect failures", async () => {
    const badName = await submitAction("update", {
      publicId: homelabId,
      name: "INVALID NAME",
      enabled: "true",
      token: "",
    });
    assert.equal(badName.type, "failure");
    assert.equal(badName.status, 400);
    assert.equal(badName.data.problemSourceId, homelabId);
    assert.match(badName.data.problem, /Name must be/);

    const badToken = await submitAction("update", {
      publicId: homelabId,
      name: "homelab",
      enabled: "true",
      token: "has space",
    });
    assert.equal(badToken.type, "failure");
    assert.equal(badToken.status, 400);
    assert.equal(badToken.data.problemSourceId, homelabId);
    assert.match(badToken.data.problem, /Paste the token/);

    refusal = { code: status.FAILED_PRECONDITION, message: "token rejected" };
    const updateRefused = await submitAction("update", {
      publicId: homelabId,
      name: "homelab",
      enabled: "true",
      token: "glsa_valid",
    });
    assert.equal(updateRefused.type, "failure");
    assert.equal(updateRefused.data.problemSourceId, homelabId);
    assert.match(updateRefused.data.problem, /Token rejected\./);

    refusal = { code: status.FAILED_PRECONDITION, message: "probes use it: elo/errors" };
    const disconnectRefused = await submitAction("disconnect", { publicId: homelabId });
    assert.equal(disconnectRefused.type, "failure");
    assert.equal(disconnectRefused.data.problemSourceId, homelabId);
    assert.match(disconnectRefused.data.problem, /elo\/errors/);

    const badUpdateId = await submitAction("update", {
      publicId: "not-a-uuid",
      name: "homelab",
      enabled: "true",
    });
    assert.equal(badUpdateId.type, "failure");
    assert.equal(badUpdateId.status, 400);
    assert.equal(badUpdateId.data.problemSourceId, undefined);

    const badDisconnectId = await submitAction("disconnect", { publicId: "not-a-uuid" });
    assert.equal(badDisconnectId.type, "failure");
    assert.equal(badDisconnectId.status, 400);
    assert.equal(badDisconnectId.data.problemSourceId, undefined);
  });
});
