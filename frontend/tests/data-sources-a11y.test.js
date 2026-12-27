import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, beforeEach, describe, it } from "node:test";
import { Server, ServerCredentials, status } from "@grpc/grpc-js";
import { parse } from "devalue";
import { createServer } from "vite";

const EXTRACTED_BUTTONS_MAX = 64;
const session = "test-admin-token";
const homelabId = "01900000-0000-7000-8000-000000000011";
const stagingId = "01900000-0000-7000-8000-000000000012";
const feedId = "01900000-0000-7000-8000-000000000013";
const rpc = new Server();

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {import("node:http").Server | undefined} */
let http;
/** @type {string} */
let origin;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let dataSourcesPage;
/** @type {typeof import("../src/lib/data-sources")} */
let dataSourcesLib;
/** @type {{ code: number, message: string } | null} */
let refusal = null;

/**
 * @param {string} value
 */
function escapeRegExp(value) {
  assert.equal(typeof value, "string", "escapeRegExp value must be a string");
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/**
 * @param {string} html
 * @param {Record<string, string>} expectedAttrs
 * @param {string} expectedText
 */
function assertSingleButton(html, expectedAttrs, expectedText) {
  assert.ok(html.length > 0, "rendered HTML must be non-empty");
  const attrEntries = Object.entries(expectedAttrs);
  assert.ok(attrEntries.length > 0, "expectedAttrs must include at least one attribute");
  assert.ok(expectedText.trim().length > 0, "expectedText must be non-empty");

  const buttons = [...html.matchAll(/<button\b([^>]*)>([\s\S]*?)<\/button>/g)];
  assert.ok(
    buttons.length <= EXTRACTED_BUTTONS_MAX,
    `extracted button count ${buttons.length} exceeded ${EXTRACTED_BUTTONS_MAX}`,
  );
  const matching = buttons.filter(([, openAttrs, innerHtml]) => {
    const text = innerHtml
      .replace(/<!--[\s\S]*?-->/g, "")
      .replace(/<[^>]+>/g, "")
      .replace(/\s+/g, " ")
      .trim();
    if (text !== expectedText) {
      return false;
    }
    return attrEntries.every(([name, value]) =>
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
  dataSourcesLib = /** @type {typeof import("../src/lib/data-sources")} */ (
    await vite.ssrLoadModule("/src/lib/data-sources.ts")
  );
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
  if (http) {
    http.closeAllConnections();
    http.close();
  }
  if (vite) {
    await vite.close();
  }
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
  assert.ok(action.length > 0, "action must be non-empty");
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
  assert.match(
    response.headers.get("content-type") ?? "",
    /application\/json/,
    `action ?/${action} returned non-JSON HTTP ${response.status}`,
  );
  const result = await response.json();
  assert.equal(typeof result.data, "string", `action ?/${action} returned non-string data`);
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
  it("renders source-scoped labels, IDs, and hidden disclosure containers", () => {
    const { body } = render(dataSourcesPage, {
      props: { data: { sources: sampleSources }, form: null },
    });

    assert.match(body, new RegExp(`<section[^>]*id="source-card-${homelabId}"`));
    assert.match(body, new RegExp(`<section[^>]*id="source-card-${stagingId}"`));
    assert.match(body, new RegExp(`<div[^>]*id="edit-${homelabId}"[^>]*hidden`));
    assert.match(body, new RegExp(`<div[^>]*id="disconnect-${homelabId}"[^>]*hidden`));
    assert.match(body, new RegExp(`<div[^>]*id="edit-${stagingId}"[^>]*hidden`));
    assert.match(body, new RegExp(`<div[^>]*id="disconnect-${stagingId}"[^>]*hidden`));

    assertSingleButton(body, { "aria-label": "Check again for homelab" }, "Check again");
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

    assertSingleButton(body, { "aria-label": "Check again for staging" }, "Check again");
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
          problemTarget: { kind: "disconnect", publicId: homelabId },
        },
      },
    });

    assert.match(body, /role="alert"[^>]*>[\s\S]*probes use it: elo\/errors/);
  });

  it("scopes inline errors strictly to the matching panel kind, source, and live sources", () => {
    const sourcePublicIds = [homelabId, stagingId];

    assert.equal(
      dataSourcesLib.isProblemShownInline({
        problem: "Name must be...",
        target: { kind: "edit", publicId: homelabId },
        panel: { kind: "edit", publicId: homelabId },
        sourcePublicIds,
      }),
      true,
    );
    assert.equal(
      dataSourcesLib.isProblemShownInline({
        problem: "probes use it: elo/errors",
        target: { kind: "disconnect", publicId: homelabId },
        panel: { kind: "edit", publicId: homelabId },
        sourcePublicIds,
      }),
      false,
    );
    assert.equal(
      dataSourcesLib.isProblemShownInline({
        problem: "Name must be...",
        target: { kind: "edit", publicId: homelabId },
        panel: { kind: "disconnect", publicId: homelabId },
        sourcePublicIds,
      }),
      false,
    );
    assert.equal(
      dataSourcesLib.isProblemShownInline({
        problem: "Name must be...",
        target: { kind: "edit", publicId: homelabId },
        panel: { kind: "edit", publicId: stagingId },
        sourcePublicIds,
      }),
      false,
    );
    assert.equal(
      dataSourcesLib.isProblemShownInline({
        problem: "Name must be...",
        target: { kind: "edit", publicId: homelabId },
        panel: { kind: "none" },
        sourcePublicIds,
      }),
      false,
    );
    assert.equal(
      dataSourcesLib.isProblemShownInline({
        problem: "Name must be...",
        target: { kind: "edit", publicId: homelabId },
        panel: { kind: "edit", publicId: homelabId },
        sourcePublicIds: [stagingId],
      }),
      false,
    );
    assert.equal(
      dataSourcesLib.isProblemShownInline({
        problem: "Pause failed",
        target: null,
        panel: { kind: "edit", publicId: homelabId },
        sourcePublicIds,
      }),
      false,
    );
  });

  it("gates Escape dismissal on open panel, idle pending state, and card focus", () => {
    const openEdit = { kind: /** @type {const} */ ("edit"), publicId: homelabId };
    const base = {
      panel: openEdit,
      pending: null,
      key: "Escape",
      isComposing: false,
      defaultPrevented: false,
      focusInsideCard: true,
    };

    assert.equal(dataSourcesLib.shouldClosePanelOnEscape(base), true);
    assert.equal(
      dataSourcesLib.shouldClosePanelOnEscape({ ...base, pending: `edit-${homelabId}` }),
      false,
    );
    assert.equal(
      dataSourcesLib.shouldClosePanelOnEscape({ ...base, focusInsideCard: false }),
      false,
    );
    assert.equal(dataSourcesLib.shouldClosePanelOnEscape({ ...base, isComposing: true }), false);
    assert.equal(
      dataSourcesLib.shouldClosePanelOnEscape({ ...base, defaultPrevented: true }),
      false,
    );
    assert.equal(dataSourcesLib.shouldClosePanelOnEscape({ ...base, key: "Enter" }), false);
    assert.equal(
      dataSourcesLib.shouldClosePanelOnEscape({ ...base, panel: { kind: "none" } }),
      false,
    );
  });

  it("builds consistent disclosure IDs and rejects invalid panel targets", () => {
    assert.equal(dataSourcesLib.panelContainerId("edit", homelabId), `edit-${homelabId}`);
    assert.equal(dataSourcesLib.panelTriggerId("edit", homelabId), `edit-trigger-${homelabId}`);
    assert.equal(dataSourcesLib.panelFocusTargetId("edit", homelabId), `name-${homelabId}`);
    assert.equal(
      dataSourcesLib.panelContainerId("disconnect", homelabId),
      `disconnect-${homelabId}`,
    );
    assert.equal(
      dataSourcesLib.panelTriggerId("disconnect", homelabId),
      `disconnect-trigger-${homelabId}`,
    );
    assert.equal(
      dataSourcesLib.panelFocusTargetId("disconnect", homelabId),
      `disconnect-confirm-${homelabId}`,
    );
    assert.throws(() => dataSourcesLib.panelContainerId("edit", ""), /Invariant violation/);
    assert.throws(
      () => dataSourcesLib.panelFocusTargetId(/** @type {any} */ ("pause"), homelabId),
      /Invariant violation/,
    );
  });

  it("returns panel-scoped problemTarget for edit/disconnect, not pause", async () => {
    const badName = await submitAction("update", {
      publicId: homelabId,
      name: "INVALID NAME",
      enabled: "true",
      token: "",
      intent: "edit",
    });
    assert.equal(badName.type, "failure");
    assert.equal(badName.status, 400);
    assert.deepEqual(badName.data.problemTarget, { kind: "edit", publicId: homelabId });
    assert.match(badName.data.problem, /Name must be/);

    const badToken = await submitAction("update", {
      publicId: homelabId,
      name: "homelab",
      enabled: "true",
      token: "has space",
      intent: "edit",
    });
    assert.equal(badToken.type, "failure");
    assert.equal(badToken.status, 400);
    assert.deepEqual(badToken.data.problemTarget, { kind: "edit", publicId: homelabId });
    assert.match(badToken.data.problem, /Paste the token/);

    refusal = { code: status.FAILED_PRECONDITION, message: "token rejected" };
    const updateRefused = await submitAction("update", {
      publicId: homelabId,
      name: "homelab",
      enabled: "true",
      token: "glsa_valid",
      intent: "edit",
    });
    assert.equal(updateRefused.type, "failure");
    assert.deepEqual(updateRefused.data.problemTarget, { kind: "edit", publicId: homelabId });
    assert.match(updateRefused.data.problem, /Token rejected\./);

    refusal = { code: status.UNAVAILABLE, message: "backend unavailable" };
    const pauseRefused = await submitAction("update", {
      publicId: homelabId,
      name: "homelab",
      enabled: "false",
      intent: "pause",
    });
    assert.equal(pauseRefused.type, "failure");
    assert.equal(pauseRefused.data.problemTarget, null);

    refusal = { code: status.FAILED_PRECONDITION, message: "probes use it: elo/errors" };
    const disconnectRefused = await submitAction("disconnect", { publicId: homelabId });
    assert.equal(disconnectRefused.type, "failure");
    assert.deepEqual(disconnectRefused.data.problemTarget, {
      kind: "disconnect",
      publicId: homelabId,
    });
    assert.match(disconnectRefused.data.problem, /elo\/errors/);

    const badUpdateId = await submitAction("update", {
      publicId: "not-a-uuid",
      name: "homelab",
      enabled: "true",
    });
    assert.equal(badUpdateId.type, "failure");
    assert.equal(badUpdateId.status, 400);
    assert.equal(badUpdateId.data.problemTarget, null);

    const badIntent = await submitAction("update", {
      publicId: homelabId,
      name: "homelab",
      enabled: "true",
      intent: "unknown",
    });
    assert.equal(badIntent.type, "failure");
    assert.equal(badIntent.status, 400);
    assert.equal(badIntent.data.problemTarget, null);

    const pauseWithToken = await submitAction("update", {
      publicId: homelabId,
      name: "homelab",
      enabled: "false",
      token: "glsa_valid",
      intent: "pause",
    });
    assert.equal(pauseWithToken.type, "failure");
    assert.equal(pauseWithToken.status, 400);
    assert.equal(pauseWithToken.data.problemTarget, null);

    const badDisconnectId = await submitAction("disconnect", { publicId: "not-a-uuid" });
    assert.equal(badDisconnectId.type, "failure");
    assert.equal(badDisconnectId.status, 400);
    assert.equal(badDisconnectId.data.problemTarget, null);
  });
});
