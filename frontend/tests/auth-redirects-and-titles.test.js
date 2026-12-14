import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, describe, it } from "node:test";
import { Server, ServerCredentials } from "@grpc/grpc-js";
import { createServer } from "vite";

const SESSION_TOKEN = "test-session-token";
const SESSION_COOKIE = `garimpo_session=${SESSION_TOKEN}`;
const PUBLIC_ID = "admin-test";

/** Encode a single proto3 string field at field number 1. */
function encodeStringField1(/** @type {string} */ value) {
  const bytes = Buffer.from(value, "utf8");
  assert.ok(bytes.length < 128, "a one-byte varint length covers test strings");
  return Buffer.concat([Buffer.from([0x0a, bytes.length]), bytes]);
}

/** @param {string} path */
function rawMethod(path) {
  return {
    path,
    requestStream: false,
    responseStream: false,
    requestSerialize: (/** @type {Buffer} */ value) => value,
    requestDeserialize: (/** @type {Buffer} */ bytes) => bytes,
    responseSerialize: (/** @type {Buffer} */ value) => value,
    responseDeserialize: (/** @type {Buffer} */ bytes) => bytes,
  };
}

let listPasskeysShouldFail = false;

/** @type {import("@grpc/grpc-js").Server} */
let adminService;
/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {import("node:http").Server} */
let http;
/** @type {string} */
let origin;
/** @type {typeof import("../src/lib/server/auth")} */
let auth;
/** @type {typeof import("../src/lib/page-title")} */
let pageTitle;

before(async () => {
  adminService = new Server();
  adminService.addService(
    {
      whoAmI: rawMethod("/garimpo.admin.v1.AdminService/WhoAmI"),
      signIn: rawMethod("/garimpo.admin.v1.AdminService/SignIn"),
      listPasskeys: rawMethod("/garimpo.admin.v1.AdminService/ListPasskeys"),
      listPermissions: rawMethod("/garimpo.admin.v1.AdminService/ListPermissions"),
      listCrons: rawMethod("/garimpo.admin.v1.AdminService/ListCrons"),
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
        callback(null, encodeStringField1(PUBLIC_ID));
      },
      signIn: (
        /** @type {import("@grpc/grpc-js").ServerUnaryCall<Buffer, Buffer>} */ _call,
        /** @type {import("@grpc/grpc-js").sendUnaryData<Buffer>} */ callback,
      ) => {
        callback(null, encodeStringField1(SESSION_TOKEN));
      },
      listPasskeys: (
        /** @type {import("@grpc/grpc-js").ServerUnaryCall<Buffer, Buffer>} */ _call,
        /** @type {import("@grpc/grpc-js").sendUnaryData<Buffer>} */ callback,
      ) => {
        if (listPasskeysShouldFail) {
          callback({ code: 14, details: "passkey store unavailable" });
          return;
        }
        callback(null, Buffer.alloc(0));
      },
      listPermissions: (
        /** @type {import("@grpc/grpc-js").ServerUnaryCall<Buffer, Buffer>} */ _call,
        /** @type {import("@grpc/grpc-js").sendUnaryData<Buffer>} */ callback,
      ) => {
        callback(null, Buffer.alloc(0));
      },
      listCrons: (
        /** @type {import("@grpc/grpc-js").ServerUnaryCall<Buffer, Buffer>} */ _call,
        /** @type {import("@grpc/grpc-js").sendUnaryData<Buffer>} */ callback,
      ) => {
        callback(null, Buffer.alloc(0));
      },
    },
  );
  const adminPort = await new Promise((resolve, reject) =>
    adminService.bindAsync("127.0.0.1:0", ServerCredentials.createInsecure(), (error, port) =>
      error ? reject(error) : resolve(port),
    ),
  );
  process.env.GARIMPO_ADMIN_GRPC_URL = `127.0.0.1:${adminPort}`;

  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
  });
  auth = /** @type {typeof auth} */ (await vite.ssrLoadModule("/src/lib/server/auth.ts"));
  pageTitle = /** @type {typeof pageTitle} */ (await vite.ssrLoadModule("/src/lib/page-title.ts"));

  http = createHttpServer(vite.middlewares);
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

/**
 * @param {string} path
 * @param {RequestInit} [init]
 */
const signedInFetch = (path, init = {}) =>
  fetch(`${origin}${path}`, {
    ...init,
    headers: { cookie: SESSION_COOKIE, ...(init.headers ?? {}) },
  });

describe("safeRedirectTarget", () => {
  it("defaults to / when next is missing or invalid", () => {
    for (const input of [
      undefined,
      null,
      "",
      "https://evil.example/admin",
      "//evil.example/admin",
      "/.//evil.example/admin",
      "/\\evil.example",
      "/admin\r\nSet-Cookie: a=b",
      "/login",
      "/login/passkey/finish",
      "/logout",
      "/logout/now",
    ]) {
      assert.equal(auth.safeRedirectTarget(input), "/");
    }
  });

  it("preserves safe relative paths", () => {
    assert.equal(auth.safeRedirectTarget("/admin"), "/admin");
    assert.equal(auth.safeRedirectTarget("/projects"), "/projects");
    assert.equal(auth.safeRedirectTarget("/runs/42?tab=logs#top"), "/runs/42?tab=logs#top");
  });
});

describe("formatPageTitle", () => {
  for (const [topic, expected] of [
    ["Sign in", "Sign in | garimpo"],
    ["Admin", "Admin | garimpo"],
    ["Change Password", "Change Password | garimpo"],
    ["TOTP 2FA", "TOTP 2FA | garimpo"],
    ["Passkeys", "Passkeys | garimpo"],
  ]) {
    it(`formats ${topic}`, () => {
      assert.equal(pageTitle.formatPageTitle(topic), expected);
    });
  }
});

describe("login redirects", () => {
  it("redirects unauthenticated GET / to /login without a next parameter", async () => {
    const response = await fetch(`${origin}/`, { redirect: "manual" });
    assert.equal(response.status, 303);
    assert.equal(response.headers.get("location"), "/login");
  });

  it("renders /login with Sign in title and next=/ by default", async () => {
    const response = await fetch(`${origin}/login`);
    const body = await response.text();
    assert.equal(response.status, 200);
    assert.match(body, /<title>Sign in \| garimpo<\/title>/);
    assert.match(body, /<input type="hidden" name="next" value="\/"/);
  });

  it("preserves an explicit safe next target on /login", async () => {
    const response = await fetch(`${origin}/login?next=%2Fadmin`);
    const body = await response.text();
    assert.equal(response.status, 200);
    assert.match(body, /<input type="hidden" name="next" value="\/admin"/);
  });

  it("falls back to / for an unsafe next target on /login", async () => {
    const response = await fetch(`${origin}/login?next=https%3A%2F%2Fevil.example`);
    const body = await response.text();
    assert.equal(response.status, 200);
    assert.match(body, /<input type="hidden" name="next" value="\/"/);
  });

  it("redirects an already-authenticated visitor on /login to / when next is omitted", async () => {
    const response = await signedInFetch("/login", { redirect: "manual" });
    assert.equal(response.status, 303);
    assert.equal(response.headers.get("location"), "/");
  });

  it("redirects an already-authenticated visitor on /login to the explicit next target", async () => {
    const response = await signedInFetch("/login?next=%2Fprojects", { redirect: "manual" });
    assert.equal(response.status, 303);
    assert.equal(response.headers.get("location"), "/projects");
  });

  it("redirects POST /login to / when next is omitted", async () => {
    const form = new URLSearchParams({
      email: "admin@example.com",
      password: "correct-horse-battery-staple",
    });
    const response = await fetch(`${origin}/login`, {
      method: "POST",
      redirect: "manual",
      headers: {
        origin,
        accept: "text/html",
        "content-type": "application/x-www-form-urlencoded",
      },
      body: form.toString(),
    });
    assert.equal(response.status, 303);
    assert.equal(response.headers.get("location"), "/");
  });

  it("redirects POST /login to explicit next target when provided", async () => {
    const form = new URLSearchParams({
      email: "admin@example.com",
      password: "correct-horse-battery-staple",
      next: "/admin",
    });
    const response = await fetch(`${origin}/login`, {
      method: "POST",
      redirect: "manual",
      headers: {
        origin,
        accept: "text/html",
        "content-type": "application/x-www-form-urlencoded",
      },
      body: form.toString(),
    });
    assert.equal(response.status, 303);
    assert.equal(response.headers.get("location"), "/admin");
  });
});

describe("admin page titles", () => {
  for (const [path, expectedTitle] of [
    ["/admin", "Admin | garimpo"],
    ["/admin/password", "Change Password | garimpo"],
    ["/admin/totp", "TOTP 2FA | garimpo"],
    ["/admin/passkeys", "Passkeys | garimpo"],
  ]) {
    it(`renders ${expectedTitle} on ${path}`, async () => {
      listPasskeysShouldFail = false;
      const response = await signedInFetch(path);
      const body = await response.text();
      assert.equal(response.status, 200);
      assert.match(body, new RegExp(`<title>${expectedTitle.replace("|", "\\|")}<\\/title>`));
    });
  }

  it("still renders Passkeys | garimpo on /admin/passkeys when ListPasskeys fails", async () => {
    listPasskeysShouldFail = true;
    try {
      const response = await signedInFetch("/admin/passkeys");
      const body = await response.text();
      assert.equal(response.status, 200);
      assert.match(body, /<title>Passkeys \| garimpo<\/title>/);
    } finally {
      listPasskeysShouldFail = false;
    }
  });
});
