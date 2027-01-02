import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, beforeEach, describe, it } from "node:test";
import { Server, ServerCredentials, status } from "@grpc/grpc-js";
import { createTestViteServer } from "./vite-server.js";

const token = "test-admin-token";
const slug = "demo";
const projectPublicId = "019c1234-5678-7abc-8def-aaaaaaaaaaaa";
const STORED_PLAINTEXT = "super-secret-plaintext-token-do-not-leak";
const STORED_CIPHERTEXT = "encrypted-ciphertext-bytes-do-not-leak";

const rpc = new Server();
/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {import("node:http").Server} */
let http;
/** @type {string} */
let origin;
/** @type {Record<string, any>} */
let secretsLib;

/**
 * @typedef {{
 *   id: bigint;
 *   projectId: bigint;
 *   name: string;
 *   branchPattern: string;
 *   createdAt: { seconds: bigint; nanos: number };
 *   updatedAt: { seconds: bigint; nanos: number };
 *   plaintext: string;
 *   ciphertext: string;
 * }} StoredSecretRecord
 */

/** @type {StoredSecretRecord[]} */
let storedSecrets = [];
let nextSecretId = 100n;
let nextTimestampSeconds = 1_700_100_000n;
let forceLimitReached = false;
let forceListError = false;
/** @type {any[] | null} */
let listOverride = null;
let getProjectCalls = 0;
let getProjectFuzzingCalls = 0;
let getProjectFuzzSummaryCalls = 0;
/**
 * @type {{
 *   projectId: bigint;
 *   name: string;
 *   branchPattern: string;
 *   plaintextValue: Uint8Array;
 * }[]}
 */
let saveCalls = [];
/** @type {{ projectId: bigint; secretId: bigint }[]} */
let deleteCalls = [];

/**
 * @param {import("@protobuf-ts/runtime-rpc").ServiceType} service
 * @param {Record<string, (call: any, reply?: any) => any>} handlers
 */
function register(service, handlers) {
  /** @type {import("@grpc/grpc-js").ServiceDefinition} */
  const definition = {};
  /** @type {import("@grpc/grpc-js").UntypedServiceImplementation} */
  const implementation = {};
  for (const method of service.methods) {
    const handle = handlers[method.name];
    if (!handle) continue;
    Object.assign(definition, {
      [method.name]: {
        path: `/${service.typeName}/${method.name}`,
        requestStream: false,
        responseStream: false,
        requestDeserialize: (/** @type {Buffer} */ data) => method.I.fromBinary(data),
        responseSerialize: (/** @type {object} */ data) => Buffer.from(method.O.toBinary(data)),
      },
    });
    Object.assign(implementation, {
      [method.name]: (/** @type {any} */ call, /** @type {any} */ reply) => {
        try {
          reply(null, handle(call));
        } catch (error) {
          reply(/** @type {Error} */ (error));
        }
      },
    });
  }
  rpc.addService(definition, implementation);
}

function sampleProject() {
  return {
    id: 7n,
    publicId: projectPublicId,
    slug,
    githubOwner: "lorenzolfm",
    githubRepo: "demo",
    githubRepoId: 90256n,
    installationId: 42n,
    defaultBranch: "main",
    visibility: 2,
    trustedAuthorsOnly: false,
    trustedAuthors: [],
    allowForks: false,
    defaultLabels: ["builder"],
    enabled: true,
    createdAt: { seconds: 1_700_000_000n, nanos: 0 },
    updatedAt: { seconds: 1_700_000_000n, nanos: 0 },
    managedInGit: true,
    mode: 1,
  };
}

/** @param {StoredSecretRecord} item */
function toProtoMeta(item) {
  return {
    id: item.id,
    projectId: item.projectId,
    name: item.name,
    branchPattern: item.branchPattern,
    createdAt: item.createdAt,
    updatedAt: item.updatedAt,
  };
}

/**
 * @param {string} path
 * @param {Record<string, string>} fields
 */
async function postForm(path, fields) {
  const body = new URLSearchParams({ projectId: "7", ...fields });
  return fetch(`${origin}${path}`, {
    method: "POST",
    headers: {
      cookie: `garimpo_session=${token}`,
      origin,
      accept: "application/json",
      "content-type": "application/x-www-form-urlencoded",
    },
    body,
    redirect: "manual",
  });
}

before(async () => {
  const port = await new Promise((resolve, reject) => {
    rpc.bindAsync("127.0.0.1:0", ServerCredentials.createInsecure(), (error, bound) => {
      if (error) reject(error);
      else resolve(bound);
    });
  });
  process.env.GARIMPO_GRPC_URL = process.env.GARIMPO_ADMIN_GRPC_URL = `127.0.0.1:${port}`;
  vite = await createTestViteServer();
  secretsLib = await vite.ssrLoadModule("/src/lib/secrets.ts");
  const { AdminService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/admin/v1/admin.ts");
  const { ControlService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts");
  const { ProjectsService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/projects.ts");
  const { RunsService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/runs.ts");

  register(AdminService, {
    WhoAmI: ({ metadata }) => {
      assert.deepEqual(metadata.get("authorization"), [`Bearer ${token}`]);
      return { publicId: "admin" };
    },
  });

  register(ProjectsService, {
    GetProject: ({ request }) => {
      getProjectCalls += 1;
      if (request.lookup.oneofKind !== "slug" || request.lookup.slug !== slug) {
        throw Object.assign(new Error("project not found"), { code: status.NOT_FOUND });
      }
      return {
        project: sampleProject(),
        targets: [],
      };
    },
  });

  register(RunsService, {
    GetProjectFuzzing: ({ request }) => {
      getProjectFuzzingCalls += 1;
      if (request.lookup.oneofKind !== "slug" || request.lookup.slug !== slug) {
        throw Object.assign(new Error("project not found"), { code: status.NOT_FOUND });
      }
      return {
        project: sampleProject(),
        targets: [],
        unacknowledgedCrashes: [],
        acknowledgedCrashes: [],
      };
    },

    GetProjectFuzzSummary: ({ request }) => {
      getProjectFuzzSummaryCalls += 1;
      if (request.lookup.oneofKind !== "slug" || request.lookup.slug !== slug) {
        throw Object.assign(new Error("project not found"), { code: status.NOT_FOUND });
      }
      return {
        project: sampleProject(),
        fuzzTargetCount: 0,
        unacknowledgedCrashGroupCount: 0,
      };
    },
  });

  register(ControlService, {
    ListProjectSecrets: ({ metadata, request }) => {
      assert.deepEqual(metadata.get("authorization"), [`Bearer ${token}`]);
      if (forceListError) {
        throw Object.assign(new Error("backend unavailable"), {
          code: status.UNAVAILABLE,
          details: "backend unavailable",
        });
      }
      if (listOverride !== null) {
        return { secrets: listOverride };
      }
      if (request.projectId !== 7n) {
        throw Object.assign(new Error("project not found"), { code: status.NOT_FOUND });
      }
      const secrets = storedSecrets
        .filter((item) => item.projectId === request.projectId)
        .sort(
          (a, b) =>
            a.name.localeCompare(b.name) ||
            a.branchPattern.localeCompare(b.branchPattern) ||
            Number(a.id - b.id),
        )
        .map(toProtoMeta);
      return { secrets };
    },

    SaveProjectSecret: ({ metadata, request: { secret: request, mode } }) => {
      assert.deepEqual(metadata.get("authorization"), [`Bearer ${token}`]);
      saveCalls.push({
        projectId: request.projectId,
        name: request.name,
        branchPattern: request.branchPattern,
        plaintextValue: request.plaintextValue,
      });
      if (request.projectId !== 7n) {
        throw Object.assign(new Error("project not found"), { code: status.NOT_FOUND });
      }
      const existing = storedSecrets.find(
        (item) =>
          item.projectId === request.projectId &&
          item.name === request.name &&
          item.branchPattern === request.branchPattern,
      );
      if (mode.oneofKind === "rotateId") {
        if (!existing || existing.id !== mode.rotateId) {
          throw Object.assign(new Error("stale rotation"), { code: status.NOT_FOUND });
        }
        nextTimestampSeconds += 60n;
        existing.updatedAt = { seconds: nextTimestampSeconds, nanos: 0 };
        existing.plaintext = Buffer.from(request.plaintextValue).toString("utf8");
        return { secret: toProtoMeta(existing) };
      }
      assert.equal(mode.oneofKind, "create");
      if (existing) {
        throw Object.assign(new Error("duplicate secret"), { code: status.ALREADY_EXISTS });
      }
      if (forceLimitReached) {
        throw Object.assign(new Error("project reached maximum secret count"), {
          code: status.RESOURCE_EXHAUSTED,
          details: "project reached maximum secret count",
        });
      }
      nextSecretId += 1n;
      nextTimestampSeconds += 60n;
      const created = {
        id: nextSecretId,
        projectId: request.projectId,
        name: request.name,
        branchPattern: request.branchPattern,
        createdAt: { seconds: nextTimestampSeconds, nanos: 0 },
        updatedAt: { seconds: nextTimestampSeconds, nanos: 0 },
        plaintext: Buffer.from(request.plaintextValue).toString("utf8"),
        ciphertext: STORED_CIPHERTEXT,
      };
      storedSecrets.push(created);
      return { secret: toProtoMeta(created) };
    },

    DeleteProjectSecret: ({ metadata, request }) => {
      assert.deepEqual(metadata.get("authorization"), [`Bearer ${token}`]);
      deleteCalls.push({ projectId: request.projectId, secretId: request.secretId });
      const index = storedSecrets.findIndex(
        (item) => item.projectId === request.projectId && item.id === request.secretId,
      );
      if (index === -1) {
        throw Object.assign(new Error("project secret not found"), {
          code: status.NOT_FOUND,
          details: "project secret not found",
        });
      }
      storedSecrets.splice(index, 1);
      return {};
    },
  });

  http = createHttpServer(vite.middlewares);
  http.listen(0, "127.0.0.1");
  await once(http, "listening");
  const address = /** @type {import("node:net").AddressInfo} */ (http.address());
  origin = `http://127.0.0.1:${address.port}`;
});

beforeEach(() => {
  storedSecrets = [
    {
      id: 11n,
      projectId: 7n,
      name: "DEPLOY_TOKEN",
      branchPattern: "refs/heads/main",
      createdAt: { seconds: 1_700_000_000n, nanos: 0 },
      updatedAt: { seconds: 1_700_050_000n, nanos: 0 },
      plaintext: STORED_PLAINTEXT,
      ciphertext: STORED_CIPHERTEXT,
    },
    {
      id: 12n,
      projectId: 7n,
      name: "RELEASE_KEY",
      branchPattern: "refs/tags/v*",
      createdAt: { seconds: 1_700_001_000n, nanos: 0 },
      updatedAt: { seconds: 1_700_060_000n, nanos: 0 },
      plaintext: "another-secret-value-never-exposed",
      ciphertext: STORED_CIPHERTEXT,
    },
  ];
  nextSecretId = 100n;
  nextTimestampSeconds = 1_700_100_000n;
  forceLimitReached = false;
  forceListError = false;
  listOverride = null;
  getProjectCalls = 0;
  getProjectFuzzingCalls = 0;
  getProjectFuzzSummaryCalls = 0;
  saveCalls = [];
  deleteCalls = [];
});

after(async () => {
  http?.closeAllConnections();
  http?.close();
  await vite?.close();
  rpc.forceShutdown();
});

describe("secrets validation parity", () => {
  it("validates secret names against ^[A-Z][A-Z0-9_]{0,63}$", () => {
    assert.deepEqual(secretsLib.validateSecretName("DEPLOY_TOKEN"), {
      ok: true,
      value: "DEPLOY_TOKEN",
    });
    assert.deepEqual(secretsLib.validateSecretName("A"), { ok: true, value: "A" });
    assert.deepEqual(secretsLib.validateSecretName("A".repeat(64)), {
      ok: true,
      value: "A".repeat(64),
    });

    for (const invalid of [
      "",
      "   ",
      "deploy_token",
      "1TOKEN",
      "_TOKEN",
      "BAD-NAME",
      "A".repeat(65),
    ]) {
      assert.equal(secretsLib.validateSecretName(invalid).ok, false, `expected ${invalid} to fail`);
    }
  });

  it("validates branch patterns and rejects refs/pull/", () => {
    for (const valid of ["refs/heads/main", "refs/heads/release/*", "refs/tags/v*"]) {
      assert.deepEqual(secretsLib.validateBranchPattern(valid), { ok: true, value: valid });
    }

    const pullResult = secretsLib.validateBranchPattern("refs/pull/42/head");
    assert.equal(pullResult.ok, false);
    assert.match(pullResult.error, /Pull requests never receive project secrets/);

    for (const invalid of [
      "",
      "main",
      "refs/heads/",
      "refs/tags/",
      "refs/heads/main/",
      "refs/heads/a..b",
      "refs/heads/a//b",
      "refs/heads/bad space",
      `refs/heads/${"a".repeat(241)}`,
    ]) {
      assert.equal(
        secretsLib.validateBranchPattern(invalid).ok,
        false,
        `expected ${invalid} to fail`,
      );
    }
  });

  it("enforces non-empty and 65,536-byte UTF-8 plaintext limit", () => {
    assert.equal(secretsLib.validateSecretValue("").ok, false);
    assert.equal(secretsLib.secretByteLength("é".repeat(32_768)), 65_536);
    assert.equal(secretsLib.secretByteLength("é".repeat(32_769)), null);
    assert.equal(secretsLib.secretByteLength("a".repeat(65_537)), null);
    const exactLimit = "a".repeat(65_536);
    const exactResult = secretsLib.validateSecretValue(exactLimit);
    assert.equal(exactResult.ok, true);
    assert.equal(exactResult.value.length, 65_536);

    assert.equal(secretsLib.validateSecretValue("a".repeat(65_537)).ok, false);
    assert.equal(secretsLib.validateSecretValue("é".repeat(32_769)).ok, false);
  });

  it("scopes defaults to a literal branch and parses strict form modes", () => {
    assert.equal(secretsLib.defaultBranchPatternFor("main"), "refs/heads/main");
    assert.equal(
      secretsLib.defaultBranchPatternFor("refs/heads/main"),
      "refs/heads/refs/heads/main",
    );
    assert.equal(secretsLib.defaultBranchPatternFor("refs/tags/v*"), "");
    assert.equal(secretsLib.defaultBranchPatternFor("refs/tags/v1"), "refs/heads/refs/tags/v1");
    assert.equal(secretsLib.defaultBranchPatternFor("bad branch"), "");
    assert.equal(secretsLib.defaultBranchPatternFor("   "), "");

    assert.equal(secretsLib.parseSecretFormMode("create"), "create");
    assert.equal(secretsLib.parseSecretFormMode("rotate"), "rotate");
    assert.equal(secretsLib.parseSecretFormMode("delete"), null);
    assert.equal(secretsLib.parseSecretFormMode(""), null);
    assert.equal(secretsLib.parseSecretFormMode(null), null);

    assert.equal(
      secretsLib.firstInvalidSecretControlId({ value: "empty", name: "bad" }, "create"),
      "secret-name",
    );
    assert.equal(
      secretsLib.firstSecretFieldError({ value: "empty", name: "bad" }, "create"),
      "bad",
    );
    assert.equal(
      secretsLib.firstInvalidSecretControlId({ branchPattern: "bad", value: "empty" }, "create"),
      "secret-branch-pattern",
    );
    assert.equal(
      secretsLib.firstSecretFieldError({ branchPattern: "bad", value: "empty" }, "create"),
      "bad",
    );
    assert.equal(
      secretsLib.firstInvalidSecretControlId({ name: "bad", value: "empty" }, "rotate"),
      "secret-value",
    );
    assert.equal(
      secretsLib.firstSecretFieldError({ name: "bad", value: "empty" }, "rotate"),
      "empty",
    );
    assert.equal(secretsLib.firstSecretFieldError({ name: "bad" }, "rotate"), "bad");
    assert.equal(secretsLib.firstInvalidSecretControlId(undefined, "create"), null);
    assert.equal(secretsLib.firstSecretFieldError(undefined, "create"), undefined);
    assert.throws(
      () => secretsLib.firstInvalidSecretControlId({ value: "   " }, "create"),
      /fieldErrors\.value must be a non-empty string/,
    );
    assert.throws(
      () => secretsLib.firstSecretFieldError(/** @type {any} */ ({ extra: "bad" }), "create"),
      /unknown SecretFieldName: extra/,
    );
  });
});

describe("/projects/[slug]/secrets route", () => {
  it("renders active Secrets tab, lists metadata only, and never leaks secrets", async () => {
    const response = await fetch(`${origin}/projects/${slug}/secrets`, {
      headers: { cookie: `garimpo_session=${token}` },
    });
    assert.equal(response.status, 200);
    const html = await response.text();

    assert.match(
      html,
      /<a[^>]*href="\/projects\/demo\/secrets"[^>]*aria-current="page"[^>]*>\s*Secrets\s*<\/a>/,
    );
    assert.match(html, /2 \/ 128 secrets/);
    assert.equal(html.includes('role="status"'), false);
    assert.match(html, /<details(?![^>]*\bopen\b)[^>]*>/);
    assert.match(html, /<summary[^>]*\bmin-h-11\b[^>]*\bsm:min-h-9\b/);
    assert.match(html, /Write-only secrets and branch matching/);
    assert.match(html, /DEPLOY_TOKEN/);
    assert.match(html, /refs\/heads\/main/);
    assert.match(html, /RELEASE_KEY/);
    assert.match(html, /refs\/tags\/v\*/);
    assert.match(html, /Pull requests never receive project secrets/);
    assert.match(html, /most specific matching branch pattern wins at\s+deploy time/);
    assert.match(html, /Linux workers started with[\s\S]*--label deploy/);
    assert.match(html, /href="\/machines\?pair=1&amp;preset=deploy"/);

    assert.equal(html.includes(STORED_PLAINTEXT), false);
    assert.equal(html.includes(STORED_CIPHERTEXT), false);
    assert.equal(html.includes("another-secret-value-never-exposed"), false);
    assert.match(html, /aria-label="Rotate secret DEPLOY_TOKEN for refs\/heads\/main"/);
    assert.match(html, /aria-label="Rotate secret RELEASE_KEY for refs\/tags\/v\*"/);

    const dataResponse = await fetch(`${origin}/projects/${slug}/secrets/__data.json`, {
      headers: { cookie: `garimpo_session=${token}` },
    });
    assert.equal(dataResponse.status, 200);
    const dataText = await dataResponse.text();
    assert.equal(dataText.includes(STORED_PLAINTEXT), false);
    assert.equal(dataText.includes(STORED_CIPHERTEXT), false);
    assert.equal(dataText.includes("ciphertext"), false);
  });

  it("renders empty state when project has no secrets", async () => {
    storedSecrets = [];
    const response = await fetch(`${origin}/projects/${slug}/secrets`, {
      headers: { cookie: `garimpo_session=${token}` },
    });
    assert.equal(response.status, 200);
    const html = await response.text();
    assert.match(html, /0 \/ 128 secrets/);
    assert.match(html, /No secrets configured yet/);
    assert.match(html, /Add first secret/);
  });

  it("creates and rotates secrets without echoing plaintext or duplicating rows", async () => {
    const submittedValue = "brand-new-deploy-token-999";
    const createResponse = await postForm(`/projects/${slug}/secrets?/save`, {
      mode: "create",
      name: "NPM_TOKEN",
      branchPattern: "refs/heads/release/*",
      value: submittedValue,
    });
    assert.equal(createResponse.status, 200);
    const createBody = await createResponse.text();
    assert.equal(createBody.includes(submittedValue), false);
    assert.match(createBody, /NPM_TOKEN/);
    assert.equal(saveCalls.length, 1);
    assert.equal(Buffer.from(saveCalls[0].plaintextValue).toString("utf8"), submittedValue);
    assert.equal(storedSecrets.length, 3);

    const rotatedValue = "rotated-deploy-token-value-777";
    const rotateResponse = await postForm(`/projects/${slug}/secrets?/save`, {
      mode: "rotate",
      secretId: "11",
      name: "DEPLOY_TOKEN",
      branchPattern: "refs/heads/main",
      value: rotatedValue,
    });
    assert.equal(rotateResponse.status, 200);
    const rotateBody = await rotateResponse.text();
    assert.equal(rotateBody.includes(rotatedValue), false);
    assert.equal(storedSecrets.length, 3);
    const rotatedRecord = storedSecrets.find((item) => item.name === "DEPLOY_TOKEN");
    assert.ok(rotatedRecord);
    assert.equal(rotatedRecord.id, 11n);
    assert.equal(rotatedRecord.plaintext, rotatedValue);
  });

  it("rejects duplicate creates, stale rotations and changed projects", async () => {
    const path = `/projects/${slug}/secrets?/save`;
    const fields = {
      name: "DEPLOY_TOKEN",
      branchPattern: "refs/heads/main",
      value: "uncommitted-secret",
    };
    const duplicate = await postForm(path, { ...fields, mode: "create" });
    assert.equal(duplicate.status, 409);
    const body = await duplicate.text();
    assert.match(body, /Use Rotate/);
    assert.equal(body.includes(fields.value), false);

    const stale = await postForm(path, { ...fields, mode: "rotate", secretId: "999" });
    assert.equal(stale.status, 404);
    assert.equal((await stale.text()).includes(fields.value), false);
    assert.equal(storedSecrets[0].plaintext, STORED_PLAINTEXT);
    assert.equal(storedSecrets.length, 2);
    assert.equal(saveCalls.length, 2);

    const missing = await postForm(path, { ...fields, mode: "rotate" });
    assert.equal(missing.status, 400);
    const ambiguous = await postForm(path, { ...fields, mode: "create", secretId: "11" });
    assert.equal(ambiguous.status, 400);
    const changed = await postForm(path, { ...fields, mode: "create", projectId: "8" });
    assert.equal(changed.status, 409);
    const wrongDelete = await postForm(`/projects/${slug}/secrets?/delete`, {
      projectId: "8",
      secretId: "11",
    });
    assert.equal(wrongDelete.status, 409);
    assert.equal(saveCalls.length, 2);
    assert.deepEqual(deleteCalls, []);
  });

  it("requires an authenticated session before reading or changing secrets", async () => {
    for (const action of ["", "?/save", "?/delete"]) {
      const response = await fetch(`${origin}/projects/${slug}/secrets${action}`, {
        method: action ? "POST" : "GET",
        headers: { origin, accept: "text/html" },
        body: action ? new URLSearchParams({ projectId: "7", secretId: "11" }) : undefined,
        redirect: "manual",
      });
      assert.equal(response.status, 303);
      assert.match(response.headers.get("location") ?? "", /^\/login/);
    }
    const enhanced = await fetch(`${origin}/projects/${slug}/secrets?/save`, {
      method: "POST",
      headers: { origin, accept: "application/json", "x-sveltekit-action": "true" },
      body: new URLSearchParams({ projectId: "7", mode: "create" }),
      redirect: "manual",
    });
    const redirect = await enhanced.json();
    assert.equal(redirect.type, "redirect");
    assert.equal(redirect.status, 303);
    assert.match(redirect.location, /^\/login/);
    assert.equal(getProjectCalls, 0);
    assert.equal(getProjectFuzzingCalls, 0);
    assert.equal(getProjectFuzzSummaryCalls, 0);
    assert.deepEqual(saveCalls, []);
    assert.deepEqual(deleteCalls, []);
  });

  it("rejects invalid inputs and quota limit without echoing plaintext", async () => {
    const canaryValue = "do-not-echo-this-canary-secret";
    const invalidNameRes = await postForm(`/projects/${slug}/secrets?/save`, {
      mode: "create",
      name: "bad-name",
      branchPattern: "refs/heads/main",
      value: canaryValue,
    });
    assert.equal(invalidNameRes.status, 400);
    const invalidNameBody = await invalidNameRes.text();
    assert.match(invalidNameBody, /Secret name must match/);
    assert.equal(invalidNameBody.includes(canaryValue), false);

    const pullRes = await postForm(`/projects/${slug}/secrets?/save`, {
      mode: "create",
      name: "PR_TOKEN",
      branchPattern: "refs/pull/1/head",
      value: canaryValue,
    });
    assert.equal(pullRes.status, 400);
    const pullBody = await pullRes.text();
    assert.match(pullBody, /Pull requests never receive project secrets/);
    assert.equal(pullBody.includes(canaryValue), false);

    const emptyRes = await postForm(`/projects/${slug}/secrets?/save`, {
      mode: "create",
      name: "EMPTY_SECRET",
      branchPattern: "refs/heads/main",
      value: "",
    });
    assert.equal(emptyRes.status, 400);
    assert.match(await emptyRes.text(), /must not be empty/);

    const oversizedRes = await postForm(`/projects/${slug}/secrets?/save`, {
      mode: "create",
      name: "BIG_SECRET",
      branchPattern: "refs/heads/main",
      value: "x".repeat(65_537),
    });
    assert.equal(oversizedRes.status, 400);
    const oversizedBody = await oversizedRes.text();
    assert.match(oversizedBody, /65,536 bytes/);
    assert.equal(oversizedBody.includes("x".repeat(128)), false);

    assert.equal(saveCalls.length, 0);
    assert.equal(storedSecrets.length, 2);

    forceLimitReached = true;
    const limitRes = await postForm(`/projects/${slug}/secrets?/save`, {
      mode: "create",
      name: "OVER_LIMIT",
      branchPattern: "refs/heads/main",
      value: canaryValue,
    });
    assert.equal(limitRes.status, 409);
    const limitBody = await limitRes.text();
    assert.match(limitBody, /maximum of 128 secrets/);
    assert.equal(limitBody.includes(canaryValue), false);
    assert.equal(storedSecrets.length, 2);
  });

  it("deletes a secret and returns 404 when secret does not exist", async () => {
    const deleteRes = await postForm(`/projects/${slug}/secrets?/delete`, {
      secretId: "11",
      secretName: "DEPLOY_TOKEN",
    });
    assert.equal(deleteRes.status, 200);
    assert.deepEqual(deleteCalls, [{ projectId: 7n, secretId: 11n }]);
    assert.equal(storedSecrets.length, 1);
    assert.equal(getProjectCalls, 1);
    assert.equal(getProjectFuzzingCalls, 0);
    assert.equal(getProjectFuzzSummaryCalls, 0);

    const missingRes = await postForm(`/projects/${slug}/secrets?/delete`, {
      secretId: "11",
      secretName: "DEPLOY_TOKEN",
    });
    assert.equal(missingRes.status, 404);
    assert.match(await missingRes.text(), /Secret not found/);
  });

  it("rejects invalid mode and does not reflect unvalidated secretName on delete", async () => {
    const badModeRes = await postForm(`/projects/${slug}/secrets?/save`, {
      mode: "bogus",
      name: "NPM_TOKEN",
      branchPattern: "refs/heads/main",
      value: "canary-never-echoed",
    });
    assert.equal(badModeRes.status, 400);
    const badModeBody = await badModeRes.text();
    assert.match(badModeBody, /Invalid secret form mode/);
    assert.equal(badModeBody.includes("canary-never-echoed"), false);
    assert.equal(saveCalls.length, 0);

    const spoofedDeleteRes = await postForm(`/projects/${slug}/secrets?/delete`, {
      secretId: "12",
      secretName: "<spoofed arbitrary text>",
    });
    assert.equal(spoofedDeleteRes.status, 200);
    const spoofedBody = await spoofedDeleteRes.text();
    assert.equal(spoofedBody.includes("spoofed arbitrary text"), false);
  });

  it("omits secret quota badge when ListProjectSecrets fails or returns corrupt data", async () => {
    forceListError = true;
    const errorRes = await fetch(`${origin}/projects/${slug}/secrets`, {
      headers: { cookie: `garimpo_session=${token}` },
    });
    assert.equal(errorRes.status, 200);
    const errorHtml = await errorRes.text();
    assert.equal(errorHtml.includes("0 / 128 secrets"), false);
    assert.equal(errorHtml.includes("No secrets configured yet"), false);
    assert.match(errorHtml, /Control plane is temporarily unavailable/);

    forceListError = false;
    listOverride = [
      {
        id: 50n,
        projectId: 999n,
        name: "WRONG_PROJECT",
        branchPattern: "refs/heads/main",
        createdAt: { seconds: 1_700_000_000n, nanos: 0 },
        updatedAt: { seconds: 1_700_000_000n, nanos: 0 },
      },
    ];
    const crossProjectRes = await fetch(`${origin}/projects/${slug}/secrets`, {
      headers: { cookie: `garimpo_session=${token}` },
    });
    assert.equal(crossProjectRes.status, 200);
    const crossProjectHtml = await crossProjectRes.text();
    assert.equal(crossProjectHtml.includes("WRONG_PROJECT"), false);
    assert.equal(crossProjectHtml.includes("0 / 128 secrets"), false);
    assert.match(crossProjectHtml, /An unexpected error occurred/);
  });

  it("preserves rotate form identity on SSR failure without echoing plaintext", async () => {
    const ssrRes = await fetch(`${origin}/projects/${slug}/secrets?/save`, {
      method: "POST",
      headers: {
        cookie: `garimpo_session=${token}`,
        origin,
        accept: "text/html",
        "content-type": "application/x-www-form-urlencoded",
      },
      body: new URLSearchParams({
        mode: "rotate",
        projectId: "7",
        secretId: "11",
        name: "DEPLOY_TOKEN",
        branchPattern: "refs/heads/main",
        value: "",
      }),
      redirect: "manual",
    });
    assert.equal(ssrRes.status, 400);
    const html = await ssrRes.text();
    assert.match(html, /Rotate secret DEPLOY_TOKEN/);
    assert.match(html, /name="secretId" value="11"/);
    assert.match(html, /name="projectId" value="7"/);
    assert.match(html, /name="name" value="DEPLOY_TOKEN"/);
    assert.match(html, /name="branchPattern" value="refs\/heads\/main"/);
    assert.match(html, /Secret value must not be empty/);
    assert.match(
      html,
      new RegExp(
        '<textarea[^>]*id="secret-value"[^>]*aria-invalid="true"' +
          '[^>]*aria-describedby="secret-value-error secret-value-hint secret-value-bytes"',
      ),
    );
    assert.match(html, /<p id="secret-value-error"[^>]*>/);
  });

  it("renders per-field ARIA errors on invalid create and links Add secret at limit", async () => {
    const invalidRes = await fetch(`${origin}/projects/${slug}/secrets?/save`, {
      method: "POST",
      headers: {
        cookie: `garimpo_session=${token}`,
        origin,
        accept: "text/html",
        "content-type": "application/x-www-form-urlencoded",
      },
      body: new URLSearchParams({
        mode: "create",
        projectId: "7",
        name: "bad-name",
        branchPattern: "main",
        value: "",
      }),
      redirect: "manual",
    });
    assert.equal(invalidRes.status, 400);
    const invalidHtml = await invalidRes.text();
    assert.match(
      invalidHtml,
      new RegExp(
        '<input[^>]*id="secret-name"[^>]*aria-invalid="true"' +
          '[^>]*aria-describedby="secret-name-error secret-name-hint"',
      ),
    );
    assert.match(invalidHtml, /<p id="secret-name-error"[^>]*>/);
    assert.match(
      invalidHtml,
      new RegExp(
        '<input[^>]*id="secret-branch-pattern"[^>]*aria-invalid="true"' +
          '[^>]*aria-describedby="secret-branch-pattern-error secret-branch-pattern-hint"',
      ),
    );
    assert.match(invalidHtml, /<p id="secret-branch-pattern-error"[^>]*>/);
    assert.match(
      invalidHtml,
      new RegExp(
        '<textarea[^>]*id="secret-value"[^>]*aria-invalid="true"' +
          '[^>]*aria-describedby="secret-value-error secret-value-hint secret-value-bytes"',
      ),
    );

    const dupRes = await fetch(`${origin}/projects/${slug}/secrets?/save`, {
      method: "POST",
      headers: {
        cookie: `garimpo_session=${token}`,
        origin,
        accept: "text/html",
        "content-type": "application/x-www-form-urlencoded",
      },
      body: new URLSearchParams({
        mode: "create",
        projectId: "7",
        name: "DEPLOY_TOKEN",
        branchPattern: "refs/heads/main",
        value: "non-empty-secret",
      }),
      redirect: "manual",
    });
    assert.equal(dupRes.status, 409);
    const dupHtml = await dupRes.text();
    assert.match(dupHtml, /<input[^>]*id="secret-name"[^>]*aria-invalid="true"/);
    assert.match(dupHtml, /<p id="secret-name-error"[^>]*>[^<]*Use Rotate/);

    listOverride = Array.from({ length: 128 }, (_, index) => ({
      id: BigInt(index + 1),
      projectId: 7n,
      name: `SECRET_${index}`,
      branchPattern: "refs/heads/main",
      createdAt: { seconds: 1_700_000_000n, nanos: 0 },
      updatedAt: { seconds: 1_700_000_000n, nanos: 0 },
    }));
    const limitPage = await fetch(`${origin}/projects/${slug}/secrets`, {
      headers: { cookie: `garimpo_session=${token}` },
    });
    assert.equal(limitPage.status, 200);
    const limitHtml = await limitPage.text();
    assert.match(limitHtml, /id="secrets-limit-banner"/);
    assert.match(
      limitHtml,
      new RegExp(
        '<button(?=\\s)(?=[^>]*\\bdisabled\\b)(?=[^>]*aria-describedby="secrets-limit-banner")' +
          "[^>]*>[\\s\\S]*?Add secret[\\s\\S]*?</button>",
      ),
    );
  });
});
