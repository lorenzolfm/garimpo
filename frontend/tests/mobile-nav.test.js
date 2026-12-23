import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, describe, it } from "node:test";
import { Server, ServerCredentials } from "@grpc/grpc-js";
import { createServer } from "vite";

const AUTH_TOKEN = "test-authenticated-token";
const PASSWORD_CHANGE_TOKEN = "test-password-change-token";
const PUBLIC_ID = "admin-test";
const MUST_CHANGE_PASSWORD_DETAILS =
  "the password is the one the admin was made with: change it first";

/** WhoAmIResponse { string public_id = 1; } encoded by hand. */
function encodeWhoAmIResponse(/** @type {string} */ publicId) {
  const bytes = Buffer.from(publicId, "utf8");
  assert.ok(bytes.length > 0, "publicId must be non-empty");
  assert.ok(bytes.length < 128, "a one-byte varint length covers test public ids");
  return Buffer.concat([Buffer.from([0x0a, bytes.length]), bytes]);
}

/** @type {import("@grpc/grpc-js").Server | undefined} */
let adminService;
/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {import("node:http").Server | undefined} */
let http;
/** @type {string} */
let origin;

before(async () => {
  const server = new Server();
  adminService = server;
  server.addService(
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
        if (authorization === `Bearer ${AUTH_TOKEN}`) {
          callback(null, encodeWhoAmIResponse(PUBLIC_ID));
          return;
        }
        if (authorization === `Bearer ${PASSWORD_CHANGE_TOKEN}`) {
          callback({ code: 7, details: MUST_CHANGE_PASSWORD_DETAILS });
          return;
        }
        callback({ code: 16, details: "no session" });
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

/** @param {string} path @param {string} [token] */
const fetchWithToken = (path, token) =>
  fetch(`${origin}${path}`, token ? { headers: { cookie: `garimpo_session=${token}` } } : {});

describe("responsive header layout", () => {
  it("renders mobile menu toggle and hides desktop nav below lg when authenticated", async () => {
    const response = await fetchWithToken("/no-such-page", AUTH_TOKEN);
    const body = await response.text();
    assert.equal(response.status, 404);

    // Control plane badge is visible on sm..md, and gives its room to the nav from lg up:
    const badge = body.match(/<span[^>]*class="([^"]*)"[^>]*>\s*control plane\s*<\/span>/);
    assert.ok(badge);
    const shown = badge[1].split(/\s+/).filter((name) => /(^|:)(hidden|inline-flex)$/.test(name));
    assert.deepEqual(shown, ["hidden", "sm:inline-flex", "lg:hidden"]);

    // Desktop nav + quick-jump trigger + Sign out container is hidden below lg and has min-w-0:
    assert.match(
      body,
      new RegExp(
        '<div[^>]*class="[^"]*\\bhidden\\b[^"]*\\bmin-w-0\\b[^"]*\\blg:flex\\b[^"]*"[^>]*>' +
          '\\s*<nav aria-label="Primary"',
      ),
    );
    assert.match(body, /aria-label="Quick jump to section"/);

    // Desktop primary nav renders seven inline links plus the More menu button (closed in SSR)
    const primaryNavMatch = body.match(/<nav aria-label="Primary"[^>]*>([\s\S]*?)<\/nav>/);
    assert.ok(primaryNavMatch, "expected Primary nav landmark");
    const primaryLinks = [...primaryNavMatch[1].matchAll(/<a\b[^>]*href="([^"]+)"/g)].map(
      (m) => m[1],
    );
    assert.deepEqual(primaryLinks, [
      "/",
      "/inbox",
      "/projects",
      "/machines",
      "/runs",
      "/schedule",
      "/insights",
    ]);
    assert.match(
      primaryNavMatch[1],
      new RegExp(
        [
          '<button[^>]*id="desktop-more-menu-button"',
          '[^>]*aria-haspopup="menu"',
          '[^>]*aria-expanded="false"',
          "[^>]*>\\s*<span>More</span>",
        ].join(""),
      ),
    );
    assert.doesNotMatch(
      primaryNavMatch[1],
      /<button[^>]*id="desktop-more-menu-button"[^>]*data-active="true"/,
    );
    assert.doesNotMatch(body, /(?:id|aria-controls)="desktop-more-menu"/);

    // Desktop utility cluster includes compact ? shortcut help trigger
    assert.match(
      body,
      new RegExp(
        [
          '<button[^>]*aria-label="Keyboard shortcuts"',
          '[^>]*aria-keyshortcuts="\\?"',
          '[^>]*aria-haspopup="dialog"',
          '[^>]*aria-expanded="false"',
        ].join(""),
      ),
    );

    // Mobile header renders a 44x44 Quick Jump button beside the mobile menu toggle
    assert.match(
      body,
      new RegExp(
        [
          '<button[^>]*aria-label="Quick jump to section"',
          '[^>]*aria-haspopup="dialog"',
          '[^>]*class="[^"]*\\bmin-h-11\\b[^"]*\\bmin-w-11\\b[^"]*"',
        ].join(""),
      ),
    );

    // Main content shares px-4 sm:px-6 lg:px-8 gutters with header
    assert.match(
      body,
      /<main[^>]*id="main-content"[^>]*class="[^"]*\bpx-4\b[^"]*\bsm:px-6\b[^"]*\blg:px-8\b[^"]*"/,
    );

    // Mobile toggle button renders with 44x44px size, ARIA attributes, lg:hidden, and an icon
    // that the shared Button padding can't squash
    assert.match(
      body,
      new RegExp(
        [
          '<button[^>]*type="button"',
          '[^>]*aria-expanded="false"',
          '[^>]*aria-controls="mobile-primary-nav"',
          '[^>]*aria-label="Open navigation menu"',
          '[^>]*class="[^"]*\\bh-11\\b[^"]*\\bw-11\\b[^"]*\\blg:hidden\\b[^"]*"',
          '[^>]*>(?:\\s|<!--.*?-->)*<svg[^>]*class="[^"]*\\bw-5 shrink-0\\b[^"]*"',
        ].join(""),
      ),
    );

    // Disclosure panel and shortcut dialogs are closed by default in SSR
    assert.doesNotMatch(body, /id="mobile-primary-nav"/);
    assert.doesNotMatch(body, /id="quick-jump-dialog"/);
    assert.doesNotMatch(body, /id="shortcut-help-dialog"/);
    assert.doesNotMatch(body, /Password change required/);
  });

  it("marks the active admin section once and highlights More for secondary routes", async () => {
    const response = await fetchWithToken("/admin/password", AUTH_TOKEN);
    const body = await response.text();
    assert.equal(response.status, 200);
    assert.match(body, /<h1\b[^>]*>\s*Change Password\s*<\/h1>/);
    assert.equal(body.match(/aria-label="Admin sections"/g)?.length, 1);
    assert.match(body, /<a[^>]*href="\/admin\/password"[^>]*aria-current="page"/);
    assert.match(
      body,
      new RegExp(
        [
          '<button[^>]*id="desktop-more-menu-button"',
          '[^>]*aria-label="Admin, more sections"',
          '[^>]*data-active="true"',
          "[^>]*>\\s*<span>Admin</span>",
        ].join(""),
      ),
    );
  });

  it("shows Password change required in mobile sub-bar with Sign out on top", async () => {
    const response = await fetchWithToken("/admin/password", PASSWORD_CHANGE_TOKEN);
    const body = await response.text();
    assert.equal(response.status, 200);

    // Desktop inline badge hidden below sm:
    assert.match(
      body,
      new RegExp(
        '<span[^>]*class="[^"]*\\bhidden\\b[^"]*\\bsm:inline-flex\\b[^"]*"[^>]*>' +
          "\\s*Password change required\\s*</span>",
      ),
    );

    // Mobile sub-bar visible below sm:
    assert.match(
      body,
      new RegExp(
        '<div[^>]*class="[^"]*\\bsm:hidden\\b[^"]*"[^>]*>' +
          "\\s*<p[^>]*>\\s*Password change required\\s*</p>\\s*</div>",
      ),
    );

    // Sign out button has >= 44px height on mobile and 36px from sm: up
    assert.match(
      body,
      new RegExp(
        [
          '<button[^>]*type="submit"',
          '[^>]*class="[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-9\\b[^"]*"[^>]*>',
          "(?:<!---->)?\\s*Sign out\\s*(?:<!---->)?",
          "</button>",
        ].join(""),
      ),
    );

    assert.doesNotMatch(body, /aria-label="Admin sections"/);
    assert.match(body, /Change it now to unlock the control plane/);

    // No primary nav, quick-jump trigger, or mobile drawer toggle in must_change_password state
    assert.doesNotMatch(body, /aria-controls="mobile-primary-nav"/);
    assert.doesNotMatch(body, /<nav aria-label="Primary"/);
    assert.doesNotMatch(body, /aria-label="Quick jump to section"/);
  });

  it("renders minimal header without nav or drawer toggle when unauthenticated", async () => {
    const response = await fetchWithToken("/login");
    const body = await response.text();
    assert.equal(response.status, 200);

    assert.match(body, /garimpo/);
    assert.doesNotMatch(body, /aria-controls="mobile-primary-nav"/);
    assert.doesNotMatch(body, /<nav aria-label="Primary"/);
    assert.doesNotMatch(body, /aria-label="Quick jump to section"/);
    assert.doesNotMatch(body, /Password change required/);
    assert.doesNotMatch(body, /action="\/logout"/);
  });
});
