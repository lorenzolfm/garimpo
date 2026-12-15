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
  it("names an invalid endpoint as a configuration error without exposing env var names", () => {
    const status = grpc.classifyBackendError(
      new grpc.EndpointConfigError("GARIMPO_GRPC_URL must not be empty"),
    );
    assert.equal(status.label, "Backend configuration error");
    assert.doesNotMatch(status.guidance, /GARIMPO_GRPC_URL|NODE_ENV/);
    assert.match(status.guidance, /server configuration/i);
  });

  it("names DEADLINE_EXCEEDED as a timeout", () => {
    const error = Object.assign(new Error("4 DEADLINE_EXCEEDED"), {
      code: grpcStatus.DEADLINE_EXCEEDED,
    });
    assert.equal(grpc.classifyBackendError(error).label, "Connection timed out");
  });

  for (const [name, error] of [
    ["UNAVAILABLE", Object.assign(new Error("14 UNAVAILABLE"), { code: grpcStatus.UNAVAILABLE })],
    ["an empty Ping", new Error("gRPC Ping returned an empty message")],
    ["a non-Error throw", undefined],
  ]) {
    it(`names ${name} as unreachable`, () => {
      assert.equal(grpc.classifyBackendError(error).label, "Control plane unreachable");
    });
  }
});

describe("overview page", () => {
  it("server-renders a checking status without blocking on the backend", () => {
    const { body } = render(page, { props: { data: { backend: new Promise(() => {}) } } });
    assert.match(body, /role="status"[^>]*>[\s\S]*Checking control plane…/);
    assert.doesNotMatch(body, /<button/);
  });
});
