import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, describe, it } from "node:test";
import { Server, ServerCredentials } from "@grpc/grpc-js";
import { createServer } from "vite";

const SESSION_TOKEN = "test-session-token";
const SESSION_COOKIE = `garimpo_session=${SESSION_TOKEN}`;
const PUBLIC_ID = "admin-test";
const VALID_PASSKEY_ASSERTION = {
  challenge: Buffer.alloc(32, 1).toString("base64url"),
  credentialId: Buffer.from("cred-1").toString("base64url"),
  clientDataJson: Buffer.from('{"type":"webauthn.get"}').toString("base64url"),
  authenticatorData: Buffer.alloc(37, 2).toString("base64url"),
  signature: Buffer.alloc(64, 3).toString("base64url"),
};

/** Encode a single proto3 string field at field number 1. */
function encodeStringField1(/** @type {string} */ value) {
  const bytes = Buffer.from(value, "utf8");
  assert.ok(bytes.length < 128, "a one-byte varint length covers test strings");
  return Buffer.concat([Buffer.from([0x0a, bytes.length]), bytes]);
}

/** Encode SignInResponse / FinishPasskeySignInResponse (fields 1 and 2). */
function encodeSignInResponse(
  /** @type {string} */ sessionToken,
  /** @type {boolean} */ mustChange,
) {
  const tokenField = encodeStringField1(sessionToken);
  return mustChange ? Buffer.concat([tokenField, Buffer.from([0x10, 0x01])]) : tokenField;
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
let passwordMustChange = false;
let sessionsWithoutLogin = 0;

/** @type {import("@grpc/grpc-js").Server | undefined} */
let adminService;
/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {import("node:http").Server | undefined} */
let http;
/** @type {string} */
let origin;
/** @type {typeof import("../src/lib/server/auth")} */
let auth;
/** @type {typeof import("../src/lib/page-title")} */
let pageTitle;

before(async () => {
  const server = new Server();
  adminService = server;
  server.addService(
    {
      whoAmI: rawMethod("/garimpo.admin.v1.AdminService/WhoAmI"),
      signIn: rawMethod("/garimpo.admin.v1.AdminService/SignIn"),
      finishPasskeySignIn: rawMethod("/garimpo.admin.v1.AdminService/FinishPasskeySignIn"),
      listPasskeys: rawMethod("/garimpo.admin.v1.AdminService/ListPasskeys"),
      listPermissions: rawMethod("/garimpo.admin.v1.AdminService/ListPermissions"),
      listCrons: rawMethod("/garimpo.admin.v1.AdminService/ListCrons"),
      openNoLoginSession: rawMethod("/garimpo.admin.v1.AdminService/OpenNoLoginSession"),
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
        callback(null, encodeSignInResponse(SESSION_TOKEN, passwordMustChange));
      },
      finishPasskeySignIn: (
        /** @type {import("@grpc/grpc-js").ServerUnaryCall<Buffer, Buffer>} */ _call,
        /** @type {import("@grpc/grpc-js").sendUnaryData<Buffer>} */ callback,
      ) => {
        callback(null, encodeSignInResponse(SESSION_TOKEN, passwordMustChange));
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
      openNoLoginSession: (
        /** @type {import("@grpc/grpc-js").ServerUnaryCall<Buffer, Buffer>} */ _call,
        /** @type {import("@grpc/grpc-js").sendUnaryData<Buffer>} */ callback,
      ) => {
        sessionsWithoutLogin += 1;
        callback(null, encodeStringField1(SESSION_TOKEN));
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
    server.bindAsync("127.0.0.1:0", ServerCredentials.createInsecure(), (error, port) =>
      error ? reject(error) : resolve(port),
    ),
  );
  process.env.GARIMPO_ADMIN_GRPC_URL = `127.0.0.1:${adminPort}`;

  const devServer = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
  });
  vite = devServer;
  auth = /** @type {typeof auth} */ (await devServer.ssrLoadModule("/src/lib/server/auth.ts"));
  pageTitle = /** @type {typeof pageTitle} */ (
    await devServer.ssrLoadModule("/src/lib/page-title.ts")
  );

  const httpServer = createHttpServer(devServer.middlewares);
  http = httpServer;
  httpServer.listen(0, "127.0.0.1");
  await once(httpServer, "listening");
  const address = /** @type {import("node:net").AddressInfo} */ (httpServer.address());
  origin = `http://127.0.0.1:${address.port}`;
});

after(async () => {
  const httpServer = http;
  try {
    if (httpServer?.listening) {
      await new Promise((resolve, reject) =>
        httpServer.close((error) => (error ? reject(error) : resolve(undefined))),
      );
    }
  } finally {
    try {
      if (vite) {
        await vite.close();
      }
    } finally {
      adminService?.forceShutdown();
    }
  }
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

/** @param {string} [next] */
const postLogin = (next) => {
  const form = new URLSearchParams({
    email: "admin@example.com",
    password: "correct-horse-battery-staple",
    ...(next === undefined ? {} : { next }),
  });
  return fetch(`${origin}/login`, {
    method: "POST",
    redirect: "manual",
    headers: {
      origin,
      accept: "text/html",
      "content-type": "application/x-www-form-urlencoded",
    },
    body: form.toString(),
  });
};

/** @param {string} [next] */
const postPasskeyFinish = (next) =>
  fetch(`${origin}/login/passkey/finish`, {
    method: "POST",
    headers: {
      origin,
      accept: "application/json",
      "content-type": "application/json",
    },
    body: JSON.stringify({
      assertion: VALID_PASSKEY_ASSERTION,
      ...(next === undefined ? {} : { next }),
    }),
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

  it("asks for a login on every page unless GARIMPO_LOGIN turns it off", async () => {
    assert.equal(process.env.GARIMPO_LOGIN, undefined);
    for (const path of ["/runs", "/schedule", "/projects/demo/secrets", "/admin"]) {
      const response = await fetch(`${origin}${path}`, { redirect: "manual" });
      assert.equal(response.status, 303, path);
      assert.equal(response.headers.get("location"), `/login?next=${encodeURIComponent(path)}`);
    }
    assert.equal(sessionsWithoutLogin, 0);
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

  it("redirects an authenticated visitor on /login to the explicit next target", async () => {
    const response = await signedInFetch("/login?next=%2Fprojects", { redirect: "manual" });
    assert.equal(response.status, 303);
    assert.equal(response.headers.get("location"), "/projects");
  });

  it("redirects POST /login to / when next is omitted", async () => {
    const response = await postLogin();
    assert.equal(response.status, 303);
    assert.equal(response.headers.get("location"), "/");
  });

  it("redirects POST /login to explicit next target when provided", async () => {
    const response = await postLogin("/admin");
    assert.equal(response.status, 303);
    assert.equal(response.headers.get("location"), "/admin");
  });

  it("falls back to / on POST /login for an unsafe next target", async () => {
    const response = await postLogin("https://evil.example");
    assert.equal(response.status, 303);
    assert.equal(response.headers.get("location"), "/");
  });

  it("redirects POST /login to /admin/password when password must change", async () => {
    passwordMustChange = true;
    try {
      const response = await postLogin("/projects");
      assert.equal(response.status, 303);
      assert.equal(response.headers.get("location"), "/admin/password");
    } finally {
      passwordMustChange = false;
    }
  });

  it("returns redirectTo / from POST /login/passkey/finish when next is omitted", async () => {
    const response = await postPasskeyFinish();
    assert.equal(response.status, 200);
    assert.deepEqual(await response.json(), { redirectTo: "/" });
  });

  it("preserves explicit next on POST /login/passkey/finish", async () => {
    const response = await postPasskeyFinish("/projects");
    assert.equal(response.status, 200);
    assert.deepEqual(await response.json(), { redirectTo: "/projects" });
  });

  it("falls back to / on POST /login/passkey/finish for an unsafe next target", async () => {
    const response = await postPasskeyFinish("https://evil.example");
    assert.equal(response.status, 200);
    assert.deepEqual(await response.json(), { redirectTo: "/" });
  });

  it("returns /admin/password on passkey finish when password must change", async () => {
    passwordMustChange = true;
    try {
      const response = await postPasskeyFinish("/projects");
      assert.equal(response.status, 200);
      assert.deepEqual(await response.json(), { redirectTo: "/admin/password" });
    } finally {
      passwordMustChange = false;
    }
  });
});

describe("admin page titles", () => {
  for (const [path, expectedTitle] of [
    ["/admin", "Admin | garimpo"],
    ["/admin/password", "Change Password | garimpo"],
    ["/admin/totp", "TOTP 2FA | garimpo"],
    ["/admin/passkeys", "Passkeys | garimpo"],
    ["/admin/permissions", "Admin Permissions | garimpo"],
  ]) {
    it(`renders ${expectedTitle} on ${path}`, async () => {
      listPasskeysShouldFail = false;
      const response = await signedInFetch(path);
      const body = await response.text();
      assert.equal(response.status, 200);
      assert.ok(
        body.includes(`<title>${expectedTitle}</title>`),
        `expected <title>${expectedTitle}</title> on ${path}`,
      );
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
