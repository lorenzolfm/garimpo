import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {import("node:http").Server} */
let http;
/** @type {string} */
let origin;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
  });
  http = createHttpServer(vite.middlewares);
  // `once` rejects on "error", so a failed bind fails the suite instead of hanging it.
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
});

describe("error page", () => {
  it("renders an unknown route as a 404 inside the app shell with a way back", async () => {
    const response = await fetch(`${origin}/no-such-page`);
    const body = await response.text();
    assert.equal(response.status, 404);
    assert.match(body, /<title>Error 404 \| garimpo<\/title>/);
    assert.match(body, /<nav aria-label="Primary"/);
    assert.match(body, /<h1 id="error-heading"[^>]*>\s*Page not found\s*<\/h1>/);
    assert.match(body, /<a href="\/"[^>]*>\s*Back to Overview\s*<\/a>/);
  });
});

describe("primary navigation", () => {
  /** @param {string} body */
  const overviewLink = (body) => {
    const nav = body.match(/<nav aria-label="Primary"[\s\S]*?<\/nav>/);
    assert.ok(nav, "the layout renders the primary navigation");
    const link = nav[0].match(/<a href="\/"[^>]*>\s*Overview\s*<\/a>/);
    assert.ok(link, "the primary navigation links to the overview");
    return link[0];
  };

  it("marks Overview as the current page on /", async () => {
    // The overview streams its backend check, so read only up to the header instead of
    // waiting for a control plane the test does not run.
    const response = await fetch(`${origin}/`);
    assert.equal(response.status, 200);
    assert.ok(response.body);
    const reader = response.body.getReader();
    const decoder = new TextDecoder();
    let head = "";
    while (!head.includes("</nav>")) {
      const { done, value } = await reader.read();
      assert.equal(done, false, "the response ended before the primary navigation");
      head += decoder.decode(value, { stream: true });
    }
    await reader.cancel();
    assert.match(overviewLink(head), /aria-current="page"/);
  });

  it("does not mark Overview as current on an unknown route", async () => {
    const response = await fetch(`${origin}/no-such-page`);
    const body = await response.text();
    assert.equal(response.status, 404);
    assert.doesNotMatch(overviewLink(body), /aria-current/);
  });
});
