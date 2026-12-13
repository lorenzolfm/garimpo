import assert from "node:assert/strict";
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
  await new Promise((resolve) => http.listen(0, "127.0.0.1", () => resolve(undefined)));
  const address = /** @type {import("node:net").AddressInfo} */ (http.address());
  origin = `http://127.0.0.1:${address.port}`;
});

after(async () => {
  http.close();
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
