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
/** @type {typeof import("../src/lib/qr").encodeQrSvg} */
let encodeQrSvg;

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
  ({ encodeQrSvg } = await vite.ssrLoadModule("/src/lib/qr.ts"));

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
  });

  it("shows TOTP enabled on load when WhoAmI reports totp_enabled=true", async () => {
    const response = await fetch(`${origin}/admin/totp`, {
      headers: { cookie: `garimpo_session=${SESSION_ON}` },
    });
    assert.equal(response.status, 200);
    const body = await response.text();
    assert.match(body, /TOTP enabled/);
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
    const locals = {
      session: {
        status: "authenticated",
        token: "test-session-token",
        publicId: "01955555-5555-7555-8555-555555555555",
        totpEnabled: false,
      },
    };
    for (const projectId of ["7", "invalid"]) {
      const request = new Request(origin + "/projects?/run", {
        method: "POST",
        body: new URLSearchParams({ projectId, ...values }),
      });
      const result = await actions.run({ locals, request });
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
    assert.match(body, /<input\b(?=[^>]*\bname="branch")(?=[^>]*\bvalue="feat\/mobile")[^>]*>/);
    assert.match(body, /<input\b(?=[^>]*\bname="sha")(?=[^>]*\bvalue="not-a-sha")[^>]*>/);
    assert.match(body, /role="alert"[^>]*>[\s\S]*A commit SHA is 40 hex digits./);
  });
});
