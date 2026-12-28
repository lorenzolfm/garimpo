import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { status as grpcStatus } from "@grpc/grpc-js";
import { createServer } from "vite";

const ISO_UTC_PATTERN = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/;

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("../src/lib/backend-status")} */
let backendStatus;
/** @type {typeof import("../src/lib/server/grpc")} */
let grpc;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let page;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  backendStatus = /** @type {typeof backendStatus} */ (
    await vite.ssrLoadModule("/src/lib/backend-status.ts")
  );
  grpc = /** @type {typeof grpc} */ (await vite.ssrLoadModule("/src/lib/server/grpc.ts"));
  page = (await vite.ssrLoadModule("/src/routes/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

describe("classifyBackendError", () => {
  it("names an invalid endpoint as a configuration error without exposing env var names", () => {
    const status = grpc.classifyBackendError(
      new grpc.EndpointConfigError("GARIMPO_GRPC_URL must not be empty"),
    );
    assert.equal(status.reasonCode, "configuration");
    assert.equal(status.label, "Backend configuration error");
    assert.doesNotMatch(status.guidance, /GARIMPO_GRPC_URL|NODE_ENV/);
    assert.match(status.guidance, /server configuration/i);
    assert.match(status.checkedAt, ISO_UTC_PATTERN);
  });

  it("names DEADLINE_EXCEEDED as a timeout", () => {
    const error = Object.assign(new Error("4 DEADLINE_EXCEEDED: secret-host:50051"), {
      code: grpcStatus.DEADLINE_EXCEEDED,
    });
    const status = grpc.classifyBackendError(error);
    assert.equal(status.reasonCode, "timeout");
    assert.equal(status.label, "Connection timed out");
    assert.doesNotMatch(status.guidance, /secret-host/);
    assert.match(status.checkedAt, ISO_UTC_PATTERN);
  });

  it("names InvalidResponseError as invalid_response", () => {
    const status = grpc.classifyBackendError(
      new grpc.InvalidResponseError("gRPC Ping returned an empty message"),
    );
    assert.equal(status.reasonCode, "invalid_response");
    assert.equal(status.label, "Invalid backend response");
    assert.match(status.guidance, /empty or invalid response/i);
    assert.match(status.checkedAt, ISO_UTC_PATTERN);
  });

  it("rejects missing gRPC unary responses as InvalidResponseError", async () => {
    const fakeClient = {};
    const fakeMethod = (
      /** @type {unknown} */ _req,
      /** @type {unknown} */ _metadata,
      /** @type {unknown} */ _options,
      /** @type {(err: null, res?: undefined) => void} */ callback,
    ) => {
      callback(null, undefined);
      return /** @type {any} */ ({});
    };

    await assert.rejects(grpc.unary(fakeClient, fakeMethod, {}), (error) => {
      assert.ok(error instanceof grpc.InvalidResponseError);
      assert.equal(grpc.classifyBackendError(error).reasonCode, "invalid_response");
      return true;
    });
  });

  for (const [name, error] of [
    [
      "UNAVAILABLE",
      Object.assign(new Error("14 UNAVAILABLE: connect ECONNREFUSED 10.0.0.5:50051"), {
        code: grpcStatus.UNAVAILABLE,
      }),
    ],
    ["a non-Error object with a DEADLINE_EXCEEDED code", { code: grpcStatus.DEADLINE_EXCEEDED }],
    ["a non-Error throw", undefined],
  ]) {
    it(`names ${name} as unreachable without leaking internals`, () => {
      const status = grpc.classifyBackendError(error);
      assert.equal(status.reasonCode, "unreachable");
      assert.equal(status.label, "Control plane unreachable");
      assert.doesNotMatch(status.guidance, /10\.0\.0\.5|ECONNREFUSED/);
      assert.match(status.checkedAt, ISO_UTC_PATTERN);
    });
  }
});

describe("overview state derivation", () => {
  it("models checking, connected, error, and retrying states cleanly", () => {
    const checking = backendStatus.deriveOverviewState(undefined, true);
    assert.equal(checking.kind, "checking");
    assert.deepEqual(checking.badge, { tone: "neutral", label: "Checking control plane…" });
    assert.equal(backendStatus.overviewBadgeState(checking), "in-progress");

    const connected = backendStatus.deriveOverviewState(
      backendStatus.makeBackendConnectedStatus(),
      false,
    );
    assert.equal(connected.kind, "connected");
    assert.equal(connected.checking, false);
    assert.deepEqual(connected.badge, { tone: "ok", label: "Control plane connected" });
    assert.equal(backendStatus.overviewBadgeState(connected), "online");

    const recheckingConnected = backendStatus.deriveOverviewState(
      backendStatus.makeBackendConnectedStatus(),
      true,
    );
    assert.equal(backendStatus.overviewBadgeState(recheckingConnected), "in-progress");

    const errorStatus = backendStatus.makeBackendErrorStatus("timeout");
    const disconnected = backendStatus.deriveOverviewState(errorStatus, false);
    assert.equal(disconnected.kind, "error");
    assert.equal(disconnected.checking, false);
    assert.equal(disconnected.status, errorStatus);
    assert.deepEqual(disconnected.badge, { tone: "error", label: "Connection timed out" });
    assert.equal(backendStatus.overviewBadgeState(disconnected), "failed");

    const retrying = backendStatus.deriveOverviewState(errorStatus, true);
    assert.equal(retrying.kind, "error");
    assert.equal(retrying.checking, true);
    assert.equal(retrying.status, errorStatus);
    assert.deepEqual(retrying.badge, { tone: "neutral", label: "Checking control plane…" });
    assert.equal(backendStatus.overviewBadgeState(retrying), "in-progress");
  });
});

describe("overview page", () => {
  it("server-renders a checking status without blocking or showing empty-fleet copy", () => {
    const { body } = render(page, { props: { data: { backend: new Promise(() => {}) } } });
    assert.match(body, /role="status"[^>]*>[\s\S]*Checking control plane…/);
    assert.doesNotMatch(body, /<button/);
    assert.doesNotMatch(body, /No workers paired yet\./);
    assert.doesNotMatch(body, /Idle\./);
    assert.doesNotMatch(body, /No projects registered yet\./);
    assert.match(body, /Checking control plane status…/);
  });
});
