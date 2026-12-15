import assert from "node:assert/strict";
import { performance } from "node:perf_hooks";
import { after, before, describe, it } from "node:test";
import { Server, ServerCredentials, status as grpcStatus } from "@grpc/grpc-js";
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
          undeclaredState: new Promise(() => {}),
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
    assert.match(body, /role="status"[^>]*>[\s\S]*Loading undeclared repositories…/);
  });

  it("omits shadow badge for gating-only projects", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          undeclaredState: new Promise(() => {}),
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
          undeclaredState: new Promise(() => {}),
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

describe("projects loader", () => {
  /** @type {import("@grpc/grpc-js").Server} */
  let controlService;
  /** @type {import("vite").ViteDevServer} */
  let loaderVite;
  /** @type {string | undefined} */
  let previousGrpcUrl;
  /** @type {any} */
  let loadProjectsPage;
  /** @type {boolean} */
  let failUndeclared = false;
  /** @type {number} */
  let undeclaredDelayMs = 250;

  before(async () => {
    const { ListProjectsResponse, ListUndeclaredReposResponse } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/control.ts",
    );
    const { ProjectMode, ProjectVisibility } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/types.ts",
    );

    controlService = new Server();
    controlService.addService(
      {
        listProjects: {
          path: "/garimpo.v1.ControlService/ListProjects",
          requestStream: false,
          responseStream: false,
          requestSerialize: (/** @type {Buffer} */ value) => value,
          requestDeserialize: (/** @type {Buffer} */ bytes) => bytes,
          responseSerialize: (/** @type {Buffer} */ value) => value,
          responseDeserialize: (/** @type {Buffer} */ bytes) => bytes,
        },
        listUndeclaredRepos: {
          path: "/garimpo.v1.ControlService/ListUndeclaredRepos",
          requestStream: false,
          responseStream: false,
          requestSerialize: (/** @type {Buffer} */ value) => value,
          requestDeserialize: (/** @type {Buffer} */ bytes) => bytes,
          responseSerialize: (/** @type {Buffer} */ value) => value,
          responseDeserialize: (/** @type {Buffer} */ bytes) => bytes,
        },
      },
      {
        listProjects: (
          /** @type {import("@grpc/grpc-js").ServerUnaryCall<Buffer, Buffer>} */ _call,
          /** @type {import("@grpc/grpc-js").sendUnaryData<Buffer>} */ callback,
        ) => {
          const payload = ListProjectsResponse.toBinary({
            projects: [
              {
                id: 1n,
                slug: "garimpo",
                githubOwner: "lorenzolfm",
                githubRepo: "garimpo",
                githubRepoId: 1004n,
                installationId: 42n,
                visibility: ProjectVisibility.PUBLIC,
                mode: ProjectMode.GATE,
                defaultLabels: ["nix"],
                enabled: true,
                managedInGit: true,
              },
            ],
          });
          callback(null, Buffer.from(payload));
        },
        listUndeclaredRepos: (
          /** @type {import("@grpc/grpc-js").ServerUnaryCall<Buffer, Buffer>} */ _call,
          /** @type {import("@grpc/grpc-js").sendUnaryData<Buffer>} */ callback,
        ) => {
          setTimeout(() => {
            if (failUndeclared) {
              callback({ code: grpcStatus.DEADLINE_EXCEEDED, details: "github timeout" });
              return;
            }
            const payload = ListUndeclaredReposResponse.toBinary({
              outcome: {
                oneofKind: "listed",
                listed: {
                  repos: [
                    {
                      githubOwner: "lorenzolfm",
                      githubRepo: "serialmint",
                      githubRepoId: 9001n,
                      installationId: 42n,
                      visibility: ProjectVisibility.PRIVATE,
                      defaultBranch: "main",
                      archived: false,
                      suggestedSlug: "serialmint",
                      projectsTomlSnippet:
                        '[[projects]]\nslug = "serialmint"\nrepo = "lorenzolfm/serialmint"',
                    },
                  ],
                },
              },
            });
            callback(null, Buffer.from(payload));
          }, undeclaredDelayMs);
        },
      },
    );

    const controlPort = await new Promise((resolve, reject) =>
      controlService.bindAsync("127.0.0.1:0", ServerCredentials.createInsecure(), (error, port) =>
        error ? reject(error) : resolve(port),
      ),
    );
    previousGrpcUrl = process.env.GARIMPO_GRPC_URL;
    process.env.GARIMPO_GRPC_URL = `127.0.0.1:${controlPort}`;

    loaderVite = await createServer({
      logLevel: "error",
      server: { middlewareMode: true, hmr: false, ws: false },
      appType: "custom",
    });
    ({ load: loadProjectsPage } = await loaderVite.ssrLoadModule(
      "/src/routes/projects/+page.server.ts",
    ));
  });

  after(async () => {
    if (previousGrpcUrl === undefined) {
      delete process.env.GARIMPO_GRPC_URL;
    } else {
      process.env.GARIMPO_GRPC_URL = previousGrpcUrl;
    }
    await loaderVite.close();
    controlService.forceShutdown();
  });

  it("resolves without waiting on a delayed listUndeclaredRepos call", async () => {
    failUndeclared = false;
    undeclaredDelayMs = 250;

    const startedAt = performance.now();
    const data = await loadProjectsPage({});
    const loadElapsedMs = performance.now() - startedAt;

    assert.equal(data.projects.length, 1);
    assert.equal(data.projects[0].slug, "garimpo");
    assert.ok(data.undeclaredState instanceof Promise);
    assert.ok(
      loadElapsedMs < undeclaredDelayMs / 2,
      `expected load to resolve before ${undeclaredDelayMs}ms delay, ` +
        `took ${loadElapsedMs.toFixed(1)}ms`,
    );

    const undeclared = await data.undeclaredState;
    assert.equal(undeclared.kind, "listed");
    assert.equal(undeclared.repos.length, 1);
    assert.equal(undeclared.repos[0].repository, "lorenzolfm/serialmint");
  });

  it("resolves undeclaredState to error instead of rejecting on gRPC failure", async () => {
    failUndeclared = true;
    undeclaredDelayMs = 20;

    const data = await loadProjectsPage({});
    const undeclared = await data.undeclaredState;
    assert.equal(undeclared.kind, "error");
    assert.equal(undeclared.problem, "github timeout");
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
