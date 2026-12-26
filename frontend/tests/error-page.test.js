import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, describe, it } from "node:test";
import { Server, ServerCredentials } from "@grpc/grpc-js";
import { createServer, isRunnableDevEnvironment } from "vite";

// Every page sits behind admin sign-in, so the shell renders only for a session the admin
// service accepts. A stand-in AdminService answers WhoAmI for this token and no other call.
const SESSION_TOKEN = "test-session-token";
const SESSION_COOKIE = `garimpo_session=${SESSION_TOKEN}`;
const PUBLIC_ID = "admin-test";

/** WhoAmIResponse { string public_id = 1; } encoded by hand: the test has no codegen. */
function encodeWhoAmIResponse(/** @type {string} */ publicId) {
  const bytes = Buffer.from(publicId, "utf8");
  assert.ok(bytes.length < 128, "a one-byte varint length covers the test public id");
  return Buffer.concat([Buffer.from([0x0a, bytes.length]), bytes]);
}

/** @type {import("@grpc/grpc-js").Server} */
let adminService;
/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {import("node:http").Server} */
let http;
/** @type {string} */
let origin;

before(async () => {
  adminService = new Server();
  adminService.addService(
    {
      whoAmI: {
        path: "/garimpo.admin.v1.AdminService/WhoAmI",
        requestStream: false,
        responseStream: false,
        requestSerialize: (/** @type {Buffer} */ value) => value,
        requestDeserialize: (/** @type {Buffer} */ bytes) => bytes,
        responseSerialize: (/** @type {Buffer} */ value) => value,
        responseDeserialize: (/** @type {Buffer} */ bytes) => bytes,
      },
    },
    {
      whoAmI: (
        /** @type {import("@grpc/grpc-js").ServerUnaryCall<Buffer, Buffer>} */ call,
        /** @type {import("@grpc/grpc-js").sendUnaryData<Buffer>} */ callback,
      ) => {
        const [authorization] = call.metadata.get("authorization");
        if (authorization !== `Bearer ${SESSION_TOKEN}`) {
          callback({ code: 16, details: "no session" });
          return;
        }
        callback(null, encodeWhoAmIResponse(PUBLIC_ID));
      },
    },
  );
  const adminPort = await new Promise((resolve, reject) =>
    adminService.bindAsync("127.0.0.1:0", ServerCredentials.createInsecure(), (error, port) =>
      error ? reject(error) : resolve(port),
    ),
  );
  process.env.GARIMPO_ADMIN_GRPC_URL = `127.0.0.1:${adminPort}`;
  process.env.GARIMPO_GRPC_URL = "http://invalid-grpc-target";

  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
  });
  http = createHttpServer(vite.middlewares);
  // `once` rejects on "error", so a failed bind fails the suite instead of hanging it.
  http.listen(0, "127.0.0.1");
  await once(http, "listening");
  const address = /** @type {import("node:net").AddressInfo} */ (http.address());
  origin = `http://127.0.0.1:${address.port}`;
});

after(async () => {
  await new Promise((resolve, reject) =>
    http.close((error) => (error ? reject(error) : resolve(undefined))),
  );
  await vite.close();
  adminService.forceShutdown();
});

/** @param {string} path */
const signedInFetch = (path) => fetch(`${origin}${path}`, { headers: { cookie: SESSION_COOKIE } });

describe("sign-in gate", () => {
  it("sends a visitor without a session to the sign-in page", async () => {
    const response = await fetch(`${origin}/runs`, { redirect: "manual" });
    assert.equal(response.status, 303);
    assert.equal(response.headers.get("location"), "/login?next=%2Fruns");
  });
});

describe("error page", () => {
  it("renders an unknown route as a 404 inside the app shell with a way back", async () => {
    const response = await signedInFetch("/no-such-page");
    const body = await response.text();
    assert.equal(response.status, 404);
    assert.match(body, /<title>Error 404 \| garimpo<\/title>/);
    assert.match(body, /<nav aria-label="Primary"/);
    assert.match(body, /Error 404/);
    assert.match(body, /<h1 id="error-heading"[^>]*>\s*Page not found\s*<\/h1>/);
    assert.match(body, /<a href="\/"[^>]*>\s*Back to Overview\s*<\/a>/);
    assert.match(body, /<button[^>]*type="button"[^>]*>\s*Try again\s*<\/button>/);
    assert.doesNotMatch(body, /Error reference:/);
  });

  it("renders an application 404 without an unexpected error reference", async () => {
    const response = await signedInFetch("/runs/invalid");
    const body = await response.text();
    assert.equal(response.status, 404);
    assert.match(body, /Page not found/);
    assert.doesNotMatch(body, /Error reference:/);
  });

  it("renders an unhandled 500 with a logged errorId and hides internal details", async (t) => {
    const ssr = vite.environments.ssr;
    assert.ok(isRunnableDevEnvironment(ssr));
    const { EndpointConfigError, control } = await ssr.runner.import("/src/lib/server/grpc.ts");
    t.mock.method(control(), "getRun", () => {
      throw new EndpointConfigError(
        "GARIMPO_ADMIN_GRPC_URL must be a gRPC target: http://invalid-grpc-target",
      );
    });
    /** @type {unknown[][]} */
    const logged = [];
    const originalConsoleError = console.error;
    console.error = (...args) => logged.push(args);
    try {
      const response = await signedInFetch("/runs/1");
      const body = await response.text();
      assert.equal(response.status, 500);
      assert.match(body, /<title>Error 500 \| garimpo<\/title>/);
      assert.match(body, /Error 500/);
      assert.match(body, /<h1 id="error-heading"[^>]*>\s*Something went wrong\s*<\/h1>/);
      assert.match(body, /<a href="\/"[^>]*>\s*Back to Overview\s*<\/a>/);
      assert.match(body, /<button[^>]*type="button"[^>]*>\s*Try again\s*<\/button>/);
      assert.doesNotMatch(body, /GARIMPO_ADMIN_GRPC_URL/);
      assert.doesNotMatch(body, /invalid-grpc-target/);

      const referenceMatch = body.match(/Error reference:\s*<span[^>]*>([0-9a-f]{8})<\/span>/);
      assert.ok(referenceMatch, "the 500 page displays an 8-hex-char error reference");
      const errorId = referenceMatch[1];
      const errorLogs = logged.filter(([first]) => String(first).startsWith("[error:"));
      assert.equal(errorLogs.length, 1);
      assert.match(String(errorLogs[0][0]), new RegExp(`\\[error:${errorId}\\]`));
      assert.match(String(errorLogs[0][0]), /GET \/runs\/1/);
    } finally {
      console.error = originalConsoleError;
    }
  });

  it("returns 405 without logging a server error on a disallowed method", async () => {
    /** @type {unknown[][]} */
    const logged = [];
    const originalConsoleError = console.error;
    console.error = (...args) => logged.push(args);
    try {
      const response = await fetch(`${origin}/`, {
        method: "POST",
        headers: { cookie: SESSION_COOKIE, origin },
      });
      assert.equal(response.status, 405);
      const body = await response.text();
      assert.doesNotMatch(body, /Error reference:/);
      const errorLogs = logged.filter(([first]) => String(first).startsWith("[error:"));
      assert.equal(errorLogs.length, 0);
    } finally {
      console.error = originalConsoleError;
    }
  });
});

describe("parseErrorId", () => {
  it("accepts 8 lowercase hex characters and rejects malformed values", async () => {
    const { parseErrorId } = await vite.ssrLoadModule("/src/lib/error-id.ts");
    assert.equal(parseErrorId("a1b2c3d4"), "a1b2c3d4");
    assert.equal(parseErrorId("  0123abcd  "), "0123abcd");
    assert.equal(parseErrorId(undefined), null);
    assert.equal(parseErrorId(""), null);
    assert.equal(parseErrorId("   "), null);
    assert.equal(parseErrorId("--------"), null);
    assert.equal(parseErrorId("A1B2C3D4"), null);
    assert.equal(parseErrorId("a1b2c3d"), null);
    assert.equal(parseErrorId("a1b2c3d4e"), null);
    assert.equal(parseErrorId("not-an-id"), null);
  });
});

describe("server handleError hook", () => {
  it("logs unexpected errors with a short errorId and returns a safe message", async () => {
    const { handleError } = await vite.ssrLoadModule("/src/hooks.server.ts");
    /** @type {unknown[][]} */
    const logged = [];
    const originalConsoleError = console.error;
    console.error = (...args) => logged.push(args);
    try {
      const secretError = new Error("GARIMPO_GRPC_URL is required when NODE_ENV=production");
      const result = handleError({
        kind: "unknown",
        error: secretError,
        event: {
          request: { method: "GET" },
          url: new URL("http://127.0.0.1/runs/123"),
        },
      });
      assert.equal(result.message, "An unexpected error occurred.");
      assert.match(result.errorId, /^[0-9a-f]{8}$/);
      assert.doesNotMatch(result.message, /GARIMPO_GRPC_URL/);
      assert.equal(logged.length, 1);
      assert.match(String(logged[0][0]), new RegExp(`\\[error:${result.errorId}\\]`));
      assert.match(String(logged[0][0]), /GET \/runs\/123/);
      assert.equal(logged[0][1], secretError);
    } finally {
      console.error = originalConsoleError;
    }
  });

  it("returns a plain 404 message without an errorId or server error log", async () => {
    const { handleError } = await vite.ssrLoadModule("/src/hooks.server.ts");
    /** @type {unknown[][]} */
    const logged = [];
    const originalConsoleError = console.error;
    console.error = (...args) => logged.push(args);
    try {
      const result = handleError({
        kind: "framework",
        error: { status: 404, message: "Not Found" },
        event: {
          request: { method: "GET" },
          url: new URL("http://127.0.0.1/missing"),
        },
      });
      assert.deepEqual(result, { message: "Page not found" });
      assert.equal(logged.length, 0);
    } finally {
      console.error = originalConsoleError;
    }
  });

  it("preserves safe 4xx framework messages without an errorId or server error log", async () => {
    const { handleError } = await vite.ssrLoadModule("/src/hooks.server.ts");
    /** @type {unknown[][]} */
    const logged = [];
    const originalConsoleError = console.error;
    console.error = (...args) => logged.push(args);
    try {
      const result = handleError({
        kind: "framework",
        error: { status: 405, message: "Method Not Allowed" },
        event: {
          request: { method: "POST" },
          url: new URL("http://127.0.0.1/"),
        },
      });
      assert.deepEqual(result, { message: "Method Not Allowed" });
      assert.equal(logged.length, 0);
    } finally {
      console.error = originalConsoleError;
    }
  });
});

describe("primary navigation", () => {
  /** @param {string} body */
  const overviewLink = (body) => {
    const nav = body.match(/<nav aria-label="Primary"[\s\S]*?<\/nav>/);
    assert.ok(nav, "the layout renders the primary navigation");
    const markup = nav[0].replaceAll(/<!--[^>]*-->/g, "");
    const link = markup.match(/<a href="\/"[^>]*>\s*Overview\s*<\/a>/);
    assert.ok(link, "the primary navigation links to the overview");
    return link[0];
  };

  it("marks Overview as the current page on /", async () => {
    // The overview streams its backend check, so read only up to the header instead of
    // waiting for a control plane the test does not run.
    const response = await signedInFetch("/");
    assert.equal(response.status, 200);
    assert.ok(response.body);
    const reader = response.body.getReader();
    const decoder = new TextDecoder();
    let head = "";
    while (!head.includes("</nav>")) {
      const { done, value } = await reader.read();
      assert.equal(done, false, "the response ended before the primary navigation");
      head += decoder.decode(value, { stream: true });
    }
    await reader.cancel();
    assert.match(overviewLink(head), /aria-current="page"/);
  });

  it("does not mark Overview as current on an unknown route", async () => {
    const response = await signedInFetch("/no-such-page");
    const body = await response.text();
    assert.equal(response.status, 404);
    assert.doesNotMatch(overviewLink(body), /aria-current/);
  });
});
