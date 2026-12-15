import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { status as grpcStatus } from "@grpc/grpc-js";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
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
  grpc = /** @type {typeof grpc} */ (await vite.ssrLoadModule("/src/lib/server/grpc.ts"));
  page = (await vite.ssrLoadModule("/src/routes/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

describe("classifyBackendError", () => {
  it("names an invalid GARIMPO_GRPC_URL as a configuration error", () => {
    const status = grpc.classifyBackendError(
      new grpc.EndpointConfigError("GARIMPO_GRPC_URL must not be empty"),
      "2026-12-13T16:08:12.000Z",
    );
    assert.equal(status.reasonCode, "configuration");
    assert.equal(status.label, "Backend configuration error");
    assert.match(status.guidance, /GARIMPO_GRPC_URL/);
    assert.equal(status.checkedAt, "2026-12-13T16:08:12.000Z");
  });

  it("names DEADLINE_EXCEEDED as a timeout", () => {
    const error = Object.assign(new Error("4 DEADLINE_EXCEEDED: secret-host:50051"), {
      code: grpcStatus.DEADLINE_EXCEEDED,
    });
    const status = grpc.classifyBackendError(error);
    assert.equal(status.reasonCode, "timeout");
    assert.equal(status.label, "Connection timed out");
    assert.doesNotMatch(status.guidance, /secret-host/);
  });

  it("names InvalidResponseError as invalid_response", () => {
    const status = grpc.classifyBackendError(
      new grpc.InvalidResponseError("gRPC Ping returned an empty message"),
    );
    assert.equal(status.reasonCode, "invalid_response");
    assert.equal(status.label, "Invalid backend response");
    assert.match(status.guidance, /empty or invalid response/i);
  });

  for (const [name, error] of [
    [
      "UNAVAILABLE",
      Object.assign(new Error("14 UNAVAILABLE: connect ECONNREFUSED 10.0.0.5:50051"), {
        code: grpcStatus.UNAVAILABLE,
      }),
    ],
    ["a non-Error throw", undefined],
  ]) {
    it(`names ${name} as unreachable without leaking internals`, () => {
      const status = grpc.classifyBackendError(error);
      assert.equal(status.reasonCode, "unreachable");
      assert.equal(status.label, "Control plane unreachable");
      assert.doesNotMatch(status.guidance, /10\.0\.0\.5|ECONNREFUSED/);
    });
  }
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
