import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/runs").stateTone} */
let stateTone;
/** @type {import("svelte").Component<any>} */
let AdminSubNav;
/** @type {import("svelte").Component<any>} */
let passwordPage;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ stateTone } = await vite.ssrLoadModule("/src/lib/runs.ts"));
  AdminSubNav = (await vite.ssrLoadModule("/src/lib/components/ui/AdminSubNav.svelte")).default;
  passwordPage = (await vite.ssrLoadModule("/src/routes/admin/password/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

describe("stateTone", () => {
  it("maps run and job states to semantic StatusTone values", () => {
    assert.equal(stateTone("succeeded"), "ok");
    assert.equal(stateTone("failed"), "error");
    assert.equal(stateTone("crashed"), "error");
    assert.equal(stateTone("timed_out"), "error");
    assert.equal(stateTone("worker_lost"), "error");
    assert.equal(stateTone("cancelled"), "neutral");
    assert.equal(stateTone("preempted"), "neutral");
    assert.equal(stateTone("running"), "info");
    assert.equal(stateTone("leased"), "info");
    assert.equal(stateTone("queued"), "warning");
  });
});

describe("AdminSubNav", () => {
  it("renders all five admin links and marks the active section with aria-current", () => {
    const { body } = render(AdminSubNav, { props: { current: "/admin/totp" } });
    assert.match(body, /aria-label="Admin sections"/);
    assert.match(body, /<a[^>]*href="\/admin\/totp"[^>]*aria-current="page"/);
    assert.doesNotMatch(body, /<a[^>]*href="\/admin"[^>]*aria-current="page"/);
    assert.match(body, /Overview/);
    assert.match(body, /Password/);
    assert.match(body, /TOTP 2FA/);
    assert.match(body, /Passkeys/);
    assert.match(body, /Permissions/);
  });

  it("hides AdminSubNav on /admin/password when mustChangePassword is true", () => {
    const { body } = render(passwordPage, {
      props: {
        data: { pageTitle: "Change Password", mustChangePassword: true },
        form: null,
      },
    });
    assert.doesNotMatch(body, /aria-label="Admin sections"/);
    assert.match(body, /Change it now to unlock the control plane/);
  });
});
