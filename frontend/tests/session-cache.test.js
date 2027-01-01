import assert from "node:assert/strict";
import { after, before, beforeEach, describe, it } from "node:test";
import { status } from "@grpc/grpc-js";
import { refused, startFakeGarimpo, token as DEFAULT_TOKEN } from "./fake-garimpo.js";

const PUBLIC_ID = "01a1bb07-9a00-7e5f-8a6b-000000000002";
const TARGET_ADMIN_ID = "01a1bb07-9a00-7e5f-8a6b-000000000009";
const VALID_STEP_UP = {
  by: {
    oneofKind: /** @type {const} */ ("password"),
    password: {
      password: "correct-horse-battery-staple",
      secondFactor: { oneofKind: /** @type {const} */ ("none"), none: {} },
    },
  },
};

/** @type {Awaited<ReturnType<typeof startFakeGarimpo>>} */
let garimpo;
/** @type {typeof import("../src/lib/server/auth")} */
let auth;
/** @type {typeof import("../src/lib/server/session-cache")} */
let sessions;
/** @type {typeof import("../src/lib/server/ci")} */
let ci;
/** @type {typeof import("../src/lib/server/grpc")} */
let grpc;
/** @type {typeof import("../src/lib/server/no-login")} */
let noLogin;
/** @type {typeof import("../src/hooks.server")} */
let hooks;

let whoAmICalls = 0;
let openNoLoginCalls = 0;
/** @type {"authenticated" | "unauthenticated" | "must_change_password" | "unavailable"} */
let whoAmIMode = "authenticated";
let totpEnabled = false;
/** @type {{ code: number; message: string } | null} */
let listPasskeysError = null;
/** @type {{ code: number; message: string } | null} */
let listSecretsError = null;
/** @type {{ code: number; message: string } | null} */
let summaryError = null;
/** @type {{ code: number; message: string } | null} */
let confirmError = null;
/** @type {Map<string, string[]>} */
const runSessions = new Map();
/** @type {string[]} */
let watchAuthorization = [];
let workerCalls = 0;

before(async () => {
  garimpo = await startFakeGarimpo();
  const ssrEnv =
    /** @type {{ runner?: { import: (id: string) => Promise<unknown> } } | undefined} */ (
      garimpo.vite.environments?.ssr
    );
  /** @param {string} path */
  const load = (path) =>
    ssrEnv?.runner ? ssrEnv.runner.import(path) : garimpo.vite.ssrLoadModule(path);
  auth = /** @type {typeof auth} */ (await load("/src/lib/server/auth.ts"));
  sessions = /** @type {typeof sessions} */ (await load("/src/lib/server/session-cache.ts"));
  ci = /** @type {typeof ci} */ (await load("/src/lib/server/ci.ts"));
  grpc = /** @type {typeof grpc} */ (await load("/src/lib/server/grpc.ts"));
  noLogin = /** @type {typeof noLogin} */ (await load("/src/lib/server/no-login.ts"));
  hooks = /** @type {typeof hooks} */ (await load("/src/hooks.server.ts"));

  const { AdminService } = /** @type {any} */ (
    await load("/src/lib/proto/garimpo/admin/v1/admin.ts")
  );
  const { ControlService } = /** @type {any} */ (
    await load("/src/lib/proto/garimpo/v1/control.ts")
  );
  const { LoopsService } = /** @type {any} */ (await load("/src/lib/proto/garimpo/v1/inbox.ts"));
  const { RunsService } = /** @type {any} */ (await load("/src/lib/proto/garimpo/v1/runs.ts"));
  const { ProjectsService } = /** @type {any} */ (
    await load("/src/lib/proto/garimpo/v1/projects.ts")
  );

  garimpo.register(
    AdminService,
    (name, _request, authorization) => {
      if (name === "SignIn" || name === "FinishPasskeySignIn") {
        assert.deepEqual(authorization, []);
        return { sessionToken: "replacement-token" };
      }
      if (name === "OpenNoLoginSession") {
        openNoLoginCalls += 1;
        return { sessionToken: `no-login-token-${openNoLoginCalls}` };
      }
      if (name === "WhoAmI") {
        whoAmICalls += 1;
        if (whoAmIMode === "unauthenticated") {
          throw refused({ code: status.UNAUTHENTICATED, message: "no session" });
        }
        if (whoAmIMode === "must_change_password") {
          throw refused({
            code: status.PERMISSION_DENIED,
            message: auth.MUST_CHANGE_PASSWORD_MESSAGE,
          });
        }
        if (whoAmIMode === "unavailable") {
          throw refused({ code: status.UNAVAILABLE, message: "backend unavailable" });
        }
        return { publicId: PUBLIC_ID, totpEnabled };
      }
      if (name === "ListPasskeys") {
        if (listPasskeysError !== null) {
          throw refused(listPasskeysError);
        }
        return { passkeys: [] };
      }
      if (name === "ConfirmTotp") {
        if (confirmError) throw refused(confirmError);
        return { recoveryCodes: ["code-1", "code-2"] };
      }
      assert.ok(authorization.length === 1, `${name} should send authorization header`);
      return {};
    },
    "any",
  );

  garimpo.register(
    ControlService,
    (name, request, authorization) => {
      if (name === "ListWorkers") workerCalls += 1;
      if (name === "ListRuns" && request.actor) runSessions.set(request.actor, authorization);
      if (name === "WatchRun") {
        watchAuthorization = authorization;
        throw refused({ code: status.UNAUTHENTICATED, message: "session expired" });
      }
      if (name === "ListProjectSecrets" && listSecretsError !== null) {
        throw refused(listSecretsError);
      }
      return {};
    },
    "any",
  );

  garimpo.register(
    LoopsService,
    () => {
      if (summaryError) throw refused(summaryError);
      return { pendingByKind: {} };
    },
    "any",
  );
  garimpo.register(RunsService, () => ({ runs: [] }), "any");
  garimpo.register(ProjectsService, () => ({ projects: [] }), "any");
});

after(() => garimpo.stop());

beforeEach(() => {
  runSessions.clear();
  watchAuthorization = [];
  workerCalls = 0;
  whoAmICalls = 0;
  whoAmIMode = "authenticated";
  totpEnabled = false;
  listPasskeysError = null;
  listSecretsError = null;
  summaryError = null;
  confirmError = null;
  sessions.resetSessionCacheForTesting();
});

/**
 * @param {string} path
 * @param {RequestInit & { token?: string }} [options]
 */
function request(path, options = {}) {
  const { token = DEFAULT_TOKEN, headers, ...rest } = options;
  return fetch(`${garimpo.origin}${path}`, {
    redirect: "manual",
    ...rest,
    headers: {
      cookie: `garimpo_session=${token}`,
      origin: garimpo.origin,
      ...(headers ?? {}),
    },
  });
}

describe("WhoAmICache unit behavior", () => {
  it("hashes session tokens with SHA-256 and never stores raw tokens as keys", async () => {
    const rawToken = "secret-session-token-do-not-store";
    const cache = new sessions.WhoAmICache({ ttlMs: 20_000, maxEntries: 16 });
    await cache.lookup(rawToken, async () => ({
      status: "authenticated",
      publicId: PUBLIC_ID,
      totpEnabled: false,
    }));

    const keys = cache.getKeysForTesting();
    assert.equal(keys.length, 1);
    assert.equal(keys[0], sessions.hashSessionToken(rawToken));
    assert.notEqual(keys[0], rawToken);
    assert.ok(!keys.some((key) => key.includes(rawToken)));
  });

  it("coalesces concurrent in-flight lookups for the same cold token", async () => {
    let fetchCalls = 0;
    /** @type {(value: import("../src/lib/server/auth").WhoAmIResult) => void} */
    let resolveRpc = () => {};
    const rpcPromise = new Promise((resolve) => {
      resolveRpc = resolve;
    });

    const cache = new sessions.WhoAmICache({ ttlMs: 20_000, maxEntries: 16 });
    const fetcher = () => {
      fetchCalls += 1;
      return /** @type {Promise<import("../src/lib/server/auth").WhoAmIResult>} */ (rpcPromise);
    };

    const p1 = cache.lookup("cold-token", fetcher);
    const p2 = cache.lookup("cold-token", fetcher);
    const p3 = cache.lookup("cold-token", fetcher);
    assert.equal(fetchCalls, 1);

    resolveRpc({ status: "authenticated", publicId: PUBLIC_ID, totpEnabled: true });
    const results = await Promise.all([p1, p2, p3]);
    assert.deepEqual(results, [
      { status: "authenticated", publicId: PUBLIC_ID, totpEnabled: true },
      { status: "authenticated", publicId: PUBLIC_ID, totpEnabled: true },
      { status: "authenticated", publicId: PUBLIC_ID, totpEnabled: true },
    ]);
    assert.equal(fetchCalls, 1);
  });

  it("does not populate the cache if evicted while a lookup is in flight", async () => {
    let fetchCalls = 0;
    /** @type {(value: import("../src/lib/server/auth").WhoAmIResult) => void} */
    let resolveFirst = () => {};
    const firstPromise = new Promise((resolve) => {
      resolveFirst = resolve;
    });

    const cache = new sessions.WhoAmICache({ ttlMs: 20_000, maxEntries: 16 });
    const firstLookup = cache.lookup("race-token", () => {
      fetchCalls += 1;
      return /** @type {Promise<import("../src/lib/server/auth").WhoAmIResult>} */ (firstPromise);
    });

    cache.evict("race-token");
    resolveFirst({ status: "authenticated", publicId: PUBLIC_ID, totpEnabled: false });
    await firstLookup;
    assert.equal(cache.size, 0);

    await cache.lookup("race-token", async () => {
      fetchCalls += 1;
      return { status: "authenticated", publicId: PUBLIC_ID, totpEnabled: true };
    });
    assert.equal(fetchCalls, 2);
  });

  it("counts pending lookups against the same capacity as ready entries", async () => {
    const cache = new sessions.WhoAmICache({ maxEntries: 2 });
    const gate = Promise.withResolvers();
    const fetcher = async () => {
      await gate.promise;
      return /** @type {const} */ ({
        status: "authenticated",
        publicId: PUBLIC_ID,
        totpEnabled: true,
      });
    };
    const pending = ["first", "second", "third"].map((token) => cache.lookup(token, fetcher));
    assert.deepEqual(cache.getKeysForTesting(), ["second", "third"].map(sessions.hashSessionToken));
    gate.resolve(undefined);
    await Promise.all(pending);
    assert.deepEqual(cache.getKeysForTesting(), ["second", "third"].map(sessions.hashSessionToken));
  });

  it("stops sharing a pending lookup at the TTL and ignores its late completion", async () => {
    let now = 0;
    const cache = new sessions.WhoAmICache({ ttlMs: 20, now: () => now });
    const gate = Promise.withResolvers();
    const first = cache.lookup("token", async () => {
      await gate.promise;
      return { status: "authenticated", publicId: PUBLIC_ID, totpEnabled: false };
    });
    now = 20;
    let calls = 0;
    const fresh = async () => {
      calls++;
      return /** @type {const} */ ({
        status: "authenticated",
        publicId: PUBLIC_ID,
        totpEnabled: true,
      });
    };
    const second = cache.lookup("token", fresh);
    assert.equal(calls, 1);
    const expected = await second;
    gate.resolve(undefined);
    await first;
    assert.deepEqual(await cache.lookup("token", fresh), expected);
    assert.equal(calls, 1);
  });

  it("a late denial from an evicted lookup cannot delete a newer result", async () => {
    const cache = new sessions.WhoAmICache();
    const gate = Promise.withResolvers();
    const first = cache.lookup("token", async () => {
      await gate.promise;
      return { status: "unauthenticated" };
    });
    cache.evict("token");
    await cache.lookup("token", async () => ({
      status: "authenticated",
      publicId: PUBLIC_ID,
      totpEnabled: true,
    }));
    gate.resolve(undefined);
    await first;
    assert.equal(cache.size, 1);
  });

  it("never caches unauthenticated, must_change_password, or thrown errors", async () => {
    let fetchCalls = 0;
    const cache = new sessions.WhoAmICache({ ttlMs: 20_000, maxEntries: 16 });

    const r1 = await cache.lookup("tok-unauth", async () => {
      fetchCalls += 1;
      return { status: "unauthenticated" };
    });
    assert.deepEqual(r1, { status: "unauthenticated" });
    assert.equal(cache.size, 0);

    const r2 = await cache.lookup("tok-pw", async () => {
      fetchCalls += 1;
      return { status: "must_change_password" };
    });
    assert.deepEqual(r2, { status: "must_change_password" });
    assert.equal(cache.size, 0);

    await assert.rejects(
      cache.lookup("tok-err", async () => {
        fetchCalls += 1;
        throw new Error("transport failure");
      }),
      /transport failure/,
    );
    assert.equal(cache.size, 0);
    assert.equal(fetchCalls, 3);
  });

  it("enforces bounded LRU eviction and refreshes recency on hit", async () => {
    let nowMs = 1_000;
    let fetchCalls = 0;
    const cache = new sessions.WhoAmICache({
      ttlMs: 20_000,
      maxEntries: 2,
      now: () => nowMs,
    });
    const fetchAuth = async () => {
      fetchCalls += 1;
      return /** @type {const} */ ({
        status: "authenticated",
        publicId: PUBLIC_ID,
        totpEnabled: false,
      });
    };

    await cache.lookup("tok-1", fetchAuth);
    await cache.lookup("tok-2", fetchAuth);
    assert.equal(cache.size, 2);

    // Touch tok-1 so tok-2 becomes least recently used.
    await cache.lookup("tok-1", fetchAuth);
    assert.equal(fetchCalls, 2);

    // Inserting tok-3 evicts tok-2, keeping tok-1 and tok-3.
    await cache.lookup("tok-3", fetchAuth);
    assert.equal(cache.size, 2);
    assert.equal(fetchCalls, 3);

    await cache.lookup("tok-1", fetchAuth);
    assert.equal(fetchCalls, 3);

    await cache.lookup("tok-2", fetchAuth);
    assert.equal(fetchCalls, 4);
    assert.equal(cache.size, 2);
  });

  it("expires entries once the TTL elapses and validates TTL bounds", async () => {
    let nowMs = 10_000;
    let fetchCalls = 0;
    const cache = new sessions.WhoAmICache({
      ttlMs: 20_000,
      maxEntries: 16,
      now: () => nowMs,
    });
    const fetchAuth = async () => {
      fetchCalls += 1;
      return /** @type {const} */ ({
        status: "authenticated",
        publicId: PUBLIC_ID,
        totpEnabled: false,
      });
    };

    await cache.lookup("tok-ttl", fetchAuth);
    nowMs += 19_999;
    await cache.lookup("tok-ttl", fetchAuth);
    assert.equal(fetchCalls, 1);

    nowMs += 1;
    await cache.lookup("tok-ttl", fetchAuth);
    assert.equal(fetchCalls, 2);

    assert.throws(() => new sessions.WhoAmICache({ ttlMs: 60_000 }), /Invariant violation/);
    assert.throws(() => new sessions.WhoAmICache({ ttlMs: 0 }), /Invariant violation/);
    assert.throws(() => new sessions.WhoAmICache({ maxEntries: 0 }), /Invariant violation/);
  });
});

describe("canUseCachedSession route and method policy", () => {
  it("allows GET and HEAD on read-only non-admin console routes", () => {
    for (const method of ["GET", "HEAD"]) {
      for (const routeId of ["/", "/runs", "/projects", "/machines", "/schedule", "/runs/[id]"]) {
        assert.equal(hooks.canUseCachedSession(method, routeId), true, `${method} ${routeId}`);
      }
    }
  });

  it("bypasses cache for mutating methods and admin/login/logout/admin-API routes", () => {
    for (const method of ["POST", "PUT", "PATCH", "DELETE", "OPTIONS"]) {
      assert.equal(hooks.canUseCachedSession(method, "/runs"), false, `${method} /runs`);
    }
    const uncachedRoutes = [
      null,
      "/runs/[id]/artifacts/[artifactId]/download",
      "/projects/[slug]/crashes/[artifactId]/download",
      "/admin",
      "/admin/password",
      "/admin/totp",
      "/admin/permissions",
      "/admin/passkeys/begin",
      "/admin/passkeys/finish",
      "/admin/passkeys/step-up",
      "/admin/permissions/grant",
      "/admin/permissions/revoke",
      "/api/projects/[id]/dispatch-inputs",
      "/runs/[id]/events",
      "/login",
      "/login/passkey/begin",
      "/login/passkey/finish",
      "/logout",
    ];
    for (const routeId of uncachedRoutes) {
      assert.equal(hooks.canUseCachedSession("GET", routeId), false, `GET ${routeId}`);
      assert.equal(hooks.canUseCachedSession("HEAD", routeId), false, `HEAD ${routeId}`);
    }
  });
});

describe("hooks.server.ts session cache integration", () => {
  it("refuses a control call outside a request before sending it", async () => {
    await assert.rejects(ci.listWorkers(), /control RPC requires a session/);
    assert.equal(workerCalls, 0);
  });

  it("refuses ambiguous credentials even with a request session", async () => {
    const client = grpc.control();
    const metadata = grpc.authMetadata(DEFAULT_TOKEN);
    metadata.add("authorization", "Bearer other");
    await assert.rejects(
      grpc.controlSession.run(DEFAULT_TOKEN, () =>
        grpc.unary(client, client.listWorkers, {}, { metadata }),
      ),
      /only one authorization header/,
    );
    assert.equal(workerCalls, 0);
  });

  it("forwards each visitor's session on concurrent control reads", async () => {
    const responses = await Promise.all([
      request("/runs?actor=alice", { token: "first" }),
      request("/runs?actor=bob", { token: "second" }),
    ]);
    assert.deepEqual(
      responses.map((response) => response.status),
      [200, 200],
    );
    assert.deepEqual(runSessions.get("alice"), ["Bearer first"]);
    assert.deepEqual(runSessions.get("bob"), ["Bearer second"]);
  });

  it("evicts only the session rejected by a run stream", async () => {
    await auth.whoAmICached(DEFAULT_TOKEN);
    await auth.whoAmICached("other");
    assert.equal(sessions.sessionCache.size, 2);
    const response = await request("/runs/7/events", { signal: AbortSignal.timeout(5000) });
    assert.equal(response.status, 200);
    assert.match(await response.text(), /event: problem/);
    assert.deepEqual(watchAuthorization, [`Bearer ${DEFAULT_TOKEN}`]);
    assert.deepEqual(sessions.sessionCache.getKeysForTesting(), [
      sessions.hashSessionToken("other"),
    ]);
  });

  it("caches repeated GET requests, HEAD requests, and __data.json polls within TTL", async () => {
    const r1 = await request("/runs");
    assert.equal(r1.status, 200);
    assert.equal(whoAmICalls, 1);

    const r2 = await request("/runs/__data.json");
    assert.equal(r2.status, 200);
    assert.equal(whoAmICalls, 1);

    const r3 = await request("/runs", { method: "HEAD" });
    assert.equal(r3.status, 200);
    assert.equal(whoAmICalls, 1);

    const r4 = await request("/projects/__data.json");
    assert.equal(r4.status, 200);
    assert.equal(whoAmICalls, 1);
  });

  it("coalesces concurrent GET __data.json polls for the same cold token", async () => {
    const responses = await Promise.all(
      Array.from({ length: 5 }, () => request("/runs/__data.json", { token: "concurrent-token" })),
    );
    for (const response of responses) {
      assert.equal(response.status, 200);
    }
    assert.equal(whoAmICalls, 1);
  });

  it("calls live WhoAmI for mutating methods, /admin, and admin API routes", async () => {
    const warm = await request("/runs");
    assert.equal(warm.status, 200);
    assert.equal(whoAmICalls, 1);

    for (const method of ["POST", "PUT", "PATCH", "DELETE"]) {
      /** @type {number} */
      const beforeCalls = whoAmICalls;
      await request("/runs", { method });
      assert.equal(whoAmICalls, beforeCalls + 1, `${method} /runs must bypass cache`);
    }

    for (const path of [
      "/admin",
      "/admin/password",
      "/admin/totp",
      "/admin/permissions",
      "/api/projects/7/dispatch-inputs",
      "/runs/7/artifacts/invalid/download",
      "/projects/demo/crashes/invalid/download",
      "/login",
      "/logout",
    ]) {
      /** @type {number} */
      const beforeCalls = whoAmICalls;
      await request(path);
      assert.equal(whoAmICalls, beforeCalls + 1, `GET ${path} must bypass cache`);
    }
  });

  it("never caches unauthenticated, must_change_password, or gRPC errors", async () => {
    whoAmIMode = "unauthenticated";
    const r1 = await request("/runs");
    assert.equal(r1.status, 303);
    const r2 = await request("/runs");
    assert.equal(r2.status, 303);
    assert.equal(whoAmICalls, 2);
    assert.equal(sessions.sessionCache.size, 0);

    whoAmIMode = "must_change_password";
    const r3 = await request("/runs");
    assert.equal(r3.status, 303);
    const r4 = await request("/runs");
    assert.equal(r4.status, 303);
    assert.equal(whoAmICalls, 4);
    assert.equal(sessions.sessionCache.size, 0);

    whoAmIMode = "unavailable";
    const r5 = await request("/runs");
    assert.equal(r5.status, 503);
    const r6 = await request("/runs");
    assert.equal(r6.status, 503);
    assert.equal(whoAmICalls, 6);
    assert.equal(sessions.sessionCache.size, 0);
  });

  it("does not serve a cached page after the backend rejects its session", async () => {
    assert.equal((await request("/runs")).status, 200);
    summaryError = { code: status.UNAUTHENTICATED, message: "no session" };
    whoAmIMode = "unauthenticated";
    const response = await request("/runs");
    assert.equal(response.status, 303);
    assert.match(response.headers.get("location") ?? "", /^\/login/);
    assert.equal(sessions.sessionCache.size, 0);
  });

  it("redirects a poll when the backend now requires a password change", async () => {
    assert.equal((await request("/runs")).status, 200);
    summaryError = {
      code: status.PERMISSION_DENIED,
      message: auth.MUST_CHANGE_PASSWORD_MESSAGE,
    };
    whoAmIMode = "must_change_password";
    const response = await request("/runs/__data.json");
    assert.deepEqual(await response.json(), {
      type: "redirect",
      status: 303,
      location: "/admin/password",
    });
    assert.equal(sessions.sessionCache.size, 0);
  });

  it("fails closed if verification after eviction is unavailable", async () => {
    assert.equal((await request("/runs")).status, 200);
    summaryError = { code: status.UNAUTHENTICATED, message: "no session" };
    whoAmIMode = "unavailable";
    assert.equal((await request("/runs")).status, 503);
    assert.equal(sessions.sessionCache.size, 0);
  });

  it("keeps other tokens warm when one changes and evicts even on mutation failure", async () => {
    await auth.whoAmICached(DEFAULT_TOKEN);
    await auth.whoAmICached("other");
    assert.equal(whoAmICalls, 2);
    confirmError = { code: status.UNAVAILABLE, message: "response lost" };
    await assert.rejects(auth.confirmTotp(DEFAULT_TOKEN, "password", "123456"));
    await auth.whoAmICached("other");
    assert.equal(whoAmICalls, 2);
    await auth.whoAmICached(DEFAULT_TOKEN);
    assert.equal(whoAmICalls, 3);
  });

  it("keeps valid sessions on unrelated permission denials", async () => {
    await auth.whoAmICached(DEFAULT_TOKEN);
    listSecretsError = { code: status.PERMISSION_DENIED, message: "permission required" };
    await assert.rejects(ci.listProjectSecrets(DEFAULT_TOKEN, 7n));
    await auth.whoAmICached(DEFAULT_TOKEN);
    assert.equal(whoAmICalls, 1);
  });

  it("discards replaced sessions on password, passkey and no-login sign-in", async () => {
    const assertion = {
      challenge: new Uint8Array(32),
      credentialId: new Uint8Array([1]),
      clientDataJson: new Uint8Array([2]),
      authenticatorData: new Uint8Array(37),
      signature: new Uint8Array([3]),
    };
    for (const signIn of [
      () => auth.signIn("admin@example.com", "password", { kind: "none" }),
      () => auth.finishPasskeySignIn(assertion),
      () => auth.openNoLoginSession(),
    ]) {
      await auth.whoAmICached(DEFAULT_TOKEN);
      assert.equal(sessions.sessionCache.size, 1);
      await signIn();
      assert.equal(sessions.sessionCache.size, 0);
    }
  });

  it("evicts the cached token hash on every auth mutation function", async () => {
    const mutations = [
      ["signOut", () => auth.signOut(DEFAULT_TOKEN)],
      [
        "changePassword",
        () =>
          auth.changePassword(DEFAULT_TOKEN, "old-password-12345", "new-password-12345", {
            kind: "none",
          }),
      ],
      ["confirmTotp", () => auth.confirmTotp(DEFAULT_TOKEN, "password-1234567", "123456")],
      ["removeTotp", () => auth.removeTotp(DEFAULT_TOKEN, VALID_STEP_UP)],
      [
        "finishAddPasskey",
        () =>
          auth.finishAddPasskey(DEFAULT_TOKEN, {
            challenge: new Uint8Array(32),
            clientDataJson: new Uint8Array([1]),
            attestationObject: new Uint8Array([2]),
            name: "key",
          }),
      ],
      [
        "removePasskey",
        () => auth.removePasskey(DEFAULT_TOKEN, new Uint8Array([1]), VALID_STEP_UP),
      ],
      [
        "grantPermission",
        () =>
          auth.grantPermission(
            DEFAULT_TOKEN,
            TARGET_ADMIN_ID,
            auth.GRANT_PERMISSION_METHOD,
            { kind: "never" },
            VALID_STEP_UP,
          ),
      ],
      [
        "revokePermission",
        () =>
          auth.revokePermission(
            DEFAULT_TOKEN,
            TARGET_ADMIN_ID,
            auth.GRANT_PERMISSION_METHOD,
            VALID_STEP_UP,
          ),
      ],
    ];

    for (const [name, runMutation] of /** @type {[string, () => Promise<unknown>][]} */ (
      mutations
    )) {
      await auth.whoAmICached(DEFAULT_TOKEN);
      assert.equal(sessions.sessionCache.size, 1, `cache warm before ${name}`);
      await runMutation();
      assert.equal(sessions.sessionCache.size, 0, `${name} must evict token hash`);
    }
  });

  it("evicts on UNAUTHENTICATED or MUST_CHANGE_PASSWORD from any authenticated RPC", async () => {
    await auth.whoAmICached(DEFAULT_TOKEN);
    assert.equal(sessions.sessionCache.size, 1);

    listPasskeysError = { code: status.UNAUTHENTICATED, message: "session revoked" };
    await assert.rejects(auth.listPasskeys(DEFAULT_TOKEN));
    assert.equal(sessions.sessionCache.size, 0);

    listPasskeysError = null;
    await auth.whoAmICached(DEFAULT_TOKEN);
    assert.equal(sessions.sessionCache.size, 1);

    listPasskeysError = {
      code: status.PERMISSION_DENIED,
      message: auth.MUST_CHANGE_PASSWORD_MESSAGE,
    };
    await assert.rejects(auth.listPasskeys(DEFAULT_TOKEN));
    assert.equal(sessions.sessionCache.size, 0);

    listPasskeysError = null;
    await auth.whoAmICached(DEFAULT_TOKEN);
    assert.equal(sessions.sessionCache.size, 1);

    listSecretsError = { code: status.UNAUTHENTICATED, message: "session expired" };
    await assert.rejects(ci.listProjectSecrets(DEFAULT_TOKEN, 7n));
    assert.equal(sessions.sessionCache.size, 0);
  });

  it("reuses the short-TTL cache for sharedSession on read-only requests", async () => {
    const s1 = await noLogin.sharedSession({ useCache: true });
    assert.equal(s1.status, "authenticated");
    assert.equal(whoAmICalls, 1);

    const s2 = await noLogin.sharedSession({ useCache: true });
    assert.equal(s2.status, "authenticated");
    assert.equal(whoAmICalls, 1);

    const s3 = await noLogin.sharedSession({ useCache: false });
    assert.equal(s3.status, "authenticated");
    assert.equal(whoAmICalls, 2);
  });

  it("benchmark: 5-second live polls over 60 seconds dramatically reduce WhoAmI RPCs", async () => {
    const pollTicks = 13; // t = 0s, 5s, 10s, ..., 60s
    const pollIntervalMs = 5_000;
    const ttlMs = sessions.WHOAMI_CACHE_DEFAULT_TTL_MS;

    // Baseline (uncached): every poll invokes live whoAmI.
    let uncachedCalls = 0;
    whoAmICalls = 0;
    for (let tick = 0; tick < pollTicks; tick += 1) {
      const identity = await auth.whoAmI(DEFAULT_TOKEN);
      assert.equal(identity.status, "authenticated");
    }
    uncachedCalls = whoAmICalls;
    assert.equal(uncachedCalls, 13);

    // Cached (20s TTL): simulates 5s __data.json polls over 60s.
    let nowMs = 1_000_000;
    sessions.resetSessionCacheForTesting({ ttlMs, now: () => nowMs });
    whoAmICalls = 0;

    for (let tick = 0; tick < pollTicks; tick += 1) {
      const response = await request("/runs/__data.json");
      assert.equal(response.status, 200);
      nowMs += pollIntervalMs;
    }
    const cachedCalls = whoAmICalls;
    const reductionPct = (((uncachedCalls - cachedCalls) / uncachedCalls) * 100).toFixed(1);
    console.log(
      `[session-cache benchmark] 5s polls over 60s (${pollTicks} ticks, TTL=${ttlMs}ms): ` +
        `before=${uncachedCalls} WhoAmI calls, after=${cachedCalls} WhoAmI calls ` +
        `(${reductionPct}% reduction)`,
    );

    // With 20s TTL across 0..60s at 5s intervals: misses at t=0, 20, 40, 60 => 4 calls.
    assert.equal(cachedCalls, 4);
    assert.ok(cachedCalls < uncachedCalls);
  });
});
