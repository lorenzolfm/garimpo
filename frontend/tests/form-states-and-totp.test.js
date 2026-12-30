import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, describe, it } from "node:test";
import { Server, ServerCredentials } from "@grpc/grpc-js";
import { createServer } from "vite";

const SESSION_OFF = "session-totp-off";
const SESSION_ON = "session-totp-on";
const PUBLIC_ID = "admin-test";

/** WhoAmIResponse { string public_id = 1; bool totp_enabled = 2; } */
function encodeWhoAmIResponse(/** @type {string} */ publicId, /** @type {boolean} */ totpEnabled) {
  const bytes = Buffer.from(publicId, "utf8");
  assert.ok(bytes.length < 128);
  const parts = [Buffer.from([0x0a, bytes.length]), bytes];
  if (totpEnabled) {
    parts.push(Buffer.from([0x10, 0x01]));
  }
  return Buffer.concat(parts);
}

/** @type {import("@grpc/grpc-js").Server} */
let adminService;
/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {import("node:http").Server} */
let http;
/** @type {string} */
let origin;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let projectsPage;
/** @type {import("svelte").Component<any>} */
let totpPage;
/** @type {import("svelte").Component<any>} */
let passwordPage;
/** @type {import("svelte").Component<any>} */
let passkeysPage;
/** @type {import("svelte").Component<any>} */
let loginPage;
/** @type {typeof import("../src/lib/qr").encodeQrSvg} */
let encodeQrSvg;
/** @type {typeof import("../src/lib/auth-ui").canDismissPasskeyRemove} */
let canDismissPasskeyRemove;
/** @type {typeof import("../src/lib/auth-ui").resolveLoginError} */
let resolveLoginError;
/** @type {typeof import("../src/lib/auth-ui").resolveLoginPasskeyCard} */
let resolveLoginPasskeyCard;
/** @type {typeof import("../src/lib/auth-ui").resolvePasskeyRemoveState} */
let resolvePasskeyRemoveState;
/** @type {typeof import("../src/lib/form-submit").createGuardedEnhance} */
let createGuardedEnhance;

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

before(async () => {
  adminService = new Server();
  adminService.addService(
    {
      whoAmI: rawMethod("/garimpo.admin.v1.AdminService/WhoAmI"),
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
        if (authorization === `Bearer ${SESSION_OFF}`) {
          callback(null, encodeWhoAmIResponse(PUBLIC_ID, false));
          return;
        }
        if (authorization === `Bearer ${SESSION_ON}`) {
          callback(null, encodeWhoAmIResponse(PUBLIC_ID, true));
          return;
        }
        callback({ code: 16, details: "no session" });
      },
      listPasskeys: (
        /** @type {import("@grpc/grpc-js").ServerUnaryCall<Buffer, Buffer>} */ _call,
        /** @type {import("@grpc/grpc-js").sendUnaryData<Buffer>} */ callback,
      ) => {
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
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
  totpPage = (await vite.ssrLoadModule("/src/routes/admin/totp/+page.svelte")).default;
  passwordPage = (await vite.ssrLoadModule("/src/routes/admin/password/+page.svelte")).default;
  passkeysPage = (await vite.ssrLoadModule("/src/routes/admin/passkeys/+page.svelte")).default;
  loginPage = (await vite.ssrLoadModule("/src/routes/login/+page.svelte")).default;
  ({ encodeQrSvg } = await vite.ssrLoadModule("/src/lib/qr.ts"));
  ({
    canDismissPasskeyRemove,
    resolveLoginError,
    resolveLoginPasskeyCard,
    resolvePasskeyRemoveState,
  } = await vite.ssrLoadModule("/src/lib/auth-ui.ts"));
  ({ createGuardedEnhance } = await vite.ssrLoadModule("/src/lib/form-submit.ts"));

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

describe("runs SSE authentication", () => {
  it("returns HTTP 401 JSON instead of 303 on unauthenticated /runs/[id]/events", async () => {
    const response = await fetch(`${origin}/runs/42/events`, { redirect: "manual" });
    assert.equal(response.status, 401);
    assert.equal(response.headers.get("cache-control"), "no-store");
    const payload = await response.json();
    assert.equal(payload.error, "Authentication required.");
  });
});

describe("responsive header", () => {
  it("renders a mobile menu button with aria-expanded and aria-controls", async () => {
    const response = await fetch(`${origin}/admin/totp`, {
      headers: { cookie: `garimpo_session=${SESSION_OFF}` },
    });
    assert.equal(response.status, 200);
    const body = await response.text();
    assert.match(body, /aria-expanded="false"/);
    assert.match(body, /aria-controls="mobile-primary-nav"/);
    assert.match(body, /<nav aria-label="Primary"/);
  });
});

describe("TOTP status and QR rendering", () => {
  it("shows TOTP not enabled on load when WhoAmI reports totp_enabled=false", async () => {
    const response = await fetch(`${origin}/admin/totp`, {
      headers: { cookie: `garimpo_session=${SESSION_OFF}` },
    });
    assert.equal(response.status, 200);
    const body = await response.text();
    assert.match(body, /TOTP not enabled/);
    assert.match(body, /Start TOTP enrollment/);
    assert.doesNotMatch(body, /action="\?\/remove"/);
  });

  it("shows TOTP enabled on load when WhoAmI reports totp_enabled=true", async () => {
    const response = await fetch(`${origin}/admin/totp`, {
      headers: { cookie: `garimpo_session=${SESSION_ON}` },
    });
    assert.equal(response.status, 200);
    const body = await response.text();
    assert.match(body, /TOTP enabled/);
    assert.match(body, /action="\?\/remove"/);
    assert.doesNotMatch(body, /action="\?\/enrol"/);
  });

  it("keeps recovery codes visible and hides enroll form right after confirmation", () => {
    const { body } = render(totpPage, {
      props: {
        data: { totpEnabled: false },
        form: { recoveryCodes: ["ABCD-1234-EFGH-5678"] },
      },
    });
    assert.match(body, /ABCD-1234-EFGH-5678/);
    assert.match(body, /action="\?\/remove"/);
    assert.doesNotMatch(body, /action="\?\/enrol"/);
  });

  it("keeps removal banner visible and restores enroll form right after removal", () => {
    const { body } = render(totpPage, {
      props: {
        data: { totpEnabled: true },
        form: { removed: true },
      },
    });
    assert.match(body, /TOTP has been removed from your account\./);
    assert.match(body, /action="\?\/enrol"/);
    assert.doesNotMatch(body, /action="\?\/remove"/);
  });

  it("hides stale setup details when the session reports an enabled factor", () => {
    const { body } = render(totpPage, {
      props: {
        data: { totpEnabled: true },
        form: { enrollment: { secret: "STALE", otpauthUri: "otpauth://totp/test" } },
      },
    });
    assert.match(body, /TOTP enabled/);
    assert.doesNotMatch(body, /STALE|Authenticator app QR code|Confirm &amp; Enable/);
  });

  it("encodes the longest escaped account and enforces byte capacity at every version", () => {
    const uri =
      "otpauth://totp/garimpo:" +
      "%2B".repeat(254) +
      "?secret=JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP&issuer=garimpo&algorithm=SHA1&digits=6&period=30";
    assert.equal(encodeQrSvg(uri).size, 121);
    const capacities = [
      14, 26, 42, 62, 84, 106, 122, 152, 180, 213, 251, 287, 331, 362, 412, 450, 504, 560, 624, 666,
      711, 779, 857, 911,
    ];
    for (const [index, capacity] of capacities.entries()) {
      const size = 29 + index * 4;
      assert.equal(encodeQrSvg("x".repeat(capacity)).size, size);
      if (index + 1 < capacities.length) {
        assert.equal(encodeQrSvg("x".repeat(capacity + 1)).size, size + 4);
      }
    }
    assert.throws(() => encodeQrSvg("é".repeat(456)), /capacity/);
    assert.throws(() => encodeQrSvg("x".repeat(912)), /capacity/);
  });

  it("renders an inline SVG QR code when enrollment data is present", () => {
    const uri = "otpauth://totp/garimpo:admin%40example.com?secret=JBSWY3DPEHPK3PXP&issuer=garimpo";
    const qr = encodeQrSvg(uri);
    assert.ok(qr.size >= 29);
    assert.ok(qr.path.startsWith("M"));

    const { body } = render(totpPage, {
      props: {
        data: { totpEnabled: false },
        form: {
          enrollment: {
            otpauthUri: uri,
            secret: "JBSWY3DPEHPK3PXP",
            issuer: "garimpo",
            account: "admin@example.com",
          },
        },
      },
    });
    assert.match(body, /aria-label="Authenticator app QR code"/);
    assert.match(body, /<svg[^>]*viewBox="0 0 \d+ \d+"/);
    assert.match(body, /JBSWY3DPEHPK3PXP/);
  });

  it("switches enrollment CTA from primary to secondary when enrollment is active", () => {
    const initial = render(totpPage, {
      props: { data: { totpEnabled: false }, form: null },
    });
    const startBtn = initial.body.match(
      /<button\b[^>]*>[\s\S]*?Start TOTP enrollment[\s\S]*?<\/button>/,
    );
    assert.ok(startBtn, "expected Start TOTP enrollment button");
    assert.match(startBtn[0], /\bbg-accent\b/);
    assert.doesNotMatch(startBtn[0], /\bbg-surface-subtle\b/);

    const active = render(totpPage, {
      props: {
        data: { totpEnabled: false },
        form: {
          enrollment: {
            otpauthUri:
              "otpauth://totp/garimpo:admin%40example.com?secret=JBSWY3DPEHPK3PXP&issuer=garimpo",
            secret: "JBSWY3DPEHPK3PXP",
            issuer: "garimpo",
            account: "admin@example.com",
          },
        },
      },
    });
    const regenBtn = active.body.match(
      /<button\b[^>]*>[\s\S]*?Generate a new secret[\s\S]*?<\/button>/,
    );
    assert.ok(regenBtn, "expected Generate a new secret button");
    assert.match(regenBtn[0], /\bbg-surface-subtle\b/);
    assert.doesNotMatch(regenBtn[0], /\bbg-accent\b/);

    const confirmBtn = active.body.match(
      /<button\b[^>]*>[\s\S]*?Confirm &amp; Enable TOTP[\s\S]*?<\/button>/,
    );
    assert.ok(confirmBtn, "expected Confirm & Enable TOTP button");
    assert.match(confirmBtn[0], /\bbg-accent\b/);
  });
});

describe("guarded enhance and passkey dismissal helpers", () => {
  it("guards concurrent submits and clears pending state only after update settles", async () => {
    let pending = false;
    let starts = 0;
    let finishes = 0;
    /** @type {unknown[][]} */
    const updateCalls = [];
    /** @type {(() => void) | undefined} */
    let resolveUpdate;

    const enhanceFn = createGuardedEnhance({
      isPending: () => pending,
      onStart: () => {
        starts += 1;
        pending = true;
      },
      onFinish: () => {
        finishes += 1;
        pending = false;
      },
      updateOptions: { refreshAll: true },
    });

    let cancelCount = 0;
    const cancel = () => {
      cancelCount += 1;
    };

    const callback = await enhanceFn(/** @type {any} */ ({ cancel }));
    assert.equal(typeof callback, "function");
    assert.equal(pending, true);
    assert.equal(starts, 1);
    assert.equal(cancelCount, 0);

    const duplicate = await enhanceFn(/** @type {any} */ ({ cancel }));
    assert.equal(duplicate, undefined);
    assert.equal(cancelCount, 1);
    assert.equal(starts, 1);

    const updatePromise = /** @type {Function} */ (callback)({
      update: (/** @type {unknown[]} */ ...args) => {
        updateCalls.push(args);
        return new Promise((resolve) => {
          resolveUpdate = () => resolve(undefined);
        });
      },
    });

    await Promise.resolve();
    assert.equal(pending, true, "pending must remain true while update() is in flight");
    assert.equal(finishes, 0);

    /** @type {() => void} */ (resolveUpdate)();
    await updatePromise;
    assert.equal(pending, false);
    assert.equal(finishes, 1);
    assert.deepEqual(updateCalls, [[{ refreshAll: true }]]);
  });

  it("resets pending state when update rejects and omits undefined options", async () => {
    let pending = false;
    /** @type {unknown[][]} */
    const updateCalls = [];

    const enhanceFn = createGuardedEnhance({
      isPending: () => pending,
      onStart: () => {
        pending = true;
      },
      onFinish: () => {
        pending = false;
      },
    });

    const callback = await enhanceFn(/** @type {any} */ ({ cancel: () => {} }));
    assert.equal(pending, true);
    await assert.rejects(
      /** @type {Function} */ (callback)({
        update: async (/** @type {unknown[]} */ ...args) => {
          updateCalls.push(args);
          throw new Error("refresh failed");
        },
      }),
      /refresh failed/,
    );
    assert.equal(pending, false);
    assert.deepEqual(updateCalls, [[]]);

    assert.throws(
      () => createGuardedEnhance(/** @type {any} */ ({ isPending: null })),
      /Invariant violation/,
    );
    assert.throws(
      () =>
        createGuardedEnhance({
          isPending: () => false,
          onStart: () => {},
          onFinish: () => {},
          updateOptions: /** @type {any} */ (null),
        }),
      /Invariant violation/,
    );
    assert.throws(
      () =>
        createGuardedEnhance({
          isPending: () => false,
          onStart: () => {},
          onFinish: () => {},
          updateOptions: /** @type {any} */ ({ refreshAll: "yes" }),
        }),
      /Invariant violation/,
    );
  });

  it("snapshots updateOptions and enforces onStart pending postcondition", async () => {
    let pending = false;
    /** @type {unknown[][]} */
    const updateCalls = [];
    const mutableOptions = { refreshAll: true };

    const enhanceFn = createGuardedEnhance({
      isPending: () => pending,
      onStart: () => {
        pending = true;
      },
      onFinish: () => {
        pending = false;
      },
      updateOptions: mutableOptions,
    });

    mutableOptions.refreshAll = false;
    const callback = await enhanceFn(/** @type {any} */ ({ cancel: () => {} }));
    await /** @type {Function} */ (callback)({
      update: async (/** @type {unknown[]} */ ...args) => {
        updateCalls.push(args);
      },
    });
    assert.deepEqual(updateCalls, [[{ refreshAll: true }]]);

    const brokenGuard = createGuardedEnhance({
      isPending: () => false,
      onStart: () => {},
      onFinish: () => {},
    });
    assert.throws(
      () => brokenGuard(/** @type {any} */ ({ cancel: () => {} })),
      /onStart must mark submission as pending/,
    );

    const nonBooleanGuard = createGuardedEnhance({
      isPending: /** @type {any} */ (() => "yes"),
      onStart: () => {},
      onFinish: () => {},
    });
    assert.throws(
      () => nonBooleanGuard(/** @type {any} */ ({ cancel: () => {} })),
      /isPending must return a boolean/,
    );
  });

  it("locks passkey removal dismissal while removing is true", () => {
    assert.equal(canDismissPasskeyRemove("cred-1", false), true);
    assert.equal(canDismissPasskeyRemove("cred-1", true), false);
    assert.equal(canDismissPasskeyRemove(null, false), false);
    assert.equal(canDismissPasskeyRemove(null, true), false);

    assert.throws(() => canDismissPasskeyRemove("", false), /activeRemoveId must be non-empty/);
    assert.throws(
      () => canDismissPasskeyRemove(/** @type {any} */ (123), false),
      /Invariant violation/,
    );
    assert.throws(
      () => canDismissPasskeyRemove("cred-1", /** @type {any} */ ("yes")),
      /Invariant violation/,
    );
  });
});

describe("TOTP state propagation across admin security routes", () => {
  it("shows neutral TOTP status on /admin when TOTP is off without leaking token", async () => {
    const response = await fetch(`${origin}/admin`, {
      headers: { cookie: `garimpo_session=${SESSION_OFF}` },
    });
    assert.equal(response.status, 200);
    const html = await response.text();
    const body = html.split("</head>")[1] ?? html;
    assert.match(body, /Not enabled/);
    assert.match(body, /Set up TOTP/);
    assert.doesNotMatch(body, /text-status-ok-dot/);
    assert.doesNotMatch(html, new RegExp(SESSION_OFF));
  });

  it("shows active TOTP status on /admin when TOTP is on without leaking token", async () => {
    const response = await fetch(`${origin}/admin`, {
      headers: { cookie: `garimpo_session=${SESSION_ON}` },
    });
    assert.equal(response.status, 200);
    const html = await response.text();
    const body = html.split("</head>")[1] ?? html;
    assert.match(body, /text-status-ok-dot/);
    assert.match(body, /Manage TOTP/);
    assert.doesNotMatch(body, /Set up TOTP/);
    assert.doesNotMatch(html, new RegExp(SESSION_ON));
  });

  it("gates /admin/password second factor by totpEnabled and preserves recovery", async () => {
    const offRes = await fetch(`${origin}/admin/password`, {
      headers: { cookie: `garimpo_session=${SESSION_OFF}` },
    });
    assert.equal(offRes.status, 200);
    const offBody = await offRes.text();
    assert.doesNotMatch(offBody, /<select[^>]*id="secondFactorKind"/);
    assert.match(offBody, /<input[^>]*type="hidden"[^>]*name="secondFactorKind"[^>]*value="none"/);

    const onRes = await fetch(`${origin}/admin/password`, {
      headers: { cookie: `garimpo_session=${SESSION_ON}` },
    });
    assert.equal(onRes.status, 200);
    const onBody = await onRes.text();
    assert.match(onBody, /<select[^>]*id="secondFactorKind"/);
    assert.doesNotMatch(onBody, /<option[^>]*value="none"/);
    assert.match(onBody, /id="secondFactorCode"/);
    assert.match(onBody, /6-digit TOTP code/);

    const failedRecovery = render(passwordPage, {
      props: {
        data: { pageTitle: "Change Password", mustChangePassword: false, totpEnabled: true },
        form: { error: "Invalid recovery code.", secondFactorKind: "recovery" },
      },
    });
    assert.match(failedRecovery.body, /Recovery code/);

    const forced = render(passwordPage, {
      props: {
        data: { pageTitle: "Change Password", mustChangePassword: true },
        form: null,
      },
    });
    assert.doesNotMatch(forced.body, /<select[^>]*id="secondFactorKind"/);
    assert.match(
      forced.body,
      /<input[^>]*type="hidden"[^>]*name="secondFactorKind"[^>]*value="none"/,
    );
  });

  it("gates /admin/passkeys removal second factor by totpEnabled and preserves recovery", () => {
    const passkeys = {
      ok: true,
      items: [{ credentialId: "cred-1", name: "YubiKey 5C", addedAt: "2026-01-01T00:00:00Z" }],
    };

    const off = render(passkeysPage, {
      props: {
        data: { pageTitle: "Passkeys", totpEnabled: false, passkeys },
        form: { removeCredentialId: "cred-1", removeError: "Wrong password." },
      },
    });
    assert.doesNotMatch(off.body, /id="rm-sf-kind-cred-1"/);
    assert.match(off.body, /<input[^>]*type="hidden"[^>]*name="secondFactorKind"[^>]*value="none"/);
    assert.match(off.body, /id="rm-trigger-cred-1"/);

    const on = render(passkeysPage, {
      props: {
        data: { pageTitle: "Passkeys", totpEnabled: true, passkeys },
        form: { removeCredentialId: "cred-1", removeError: "Invalid TOTP code." },
      },
    });
    assert.match(on.body, /id="rm-sf-kind-cred-1"/);
    assert.doesNotMatch(on.body, /<option[^>]*value="none"/);
    assert.match(on.body, /id="rm-sf-code-cred-1"/);
    assert.match(on.body, /TOTP code/);

    const recovery = render(passkeysPage, {
      props: {
        data: { pageTitle: "Passkeys", totpEnabled: true, passkeys },
        form: {
          removeCredentialId: "cred-1",
          removeSecondFactorKind: "recovery",
          removeError: "Invalid recovery code.",
        },
      },
    });
    assert.match(recovery.body, /Recovery code/);
  });

  it("uses three-state WebAuthn checking and inline removal errors on /admin/passkeys", () => {
    const passkeys = {
      ok: true,
      items: [
        { credentialId: "cred-1", name: "YubiKey 5C", addedAt: "2026-01-01T00:00:00Z" },
        { credentialId: "cred-2", name: "MacBook Pro", addedAt: "2026-01-02T00:00:00Z" },
      ],
    };

    const initial = render(passkeysPage, {
      props: {
        data: { pageTitle: "Passkeys", totpEnabled: true, passkeys },
        form: null,
      },
    });
    assert.match(initial.body, /Checking browser passkey support\.\.\./);
    assert.doesNotMatch(
      initial.body,
      /WebAuthn passkeys are not supported in this browser context\./,
    );

    const inlineErr = render(passkeysPage, {
      props: {
        data: { pageTitle: "Passkeys", totpEnabled: true, passkeys },
        form: { removeCredentialId: "cred-1", removeError: "Invalid TOTP code." },
      },
    });
    const formMatch = inlineErr.body.match(/<form\b[^>]*id="rm-form-cred-1"[^>]*>[\s\S]*?<\/form>/);
    assert.ok(formMatch, "expected #rm-form-cred-1 to be rendered");
    assert.match(formMatch[0], /role="alert"[^>]*>[\s\S]*Invalid TOTP code\./);
    assert.equal(
      inlineErr.body.match(/Invalid TOTP code\./g)?.length,
      1,
      "removal error should appear only once inside the open row form",
    );

    const missingRowErr = render(passkeysPage, {
      props: {
        data: { pageTitle: "Passkeys", totpEnabled: true, passkeys },
        form: { removeCredentialId: "deleted-elsewhere", removeError: "Passkey not found." },
      },
    });
    assert.match(missingRowErr.body, /role="alert"[^>]*>[\s\S]*Passkey not found\./);
    assert.doesNotMatch(missingRowErr.body, /id="rm-form-/);

    const failedListErr = render(passkeysPage, {
      props: {
        data: {
          pageTitle: "Passkeys",
          totpEnabled: true,
          passkeys: { ok: false, message: "Backend unavailable." },
        },
        form: { removeCredentialId: "cred-1", removeError: "Could not remove passkey." },
      },
    });
    assert.match(failedListErr.body, /role="alert"[^>]*>[\s\S]*Could not remove passkey\./);
    assert.doesNotMatch(failedListErr.body, /id="rm-form-/);
  });

  it("keeps passkey removal state invariants across dismiss, reopen, and missing rows", () => {
    const ids = new Set(["cred-1", "cred-2"]);
    const failedForm = { removeCredentialId: "cred-1", removeError: "Invalid TOTP code." };

    assert.deepEqual(resolvePasskeyRemoveState(failedForm, null, ids), {
      activeRemoveId: "cred-1",
      errorPlacement: { kind: "inline", credentialId: "cred-1", message: "Invalid TOTP code." },
    });

    assert.deepEqual(
      resolvePasskeyRemoveState(failedForm, { forForm: failedForm, state: "closed" }, ids),
      { activeRemoveId: null, errorPlacement: { kind: "none" } },
    );

    assert.deepEqual(
      resolvePasskeyRemoveState(
        failedForm,
        { forForm: failedForm, state: "open", credentialId: "cred-1" },
        ids,
      ),
      { activeRemoveId: "cred-1", errorPlacement: { kind: "none" } },
    );

    assert.deepEqual(
      resolvePasskeyRemoveState(
        failedForm,
        { forForm: failedForm, state: "closed" },
        new Set(["cred-2"]),
      ),
      { activeRemoveId: null, errorPlacement: { kind: "none" } },
    );

    assert.deepEqual(
      resolvePasskeyRemoveState(
        { removeCredentialId: "deleted-elsewhere", removeError: "Passkey not found." },
        null,
        ids,
      ),
      { activeRemoveId: null, errorPlacement: { kind: "banner", message: "Passkey not found." } },
    );

    const newerFailedForm = { removeCredentialId: "cred-1", removeError: "Wrong password." };
    assert.deepEqual(
      resolvePasskeyRemoveState(newerFailedForm, { forForm: failedForm, state: "closed" }, ids),
      {
        activeRemoveId: "cred-1",
        errorPlacement: { kind: "inline", credentialId: "cred-1", message: "Wrong password." },
      },
    );
  });

  it("renders passkey checking state and resolves login card and errors without overlap", () => {
    const { body } = render(loginPage, {
      props: {
        data: { pageTitle: "Sign In", next: "/" },
        form: null,
      },
    });
    const passkeySection = body.match(/<section\b[^>]*>[\s\S]*?Passkey[\s\S]*?<\/section>/);
    assert.ok(passkeySection, "expected Passkey section to render during SSR checking");
    assert.match(passkeySection[0], /Checking browser passkey support\.\.\./);
    assert.match(passkeySection[0], /class="[^"]*\bflex-wrap\b[^"]*"/);
    assert.match(
      passkeySection[0],
      /<button\b[^>]*disabled[^>]*>[\s\S]*Checking\.\.\.[\s\S]*<\/button>/,
    );

    assert.deepEqual(resolveLoginPasskeyCard("unsupported", "idle"), { visible: false });
    assert.deepEqual(resolveLoginPasskeyCard("checking", "idle"), {
      visible: true,
      description: "Checking browser passkey support...",
      buttonLabel: "Checking...",
      buttonDisabled: true,
    });
    assert.deepEqual(resolveLoginPasskeyCard("supported", "idle"), {
      visible: true,
      description: "Authenticate directly with a registered security key.",
      buttonLabel: "Sign in with passkey",
      buttonDisabled: false,
    });
    assert.deepEqual(resolveLoginPasskeyCard("supported", "passkey"), {
      visible: true,
      description: "Authenticate directly with a registered security key.",
      buttonLabel: "Waiting...",
      buttonDisabled: true,
    });
    assert.deepEqual(resolveLoginPasskeyCard("supported", "password"), {
      visible: true,
      description: "Authenticate directly with a registered security key.",
      buttonLabel: "Sign in with passkey",
      buttonDisabled: true,
    });
    assert.throws(() => resolveLoginPasskeyCard("checking", "passkey"), /Invariant violation/);

    const failedPasswordForm = { error: "Invalid email or password." };
    assert.deepEqual(resolveLoginError(failedPasswordForm, null, null), {
      kind: "password",
      message: "Invalid email or password.",
    });
    assert.deepEqual(resolveLoginError(failedPasswordForm, failedPasswordForm, null), {
      kind: "none",
    });
    assert.deepEqual(
      resolveLoginError(failedPasswordForm, failedPasswordForm, "Passkey verification cancelled."),
      { kind: "passkey", message: "Passkey verification cancelled." },
    );
    const nextFailedPasswordForm = { error: "Invalid TOTP code." };
    assert.deepEqual(resolveLoginError(nextFailedPasswordForm, failedPasswordForm, null), {
      kind: "password",
      message: "Invalid TOTP code.",
    });
  });
});

describe("step-up forms refuse what the backend would refuse", () => {
  /**
   * @param {string} path
   * @param {string} session
   * @param {Record<string, string>} fields
   */
  async function postAction(path, session, fields) {
    const response = await fetch(`${origin}${path}`, {
      method: "POST",
      headers: { cookie: `garimpo_session=${session}`, origin, accept: "text/html" },
      body: new URLSearchParams(fields),
    });
    return { status: response.status, body: await response.text() };
  }

  const passwordFields = {
    currentPassword: "current password 1",
    newPassword: "a new long password 1",
    confirmPassword: "a new long password 1",
  };

  it("asks for a second factor on a stale /admin/password form when TOTP is on", async () => {
    const { status, body } = await postAction("/admin/password", SESSION_ON, {
      ...passwordFields,
      secondFactorKind: "none",
    });
    assert.equal(status, 400);
    assert.match(body, /Select a TOTP code or recovery code to confirm\./);
    assert.match(body, /id="secondFactorCode"/);
  });

  it("does not offer None for a blank code on /admin/password when TOTP is on", async () => {
    const { status, body } = await postAction("/admin/password", SESSION_ON, {
      ...passwordFields,
      secondFactorKind: "recovery",
      secondFactorCode: "   ",
    });
    assert.equal(status, 400);
    assert.match(body, /Enter a recovery code\./);
    assert.doesNotMatch(body, /select None/);
  });

  it("asks for a second factor on a stale passkey removal when TOTP is on", async () => {
    const { status, body } = await postAction("/admin/passkeys?/remove", SESSION_ON, {
      credentialId: "AQID",
      password: "current password 1",
      secondFactorKind: "none",
    });
    assert.equal(status, 400);
    assert.match(body, /Select a TOTP code or recovery code to confirm\./);
  });

  it("names only the add-passkey proofs that the backend accepts", () => {
    const one = [{ credentialId: "cred-1", name: "Key", addedAt: "2026-01-01T00:00:00Z" }];
    /**
     * @param {boolean} totpEnabled
     * @param {typeof one} items
     */
    const page = (totpEnabled, items) =>
      render(passkeysPage, {
        props: {
          data: { pageTitle: "Passkeys", totpEnabled, passkeys: { ok: true, items } },
          form: null,
        },
      }).body;

    assert.match(page(false, []), /verification with your password\./);
    assert.match(page(true, []), /verification with your password and TOTP\./);
    assert.match(page(false, one), /verification with an existing passkey\./);
    assert.match(page(true, one), /your password and TOTP or an existing passkey\./);
  });

  it("keeps a TOTP action error visible when the refreshed state flips the card", () => {
    const removedElsewhere = render(totpPage, {
      props: { data: { totpEnabled: false }, form: { removeError: "TOTP is off" } },
    });
    assert.match(removedElsewhere.body, /TOTP is off/);
    assert.match(removedElsewhere.body, /action="\?\/enrol"/);

    const confirmedElsewhere = render(totpPage, {
      props: { data: { totpEnabled: true }, form: { confirmError: "no enrolment is pending" } },
    });
    assert.match(confirmedElsewhere.body, /no enrolment is pending/);
    assert.match(confirmedElsewhere.body, /action="\?\/remove"/);
  });
});

describe("projects form state preservation", () => {
  const sampleProject = {
    id: "7",
    slug: "garimpo",
    repository: "lorenzolfm/garimpo",
    githubRepoId: "1001",
    visibility: "public",
    labels: ["nix"],
    trustedAuthors: ["lorenzolfm"],
    allowForks: false,
    enabled: true,
    managedInGit: false,
    appInstalled: true,
    appVisible: true,
    lastRunHasX8664LinuxChecks: null,
  };

  it("keeps upsert details open and preserves private checkbox and inputs on failure", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          projects: [sampleProject],
          undeclaredState: { kind: "not_configured" },
        },
        form: {
          action: "upsert",
          projectId: null,
          problem: "A slug is lowercase words joined by '-'.",
          values: {
            slug: "Garimpo_Web",
            owner: "lorenzolfm",
            repo: "garimpo-web",
            repoId: "4242",
            installationId: "99",
            createOnly: true,
            defaultBranch: "trunk",
            mode: "shadow",
            isPrivate: true,
          },
        },
      },
    });
    assert.match(body, /<details[^>]*\bopen\b/);
    assert.match(body, /value="Garimpo_Web"/);
    assert.match(body, /name="createOnly" value="on"/);
    assert.match(body, /value="trunk"/);
    assert.match(body, /name="mode"[^>]*value="shadow"[^>]*checked/);
    assert.match(body, /value="lorenzolfm"/);
    assert.match(body, /value="garimpo-web"/);
    assert.match(body, /type="checkbox"[^>]*name="private"[^>]*checked/);
    assert.match(body, /role="alert"[^>]*>[\s\S]*A slug is lowercase words joined by '-'./);
  });

  it("returns the raw run inputs together only for an identified project", async () => {
    const { actions } = await vite.ssrLoadModule("/src/routes/projects/+page.server.ts");
    const values = { branch: " feat//mobile ", sha: " not-a-sha " };
    for (const projectId of ["7", "invalid"]) {
      const request = new Request(origin + "/projects?/run", {
        method: "POST",
        body: new URLSearchParams({ projectId, ...values }),
      });
      const result = await actions.run({ request });
      assert.equal(result.status, 400);
      assert.equal(result.data.action, "run");
      assert.equal(result.data.projectId, projectId === "7" ? "7" : null);
      assert.deepEqual(result.data.values, projectId === "7" ? values : null);
    }
  });

  it("preserves submitted branch and sha for the failed project on run failure", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          projects: [sampleProject],
          undeclaredState: { kind: "not_configured" },
        },
        form: {
          action: "run",
          projectId: "7",
          problem: "A commit SHA is 40 hex digits.",
          values: {
            branch: "feat/mobile",
            sha: "not-a-sha",
          },
        },
      },
    });
    assert.match(body, /role="dialog"/);
    assert.match(body, /<input\b(?=[^>]*\bname="branch")(?=[^>]*\bvalue="feat\/mobile")[^>]*>/);
    assert.match(body, /<input\b(?=[^>]*\bname="sha")(?=[^>]*\bvalue="not-a-sha")[^>]*>/);
    assert.match(body, /role="alert"[^>]*>[\s\S]*A commit SHA is 40 hex digits./);
  });
});
