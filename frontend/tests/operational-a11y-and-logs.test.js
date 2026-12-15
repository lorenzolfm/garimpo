import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let runDetailPage;
/** @type {import("svelte").Component<any>} */
let runsPage;
/** @type {import("svelte").Component<any>} */
let projectsPage;
/** @type {import("svelte").Component<any>} */
let machinesPage;
/** @type {import("svelte").Component<any>} */
let adminPage;
/** @type {import("svelte").Component<any>} */
let adminTotpPage;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  runDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
  runsPage = (await vite.ssrLoadModule("/src/routes/runs/+page.svelte")).default;
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
  machinesPage = (await vite.ssrLoadModule("/src/routes/machines/+page.svelte")).default;
  adminPage = (await vite.ssrLoadModule("/src/routes/admin/+page.svelte")).default;
  adminTotpPage = (await vite.ssrLoadModule("/src/routes/admin/totp/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

const sampleRun = {
  id: "142",
  projectId: "1",
  trigger: "push",
  refName: "refs/heads/main",
  headSha: "a8f3c1d9e0f1234567890abcdef1234567890abc",
  actor: "lorenzo",
  state: "running",
  cancelReason: null,
  createdAt: "2026-12-14T14:22:08.000Z",
  startedAt: "2026-12-14T14:22:10.000Z",
  finishedAt: null,
};

const sampleJob = {
  id: "job-1",
  name: "nix-flake-check",
  kind: "flake_check",
  state: "running",
  attempt: 1,
  maxAttempts: 1,
  workerId: "eu-west-01",
  exitCode: null,
  summary: null,
  leaseExpiresAt: null,
  startedAt: "2026-12-14T14:22:14.000Z",
  finishedAt: null,
};

describe("operational contrast and target sizes", () => {
  it("renders /runs/[id] with accessible tokens, min-h-9 targets, and log controls", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #142",
          run: sampleRun,
          jobs: [sampleJob],
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo" },
        },
        form: null,
      },
    });

    assert.doesNotMatch(body, /\btext-zinc-500\b/);
    assert.doesNotMatch(body, /\btext-zinc-600\b/);
    assert.match(body, /text-fg-secondary/);
    assert.match(body, /text-fg-muted/);
    assert.match(body, /<a[^>]*href="\/runs"[^>]*min-h-9[^>]*>[\s\S]*← Runs/);
    assert.match(body, /<button[^>]*type="button"[^>]*min-h-9[^>]*>[\s\S]*Cancel run/);
    assert.doesNotMatch(body, /action="\?\/cancel"/);
    assert.match(body, /<button[^>]*disabled[^>]*min-h-9[^>]*>[\s\S]*Copy logs/);
    assert.match(body, /<div class="relative">\s*<pre/);
    assert.match(body, /aria-live="polite"/);
  });

  it("renders /runs with accessible table headers and min-h-7 run links", () => {
    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          problem: null,
          runs: [sampleRun],
          slugs: { 1: "garimpo" },
          show: 50,
          paging: { state: "done" },
        },
      },
    });

    assert.doesNotMatch(body, /\btext-zinc-500\b/);
    assert.match(body, /<thead[^>]*text-fg-secondary/);
    assert.match(body, /<a[^>]*href="\/runs\/142"[^>]*min-h-7[^>]*>#142<\/a>/);
  });

  it("renders /projects with accessible labels, placeholders, and min-h-7 repository link", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          projects: [
            {
              id: "1",
              slug: "garimpo",
              repository: "lorenzolfm/garimpo",
              githubRepoId: "1001",
              visibility: "public",
              labels: ["nix"],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: false,
              managedInGit: true,
              mode: "active",
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: null,
            },
          ],
          undeclaredState: { kind: "ok", repos: [] },
        },
        form: null,
      },
    });

    assert.doesNotMatch(body, /\btext-zinc-500\b/);
    assert.doesNotMatch(body, /\bplaceholder:text-zinc-600\b/);
    assert.match(body, /placeholder:text-fg-muted/);
    const repoLink = new RegExp(
      '<a[^>]*href="https://github\\.com/lorenzolfm/garimpo"[^>]*min-h-7[^>]*>' +
        "lorenzolfm/garimpo</a>",
    );
    assert.match(body, repoLink);
  });

  it("renders /machines with accessible table headers", () => {
    const { body } = render(machinesPage, {
      props: {
        data: {
          pageTitle: "Machines",
          problem: null,
          workers: [
            {
              id: "7",
              name: "eu-west-01",
              status: "online",
              os: "linux",
              arch: "x86_64",
              cpuCores: 8,
              memoryMib: 16384,
              diskFreeMib: "102400",
              capabilities: ["nix"],
              labels: ["nix"],
              maxConcurrency: 2,
              paused: false,
              acceptingWork: true,
              lastHeartbeatAt: "2026-12-14T14:22:00.000Z",
              revokedAt: null,
            },
          ],
        },
      },
    });

    assert.doesNotMatch(body, /\btext-zinc-500\b/);
    assert.match(body, /<thead[^>]*text-fg-secondary/);
  });

  it("renders /admin with min-h-9 card links and accessible cron metadata", () => {
    const { body } = render(adminPage, {
      props: {
        data: {
          pageTitle: "Admin",
          publicId: "adm_1234567890",
          passkeys: { status: "ok", items: [] },
          crons: {
            status: "ok",
            items: [
              {
                key: "cleanup",
                intervalSeconds: 3600,
                timeoutSeconds: 300,
                state: { kind: "never_changed" },
              },
              {
                key: "sync",
                intervalSeconds: 600,
                timeoutSeconds: 60,
                state: {
                  kind: "changed",
                  enabled: true,
                  at: "2026-12-14T12:00:00.000Z",
                  by: "adm_1234567890",
                },
              },
            ],
          },
          permissions: { status: "ok", items: [], truncated: false },
        },
        form: null,
      },
    });

    assert.doesNotMatch(body, /\btext-zinc-500\b/);
    assert.doesNotMatch(body, /\btext-zinc-600\b/);
    assert.match(body, /<a[^>]*href="\/admin\/password"[^>]*min-h-9[^>]*>[\s\S]*Change password/);
    assert.match(body, /<a[^>]*href="\/admin\/totp"[^>]*min-h-9[^>]*>[\s\S]*Manage TOTP/);
    assert.match(body, /<a[^>]*href="\/admin\/passkeys"[^>]*min-h-9[^>]*>[\s\S]*Manage passkeys/);
    assert.match(body, /text-fg-muted[^>]*>Never changed<\/span>/);
  });

  it("renders /admin/totp with accessible placeholders and min-h-9 copy buttons", () => {
    const { body } = render(adminTotpPage, {
      props: {
        form: {
          enrollment: {
            secret: "JBSWY3DPEHPK3PXP",
            otpauthUri: "otpauth://totp/garimpo:admin?secret=JBSWY3DPEHPK3PXP",
          },
        },
      },
    });

    assert.doesNotMatch(body, /\bplaceholder-zinc-500\b/);
    assert.match(body, /placeholder:text-fg-muted/);
  });
});
