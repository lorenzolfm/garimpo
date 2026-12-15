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
let runsPage;
/** @type {import("svelte").Component<any>} */
let runDetailPage;
/** @type {import("svelte").Component<any>} */
let machinesPage;
/** @type {typeof import("../src/lib/server/ci").mapProjectSummaries} */
let mapProjectSummaries;
/** @type {typeof import("../src/lib/proto/garimpo/v1/types").ProjectMode} */
let ProjectMode;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ formatMib, workerStatusTone } = await vite.ssrLoadModule("/src/lib/machines.ts"));
  ({ mapProjectSummaries } = await vite.ssrLoadModule("/src/lib/server/ci.ts"));
  ({ ProjectMode } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts"));
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
  runsPage = (await vite.ssrLoadModule("/src/routes/runs/+page.svelte")).default;
  runDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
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
              defaultBranch: "main",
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
              defaultBranch: "trunk",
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
    assert.match(
      body,
      /Shadow mode: posts neutral GitHub checks immediately and yields worker priority/,
    );
    assert.match(body, /value="trunk"/);
    assert.doesNotMatch(body, /lorenzolfm\/homelab/);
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
              defaultBranch: "main",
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
    const listMatch = body.match(/<ul[\s\S]*?<\/ul>/);
    assert.ok(listMatch, "expected projects list");
    assert.doesNotMatch(listMatch[0], /\bshadow\b/);
    assert.doesNotMatch(body, /Shadow mode:/);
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
              defaultBranch: "main",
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
                githubOwner: "lorenzolfm",
                githubRepo: "serialmint",
                githubRepoId: "9001",
                installationId: "519203",
                visibility: "private",
                defaultBranch: "trunk",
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
    assert.match(body, /Use in local form/);
    assert.match(body, /Copy TOML/);
    assert.match(body, /Default branch/);
    assert.match(body, /Gate \(default\)/);
    assert.match(body, /Blocks PR checks and gets priority worker leases\./);
    assert.match(body, /Posts neutral checks immediately and yields worker priority\./);
    assert.doesNotMatch(body, /lorenzolfm\/homelab/);
  });
});

describe("shadow mode on runs and projectSummaries", () => {
  it("maps project summaries preserving slug and mode", () => {
    const summaries = mapProjectSummaries([
      /** @type {any} */ ({ id: 1n, slug: "garimpo", mode: ProjectMode.GATE }),
      /** @type {any} */ ({ id: 2n, slug: "nix-infra", mode: ProjectMode.SHADOW }),
      /** @type {any} */ ({ id: 3n, slug: "legacy", mode: ProjectMode.UNSPECIFIED }),
    ]);
    assert.deepEqual(summaries, {
      1: { slug: "garimpo", mode: "gate" },
      2: { slug: "nix-infra", mode: "shadow" },
      3: { slug: "legacy", mode: "gate" },
    });
  });

  it("renders a shadow badge with hover context on /runs for shadow projects", () => {
    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          problem: null,
          show: 100,
          paging: { state: "complete" },
          projectSummaries: {
            1: { slug: "garimpo", mode: "gate" },
            2: { slug: "nix-infra", mode: "shadow" },
          },
          projects: [
            { id: "1", slug: "garimpo" },
            { id: "2", slug: "nix-infra" },
          ],
          filters: { projectId: null, state: null },
          runs: [
            {
              id: "101",
              projectId: "1",
              trigger: "push",
              refName: "refs/heads/main",
              headSha: "1111111111111111111111111111111111111111",
              actor: "lorenzolfm",
              state: "succeeded",
              cancelReason: null,
              createdAt: "2026-12-15T00:00:00.000Z",
              startedAt: "2026-12-15T00:00:01.000Z",
              finishedAt: "2026-12-15T00:00:10.000Z",
            },
            {
              id: "102",
              projectId: "2",
              trigger: "pull_request",
              refName: "refs/heads/trunk",
              headSha: "2222222222222222222222222222222222222222",
              actor: "lorenzolfm",
              state: "pending",
              cancelReason: null,
              createdAt: "2026-12-15T00:01:00.000Z",
              startedAt: null,
              finishedAt: null,
            },
          ],
        },
      },
    });
    assert.match(body, /nix-infra/);
    assert.match(body, /title="Shadow mode: posts neutral GitHub checks immediately/);
    assert.match(body, />shadow</);
  });

  it("renders shadow badge and inline notice on /runs/[id] for shadow projects", () => {
    const baseRun = {
      id: "102",
      projectId: "2",
      trigger: "pull_request",
      refName: "refs/heads/trunk",
      headSha: "2222222222222222222222222222222222222222",
      actor: "lorenzolfm",
      state: "pending",
      cancelReason: null,
      createdAt: "2026-12-15T00:01:00.000Z",
      startedAt: null,
      finishedAt: null,
    };
    const shadowHtml = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #102",
          run: baseRun,
          jobs: [],
          workerNames: {},
          project: { slug: "nix-infra", repository: "lorenzolfm/nix-infra", mode: "shadow" },
        },
        form: null,
      },
    }).body;
    assert.match(shadowHtml, />shadow</);
    assert.match(
      shadowHtml,
      /Shadow mode: posts neutral GitHub checks immediately and yields worker priority/,
    );

    const gateHtml = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #102",
          run: baseRun,
          jobs: [],
          workerNames: {},
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
        },
        form: null,
      },
    }).body;
    assert.doesNotMatch(gateHtml, /Shadow mode:/);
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
    assert.match(workerStatusTone("online"), /emerald/);
    assert.match(workerStatusTone("revoked"), /rose/);
    assert.match(workerStatusTone("offline"), /zinc/);
  });
});
