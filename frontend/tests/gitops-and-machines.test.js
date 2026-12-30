import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { Server, ServerCredentials, status as grpcStatus } from "@grpc/grpc-js";
import { createServer } from "vite";

const NO_PUBLISHERS = {
  kind: /** @type {const} */ ("loaded"),
  inventory: { machines: [], machinesMax: 64, usedBytes: "0", maxBytes: "10737418240" },
};

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/machines").formatMib} */
let formatMib;
/** @type {typeof import("../src/lib/machines").workerStatusTone} */
let workerStatusTone;
/** @type {typeof import("../src/lib/machines")} */
let machinesLib;
/** @type {typeof import("../src/lib/runs")} */
let runsLib;
/** @type {Record<string, (event: any) => Promise<any>>} */
let machinesActions;
/** @type {typeof import("../src/lib/server/grpc").control} */
let control;
/** @type {typeof import("../src/lib/projects").projectStatus} */
let projectStatus;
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
/** @type {typeof import("../src/lib/server/ci").workerView} */
let workerView;
/** @type {typeof import("../src/lib/proto/garimpo/v1/types").ProjectMode} */
let ProjectMode;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  machinesLib = /** @type {typeof import("../src/lib/machines")} */ (
    await vite.ssrLoadModule("/src/lib/machines.ts")
  );
  runsLib = /** @type {typeof import("../src/lib/runs")} */ (
    await vite.ssrLoadModule("/src/lib/runs.ts")
  );
  ({ formatMib, workerStatusTone } = machinesLib);
  ({ control } = await vite.ssrLoadModule("/src/lib/server/grpc.ts"));
  ({ actions: machinesActions } = await vite.ssrLoadModule("/src/routes/machines/+page.server.ts"));
  ({ mapProjectSummaries, workerView } = await vite.ssrLoadModule("/src/lib/server/ci.ts"));
  ({ ProjectMode } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts"));
  ({ projectStatus } = await vite.ssrLoadModule("/src/lib/projects.ts"));
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
  runsPage = (await vite.ssrLoadModule("/src/routes/runs/+page.svelte")).default;
  runDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
  machinesPage = (await vite.ssrLoadModule("/src/routes/machines/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

describe("projects page", () => {
  it("consolidates status pills, metadata line, and single diagnostic note per row", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          undeclaredState: new Promise(() => {}),
          projects: [
            {
              id: "1",
              slug: "garimpo",
              repository: "lorenzolfm/garimpo",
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
              enabled: true,
              managedInGit: true,
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: false,
            },
            {
              id: "5",
              slug: "paused-repo",
              repository: "lorenzolfm/paused-repo",
              githubRepoId: "1005",
              defaultBranch: "main",
              visibility: "private",
              mode: "gate",
              labels: [],
              trustedAuthors: [],
              allowForks: false,
              enabled: false,
              managedInGit: true,
              appInstalled: false,
              appVisible: false,
              lastRunHasX8664LinuxChecks: false,
            },
          ],
        },
        form: null,
      },
    });
    assert.match(body, />Ready</);
    assert.match(body, />No Linux checks</);
    assert.match(body, />Shadow</);
    assert.match(body, />Disabled</);
    assert.match(body, /managed in git/);
    assert.match(
      body,
      /Shadow mode: posts neutral GitHub checks immediately and yields worker priority/,
    );
    assert.match(body, /aria-label="Run elo"[^>]*>(?:<!--[^>]*-->)*Run…/);
    assert.match(body, /disabled=""[^>]*aria-label="Run paused-repo"/);
    assert.doesNotMatch(body, /lorenzolfm\/homelab/);
    assert.doesNotMatch(body, /trusted: lorenzolfm/);
    assert.doesNotMatch(body, /labels: nix, homelab-2/);
    assert.match(body, /Last run found no[\s\S]*checks\.x86_64-linux/);
    assert.match(body, /role="status"[^>]*>[\s\S]*Loading undeclared repositories…/);
    assert.doesNotMatch(body, /Install the GitHub App on/);
    assert.doesNotMatch(body, /GitHub App cannot see/);
    assert.doesNotMatch(body, /Read-only; edit/);
    assert.doesNotMatch(body, /no checks\.x86_64-linux/);
  });

  it("omits shadow badge for gating-only projects and marks unchecked repos", () => {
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
    assert.match(body, />Unchecked</);
    const listMatch = body.match(/<ul[\s\S]*?<\/ul>/);
    assert.ok(listMatch, "expected projects list");
    assert.doesNotMatch(listMatch[0], /\bShadow\b/i);
    assert.doesNotMatch(body, /Shadow mode:/);
  });

  it("uses one top alert banner and one plain inline diagnostic for invisible repos", () => {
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
              lastRunHasX8664LinuxChecks: false,
            },
          ],
        },
        form: null,
      },
    });
    assert.match(body, /GitHub App cannot see 1 declared repository/);
    assert.match(body, />App access needed</);
    assert.doesNotMatch(body, /App not installed/);
    assert.doesNotMatch(body, /Repo ID unresolved/);
    assert.match(
      body,
      /Install the GitHub App on[\s\S]*lorenzolfm\/hohoyou[\s\S]*repository ID unresolved/,
    );
    assert.doesNotMatch(body, /Last run found no/);
    assert.equal((body.match(/role="alert"/g) ?? []).length, 1);
    assert.match(body, /<button[^>]*disabled[^>]*>[\s\S]*Run…/);
  });

  it("renders generic projects.toml guidance, labeled copy buttons, and live region", () => {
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
    assert.doesNotMatch(body, /lorenzolfm\/homelab/);
    assert.match(body, /Paste an\s+entry into the[\s\S]*projects\.toml[\s\S]*repository/);
    assert.match(body, /lorenzolfm\/serialmint/);
    assert.match(body, /\[\[projects\]\]/);
    assert.match(body, /slug = "serialmint"/);
    assert.match(body, /repo = "lorenzolfm\/serialmint"/);
    assert.match(body, /Use in local form/);
    assert.match(body, /aria-label="Copy TOML snippet for lorenzolfm\/serialmint"/);
    assert.match(body, /Copy TOML/);
    assert.match(body, /role="status"[^>]*aria-live="polite"[^>]*aria-atomic="true"/);
    assert.match(body, /Default branch/);
    assert.match(body, /Gate \(default\)/);
    assert.match(body, /Blocks PR checks and gets priority worker leases\./);
    assert.match(body, /Posts neutral checks immediately and yields worker priority\./);
  });
});

describe("shadow mode on runs and projectSummaries", () => {
  it("maps project summaries preserving slug, mode, and holdBotPullRequests", () => {
    const summaries = mapProjectSummaries([
      { id: 1n, slug: "garimpo", mode: ProjectMode.GATE, holdBotPullRequests: true },
      { id: 2n, slug: "nix-infra", mode: ProjectMode.SHADOW, holdBotPullRequests: false },
      { id: 3n, slug: "legacy", mode: ProjectMode.UNSPECIFIED, holdBotPullRequests: false },
    ]);
    assert.deepEqual(summaries, {
      1: { slug: "garimpo", mode: "gate", holdBotPullRequests: true },
      2: { slug: "nix-infra", mode: "shadow", holdBotPullRequests: false },
      3: { slug: "legacy", mode: "gate", holdBotPullRequests: false },
    });
  });

  it("rejects duplicate project IDs and oversized summary lists", () => {
    const project = {
      id: 1n,
      slug: "api",
      mode: ProjectMode.SHADOW,
      holdBotPullRequests: false,
    };
    assert.throws(() => mapProjectSummaries([project, project]), /repeated project/);
    assert.throws(() => mapProjectSummaries(Array(201).fill(project)), /requested limit/);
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
              priority: "high",
              priorityReason: "push",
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
              priority: "normal",
              priorityReason: "human_sender",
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

describe("project helpers", () => {
  it("derives primary status pill with clear precedence", () => {
    assert.deepEqual(
      projectStatus({
        enabled: false,
        appVisible: false,
        lastRunHasX8664LinuxChecks: false,
      }),
      { kind: "disabled", label: "Disabled", tone: "neutral" },
    );
    assert.deepEqual(
      projectStatus({
        enabled: true,
        appVisible: false,
        lastRunHasX8664LinuxChecks: true,
      }),
      { kind: "app_access_needed", label: "App access needed", tone: "error" },
    );
    assert.deepEqual(
      projectStatus({
        enabled: true,
        appVisible: true,
        lastRunHasX8664LinuxChecks: false,
      }),
      { kind: "no_linux_checks", label: "No Linux checks", tone: "warning" },
    );
    assert.deepEqual(
      projectStatus({
        enabled: true,
        appVisible: true,
        lastRunHasX8664LinuxChecks: true,
      }),
      { kind: "ready", label: "Ready", tone: "ok" },
    );
    assert.deepEqual(
      projectStatus({
        enabled: true,
        appVisible: true,
        lastRunHasX8664LinuxChecks: null,
      }),
      { kind: "unchecked", label: "Unchecked", tone: "neutral" },
    );
  });

  it("rejects invalid projectStatus inputs", () => {
    assert.throws(
      () =>
        projectStatus(
          /** @type {any} */ ({
            enabled: false,
            appVisible: true,
            lastRunHasX8664LinuxChecks: undefined,
          }),
        ),
      /lastRunHasX8664LinuxChecks/,
    );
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
  /** @typedef {import("@grpc/grpc-js").sendUnaryData<Buffer>} DiscoveryCallback */
  /** @type {(callback: DiscoveryCallback) => void} */
  let respondToDiscovery;
  /** @type {Buffer} */
  let listedRepos;
  const projectsUrl = new URL("http://localhost/projects");

  before(async () => {
    const { ListProjectsResponse, ListRunsResponse, ListUndeclaredReposResponse } =
      await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts");
    const { ProjectMode, ProjectVisibility } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/types.ts",
    );

    const emptyRuns = Buffer.from(ListRunsResponse.toBinary({ runs: [] }));

    listedRepos = Buffer.from(
      ListUndeclaredReposResponse.toBinary({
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
      }),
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
        listRuns: {
          path: "/garimpo.v1.ControlService/ListRuns",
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
          respondToDiscovery(callback);
        },
        listRuns: (
          /** @type {import("@grpc/grpc-js").ServerUnaryCall<Buffer, Buffer>} */ _call,
          /** @type {import("@grpc/grpc-js").sendUnaryData<Buffer>} */ callback,
        ) => {
          callback(null, emptyRuns);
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

  it("returns projects while repository discovery is pending", { timeout: 15_000 }, async () => {
    /** @type {PromiseWithResolvers<DiscoveryCallback>} */
    const request = Promise.withResolvers();
    respondToDiscovery = request.resolve;

    const data = await loadProjectsPage({ depends: () => {}, url: projectsUrl });
    assert.equal(data.projects.length, 1);
    assert.equal(data.projects[0].slug, "garimpo");
    assert.ok(data.undeclaredState instanceof Promise);

    const reply = await request.promise;
    reply(null, listedRepos);
    const undeclared = await data.undeclaredState;
    assert.equal(undeclared.kind, "listed");
    assert.equal(undeclared.repos.length, 1);
    assert.equal(undeclared.repos[0].repository, "lorenzolfm/serialmint");
  });

  it("serves the repository snippet as HTML when following the no-script link", async () => {
    respondToDiscovery = (reply) => reply(null, listedRepos);
    const data = await loadProjectsPage({ depends: () => {}, url: projectsUrl });
    const pending = render(projectsPage, { props: { data, form: null } });
    const link = pending.body.match(/<noscript>\s*<a[^>]*href="([^"]+)"/);
    assert.ok(link, "the loading section must offer a no-script link");
    await data.undeclaredState;

    const url = new URL(link[1], projectsUrl);
    const loaded = await loadProjectsPage({ depends: () => {}, url });
    const { body } = render(projectsPage, { props: { data: loaded, form: null } });
    assert.match(body, /<code>\[\[projects\]\][\s\S]*lorenzolfm\/serialmint/);
    assert.doesNotMatch(body, /Loading undeclared repositories/);
  });

  it("resolves undeclaredState to error instead of rejecting on gRPC failure", async () => {
    respondToDiscovery = (reply) =>
      reply({ code: grpcStatus.DEADLINE_EXCEEDED, details: "github timeout" });

    const data = await loadProjectsPage({ depends: () => {}, url: projectsUrl });
    const undeclared = await data.undeclaredState;
    assert.equal(undeclared.kind, "error");
    assert.equal(undeclared.problem, "Control plane request timed out. Please try again.");
  });
});

describe("machines page", () => {
  it("shows enrolled machines online with platform, hardware, and labels", () => {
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
    assert.match(body, /Linux \/ x86-64/);
    assert.match(body, /16 cores/);
    assert.match(body, /32\.0 GiB RAM/);
    assert.match(body, />nix</);
    assert.match(body, />podman</);
  });

  it("explains CLI enrollment when no machines are paired yet", () => {
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [],
        },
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
    assert.equal(workerStatusTone("gated"), "warning");
    assert.equal(workerStatusTone("draining"), "warning");
    assert.equal(workerStatusTone("revoked"), "error");
    assert.equal(workerStatusTone("offline"), "neutral");
    assert.equal(workerStatusTone("unknown"), "neutral");
  });

  it("renders inline worker controls and hides mutations for revoked workers", () => {
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [
            {
              id: "1",
              name: "homelab-2",
              status: "online",
              os: "linux",
              arch: "x86_64",
              cpuCores: 16,
              memoryMib: 65536,
              diskFreeMib: "422400",
              capabilities: ["nix"],
              labels: ["homelab", "nix"],
              maxConcurrency: 4,
              paused: false,
              acceptingWork: true,
              lastHeartbeatAt: "2026-12-13T15:00:00.000Z",
              revokedAt: null,
            },
            {
              id: "2",
              name: "nixos",
              status: "online",
              os: "linux",
              arch: "x86_64",
              cpuCores: 12,
              memoryMib: 32768,
              diskFreeMib: "184525",
              capabilities: ["nix"],
              labels: ["workstation", "nix"],
              maxConcurrency: 2,
              paused: true,
              acceptingWork: false,
              lastHeartbeatAt: "2026-12-13T15:00:00.000Z",
              revokedAt: null,
            },
            {
              id: "3",
              name: "macbook-m3",
              status: "draining",
              os: "darwin",
              arch: "aarch64",
              cpuCores: 10,
              memoryMib: 24576,
              diskFreeMib: "97280",
              capabilities: ["nix"],
              labels: ["darwin", "arm64"],
              maxConcurrency: 2,
              paused: false,
              acceptingWork: false,
              lastHeartbeatAt: "2026-12-13T15:00:00.000Z",
              revokedAt: null,
            },
            {
              id: "4",
              name: "old-mini",
              status: "revoked",
              os: "linux",
              arch: "x86_64",
              cpuCores: 4,
              memoryMib: 8192,
              diskFreeMib: "22528",
              capabilities: [],
              labels: ["homelab"],
              maxConcurrency: 1,
              paused: false,
              acceptingWork: false,
              lastHeartbeatAt: "2026-12-10T15:00:00.000Z",
              revokedAt: "2026-12-10T16:00:00.000Z",
            },
          ],
        },
        form: null,
      },
    });
    assert.match(body, /Pair machine/);
    assert.match(body, /aria-label="Fleet capacity summary"/);
    assert.match(body, /action="\?\/togglePause"/);
    assert.match(body, /name="drain"/);
    assert.match(body, /action="\?\/undrain"/);
    assert.doesNotMatch(body, /action="\?\/drain"/);
    assert.match(body, />Pause</);
    assert.match(body, />Resume</);
    assert.match(body, />Drain</);
    assert.match(body, />Undrain</);
    assert.match(body, />Edit</);
    assert.match(body, />Revoke</);
    assert.match(body, />not accepting work</);
    const oldMiniRow = body.slice(body.indexOf("old-mini"));
    assert.match(oldMiniRow, />Revoked</);
    assert.doesNotMatch(oldMiniRow, /action="\?\/togglePause"/);
    assert.doesNotMatch(oldMiniRow, /action="\?\/drain"/);
    assert.doesNotMatch(oldMiniRow, /action="\?\/undrain"/);
    assert.doesNotMatch(oldMiniRow, />not accepting work</);
  });

  it("requires inline confirmation before submitting drain", () => {
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          controls: { pair: false, edit: null, drain: "1", revoke: null },
          workers: [
            {
              id: "1",
              name: "homelab-2",
              status: "online",
              os: "linux",
              arch: "x86_64",
              cpuCores: 16,
              memoryMib: 65536,
              diskFreeMib: "422400",
              capabilities: ["nix"],
              labels: ["homelab"],
              maxConcurrency: 4,
              paused: false,
              acceptingWork: true,
              lastHeartbeatAt: "2026-12-13T15:00:00.000Z",
              revokedAt: null,
            },
          ],
        },
        form: null,
      },
    });
    assert.match(body, /Drain homelab-2\?/);
    assert.match(body, /action="\?\/drain"/);
    assert.match(body, /id="confirm-drain-1"/);
    assert.match(body, />Confirm drain</);
    assert.match(body, /aria-label="Cancel drain homelab-2"/);
  });

  it("renders Drain and Revoke confirmations in full-width rows with stable actions", () => {
    const worker = {
      id: "1",
      name: "homelab-2",
      status: "online",
      os: "linux",
      arch: "x86_64",
      cpuCores: 16,
      memoryMib: 65536,
      diskFreeMib: "422400",
      capabilities: ["nix"],
      labels: ["homelab"],
      maxConcurrency: 4,
      paused: false,
      acceptingWork: true,
      lastHeartbeatAt: "2026-12-13T15:00:00.000Z",
      revokedAt: null,
    };

    const drainHtml = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          controls: { pair: false, edit: null, drain: "1", revoke: null },
          workers: [worker],
        },
        form: null,
      },
    }).body;
    assert.match(drainHtml, /id="drain-row-1"[^>]*class="[^"]*bg-status-warning-bg/);
    assert.match(drainHtml, /id="drain-row-1"[\s\S]*?<td colspan="6"/);
    assert.match(drainHtml, /id="cancel-drain-1"/);
    assert.match(
      drainHtml,
      /id="drain-btn-1"[^>]*name="cancel"[^>]*aria-expanded="true"[^>]*aria-controls="drain-row-1"/,
    );
    assert.match(drainHtml, /aria-label="Cancel drain confirmation for homelab-2"/);
    assert.match(drainHtml, /id="edit-btn-1"/);
    assert.match(drainHtml, /id="revoke-btn-1"/);
    assert.match(drainHtml, /id="confirm-drain-1"[^>]*class="[^"]*border-status-warning-dot/);

    const revokeHtml = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          controls: { pair: false, edit: null, drain: null, revoke: "1" },
          workers: [worker],
        },
        form: null,
      },
    }).body;
    assert.match(revokeHtml, /id="revoke-row-1"[^>]*class="[^"]*bg-status-error-bg/);
    assert.match(revokeHtml, /id="revoke-row-1"[\s\S]*?<td colspan="6"/);
    assert.match(revokeHtml, /id="cancel-revoke-1"/);
    assert.match(revokeHtml, /id="revoke-btn-1"[^>]*name="cancel"[^>]*aria-expanded="true"/);
    assert.match(revokeHtml, /id="revoke-btn-1"[^>]*aria-controls="revoke-row-1"/);
    assert.match(revokeHtml, /aria-label="Cancel revoke confirmation for homelab-2"/);
    assert.match(revokeHtml, /Running jobs will be interrupted/);
    assert.match(revokeHtml, /id="drain-btn-1"/);
    assert.match(revokeHtml, /id="edit-btn-1"/);
    assert.match(revokeHtml, /id="confirm-revoke-1"[^>]*class="[^"]*border-status-error-dot/);
  });

  it("renders an inline Pair machine button in the empty state when closed", () => {
    const closedHtml = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          controls: { pair: false, edit: null, drain: null, revoke: null },
          workers: [],
        },
        form: null,
      },
    }).body;
    assert.match(
      closedHtml,
      /id="empty-pair-machine-btn"[^>]*form="machine-controls"[^>]*name="pair"/,
    );

    const openHtml = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          controls: { pair: true, edit: null, drain: null, revoke: null },
          workers: [],
        },
        form: null,
      },
    }).body;
    assert.doesNotMatch(openHtml, /id="empty-pair-machine-btn"/);
  });

  it("displays guided NixOS, macOS, and Linux CLI onboarding when pair action succeeds", () => {
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workerServerUrl: "http://garimpo.tail174781.ts.net:50051",
          workers: [],
        },
        form: {
          action: "pair",
          ok: true,
          pairing: {
            tokenId: "42",
            token: "grp_pair_test_token_12345",
            expiresAt: new Date(Date.now() + 14 * 60 * 1000).toISOString(),
            machineName: "homelab-3",
            labels: [],
          },
        },
      },
    });
    assert.match(body, /Create pairing token/);
    assert.match(body, /grp_pair_test_token_12345/);
    assert.match(body, /role="tablist"/);
    assert.match(body, />CLI</);
    assert.match(body, />NixOS</);
    assert.match(body, />nix-darwin</);
    assert.match(body, /value="http:\/\/garimpo\.tail174781\.ts\.net:50051"/);
    assert.match(body, /nixosModules\.garimpo-worker/);
    assert.match(body, /darwinModules\.garimpo-worker/);
    assert.match(body, /sops --set/);
    assert.doesNotMatch(body, /availabilityGate\.enable = false/);
    assert.match(body, /Always-on MacBook checklist/);
    assert.match(body, /sudo pmset -c sleep 0/);
    assert.match(body, /sudo pmset -c autorestart 1/);
    assert.match(body, /sudo pmset -a disablesleep 1/);
    assert.match(body, /pmset -g assertions/);
    assert.match(body, /sudo launchctl print system\/org\.garimpo\.worker/);
    assert.match(body, /garimpo-worker run --name homelab-3/);
    assert.match(body, /--token-file/);
    assert.match(body, /Copy token/);
    assert.match(body, /Copy NixOS config/);
    assert.match(body, /Copy macOS config/);
    assert.match(body, /Copy command/);
    assert.match(body, /role="status"[^>]*aria-live="polite"[^>]*aria-atomic="true"/);
    assert.match(body, /Dismiss/);
  });

  it("checks https warnings, builds platform presets, and summarizes fleet capacity", () => {
    assert.equal(machinesLib.isHttpsServerUrl("https://garimpo.example.com:50051"), true);
    assert.equal(machinesLib.isHttpsServerUrl("http://garimpo.example.com:50051"), false);

    const nixDedicated = machinesLib.buildWorkerNixosSnippet(
      "homelab-3",
      "http://garimpo.tail174781.ts.net:50051",
      "dedicated",
    );
    assert.match(nixDedicated, /preset = "dedicated";/);
    assert.match(nixDedicated, /config\.sops\.secrets\.garimpo_worker_token\.path/);
    assert.doesNotMatch(nixDedicated, /availabilityGate\.enable = false;/);

    const nixWorkstation = machinesLib.buildWorkerNixosSnippet(
      "nixos-desk",
      "http://garimpo.tail174781.ts.net:50051",
      "workstation",
    );
    assert.match(nixWorkstation, /preset = "workstation";/);
    assert.doesNotMatch(nixWorkstation, /availabilityGate\.enable = false;/);

    const macDedicated = machinesLib.buildWorkerDarwinSnippet(
      "macbook-m3",
      "http://garimpo.tail174781.ts.net:50051",
      "dedicated",
    );
    assert.match(macDedicated, /preset = "dedicated";/);
    assert.match(macDedicated, /user = config\.system\.primaryUser;/);

    const macWorkstation = machinesLib.buildWorkerDarwinSnippet(
      "macbook-air",
      "http://garimpo.tail174781.ts.net:50051",
      "workstation",
    );
    assert.match(macWorkstation, /preset = "workstation";/);
    assert.doesNotMatch(macWorkstation, /availabilityGate\.enable = false;/);
    assert.doesNotMatch(macWorkstation, /user =/);

    assert.equal(
      machinesLib.buildSopsTokenCommand("homelab-3"),
      `sops --set '["garimpo_worker_token"] "<paste-token>"' secrets/homelab-3.yaml`,
    );
    assert.throws(
      () => machinesLib.buildSopsTokenCommand("../evil;id"),
      /Invariant violation: machineName/,
    );
    assert.throws(
      () =>
        machinesLib.buildWorkerNixosSnippet(
          "homelab-3",
          "http://garimpo.tail174781.ts.net:50051",
          /** @type {any} */ ("custom"),
        ),
      /Invariant violation: unexpected OnboardingPreset/,
    );

    const baseWorker = {
      id: "1",
      name: "w",
      os: "linux",
      arch: "x86_64",
      cpuCores: 8,
      memoryMib: 16384,
      diskFreeMib: "100000",
      capabilities: ["nix"],
      labels: [],
      lastHeartbeatAt: null,
      revokedAt: null,
    };
    const summary = machinesLib.summarizeFleet([
      {
        ...baseWorker,
        id: "1",
        status: "online",
        paused: false,
        acceptingWork: true,
        maxConcurrency: 4,
      },
      {
        ...baseWorker,
        id: "2",
        status: "online",
        paused: true,
        acceptingWork: true,
        maxConcurrency: 2,
      },
      {
        ...baseWorker,
        id: "3",
        status: "online",
        paused: false,
        acceptingWork: false,
        maxConcurrency: 3,
      },
      {
        ...baseWorker,
        id: "4",
        status: "draining",
        paused: false,
        acceptingWork: false,
        maxConcurrency: 2,
      },
      {
        ...baseWorker,
        id: "5",
        status: "offline",
        paused: false,
        acceptingWork: false,
        maxConcurrency: 1,
      },
      {
        ...baseWorker,
        id: "6",
        status: "revoked",
        paused: true,
        acceptingWork: false,
        maxConcurrency: 8,
      },
      {
        ...baseWorker,
        id: "7",
        status: "unknown",
        paused: true,
        acceptingWork: false,
        maxConcurrency: 6,
      },
      {
        ...baseWorker,
        id: "8",
        status: "gated",
        gate: {
          kind: "disk",
          reason: "root disk at 85%, limit 85%",
          since: "2026-12-21T14:00:00.000Z",
        },
        paused: false,
        acceptingWork: false,
        maxConcurrency: 1,
      },
    ]);
    assert.deepEqual(summary, {
      online: 3,
      gated: 1,
      draining: 1,
      paused: 1,
      offline: 1,
      deployWorkers: 0,
      totalSlots: 13,
      readySlots: 4,
    });
    assert.throws(
      () =>
        machinesLib.summarizeFleet([
          {
            ...baseWorker,
            id: "8",
            status: "online",
            paused: false,
            acceptingWork: true,
            maxConcurrency: -1,
          },
        ]),
      /Invariant violation: worker\.maxConcurrency/,
    );
    assert.throws(
      () =>
        machinesLib.summarizeFleet([
          {
            ...baseWorker,
            id: "9",
            status: /** @type {any} */ ("bogus"),
            paused: false,
            acceptingWork: true,
            maxConcurrency: 1,
          },
        ]),
      /Invariant violation: unexpected WorkerStatusName/,
    );
  });

  it("clears draining state through UpdateWorker when undrain action succeeds", async (t) => {
    const { Worker } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");
    /**
     * @param {Control.UpdateWorkerRequest} request
     * @param {unknown} _metadata
     * @param {unknown} _options
     * @param {import("@grpc/grpc-js").requestCallback<Control.UpdateWorkerResponse>} reply
     */
    function update(request, _metadata, _options, reply) {
      reply(null, { worker: Worker.create({ id: request.workerId }) });
    }
    const rpc = t.mock.method(control(), "updateWorker", update);

    const formData = new FormData();
    formData.set("workerId", "9");
    const result = await machinesActions.undrain({
      request: new Request("http://localhost/machines", { method: "POST", body: formData }),
    });
    assert.equal(result.ok, true);
    assert.equal(result.action, "undrain");
    assert.equal(rpc.mock.callCount(), 1);
    assert.equal(rpc.mock.calls[0].arguments[0].workerId, 9n);
    assert.equal(rpc.mock.calls[0].arguments[0].drain, false);

    const invalid = new FormData();
    invalid.set("workerId", "not-an-id");
    const badResult = await machinesActions.undrain({
      request: new Request("http://localhost/machines", { method: "POST", body: invalid }),
    });
    assert.equal(badResult.status, 400);
    assert.equal(badResult.data.action, "undrain");
    assert.equal(badResult.data.ok, false);
  });

  it("patches only edited worker settings and distinguishes clearing from omission", async (t) => {
    const { Worker } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");
    /** @import * as Control from "../src/lib/proto/garimpo/v1/control" */
    /**
     * @param {Control.UpdateWorkerRequest} request
     * @param {unknown} _metadata
     * @param {unknown} _options
     * @param {import("@grpc/grpc-js").requestCallback<Control.UpdateWorkerResponse>} reply
     */
    function update(request, _metadata, _options, reply) {
      reply(null, { worker: Worker.create({ id: request.workerId }) });
    }
    const rpc = t.mock.method(control(), "updateWorker", update);

    const fields = new URLSearchParams({
      workerId: "7",
      originalSlots: "2",
      originalLabels: "nix, gpu",
      maxConcurrency: "3",
      labels: "nix,gpu",
      originalCodeRule: "named-projects",
      originalCodeProjects: "garimpo, elo",
      codeRule: "named-projects",
      codeProjects: "garimpo,elo",
    });
    const save = async () => {
      const callsBefore = rpc.mock.callCount();
      const result = await machinesActions.update({
        request: new Request("http://localhost/machines", { method: "POST", body: fields }),
      });
      assert.equal(result.ok, true);
      assert.equal(rpc.mock.callCount(), callsBefore + 1);
      const call = rpc.mock.calls.at(-1);
      assert.ok(call);
      return call.arguments[0];
    };
    const slotsOnly = await save();
    assert.equal(slotsOnly.workerId, 7n);
    assert.equal(slotsOnly.maxConcurrency, 3);
    assert.equal(slotsOnly.labels, undefined);
    assert.equal(slotsOnly.codeRule, undefined);
    assert.equal(slotsOnly.fallback, undefined);

    fields.set("originalFallback", "false");
    fields.set("fallback", "true");
    assert.equal((await save()).fallback, true);

    fields.set("originalFallback", "true");
    fields.delete("fallback");
    assert.equal((await save()).fallback, false);

    fields.set("originalFallback", "false");
    fields.delete("fallback");
    assert.equal((await save()).fallback, undefined);

    fields.set("maxConcurrency", "2");
    fields.set("labels", "");
    const clearLabels = await save();
    assert.equal(clearLabels.maxConcurrency, undefined);
    assert.deepEqual(clearLabels.labels, { labels: [] });

    fields.set("codeProjects", "");
    assert.deepEqual((await save()).codeRule, {
      rule: { oneofKind: "namedProjects", namedProjects: { projects: [] } },
    });
    fields.set("codeRule", "person-pushed");
    assert.deepEqual((await save()).codeRule, {
      rule: { oneofKind: "personPushed", personPushed: {} },
    });

    fields.set("codeProjects", "garimpo");
    const contradictory = await machinesActions.update({
      request: new Request("http://localhost/machines", { method: "POST", body: fields }),
    });
    assert.equal(contradictory.status, 400);
    assert.match(contradictory.data.fieldErrors.codeRule, /only with the “only projects” rule/);

    fields.delete("codeProjects");
    assert.deepEqual((await save()).codeRule, {
      rule: { oneofKind: "personPushed", personPushed: {} },
    });
    fields.set("codeRule", "named-projects");
    const callsBefore = rpc.mock.callCount();
    const unnamed = await machinesActions.update({
      request: new Request("http://localhost/machines", { method: "POST", body: fields }),
    });
    assert.equal(unnamed.status, 400);
    assert.match(unnamed.data.fieldErrors.codeRule, /Name the accepted projects/);
    assert.equal(unnamed.data.values.codeRule, "named-projects");
    assert.equal(rpc.mock.callCount(), callsBefore);
  });

  it("refuses to pair a named-projects machine when the projects field is absent", async (t) => {
    const rpc = t.mock.method(control(), "createPairingToken", () => {
      assert.fail("An incomplete code rule must not reach CreatePairingToken.");
    });
    const result = await machinesActions.pair({
      request: new Request("http://localhost/machines", {
        method: "POST",
        body: new URLSearchParams({
          machineName: "builder-1",
          labels: "",
          ttl: "15m",
          codeRule: "named-projects",
        }),
      }),
    });
    assert.equal(result.status, 400);
    assert.match(result.data.problem, /Name the accepted projects/);
    assert.equal(rpc.mock.callCount(), 0);
    const html = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          controls: { pair: true, edit: null, drain: null, revoke: null },
          workers: [],
          problem: null,
        },
        form: result.data,
      },
    }).body;
    assert.match(html, /id="machine-code-projects"/);
  });

  it("shows whose code a machine accepts and pairs a new one with the strictest rule", () => {
    assert.deepEqual(machinesLib.parseCodeRule("named-projects", " elo , garimpo "), {
      ok: true,
      value: { kind: "named-projects", projects: ["elo", "garimpo"] },
    });
    for (const [kind, projects] of [
      ["", ""],
      ["everything", ""],
      ["named-projects", "elo, elo"],
      ["named-projects", "Not A Slug"],
      ["any-run", "elo"],
    ]) {
      assert.equal(machinesLib.parseCodeRule(kind, projects).ok, false);
    }
    const worker = {
      id: "7",
      name: "desktop",
      status: "online",
      maxConcurrency: 2,
      labels: ["nix"],
      os: "linux",
      arch: "x86_64",
      capabilities: [],
      paused: false,
      acceptingWork: true,
      lastHeartbeatAt: null,
    };
    /** @param {unknown} codeRule */
    const view = (codeRule) =>
      render(machinesPage, {
        props: {
          data: {
            cacheMachinesState: NO_PUBLISHERS,
            controls: { pair: true, edit: null, drain: null, revoke: null },
            workers: [{ ...worker, codeRule }],
            problem: null,
          },
        },
      }).body;
    assert.match(
      view({ kind: "person-pushed", projects: [] }),
      /accepts commits a person pushed and held runs a person started/,
    );
    assert.match(view({ kind: "any-run", projects: [] }), /accepts any run/);
    assert.match(view({ kind: "named-projects", projects: ["elo"] }), /accepts only elo/);
    const strict = view({ kind: "named-projects", projects: [] });
    assert.match(strict, /accepts nothing yet/);
    assert.match(strict, /<option value="named-projects" selected/);
  });

  it("orders pairing fields before Create token and conditionally hides codeProjects", () => {
    const baseData = {
      cacheMachinesState: NO_PUBLISHERS,
      controls: { pair: true, edit: null, drain: null, revoke: null },
      workers: [],
      problem: null,
    };
    const defaultHtml = render(machinesPage, { props: { data: baseData } }).body;
    const namePos = defaultHtml.indexOf('id="machine-name"');
    const labelsPos = defaultHtml.indexOf('id="machine-labels"');
    const ttlPos = defaultHtml.indexOf('id="token-ttl"');
    const rulePos = defaultHtml.indexOf('id="machine-code-rule"');
    const projectsPos = defaultHtml.indexOf('id="machine-code-projects"');
    const submitPos = defaultHtml.indexOf("Create token");
    assert.ok(namePos > 0 && namePos < labelsPos);
    assert.ok(labelsPos < ttlPos);
    assert.ok(ttlPos < rulePos);
    assert.ok(rulePos < projectsPos);
    assert.ok(projectsPos < submitPos);
    assert.match(
      defaultHtml,
      /Leaving Accepted projects blank pairs a worker that accepts nothing yet/,
    );

    const withProjectsHtml = render(machinesPage, {
      props: {
        data: baseData,
        form: {
          action: "pair",
          ok: false,
          problem: "Machine name is required.",
          values: {
            machineName: "",
            labels: "",
            ttl: "15m",
            codeRule: "named-projects",
            codeProjects: "garimpo",
          },
        },
      },
    }).body;
    assert.match(withProjectsHtml, /id="machine-code-projects"/);
    assert.doesNotMatch(
      withProjectsHtml,
      /Leaving Accepted projects blank pairs a worker that accepts nothing yet/,
    );

    for (const rule of ["person-pushed", "any-run"]) {
      const nonProjectHtml = render(machinesPage, {
        props: {
          data: baseData,
          form: {
            action: "pair",
            ok: false,
            problem: "Machine name is required.",
            values: {
              machineName: "",
              labels: "",
              ttl: "15m",
              codeRule: rule,
              codeProjects: "",
            },
          },
        },
      }).body;
      assert.doesNotMatch(nonProjectHtml, /id="machine-code-projects"/);
      assert.doesNotMatch(
        nonProjectHtml,
        /Leaving Accepted projects blank pairs a worker that accepts nothing yet/,
      );
    }

    const editableWorker = {
      id: "7",
      name: "desktop",
      status: "online",
      maxConcurrency: 2,
      labels: ["nix"],
      os: "linux",
      arch: "x86_64",
      capabilities: [],
      paused: false,
      acceptingWork: true,
      lastHeartbeatAt: null,
    };
    const editNamedHtml = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          controls: { pair: false, edit: "7", drain: null, revoke: null },
          workers: [{ ...editableWorker, codeRule: { kind: "named-projects", projects: ["elo"] } }],
          problem: null,
        },
      },
    }).body;
    assert.match(editNamedHtml, /id="edit-code-projects-7"/);

    for (const kind of ["person-pushed", "any-run"]) {
      const editOtherHtml = render(machinesPage, {
        props: {
          data: {
            cacheMachinesState: NO_PUBLISHERS,
            controls: { pair: false, edit: "7", drain: null, revoke: null },
            workers: [{ ...editableWorker, codeRule: { kind, projects: [] } }],
            problem: null,
          },
        },
      }).body;
      assert.doesNotMatch(editOtherHtml, /id="edit-code-projects-7"/);
    }
  });

  it("highlights non-revoked refuse-all workers with a warning badge and text", () => {
    assert.equal(machinesLib.isRefuseAllCodeRule({ kind: "named-projects", projects: [] }), true);
    assert.equal(
      machinesLib.isRefuseAllCodeRule({ kind: "named-projects", projects: ["garimpo"] }),
      false,
    );
    assert.equal(machinesLib.isRefuseAllCodeRule({ kind: "person-pushed", projects: [] }), false);
    assert.equal(machinesLib.isRefuseAllCodeRule({ kind: "any-run", projects: [] }), false);
    assert.equal(machinesLib.isRefuseAllCodeRule(undefined), false);

    const baseWorker = {
      id: "7",
      name: "homelab-3",
      maxConcurrency: 2,
      labels: ["homelab"],
      os: "linux",
      arch: "x86_64",
      capabilities: [],
      paused: false,
      acceptingWork: true,
      lastHeartbeatAt: null,
      codeRule: { kind: "named-projects", projects: [] },
    };
    const activeHtml = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          controls: { pair: false, edit: null, drain: null, revoke: null },
          workers: [{ ...baseWorker, status: "online" }],
          problem: null,
        },
      },
    }).body;
    assert.match(
      activeHtml,
      new RegExp(
        "border-status-warning-border bg-status-warning-bg text-status-warning-text" +
          "[^>]*>[\\s\\S]*?>accepts nothing yet</span>",
      ),
    );
    assert.match(activeHtml, /text-status-warning-text[^>]*>\s*accepts nothing yet/);

    const revokedHtml = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          controls: { pair: false, edit: null, drain: null, revoke: null },
          workers: [{ ...baseWorker, status: "revoked" }],
          problem: null,
        },
      },
    }).body;
    assert.doesNotMatch(
      revokedHtml,
      /border-status-warning-border[^>]*>[\s\S]*?>accepts nothing yet<\/span>/,
    );
    assert.match(revokedHtml, /text-fg-muted[^>]*>\s*accepts nothing yet/);
  });

  it("links the /runs/[id] waiting-jobs banner to /machines only for code-rule refusals", () => {
    const baseJob = {
      id: "301",
      name: "check",
      kind: "step",
      state: "queued",
      attempt: 1,
      maxAttempts: 1,
      workerId: null,
      exitCode: null,
      summary: null,
      leaseExpiresAt: null,
      createdAt: "2026-12-15T00:00:02.000Z",
      updatedAt: "2026-12-15T00:00:02.000Z",
      startedAt: null,
      finishedAt: null,
      dependsOn: [],
    };
    assert.equal(
      runsLib.hasCodeRuleWaitReason([
        { ...baseJob, waitReason: "homelab-3 does not accept this commit: it accepts nothing yet" },
      ]),
      true,
    );
    assert.equal(
      runsLib.hasCodeRuleWaitReason([
        { ...baseJob, waitReason: "homelab-3 does not accept this commit: a bot pushed it" },
      ]),
      true,
    );
    assert.equal(
      runsLib.hasCodeRuleWaitReason([
        {
          ...baseJob,
          state: "running",
          waitReason: "homelab-3 does not accept this commit: it accepts nothing yet",
        },
      ]),
      false,
    );
    assert.equal(
      runsLib.hasCodeRuleWaitReason([
        { ...baseJob, waitReason: "homelab-3 is offline since 2026-12-15 00:00 UTC" },
      ]),
      false,
    );

    /** @param {string} waitReason */
    const renderWaitingRun = (waitReason) =>
      render(runDetailPage, {
        props: {
          data: {
            pageTitle: "Run #106",
            run: {
              id: "106",
              projectId: "1",
              trigger: "push",
              refName: "refs/heads/main",
              headSha: "1111111111111111111111111111111111111111",
              actor: "lorenzolfm",
              state: "waiting",
              cancelReason: null,
              createdAt: "2026-12-15T00:00:00.000Z",
              startedAt: null,
              finishedAt: null,
            },
            jobs: [{ ...baseJob, waitReason }],
            workerNames: {},
            project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          },
          form: null,
        },
      }).body;

    const refusedHtml = renderWaitingRun(
      "homelab-3 does not accept this commit: it accepts nothing yet",
    );
    assert.match(refusedHtml, /href="\/machines"/);
    assert.match(refusedHtml, /Manage machines/);

    const offlineHtml = renderWaitingRun("homelab-3 is offline since 2026-12-15 00:00 UTC");
    assert.doesNotMatch(offlineHtml, /Manage machines/);
  });

  it("restores the submitted edit and its baseline on a server-rendered validation failure", () => {
    const worker = {
      id: "7",
      name: "box",
      status: "online",
      maxConcurrency: 2,
      labels: ["new"],
      os: "linux",
      arch: "x86_64",
      capabilities: [],
      paused: false,
      acceptingWork: false,
      lastHeartbeatAt: null,
    };
    const form = {
      action: "update",
      ok: false,
      workerId: "7",
      problem: "Invalid slots.",
      fieldErrors: { maxConcurrency: "Invalid slots." },
      values: { maxConcurrency: "257", labels: "old", originalSlots: "2", originalLabels: "old" },
    };
    const view = (status = "online") =>
      render(machinesPage, {
        props: {
          data: {
            cacheMachinesState: NO_PUBLISHERS,
            workers: [{ ...worker, status }],
            problem: null,
          },
          form,
        },
      }).body;
    assert.match(view(), /name="maxConcurrency"[^>]*value="257"/);
    assert.match(view(), /name="originalLabels"[^>]*value="old"/);
    assert.match(view(), /Invalid slots/);
    for (const status of ["unknown", "revoked"]) {
      const rendered = view(status);
      assert.doesNotMatch(rendered, /action="\?\/(?:revoke|update|togglePause|drain|undrain)"/);
      assert.doesNotMatch(rendered, />not accepting work</);
    }

    const failedDrainOverEdit = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          controls: { pair: false, edit: "7", drain: null, revoke: null },
          workers: [
            worker,
            { ...worker, id: "8", name: "box-2", status: "online", acceptingWork: true },
          ],
          problem: null,
        },
        form: {
          action: "drain",
          ok: false,
          workerId: "8",
          problem: "Control plane unavailable.",
        },
      },
    }).body;
    assert.match(failedDrainOverEdit, /Drain box-2\?/);
    assert.doesNotMatch(failedDrainOverEdit, /id="edit-row-7"/);
  });

  it("keeps a token valid through its last fractional second", () => {
    const expires = "2026-12-13T15:00:00.500Z";
    const before = new Date("2026-12-13T15:00:00.100Z");
    assert.equal(machinesLib.formatExpiryCountdown(expires, before), "Expires in 1s");
    assert.equal(machinesLib.formatExpiryCountdown(expires, new Date(expires)), "Expired");
  });

  it("validates machine names, labels, slots, and TTLs matching backend rules", () => {
    assert.deepEqual(machinesLib.parseMachineName("homelab-3"), { ok: true, value: "homelab-3" });
    assert.equal(machinesLib.parseMachineName("").ok, false);
    assert.equal(machinesLib.parseMachineName("BAD_NAME").ok, false);

    assert.deepEqual(machinesLib.parseLabelsInput(""), { ok: true, value: [] });
    assert.deepEqual(machinesLib.parseLabelsInput("homelab, nix, gpu_0.1"), {
      ok: true,
      value: ["homelab", "nix", "gpu_0.1"],
    });
    assert.equal(machinesLib.parseLabelsInput("nix, nix").ok, false);
    assert.equal(machinesLib.parseLabelsInput("BAD LABEL").ok, false);
    for (const raw of [null, ",", "nix,,gpu", "x,".repeat(32) + "y", " ".repeat(2_113)]) {
      assert.equal(machinesLib.parseLabelsInput(raw).ok, false);
    }
    const full = Array.from({ length: 32 }, (_, i) => String(i).padStart(64, "x"));
    assert.deepEqual(machinesLib.parseLabelsInput(full.join(", ")), { ok: true, value: full });

    assert.deepEqual(machinesLib.parseMaxConcurrency("1"), { ok: true, value: 1 });
    assert.deepEqual(machinesLib.parseMaxConcurrency("256"), { ok: true, value: 256 });
    assert.equal(machinesLib.parseMaxConcurrency("0").ok, false);
    assert.equal(machinesLib.parseMaxConcurrency("257").ok, false);
    assert.equal(machinesLib.parseMaxConcurrency("abc").ok, false);

    assert.deepEqual(machinesLib.parsePairingTtlSeconds("15m"), { ok: true, value: 900 });
    assert.deepEqual(machinesLib.parsePairingTtlSeconds("1h"), { ok: true, value: 3600 });
    assert.deepEqual(machinesLib.parsePairingTtlSeconds("24h"), { ok: true, value: 86400 });
    assert.equal(machinesLib.parsePairingTtlSeconds("0s").ok, false);
    assert.equal(machinesLib.parsePairingTtlSeconds("25h").ok, false);
  });

  it("rejects invalid inputs in machines form actions with 400 and field errors", async () => {
    /** @param {Record<string, string>} entries */
    const makeEvent = (entries) => {
      const formData = new FormData();
      for (const [k, v] of Object.entries(entries)) {
        formData.set(k, v);
      }
      return {
        request: new Request("http://localhost/machines", { method: "POST", body: formData }),
      };
    };

    const badPair = await machinesActions.pair(
      makeEvent({ machineName: "BAD_NAME", labels: "nix", ttl: "15m" }),
    );
    assert.equal(badPair.status, 400);
    assert.equal(badPair.data.action, "pair");
    assert.equal(badPair.data.ok, false);

    const badUpdate = await machinesActions.update(
      makeEvent({ workerId: "7", maxConcurrency: "300", labels: "BAD LABEL" }),
    );
    assert.equal(badUpdate.status, 400);
    assert.equal(badUpdate.data.action, "update");
    assert.equal(badUpdate.data.ok, false);
    assert.match(badUpdate.data.fieldErrors.maxConcurrency, /1 and 256/);
    assert.match(badUpdate.data.fieldErrors.labels, /Invalid label/);

    for (const labels of [undefined, new File(["nix"], "labels.txt")]) {
      const payload = new FormData();
      payload.set("workerId", "7");
      payload.set("maxConcurrency", "4");
      if (labels !== undefined) payload.set("labels", labels);
      const rejected = await machinesActions.update({
        request: new Request("http://localhost/machines", { method: "POST", body: payload }),
      });
      assert.equal(rejected.status, 400);
      assert.match(rejected.data.fieldErrors.labels, /Expected a labels field/);
    }

    const badRevoke = await machinesActions.revoke(makeEvent({ workerId: "not-an-id" }));
    assert.equal(badRevoke.status, 400);
    assert.equal(badRevoke.data.action, "revoke");
  });

  it("resolves workerServerUrl from http:// env or falls back to request hostname:50051", () => {
    const requestUrl = new URL("https://garimpo.tail174781.ts.net/machines");
    assert.equal(
      machinesLib.resolveWorkerServerUrlWithStatus(
        "http://garimpo.tail174781.ts.net:50051",
        requestUrl,
      ).url,
      "http://garimpo.tail174781.ts.net:50051",
    );
    assert.equal(
      machinesLib.resolveWorkerServerUrlWithStatus("  http://garimpo.internal:50051/  ", requestUrl)
        .url,
      "http://garimpo.internal:50051",
    );
    assert.equal(
      machinesLib.resolveWorkerServerUrlWithStatus(undefined, requestUrl).url,
      "http://garimpo.tail174781.ts.net:50051",
    );
    for (const invalid of [
      "",
      "   ",
      "https://garimpo.tail174781.ts.net:50051",
      "https://garimpo.example.com",
      "http://",
      "http://user:pass@garimpo:50051",
      "http://garimpo:50051/extra",
      "http://garimpo:50051?foo=bar",
      "http://garimpo:50051?",
      "http://garimpo:50051#",
      "http://garimpo:50051 #comment",
      "http://garimpo:0",
      "http://a;id:50051",
      "http://a$(id):50051",
      "http://a`id`:50051",
      "http://a&id:50051",
      "http://a'b:50051",
      "http://-bad:50051",
      "garimpo:50051",
    ]) {
      assert.equal(
        machinesLib.resolveWorkerServerUrlWithStatus(invalid, requestUrl).url,
        "http://garimpo.tail174781.ts.net:50051",
        `expected fallback for ${JSON.stringify(invalid)}`,
      );
    }
    assert.equal(
      machinesLib.resolveWorkerServerUrlWithStatus(undefined, new URL("http://[::1]:5173/machines"))
        .url,
      "http://[::1]:50051",
    );
    assert.equal(
      machinesLib.resolveWorkerServerUrlWithStatus(
        undefined,
        new URL("http://a$(id):5173/machines"),
      ).url,
      "http://localhost:50051",
    );
    assert.equal(
      machinesLib.resolveWorkerServerUrlWithStatus(
        undefined,
        new URL("http://a;whoami:5173/machines"),
      ).url,
      "http://localhost:50051",
    );
    assert.deepEqual(
      machinesLib.resolveWorkerServerUrlWithStatus(
        "https://garimpo.tail174781.ts.net:50051",
        requestUrl,
      ),
      {
        url: "http://garimpo.tail174781.ts.net:50051",
        source: "fallback",
        rejectedReason: "Worker server URL must use plain http://.",
      },
    );
    assert.deepEqual(machinesLib.resolveWorkerServerUrlWithStatus(undefined, requestUrl), {
      url: "http://garimpo.tail174781.ts.net:50051",
      source: "fallback",
      rejectedReason: null,
    });
  });

  it("loads workerServerUrl with env override and https rejection", async (t) => {
    const prior = process.env.GARIMPO_WORKER_SERVER_URL;
    t.after(() => {
      if (prior === undefined) {
        delete process.env.GARIMPO_WORKER_SERVER_URL;
      } else {
        process.env.GARIMPO_WORKER_SERVER_URL = prior;
      }
    });

    /**
     * @param {string | undefined} configured
     * @param {string} requestHref
     */
    const runLoad = async (configured, requestHref) => {
      if (configured === undefined) {
        delete process.env.GARIMPO_WORKER_SERVER_URL;
      } else {
        process.env.GARIMPO_WORKER_SERVER_URL = configured;
      }
      const server = await createServer({
        logLevel: "error",
        server: { middlewareMode: true, hmr: false, ws: false },
        appType: "custom",
      });
      try {
        const { control: serverControl } = await server.ssrLoadModule("/src/lib/server/grpc.ts");
        /**
         * @param {Control.ListWorkersRequest} _req
         * @param {unknown} _metadata
         * @param {unknown} _options
         * @param {import("@grpc/grpc-js").requestCallback<Control.ListWorkersResponse>} reply
         */
        function listWorkers(_req, _metadata, _options, reply) {
          reply(null, { workers: [] });
        }
        t.mock.method(serverControl(), "listWorkers", listWorkers);
        const { load } = await server.ssrLoadModule("/src/routes/machines/+page.server.ts");
        return await load({ depends: () => {}, url: new URL(requestHref) });
      } finally {
        await server.close();
      }
    };

    /** @type {string[]} */
    const warnings = [];
    t.mock.method(console, "warn", (/** @type {unknown} */ message) => {
      const text = String(message);
      if (text.includes("GARIMPO_WORKER_SERVER_URL")) {
        warnings.push(text);
      }
    });

    const fallbackResult = await runLoad(undefined, "https://garimpo.tail174781.ts.net/machines");
    assert.equal(fallbackResult.workerServerUrl, "http://garimpo.tail174781.ts.net:50051");
    assert.equal(warnings.length, 0);

    const configuredResult = await runLoad(
      "http://control.tailnet.ts.net:50051/",
      "https://garimpo.tail174781.ts.net/machines",
    );
    assert.equal(configuredResult.workerServerUrl, "http://control.tailnet.ts.net:50051");
    assert.equal(warnings.length, 0);

    const rejectedHttpsResult = await runLoad(
      "https://control.tailnet.ts.net:50051",
      "https://garimpo.tail174781.ts.net/machines",
    );
    assert.equal(rejectedHttpsResult.workerServerUrl, "http://garimpo.tail174781.ts.net:50051");
    assert.equal(warnings.length, 1);
    assert.match(warnings[0], /GARIMPO_WORKER_SERVER_URL/);
    assert.match(warnings[0], /plain http:\/\//);
  });

  it("builds pre-filled CLI, NixOS, and nix-darwin snippets without unfilled placeholders", () => {
    const serverUrl = "http://garimpo.tail174781.ts.net:50051";
    const snippets = machinesLib.buildWorkerSetupSnippets("homelab-3", serverUrl);

    assert.equal(
      snippets.cli,
      "garimpo-worker run --name homelab-3 --server http://garimpo.tail174781.ts.net:50051 " +
        "--state-dir /var/lib/garimpo-worker --token-file /etc/garimpo-worker/token",
    );

    assert.match(snippets.nixos, /services\.garimpo-worker = \{/);
    assert.match(snippets.nixos, /enable = true;/);
    assert.match(snippets.nixos, /name = "homelab-3";/);
    assert.match(snippets.nixos, /preset = "dedicated";/);
    assert.match(snippets.nixos, /serverUrl = "http:\/\/garimpo\.tail174781\.ts\.net:50051";/);
    assert.match(snippets.nixos, /tokenFile = config\.sops\.secrets\.garimpo_worker_token\.path;/);

    assert.match(snippets.darwin, /services\.garimpo-worker = \{/);
    assert.match(snippets.darwin, /enable = true;/);
    assert.match(snippets.darwin, /name = "homelab-3";/);
    assert.match(snippets.darwin, /preset = "dedicated";/);
    assert.match(snippets.darwin, /user = config\.system\.primaryUser;/);
    assert.match(snippets.darwin, /serverUrl = "http:\/\/garimpo\.tail174781\.ts\.net:50051";/);
    assert.match(snippets.darwin, /tokenFile = "\/etc\/garimpo-worker\/token";/);

    for (const snippet of Object.values(snippets)) {
      assert.doesNotMatch(snippet, /<url>|<absolute-directory>|<absolute-file>|<[^>]+>/);
      assert.doesNotMatch(snippet, /https:\/\//);
    }

    const ipv6Snippets = machinesLib.buildWorkerSetupSnippets("homelab-3", "http://[::1]:50051");
    assert.equal(
      ipv6Snippets.cli,
      "garimpo-worker run --name homelab-3 --server 'http://[::1]:50051' " +
        "--state-dir /var/lib/garimpo-worker --token-file /etc/garimpo-worker/token",
    );
    assert.match(ipv6Snippets.nixos, /serverUrl = "http:\/\/\[::1\]:50051";/);

    assert.throws(
      () => machinesLib.buildWorkerSetupSnippets("bad;id", serverUrl),
      /Invariant violation: machineName/,
    );
    assert.throws(
      () => machinesLib.buildWorkerSetupSnippets("homelab-3", "https://garimpo:50051"),
      /Invariant violation: workerServerUrl/,
    );
    assert.throws(
      () => machinesLib.buildWorkerCliSnippet("homelab-3", "http://a$(id):50051"),
      /Invariant violation: workerServerUrl/,
    );
  });

  it("uses the shared tab navigation for worker setup", async () => {
    const { default: TabList, nextTabIndex } = await vite.ssrLoadModule(
      "/src/lib/components/ui/TabList.svelte",
    );
    const items = machinesLib.WORKER_SETUP_PLATFORMS;
    const count = items.length;
    assert.equal(nextTabIndex(0, count, "ArrowRight"), 1);
    assert.equal(nextTabIndex(count - 1, count, "ArrowRight"), 0);
    assert.equal(nextTabIndex(0, count, "ArrowLeft"), count - 1);
    assert.equal(nextTabIndex(count - 1, count, "Home"), 0);
    assert.equal(nextTabIndex(0, count, "End"), count - 1);
    assert.equal(nextTabIndex(0, count, "Enter"), null);
    assert.throws(() => nextTabIndex(count, count, "ArrowRight"), /out of bounds/);
    assert.throws(
      () => render(TabList, { props: { label: "Setup", items: [], value: "cli" } }).body,
      /at least two items/,
    );
    assert.throws(
      () => render(TabList, { props: { label: "Setup", items, value: "unknown" } }).body,
      /value must match a tab/,
    );
  });

  it("renders pre-filled setup command, platform tabs, and copy button on /machines", () => {
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [],
          workerServerUrl: "http://garimpo.tail174781.ts.net:50051",
        },
        form: {
          action: "pair",
          ok: true,
          pairing: {
            tokenId: "99",
            token: "grp_pair_prefilled_token",
            expiresAt: new Date(Date.now() + 14 * 60 * 1000).toISOString(),
            machineName: "homelab-3",
            labels: [],
          },
        },
      },
    });
    assert.match(body, /role="tablist"[^>]*aria-label="Worker setup platform"/);
    assert.match(
      body,
      new RegExp(
        'role="tab"[^>]*id="setup-tab-cli"[^>]*aria-selected="true"[^>]*tabindex="0"[^>]*>CLI<',
      ),
    );
    assert.match(
      body,
      new RegExp(
        'role="tab"[^>]*id="setup-tab-nixos"[^>]*aria-selected="false"' +
          '[^>]*tabindex="-1"[^>]*>NixOS<',
      ),
    );
    assert.match(
      body,
      new RegExp(
        'role="tab"[^>]*id="setup-tab-darwin"[^>]*aria-selected="false"' +
          '[^>]*tabindex="-1"[^>]*>nix-darwin<',
      ),
    );
    assert.match(
      body,
      new RegExp(
        'role="tabpanel"[^>]*id="setup-panel-cli"[^>]*aria-labelledby="setup-tab-cli"' +
          '[^>]*tabindex="0"',
      ),
    );
    assert.match(
      body,
      new RegExp(
        'role="tabpanel"[^>]*id="setup-panel-nixos"[^>]*aria-labelledby="setup-tab-nixos"' +
          "[^>]*hidden",
      ),
    );
    assert.match(
      body,
      new RegExp(
        'role="tabpanel"[^>]*id="setup-panel-darwin"[^>]*aria-labelledby="setup-tab-darwin"' +
          "[^>]*hidden",
      ),
    );
    assert.ok(
      body.includes(
        "garimpo-worker run --name homelab-3 " +
          "--server http://garimpo.tail174781.ts.net:50051 " +
          "--state-dir /var/lib/garimpo-worker " +
          "--token-file /etc/garimpo-worker/token",
      ),
    );
    assert.doesNotMatch(body, /&lt;url&gt;|&lt;absolute-directory&gt;|&lt;absolute-file&gt;/);
    assert.doesNotMatch(body, /<url>|<absolute-directory>|<absolute-file>/);
    assert.match(body, />Copy command</);
    assert.match(body, />Copy token</);
    assert.match(body, />Dismiss</);
    assert.doesNotMatch(body, /availabilityGate\.enable = false;/);
    assert.match(body, /--gate-cmd/);
    assert.match(body, /omit[\s\S]*user[\s\S]*nix-darwin/);
  });

  it("renders gated status and gate reason on /machines", () => {
    const gatedWorker = {
      id: "9",
      name: "macbook",
      status: /** @type {const} */ ("gated"),
      gate: {
        kind: /** @type {const} */ ("disk"),
        reason: "root disk at 85%, limit 85%",
        since: "2026-12-21T14:00:00.000Z",
      },
      os: "macos",
      arch: "aarch64",
      cpuCores: 12,
      memoryMib: 32768,
      diskFreeMib: "68000",
      capabilities: ["nix"],
      labels: ["macbook"],
      maxConcurrency: 1,
      paused: false,
      acceptingWork: false,
      lastHeartbeatAt: "2026-12-21T14:10:00.000Z",
      revokedAt: null,
    };
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          workers: [gatedWorker],
          problem: null,
          controls: null,
          workerServerUrl: "http://garimpo.tail174781.ts.net:50051",
        },
        form: null,
      },
    });
    assert.match(body, />gated</);
    assert.match(body, /Paused for low disk space/);
    assert.match(body, /id="details-row-9"[^>]*hidden[\s\S]*root disk at 85%, limit 85%/);
    assert.doesNotMatch(body, /not accepting work/);
  });

  it("reports held CI slots in summarizeFleet and on /machines", () => {
    const worker = {
      id: "1",
      name: "homelab-2",
      status: /** @type {const} */ ("online"),
      os: "linux",
      arch: "x86_64",
      cpuCores: 8,
      memoryMib: 32768,
      diskFreeMib: "100000",
      capabilities: ["nix", "fuzz"],
      labels: ["homelab-2"],
      maxConcurrency: 4,
      blockedCiSlots: 2,
      blockedCiSlotsBy: "mutation:garimpo-mutants",
      paused: false,
      acceptingWork: true,
      lastHeartbeatAt: new Date().toISOString(),
      revokedAt: null,
    };

    assert.equal(
      machinesLib.formatBlockedCiSlots(worker),
      "2 of 4 CI slots held by mutation:garimpo-mutants",
    );
    assert.equal(
      machinesLib.formatBlockedCiSlots({ ...worker, blockedCiSlots: 0, blockedCiSlotsBy: null }),
      null,
    );
    assert.equal(machinesLib.formatBlockedCiSlots({ ...worker, status: "offline" }), null);
    assert.equal(
      machinesLib.formatBlockedCiSlots({ ...worker, blockedCiSlots: 10 }),
      "3 of 4 CI slots held by mutation:garimpo-mutants",
    );

    const summary = machinesLib.summarizeFleet([worker]);
    assert.equal(summary.totalSlots, 4);
    assert.equal(summary.readySlots, 2);

    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [worker],
          workerServerUrl: "http://garimpo:50051",
        },
        form: null,
      },
    });
    assert.match(body, /2 of 4 CI slots held by mutation:garimpo-mutants/);
    assert.match(
      body,
      new RegExp(
        '<a[^>]*href="/schedule\\?machine=homelab-2"[^>]*' +
          'aria-label="2 of 4 CI slots held by mutation:garimpo-mutants\\. ' +
          'View schedule for homelab-2"',
      ),
    );
    assert.match(body, /Ready \/ total slots[\s\S]*?>\s*2\s*<[\s\S]*?>\s*\/\s*<[\s\S]*?>\s*4\s*</);
    assert.match(body, /\(0 deploy\)/);
  });

  it("supports ?preset=deploy, deploy snippets, and macOS deploy warning", async (t) => {
    const server = await createServer({
      logLevel: "error",
      server: { middlewareMode: true, hmr: false, ws: false },
      appType: "custom",
    });
    try {
      const { control: serverControl } = await server.ssrLoadModule("/src/lib/server/grpc.ts");
      /**
       * @param {Control.ListWorkersRequest} _req
       * @param {unknown} _metadata
       * @param {unknown} _options
       * @param {import("@grpc/grpc-js").requestCallback<Control.ListWorkersResponse>} reply
       */
      function listWorkers(_req, _metadata, _options, reply) {
        reply(null, { workers: [] });
      }
      /**
       * @param {Control.ListCacheMachinesRequest} _req
       * @param {unknown} _metadata
       * @param {unknown} _options
       * @param {import("@grpc/grpc-js").requestCallback<Control.ListCacheMachinesResponse>} reply
       */
      function listCacheMachines(_req, _metadata, _options, reply) {
        reply(null, { machines: [], machinesMax: 64, machineBytesUsed: 0n, machineBytesMax: 0n });
      }
      t.mock.method(serverControl(), "listWorkers", listWorkers);
      t.mock.method(serverControl(), "listCacheMachines", listCacheMachines);
      const { load } = await server.ssrLoadModule("/src/routes/machines/+page.server.ts");
      const loaded = await load({
        depends: () => {},
        url: new URL("http://localhost/machines?pair=1&preset=deploy"),
      });
      assert.equal(loaded.controls.pair, true);
      assert.equal(loaded.controls.preset, "deploy");
    } finally {
      await server.close();
    }

    const presetHtml = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          controls: { pair: true, preset: "deploy", edit: null, drain: null, revoke: null },
          workerServerUrl: "http://garimpo.tail174781.ts.net:50051",
          workers: [],
        },
        form: null,
      },
    }).body;
    assert.match(presetHtml, /Deploy worker \(secrets\)/);
    assert.match(presetHtml, /name="labels"[^>]*value="deploy"/);
    assert.match(presetHtml, /--label deploy/);
    assert.match(presetHtml, /services\.garimpo-worker\.caches/);

    const issuedDeployHtml = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          controls: { pair: true, preset: "standard", edit: null, drain: null, revoke: null },
          workerServerUrl: "http://garimpo.tail174781.ts.net:50051",
          workers: [],
        },
        form: {
          action: "pair",
          ok: true,
          pairing: {
            tokenId: "100",
            token: "grp_pair_deploy_token",
            expiresAt: new Date(Date.now() + 14 * 60 * 1000).toISOString(),
            machineName: "deploy-linux-1",
            labels: ["deploy"],
          },
        },
      },
    }).body;
    assert.match(issuedDeployHtml, /--label deploy --state-dir/);
    assert.match(issuedDeployHtml, /name="labels"[^>]*value="deploy"/);
    assert.match(issuedDeployHtml, /labels = \[ "deploy" \];/);
    assert.match(issuedDeployHtml, /macOS workers fail secret-bearing steps/);
    assert.match(issuedDeployHtml, /role="tab"[^>]*id="setup-tab-cli"[^>]*aria-selected="true"/);
  });

  it("links the /runs/[id] deployWait banner to /machines?pair=1&preset=deploy", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #105",
          run: {
            id: "105",
            projectId: "1",
            trigger: "push",
            refName: "refs/heads/main",
            headSha: "1111111111111111111111111111111111111111",
            actor: "lorenzolfm",
            state: "running",
            cancelReason: null,
            createdAt: "2026-12-15T00:00:00.000Z",
            startedAt: "2026-12-15T00:00:01.000Z",
            finishedAt: null,
          },
          jobs: [
            {
              id: "201",
              name: "deploy",
              kind: "step",
              state: "queued",
              attempt: 1,
              maxAttempts: 1,
              workerId: null,
              exitCode: null,
              summary: null,
              leaseExpiresAt: null,
              createdAt: "2026-12-15T00:00:02.000Z",
              updatedAt: "2026-12-15T00:00:02.000Z",
              startedAt: null,
              finishedAt: null,
              dependsOn: [],
              waitsForDeployWorker: true,
            },
          ],
          workerNames: {},
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
        },
        form: null,
      },
    });
    assert.match(body, /A step with secrets runs only on a deploy worker/);
    assert.match(body, /href="\/machines\?pair=1&amp;preset=deploy"/);
    assert.match(body, /Pair deploy worker/);
  });

  it("renders expired pairing token banner with error styling and Mint fresh token", () => {
    const expiredAt = new Date(Date.now() - 60 * 1000).toISOString();
    const activeAt = new Date(Date.now() + 14 * 60 * 1000).toISOString();
    assert.equal(machinesLib.isPairingTokenExpired(activeAt, new Date(activeAt)), true);
    assert.equal(machinesLib.isPairingTokenExpired(expiredAt), true);
    assert.equal(machinesLib.isPairingTokenExpired(activeAt), false);
    assert.equal(machinesLib.isPairingTokenExpired(null), false);
    assert.equal(machinesLib.isPairingTokenExpired("not-a-date"), false);

    const active = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [],
          workerServerUrl: "http://garimpo:50051",
        },
        form: {
          action: "pair",
          ok: true,
          pairing: {
            tokenId: "100",
            token: "grp_pair_active_token",
            expiresAt: activeAt,
            machineName: "homelab-3",
            labels: [],
          },
        },
      },
    }).body;
    assert.match(active, /border-status-ok-border bg-status-ok-bg/);
    assert.match(active, /bg-status-ok-dot/);
    assert.match(
      active,
      /id="copy-pairing-token-btn"[^>]*>(?:<!--.*?-->)*Copy token(?:<!--.*?-->)*</,
    );
    assert.doesNotMatch(active, /id="mint-fresh-token-btn"/);

    const expired = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [],
          workerServerUrl: "http://garimpo:50051",
        },
        form: {
          action: "pair",
          ok: true,
          pairing: {
            tokenId: "101",
            token: "grp_pair_expired_token",
            expiresAt: expiredAt,
            machineName: "homelab-3",
            labels: [],
          },
        },
      },
    }).body;
    const bannerStart = expired.indexOf('aria-label="Issued pairing token"');
    assert.ok(bannerStart >= 0);
    const expiredBanner = expired.slice(bannerStart);
    assert.match(expiredBanner, /border-status-error-border bg-status-error-bg/);
    assert.match(expiredBanner, /bg-status-error-dot/);
    assert.match(expiredBanner, /text-status-error-text/);
    assert.doesNotMatch(
      expiredBanner,
      /border-status-ok-border|bg-status-ok-bg|bg-status-ok-dot|text-status-ok-text/,
    );
    assert.match(expiredBanner, />Expired</);
    assert.match(
      expiredBanner,
      /id="mint-fresh-token-btn"[^>]*>(?:<!---->)*Mint fresh token(?:<!---->)*</,
    );
    assert.match(expiredBanner, /id="copy-pairing-token-btn"[^>]*disabled/);
  });

  it("computes post-revoke focus targets and encoded schedule links", () => {
    const before = [
      { id: "1", status: /** @type {const} */ ("online") },
      { id: "2", status: /** @type {const} */ ("draining") },
      { id: "3", status: /** @type {const} */ ("revoked") },
      { id: "4", status: /** @type {const} */ ("offline") },
    ];
    const afterMiddleRevoke = [
      { id: "1", status: /** @type {const} */ ("online") },
      { id: "2", status: /** @type {const} */ ("revoked") },
      { id: "3", status: /** @type {const} */ ("revoked") },
      { id: "4", status: /** @type {const} */ ("offline") },
    ];
    assert.equal(machinesLib.nextRevokeFocusTargetId(before, afterMiddleRevoke, "2"), "edit-btn-4");

    const afterLastRevoke = [
      { id: "1", status: /** @type {const} */ ("online") },
      { id: "2", status: /** @type {const} */ ("draining") },
      { id: "3", status: /** @type {const} */ ("revoked") },
      { id: "4", status: /** @type {const} */ ("revoked") },
    ];
    assert.equal(machinesLib.nextRevokeFocusTargetId(before, afterLastRevoke, "4"), "edit-btn-2");

    const afterOnlyRevoke = [{ id: "1", status: /** @type {const} */ ("revoked") }];
    assert.equal(
      machinesLib.nextRevokeFocusTargetId(
        [{ id: "1", status: /** @type {const} */ ("online") }],
        afterOnlyRevoke,
        "1",
      ),
      "toggle-pairing-btn",
    );

    assert.equal(machinesLib.workerScheduleHref("homelab-1"), "/schedule?machine=homelab-1");
    assert.equal(
      machinesLib.workerScheduleHref("box/1 & 2"),
      "/schedule?machine=box%2F1%20%26%202",
    );
  });

  it("formats cache machine bytes, key previews, summaries, and CLI commands", () => {
    assert.equal(machinesLib.formatBytes(0), "0 B");
    assert.equal(machinesLib.formatBytes(512), "512 B");
    assert.equal(machinesLib.formatBytes(1024), "1 KiB");
    assert.equal(machinesLib.formatBytes(1536), "1.5 KiB");
    assert.equal(machinesLib.formatBytes(String(10 * 1024 * 1024 * 1024)), "10 GiB");
    assert.equal(machinesLib.formatBytes(Math.round(2.4 * 1024 * 1024 * 1024)), "2.4 GiB");
    assert.equal(machinesLib.formatBytes(""), "—");
    assert.equal(machinesLib.formatBytes(-1), "—");

    const pubKey = "desktop-1:AbCdEfGhIjKlMnOpQrStUvWxYz0123456789+/AB9kA=";
    assert.equal(machinesLib.parseMachineKey(pubKey).keyName, "desktop-1");
    assert.equal(machinesLib.formatPublicKeyPreview(pubKey), "desktop-1:AbCdEf…9kA=");

    const summary = machinesLib.summarizeCacheMachines([
      {
        id: "1",
        name: "desktop-linux",
        publicKey: pubKey,
        keyName: "desktop-1",
        registeredAt: "2026-12-18T12:00:00.000Z",
        revokedAt: null,
      },
      {
        id: "2",
        name: "old-laptop",
        publicKey: "old-1:MnOpQrStUvWxYz0123456789+/ABCDEFGHIJKLMN4sQ=",
        keyName: "old-1",
        registeredAt: "2026-12-06T12:00:00.000Z",
        revokedAt: "2026-12-19T12:00:00.000Z",
      },
    ]);
    assert.deepEqual(summary, { active: 1, revoked: 1 });

    const serverUrl = "http://garimpo.tail174781.ts.net:50051";
    assert.equal(
      machinesLib.buildPublisherPublishCommand("desktop-linux", serverUrl),
      `garimpo-worker publish --server ${serverUrl} --machine desktop-linux`,
    );
    assert.equal(
      machinesLib.buildPublisherRevokeCommand("desktop-linux"),
      "garimpo admin cache machine revoke desktop-linux",
    );
    assert.equal(
      machinesLib.buildPublisherKeygenCommands("desktop-1"),
      "install -m 600 /dev/null /etc/nix/desktop-1.secret\n" +
        "nix key generate-secret --key-name desktop-1 > /etc/nix/desktop-1.secret\n" +
        "nix key convert-secret-to-public < /etc/nix/desktop-1.secret",
    );
    assert.equal(
      machinesLib.buildPublisherDaemonConfig("desktop-1"),
      "secret-key-files = /etc/nix/desktop-1.secret\ntrusted-users = root\nsandbox = true",
    );
    assert.equal(
      machinesLib.buildPublisherRegisterCommand("desktop-linux", "desktop-1"),
      'garimpo admin cache machine add desktop-linux "desktop-1:<public-key>"',
    );
    assert.equal(
      machinesLib.buildRevokedPublisherCleanupCommand("old-1"),
      "nix path-info --all --json | " +
        "jq -r 'to_entries[] | select(any(.value.signatures[]?; " +
        'startswith("old-1:"))) | .key\' | ' +
        "xargs -r nix-store --query --referrers-closure | sort -u | xargs -r nix-store --delete",
    );
  });

  it("refuses a key that the server can't have registered", () => {
    const material = "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789+/AB9kA=";
    const longest = "k".repeat(128);
    assert.deepEqual(machinesLib.parseMachineKey(`${longest}:${material}`), {
      keyName: longest,
      material,
    });
    for (const keyName of ["", "it's", 'a"b', "a b", "a\nb", "a$b", "k".repeat(129)]) {
      assert.throws(() => machinesLib.buildRevokedPublisherCleanupCommand(keyName), /keyName/);
      assert.throws(() => machinesLib.buildPublisherKeygenCommands(keyName), /keyName/);
      assert.throws(() => machinesLib.parseMachineKey(`${keyName}:${material}`), /Invariant/);
    }
    for (const key of [material, "desktop-1:", "desktop-1:short=", `desktop-1:${material}=`]) {
      assert.throws(() => machinesLib.parseMachineKey(key), /Invariant/);
    }
  });

  it("loads cache machines independently so publisher errors preserve CI workers", async (t) => {
    const server = await createServer({
      logLevel: "error",
      server: { middlewareMode: true, hmr: false, ws: false },
      appType: "custom",
    });
    t.after(() => server.close());

    const { control: serverControl } = await server.ssrLoadModule("/src/lib/server/grpc.ts");
    const { load } = await server.ssrLoadModule("/src/routes/machines/+page.server.ts");

    const sampleWorker = {
      id: 1n,
      name: "homelab-2",
      status: 1,
      os: 1,
      arch: 1,
      hardware: { cpuCores: 16, memoryMib: 65536, diskFreeMib: 419840n },
      capabilities: { nix: true, nixEvalJobs: true, fuzz: false, mutation: false },
      labels: ["homelab-2"],
      maxConcurrency: 6,
      paused: false,
      acceptingWork: true,
      lastHeartbeatAt: { seconds: 1766000000n, nanos: 0 },
      revokedAt: undefined,
      blockedCiSlots: 0,
      blockedCiSlotsBy: undefined,
    };

    const listWorkersMock = t.mock.method(
      serverControl(),
      "listWorkers",
      (
        /** @type {unknown} */ _req,
        /** @type {unknown} */ _md,
        /** @type {unknown} */ _opts,
        /** @type {(err: Error | null, res?: unknown) => void} */ reply,
      ) => {
        reply(null, { workers: [sampleWorker] });
      },
    );
    const listCacheMachinesMock = t.mock.method(
      serverControl(),
      "listCacheMachines",
      (
        /** @type {unknown} */ _req,
        /** @type {unknown} */ _md,
        /** @type {unknown} */ _opts,
        /** @type {(err: Error | null, res?: unknown) => void} */ reply,
      ) => {
        reply(null, {
          machines: [
            {
              id: 1n,
              name: "desktop-linux",
              publicKey: "desktop-1:AbCdEfGhIjKlMnOpQrStUvWxYz0123456789+/AB9kA=",
              registeredAt: { seconds: 1766000000n, nanos: 0 },
              revokedAt: undefined,
            },
            {
              id: 2n,
              name: "old-laptop",
              publicKey: "old-1:MnOpQrStUvWxYz0123456789+/ABCDEFGHIJKLMN4sQ=",
              registeredAt: { seconds: 1765000000n, nanos: 0 },
              revokedAt: { seconds: 1765900000n, nanos: 0 },
            },
          ],
          machinesMax: 64,
          machineBytesUsed: 2_576_980_378n,
          machineBytesMax: 10_737_418_240n,
        });
      },
    );

    const okResult = await load({
      depends: () => {},
      url: new URL("https://garimpo.tail174781.ts.net/machines"),
    });
    assert.equal(okResult.problem, null);
    assert.equal(okResult.workers.length, 1);
    assert.deepEqual(okResult.cacheMachinesState, {
      kind: "loaded",
      inventory: {
        machines: [
          {
            id: "1",
            name: "desktop-linux",
            publicKey: "desktop-1:AbCdEfGhIjKlMnOpQrStUvWxYz0123456789+/AB9kA=",
            keyName: "desktop-1",
            registeredAt: "2025-12-17T19:33:20.000Z",
            revokedAt: null,
          },
          {
            id: "2",
            name: "old-laptop",
            publicKey: "old-1:MnOpQrStUvWxYz0123456789+/ABCDEFGHIJKLMN4sQ=",
            keyName: "old-1",
            registeredAt: "2025-12-06T05:46:40.000Z",
            revokedAt: "2025-12-16T15:46:40.000Z",
          },
        ],
        machinesMax: 64,
        usedBytes: "2576980378",
        maxBytes: "10737418240",
      },
    });

    listCacheMachinesMock.mock.mockImplementation(
      (
        /** @type {unknown} */ _req,
        /** @type {unknown} */ _md,
        /** @type {unknown} */ _opts,
        /** @type {(err: Error | null, res?: unknown) => void} */ reply,
      ) => {
        const error = Object.assign(new Error("cache publisher service unavailable"), {
          code: grpcStatus.UNAVAILABLE,
          details: "cache publisher service unavailable",
        });
        reply(error);
      },
    );

    const degraded = await load({
      depends: () => {},
      url: new URL("https://garimpo.tail174781.ts.net/machines"),
    });
    assert.equal(degraded.problem, null);
    assert.equal(degraded.workers.length, 1);
    assert.equal(degraded.cacheMachinesState.kind, "error");
    assert.match(degraded.cacheMachinesState.problem, /unavailable/i);

    const machine = {
      id: 1n,
      name: "desktop-linux",
      publicKey: "desktop-1:AbCdEfGhIjKlMnOpQrStUvWxYz0123456789+/AB9kA=",
      registeredAt: { seconds: 1766000000n, nanos: 0 },
      revokedAt: undefined,
    };
    for (const response of [
      { machines: [{ ...machine, publicKey: "desktop-1" }], machinesMax: 64 },
      { machines: [{ ...machine, registeredAt: undefined }], machinesMax: 64 },
      { machines: [machine], machinesMax: 0 },
    ]) {
      listCacheMachinesMock.mock.mockImplementation(
        (
          /** @type {unknown} */ _req,
          /** @type {unknown} */ _md,
          /** @type {unknown} */ _opts,
          /** @type {(err: Error | null, res?: unknown) => void} */ reply,
        ) => {
          reply(null, { ...response, machineBytesUsed: 0n, machineBytesMax: 1n });
        },
      );
      const malformed = await load({
        depends: () => {},
        url: new URL("https://garimpo.tail174781.ts.net/machines"),
      });
      assert.equal(malformed.problem, null);
      assert.equal(malformed.workers.length, 1);
      assert.equal(malformed.cacheMachinesState.kind, "error");
    }

    listWorkersMock.mock.mockImplementation(
      (
        /** @type {unknown} */ _req,
        /** @type {unknown} */ _md,
        /** @type {unknown} */ _opts,
        /** @type {(err: Error | null, res?: unknown) => void} */ reply,
      ) => {
        reply(null, {
          workers: [{ ...sampleWorker, lastHeartbeatAt: { seconds: 10n ** 15n, nanos: 0 } }],
        });
      },
    );
    const unreadableWorker = await load({
      depends: () => {},
      url: new URL("https://garimpo.tail174781.ts.net/machines"),
    });
    assert.deepEqual(unreadableWorker.workers, []);
    assert.ok(unreadableWorker.problem);
  });

  it("renders Trusted Nix build publishers summary, rows, empty state, and degraded error", () => {
    const worker = {
      id: "1",
      name: "homelab-2",
      status: /** @type {const} */ ("online"),
      os: "linux",
      arch: "x86_64",
      cpuCores: 16,
      memoryMib: 65536,
      diskFreeMib: "419840",
      capabilities: ["nix"],
      labels: ["homelab-2"],
      maxConcurrency: 6,
      paused: false,
      acceptingWork: true,
      lastHeartbeatAt: "2026-12-20T12:00:00.000Z",
      revokedAt: null,
    };

    const populated = render(machinesPage, {
      props: {
        data: {
          pageTitle: "Machines",
          problem: null,
          workers: [worker],
          workerServerUrl: "http://garimpo.tail174781.ts.net:50051",
          cacheMachinesState: {
            kind: "loaded",
            inventory: {
              machinesMax: 64,
              usedBytes: String(Math.round(2.4 * 1024 * 1024 * 1024)),
              maxBytes: String(10 * 1024 * 1024 * 1024),
              machines: [
                {
                  id: "1",
                  name: "desktop-linux",
                  publicKey: "desktop-1:AbCdEfGhIjKlMnOpQrStUvWxYz0123456789+/AB9kA=",
                  keyName: "desktop-1",
                  registeredAt: "2026-12-18T12:00:00.000Z",
                  revokedAt: null,
                },
                {
                  id: "2",
                  name: "old-laptop",
                  publicKey: "old-1:MnOpQrStUvWxYz0123456789+/ABCDEFGHIJKLMN4sQ=",
                  keyName: "old-1",
                  registeredAt: "2026-12-06T12:00:00.000Z",
                  revokedAt: "2026-12-19T12:00:00.000Z",
                },
              ],
            },
          },
        },
        form: null,
      },
    });
    assert.match(populated.body, /Trusted Nix build publishers/);
    assert.match(populated.body, /2 \/ 64/);
    assert.match(populated.body, /2\.4 GiB \/ 10 GiB/);
    assert.match(populated.body, /desktop-linux/);
    assert.match(populated.body, /old-laptop/);
    assert.match(populated.body, /Copy key/);
    assert.match(populated.body, /Copy publish cmd/);
    assert.match(populated.body, /Copy revoke cmd/);
    assert.match(populated.body, /Copy cleanup cmd/);
    assert.match(populated.body, /Register a build publisher \(CLI\)/);
    assert.match(populated.body, /secret-key-files = \/etc\/nix\/desktop-1\.secret/);
    assert.match(
      populated.body,
      /publish --server http:\/\/garimpo\.tail174781\.ts\.net:50051 --machine desktop-linux/,
    );

    const empty = render(machinesPage, {
      props: {
        data: {
          pageTitle: "Machines",
          problem: null,
          workers: [worker],
          workerServerUrl: "http://garimpo.tail174781.ts.net:50051",
          cacheMachinesState: {
            kind: "loaded",
            inventory: {
              machinesMax: 64,
              usedBytes: "0",
              maxBytes: String(10 * 1024 * 1024 * 1024),
              machines: [],
            },
          },
        },
        form: null,
      },
    });
    assert.match(empty.body, /No trusted Nix build publishers registered yet/);
    assert.match(empty.body, /0 \/ 64/);

    const degraded = render(machinesPage, {
      props: {
        data: {
          pageTitle: "Machines",
          problem: null,
          workers: [worker],
          workerServerUrl: "http://garimpo.tail174781.ts.net:50051",
          cacheMachinesState: { kind: "error", problem: "control service unavailable" },
        },
        form: null,
      },
    });
    assert.match(degraded.body, /Could not list Nix build publishers: control service unavailable/);
    assert.match(degraded.body, /homelab-2/);
  });

  it("renders fresh, stale, and unknown worker headroom cleanly", () => {
    const now = new Date("2026-12-21T16:00:00.000Z");
    const fresh = machinesLib.formatWorkerHeadroom(
      {
        coresFreeMillicores: 4200,
        memoryAvailableMib: 12288,
        rootDiskFreeMib: "102400",
        nixStoreDiskFreeMib: "81920",
        ownerActive: false,
        reportedAt: "2026-12-21T15:59:52.000Z",
        stale: false,
      },
      now,
    );
    assert.equal(fresh.primary, "4.2 cores free, 12.0 GiB memory free");
    assert.equal(fresh.diskSummary, "Root disk 100.0 GiB free, Nix store 80.0 GiB free");
    assert.equal(fresh.ownerSummary, "Owner away");
    assert.equal(fresh.reportedSummary, "Reported 8s ago");
    assert.equal(fresh.stale, false);
    assert.equal(fresh.known, true);

    const stale = machinesLib.formatWorkerHeadroom(
      {
        coresFreeMillicores: null,
        memoryAvailableMib: null,
        rootDiskFreeMib: null,
        nixStoreDiskFreeMib: null,
        ownerActive: null,
        reportedAt: "2026-12-21T15:59:00.000Z",
        stale: true,
      },
      now,
    );
    assert.equal(stale.primary, "Headroom stale");
    assert.equal(stale.reportedSummary, "Last reported 1m ago");
    assert.equal(stale.stale, true);
    assert.equal(stale.known, false);

    const unknown = machinesLib.formatWorkerHeadroom(null, now);
    assert.equal(unknown.primary, "No live headroom");
    assert.equal(unknown.diskSummary, null);

    const worker = {
      id: "11",
      name: "desktop",
      status: /** @type {const} */ ("online"),
      headroom: {
        coresFreeMillicores: 24000,
        memoryAvailableMib: 49152,
        rootDiskFreeMib: "204800",
        nixStoreDiskFreeMib: "204800",
        ownerActive: true,
        reportedAt: "2026-12-21T15:59:55.000Z",
        stale: false,
      },
      os: "linux",
      arch: "x86_64",
      cpuCores: 32,
      memoryMib: 61440,
      diskFreeMib: "204800",
      capabilities: ["nix"],
      labels: ["desktop"],
      maxConcurrency: 4,
      paused: false,
      acceptingWork: true,
      lastHeartbeatAt: "2026-12-21T15:59:55.000Z",
      revokedAt: null,
    };
    /** @param {typeof worker} shown */
    const page = (shown) =>
      render(machinesPage, {
        props: {
          data: {
            cacheMachinesState: NO_PUBLISHERS,
            pageTitle: "Machines",
            problem: null,
            workers: [shown],
          },
        },
      }).body;
    const body = page(worker);
    assert.match(body, /24\.0 cores free, 48\.0 GiB memory free/);
    assert.match(body, /Owner active/);
    assert.doesNotMatch(body, /mem unknown|cpu unknown|cores unknown/);

    const staleBody = page({ ...worker, headroom: { ...worker.headroom, stale: true } });
    assert.match(staleBody, /id="details-row-11"[^]*Headroom stale[^]*Last reported/);
    assert.doesNotMatch(staleBody, /No disk headroom reported/);
  });

  it("renders worker budget summary and scheduling badge on /machines", () => {
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [
            {
              id: "12",
              name: "homelab-2",
              status: "online",
              headroom: null,
              budgetLeasing: true,
              budget: {
                coresMillicores: 12000,
                memoryMib: 12288,
                maxJobs: 8,
                memoryFloorMib: 2048,
              },
              supportsBudgetLeasing: true,
              budgetLimit: { coresMillicores: 13000, memoryMib: 13312 },
              nixDaemonMemory: { limitMib: 10240, roomMib: 9216 },
              os: "linux",
              arch: "x86_64",
              cpuCores: 8,
              memoryMib: 31928,
              diskFreeMib: "200000",
              capabilities: ["nix"],
              labels: ["homelab-2"],
              maxConcurrency: 4,
              paused: false,
              acceptingWork: true,
              lastHeartbeatAt: "2026-12-21T15:59:55.000Z",
              revokedAt: null,
            },
          ],
        },
      },
    });
    assert.match(
      body,
      /Budget leasing active: up to 12\.0 cores, 12\.0 GiB memory, max 8 jobs, 2\.0 GiB floor/,
    );
    assert.match(body, /Largest budget its node can spare: 13\.0 cores, 13\.0 GiB memory/);
    assert.match(body, /Its Nix daemon is limited to 10\.0 GiB, and builds share 9\.0 GiB of it/);
    assert.doesNotMatch(body, /action="\?\/fixedSlots"/);
    assert.match(body, /Fallback: fixed slots \(missing headroom\)/);
  });

  it("renders live badges and inline budget editor for server and owner workers", async () => {
    const budget = { coresMillicores: 12000, memoryMib: 24576, maxJobs: 8, memoryFloorMib: 4096 };
    const baseWorker = {
      status: "online",
      budgetLeasing: true,
      budget,
      supportsBudgetLeasing: true,
      os: "linux",
      arch: "x86_64",
      cpuCores: 16,
      memoryMib: 32768,
      diskFreeMib: "180000",
      capabilities: ["nix"],
      labels: ["homelab", "nix"],
      maxConcurrency: 4,
      paused: false,
      acceptingWork: true,
      lastHeartbeatAt: "2026-12-21T15:59:55.000Z",
      revokedAt: null,
    };
    const workers = [
      {
        ...baseWorker,
        id: "12",
        name: "nix-builder-01",
        headroom: {
          coresFreeMillicores: 6400,
          memoryAvailableMib: 14540,
          rootDiskFreeMib: "180000",
          nixStoreDiskFreeMib: "180000",
          ownerActive: null,
          reportedAt: "2026-12-21T15:59:55.000Z",
          stale: false,
        },
        budgetReservation: { jobId: "412", skips: 4 },
        ownerBudget: null,
      },
      {
        ...baseWorker,
        id: "13",
        name: "homelab-arm",
        headroom: {
          coresFreeMillicores: null,
          memoryAvailableMib: null,
          rootDiskFreeMib: null,
          nixStoreDiskFreeMib: null,
          ownerActive: null,
          reportedAt: "2026-12-21T15:59:10.000Z",
          stale: true,
        },
        budgetReservation: null,
        ownerBudget: null,
      },
      {
        ...baseWorker,
        id: "14",
        name: "mac-mini-ci",
        headroom: {
          coresFreeMillicores: 4000,
          memoryAvailableMib: 1433,
          rootDiskFreeMib: "120000",
          nixStoreDiskFreeMib: "120000",
          ownerActive: true,
          reportedAt: "2026-12-21T15:59:55.000Z",
          stale: false,
        },
        budgetReservation: null,
        ownerBudget: "present",
      },
    ];

    const { body: serverEditBody } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          controls: { pair: false, preset: "standard", edit: "12", drain: null, revoke: null },
          workers,
        },
      },
    });
    assert.match(serverEditBody, /Draining for job #412 \(4 skips\)/);
    assert.match(serverEditBody, /Fallback: fixed slots \(stale headroom\)/);
    assert.match(serverEditBody, /Paused: below memory floor/);
    assert.match(serverEditBody, /Fixed slots/);
    assert.match(serverEditBody, /Budget leasing/);
    assert.match(serverEditBody, /name="budgetCoresMillicores"/);
    assert.match(serverEditBody, /name="budgetMemoryMib"/);
    assert.match(serverEditBody, /name="budgetMaxJobs"/);
    assert.match(serverEditBody, /name="budgetMemoryFloorMib"/);
    assert.match(serverEditBody, /Clear saved budget/);

    const updateForm = /<form[^>]*action="\?\/update"[^]*?<\/form>/.exec(serverEditBody)?.[0];
    assert.ok(updateForm);
    const submitButtons = (updateForm.match(/<button[^>]*>/g) ?? []).filter((button) =>
      button.includes('type="submit"'),
    );
    const ownedButtons = submitButtons.filter((button) => !/ form="/.test(button));
    assert.equal(ownedButtons.length, 1, "Enter in a field must save, never clear the budget");
    assert.match(ownedButtons[0], /aria-label="Save settings for nix-builder-01"/);
    const clearButton = submitButtons.find((button) => button.includes("Clear saved budget for"));
    assert.match(clearButton ?? "", / form="clear-budget-form-12"/);
    assert.match(
      serverEditBody,
      /<form[^>]*id="clear-budget-form-12"[^>]*action="\?\/clearBudget"[^>]*>/,
    );

    const { body: ownerEditBody } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          controls: { pair: false, preset: "standard", edit: "14", drain: null, revoke: null },
          workers,
        },
      },
    });
    assert.match(ownerEditBody, /managed in this workstation's own configuration/);
    assert.doesNotMatch(ownerEditBody, /Clear saved budget/);
    assert.doesNotMatch(ownerEditBody, /action="\?\/clearBudget"/);
    assert.doesNotMatch(ownerEditBody, /name="budgetCoresMillicores"/);
    assert.match(ownerEditBody, /Fixed slots/);
    assert.match(ownerEditBody, /Budget leasing/);
  });

  it("says which of the owner's budgets applies to a workstation", () => {
    const budget = { coresMillicores: 24000, memoryMib: 40960, maxJobs: 8, memoryFloorMib: 4096 };
    const base = { budgetLeasing: true, supportsBudgetLeasing: true, budget };
    const summary = "up to 24.0 cores, 40.0 GiB memory, max 8 jobs, 4.0 GiB floor";
    assert.equal(
      machinesLib.formatWorkerBudget({ ...base, ownerBudget: "away" }),
      `Budget while owner is away: ${summary}`,
    );
    assert.equal(
      machinesLib.formatWorkerBudget({ ...base, ownerBudget: "present" }),
      `Budget while owner is active: ${summary}`,
    );
    assert.equal(
      machinesLib.formatWorkerBudget({ ...base, ownerBudget: "suspended" }),
      `Paused while owner is active (away budget: ${summary})`,
    );
    assert.equal(
      machinesLib.formatWorkerBudget({ ...base, ownerBudget: null }),
      `Budget leasing active: ${summary}`,
    );
    assert.equal(
      machinesLib.formatWorkerBudget({ ...base, supportsBudgetLeasing: false }),
      `Fixed slots, because this worker can't lease by budget (${summary})`,
    );
  });

  it("computes live badges for stale headroom, memory floor, and drain reservations", () => {
    const budget = { coresMillicores: 12000, memoryMib: 24576, maxJobs: 8, memoryFloorMib: 4096 };
    const freshHeadroom = {
      coresFreeMillicores: 6000,
      memoryAvailableMib: 10000,
      rootDiskFreeMib: "100000",
      nixStoreDiskFreeMib: "100000",
      ownerActive: null,
      reportedAt: "2026-12-21T15:59:55.000Z",
      stale: false,
    };
    /** @type {Parameters<typeof machinesLib.formatWorkerBudgetBadges>[0]} */
    const base = {
      status: "online",
      budgetLeasing: true,
      supportsBudgetLeasing: true,
      budget,
      headroom: freshHeadroom,
      budgetReservation: null,
    };

    assert.deepEqual(machinesLib.formatWorkerBudgetBadges(base), []);
    assert.deepEqual(machinesLib.formatWorkerBudgetBadges({ ...base, budgetLeasing: false }), []);
    assert.deepEqual(
      machinesLib.formatWorkerBudgetBadges({ ...base, supportsBudgetLeasing: false }),
      [],
    );
    for (const status of /** @type {const} */ (["offline", "revoked"])) {
      assert.deepEqual(
        machinesLib.formatWorkerBudgetBadges({
          ...base,
          status,
          headroom: { ...freshHeadroom, stale: true },
        }),
        [],
        `a worker that is ${status} leases nothing, so it has no fallback`,
      );
    }
    assert.deepEqual(machinesLib.formatWorkerBudgetBadges({ ...base, headroom: null }), [
      { tone: "warning", label: "Fallback: fixed slots (missing headroom)" },
    ]);
    assert.deepEqual(
      machinesLib.formatWorkerBudgetBadges({
        ...base,
        headroom: { ...freshHeadroom, stale: true },
      }),
      [{ tone: "warning", label: "Fallback: fixed slots (stale headroom)" }],
    );
    assert.deepEqual(
      machinesLib.formatWorkerBudgetBadges({
        ...base,
        headroom: { ...freshHeadroom, memoryAvailableMib: 2048 },
      }),
      [{ tone: "warning", label: "Paused: below memory floor" }],
    );
    assert.deepEqual(
      machinesLib.formatWorkerBudgetBadges({
        ...base,
        budgetReservation: { jobId: "412", skips: 3 },
      }),
      [],
    );
    assert.deepEqual(
      machinesLib.formatWorkerBudgetBadges({
        ...base,
        budgetReservation: { jobId: "412", skips: 4 },
      }),
      [{ tone: "info", label: "Draining for job #412 (4 skips)" }],
    );
  });

  it("validates, saves, clears, and protects worker budgets in the update action", async (t) => {
    const { Worker } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");
    /**
     * @param {Control.UpdateWorkerRequest} request
     * @param {unknown} _metadata
     * @param {unknown} _options
     * @param {import("@grpc/grpc-js").requestCallback<Control.UpdateWorkerResponse>} reply
     */
    function update(request, _metadata, _options, reply) {
      reply(null, { worker: Worker.create({ id: request.workerId }) });
    }
    const rpc = t.mock.method(control(), "updateWorker", update);

    const baseFields = {
      workerId: "7",
      originalSlots: "4",
      maxConcurrency: "4",
      originalLabels: "nix",
      labels: "nix",
      originalCodeRule: "any-run",
      codeRule: "any-run",
      originalCodeProjects: "",
      codeProjects: "",
      originalSchedulingMode: "fixed",
      schedulingMode: "budget",
      originalBudgetCoresMillicores: "",
      originalBudgetMemoryMib: "",
      originalBudgetMaxJobs: "",
      originalBudgetMemoryFloorMib: "",
    };
    const newBudget = {
      budgetCoresMillicores: "12000",
      budgetMemoryMib: "24576",
      budgetMaxJobs: "8",
      budgetMemoryFloorMib: "4096",
    };
    const savedBudget = {
      originalBudgetCoresMillicores: "12000",
      originalBudgetMemoryMib: "24576",
      originalBudgetMaxJobs: "8",
      originalBudgetMemoryFloorMib: "4096",
    };
    const blankBudget = {
      budgetCoresMillicores: "",
      budgetMemoryMib: "",
      budgetMaxJobs: "",
      budgetMemoryFloorMib: "",
    };

    /** @param {Record<string, string>} fields */
    const request = (fields) =>
      new Request("http://localhost/machines", {
        method: "POST",
        body: new URLSearchParams(fields),
      });
    /** @param {Record<string, string>} overrides */
    const postWithoutBudgetFields = (overrides = {}) =>
      machinesActions.update({ request: request({ ...baseFields, ...overrides }) });
    /** @param {Record<string, string>} overrides */
    const post = (overrides = {}) => postWithoutBudgetFields({ ...newBudget, ...overrides });

    const outOfRange = await post({
      budgetCoresMillicores: "500",
      budgetMemoryMib: "128",
      budgetMaxJobs: "40",
      budgetMemoryFloorMib: "100",
    });
    assert.equal(outOfRange.status, 400);
    assert.match(outOfRange.data.fieldErrors.budgetCoresMillicores, /1000 and 256000/);
    assert.match(outOfRange.data.fieldErrors.budgetMemoryMib, /256 and 16777216/);
    assert.match(outOfRange.data.fieldErrors.budgetMaxJobs, /1 and 32/);
    assert.match(outOfRange.data.fieldErrors.budgetMemoryFloorMib, /256 and 16777216/);
    assert.equal(outOfRange.data.values.budgetCoresMillicores, "500");
    assert.equal(rpc.mock.callCount(), 0);

    const deployRejected = await post({ labels: "deploy" });
    assert.equal(deployRejected.status, 400);
    assert.match(deployRejected.data.fieldErrors.schedulingMode, /Deploy workers cannot/);
    assert.equal(deployRejected.data.values.labels, "deploy");
    assert.equal(rpc.mock.callCount(), 0);

    const saved = await post();
    assert.equal(saved.ok, true);
    assert.equal(rpc.mock.callCount(), 1);
    const saveReq = rpc.mock.calls.at(-1)?.arguments[0];
    assert.ok(saveReq);
    assert.equal(saveReq.budgetLeasing, true);
    assert.deepEqual(saveReq.budget, {
      coresMillicores: 12000,
      memoryMib: 24576,
      maxJobs: 8,
      memoryFloorMib: 4096,
    });
    assert.equal(saveReq.clearBudget, false);

    const defaulted = await post({ budgetMaxJobs: "", budgetMemoryFloorMib: "" });
    assert.equal(defaulted.ok, true);
    const defaultedBudget = rpc.mock.calls.at(-1)?.arguments[0].budget;
    assert.equal(defaultedBudget?.maxJobs, 8);
    assert.equal(defaultedBudget?.memoryFloorMib, 2048);

    const unchanged = await post({ ...savedBudget, originalSchedulingMode: "budget" });
    assert.equal(unchanged.ok, true);
    const unchangedReq = rpc.mock.calls.at(-1)?.arguments[0];
    assert.equal(unchangedReq?.budget, undefined);
    assert.equal(unchangedReq?.budgetLeasing, undefined);

    const callsBeforeBlank = rpc.mock.callCount();
    for (const schedulingMode of ["fixed", "budget"]) {
      const blanked = await post({ ...savedBudget, ...blankBudget, schedulingMode });
      assert.equal(
        blanked.status,
        400,
        `a blanked budget is not ignored in ${schedulingMode} mode`,
      );
      assert.match(blanked.data.fieldErrors.budgetCoresMillicores, /1000 and 256000/);
    }
    const deployKeepsBudget = await postWithoutBudgetFields({
      ...savedBudget,
      schedulingMode: "fixed",
      labels: "deploy",
    });
    assert.equal(deployKeepsBudget.status, 400);
    assert.match(deployKeepsBudget.data.fieldErrors.schedulingMode, /Clear it first/);
    assert.equal(deployKeepsBudget.data.values.budgetCoresMillicores, "12000");
    assert.equal(rpc.mock.callCount(), callsBeforeBlank);

    const cleared = await machinesActions.clearBudget({ request: request({ workerId: "7" }) });
    assert.equal(cleared.ok, true);
    assert.equal(cleared.action, "clearBudget");
    const clearReq = rpc.mock.calls.at(-1)?.arguments[0];
    assert.ok(clearReq);
    assert.equal(clearReq.clearBudget, true);
    assert.equal(clearReq.budget, undefined);
    assert.equal(clearReq.budgetLeasing, undefined);
    assert.equal(clearReq.maxConcurrency, undefined);
    assert.equal(clearReq.labels, undefined);

    const badClear = await machinesActions.clearBudget({ request: request({ workerId: "x" }) });
    assert.equal(badClear.status, 400);

    for (const [originalSchedulingMode, schedulingMode] of [
      ["budget", "fixed"],
      ["fixed", "budget"],
    ]) {
      const switched = await postWithoutBudgetFields({
        ...savedBudget,
        originalSchedulingMode,
        schedulingMode,
      });
      assert.equal(switched.ok, true);
      const switchReq = rpc.mock.calls.at(-1)?.arguments[0];
      assert.ok(switchReq);
      assert.equal(switchReq.budgetLeasing, schedulingMode === "budget");
      assert.equal(switchReq.budget, undefined, "an owner's budget is never sent back");
      assert.equal(switchReq.clearBudget, false);
    }

    t.mock.method(
      control(),
      "updateWorker",
      (
        /** @type {Control.UpdateWorkerRequest} */ _request,
        /** @type {unknown} */ _metadata,
        /** @type {unknown} */ _options,
        /** @type {import("@grpc/grpc-js").requestCallback<Control.UpdateWorkerResponse>} */ reply,
      ) => {
        const err = /** @type {import("@grpc/grpc-js").ServiceError} */ (
          Object.assign(new Error("deploy workers cannot use budget leasing"), {
            code: 3,
            details: "deploy workers cannot use budget leasing",
            metadata: {},
          })
        );
        reply(err);
      },
    );
    const grpcRejected = await post();
    assert.equal(grpcRejected.status, 400);
    assert.match(grpcRejected.data.problem, /deploy workers cannot use budget leasing/i);
    assert.equal(grpcRejected.data.values.budgetCoresMillicores, "12000");
    const clearRejected = await machinesActions.clearBudget({
      request: request({ workerId: "7" }),
    });
    assert.equal(clearRejected.status, 400);
    assert.equal(clearRejected.data.action, "clearBudget");
  });

  it("maps fallback in workerView and renders badge and edit toggle on /machines", async () => {
    const { WorkerArch, WorkerOs, WorkerStatus } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/types.ts",
    );
    const mapped = workerView({
      id: 19n,
      name: "homelab-fallback",
      status: WorkerStatus.ONLINE,
      os: WorkerOs.LINUX,
      arch: WorkerArch.X86_64,
      labels: ["homelab"],
      maxConcurrency: 4,
      paused: false,
      acceptingWork: true,
      blockedCiSlots: 0,
      budgetLeasing: false,
      supportsBudgetLeasing: false,
      fallback: true,
    });
    assert.equal(mapped.fallback, true);

    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          controls: { edit: "19" },
          workers: [
            {
              ...mapped,
              capabilities: ["nix"],
            },
          ],
        },
      },
    });
    assert.match(body, />fallback</);
    assert.match(body, /name="originalFallback" value="true"/);
    assert.match(body, /Fallback worker/);
    assert.match(body, /Prefer for jobs requeued after a lost lease/);
  });

  it("preserves fuzz capability and batchLane in workerView and renders them on /machines", () => {
    assert.equal(machinesLib.formatWorkerBatchLane(null), null);
    assert.equal(machinesLib.formatWorkerBatchLane(undefined), null);
    assert.equal(
      machinesLib.formatWorkerBatchLane({ maxCpuMillicores: 2000, maxMemoryMib: 4096 }),
      "Batch lane: 2.0c · 4096 MiB",
    );

    const mapped = workerView(
      /** @type {any} */ ({
        id: 21n,
        name: "worker-mini",
        status: 1,
        os: 1,
        arch: 1,
        hardware: { cpuCores: 4, memoryMib: 8192, diskFreeMib: 102400n },
        capabilities: {
          nix: true,
          nixEvalJobs: false,
          podman: true,
          docker: false,
          fuzz: true,
          batchLane: { maxCpuMillicores: 2000, maxMemoryMib: 4096 },
        },
        labels: ["homelab"],
        maxConcurrency: 2,
        paused: false,
        acceptingWork: true,
      }),
    );
    assert.deepEqual(mapped.capabilities, ["nix", "podman", "fuzz"]);
    assert.deepEqual(mapped.batchLane, { maxCpuMillicores: 2000, maxMemoryMib: 4096 });

    const withoutLane = workerView(
      /** @type {any} */ ({
        id: 22n,
        name: "worker-plain",
        status: 1,
        os: 1,
        arch: 1,
        hardware: { cpuCores: 4, memoryMib: 8192, diskFreeMib: 102400n },
        capabilities: { nix: true, fuzz: false },
        labels: [],
        maxConcurrency: 2,
        paused: false,
        acceptingWork: true,
      }),
    );
    assert.deepEqual(withoutLane.capabilities, ["nix"]);
    assert.equal(withoutLane.batchLane, null);

    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [mapped, withoutLane],
        },
      },
    });
    assert.match(body, /Batch lane: 2\.0c · 4096 MiB/);
    assert.match(body, /details-row-21/);
    assert.match(body, />nix</);
    assert.match(body, />podman</);
    assert.match(body, />fuzz</);
  });

  it("scopes presets to Nix tabs, echoes pairing policy on SSR, and links hints", async (t) => {
    const expiresSeconds = BigInt(Math.floor(Date.now() / 1000) + 3600);
    t.mock.method(
      control(),
      "createPairingToken",
      (
        /** @type {Control.CreatePairingTokenRequest} */ _request,
        /** @type {unknown} */ _metadata,
        /** @type {unknown} */ _options,
        /**
         * @type {import("@grpc/grpc-js").requestCallback<
         *   Control.CreatePairingTokenResponse
         * >}
         */
        reply,
      ) => {
        reply(null, {
          tokenId: 77n,
          token: "grp_pair_scoped_preset",
          expiresAt: { seconds: expiresSeconds, nanos: 0 },
        });
      },
    );

    const paired = await machinesActions.pair({
      request: new Request("http://localhost/machines", {
        method: "POST",
        body: new URLSearchParams({
          machineName: "desk-77",
          labels: "nix",
          ttl: "1h",
          codeRule: "named-projects",
          codeProjects: " garimpo , homelab ",
        }),
      }),
    });
    assert.equal(paired.ok, true);
    assert.deepEqual(paired.pairing.codeRule, {
      kind: "named-projects",
      projects: ["garimpo", "homelab"],
    });
    assert.equal(paired.pairing.ttlSeconds, 3600);

    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workerServerUrl: "http://garimpo.tail174781.ts.net:50051",
          workers: [
            {
              id: "77",
              name: "desk-77",
              status: "online",
              os: "linux",
              arch: "x86_64",
              cpuCores: 8,
              memoryMib: 16384,
              diskFreeMib: "100000",
              capabilities: ["nix"],
              labels: [],
              maxConcurrency: 2,
              paused: false,
              acceptingWork: true,
              lastHeartbeatAt: null,
              revokedAt: null,
            },
          ],
        },
        form: paired,
      },
    });

    assert.match(body, /Accepts: only garimpo, homelab/);

    const tablistIdx = body.indexOf('role="tablist"');
    const serverUrlIdx = body.indexOf('id="onboarding-server-url"');
    assert.ok(tablistIdx >= 0 && serverUrlIdx > tablistIdx);

    const cliStart = body.indexOf('id="setup-panel-cli"');
    const nixosStart = body.indexOf('id="setup-panel-nixos"');
    const darwinStart = body.indexOf('id="setup-panel-darwin"');
    assert.ok(cliStart >= 0 && nixosStart > cliStart && darwinStart > nixosStart);

    const cliPanel = body.slice(cliStart, nixosStart);
    const nixosPanel = body.slice(nixosStart, darwinStart);
    const darwinPanel = body.slice(darwinStart);
    assert.doesNotMatch(cliPanel, /Role preset|onboarding-preset/);
    assert.match(nixosPanel, /id="onboarding-preset-nixos"/);
    assert.match(darwinPanel, /id="onboarding-preset-darwin"/);

    assert.match(body, /id="pause-btn-77"/);
    assert.match(
      body,
      /id="publisher-server-url"[^>]*aria-describedby="publisher-server-url-hint"/,
    );
    assert.match(body, /id="publisher-server-url-hint"/);
  });
});
