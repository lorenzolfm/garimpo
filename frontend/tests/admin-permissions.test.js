import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { Server, ServerCredentials } from "@grpc/grpc-js";
import { createServer } from "vite";

/** @type {import("@grpc/grpc-js").Server} */
let adminService;
/** @type {Buffer[]} */
const grantRequests = [];
/** @type {typeof import("../src/lib/proto/garimpo/admin/v1/admin")} */
let adminProto;
/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("../src/lib/permissions")} */
let permissions;
/** @type {typeof import("../src/lib/server/grpc")} */
let grpc;
/** @type {typeof import("../src/lib/server/auth")} */
let auth;
/** @type {typeof import("../src/hooks.server")} */
let hooks;
/** @type {typeof import("../src/routes/admin/permissions/grant/+server")} */
let grantRoute;
/** @type {typeof import("../src/routes/admin/permissions/revoke/+server")} */
let revokeRoute;
/** @type {typeof import("../src/lib/server/admin-permissions")} */
let adminPermissionsServer;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let permissionsPage;
/** @type {import("svelte").Component<any>} */
let stepUpModal;
/** @type {import("svelte").Component<any>} */
let stepUpMethodToggle;
/** @type {typeof import("../src/lib/focus-trap")} */
let focusTrap;
/** @type {typeof import("../src/lib/step-up")} */
let stepUp;

const SELF_ID = "0195a100-0000-7000-8000-000000000001";
const OTHER_ID = "0195c4e2-7b1a-7d3e-9f20-4c8b1a92e601";

/** @param {number} byteCount */
function b64url(byteCount) {
  return Buffer.alloc(byteCount, 0xab).toString("base64url");
}

function makeCookies() {
  return {
    get: () => undefined,
    getAll: () => [],
    set: () => {},
    delete: () => {},
    serialize: () => "",
  };
}

before(async () => {
  adminService = new Server();
  adminService.addService(
    {
      grantPermission: {
        path: "/garimpo.admin.v1.AdminService/GrantPermission",
        requestStream: false,
        responseStream: false,
        requestSerialize: (/** @type {Buffer} */ value) => value,
        requestDeserialize: (/** @type {Buffer} */ bytes) => bytes,
        responseSerialize: (/** @type {Buffer} */ value) => value,
        responseDeserialize: (/** @type {Buffer} */ bytes) => bytes,
      },
    },
    {
      grantPermission: (
        /** @type {import("@grpc/grpc-js").ServerUnaryCall<Buffer, Buffer>} */ call,
        /** @type {import("@grpc/grpc-js").sendUnaryData<Buffer>} */ callback,
      ) => {
        grantRequests.push(call.request);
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
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  permissions = /** @type {typeof permissions} */ (
    await vite.ssrLoadModule("/src/lib/permissions.ts")
  );
  grpc = /** @type {typeof grpc} */ (await vite.ssrLoadModule("/src/lib/server/grpc.ts"));
  auth = /** @type {typeof auth} */ (await vite.ssrLoadModule("/src/lib/server/auth.ts"));
  hooks = /** @type {typeof hooks} */ (await vite.ssrLoadModule("/src/hooks.server.ts"));
  grantRoute = /** @type {typeof grantRoute} */ (
    await vite.ssrLoadModule("/src/routes/admin/permissions/grant/+server.ts")
  );
  revokeRoute = /** @type {typeof revokeRoute} */ (
    await vite.ssrLoadModule("/src/routes/admin/permissions/revoke/+server.ts")
  );
  adminPermissionsServer = /** @type {typeof adminPermissionsServer} */ (
    await vite.ssrLoadModule("/src/lib/server/admin-permissions.ts")
  );
  permissionsPage = (await vite.ssrLoadModule("/src/routes/admin/permissions/+page.svelte"))
    .default;
  stepUpModal = (await vite.ssrLoadModule("/src/lib/components/StepUpModal.svelte")).default;
  stepUpMethodToggle = (await vite.ssrLoadModule("/src/lib/components/StepUpMethodToggle.svelte"))
    .default;
  adminProto = /** @type {typeof adminProto} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/admin/v1/admin.ts")
  );
  focusTrap = /** @type {typeof focusTrap} */ (await vite.ssrLoadModule("/src/lib/focus-trap.ts"));
  stepUp = /** @type {typeof stepUp} */ (await vite.ssrLoadModule("/src/lib/step-up.ts"));
});

after(async () => {
  await vite.close();
  adminService.forceShutdown();
});

describe("permissioned RPC catalog", () => {
  it("exports all five permissioned AdminService RPC methods from auth.ts", () => {
    assert.deepEqual(auth.PERMISSIONED_ADMIN_METHODS, [
      "/garimpo.admin.v1.AdminService/GrantPermission",
      "/garimpo.admin.v1.AdminService/RevokePermission",
      "/garimpo.admin.v1.AdminService/ListPermissions",
      "/garimpo.admin.v1.AdminService/SetCronEnabled",
      "/garimpo.admin.v1.AdminService/ListCrons",
    ]);
    assert.equal(auth.GRANT_PERMISSION_METHOD, "/garimpo.admin.v1.AdminService/GrantPermission");
    assert.equal(auth.REVOKE_PERMISSION_METHOD, "/garimpo.admin.v1.AdminService/RevokePermission");
    assert.equal(typeof auth.grantPermission, "function");
    assert.equal(typeof auth.revokePermission, "function");
  });
});

describe("parseStepUpProof", () => {
  it("parses password proof with optional TOTP or recovery second factor", () => {
    const none = auth.parseStepUpProof({
      kind: "password",
      password: "correct-horse-battery-staple",
      secondFactorKind: "none",
    });
    assert.equal(none.ok, true);
    assert.equal(none.proof.by.oneofKind, "password");

    const totp = auth.parseStepUpProof({
      kind: "password",
      password: "correct-horse-battery-staple",
      secondFactorKind: "totp",
      secondFactorCode: "123456",
    });
    assert.equal(totp.ok, true);
    assert.equal(totp.proof.by.oneofKind, "password");
  });

  it("parses passkey assertion proof", () => {
    const parsed = auth.parseStepUpProof({
      kind: "passkey",
      assertion: {
        challenge: b64url(32),
        credentialId: b64url(16),
        clientDataJson: b64url(64),
        authenticatorData: b64url(37),
        signature: b64url(64),
      },
    });
    assert.equal(parsed.ok, true);
    assert.equal(parsed.proof.by.oneofKind, "passkey");
  });

  it("rejects missing, oversized, or invalid step-up payloads", () => {
    assert.equal(auth.parseStepUpProof(null).ok, false);
    assert.equal(auth.parseStepUpProof({ kind: "password", password: "" }).ok, false);
    assert.equal(
      auth.parseStepUpProof({
        kind: "password",
        password: "a".repeat(auth.MAX_PASSWORD_BYTES + 1),
      }).ok,
      false,
    );
    assert.equal(auth.parseStepUpProof({ kind: "unknown" }).ok, false);
  });
});

describe("parseAdminPublicId and isValidAdminPublicId", () => {
  it("accepts RFC 4122 UUIDv7 and normalizes to lowercase", () => {
    assert.equal(permissions.parseAdminPublicId(`  ${OTHER_ID.toUpperCase()}  `), OTHER_ID);
    assert.equal(permissions.isValidAdminPublicId(OTHER_ID), true);
    assert.equal(permissions.isValidAdminPublicId(` ${OTHER_ID} `), false);
  });

  it("rejects non-v7 UUIDs and invalid strings", () => {
    const uuidv4 = "550e8400-e29b-41d4-a716-446655440000";
    const nilUuid = "00000000-0000-0000-0000-000000000000";
    const badVariant = "0195c4e2-7b1a-7d3e-0f20-4c8b1a92e601";
    assert.equal(permissions.parseAdminPublicId(uuidv4), null);
    assert.equal(permissions.parseAdminPublicId(nilUuid), null);
    assert.equal(permissions.parseAdminPublicId(badVariant), null);
    assert.equal(permissions.isValidAdminPublicId(uuidv4), false);
  });
});

describe("validatePermissionExpiry", () => {
  const now = Date.parse("2026-12-14T10:00:00.000Z");

  it("accepts never and valid future timestamps up to 8760 hours", () => {
    assert.deepEqual(permissions.validatePermissionExpiry({ kind: "never" }, now), {
      ok: true,
      value: { kind: "never" },
    });

    const sevenDays = new Date(now + 7 * 24 * 60 * 60 * 1_000).toISOString();
    const res = permissions.validatePermissionExpiry(
      { kind: "expires_at", expiresAt: sevenDays },
      now,
    );
    assert.equal(res.ok, true);

    const exactMax = new Date(now + 8760 * 60 * 60 * 1_000).toISOString();
    const maxRes = permissions.validatePermissionExpiry(
      { kind: "expires_at", expiresAt: exactMax },
      now,
    );
    assert.equal(maxRes.ok, true);
  });

  it("rejects past, too-soon, over-max, and invalid timestamps", () => {
    const past = new Date(now - 1_000).toISOString();
    assert.equal(
      permissions.validatePermissionExpiry({ kind: "expires_at", expiresAt: past }, now).ok,
      false,
    );

    const tooSoon = new Date(now + 500).toISOString();
    assert.equal(
      permissions.validatePermissionExpiry({ kind: "expires_at", expiresAt: tooSoon }, now).ok,
      false,
    );

    const overMax = new Date(now + 8760 * 60 * 60 * 1_000 + 1_000).toISOString();
    assert.equal(
      permissions.validatePermissionExpiry({ kind: "expires_at", expiresAt: overMax }, now).ok,
      false,
    );

    assert.equal(
      permissions.validatePermissionExpiry({ kind: "expires_at", expiresAt: "not-a-date" }, now).ok,
      false,
    );

    assert.equal(
      permissions.validatePermissionExpiry({ kind: "expires_at", expiresAt: "Jan 1 2027" }, now).ok,
      false,
    );

    assert.equal(
      permissions.validatePermissionExpiry(
        { kind: "expires_at", expiresAt: "2027-02-31T00:00:00.000Z" },
        now,
      ).ok,
      false,
    );

    assert.throws(
      () => permissions.validatePermissionExpiry({ kind: "never" }, Number.NaN),
      RangeError,
    );
  });
});

describe("permission page errors", () => {
  it("preserves missing-grant and forced password change decisions", async (t) => {
    const { load } = await vite.ssrLoadModule("/src/routes/admin/permissions/+page.server.ts");
    const client = grpc.admin();
    let details = permissions.ADMIN_ERROR_FORBIDDEN;
    /** @param {unknown[]} args */
    function denied(...args) {
      const reply = args.at(-1);
      assert.ok(typeof reply === "function");
      reply({ code: grpc.GrpcStatus.PERMISSION_DENIED, details });
    }
    t.mock.method(client, "listPermissions", denied);
    t.mock.method(client, "listPasskeys", denied);
    const visit = () =>
      load({
        locals: {
          session: {
            status: "authenticated",
            token: "token",
            publicId: SELF_ID,
            totpEnabled: true,
          },
        },
        url: new URL("https://garimpo.local/admin/permissions"),
      });
    const result = await visit();
    assert.equal(result.permissions.status, "forbidden");
    assert.equal(result.permissions.requiredPermission, permissions.LIST_PERMISSIONS_METHOD);
    assert.equal(result.passkeyEnrollment, "unknown");
    assert.equal(result.totpEnabled, true);
    details = auth.MUST_CHANGE_PASSWORD_MESSAGE;
    await assert.rejects(visit(), { status: 303, location: "/admin/password" });
  });

  it("rejects invalid session tokens in checkPasskeyEnrollment instead of degrading", async () => {
    await assert.rejects(auth.checkPasskeyEnrollment(""), /Invariant violation/);
    await assert.rejects(auth.checkPasskeyEnrollment("bad token!"), /Invariant violation/);
  });
});

describe("formatPermissionActionError", () => {
  it("maps missing RBAC grant PERMISSION_DENIED to missing-grant copy", () => {
    const denied = permissions.formatPermissionActionError(
      "grant",
      grpc.describeGrpcError({
        code: grpc.GrpcStatus.PERMISSION_DENIED,
        details: permissions.ADMIN_ERROR_FORBIDDEN,
      }),
    );
    assert.equal(denied.requiredPermission, auth.GRANT_PERMISSION_METHOD);
    assert.match(denied.message, /do not have permission/i);

    const revokeDenied = permissions.formatPermissionActionError(
      "revoke",
      grpc.describeGrpcError({
        code: grpc.GrpcStatus.PERMISSION_DENIED,
        details: permissions.ADMIN_ERROR_FORBIDDEN,
      }),
    );
    assert.equal(revokeDenied.requiredPermission, auth.REVOKE_PERMISSION_METHOD);
    assert.match(revokeDenied.message, /do not have permission/i);
  });

  it("preserves step-up PERMISSION_DENIED errors without claiming missing RBAC grant", () => {
    const wrongCreds = permissions.formatPermissionActionError(
      "grant",
      grpc.describeGrpcError({
        code: grpc.GrpcStatus.PERMISSION_DENIED,
        details: "the password or the second factor is wrong",
      }),
    );
    assert.equal(wrongCreds.requiredPermission, undefined);
    assert.equal(wrongCreds.message, "The password or the second factor is wrong.");

    const lockedOut = permissions.formatPermissionActionError(
      "revoke",
      grpc.describeGrpcError({
        code: grpc.GrpcStatus.PERMISSION_DENIED,
        details: "the admin is locked out after failed sign-ins: try again later",
      }),
    );
    assert.equal(lockedOut.requiredPermission, undefined);
    assert.match(lockedOut.message, /locked out/);

    const wrongPasskey = permissions.formatPermissionActionError(
      "grant",
      grpc.describeGrpcError({
        code: grpc.GrpcStatus.PERMISSION_DENIED,
        details: "passkey: the assertion isn't of a live passkey of the admin",
      }),
    );
    assert.equal(wrongPasskey.requiredPermission, undefined);
    assert.match(wrongPasskey.message, /passkey/);
  });

  it("uses the sanitized fallback for unexpected failures", () => {
    const info = grpc.describeGrpcError(new Error("internal database details"));
    const result = permissions.formatPermissionActionError("grant", info);
    assert.equal(result.message, "An unexpected error occurred. Please try again.");
    assert.equal(result.requiredPermission, undefined);
  });

  it("maps backend RBAC error codes to plain-language recovery copy", () => {
    const noAdmin = permissions.formatPermissionActionError(
      "grant",
      grpc.describeGrpcError({
        code: grpc.GrpcStatus.NOT_FOUND,
        details: permissions.ADMIN_ERROR_NO_ACTIVE_ADMIN,
      }),
    );
    assert.match(noAdmin.message, /No active admin/);

    const already = permissions.formatPermissionActionError(
      "grant",
      grpc.describeGrpcError({
        code: grpc.GrpcStatus.ALREADY_EXISTS,
        details: permissions.ADMIN_ERROR_ALREADY_GRANTED,
      }),
    );
    assert.match(already.message, /already holds an active grant/);

    const noLive = permissions.formatPermissionActionError(
      "revoke",
      grpc.describeGrpcError({
        code: grpc.GrpcStatus.NOT_FOUND,
        details: permissions.ADMIN_ERROR_NO_LIVE_GRANT,
      }),
    );
    assert.match(noLive.message, /does not hold an active grant/);
  });
});

describe("hooks.server.ts protection for permission API routes", () => {
  for (const routeId of ["/admin/permissions/grant", "/admin/permissions/revoke"]) {
    it(`rejects cross-site POST to ${routeId} with 403 and cache-control: no-store`, async () => {
      const request = new Request(`https://garimpo.local${routeId}`, {
        method: "POST",
        headers: { origin: "https://evil.example" },
      });
      const response = await hooks.handle({
        event: /** @type {any} */ ({
          route: { id: routeId },
          request,
          url: new URL(request.url),
          cookies: makeCookies(),
          locals: { session: null },
        }),
        resolve: async () => new Response("ok"),
      });
      assert.equal(response.status, 403);
      assert.equal(response.headers.get("cache-control"), "no-store");
    });

    it(`rejects unauthenticated POST to ${routeId} with 401 and no-store`, async () => {
      const request = new Request(`https://garimpo.local${routeId}`, {
        method: "POST",
        headers: { origin: "https://garimpo.local" },
      });
      const response = await hooks.handle({
        event: /** @type {any} */ ({
          route: { id: routeId },
          request,
          url: new URL(request.url),
          cookies: makeCookies(),
          locals: { session: null },
        }),
        resolve: async () => new Response("ok"),
      });
      assert.equal(response.status, 401);
      assert.equal(response.headers.get("cache-control"), "no-store");
    });
  }
});

describe("grant and revoke endpoint validation", () => {
  const authedLocals = {
    session: {
      status: "authenticated",
      publicId: SELF_ID,
      token: "valid-token",
    },
  };

  it("sends a self-grant to the admin service like any other grant", async () => {
    const request = new Request("https://garimpo.local/admin/permissions/grant", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        publicId: SELF_ID,
        method: auth.SET_CRON_ENABLED_METHOD,
        expiry: { kind: "never" },
        stepUp: { kind: "password", password: "secret-password-123" },
      }),
    });
    const response = await grantRoute.POST(/** @type {any} */ ({ request, locals: authedLocals }));
    assert.equal(response.status, 200);
    assert.deepEqual(await response.json(), { ok: true });
    assert.equal(grantRequests.length, 1);
    const granted = adminProto.GrantPermissionRequest.fromBinary(grantRequests[0]);
    assert.equal(granted.publicId, SELF_ID);
    assert.equal(granted.method, auth.SET_CRON_ENABLED_METHOD);
    assert.equal(granted.expiry.oneofKind, "never");
    assert.equal(granted.proof?.by.oneofKind, "password");
  });

  it("rejects out-of-range expiry on POST /admin/permissions/grant with 400", async () => {
    const request = new Request("https://garimpo.local/admin/permissions/grant", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        publicId: OTHER_ID,
        method: auth.SET_CRON_ENABLED_METHOD,
        expiry: { kind: "expires_at", expiresAt: "2020-01-01T00:00:00.000Z" },
        stepUp: { kind: "password", password: "secret-password-123" },
      }),
    });
    const response = await grantRoute.POST(/** @type {any} */ ({ request, locals: authedLocals }));
    assert.equal(response.status, 400);
  });

  it("rejects unknown RPC method on POST /admin/permissions/revoke with 400", async () => {
    const request = new Request("https://garimpo.local/admin/permissions/revoke", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        publicId: OTHER_ID,
        method: "/garimpo.admin.v1.AdminService/WhoAmI",
        stepUp: { kind: "password", password: "secret-password-123" },
      }),
    });
    const response = await revokeRoute.POST(/** @type {any} */ ({ request, locals: authedLocals }));
    assert.equal(response.status, 400);
  });

  it("rejects non-UUIDv7 publicId on grant and revoke with 400", async () => {
    const uuidv4 = "550e8400-e29b-41d4-a716-446655440000";
    const grantReq = new Request("https://garimpo.local/admin/permissions/grant", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        publicId: uuidv4,
        method: auth.SET_CRON_ENABLED_METHOD,
        expiry: { kind: "never" },
        stepUp: { kind: "password", password: "secret-password-123" },
      }),
    });
    const grantRes = await grantRoute.POST(
      /** @type {any} */ ({ request: grantReq, locals: authedLocals }),
    );
    assert.equal(grantRes.status, 400);

    const revokeReq = new Request("https://garimpo.local/admin/permissions/revoke", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        publicId: uuidv4,
        method: auth.SET_CRON_ENABLED_METHOD,
        stepUp: { kind: "password", password: "secret-password-123" },
      }),
    });
    const revokeRes = await revokeRoute.POST(
      /** @type {any} */ ({ request: revokeReq, locals: authedLocals }),
    );
    assert.equal(revokeRes.status, 400);
  });

  it("returns 403 when session requires password change on grant and revoke", async () => {
    const mustChangeLocals = {
      session: {
        status: "must_change_password",
        token: "valid-token",
      },
    };
    const grantReq = new Request("https://garimpo.local/admin/permissions/grant", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({}),
    });
    const grantRes = await grantRoute.POST(
      /** @type {any} */ ({ request: grantReq, locals: mustChangeLocals }),
    );
    assert.equal(grantRes.status, 403);

    const revokeReq = new Request("https://garimpo.local/admin/permissions/revoke", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({}),
    });
    const revokeRes = await revokeRoute.POST(
      /** @type {any} */ ({ request: revokeReq, locals: mustChangeLocals }),
    );
    assert.equal(revokeRes.status, 403);
  });

  it("returns 401 without a session and 400 on malformed or non-object payloads", async () => {
    for (const handler of [grantRoute.POST, revokeRoute.POST]) {
      const unauthed = await handler(
        /** @type {any} */ ({
          request: new Request("https://garimpo.local/admin/permissions", { method: "POST" }),
          locals: { session: null },
        }),
      );
      assert.equal(unauthed.status, 401);
      assert.deepEqual(await unauthed.json(), { error: "Authentication required." });

      const badJson = await handler(
        /** @type {any} */ ({
          request: new Request("https://garimpo.local/admin/permissions", {
            method: "POST",
            body: "{not-json",
          }),
          locals: authedLocals,
        }),
      );
      assert.equal(badJson.status, 400);
      assert.deepEqual(await badJson.json(), { error: "Invalid request payload." });

      const arrayBody = await handler(
        /** @type {any} */ ({
          request: new Request("https://garimpo.local/admin/permissions", {
            method: "POST",
            body: JSON.stringify([]),
          }),
          locals: authedLocals,
        }),
      );
      assert.equal(arrayBody.status, 400);
      assert.deepEqual(await arrayBody.json(), { error: "Invalid request payload." });
    }
  });

  it("validates grant expiry before step-up proof", async () => {
    const request = new Request("https://garimpo.local/admin/permissions/grant", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        publicId: OTHER_ID,
        method: auth.SET_CRON_ENABLED_METHOD,
        expiry: { kind: "expires_at", expiresAt: "2020-01-01T00:00:00.000Z" },
        stepUp: null,
      }),
    });
    const response = await grantRoute.POST(/** @type {any} */ ({ request, locals: authedLocals }));
    assert.equal(response.status, 400);
    const body = await response.json();
    assert.match(body.error, /strictly in the future/);
  });

  it("formats gRPC errors identically across grant, revoke, and factory handlers", async (t) => {
    const client = grpc.admin();
    t.mock.method(client, "grantPermission", (/** @type {unknown[]} */ ...args) => {
      const reply = args.at(-1);
      assert.ok(typeof reply === "function");
      reply({
        code: grpc.GrpcStatus.PERMISSION_DENIED,
        details: permissions.ADMIN_ERROR_FORBIDDEN,
      });
    });
    t.mock.method(client, "revokePermission", (/** @type {unknown[]} */ ...args) => {
      const reply = args.at(-1);
      assert.ok(typeof reply === "function");
      reply({
        code: grpc.GrpcStatus.NOT_FOUND,
        details: permissions.ADMIN_ERROR_NO_LIVE_GRANT,
      });
    });

    const grantReq = new Request("https://garimpo.local/admin/permissions/grant", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        publicId: OTHER_ID,
        method: auth.SET_CRON_ENABLED_METHOD,
        expiry: { kind: "never" },
        stepUp: { kind: "password", password: "secret-password-123" },
      }),
    });
    const grantRes = await grantRoute.POST(
      /** @type {any} */ ({ request: grantReq, locals: authedLocals }),
    );
    assert.equal(grantRes.status, 403);
    assert.deepEqual(await grantRes.json(), {
      error: "You do not have permission to grant RPC access.",
      requiredPermission: auth.GRANT_PERMISSION_METHOD,
    });

    const revokeReq = new Request("https://garimpo.local/admin/permissions/revoke", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        publicId: OTHER_ID,
        method: auth.SET_CRON_ENABLED_METHOD,
        stepUp: { kind: "password", password: "secret-password-123" },
      }),
    });
    const revokeRes = await revokeRoute.POST(
      /** @type {any} */ ({ request: revokeReq, locals: authedLocals }),
    );
    assert.equal(revokeRes.status, 404);
    const revokeBody = await revokeRes.json();
    assert.match(revokeBody.error, /does not hold an active grant/);

    /** @type {any} */
    let captured = null;
    const customHandler = adminPermissionsServer.createPermissionMutationHandler({
      action: "revoke",
      validatePayload: () => ({ ok: true, value: null }),
      execute: async (context) => {
        captured = context;
      },
    });
    const okRes = await customHandler({
      request: new Request("https://garimpo.local/admin/permissions/revoke", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          publicId: OTHER_ID.toUpperCase(),
          method: auth.LIST_CRONS_METHOD,
          stepUp: { kind: "password", password: "secret-password-123" },
        }),
      }),
      locals: /** @type {any} */ (authedLocals),
    });
    assert.equal(okRes.status, 200);
    assert.deepEqual(await okRes.json(), { ok: true });
    assert.equal(captured.token, "valid-token");
    assert.equal(captured.publicId, OTHER_ID);
    assert.equal(captured.method, auth.LIST_CRONS_METHOD);
    assert.equal(captured.proof.by.oneofKind, "password");
  });
});

describe("/admin/permissions page SSR", () => {
  it("renders another admin's grants with Revoke buttons for active rows only", () => {
    const { body } = render(permissionsPage, {
      props: {
        data: {
          pageTitle: "Admin Permissions",
          selfPublicId: SELF_ID,
          totpEnabled: true,
          targetPublicId: OTHER_ID,
          targetValid: true,
          isSelf: false,
          passkeyEnrollment: "registered",
          permissions: {
            status: "ok",
            truncated: false,
            items: [
              {
                method: "/garimpo.admin.v1.AdminService/ListCrons",
                grantedAt: "2026-12-10T14:22:00.000Z",
                granter: { kind: "admin", by: SELF_ID, expiresAt: null },
                status: { kind: "active" },
              },
              {
                method: "/garimpo.admin.v1.AdminService/GrantPermission",
                grantedAt: "2026-10-14T16:40:00.000Z",
                granter: { kind: "admin", by: SELF_ID, expiresAt: null },
                status: {
                  kind: "revoked",
                  at: "2026-11-01T08:00:00.000Z",
                  by: SELF_ID,
                },
              },
            ],
          },
        },
      },
    });
    assert.match(body, /Viewing another admin/);
    assert.match(body, /View background crons/);
    assert.match(body, /Grant admin permissions/);
    assert.match(body, /ListCrons/);
    assert.match(body, />Revoke</);
    const revokeButton = body.match(
      /<button[^>]*aria-label="Revoke View background crons for 0195c4e2…92e601"[^>]*>/,
    );
    assert.ok(revokeButton, "expected active Revoke button to render");
    assert.doesNotMatch(revokeButton[0], /\sdisabled(?:="")?[\s>]/);
    assert.match(body, /aria-label="Revoke View background crons for 0195c4e2…92e601"/);
    assert.match(
      body,
      /<caption[^>]*class="[^"]*\bsr-only\b[^"]*"[^>]*>\s*Granted Permissions\s*<\/caption>/,
    );
    assert.match(body, /<th[^>]*scope="col"[^>]*>\s*Permission\s*<\/th>/);
    assert.match(body, /<th[^>]*scope="col"[^>]*>\s*Action\s*<\/th>/);
    assert.match(body, /role="group"[^>]*aria-labelledby="grant-expiry-label"/);
    assert.match(body, /role="group"[^>]*aria-labelledby="grant-step-up-label"/);
    assert.match(
      body,
      new RegExp(
        '<option[^>]*value="/garimpo\\.admin\\.v1\\.AdminService/SetCronEnabled"[^>]*>' +
          "Toggle background crons</option>",
      ),
    );
    assert.match(body, /Revoked by/);
  });

  it("offers the grant form on one's own grants", () => {
    const { body } = render(permissionsPage, {
      props: {
        data: {
          pageTitle: "Admin Permissions",
          selfPublicId: SELF_ID,
          totpEnabled: false,
          targetPublicId: SELF_ID,
          targetValid: true,
          isSelf: true,
          passkeyEnrollment: "none",
          permissions: { status: "ok", truncated: false, items: [] },
        },
      },
    });
    assert.match(body, /Viewing your own grants/);
    assert.doesNotMatch(body, /grant permissions to themselves/);
    assert.match(body, /<button[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*Passkey\s*<\/button>/);
    const grantButton = body.match(
      /<button[^>]*>(?:<!---->|\s)*Verify with Password &amp; Grant(?:<!---->|\s)*<\/button>/,
    );
    assert.ok(grantButton, "expected grant button to render");
    assert.doesNotMatch(grantButton[0], /\sdisabled(?:="")?[\s>]/);
  });

  it("blocks grant on invalid target and not_found, but keeps grant enabled on forbidden", () => {
    const invalidTarget = render(permissionsPage, {
      props: {
        data: {
          pageTitle: "Admin Permissions",
          selfPublicId: SELF_ID,
          totpEnabled: false,
          targetPublicId: "not-a-uuid",
          targetValid: false,
          isSelf: false,
          passkeyEnrollment: "unknown",
          permissions: {
            status: "error",
            message: "Enter a valid admin public ID (UUIDv7).",
          },
        },
      },
    });
    assert.match(invalidTarget.body, /Invalid public ID/);
    assert.doesNotMatch(invalidTarget.body, /Viewing another admin/);
    assert.match(invalidTarget.body, /Enter a valid admin public ID \(UUIDv7\) above/);
    assert.match(invalidTarget.body, /<button[^>]*\sdisabled(?:="")?[\s>]/);

    const forbidden = render(permissionsPage, {
      props: {
        data: {
          pageTitle: "Admin Permissions",
          selfPublicId: SELF_ID,
          totpEnabled: false,
          targetPublicId: OTHER_ID,
          targetValid: true,
          isSelf: false,
          passkeyEnrollment: "none",
          permissions: {
            status: "forbidden",
            requiredPermission: auth.LIST_PERMISSIONS_METHOD,
            message: permissions.ADMIN_ERROR_FORBIDDEN,
          },
        },
      },
    });
    assert.match(forbidden.body, /Permission required to list grants/);
    assert.match(forbidden.body, /\/garimpo\.admin\.v1\.AdminService\/ListPermissions/);
    assert.match(
      forbidden.body,
      /<button[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*Passkey\s*<\/button>/,
    );
    const grantButton = forbidden.body.match(
      /<button[^>]*>(?:<!---->|\s)*Verify with Password[^<]*&amp; Grant(?:<!---->|\s)*<\/button>/,
    );
    assert.ok(grantButton, "expected grant button to render");
    assert.doesNotMatch(grantButton[0], /\sdisabled(?:="")?[\s>]/);

    const notFound = render(permissionsPage, {
      props: {
        data: {
          pageTitle: "Admin Permissions",
          selfPublicId: SELF_ID,
          totpEnabled: false,
          targetPublicId: OTHER_ID,
          targetValid: true,
          isSelf: false,
          passkeyEnrollment: "none",
          permissions: {
            status: "not_found",
            message: "No admin account was found with that public ID.",
          },
        },
      },
    });
    assert.match(notFound.body, /Admin not found/);
    assert.match(notFound.body, /No admin account matches this public ID/);
    assert.match(notFound.body, /<button[^>]*\sdisabled(?:="")?[\s>]/);
  });

  it("disables unavailable methods upfront and adapts helper copy and CTA for TOTP", () => {
    const withTotp = render(permissionsPage, {
      props: {
        data: {
          pageTitle: "Admin Permissions",
          selfPublicId: SELF_ID,
          totpEnabled: true,
          targetPublicId: OTHER_ID,
          targetValid: true,
          isSelf: false,
          passkeyEnrollment: "none",
          permissions: { status: "ok", truncated: false, items: [] },
        },
      },
    });
    assert.match(withTotp.body, /<button[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*Passkey\s*<\/button>/);
    assert.match(withTotp.body, /Password \+ 2FA/);
    assert.match(withTotp.body, /No passkeys registered\. Add one under/);
    assert.match(withTotp.body, /href="\/admin\/passkeys"/);
    assert.match(withTotp.body, /Enter your current password and TOTP or recovery code\./);
    assert.match(withTotp.body, /Verify with Password \+ 2FA &amp; Grant/);

    const withoutTotp = render(permissionsPage, {
      props: {
        data: {
          pageTitle: "Admin Permissions",
          selfPublicId: SELF_ID,
          totpEnabled: false,
          targetPublicId: OTHER_ID,
          targetValid: true,
          isSelf: false,
          passkeyEnrollment: "none",
          permissions: { status: "ok", truncated: false, items: [] },
        },
      },
    });
    assert.match(
      withoutTotp.body,
      /<button[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*Passkey\s*<\/button>/,
    );
    assert.doesNotMatch(withoutTotp.body, /Password \+ 2FA/);
    assert.match(withoutTotp.body, /Enter your current password to verify\./);
    assert.match(withoutTotp.body, /Verify with Password &amp; Grant/);

    const unknownPasskeys = render(permissionsPage, {
      props: {
        data: {
          pageTitle: "Admin Permissions",
          selfPublicId: SELF_ID,
          totpEnabled: true,
          targetPublicId: OTHER_ID,
          targetValid: true,
          isSelf: false,
          passkeyEnrollment: "unknown",
          permissions: { status: "ok", truncated: false, items: [] },
        },
      },
    });
    assert.match(
      unknownPasskeys.body,
      /<button[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*Passkey\s*<\/button>/,
    );
    assert.match(
      unknownPasskeys.body,
      /Passkey status unavailable\. Verify with Password \+ 2FA\./,
    );
    assert.doesNotMatch(unknownPasskeys.body, /No passkeys registered/);

    const passkeyOnlyNoTotp = render(permissionsPage, {
      props: {
        data: {
          pageTitle: "Admin Permissions",
          selfPublicId: SELF_ID,
          totpEnabled: false,
          targetPublicId: OTHER_ID,
          targetValid: true,
          isSelf: false,
          passkeyEnrollment: "registered",
          permissions: {
            status: "ok",
            truncated: false,
            items: [
              {
                method: "/garimpo.admin.v1.AdminService/ListCrons",
                grantedAt: "2026-12-10T14:22:00.000Z",
                granter: { kind: "admin", by: SELF_ID, expiresAt: null },
                status: { kind: "active" },
              },
            ],
          },
        },
      },
    });
    assert.match(
      passkeyOnlyNoTotp.body,
      /<button[^>]*aria-pressed="false"[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*Passkey\s*<\/button>/,
    );
    assert.match(
      passkeyOnlyNoTotp.body,
      /<button[^>]*aria-pressed="false"[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*Password\s*<\/button>/,
    );
    assert.match(
      passkeyOnlyNoTotp.body,
      /Password verification requires TOTP while passkeys are registered/,
    );
    assert.match(passkeyOnlyNoTotp.body, /href="\/admin\/totp"/);
    assert.match(passkeyOnlyNoTotp.body, /Checking browser passkey support\.\.\./);
    const passkeyOnlyGrant = passkeyOnlyNoTotp.body.match(
      /<button[^>]*>(?:<!---->|\s)*Verify with Passkey &amp; Grant(?:<!---->|\s)*<\/button>/,
    );
    assert.ok(passkeyOnlyGrant, "expected passkey-only grant button to render");
    assert.match(passkeyOnlyGrant[0], /\sdisabled(?:="")?[\s>]/);
    const passkeyOnlyRevoke = passkeyOnlyNoTotp.body.match(
      /<button[^>]*aria-label="Revoke View background crons for 0195c4e2…92e601"[^>]*>/,
    );
    assert.ok(passkeyOnlyRevoke, "expected passkey-only revoke button to render");
    assert.match(passkeyOnlyRevoke[0], /\sdisabled(?:="")?[\s>]/);
  });
});

describe("step-up method availability", () => {
  it("resolves all 18 support, enrollment, and TOTP states to backend-legal methods", () => {
    const { canTriggerStepUp, isMethodEnabled, resolveStepUp, stepUpOptions } = stepUp;
    /**
     * @type {[
     *   import("../src/lib/step-up").WebAuthnSupport,
     *   import("../src/lib/step-up").PasskeyEnrollment,
     *   boolean,
     *   "ready" | "checking" | "blocked",
     *   boolean,
     *   boolean,
     *   import("../src/lib/step-up").StepUpNotice,
     * ][]}
     */
    const cases = [
      ["supported", "registered", true, "ready", true, true, "none"],
      ["supported", "registered", false, "ready", true, false, "password_requires_totp"],
      ["supported", "none", true, "ready", false, true, "passkey_not_registered"],
      ["supported", "none", false, "ready", false, true, "passkey_not_registered"],
      ["supported", "unknown", true, "ready", false, true, "passkey_unknown"],
      ["supported", "unknown", false, "ready", false, true, "passkey_unknown"],
      ["checking", "registered", true, "ready", false, true, "none"],
      ["checking", "registered", false, "checking", false, false, "password_requires_totp"],
      ["checking", "none", true, "ready", false, true, "passkey_not_registered"],
      ["checking", "none", false, "ready", false, true, "passkey_not_registered"],
      ["checking", "unknown", true, "ready", false, true, "passkey_unknown"],
      ["checking", "unknown", false, "ready", false, true, "passkey_unknown"],
      ["unsupported", "registered", true, "ready", false, true, "passkey_unsupported"],
      [
        "unsupported",
        "registered",
        false,
        "blocked",
        false,
        false,
        "browser_unsupported_and_password_requires_totp",
      ],
      ["unsupported", "none", true, "ready", false, true, "passkey_unsupported"],
      ["unsupported", "none", false, "ready", false, true, "passkey_unsupported"],
      ["unsupported", "unknown", true, "ready", false, true, "passkey_unsupported"],
      ["unsupported", "unknown", false, "ready", false, true, "passkey_unsupported"],
    ];

    for (const [
      support,
      enrollment,
      totpEnabled,
      expectedKind,
      expectedPasskey,
      expectedPassword,
      expectedNotice,
    ] of cases) {
      for (const preferred of /** @type {const} */ (["passkey", "password"])) {
        const res = resolveStepUp(support, enrollment, totpEnabled, preferred);
        const label = `${support}/${enrollment}/totp=${totpEnabled}/pref=${preferred}`;
        assert.equal(res.kind, expectedKind, label);
        assert.equal(res.passkeyEnabled, expectedPasskey, label);
        assert.equal(res.passwordEnabled, expectedPassword, label);
        assert.equal(res.notice, expectedNotice, label);
        assert.equal(canTriggerStepUp(res), expectedKind === "ready", label);
        assert.equal(isMethodEnabled(res, "passkey"), expectedPasskey, label);
        assert.equal(isMethodEnabled(res, "password"), expectedPassword, label);

        const options = stepUpOptions(res);
        assert.equal(options[0].disabled, !expectedPasskey, label);
        assert.equal(options[1].disabled, !expectedPassword, label);

        if (res.kind === "ready") {
          const expectedMethod =
            preferred === "passkey" && expectedPasskey
              ? "passkey"
              : preferred === "password" && expectedPassword
                ? "password"
                : expectedPasskey
                  ? "passkey"
                  : "password";
          assert.equal(res.method, expectedMethod, label);
          assert.ok(
            !(enrollment === "registered" && !totpEnabled && res.method === "password"),
            `forbidden password-only resolution for ${label}`,
          );
        }
      }
    }
  });

  it("throws invariant violations on invalid step-up inputs", () => {
    const { canTriggerStepUp, resolveStepUp } = stepUp;
    assert.throws(
      () => canTriggerStepUp(/** @type {any} */ ({ kind: "unknown" })),
      /Invariant violation/,
    );
    assert.throws(() => canTriggerStepUp(/** @type {any} */ (null)), /Invariant violation/);
    assert.throws(
      () =>
        canTriggerStepUp(
          /** @type {any} */ ({
            kind: "ready",
            method: "passkey",
            passkeyEnabled: false,
            passwordEnabled: false,
            totpEnabled: false,
            notice: "none",
          }),
        ),
      /ready StepUpResolution must enable at least one method/,
    );
    assert.throws(
      () =>
        canTriggerStepUp(
          /** @type {any} */ ({
            kind: "blocked",
            passkeyEnabled: true,
            passwordEnabled: false,
            totpEnabled: false,
            notice: "browser_unsupported_and_password_requires_totp",
          }),
        ),
      /non-ready StepUpResolution must disable passkey/,
    );
    assert.throws(
      () => resolveStepUp(/** @type {any} */ ("invalid"), "none", false, "passkey"),
      /Invariant violation/,
    );
    assert.throws(
      () => resolveStepUp("supported", /** @type {any} */ (null), false, "passkey"),
      /Invariant violation/,
    );
    assert.throws(
      () => resolveStepUp("supported", "none", /** @type {any} */ ("yes"), "passkey"),
      /Invariant violation/,
    );
    assert.throws(
      () => resolveStepUp("supported", "none", false, /** @type {any} */ ("sms")),
      /Invariant violation/,
    );
  });

  it("renders passkey-only and blocked toggle states without pressing disabled buttons", () => {
    const { resolveStepUp } = stepUp;
    const passkeyOnly = render(stepUpMethodToggle, {
      props: {
        id: "passkey-only",
        resolution: resolveStepUp("supported", "registered", false, "password"),
        onchange: () => {},
      },
    });
    assert.match(passkeyOnly.body, /<button[^>]*aria-pressed="true"[^>]*>\s*Passkey\s*<\/button>/);
    assert.doesNotMatch(
      passkeyOnly.body,
      /<button[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*Passkey\s*<\/button>/,
    );
    assert.match(
      passkeyOnly.body,
      /<button[^>]*aria-pressed="false"[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*Password\s*<\/button>/,
    );
    assert.match(passkeyOnly.body, /href="\/admin\/totp"/);

    const blocked = render(stepUpMethodToggle, {
      props: {
        id: "blocked",
        resolution: resolveStepUp("unsupported", "registered", false, "passkey"),
        onchange: () => {},
      },
    });
    assert.match(
      blocked.body,
      /<button[^>]*aria-pressed="false"[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*Passkey\s*<\/button>/,
    );
    assert.match(
      blocked.body,
      /<button[^>]*aria-pressed="false"[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*Password\s*<\/button>/,
    );
    assert.match(
      blocked.body,
      /WebAuthn passkeys are not supported in this browser, and password verification requires/,
    );
    assert.match(blocked.body, /href="\/admin\/totp"/);
  });
});

describe("StepUpModal SSR and focus trap", () => {
  it("shows the reviewed expiry with or without a preset label", () => {
    const timestamp = "2026-12-20T07:00:00.123Z";
    for (const value of ["7d", undefined]) {
      const { body } = render(stepUpModal, {
        props: {
          open: true,
          title: "Confirm Permission Grant",
          description: "Verify your identity to grant this permission.",
          summaryItems: [{ label: "Expiry", value, timestamp }],
          confirmLabel: "Grant permission",
          confirmTone: "primary",
          passkeyEnrollment: "registered",
          totpEnabled: false,
          initialMethod: "password",
          onConfirm: async () => {},
          onClose: () => {},
        },
      });
      assert.ok(body.includes(`datetime="${timestamp}" title="2026-12-20 07:00:00.123 UTC"`));
      const summary = body
        .match(/<dd[^>]*>(.*?)<\/dd>/s)?.[1]
        .replace(/<[^>]*>/g, "")
        .trim();
      assert.equal(summary, (value ? "7d · " : "") + "2026-12-20 07:00:00 UTC");
    }
  });

  it("renders semantic overlay, dialog ARIA attributes, and labeled toggle group", () => {
    const { body } = render(stepUpModal, {
      props: {
        open: true,
        title: "Confirm Permission Revocation",
        description: "Verify your identity to revoke this active permission immediately.",
        summaryItems: [
          { label: "Target Admin", value: OTHER_ID, mono: true },
          { label: "Permission", value: "Toggle background crons" },
        ],
        confirmLabel: "Revoke permission",
        confirmTone: "danger",
        passkeyEnrollment: "registered",
        totpEnabled: true,
        initialMethod: "password",
        onConfirm: async () => {},
        onClose: () => {},
      },
    });
    assert.match(body, /bg-surface-overlay/);
    assert.doesNotMatch(body, /bg-black\/75/);
    assert.match(body, /role="dialog"/);
    assert.match(body, /aria-modal="true"/);
    assert.match(body, /Toggle background crons/);
    assert.match(body, /role="group"[^>]*aria-labelledby="[^"]+-step-up-method-label"/);
    assert.match(body, /Step-Up Verification/);
    assert.match(body, /Current Password/);
    assert.match(body, /Second Factor/);
    assert.doesNotMatch(body, /Second Factor \(if enabled\)/);
  });

  it("handles all combinations of passkeyEnrollment and totpEnabled", () => {
    /** @param {string} label */
    const notRegisteredNote = (label) =>
      new RegExp(
        "No passkeys registered\\. Add one under\\s*" +
          '<a href="/admin/passkeys"[^>]*>\\s*Passkeys\\s*</a>\\s*' +
          `or verify with ${label}\\.`,
      );
    const baseProps = {
      open: true,
      title: "File GitHub issue",
      confirmLabel: "File issue",
      onConfirm: async () => {},
      onClose: () => {},
    };

    const noPasskeysWithTotp = render(stepUpModal, {
      props: { ...baseProps, passkeyEnrollment: "none", totpEnabled: true },
    });
    assert.match(
      noPasskeysWithTotp.body,
      /<button[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*Passkey\s*<\/button>/,
    );
    assert.match(noPasskeysWithTotp.body, /Password \+ 2FA/);
    assert.match(noPasskeysWithTotp.body, notRegisteredNote("Password \\+ 2FA"));
    assert.match(noPasskeysWithTotp.body, /Second Factor/);
    assert.doesNotMatch(noPasskeysWithTotp.body, /<option[^>]*value="none"/);
    assert.match(noPasskeysWithTotp.body, /<option[^>]*value="totp"[^>]*>TOTP code<\/option>/);
    assert.match(
      noPasskeysWithTotp.body,
      /<option[^>]*value="recovery"[^>]*>Recovery code<\/option>/,
    );
    assert.match(noPasskeysWithTotp.body, /6-Digit TOTP Code/);

    const noPasskeysNoTotp = render(stepUpModal, {
      props: { ...baseProps, passkeyEnrollment: "none", totpEnabled: false },
    });
    assert.match(
      noPasskeysNoTotp.body,
      /<button[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*Passkey\s*<\/button>/,
    );
    assert.doesNotMatch(noPasskeysNoTotp.body, /Password \+ 2FA/);
    assert.match(noPasskeysNoTotp.body, notRegisteredNote("Password"));
    assert.doesNotMatch(noPasskeysNoTotp.body, /Second Factor/);
    assert.doesNotMatch(noPasskeysNoTotp.body, /6-Digit TOTP Code/);

    const unknownPasskeysWithTotp = render(stepUpModal, {
      props: { ...baseProps, passkeyEnrollment: "unknown", totpEnabled: true },
    });
    assert.match(
      unknownPasskeysWithTotp.body,
      /<button[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*Passkey\s*<\/button>/,
    );
    assert.match(
      unknownPasskeysWithTotp.body,
      /Passkey status unavailable\. Verify with Password \+ 2FA\./,
    );
    assert.match(unknownPasskeysWithTotp.body, /6-Digit TOTP Code/);

    const unknownPasskeysNoTotp = render(stepUpModal, {
      props: { ...baseProps, passkeyEnrollment: "unknown", totpEnabled: false },
    });
    assert.match(unknownPasskeysNoTotp.body, /Passkey status unavailable\. Verify with Password\./);
    assert.doesNotMatch(unknownPasskeysNoTotp.body, /Second Factor/);

    const registeredWithTotp = render(stepUpModal, {
      props: { ...baseProps, passkeyEnrollment: "registered", totpEnabled: true },
    });
    assert.doesNotMatch(registeredWithTotp.body, /No passkeys registered/);
    assert.doesNotMatch(registeredWithTotp.body, /Passkey status unavailable/);
    assert.match(registeredWithTotp.body, /Password \+ 2FA/);
    assert.match(registeredWithTotp.body, /6-Digit TOTP Code/);

    const registeredNoTotp = render(stepUpModal, {
      props: { ...baseProps, passkeyEnrollment: "registered", totpEnabled: false },
    });
    assert.doesNotMatch(registeredNoTotp.body, /No passkeys registered/);
    assert.doesNotMatch(registeredNoTotp.body, /Password \+ 2FA/);
    assert.doesNotMatch(registeredNoTotp.body, /Current Password/);
    assert.doesNotMatch(registeredNoTotp.body, /Second Factor/);
    assert.match(
      registeredNoTotp.body,
      /<button[^>]*aria-pressed="false"[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*Passkey\s*<\/button>/,
    );
    assert.match(
      registeredNoTotp.body,
      /<button[^>]*aria-pressed="false"[^>]*\sdisabled(?:="")?[\s>][^>]*>\s*Password\s*<\/button>/,
    );
    assert.match(
      registeredNoTotp.body,
      /Password verification requires TOTP while passkeys are registered/,
    );
    assert.match(registeredNoTotp.body, /href="\/admin\/totp"/);
    assert.match(registeredNoTotp.body, /Checking browser passkey support\.\.\./);
    const fileIssueSubmit = registeredNoTotp.body.match(
      /<button[^>]*type="submit"[^>]*>(?:<!--[^>]*-->|\s)*File issue(?:<!--[^>]*-->|\s)*<\/button>/,
    );
    assert.ok(fileIssueSubmit, "expected File issue submit button to render");
    assert.match(fileIssueSubmit[0], /\sdisabled(?:="")?[\s>]/);
  });

  it("wraps Tab and Shift+Tab between first and last enabled focusable elements", () => {
    /**
     * @param {string} name
     * @param {{ disabled?: boolean; hidden?: boolean; ariaHidden?: string }} [opts]
     */
    function makeEl(name, opts = {}) {
      return {
        name,
        disabled: opts.disabled ?? false,
        hidden: opts.hidden ?? false,
        focused: 0,
        closest: () => null,
        /** @param {string} attr */
        getAttribute: (attr) => (attr === "aria-hidden" ? (opts.ariaHidden ?? null) : null),
        focus() {
          this.focused += 1;
        },
      };
    }

    const first = makeEl("close");
    const middle = makeEl("password");
    const disabledEl = makeEl("disabled", { disabled: true });
    const hiddenEl = makeEl("hidden", { hidden: true });
    const ariaHiddenEl = makeEl("aria-hidden", { ariaHidden: "true" });
    const last = makeEl("submit");
    const outside = makeEl("outside");
    const allInside = new Set([first, middle, disabledEl, hiddenEl, ariaHiddenEl, last]);

    const container = /** @type {any} */ ({
      focused: 0,
      querySelectorAll: () => [first, middle, disabledEl, hiddenEl, ariaHiddenEl, last],
      /** @param {any} el */
      contains: (el) => el === container || allInside.has(el),
      focus() {
        this.focused += 1;
      },
    });

    assert.deepEqual(
      focusTrap.getFocusableElements(container).map((el) => /** @type {any} */ (el).name),
      ["close", "password", "submit"],
    );

    let prevented = false;
    /** @param {boolean} shiftKey */
    const makeTab = (shiftKey) => ({
      key: "Tab",
      shiftKey,
      preventDefault() {
        prevented = true;
      },
    });

    prevented = false;
    assert.equal(
      focusTrap.trapDialogTabKey(makeTab(false), container, /** @type {any} */ (last)),
      true,
    );
    assert.equal(prevented, true);
    assert.equal(first.focused, 1);

    prevented = false;
    assert.equal(
      focusTrap.trapDialogTabKey(makeTab(true), container, /** @type {any} */ (first)),
      true,
    );
    assert.equal(prevented, true);
    assert.equal(last.focused, 1);

    prevented = false;
    assert.equal(focusTrap.trapDialogTabKey(makeTab(true), container, container), true);
    assert.equal(prevented, true);
    assert.equal(last.focused, 2);

    prevented = false;
    assert.equal(
      focusTrap.trapDialogTabKey(makeTab(false), container, /** @type {any} */ (outside)),
      true,
    );
    assert.equal(prevented, true);
    assert.equal(first.focused, 2);

    prevented = false;
    assert.equal(
      focusTrap.trapDialogTabKey(makeTab(false), container, /** @type {any} */ (middle)),
      false,
    );
    assert.equal(prevented, false);

    const emptyContainer = /** @type {any} */ ({
      focused: 0,
      querySelectorAll: () => [disabledEl],
      contains: () => true,
      focus() {
        this.focused += 1;
      },
    });
    prevented = false;
    assert.equal(focusTrap.trapDialogTabKey(makeTab(false), emptyContainer, emptyContainer), true);
    assert.equal(prevented, true);
    assert.equal(emptyContainer.focused, 1);
  });
});
