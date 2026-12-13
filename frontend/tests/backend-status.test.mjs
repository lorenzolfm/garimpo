import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { after, before, describe, it } from "node:test";
import { status as grpcStatus } from "@grpc/grpc-js";
import { createServer } from "vite";

let vite;
let grpcModule;
let pageServerModule;
let pageComponent;
let render;

before(async () => {
  vite = await createServer({
    root: process.cwd(),
    logLevel: "error",
    server: { middlewareMode: true },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  grpcModule = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
  pageServerModule = await vite.ssrLoadModule("/src/routes/+page.server.ts");
  pageComponent = (await vite.ssrLoadModule("/src/routes/+page.svelte")).default;
});

after(async () => {
  await vite?.close();
});

describe("checkBackendStatus", () => {
  it("returns connected for healthy pong responses and defaults timeout to 2000ms", async () => {
    let seenTimeout;
    const result = await grpcModule.checkBackendStatus(undefined, async (timeoutMs) => {
      seenTimeout = timeoutMs;
      return "pong";
    });
    assert.deepEqual(result, { state: "connected" });
    assert.equal(seenTimeout, 2_000);
  });

  it("classifies GARIMPO_GRPC_URL validation errors as config without internals", async () => {
    const originalError = console.error;
    const logged = [];
    console.error = (...args) => logged.push(args);
    try {
      const invalidInputs = ["", "host with spaces:50051", "http://127.0.0.1:50051"];
      for (const raw of invalidInputs) {
        const result = await grpcModule.checkBackendStatus(2_000, async () => {
          grpcModule.parseEndpoint("GARIMPO_GRPC_URL", raw, "127.0.0.1:50051");
          return "pong";
        });
        assert.equal(result.state, "error");
        assert.equal(result.category, "config");
        assert.equal(result.label, "Backend configuration error");
        assert.ok(result.guidance.includes("GARIMPO_GRPC_URL"));
        assert.ok(!result.guidance.includes("http://127.0.0.1:50051"));
      }
      assert.equal(logged.length, invalidInputs.length);
    } finally {
      console.error = originalError;
    }
  });

  it("classifies DEADLINE_EXCEEDED errors as timeout", async () => {
    const originalError = console.error;
    let loggedCount = 0;
    console.error = () => {
      loggedCount += 1;
    };
    try {
      const err = Object.assign(new Error("4 DEADLINE_EXCEEDED: Deadline exceeded"), {
        code: grpcStatus.DEADLINE_EXCEEDED,
      });
      const result = await grpcModule.checkBackendStatus(500, async () => {
        throw err;
      });
      assert.equal(result.state, "error");
      assert.equal(result.category, "timeout");
      assert.equal(result.label, "Connection timed out");
      assert.ok(!result.label.includes("DEADLINE_EXCEEDED"));
      assert.equal(loggedCount, 1);
    } finally {
      console.error = originalError;
    }
  });

  it("classifies UNAVAILABLE errors as unreachable", async () => {
    const originalError = console.error;
    console.error = () => {};
    try {
      const err = Object.assign(new Error("14 UNAVAILABLE: Connection refused"), {
        code: grpcStatus.UNAVAILABLE,
      });
      const result = await grpcModule.checkBackendStatus(2_000, async () => {
        throw err;
      });
      assert.equal(result.state, "error");
      assert.equal(result.category, "unreachable");
      assert.equal(result.label, "Control plane unreachable");
      assert.equal(result.guidance, "Verify the backend service is running, then try again.");
    } finally {
      console.error = originalError;
    }
  });

  it("classifies empty ping responses as unreachable", async () => {
    const originalError = console.error;
    console.error = () => {};
    try {
      const result = await grpcModule.checkBackendStatus(2_000, async () => {
        throw new Error("gRPC Ping returned an empty message");
      });
      assert.equal(result.state, "error");
      assert.equal(result.category, "unreachable");
      assert.equal(result.label, "Control plane unreachable");
    } finally {
      console.error = originalError;
    }
  });
});

describe("+page.server.ts load", () => {
  it("registers ci:backend-status dependency and returns a streamed promise", async () => {
    const deps = [];
    const originalError = console.error;
    console.error = () => {};
    try {
      const result = pageServerModule.load({
        depends: (dep) => deps.push(dep),
      });
      assert.deepEqual(deps, ["ci:backend-status"]);
      assert.ok(result.backend instanceof Promise);
      const settled = await result.backend;
      assert.ok(settled.state === "connected" || settled.state === "error");
    } finally {
      console.error = originalError;
    }
  });
});

describe("+page.svelte status UI", () => {
  it("renders accessible live region, aria-hidden dot, plain copy, and busy retry", () => {
    const pending = new Promise(() => {});
    const { body } = render(pageComponent, {
      props: { data: { backend: pending } },
    });

    assert.match(body, /role="status"/);
    assert.match(body, /aria-live="polite"/);
    assert.match(body, /aria-hidden="true"/);
    assert.match(body, /Checking status\.\.\./);
    assert.doesNotMatch(body, /gRPC:/);
    assert.doesNotMatch(body, /gRPC unreachable/);
    assert.match(body, /<button[^>]*disabled[^>]*aria-busy="true"[^>]*>[\s\S]*Retry/);
  });

  it("wires invalidate and plain-language labels in +page.svelte", async () => {
    const source = await readFile(new URL("../src/routes/+page.svelte", import.meta.url), "utf8");
    assert.ok(source.includes('invalidate("ci:backend-status")'));
    assert.ok(source.includes("Control plane connected"));
    assert.ok(source.includes("Control plane unreachable"));
    assert.ok(source.includes("{backend.label}"));
    assert.ok(source.includes("{backend.guidance}"));
  });
});
