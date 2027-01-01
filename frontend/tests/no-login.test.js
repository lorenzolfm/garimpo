import assert from "node:assert/strict";
import { after, before, beforeEach, describe, it } from "node:test";
import { status } from "@grpc/grpc-js";
import { refused, startFakeGarimpo } from "./fake-garimpo.js";

process.env.GARIMPO_LOGIN = "none";

const slug = "demo";
const adminId = "01a1bb07-9a00-7e5f-8a6b-000000000002";

const project = {
  id: 7n,
  publicId: "01a1bb07-9a00-7e5f-8a6b-000000000007",
  slug,
  githubOwner: "example",
  githubRepo: slug,
  defaultBranch: "main",
  visibility: 2,
  enabled: true,
  mode: 1,
  createdAt: { seconds: 1_700_000_000n, nanos: 0 },
  updatedAt: { seconds: 1_700_000_000n, nanos: 0 },
};

/** @type {Awaited<ReturnType<typeof startFakeGarimpo>>} */
let garimpo;
/** @type {typeof import("../src/lib/server/no-login")} */
let noLogin;
/** @type {typeof import("../src/env")} */
let environment;
/** The session that the server answers to, or null once it ended. */
let live = /** @type {string | null} */ (null);
let opened = 0;
/** @type {{ code: number; message: string } | undefined} */
let refusal;
/** @type {string[]} */
let calls = [];

before(async () => {
  garimpo = await startFakeGarimpo();
  /** @param {string} path */
  const load = (path) => garimpo.vite.ssrLoadModule(path);
  noLogin = /** @type {typeof noLogin} */ (await load("/src/lib/server/no-login.ts"));
  environment = /** @type {typeof environment} */ (await load("/src/env.ts"));
  const { AdminService } = await load("/src/lib/proto/garimpo/admin/v1/admin.ts");
  const { ControlService } = await load("/src/lib/proto/garimpo/v1/control.ts");
  const { ProjectsService } = await load("/src/lib/proto/garimpo/v1/projects.ts");
  const { RunsService } = await load("/src/lib/proto/garimpo/v1/runs.ts");

  /** @param {string[]} authorization */
  const requireLive = (authorization) => {
    if (live === null || authorization[0] !== `Bearer ${live}`) {
      throw refused({ code: status.UNAUTHENTICATED, message: "no session: sign in" });
    }
  };
  garimpo.register(
    AdminService,
    (name, _request, authorization) => {
      calls.push(name);
      if (name === "OpenNoLoginSession") {
        assert.deepEqual(authorization, []);
        if (refusal) throw refused(refusal);
        opened += 1;
        live = `shared-session-${opened}`;
        return { sessionToken: live };
      }
      requireLive(authorization);
      return name === "WhoAmI" ? { publicId: adminId, totpEnabled: false } : {};
    },
    "any",
  );
  garimpo.register(
    ControlService,
    (name, _request, authorization) => {
      calls.push(name);
      if (name.endsWith("ProjectSecrets") || name.endsWith("ProjectSecret")) {
        requireLive(authorization);
      }
      return {};
    },
    "any",
  );
  garimpo.register(
    ProjectsService,
    (name) => {
      assert.equal(name, "GetProject");
      return { project, targets: [] };
    },
    "any",
  );
  garimpo.register(RunsService, () => ({ project }), "any");
});

after(() => garimpo.stop());

beforeEach(() => {
  refusal = undefined;
  calls = [];
});

/**
 * @param {string} path
 * @param {RequestInit} [init]
 */
const visit = (path, init) => fetch(`${garimpo.origin}${path}`, { redirect: "manual", ...init });

describe("pages without a login", () => {
  for (const path of ["/runs", "/schedule", `/projects/${slug}/secrets`, "/admin"]) {
    it(`opens ${path} for a browser without cookies`, async () => {
      const response = await visit(path);
      const body = await response.text();
      assert.equal(response.status, 200, body);
      assert.equal(response.headers.get("set-cookie"), null);
      assert.equal(response.headers.get("x-frame-options"), "DENY");
      assert.equal(response.headers.get("cache-control"), "no-store");
      assert.doesNotMatch(body, /Sign out|shared-session/);
    });
  }

  it("lists the secrets as the admin of the shared session", async () => {
    await visit(`/projects/${slug}/secrets`);
    assert.ok(calls.includes("ListProjectSecrets"), calls.join());
  });

  it("sends /login and /logout on instead of showing them", async () => {
    for (const [path, method, location] of [
      ["/login", "GET", "/"],
      ["/login?next=%2Fschedule", "GET", "/schedule"],
      ["/login?next=https%3A%2F%2Fevil.example", "GET", "/"],
      ["/logout", "POST", "/"],
      ["/login/passkey/begin", "POST", "/"],
    ]) {
      const headers = { accept: "text/html", origin: garimpo.origin };
      const response = await visit(path, { method, headers });
      assert.equal(response.status, 303, path);
      assert.equal(response.headers.get("location"), location, path);
    }
    assert.deepEqual(calls, []);
  });
});

describe("the shared session", () => {
  it("withholds a page if its shared session ended and renews it on retry", async () => {
    assert.equal((await visit("/runs")).status, 200);
    const before = opened;
    live = null;
    const path = `/projects/${slug}/secrets`;
    assert.equal((await visit(path)).status, 503);
    assert.equal((await visit(path)).status, 200);
    assert.equal(opened, before + 1);
  });

  it("opens once for requests that arrive together, and again after it ended", async () => {
    await visit("/admin");
    const before = opened;
    live = null;
    const responses = await Promise.all(Array.from({ length: 5 }, () => visit("/admin")));
    assert.deepEqual(
      responses.map((response) => response.status),
      [200, 200, 200, 200, 200],
    );
    assert.equal(opened, before + 1);
  });

  it("shows an error when the server refuses it, and recovers without a restart", async () => {
    live = null;
    refusal = { code: status.FAILED_PRECONDITION, message: "GARIMPO_LOGIN isn't none" };
    const page = await visit("/runs");
    assert.equal(page.status, 500);
    assert.equal(page.headers.get("location"), null);

    refusal = undefined;
    assert.equal((await visit("/runs")).status, 200);
  });
});

describe("cross-site requests without a login", () => {
  const evil = "https://evil.example";
  const form = { "content-type": "application/x-www-form-urlencoded" };
  const json = { "content-type": "application/json" };

  for (const [name, path, headers] of /** @type {[string, string, Record<string, string>][]} */ ([
    ["a form from another origin", `/projects/${slug}/secrets?/save`, { ...form, origin: evil }],
    ["a form without an origin", "/schedule?/create", form],
    ["a form from an opaque origin", "/runs?/trigger", { ...form, origin: "null" }],
    ["JSON from another origin", "/admin/permissions/grant", { ...json, origin: evil }],
    ["a body without a type", "/admin/passkeys/begin", { origin: evil }],
    ["a form to a page that doesn't exist", "/nowhere", { ...form, origin: evil }],
  ])) {
    it(`refuses ${name}`, async () => {
      const response = await visit(path, { method: "POST", headers, body: "a=b" });
      assert.equal(response.status, 403);
      assert.deepEqual(calls, []);
    });
  }

  it("lets the app's own forms through", async () => {
    const response = await visit(`/projects/${slug}/secrets?/delete`, {
      method: "POST",
      headers: { ...form, origin: garimpo.origin, "sec-fetch-site": "same-origin" },
      body: "projectId=7&secretId=1",
    });
    assert.notEqual(response.status, 403);
    assert.ok(calls.includes("WhoAmI"));
  });

  /** @param {Record<string, string>} headers */
  const reason = (headers, method = "GET") => {
    const url = new URL("https://garimpo.example/runs");
    const request = { method, headers: new Headers({ host: "garimpo.example", ...headers }) };
    return noLogin.foreignRequest(/** @type {Request} */ (request), url);
  };
  const cross = { "sec-fetch-site": "cross-site" };

  it("opens a link from another website, and nothing that it embeds", () => {
    const link = { "sec-fetch-mode": "navigate", "sec-fetch-dest": "document" };
    assert.equal(reason({ ...cross, ...link }), null);
    assert.equal(reason({ "sec-fetch-site": "same-site", ...link }), null);
    assert.match(String(reason({ ...cross, ...link, "sec-fetch-dest": "iframe" })), /Cross-site/);
    assert.match(String(reason({ ...cross, "sec-fetch-mode": "no-cors" })), /Cross-site/);
    assert.match(String(reason({ "sec-fetch-site": "same-site" })), /Cross-site/);
  });

  it("refuses a change that the browser calls cross-site, whatever its origin", () => {
    const origin = "https://garimpo.example";
    assert.equal(reason({ origin, "sec-fetch-site": "same-origin" }, "POST"), null);
    assert.match(String(reason({ origin, ...cross }, "DELETE")), /Cross-site/);
  });

  it("refuses a host name that isn't its own, as a website that rebinds its name sends", () => {
    const own = { "sec-fetch-site": "same-origin" };
    assert.equal(reason(own), null);
    assert.match(String(reason({ ...own, host: "evil.example" })), /https:\/\/garimpo\.example/);
  });
});

describe("GARIMPO_LOGIN", () => {
  /** @param {string | undefined} value */
  const read = async (value) =>
    environment.variables.GARIMPO_LOGIN.schema["~standard"].validate(value);

  it("is required by default", async () => {
    assert.deepEqual(await read(undefined), { value: "required" });
    assert.deepEqual(await read("required"), { value: "required" });
    assert.deepEqual(await read("none"), { value: "none" });
  });

  it("refuses an unknown value", async () => {
    for (const value of ["", "off", "None", "false"]) {
      const result = await read(value);
      assert.ok("issues" in result && result.issues, value);
    }
  });
});
