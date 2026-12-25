import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

const NO_PUBLISHERS = {
  kind: /** @type {const} */ ("loaded"),
  inventory: { machines: [], machinesMax: 64, usedBytes: "0", maxBytes: "10737418240" },
};

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/runs")} */
let runs;
/** @type {typeof import("../src/lib/format")} */
let format;
/** @type {import("svelte").Component<any>} */
let statusBadge;
/** @type {import("svelte").Component<any>} */
let runsPage;
/** @type {import("svelte").Component<any>} */
let machinesPage;
/** @type {import("svelte").Component<any>} */
let adminPage;
/** @type {import("svelte").Component<any>} */
let loginPage;
/** @type {typeof import("../src/lib/page-title").resolvePageTitle} */
let resolvePageTitle;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  runs = /** @type {typeof runs} */ (await vite.ssrLoadModule("/src/lib/runs.ts"));
  format = /** @type {typeof format} */ (await vite.ssrLoadModule("/src/lib/format.ts"));
  statusBadge = (await vite.ssrLoadModule("/src/lib/components/ui/StatusBadge.svelte")).default;
  runsPage = (await vite.ssrLoadModule("/src/routes/runs/+page.svelte")).default;
  machinesPage = (await vite.ssrLoadModule("/src/routes/machines/+page.svelte")).default;
  adminPage = (await vite.ssrLoadModule("/src/routes/admin/+page.svelte")).default;
  loginPage = (await vite.ssrLoadModule("/src/routes/login/+page.svelte")).default;
  ({ resolvePageTitle } = await vite.ssrLoadModule("/src/lib/page-title.ts"));
});

after(async () => {
  await vite.close();
});

describe("runs formatting", () => {
  it("shows the offset in effect at each instant, including across midnight and DST", () => {
    const iso = "2026-12-20T22:05:15Z";
    assert.equal(format.formatTimestamp(iso, "America/Sao_Paulo"), "2026-12-20 19:05:15 GMT-3");
    assert.equal(format.formatTimestamp(iso, "Asia/Tokyo"), "2026-12-21 07:05:15 GMT+9");
    const ny = "America/New_York";
    assert.equal(format.formatTimestamp("2026-03-08T05:00:00Z", ny), "2026-03-08 00:00:00 GMT-5");
    assert.equal(format.formatTimestamp("2026-03-08T06:59:59Z", ny), "2026-03-08 01:59:59 GMT-5");
    assert.equal(format.formatTimestamp("2026-03-08T07:00:00Z", ny), "2026-03-08 03:00:00 GMT-4");
    assert.equal(format.formatTimestamp("2026-11-01T05:30:00Z", ny), "2026-11-01 01:30:00 GMT-4");
    assert.equal(format.formatTimestamp("2026-11-01T06:30:00Z", ny), "2026-11-01 01:30:00 GMT-5");
    assert.equal(format.utcTitle("2026-03-08T07:00:00.123Z"), "2026-03-08 07:00:00.123 UTC");
  });

  it("formats durations using the shared unpadded formatDuration helper", () => {
    const start = "2026-12-13T18:00:00.000Z";
    const end = "2026-12-13T19:05:09.000Z";
    assert.equal(runs.formatDuration(start, end, new Date(end)), "1h 5m 9s");
    assert.equal(runs.formatDuration(null, end, new Date(end)), "—");
    assert.equal(
      runs.formatDuration("2026-12-13T18:00:00.000Z", null, new Date("2026-12-13T18:02:05.000Z")),
      "2m 5s",
    );
  });

  it("handles invalid timestamps and floors elapsed seconds before formatting", () => {
    const start = "2026-12-13T18:00:00.000Z";
    const now = new Date("2026-12-13T18:00:59.999Z");
    assert.equal(runs.formatDuration("invalid", null, now), "—");
    assert.equal(runs.formatDuration(start, "invalid", now), "—");
    assert.equal(runs.formatDuration(start, null, new Date(NaN)), "—");
    assert.equal(runs.formatDuration(start, null, now), "59s");
    assert.equal(runs.formatDuration(now.toISOString(), start, now), "0s");
  });
});

describe("StatusBadge", () => {
  for (const tone of ["ok", "error", "warning", "info", "neutral"]) {
    it(`renders ${tone} tone in compact sm size`, () => {
      const { body } = render(statusBadge, {
        props: { tone, label: `state-${tone}`, size: "sm" },
      });
      assert.match(body, new RegExp(`border-status-${tone}-border`));
      assert.match(body, new RegExp(`bg-status-${tone}-bg`));
      assert.match(body, new RegExp(`text-status-${tone}-text`));
      assert.match(body, new RegExp(`state-${tone}`));
    });
  }
});

describe("accessible table headers and UTC timestamps", () => {
  /** @param {string} html */
  function assertAllThHaveScopeCol(html) {
    const thTags = html.match(/<th\b[^>]*>/g) ?? [];
    assert.ok(thTags.length > 0, "expected at least one <th> element");
    for (const tag of thTags) {
      assert.match(tag, /scope="col"/, `expected scope="col" on ${tag}`);
    }
  }

  const utc = "2026-12-13 18:40:00 UTC";
  const time = `<time datetime="2026-12-13T18:40:00.000Z" title="${utc}">${utc}</time>`;

  it("renders scope='col' headers and UTC timestamps on /runs", () => {
    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          problem: null,
          projectSummaries: { 1: { slug: "garimpo", mode: "gate" } },
          projects: [{ id: "1", slug: "garimpo" }],
          filters: { projectId: null, state: null },
          show: 100,
          paging: { state: "complete" },
          runs: [
            {
              id: "42",
              projectId: "1",
              trigger: "manual",
              refName: "refs/heads/main",
              headSha: "abcdef1234567890abcdef1234567890abcdef12",
              actor: "lorenzolfm",
              state: "succeeded",
              priority: "normal",
              priorityReason: "default",
              cancelReason: null,
              createdAt: "2026-12-13T18:40:00.000Z",
              startedAt: "2026-12-13T18:40:05.000Z",
              finishedAt: "2026-12-13T18:41:10.000Z",
              activity: {
                heldSeconds: 0,
                waitingSeconds: 5,
                runningSeconds: 65,
                stateSince: "2026-12-13T18:41:10.000Z",
                releasedAt: null,
              },
            },
          ],
        },
      },
    });
    assertAllThHaveScopeCol(body);
    assert.ok(body.includes(time));
    assert.match(body, />\s*5s\s*</);
    assert.match(body, />\s*1m 5s\s*</);
  });

  it("renders scope='col' headers and UTC timestamps on /machines", () => {
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [
            {
              id: "7",
              name: "homelab-2",
              status: "online",
              os: "linux",
              arch: "x86_64",
              cpuCores: 16,
              memoryMib: 32768,
              diskFreeMib: "204800",
              capabilities: ["nix"],
              labels: ["homelab-2"],
              maxConcurrency: 4,
              paused: false,
              acceptingWork: true,
              lastHeartbeatAt: "2026-12-13T15:00:00.000Z",
              revokedAt: null,
            },
          ],
        },
      },
    });
    assertAllThHaveScopeCol(body);
    assert.match(body, /2026-12-13 15:00:00 UTC/);
  });

  it("renders scope='col' headers without duplicating Admin sections nav on /admin", () => {
    const { body } = render(adminPage, {
      props: {
        data: {
          pageTitle: "Admin",
          publicId: "adm_01j9f8x2k4m7",
          passkeys: { status: "ok", items: [], truncated: false },
          crons: {
            status: "ok",
            truncated: false,
            items: [
              {
                key: "session_cleanup",
                intervalSeconds: 300,
                timeoutSeconds: 30,
                state: {
                  kind: "changed",
                  enabled: true,
                  at: "2026-12-13T18:40:00.000Z",
                  by: "adm_01j9f8x2k4m7",
                },
              },
            ],
          },
          permissions: {
            status: "ok",
            truncated: false,
            items: [
              {
                method: "admin.crons.toggle",
                status: { kind: "active" },
                grantedAt: "2026-12-01T14:22:10.000Z",
                granter: { kind: "at_creation" },
              },
            ],
          },
        },
        form: null,
      },
    });
    assertAllThHaveScopeCol(body);
    assert.doesNotMatch(body, /aria-label="Admin sections"/);
    assert.ok(body.includes(time));
    assert.match(body, /2026-12-01 14:22:10 UTC/);
  });

  it("renders login form controls without focus:outline-none", () => {
    const { body } = render(loginPage, {
      props: {
        data: { pageTitle: "Sign in", next: "/" },
        form: null,
      },
    });
    assert.doesNotMatch(body, /focus:outline-none/);
    assert.match(body, /Admin Sign In/);
  });
});

describe("auth and admin page titles", () => {
  it("resolves descriptive page titles for login and admin routes from the shared registry", () => {
    assert.equal(resolvePageTitle("/login"), "Sign in | garimpo");
    assert.equal(resolvePageTitle("/admin"), "Admin | garimpo");
    assert.equal(resolvePageTitle("/admin/password"), "Change Password | garimpo");
    assert.equal(resolvePageTitle("/admin/totp"), "TOTP 2FA | garimpo");
    assert.equal(resolvePageTitle("/admin/passkeys"), "Passkeys | garimpo");
  });
});
