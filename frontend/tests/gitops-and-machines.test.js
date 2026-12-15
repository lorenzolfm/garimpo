import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/machines").formatMib} */
let formatMib;
/** @type {typeof import("../src/lib/machines").workerStatusTone} */
let workerStatusTone;
/** @type {import("svelte").Component<any>} */
let projectsPage;
/** @type {import("svelte").Component<any>} */
let machinesPage;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ formatMib, workerStatusTone } = await vite.ssrLoadModule("/src/lib/machines.ts"));
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
  machinesPage = (await vite.ssrLoadModule("/src/routes/machines/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

describe("projects page", () => {
  it("marks git-managed projects read-only, shows flake checks, and disables Run now", () => {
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
              mode: "gate",
              labels: ["nix", "homelab-2"],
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
              slug: "elo",
              repository: "lorenzolfm/elo",
              githubRepoId: "1002",
              visibility: "private",
              mode: "shadow",
              labels: [],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: false,
              managedInGit: true,
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: false,
            },
          ],
        },
        form: null,
      },
    });
    assert.match(body, /managed in git/);
    assert.match(body, /shadow/);
    assert.match(body, /Read-only; edit/);
    assert.match(body, /trusted: lorenzolfm/);
    assert.match(body, /labels: nix, homelab-2/);
    assert.match(body, /disabled/);
    assert.match(body, /checks\.x86_64-linux/);
    assert.match(body, /no checks\.x86_64-linux/);
    assert.match(body, /Last run found no[\s\S]*checks\.x86_64-linux/);
  });

  it("omits shadow badge for gating-only projects", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          undeclaredState: { kind: "listed", repos: [] },
          projects: [
            {
              id: "4",
              slug: "garimpo",
              repository: "lorenzolfm/garimpo",
              githubRepoId: "1004",
              visibility: "public",
              mode: "gate",
              labels: ["nix"],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: true,
              managedInGit: true,
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: null,
            },
          ],
        },
        form: null,
      },
    });
    assert.doesNotMatch(body, /\bshadow\b/);
  });

  it("fails loudly when the GitHub App cannot see a declared repository", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          undeclaredState: { kind: "listed", repos: [] },
          projects: [
            {
              id: "3",
              slug: "hohoyou",
              repository: "lorenzolfm/hohoyou",
              githubRepoId: null,
              visibility: "private",
              mode: "gate",
              labels: ["nix"],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: true,
              managedInGit: true,
              appInstalled: false,
              appVisible: false,
              lastRunHasX8664LinuxChecks: null,
            },
          ],
        },
        form: null,
      },
    });
    assert.match(body, /GitHub App cannot see 1 declared repository/);
    assert.match(body, /App not installed/);
    assert.match(body, /Repo ID unresolved/);
    assert.match(body, /Install the GitHub App on[\s\S]*lorenzolfm\/hohoyou/);
    assert.match(body, /checks\.x86_64-linux: not checked/);
    assert.match(body, /<button[^>]*disabled[^>]*>[\s\S]*Run now/);
  });

  it("lists undeclared visible repositories with ready-to-paste projects.toml entries", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          projects: [],
          undeclaredState: {
            kind: "listed",
            repos: [
              {
                repository: "lorenzolfm/serialmint",
                githubRepoId: "9001",
                visibility: "private",
                defaultBranch: "main",
                archived: false,
                suggestedSlug: "serialmint",
                projectsTomlSnippet:
                  '[[projects]]\nslug = "serialmint"\nrepo = "lorenzolfm/serialmint"',
              },
            ],
          },
        },
        form: null,
      },
    });
    assert.match(body, /Undeclared repositories/);
    assert.match(body, /lorenzolfm\/serialmint/);
    assert.match(body, /\[\[projects\]\]/);
    assert.match(body, /slug = "serialmint"/);
    assert.match(body, /repo = "lorenzolfm\/serialmint"/);
    assert.match(body, /Copy TOML/);
  });
});

describe("machines page", () => {
  it("shows enrolled machines online with platform, hardware, and labels", () => {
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
              capabilities: ["nix", "podman"],
              labels: ["homelab-2", "nix"],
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
    assert.match(body, /homelab-2/);
    assert.match(body, /online/);
    assert.match(body, /linux\/x86_64/);
    assert.match(body, /16c/);
    assert.match(body, /32\.0 GiB/);
    assert.match(body, /nix, podman/);
  });

  it("explains CLI enrollment when no machines are paired yet", () => {
    const { body } = render(machinesPage, {
      props: {
        data: { pageTitle: "Machines", problem: null, workers: [] },
      },
    });
    assert.match(body, /garimpo admin pairing-token create/);
    assert.match(body, /--token-file/);
  });

  it("formats MiB safely and rejects empty or invalid strings", () => {
    assert.equal(formatMib(""), "—");
    assert.equal(formatMib("   "), "—");
    assert.equal(formatMib("-1"), "—");
    assert.equal(formatMib(512), "512 MiB");
    assert.equal(formatMib("2048"), "2.0 GiB");
    assert.equal(workerStatusTone("online"), "ok");
    assert.equal(workerStatusTone("draining"), "warning");
    assert.equal(workerStatusTone("revoked"), "error");
    assert.equal(workerStatusTone("offline"), "neutral");
    assert.equal(workerStatusTone("unknown"), "neutral");
  });
});
