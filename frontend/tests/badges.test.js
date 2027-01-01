import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

/** @type {import("node:http").Server | undefined} */
let mockRest;
/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {import("node:http").Server | undefined} */
let http;
/** @type {string} */
let origin;
/** @type {typeof import("../src/lib/badges")} */
let badges;

/** @type {Array<{ url: string; method: string }>} */
const upstreamRequests = [];
const BADGE_CACHE_CONTROL = "no-store, no-cache, max-age=0, must-revalidate";

const SAMPLE_SVG =
  '<svg xmlns="http://www.w3.org/2000/svg" width="90" height="20" role="img" ' +
  'aria-label="build: passing"><title>build: passing</title></svg>';

before(async () => {
  mockRest = createHttpServer((req, res) => {
    const requestUrl = req.url ?? "/";
    upstreamRequests.push({ url: requestUrl, method: req.method ?? "GET" });
    const parsed = new URL(requestUrl, "http://127.0.0.1");
    if (parsed.pathname === "/badges/credentials.svg") {
      if (req.headers.cookie || req.headers.authorization) {
        res.writeHead(403).end();
        return;
      }
    }
    if (parsed.pathname === "/badges/redirect.svg") {
      res.writeHead(302, { location: "/badges/demo.svg" }).end();
      return;
    }
    if (parsed.pathname === "/badges/html.svg") {
      res.writeHead(200, { "content-type": "text/html" }).end("<html></html>");
      return;
    }
    if (parsed.pathname === "/badges/limit.svg") {
      res.writeHead(200, { "content-type": "image/svg+xml" }).end(SAMPLE_SVG.padEnd(8192));
      return;
    }
    if (parsed.pathname === "/badges/empty.svg") {
      res.writeHead(200, { "content-type": "image/svg+xml" }).end();
      return;
    }
    if (parsed.pathname === "/badges/large.svg") {
      res.writeHead(200, { "content-type": "image/svg+xml" });
      res.write("x".repeat(8192));
      res.end("x");
      return;
    }
    if (parsed.pathname === "/badges/busy.svg") {
      res.writeHead(503).end();
      return;
    }
    if (parsed.pathname === "/badges/unknown.svg") {
      res.writeHead(404, { "content-type": "application/json" });
      res.end(JSON.stringify({ message: "badge not found" }));
      return;
    }
    if (
      parsed.pathname === "/badges/private-repo.svg" &&
      parsed.searchParams.get("token") !== "validtoken1234567890abcdef123456"
    ) {
      res.writeHead(404, { "content-type": "application/json" });
      res.end(JSON.stringify({ message: "badge not found" }));
      return;
    }
    res.writeHead(200, {
      "content-type": "image/svg+xml; charset=utf-8",
      "cache-control": "no-cache",
      "x-content-type-options": "nosniff",
    });
    res.end(SAMPLE_SVG);
  });
  mockRest.listen(0, "127.0.0.1");
  await once(mockRest, "listening");
  const restAddress = mockRest.address();
  assert.ok(restAddress !== null && typeof restAddress === "object");

  process.env.GARIMPO_REST_URL = `http://127.0.0.1:${restAddress.port}`;
  process.env.GARIMPO_PUBLIC_BADGE_URL = "https://garimpo-hooks.lorenzo.sh";
  process.env.GARIMPO_GRPC_URL = "127.0.0.1:1";
  process.env.GARIMPO_ADMIN_GRPC_URL = "127.0.0.1:1";

  vite = await createTestViteServer({ appType: "custom" });
  badges = /** @type {typeof import("../src/lib/badges")} */ (
    await vite.ssrLoadModule("/src/lib/badges.ts")
  );

  http = createHttpServer((req, res) => vite?.middlewares(req, res));
  http.listen(0, "127.0.0.1");
  await once(http, "listening");
  const addr = http.address();
  assert.ok(addr !== null && typeof addr === "object");
  origin = `http://127.0.0.1:${addr.port}`;
});

after(async () => {
  await new Promise((resolve) => (http ? http.close(resolve) : resolve(undefined)));
  await vite?.close();
  await new Promise((resolve) => (mockRest ? mockRest.close(resolve) : resolve(undefined)));
});

describe("project status badge", () => {
  const project = {
    slug: "demo",
    repository: "owner/repo",
    defaultBranch: "release/v1",
    visibility: /** @type {const} */ ("public"),
    badgeToken: null,
  };
  const page = "https://internal.example";
  const hooks = "https://garimpo-hooks.lorenzo.sh";
  const rest = "http://localhost:8080";

  it("uses the public listener and Garimpo attribution without REST or a query", () => {
    const src = hooks + "/badges/demo.svg";
    assert.deepEqual(badges.projectBadge(project, page, hooks + "/", undefined), {
      src,
      markdown: `[![Garimpo CI](${src})](https://garimpo.lorenzo.sh)`,
    });
  });

  it("renders the project card only when the loader supplies a badge", async () => {
    assert.ok(vite);
    const { render } = await vite.ssrLoadModule("svelte/server");
    const { load } = await vite.ssrLoadModule("/src/routes/projects/[slug]/+page.server.ts");
    const { default: component } = await vite.ssrLoadModule(
      "/src/routes/projects/[slug]/+page.svelte",
    );
    const parent = {
      project: { ...project, id: "" },
      fuzzTargetCount: 0,
      unacknowledgedCrashCount: 0,
    };
    const data = { ...parent, ...(await load({ parent: async () => parent, url: new URL(page) })) };
    const { body } = render(component, { props: { data } });
    assert.ok(body.includes(`src="${hooks}/badges/demo.svg"`));
    assert.ok(body.includes("No fuzz targets synced yet."));
    assert.doesNotMatch(body, /undefined/);
    const target = "https://garimpo.lorenzo.sh";
    assert.ok(body.includes(`[![Garimpo CI](${hooks}/badges/demo.svg)](${target})`));
    const hidden = render(component, { props: { data: { ...data, badge: null } } });
    assert.ok(hidden.body.includes("Recent runs"));
    assert.doesNotMatch(hidden.body, /status-badge-heading|<img|Copy Markdown/);
  });

  it("hides public badges without a valid public origin even when REST is configured", () => {
    for (const value of [
      undefined,
      "",
      "ftp://host",
      "https://user@host",
      "https://a/b",
      "https://a?token=x",
      "https://a#link",
      "https://a b",
      "http://host:invalid",
    ]) {
      assert.equal(badges.projectBadge(project, page, value, rest), null);
    }
  });

  it("only exposes private tokens in project data with a usable proxy", async () => {
    assert.ok(vite);
    const { projectFuzzingSummaryView, projectFuzzingView, domainProjectHeaderView } =
      await vite.ssrLoadModule("/src/lib/server/fuzz.ts");
    const { ProjectMode, ProjectVisibility } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/types.ts",
    );
    const response = {
      project: {
        id: 1n,
        mode: ProjectMode.GATE,
        visibility: ProjectVisibility.PRIVATE,
        badgeToken: "secret",
      },
      targets: [],
      unacknowledgedCrashes: [],
      acknowledgedCrashes: [],
    };
    const summaryResponse = {
      project: {
        id: 1n,
        mode: ProjectMode.GATE,
        visibility: ProjectVisibility.PRIVATE,
        badgeToken: "secret",
      },
      fuzzTargetCount: 1,
      unacknowledgedCrashGroupCount: 0,
    };
    assert.equal(domainProjectHeaderView(response.project).badgeToken, null);
    assert.equal(projectFuzzingView(response, undefined).project.badgeToken, null);
    assert.equal(projectFuzzingView(response, "invalid").project.badgeToken, null);
    assert.equal(projectFuzzingView(response, rest).project.badgeToken, "secret");
    assert.equal(projectFuzzingSummaryView(summaryResponse, undefined).project.badgeToken, null);
    assert.equal(projectFuzzingSummaryView(summaryResponse, "invalid").project.badgeToken, null);
    assert.equal(projectFuzzingSummaryView(summaryResponse, rest).project.badgeToken, "secret");
    response.project.visibility = ProjectVisibility.PUBLIC;
    summaryResponse.project.visibility = ProjectVisibility.PUBLIC;
    assert.equal(projectFuzzingView(response, rest).project.badgeToken, null);
    assert.equal(projectFuzzingSummaryView(summaryResponse, rest).project.badgeToken, null);
  });

  it("requires both REST and a token for the private proxy", () => {
    const secret = { ...project, visibility: /** @type {const} */ ("private"), badgeToken: "abc" };
    assert.equal(badges.projectBadge(secret, page, hooks, undefined), null);
    assert.equal(badges.projectBadge({ ...secret, badgeToken: null }, page, hooks, rest), null);
    const src = "/badges/demo.svg?token=abc";
    assert.deepEqual(badges.projectBadge(secret, page, hooks, rest), {
      src,
      markdown: `[![Build status](${page}${src})](${page}/projects/demo)`,
    });
  });
});

describe("public /badges/[slug] route", () => {
  it("bypasses login redirects and prevents caching of SVG badges", async () => {
    upstreamRequests.length = 0;
    const response = await fetch(`${origin}/badges/garimpo.svg?branch=main`, {
      redirect: "manual",
    });

    assert.equal(response.status, 200);
    assert.equal(response.headers.get("content-type"), "image/svg+xml; charset=utf-8");
    assert.equal(response.headers.get("cache-control"), BADGE_CACHE_CONTROL);
    assert.equal(response.headers.get("x-content-type-options"), "nosniff");
    assert.equal(await response.text(), SAMPLE_SVG);
    assert.deepEqual(upstreamRequests, [{ url: "/badges/garimpo.svg?branch=main", method: "GET" }]);
  });

  it("forwards a custom label to REST and drops unknown parameters", async () => {
    upstreamRequests.length = 0;
    const response = await fetch(`${origin}/badges/garimpo.svg?label=ci%20%26%20cd&other=1`);
    assert.equal(response.status, 200);
    assert.deepEqual(upstreamRequests, [
      { url: "/badges/garimpo.svg?label=ci+%26+cd", method: "GET" },
    ]);
  });

  it("keeps browser credentials out of REST and sandboxes SVG documents", async () => {
    const response = await fetch(origin + "/badges/credentials.svg", {
      headers: { cookie: "session=secret", authorization: "Bearer secret" },
    });
    assert.equal(response.status, 200);
    assert.match(response.headers.get("content-security-policy") ?? "", /sandbox/);
    assert.equal(await response.text(), SAMPLE_SVG);
  });

  it("prevents caching when the router rejects the method before proxying", async () => {
    upstreamRequests.length = 0;
    const response = await fetch(origin + "/badges/garimpo.svg", { method: "POST" });
    assert.equal(response.status, 405);
    assert.equal(response.headers.get("cache-control"), BADGE_CACHE_CONTROL);
    assert.deepEqual(upstreamRequests, []);
  });

  it("prevents caching when the badge service is busy", async () => {
    const response = await fetch(origin + "/badges/busy.svg");
    assert.equal(response.status, 503);
    assert.equal(response.headers.get("cache-control"), BADGE_CACHE_CONTROL);
  });

  it("accepts an SVG exactly at the response size limit", async () => {
    const response = await fetch(origin + "/badges/limit.svg");
    assert.equal(response.status, 200);
    assert.equal(await response.text(), SAMPLE_SVG.padEnd(8192));
  });

  it("rejects redirects, non-SVG content, empty and oversized streams", async () => {
    upstreamRequests.length = 0;
    for (const slug of ["redirect", "html", "empty", "large"]) {
      const response = await fetch(origin + "/badges/" + slug + ".svg");
      assert.equal(response.status, 502, slug);
      assert.equal(response.headers.get("cache-control"), BADGE_CACHE_CONTROL);
    }
    assert.equal(upstreamRequests.length, 4);
  });

  it("forwards private token query parameter and preserves 404 on rejection", async () => {
    upstreamRequests.length = 0;
    const rejected = await fetch(`${origin}/badges/private-repo.svg?branch=main`, {
      redirect: "manual",
    });
    assert.equal(rejected.status, 404);
    assert.equal(await rejected.text(), "");
    assert.equal(rejected.headers.get("cache-control"), BADGE_CACHE_CONTROL);

    const accepted = await fetch(
      `${origin}/badges/private-repo.svg?branch=main&token=validtoken1234567890abcdef123456`,
      { redirect: "manual" },
    );
    assert.equal(accepted.status, 200);
    assert.equal(accepted.headers.get("content-type"), "image/svg+xml; charset=utf-8");
    assert.equal(accepted.headers.get("cache-control"), BADGE_CACHE_CONTROL);
    assert.equal(
      upstreamRequests[1]?.url,
      "/badges/private-repo.svg?branch=main&token=validtoken1234567890abcdef123456",
    );
  });

  it("returns 404 without redirecting when .svg suffix is missing or slug is invalid", async () => {
    for (const name of ["garimpo", "!.svg", "unknown.svg"]) {
      const response = await fetch(`${origin}/badges/${name}`, { redirect: "manual" });
      assert.equal(response.status, 404, name);
      assert.equal(response.headers.get("cache-control"), BADGE_CACHE_CONTROL);
      assert.equal(await response.text(), "");
    }
  });
});
