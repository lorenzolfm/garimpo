import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("svelte").createRawSnippet} */
let createRawSnippet;
/** @type {import("svelte").Component<any>} */
let AlertBanner;
/** @type {import("svelte").Component<any>} */
let CopyButton;
/** @type {import("svelte").Component<any>} */
let machinesPage;
/** @type {import("svelte").Component<any>} */
let runsPage;
/** @type {import("svelte").Component<any>} */
let runDetailPage;
/** @type {import("svelte").Component<any>} */
let projectsPage;
/** @type {import("svelte").Component<any>} */
let adminPage;
/** @type {import("svelte").Component<any>} */
let passkeysPage;
/** @type {import("svelte").Component<any>} */
let totpPage;

/** @param {string} text */
const textSnippet = (text) => createRawSnippet(() => ({ render: () => `<span>${text}</span>` }));

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ createRawSnippet } = await vite.ssrLoadModule("svelte"));
  ({ AlertBanner, CopyButton } = await vite.ssrLoadModule("/src/lib/components/ui/index.ts"));
  machinesPage = (await vite.ssrLoadModule("/src/routes/machines/+page.svelte")).default;
  runsPage = (await vite.ssrLoadModule("/src/routes/runs/+page.svelte")).default;
  runDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
  adminPage = (await vite.ssrLoadModule("/src/routes/admin/+page.svelte")).default;
  passkeysPage = (await vite.ssrLoadModule("/src/routes/admin/passkeys/+page.svelte")).default;
  totpPage = (await vite.ssrLoadModule("/src/routes/admin/totp/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

describe("AlertBanner", () => {
  it("defaults to role=alert for error tone", () => {
    const { body } = render(AlertBanner, {
      props: { tone: "error", children: textSnippet("Backend down") },
    });
    assert.match(body, /role="alert"/);
    assert.match(body, /bg-status-error-bg/);
    assert.match(body, /Backend down/);
  });

  for (const [tone, expectedClass] of [
    ["status", "bg-status-neutral-bg"],
    ["warning", "bg-amber-950/40"],
    ["ok", "bg-status-ok-bg"],
  ]) {
    it(`defaults to role=status for ${tone} tone`, () => {
      const { body } = render(AlertBanner, {
        props: { tone, children: textSnippet(`Notice: ${tone}`) },
      });
      assert.match(body, /role="status"/);
      assert.ok(body.includes(expectedClass), `expected ${expectedClass} in ${body}`);
      assert.match(body, new RegExp(`Notice: ${tone}`));
    });
  }

  it("renders optional action snippet and merges custom classes", () => {
    const action = createRawSnippet(() => ({
      render: () => `<button type="button">Retry</button>`,
    }));
    const { body } = render(AlertBanner, {
      props: {
        tone: "error",
        class: "mt-6",
        children: textSnippet("Unreachable"),
        action,
      },
    });
    assert.match(body, /role="alert"/);
    assert.match(body, /mt-6/);
    assert.match(body, /sm:justify-between/);
    assert.match(body, /<button type="button">Retry<\/button>/);
  });
});

describe("CopyButton", () => {
  it("renders an accessible button and persistent sr-only polite live region", () => {
    const { body } = render(CopyButton, {
      props: {
        value: "SECRET",
        label: "Copy secret",
        statusMessage: "Secret key copied",
        class: "text-xs text-amber-400",
      },
    });
    assert.match(body, /<button type="button"[^>]*>[\s\S]*Copy secret[\s\S]*<\/button>/);
    assert.match(
      body,
      /<span[^>]*role="status"[^>]*aria-live="polite"[^>]*aria-atomic="true"[^>]*class="sr-only"/,
    );
  });
});

describe("route status message live regions", () => {
  it("announces polled errors on /machines and /runs with role=alert", () => {
    const machines = render(machinesPage, {
      props: { data: { pageTitle: "Machines", problem: "gRPC unavailable", workers: [] } },
    });
    assert.match(
      machines.body,
      /role="alert"[^>]*>[\s\S]*Could not list machines: gRPC unavailable/,
    );

    const runs = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          problem: "timeout",
          runs: [],
          slugs: {},
          show: 50,
          paging: null,
        },
      },
    });
    assert.match(runs.body, /role="alert"[^>]*>[\s\S]*Could not list runs: timeout/);
  });

  it("announces cancel form errors on /runs/[id] with role=alert", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #42",
          project: null,
          run: {
            id: "42",
            projectId: "1",
            state: "running",
            refName: "refs/heads/main",
            headSha: "0123456789abcdef0123456789abcdef01234567",
            trigger: "manual",
            actor: "admin",
            createdAt: "2026-12-14T00:00:00Z",
            startedAt: "2026-12-14T00:00:01Z",
            finishedAt: null,
            cancelReason: null,
          },
          jobs: [],
        },
        form: { problem: "Could not cancel run" },
      },
    });
    assert.match(body, /role="alert"[^>]*>[\s\S]*Could not cancel run/);
  });

  it("announces top-level list and run errors on /projects with role=alert", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: "list failed",
          projects: [],
          undeclaredState: { kind: "listed", repos: [] },
        },
        form: { action: "run", problem: "queue full", projectId: "" },
      },
    });
    assert.match(body, /role="alert"[^>]*>[\s\S]*Could not list projects: list failed/);
    assert.match(body, /role="alert"[^>]*>[\s\S]*queue full/);
  });

  it("announces cron and permission load errors on /admin with role=alert", () => {
    const { body } = render(adminPage, {
      props: {
        data: {
          pageTitle: "Admin",
          publicId: "admin-1",
          passkeys: { status: "ok", items: [] },
          crons: { status: "error", message: "cron load failed" },
          permissions: { status: "error", message: "permission load failed" },
        },
        form: null,
      },
    });
    assert.match(body, /role="alert"[^>]*>[\s\S]*cron load failed/);
    assert.match(body, /role="alert"[^>]*>[\s\S]*permission load failed/);
  });

  it("announces passkey load errors on /admin/passkeys with role=alert", () => {
    const { body } = render(passkeysPage, {
      props: {
        data: {
          pageTitle: "Passkeys",
          passkeys: { ok: false, message: "passkeys service down" },
        },
        form: null,
      },
    });
    assert.match(body, /role="alert"[^>]*>[\s\S]*passkeys service down/);
  });

  it("renders CopyButton live region for recovery codes on /admin/totp", () => {
    const { body } = render(totpPage, {
      props: {
        form: { recoveryCodes: ["AAAA-BBBB-CCCC-DDDD", "EEEE-FFFF-1111-2222"] },
      },
    });
    assert.match(body, /<button type="button"[^>]*>[\s\S]*Copy all[\s\S]*<\/button>/);
    assert.match(
      body,
      /<span[^>]*role="status"[^>]*aria-live="polite"[^>]*aria-atomic="true"[^>]*class="sr-only"/,
    );
  });
});
