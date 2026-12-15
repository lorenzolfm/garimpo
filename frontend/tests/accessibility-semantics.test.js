import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let adminPage;
/** @type {import("svelte").Component<any>} */
let passkeysPage;
/** @type {import("svelte").Component<any>} */
let machinesPage;
/** @type {import("svelte").Component<any>} */
let runsPage;
/** @type {import("svelte").Component<any>} */
let projectsPage;
/** @type {import("svelte").Component<any>} */
let statusBadge;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  adminPage = (await vite.ssrLoadModule("/src/routes/admin/+page.svelte")).default;
  passkeysPage = (await vite.ssrLoadModule("/src/routes/admin/passkeys/+page.svelte")).default;
  machinesPage = (await vite.ssrLoadModule("/src/routes/machines/+page.svelte")).default;
  runsPage = (await vite.ssrLoadModule("/src/routes/runs/+page.svelte")).default;
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
  statusBadge = (await vite.ssrLoadModule("/src/lib/components/ui/StatusBadge.svelte")).default;
});

after(async () => {
  await vite.close();
});

/**
 * Extract all `<table ...>...</table>` blocks from rendered HTML.
 * @param {string} html
 */
function extractTables(html) {
  return [...html.matchAll(/<table\b[\s\S]*?<\/table>/g)].map((match) => match[0]);
}

/**
 * Assert that a table HTML block has the expected sr-only caption and `<th scope="col">` headers.
 * @param {string} tableHtml
 * @param {string} expectedCaption
 * @param {string[]} expectedHeaders
 */
function assertAccessibleTable(tableHtml, expectedCaption, expectedHeaders) {
  assert.match(
    tableHtml,
    new RegExp(
      `<caption[^>]*class="[^"]*\\bsr-only\\b[^"]*"[^>]*>\\s*${expectedCaption}\\s*</caption>`,
    ),
    `expected sr-only caption "${expectedCaption}"`,
  );

  const thMatches = [...tableHtml.matchAll(/<th\b([^>]*)>([\s\S]*?)<\/th>/g)];
  assert.equal(
    thMatches.length,
    expectedHeaders.length,
    `expected ${expectedHeaders.length} <th> elements in "${expectedCaption}"`,
  );

  for (let i = 0; i < expectedHeaders.length; i += 1) {
    const [, attrs, content] = thMatches[i];
    assert.match(
      attrs,
      /\bscope="col"/,
      `expected scope="col" on header "${expectedHeaders[i]}" in "${expectedCaption}"`,
    );
    assert.equal(content.trim(), expectedHeaders[i]);
  }
}

describe("StatusBadge semantics", () => {
  it("keeps role=status by default and hides decorative dot from assistive technology", () => {
    const { body } = render(statusBadge, {
      props: { tone: "ok", label: "Control plane connected" },
    });
    assert.match(body, /role="status"/);
    assert.match(body, /<span[^>]*aria-hidden="true"[^>]*><\/span>/);
    assert.match(body, /Control plane connected/);
  });

  it("omits role=status when live is false while keeping decorative dot aria-hidden", () => {
    const { body } = render(statusBadge, {
      props: { tone: "neutral", label: "Disabled", live: false, size: "sm" },
    });
    assert.doesNotMatch(body, /role="status"/);
    assert.match(body, /<span[^>]*aria-hidden="true"[^>]*><\/span>/);
    assert.match(body, /Disabled/);
  });
});

describe("admin route accessibility", () => {
  const sampleAdminData = {
    publicId: "admin-0192f3b4",
    passkeys: { status: "ok", items: [{ credentialId: "cred-1", name: "YubiKey" }] },
    crons: {
      status: "ok",
      items: [
        {
          key: "cleanup_expired_sessions",
          intervalSeconds: 300,
          timeoutSeconds: 60,
          state: {
            kind: "changed",
            enabled: true,
            at: "2026-12-13T15:00:00.000Z",
            by: "admin-0192f3b4",
          },
        },
        {
          key: "prune_artifacts",
          intervalSeconds: 3600,
          timeoutSeconds: 120,
          state: { kind: "never_changed" },
        },
      ],
    },
    permissions: {
      status: "ok",
      truncated: false,
      items: [
        {
          method: "/garimpo.admin.v1.AdminService/ListCrons",
          status: { kind: "active" },
          grantedAt: "2026-12-01T10:00:00.000Z",
          granter: { kind: "at_creation" },
        },
      ],
    },
  };

  it("renders accessible DataTables, non-live cron badges, and scoped toggle labels", () => {
    const { body } = render(adminPage, {
      props: { data: sampleAdminData, form: null },
    });

    const tables = extractTables(body);
    assert.equal(tables.length, 2, "expected Background Crons and Granted Permissions tables");

    const [cronsTable, permissionsTable] = tables;

    assertAccessibleTable(cronsTable, "Background Crons", [
      "Cron Key",
      "Schedule",
      "Status",
      "Last Changed",
      "Action",
    ]);
    assertAccessibleTable(permissionsTable, "Granted Permissions", [
      "RPC Method",
      "State",
      "Granted",
      "Origin / Expiry",
    ]);

    // Cron status badges must not be polite live regions, and their decorative dots
    // must be aria-hidden.
    assert.doesNotMatch(cronsTable, /role="status"/);
    const hiddenDots = [...cronsTable.matchAll(/<span[^>]*aria-hidden="true"[^>]*><\/span>/g)];
    assert.equal(hiddenDots.length, 2, "expected aria-hidden decorative dot on each cron badge");
    assert.match(cronsTable, /Enabled/);
    assert.match(cronsTable, /Disabled \(default\)/);

    // Toggle buttons must include cron.key in their accessible names.
    assert.match(
      cronsTable,
      /<button[^>]*aria-label="Turn Off cron cleanup_expired_sessions"[^>]*>[\s\S]*Turn Off/,
    );
    assert.match(
      cronsTable,
      /<button[^>]*aria-label="Turn On cron prune_artifacts"[^>]*>[\s\S]*Turn On/,
    );
  });
});

describe("admin passkeys route accessibility", () => {
  const samplePasskeysData = {
    passkeys: {
      ok: true,
      items: [
        {
          credentialId: "cred-alpha-1234",
          name: "YubiKey 5C",
          addedAt: "2026-12-10T12:00:00.000Z",
        },
        {
          credentialId: "cred-beta-5678",
          name: "Work Laptop",
          addedAt: "2026-12-11T12:00:00.000Z",
        },
      ],
    },
  };

  /**
   * Build a regex matching a passkey removal disclosure toggle button.
   * @param {"true" | "false"} expanded
   * @param {string} credentialId
   * @param {string} label
   * @param {string} text
   */
  function passkeyButtonPattern(expanded, credentialId, label, text) {
    return new RegExp(
      `<button[^>]*aria-expanded="${expanded}"` +
        `[^>]*aria-controls="rm-form-${credentialId}"` +
        `[^>]*aria-label="${label}"[^>]*>[\\s\\S]*${text}`,
    );
  }

  it("exposes collapsed disclosure attributes and passkey-scoped labels by default", () => {
    const { body } = render(passkeysPage, {
      props: { data: samplePasskeysData, form: null },
    });

    assert.match(
      body,
      passkeyButtonPattern("false", "cred-alpha-1234", "Remove passkey YubiKey 5C", "Remove"),
    );
    assert.match(
      body,
      passkeyButtonPattern("false", "cred-beta-5678", "Remove passkey Work Laptop", "Remove"),
    );
    assert.doesNotMatch(body, /id="rm-form-cred-alpha-1234"/);
  });

  it("exposes expanded disclosure state and matching form id when removal form is open", () => {
    const { body } = render(passkeysPage, {
      props: {
        data: samplePasskeysData,
        form: {
          removeCredentialId: "cred-alpha-1234",
          removeError: "Incorrect password",
        },
      },
    });

    assert.match(
      body,
      passkeyButtonPattern(
        "true",
        "cred-alpha-1234",
        "Cancel removing passkey YubiKey 5C",
        "Cancel",
      ),
    );
    assert.match(body, /<form[^>]*id="rm-form-cred-alpha-1234"[^>]*>/);
    assert.match(
      body,
      passkeyButtonPattern("false", "cred-beta-5678", "Remove passkey Work Laptop", "Remove"),
    );
  });
});

describe("machines route accessibility", () => {
  it("renders Machines table with sr-only caption and column scopes", () => {
    const { body } = render(machinesPage, {
      props: {
        data: {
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

    const tables = extractTables(body);
    assert.equal(tables.length, 1);
    assertAccessibleTable(tables[0], "Machines", [
      "machine",
      "status",
      "platform",
      "hardware",
      "slots",
      "labels",
      "capabilities",
      "last heartbeat",
    ]);
  });
});

describe("runs route accessibility", () => {
  it("renders Runs table with sr-only caption and column scopes", () => {
    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          problem: null,
          show: 50,
          paging: { state: "complete" },
          slugs: { 1: "garimpo" },
          runs: [
            {
              id: "42",
              state: "succeeded",
              projectId: "1",
              refName: "refs/heads/main",
              headSha: "0123456789abcdef0123456789abcdef01234567",
              trigger: "manual",
              actor: "lorenzolfm",
              createdAt: "2026-12-13T15:00:00.000Z",
              startedAt: "2026-12-13T15:00:05.000Z",
              finishedAt: "2026-12-13T15:01:05.000Z",
            },
          ],
        },
      },
    });

    const tables = extractTables(body);
    assert.equal(tables.length, 1);
    assertAccessibleTable(tables[0], "Runs", [
      "run",
      "state",
      "project",
      "ref",
      "commit",
      "trigger",
      "created",
      "took",
    ]);
  });
});

describe("projects route accessibility", () => {
  /**
   * Build a regex matching a project run fieldset with sr-only legend and scoped submit button.
   * @param {string} slug
   */
  function projectFieldsetPattern(slug) {
    return new RegExp(
      `<fieldset\\b[^>]*>[\\s\\S]*?` +
        `<legend[^>]*class="[^"]*\\bsr-only\\b[^"]*"[^>]*>Run ${slug}</legend>[\\s\\S]*?` +
        `<button[^>]*aria-label="Run ${slug} now"[^>]*>[\\s\\S]*?Run now[\\s\\S]*?</button>` +
        `[\\s\\S]*?</fieldset>`,
    );
  }

  it("wraps project run forms in fieldsets with sr-only legends and scoped submit labels", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          undeclaredState: { kind: "listed", repos: [] },
          projects: [
            {
              id: "1",
              slug: "ci",
              repository: "lorenzolfm/ci",
              githubRepoId: "1001",
              visibility: "public",
              labels: ["nix"],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: true,
              managedInGit: true,
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: true,
            },
            {
              id: "2",
              slug: "garimpo",
              repository: "lorenzolfm/garimpo",
              githubRepoId: "1002",
              visibility: "public",
              labels: [],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: true,
              managedInGit: false,
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: null,
            },
          ],
        },
        form: null,
      },
    });

    assert.match(body, projectFieldsetPattern("ci"));
    assert.match(body, projectFieldsetPattern("garimpo"));
  });
});
