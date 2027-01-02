import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { Server, ServerCredentials, status as grpcStatus } from "@grpc/grpc-js";
import { createTestViteServer } from "./vite-server.js";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/projects").GITHUB_APP_SETTINGS_URL} */
let GITHUB_APP_SETTINGS_URL;
/** @type {typeof import("../src/lib/projects").DEFAULT_BRANCH_PROJECTS_MAX} */
let DEFAULT_BRANCH_PROJECTS_MAX;
/** @type {typeof import("../src/lib/projects").DEFAULT_BRANCH_RUNS_MAX} */
let DEFAULT_BRANCH_RUNS_MAX;
/** @type {typeof import("../src/lib/projects").matchDefaultBranchRuns} */
let matchDefaultBranchRuns;
/** @type {typeof import("../src/lib/projects").normalizeDefaultBranch} */
let normalizeDefaultBranch;
/** @type {typeof import("../src/lib/projects").projectStatus} */
let projectStatus;
/** @type {typeof import("../src/lib/projects").projectHeaderStatus} */
let projectHeaderStatus;
/** @type {typeof import("../src/lib/projects").formatConfigSyncErrorPreview} */
let formatConfigSyncErrorPreview;
/** @type {typeof import("../src/lib/projects").fullConfigSyncErrorIfTruncated} */
let fullConfigSyncErrorIfTruncated;
/** @type {typeof import("../src/lib/projects").STARTER_CI_TEMPLATES} */
let STARTER_CI_TEMPLATES;
/** @type {typeof import("../src/lib/projects").starterCiTemplate} */
let starterCiTemplate;
/** @type {import("svelte").Component<any>} */
let projectsPage;
/** @type {import("svelte").Component<any>} */
let projectLayout;
/** @type {import("svelte").Component<any>} */
let projectOverviewPage;
/** @type {typeof import("svelte").createRawSnippet} */
let createRawSnippet;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ createRawSnippet } = await vite.ssrLoadModule("svelte"));
  ({
    GITHUB_APP_SETTINGS_URL,
    DEFAULT_BRANCH_PROJECTS_MAX,
    DEFAULT_BRANCH_RUNS_MAX,
    matchDefaultBranchRuns,
    normalizeDefaultBranch,
    projectStatus,
    projectHeaderStatus,
    formatConfigSyncErrorPreview,
    fullConfigSyncErrorIfTruncated,
    STARTER_CI_TEMPLATES,
    starterCiTemplate,
  } = await vite.ssrLoadModule("/src/lib/projects.ts"));
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
  projectLayout = (await vite.ssrLoadModule("/src/routes/projects/[slug]/+layout.svelte")).default;
  projectOverviewPage = (await vite.ssrLoadModule("/src/routes/projects/[slug]/+page.svelte"))
    .default;
});

after(async () => {
  await vite.close();
});

describe("matchDefaultBranchRuns and project status helpers", () => {
  it("matches newest default-branch run per project and ignores other refs", () => {
    const matched = matchDefaultBranchRuns(
      [
        { id: "1", defaultBranch: "main" },
        { id: "2", defaultBranch: "trunk" },
        { id: "3", defaultBranch: "" },
        { id: "4", defaultBranch: "main" },
      ],
      [
        {
          id: "50",
          projectId: "1",
          refName: "refs/heads/main",
          state: "succeeded",
          headSha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
          createdAt: "2026-12-16T10:00:00.000Z",
        },
        {
          id: "55",
          projectId: "1",
          refName: "refs/pull/12/head",
          state: "failed",
          headSha: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
          createdAt: "2026-12-16T11:00:00.000Z",
        },
        {
          id: "52",
          projectId: "1",
          refName: "refs/heads/main",
          state: "failed",
          headSha: "cccccccccccccccccccccccccccccccccccccccc",
          createdAt: "2026-12-16T10:30:00.000Z",
        },
        {
          id: "60",
          projectId: "2",
          refName: "refs/heads/main",
          state: "succeeded",
          headSha: "dddddddddddddddddddddddddddddddddddddddd",
          createdAt: "2026-12-16T09:00:00.000Z",
        },
        {
          id: "61",
          projectId: "2",
          refName: "refs/heads/trunk",
          state: "running",
          headSha: "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
          createdAt: "2026-12-16T12:00:00.000Z",
        },
        {
          id: "70",
          projectId: "3",
          refName: "refs/heads/main",
          state: "succeeded",
          headSha: "ffffffffffffffffffffffffffffffffffffffff",
          createdAt: null,
        },
        {
          id: "80",
          projectId: "999",
          refName: "refs/heads/main",
          state: "failed",
          headSha: "1111111111111111111111111111111111111111",
          createdAt: "2026-12-16T12:00:00.000Z",
        },
      ],
    );

    assert.deepEqual(matched, {
      1: {
        id: "52",
        state: "failed",
        headSha: "cccccccccccccccccccccccccccccccccccccccc",
        createdAt: "2026-12-16T10:30:00.000Z",
      },
      2: {
        id: "61",
        state: "running",
        headSha: "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
        createdAt: "2026-12-16T12:00:00.000Z",
      },
      3: {
        id: "70",
        state: "succeeded",
        headSha: "ffffffffffffffffffffffffffffffffffffffff",
        createdAt: null,
      },
      4: null,
    });
  });

  it("keeps flake check readiness distinct from default-branch run state", () => {
    assert.deepEqual(
      projectStatus({
        enabled: true,
        appVisible: true,
        lastRunHasX8664LinuxChecks: true,
      }),
      { kind: "ready", label: "Ready", tone: "ok" },
    );
    assert.equal(normalizeDefaultBranch("  trunk  "), "trunk");
    assert.equal(normalizeDefaultBranch("   "), "main");
  });

  it("derives projectHeaderStatus across all readiness states and rejects non-booleans", () => {
    assert.deepEqual(projectHeaderStatus({ enabled: true, appVisible: true }), {
      kind: "enabled",
      label: "Enabled",
      tone: "ok",
      canDispatch: true,
      dispatchBlockedReason: null,
    });
    assert.deepEqual(projectHeaderStatus({ enabled: true, appVisible: false }), {
      kind: "app_access_needed",
      label: "App access needed",
      tone: "error",
      canDispatch: false,
      dispatchBlockedReason: "Manual dispatch requires GitHub App access for this repository.",
    });
    assert.deepEqual(projectHeaderStatus({ enabled: false, appVisible: true }), {
      kind: "disabled",
      label: "Disabled",
      tone: "neutral",
      canDispatch: false,
      dispatchBlockedReason: "Manual dispatch is unavailable while this project is disabled.",
    });
    assert.deepEqual(projectHeaderStatus({ enabled: false, appVisible: false }), {
      kind: "disabled",
      label: "Disabled",
      tone: "neutral",
      canDispatch: false,
      dispatchBlockedReason: "Manual dispatch is unavailable while this project is disabled.",
    });
    assert.throws(
      () => projectHeaderStatus(/** @type {any} */ ({ enabled: true })),
      /project\.appVisible must be a boolean/,
    );
    assert.throws(
      () => projectHeaderStatus(/** @type {any} */ ({ enabled: "yes", appVisible: true })),
      /project\.enabled must be a boolean/,
    );
  });

  it("prioritizes config_sync_error over ready/unchecked and truncates multiline previews", () => {
    assert.deepEqual(
      projectStatus({
        enabled: true,
        appVisible: true,
        lastRunHasX8664LinuxChecks: true,
        configSyncError: "unknown field `fuzz_timeout`",
      }),
      { kind: "config_sync_error", label: "Config sync failed", tone: "error" },
    );
    assert.deepEqual(
      projectStatus({
        enabled: true,
        appVisible: true,
        lastRunHasX8664LinuxChecks: false,
        configSyncError: "invalid TOML",
      }),
      { kind: "config_sync_error", label: "Config sync failed", tone: "error" },
    );
    assert.deepEqual(
      projectStatus({
        enabled: true,
        appVisible: true,
        lastRunHasX8664LinuxChecks: null,
        configSyncError: "invalid TOML",
      }),
      { kind: "config_sync_error", label: "Config sync failed", tone: "error" },
    );
    assert.deepEqual(
      projectStatus({
        enabled: false,
        appVisible: true,
        lastRunHasX8664LinuxChecks: true,
        configSyncError: "invalid TOML",
      }),
      { kind: "disabled", label: "Disabled", tone: "neutral" },
    );
    assert.deepEqual(
      projectStatus({
        enabled: true,
        appVisible: false,
        lastRunHasX8664LinuxChecks: true,
        configSyncError: "invalid TOML",
      }),
      { kind: "app_access_needed", label: "App access needed", tone: "error" },
    );
    assert.equal(formatConfigSyncErrorPreview("   \n  "), null);
    assert.equal(
      formatConfigSyncErrorPreview("line 1\n  line 2\t\tline 3"),
      "line 1 line 2 line 3",
    );
    assert.equal(formatConfigSyncErrorPreview("a😀bc", 3), "a😀…");
    assert.equal(formatConfigSyncErrorPreview("ab", 1), "…");
    assert.throws(() => formatConfigSyncErrorPreview("ab", 0), RangeError);
    const truncated = formatConfigSyncErrorPreview("a".repeat(200), 20);
    assert.equal(truncated, `${"a".repeat(19)}…`);
    assert.equal(fullConfigSyncErrorIfTruncated(null), null);
    assert.equal(fullConfigSyncErrorIfTruncated("  \n "), null);
    assert.equal(fullConfigSyncErrorIfTruncated(` ${"a".repeat(140)}\n`), null);
    assert.equal(fullConfigSyncErrorIfTruncated(` ${"a".repeat(141)}\n`), "a".repeat(141));
    const multiline = `line 1\n  ${"b".repeat(140)}`;
    assert.equal(fullConfigSyncErrorIfTruncated(multiline), multiline);
  });

  it("rejects duplicate IDs, corrupt inputs, and oversized slices", () => {
    const validRun = {
      id: "10",
      projectId: "1",
      refName: "refs/heads/main",
      state: "succeeded",
      headSha: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
      createdAt: "2026-12-16T10:00:00.000Z",
    };

    assert.throws(
      () =>
        matchDefaultBranchRuns(
          [
            { id: "1", defaultBranch: "main" },
            { id: "1", defaultBranch: "trunk" },
          ],
          [],
        ),
      /duplicate project\.id/,
    );
    assert.throws(
      () => matchDefaultBranchRuns([{ id: "__proto__", defaultBranch: "main" }], []),
      /project\.id must be a positive int64 string/,
    );
    assert.throws(
      () => matchDefaultBranchRuns([{ id: "9223372036854775808", defaultBranch: "main" }], []),
      /project\.id exceeds int64 max/,
    );
    assert.throws(
      () =>
        matchDefaultBranchRuns(
          [{ id: "1", defaultBranch: "main" }],
          [validRun, { ...validRun, state: "failed" }],
        ),
      /duplicate run\.id/,
    );
    assert.throws(
      () =>
        matchDefaultBranchRuns([{ id: "1", defaultBranch: "main" }], [{ ...validRun, id: "0" }]),
      /run\.id must be a positive int64 string/,
    );
    assert.throws(
      () =>
        matchDefaultBranchRuns(
          [{ id: "1", defaultBranch: "main" }],
          [{ ...validRun, headSha: "   " }],
        ),
      /run\.headSha must be non-empty/,
    );
    const tooManyProjects = Array.from({ length: DEFAULT_BRANCH_PROJECTS_MAX + 1 }, (_, i) => ({
      id: String(i + 1),
      defaultBranch: "main",
    }));
    assert.throws(() => matchDefaultBranchRuns(tooManyProjects, []), /projects length/);

    const tooManyRuns = Array.from({ length: DEFAULT_BRANCH_RUNS_MAX + 1 }, (_, i) => ({
      ...validRun,
      id: String(i + 1),
    }));
    assert.throws(
      () => matchDefaultBranchRuns([{ id: "1", defaultBranch: "main" }], tooManyRuns),
      /runs length/,
    );
  });
});

describe("projects page server loader with ListRuns", () => {
  /** @type {Server} */
  let controlService;
  /** @type {import("vite").ViteDevServer} */
  let loaderVite;
  /** @type {string | undefined} */
  let previousGrpcUrl;
  /** @type {(event: { depends?: (dep: string) => void; url: URL }) => Promise<any>} */
  let loadProjectsPage;
  /** @type {(req: { limit: number }, cb: import("@grpc/grpc-js").sendUnaryData<Buffer>) => void} */
  let handleListRuns = (_req, cb) => cb({ code: grpcStatus.UNIMPLEMENTED, details: "unset" });
  /** @type {(cb: import("@grpc/grpc-js").sendUnaryData<Buffer>) => void} */
  let handleListHeldRuns = (cb) => cb(null, Buffer.from(ListRunsResponse.toBinary({ runs: [] })));
  /** @type {typeof import("../src/lib/proto/garimpo/v1/control").ListRunsResponse} */
  let ListRunsResponse;
  /** @type {typeof import("../src/lib/proto/garimpo/v1/types").RunPriority} */
  let RunPriority;
  /** @type {typeof import("../src/lib/proto/garimpo/v1/types").RunPriorityReason} */
  let RunPriorityReason;
  /** @type {typeof import("../src/lib/proto/garimpo/v1/types").RunState} */
  let RunState;
  /** @type {typeof import("../src/lib/proto/garimpo/v1/types").RunTriggerEvent} */
  let RunTriggerEvent;
  /** @type {typeof import("../src/lib/server/ci").RUNS_FETCH_MAX} */
  let RUNS_FETCH_MAX;

  before(async () => {
    const controlProto = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts");
    const typesProto = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");
    ({ RUNS_FETCH_MAX } = await vite.ssrLoadModule("/src/lib/server/ci.ts"));
    const { ListProjectsResponse, ListRunsRequest, ListUndeclaredReposResponse } = controlProto;
    ({ ListRunsResponse } = controlProto);
    const { ProjectMode, ProjectVisibility } = typesProto;
    ({ RunPriority, RunPriorityReason, RunState, RunTriggerEvent } = typesProto);

    const emptyUndeclared = Buffer.from(
      ListUndeclaredReposResponse.toBinary({
        outcome: { oneofKind: "listed", listed: { repos: [] } },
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
                githubRepoId: 1001n,
                installationId: 42n,
                defaultBranch: "main",
                visibility: ProjectVisibility.PUBLIC,
                mode: ProjectMode.GATE,
                defaultLabels: ["nix"],
                enabled: true,
                managedInGit: true,
                lastRunHasX8664LinuxChecks: true,
                configSyncError: "garimpo.toml parse error at line 14",
                configSyncErrorAt: { seconds: 1_765_879_500n, nanos: 0 },
              },
              {
                id: 2n,
                slug: "elo",
                githubOwner: "lorenzolfm",
                githubRepo: "elo",
                githubRepoId: 1002n,
                installationId: 42n,
                defaultBranch: "trunk",
                visibility: ProjectVisibility.PRIVATE,
                mode: ProjectMode.GATE,
                defaultLabels: ["nix"],
                enabled: true,
                managedInGit: true,
                lastRunHasX8664LinuxChecks: true,
              },
            ],
          });
          callback(null, Buffer.from(payload));
        },
        listUndeclaredRepos: (
          /** @type {import("@grpc/grpc-js").ServerUnaryCall<Buffer, Buffer>} */ _call,
          /** @type {import("@grpc/grpc-js").sendUnaryData<Buffer>} */ callback,
        ) => {
          callback(null, emptyUndeclared);
        },
        listRuns: (
          /** @type {import("@grpc/grpc-js").ServerUnaryCall<Buffer, Buffer>} */ call,
          /** @type {import("@grpc/grpc-js").sendUnaryData<Buffer>} */ callback,
        ) => {
          const decoded = ListRunsRequest.fromBinary(call.request);
          if (decoded.state === RunState.HELD) {
            handleListHeldRuns(callback);
            return;
          }
          handleListRuns({ limit: decoded.limit }, callback);
        },
      },
    );

    const port = await new Promise((resolve, reject) =>
      controlService.bindAsync("127.0.0.1:0", ServerCredentials.createInsecure(), (error, bound) =>
        error ? reject(error) : resolve(bound),
      ),
    );
    previousGrpcUrl = process.env.GARIMPO_GRPC_URL;
    process.env.GARIMPO_GRPC_URL = `127.0.0.1:${port}`;

    loaderVite = await createTestViteServer({ appType: "custom" });
    const { controlSession } = await loaderVite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { load } = await loaderVite.ssrLoadModule("/src/routes/projects/+page.server.ts");
    loadProjectsPage = (event) => controlSession.run("test-session", load, event);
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

  it("counts held runs per project and reports a failed count instead of zero", async (t) => {
    const initial = handleListHeldRuns;
    t.after(() => {
      handleListHeldRuns = initial;
    });
    handleListRuns = (_req, callback) =>
      callback(null, Buffer.from(ListRunsResponse.toBinary({ runs: [] })));
    const visit = () =>
      loadProjectsPage({ depends() {}, url: new URL("http://localhost/projects") });

    handleListHeldRuns = (callback) =>
      callback(
        null,
        Buffer.from(
          ListRunsResponse.toBinary({
            runs: [9n, 8n].map((id) => ({
              id,
              projectId: 1n,
              version: 1n,
              annotationsVersion: 0n,
              priority: RunPriority.LOW,
              priorityReason: RunPriorityReason.BOT_SENDER,
              triggerEvent: RunTriggerEvent.PULL_REQUEST,
              refName: "refs/pull/88/head",
              headSha: "1111111111111111111111111111111111111111",
              actor: "renovate[bot]",
              state: RunState.HELD,
              failureCause: 0,
              inputs: {},
            })),
          }),
        ),
      );
    const counted = await visit();
    assert.equal(counted.heldRunsProblem, null);
    assert.deepEqual(
      counted.projects.map((/** @type {{ heldRuns: unknown }} */ project) => project.heldRuns),
      [
        { count: 2, hasMore: false },
        { count: 0, hasMore: false },
      ],
    );

    handleListHeldRuns = (callback) =>
      callback({ code: grpcStatus.UNAVAILABLE, details: "upstream down" });
    const failed = await visit();
    assert.ok(failed.heldRunsProblem);
    assert.equal(failed.runsProblem, null);
    assert.deepEqual(
      failed.projects.map((/** @type {{ heldRuns: unknown }} */ project) => project.heldRuns),
      [null, null],
    );
  });

  it("registers garimpo:projects dependency and matches newest default-branch runs", async () => {
    /** @type {string[]} */
    const registeredDeps = [];
    let requestedLimit = 0;

    handleListRuns = (req, callback) => {
      requestedLimit = req.limit;
      const payload = ListRunsResponse.toBinary({
        runs: [
          {
            id: 205n,
            projectId: 1n,
            version: 1n,
            annotationsVersion: 0n,
            priority: RunPriority.NORMAL,
            priorityReason: RunPriorityReason.DEFAULT,
            triggerEvent: RunTriggerEvent.PULL_REQUEST,
            refName: "refs/pull/88/head",
            headSha: "1111111111111111111111111111111111111111",
            actor: "lorenzolfm",
            state: RunState.SUCCEEDED,
            failureCause: 0,
            createdAt: { seconds: 1_765_880_000n, nanos: 0 },
            inputs: {},
          },
          {
            id: 204n,
            projectId: 1n,
            version: 1n,
            annotationsVersion: 0n,
            priority: RunPriority.NORMAL,
            priorityReason: RunPriorityReason.DEFAULT,
            triggerEvent: RunTriggerEvent.PUSH,
            refName: "refs/heads/main",
            headSha: "deadbeef1234567890abcdef1234567890abcdef",
            actor: "lorenzolfm",
            state: RunState.FAILED,
            failureCause: 0,
            createdAt: { seconds: 1_765_879_000n, nanos: 0 },
            inputs: {},
          },
          {
            id: 199n,
            projectId: 1n,
            version: 1n,
            annotationsVersion: 0n,
            priority: RunPriority.NORMAL,
            priorityReason: RunPriorityReason.DEFAULT,
            triggerEvent: RunTriggerEvent.PUSH,
            refName: "refs/heads/main",
            headSha: "0000000000000000000000000000000000000000",
            actor: "lorenzolfm",
            state: RunState.SUCCEEDED,
            failureCause: 0,
            createdAt: { seconds: 1_765_870_000n, nanos: 0 },
            inputs: {},
          },
          {
            id: 198n,
            projectId: 2n,
            version: 1n,
            annotationsVersion: 0n,
            priority: RunPriority.NORMAL,
            priorityReason: RunPriorityReason.DEFAULT,
            triggerEvent: RunTriggerEvent.PUSH,
            refName: "refs/heads/trunk",
            headSha: "cafebabe1234567890abcdef1234567890abcdef",
            actor: "lorenzolfm",
            state: RunState.SUCCEEDED,
            failureCause: 0,
            createdAt: { seconds: 1_765_869_000n, nanos: 0 },
            inputs: {},
          },
        ],
      });
      callback(null, Buffer.from(payload));
    };

    const data = await loadProjectsPage({
      depends: (dep) => {
        registeredDeps.push(dep);
      },
      url: new URL("http://localhost/projects"),
    });
    await data.undeclaredState;

    assert.deepEqual(registeredDeps, ["garimpo:projects"]);
    assert.equal(requestedLimit, RUNS_FETCH_MAX);
    assert.equal(data.problem, null);
    assert.equal(data.runsProblem, null);
    assert.equal(data.projects.length, 2);
    assert.equal(data.projects[0].configSyncError, "garimpo.toml parse error at line 14");
    assert.equal(data.projects[0].configSyncErrorAt, "2025-12-16T10:05:00.000Z");
    assert.equal(data.projects[1].configSyncError, null);
    assert.equal(data.projects[1].configSyncErrorAt, null);
    assert.deepEqual(data.projects[0].defaultBranchRun, {
      id: "204",
      state: "failed",
      headSha: "deadbeef1234567890abcdef1234567890abcdef",
      createdAt: "2025-12-16T09:56:40.000Z",
    });
    assert.deepEqual(data.projects[1].defaultBranchRun, {
      id: "198",
      state: "succeeded",
      headSha: "cafebabe1234567890abcdef1234567890abcdef",
      createdAt: "2025-12-16T07:10:00.000Z",
    });
  });

  it("degrades gracefully when ListRuns fails while still returning projects", async () => {
    handleListRuns = (_req, callback) => {
      callback({ code: grpcStatus.UNAVAILABLE, details: "runs backend down" });
    };

    const data = await loadProjectsPage({
      depends: () => {},
      url: new URL("http://localhost/projects"),
    });
    await data.undeclaredState;

    assert.equal(data.problem, null);
    assert.ok(data.runsProblem, "expected non-null runsProblem warning");
    assert.equal(data.projects.length, 2);
    assert.equal(data.projects[0].defaultBranchRun, null);
    assert.equal(data.projects[1].defaultBranchRun, null);
  });

  it("degrades to runsProblem when ListRuns violates response invariants", async () => {
    handleListRuns = (_req, callback) => {
      const payload = ListRunsResponse.toBinary({
        runs: [
          {
            id: 0n,
            projectId: 1n,
            version: 1n,
            annotationsVersion: 0n,
            priority: RunPriority.NORMAL,
            priorityReason: RunPriorityReason.DEFAULT,
            triggerEvent: RunTriggerEvent.PUSH,
            refName: "refs/heads/main",
            headSha: "deadbeef1234567890abcdef1234567890abcdef",
            actor: "lorenzolfm",
            state: RunState.FAILED,
            failureCause: 0,
            inputs: {},
          },
        ],
      });
      callback(null, Buffer.from(payload));
    };

    const data = await loadProjectsPage({
      depends: () => {},
      url: new URL("http://localhost/projects"),
    });
    await data.undeclaredState;

    assert.equal(data.problem, null);
    assert.ok(data.runsProblem, "expected runsProblem when ListRuns returns invalid run id");
    assert.equal(data.projects.length, 2);
    assert.equal(data.projects[0].defaultBranchRun, null);
  });
});

describe("projects page default-branch health and GitOps sync UI", () => {
  it("renders default-branch run badge, live refresh, App links, and GitOps checklist", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          runsProblem: "Control plane temporarily unavailable.",
          projects: [
            {
              id: "1",
              slug: "garimpo",
              repository: "lorenzolfm/garimpo",
              githubRepoId: "1001",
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
              lastRunHasX8664LinuxChecks: true,
              defaultBranchRun: {
                id: "204",
                state: "failed",
                headSha: "deadbeef1234567890abcdef1234567890abcdef",
                createdAt: "2026-12-16T10:30:00.000Z",
              },
            },
            {
              id: "2",
              slug: "hohoyou",
              repository: "lorenzolfm/hohoyou",
              githubRepoId: null,
              defaultBranch: "main",
              visibility: "private",
              mode: "gate",
              labels: [],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: true,
              managedInGit: true,
              appInstalled: false,
              appVisible: false,
              lastRunHasX8664LinuxChecks: null,
              defaultBranchRun: null,
            },
          ],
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
              {
                repository: "lorenzolfm/lune",
                githubOwner: "lorenzolfm",
                githubRepo: "lune",
                githubRepoId: "9002",
                installationId: "519203",
                visibility: "public",
                defaultBranch: "main",
                archived: false,
                suggestedSlug: "lune",
                projectsTomlSnippet: '[[projects]]\nslug = "lune"\nrepo = "lorenzolfm/lune"',
              },
            ],
          },
        },
        form: null,
      },
    });

    assert.match(body, /Pause updates/);
    assert.match(body, /Refresh now/);
    assert.match(body, /Could not load default-branch run status:/);
    assert.match(body, />Ready</);
    assert.match(body, /href="\/runs\/204"/);
    assert.match(body, /bg-status-error-bg/);
    assert.match(body, />main: Failed</);
    assert.match(body, /deadbeef1234/);
    assert.match(body, /2026-12-16 10:30:00 UTC/);

    const escapedSettingsUrl = GITHUB_APP_SETTINGS_URL.replace(/\//g, "\\/");
    const settingsMatches = body.match(
      new RegExp(`href="${escapedSettingsUrl}"[^>]*rel="noreferrer"[^>]*target="_blank"`, "g"),
    );
    assert.ok(
      settingsMatches && settingsMatches.length >= 3,
      "expected GitHub App settings link in top alert, per-project error, and GitOps checklist",
    );

    assert.match(body, /GitOps onboarding checklist/);
    assert.match(body, /Argo CD/);
    assert.match(body, /aria-label="Use lorenzolfm\/serialmint in local form"/);
    assert.match(body, /aria-label="Use lorenzolfm\/lune in local form"/);
    const primaryCopyPattern = new RegExp(
      'aria-label="Copy TOML snippet for lorenzolfm/serialmint"' +
        "[^>]*bg-accent[^>]*>(?:<!--.*?-->)*Copy TOML",
    );
    assert.match(body, primaryCopyPattern);
    assert.match(body, /local development \/ non-GitOps only/);
    assert.match(body, /bypass[\s\S]*projects\.toml/);
    assert.match(body, /id="starter-ci-config"/);
    assert.match(body, /Starter ci\.toml snippet/);
    assert.match(body, /garimpo-worker init --template nix/);
    assert.match(body, /enabled = true/);
    assert.match(body, /aria-label="Copy starter ci\.toml for Nix"/);
    assert.match(body, /aria-label="Copy garimpo-worker init command for Nix"/);
  });

  it("links no_linux_checks to starter ci.toml and defines starter templates", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          runsProblem: null,
          projects: [
            {
              id: "7",
              slug: "starter-app",
              repository: "lorenzolfm/starter-app",
              githubRepoId: "7001",
              defaultBranch: "main",
              visibility: "public",
              mode: "gate",
              labels: [],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: true,
              managedInGit: true,
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: false,
              defaultBranchRun: null,
            },
          ],
          undeclaredState: { kind: "listed", repos: [] },
        },
        form: null,
      },
    });

    assert.match(body, /No Linux checks/);
    assert.match(body, /href="#starter-ci-config"[^>]*>\s*Add a starter ci\.toml/);

    assert.deepEqual(
      STARTER_CI_TEMPLATES.map((t) => t.id),
      ["nix", "rust", "node", "minimal"],
    );
    const rust = starterCiTemplate("rust");
    assert.match(rust.ciToml, /cargo/);
    assert.equal(rust.initCommand, "garimpo-worker init --template rust");

    const node = starterCiTemplate("node");
    assert.equal(node.ciToml.match(/\[\[steps\]\]/g)?.length, 1);
    assert.match(node.ciToml, /command = "npm ci && npm test"/);
  });

  it("renders top-level banner, Config sync failed badge, and single-line row preview", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          runsProblem: null,
          projects: [
            {
              id: "1",
              slug: "garimpo",
              repository: "lorenzolfm/garimpo",
              githubRepoId: "1001",
              defaultBranch: "main",
              visibility: "private",
              mode: "gate",
              labels: ["x86_64-linux"],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: true,
              managedInGit: true,
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: true,
              configSyncError: "garimpo.toml parse error at line 14:\nunknown field `fuzz_timeout`",
              configSyncErrorAt: "2026-12-16T10:30:00.000Z",
              defaultBranchRun: null,
            },
          ],
          undeclaredState: { kind: "listed", repos: [] },
        },
        form: null,
      },
    });

    assert.match(body, /garimpo\.toml sync failed for 1 project/);
    assert.match(body, /CI schedules, fuzzing, and mutation settings may be stale/);
    assert.match(body, /Inspect garimpo/);
    assert.match(body, />Config sync failed</);
    assert.doesNotMatch(body, />Ready</);
    assert.match(body, /garimpo\.toml parse error at line 14: unknown field `fuzz_timeout`/);
    assert.match(body, /href="\/projects\/garimpo"[^>]*>[\s\S]*View details/);
  });

  it("formats run state and trigger labels on the project overview page", () => {
    const { body } = render(projectOverviewPage, {
      props: {
        data: {
          project: { slug: "garimpo" },
          fuzzTargetCount: 0,
          unacknowledgedCrashCount: 0,
          runsProblem: null,
          ciSchedules: [],
          ciSchedulesProblem: null,
          recentRuns: [
            {
              id: "42",
              state: "succeeded",
              refName: "refs/heads/main",
              headSha: "5aa0b207abcdef1234567890abcdef1234567890",
              trigger: "pull_request",
              actor: "lorenzolfm",
              createdAt: "2026-12-16T10:30:00.000Z",
            },
          ],
        },
      },
    });

    assert.match(body, />Succeeded</);
    assert.match(body, /Pull request · lorenzolfm/);
    assert.doesNotMatch(body, /pull_request/);
    assert.match(body, /Scheduled CI/);
    assert.match(body, /No declarative CI schedules synced from/);
  });

  it("renders synced CI schedules and readiness badges on the project overview page", () => {
    const { body } = render(projectOverviewPage, {
      props: {
        data: {
          project: { slug: "elo" },
          fuzzTargetCount: 0,
          unacknowledgedCrashCount: 0,
          runsProblem: null,
          recentRuns: [],
          ciSchedulesProblem: null,
          ciSchedules: [
            {
              publicId: "01950000-0000-7000-8000-000000000901",
              projectPublicId: "01950000-0000-7000-8000-000000000001",
              projectSlug: "elo",
              name: "nightly-check",
              cronExpression: "0 3 * * *",
              refName: "refs/heads/main",
              branch: "main",
              timeZone: "UTC",
              nextRunAt: "2026-12-21T03:00:00.000Z",
              lastFiredAt: null,
              readiness: "project_disabled",
              createdAt: "2026-12-10T00:00:00.000Z",
              updatedAt: "2026-12-10T00:00:00.000Z",
            },
            {
              publicId: "01950000-0000-7000-8000-000000000902",
              projectPublicId: "01950000-0000-7000-8000-000000000001",
              projectSlug: "elo",
              name: "staging-smoke",
              cronExpression: "30 4 * * 1-5",
              refName: "refs/heads/staging",
              branch: "staging",
              timeZone: "UTC",
              nextRunAt: "2026-12-21T04:30:00.000Z",
              lastFiredAt: "2026-12-18T04:30:00.000Z",
              readiness: "missing_branch_head",
              createdAt: "2026-12-10T00:00:00.000Z",
              updatedAt: "2026-12-18T04:30:00.000Z",
            },
          ],
        },
      },
    });

    assert.match(body, /Scheduled CI/);
    assert.match(body, /2 declarative CI/);
    assert.match(body, /nightly-check/);
    assert.match(body, /0 3 \* \* \*/);
    assert.match(body, />Project disabled</);
    assert.match(body, /staging-smoke/);
    assert.match(body, />Missing branch head</);
    assert.match(body, /href="\/runs\?project=elo&amp;trigger=schedule"/);
    assert.match(body, /href="\/schedule\?project=elo&amp;book=0"/);
  });

  it("does not claim that no CI schedules are synced when listing them fails", () => {
    const { body } = render(projectOverviewPage, {
      props: {
        data: {
          project: { slug: "elo" },
          fuzzTargetCount: 0,
          unacknowledgedCrashCount: 0,
          runsProblem: null,
          recentRuns: [],
          ciSchedulesProblem: "Schedule service is temporarily unavailable.",
          ciSchedules: [],
        },
      },
    });

    assert.match(body, /Could not load CI schedules/);
    assert.doesNotMatch(body, /No declarative CI schedules synced/);
  });

  it("renders Bot PRs held badge and held links on /projects and /projects/[slug]", () => {
    const projectsResult = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          projects: [
            {
              id: "1",
              slug: "garimpo",
              repository: "lorenzolfm/garimpo",
              githubRepoId: "100",
              defaultBranch: "main",
              visibility: "public",
              mode: "gate",
              labels: [],
              trustedAuthors: [],
              allowForks: false,
              enabled: true,
              managedInGit: true,
              holdBotPullRequests: true,
              heldRuns: { count: 2, hasMore: false },
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: true,
              configSyncError: null,
              configSyncErrorAt: null,
              defaultBranchRun: null,
              dispatchInputs: [],
            },
          ],
          problem: null,
          runsProblem: null,
          undeclaredState: { kind: "not_configured" },
        },
        form: null,
      },
    });
    assert.match(projectsResult.body, /Bot PRs held/);
    assert.match(
      projectsResult.body,
      /href="\/runs\?project=garimpo&amp;state=held"[^>]*>[\s\S]*?2 held runs/,
    );

    const layoutResult = render(projectLayout, {
      context: new Map([["__request__", { page: { route: { id: "/projects/[slug]" } } }]]),
      props: {
        data: {
          project: {
            id: "1",
            publicId: "01950000-0000-7000-8000-000000000001",
            slug: "garimpo",
            repository: "lorenzolfm/garimpo",
            defaultBranch: "main",
            visibility: "public",
            mode: "gate",
            enabled: true,
            appVisible: true,
            managedInGit: true,
            holdBotPullRequests: true,
            configSyncError: null,
            configSyncErrorAt: null,
            badgeToken: null,
          },
          fuzzTargetCount: 0,
          unacknowledgedCrashCount: 0,
        },
        children: createRawSnippet(() => ({ render: () => "<div>overview</div>" })),
      },
    });
    assert.match(layoutResult.body, /Bot PRs held/);

    const overviewResult = render(projectOverviewPage, {
      props: {
        data: {
          project: { slug: "garimpo", holdBotPullRequests: true },
          fuzzTargetCount: 0,
          unacknowledgedCrashCount: 0,
          heldRuns: { count: 250, hasMore: true },
          heldRunsProblem: null,
          runsProblem: null,
          recentRuns: [],
          ciSchedulesProblem: null,
          ciSchedules: [],
        },
      },
    });
    assert.match(overviewResult.body, /250\+ held bot PR runs are waiting for manual release\./);
    assert.match(
      overviewResult.body,
      new RegExp(
        '<a[^>]*href="/runs\\?project=garimpo&amp;state=held"[^>]*' +
          'class="(?!(?:[^"]*\\s)?min-h-9(?:\\s|"))[^"]*\\brounded-control\\b' +
          '[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-9\\b[^"]*"[^>]*>[\\s\\S]*?Review held runs',
      ),
    );
  });

  it("renders streamlined /projects rows with a single Run… button", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          runsProblem: null,
          projects: [
            {
              id: "1",
              slug: "garimpo",
              repository: "lorenzolfm/garimpo",
              githubRepoId: "1001",
              defaultBranch: "main",
              visibility: "public",
              mode: "shadow",
              labels: ["nix", "ci-server"],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: true,
              managedInGit: true,
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: true,
              defaultBranchRun: null,
              dispatchInputs: [],
            },
            {
              id: "2",
              slug: "elo",
              repository: "lorenzolfm/elo",
              githubRepoId: "1002",
              defaultBranch: "main",
              visibility: "private",
              mode: "gate",
              labels: [],
              trustedAuthors: [],
              allowForks: false,
              enabled: false,
              managedInGit: false,
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: null,
              defaultBranchRun: null,
              dispatchInputs: [],
            },
          ],
          undeclaredState: { kind: "listed", repos: [] },
        },
        form: null,
      },
    });

    assert.doesNotMatch(body, /id="run-branch-1"/);
    assert.doesNotMatch(body, /id="run-sha-1"/);
    assert.doesNotMatch(body, /href="\/projects\/garimpo\/fuzzing"/);
    assert.doesNotMatch(body, /trusted:/);
    assert.doesNotMatch(body, /labels:/);
    assert.doesNotMatch(body, /title="Shadow mode: posts neutral GitHub checks immediately/);
    assert.match(body, /<p[^>]*>[^<]*Shadow mode: posts neutral GitHub checks immediately/);
    assert.match(body, />Shadow</);
    assert.match(body, /aria-label="Run garimpo"/);
    assert.match(body, /<button[^>]*disabled[^>]*aria-label="Run elo"/);
  });

  it("renders /projects/[slug] header Run now button with readiness states", () => {
    const child = createRawSnippet(() => ({ render: () => "<div>child</div>" }));
    const context = new Map([["__request__", { page: { route: { id: "/projects/[slug]" } } }]]);
    const escapedSettingsUrl = GITHUB_APP_SETTINGS_URL.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    const settingsUrlPattern = new RegExp(escapedSettingsUrl);

    const ready = render(projectLayout, {
      context,
      props: {
        data: {
          project: {
            id: "1",
            publicId: "prj_01",
            slug: "garimpo",
            repository: "lorenzolfm/garimpo",
            defaultBranch: "main",
            visibility: "public",
            mode: "gate",
            enabled: true,
            appVisible: true,
            managedInGit: true,
            configSyncError: null,
            configSyncErrorAt: null,
            badgeToken: null,
          },
          fuzzTargetCount: 0,
          unacknowledgedCrashCount: 0,
        },
        children: child,
      },
    });
    assert.match(
      ready.body,
      new RegExp(
        '<button[^>]*aria-haspopup="dialog"[^>]*aria-label="Run now for garimpo"[^>]*' +
          'class="(?!(?:[^"]*\\s)?min-h-9(?:\\s|"))[^"]*\\brounded-control\\b' +
          '[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-9\\b[^"]*"[^>]*>(?:<!--.*?-->|\\s)*Run now',
      ),
    );
    assert.doesNotMatch(ready.body, /<button[^>]*disabled[^>]*aria-label="Run now for garimpo"/);
    assert.doesNotMatch(ready.body, /aria-describedby="project-dispatch-blocked-reason"/);
    assert.doesNotMatch(ready.body, /id="project-dispatch-blocked-reason"/);
    assert.match(ready.body, />Enabled</);
    assert.doesNotMatch(ready.body, />App access needed</);
    assert.doesNotMatch(ready.body, /GitHub App access needed/);
    assert.doesNotMatch(ready.body, settingsUrlPattern);

    const disabledProject = render(projectLayout, {
      context,
      props: {
        data: {
          project: {
            id: "2",
            publicId: "prj_02",
            slug: "paused",
            repository: "lorenzolfm/paused",
            defaultBranch: "main",
            visibility: "private",
            mode: "gate",
            enabled: false,
            appVisible: true,
            managedInGit: true,
            configSyncError: null,
            configSyncErrorAt: null,
            badgeToken: null,
          },
          fuzzTargetCount: 0,
          unacknowledgedCrashCount: 0,
        },
        children: child,
      },
    });
    assert.match(
      disabledProject.body,
      new RegExp(
        '<button[^>]*disabled[^>]*aria-haspopup="dialog"[^>]*aria-label="Run now for paused"' +
          '[^>]*aria-describedby="project-dispatch-blocked-reason"',
      ),
    );
    assert.match(
      disabledProject.body,
      new RegExp(
        '<p[^>]*id="project-dispatch-blocked-reason"[^>]*>' +
          "Manual dispatch is unavailable while this project is disabled\\.</p>",
      ),
    );
    assert.match(disabledProject.body, />Disabled</);
    assert.doesNotMatch(disabledProject.body, />App access needed</);
    assert.doesNotMatch(disabledProject.body, /GitHub App access needed/);
    assert.doesNotMatch(disabledProject.body, settingsUrlPattern);

    const disabledInvisible = render(projectLayout, {
      context,
      props: {
        data: {
          project: {
            id: "4",
            publicId: "prj_04",
            slug: "paused-invisible",
            repository: "lorenzolfm/paused-invisible",
            defaultBranch: "main",
            visibility: "private",
            mode: "gate",
            enabled: false,
            appVisible: false,
            managedInGit: true,
            configSyncError: null,
            configSyncErrorAt: null,
            badgeToken: null,
          },
          fuzzTargetCount: 0,
          unacknowledgedCrashCount: 0,
        },
        children: child,
      },
    });
    assert.match(
      disabledInvisible.body,
      new RegExp(
        '<button[^>]*disabled[^>]*aria-haspopup="dialog"[^>]*' +
          'aria-label="Run now for paused-invisible"[^>]*' +
          'aria-describedby="project-dispatch-blocked-reason"',
      ),
    );
    assert.match(
      disabledInvisible.body,
      new RegExp(
        '<p[^>]*id="project-dispatch-blocked-reason"[^>]*>' +
          "Manual dispatch is unavailable while this project is disabled\\.</p>",
      ),
    );
    assert.match(disabledInvisible.body, />Disabled</);
    assert.doesNotMatch(disabledInvisible.body, />App access needed</);
    assert.doesNotMatch(disabledInvisible.body, /GitHub App access needed/);
    assert.doesNotMatch(disabledInvisible.body, settingsUrlPattern);

    const invisibleProject = render(projectLayout, {
      context,
      props: {
        data: {
          project: {
            id: "3",
            publicId: "prj_03",
            slug: "invisible",
            repository: "lorenzolfm/invisible",
            defaultBranch: "main",
            visibility: "private",
            mode: "gate",
            enabled: true,
            appVisible: false,
            managedInGit: true,
            configSyncError: "garimpo.toml parse error",
            configSyncErrorAt: "2026-12-20T00:00:00.000Z",
            badgeToken: null,
          },
          fuzzTargetCount: 0,
          unacknowledgedCrashCount: 0,
        },
        children: child,
      },
    });
    assert.match(
      invisibleProject.body,
      new RegExp(
        '<button[^>]*disabled[^>]*aria-haspopup="dialog"[^>]*aria-label="Run now for invisible"' +
          '[^>]*aria-describedby="project-dispatch-blocked-reason"',
      ),
    );
    assert.match(
      invisibleProject.body,
      new RegExp(
        '<p[^>]*id="project-dispatch-blocked-reason"[^>]*>' +
          "Manual dispatch requires GitHub App access for this repository\\.</p>",
      ),
    );
    assert.match(invisibleProject.body, />App access needed</);
    assert.doesNotMatch(invisibleProject.body, />Enabled</);
    assert.match(invisibleProject.body, /GitHub App access needed/);
    assert.match(invisibleProject.body, /lorenzolfm\/invisible/);
    assert.match(
      invisibleProject.body,
      new RegExp(
        `<a[^>]*href="${escapedSettingsUrl}"` +
          `[^>]*rel="noreferrer"[^>]*target="_blank"[^>]*` +
          `class="(?!(?:[^"]*\\s)?min-h-9(?:\\s|"))[^"]*\\brounded-control\\b` +
          `[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-9\\b[^"]*"[^>]*>` +
          `(?:<!--.*?-->|\\s)*Open GitHub App settings` +
          `<span class="sr-only"> \\(opens in new tab\\)<\\/span>`,
      ),
    );
    assert.match(invisibleProject.body, /garimpo\.toml sync failed/);
  });

  it("aligns overview Fuzzing variant and Scheduled CI Button links", () => {
    const healthy = render(projectOverviewPage, {
      props: {
        data: {
          project: { slug: "garimpo" },
          fuzzTargetCount: 2,
          unacknowledgedCrashCount: 0,
          runsProblem: null,
          recentRuns: [],
          ciSchedules: [],
          ciSchedulesProblem: null,
        },
      },
    });
    assert.match(
      healthy.body,
      new RegExp(
        '<a[^>]*href="/projects/garimpo/fuzzing"[^>]*' +
          'class="(?!(?:[^"]*\\s)?min-h-9(?:\\s|"))[^"]*\\brounded-control\\b' +
          '[^"]*\\bbg-surface-subtle\\b[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-9\\b[^"]*"[^>]*>' +
          "(?:<!--.*?-->|\\s)*Open Fuzzing tab(?:<!--.*?-->|\\s)*</a>",
      ),
    );
    assert.doesNotMatch(healthy.body, /bg-status-warning-bg/);

    for (const [href, label] of [
      ["/runs?project=garimpo&amp;trigger=schedule", "Scheduled runs"],
      ["/schedule?project=garimpo&amp;book=0", "View schedule"],
    ]) {
      const escapedHref = href.replaceAll("/", "\\/").replaceAll("?", "\\?");
      assert.match(
        healthy.body,
        new RegExp(
          `<a[^>]*href="${escapedHref}"[^>]*` +
            `class="(?!(?:[^"]*\\s)?min-h-9(?:\\s|"))[^"]*\\brounded-control\\b` +
            `[^"]*\\bbg-surface-subtle\\b[^"]*\\bpx-3\\.5\\b[^"]*\\bpy-1\\.5\\b` +
            `[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-9\\b[^"]*"[^>]*>` +
            `(?:<!--.*?-->|\\s)*${label}(?:<!--.*?-->|\\s)*<\\/a>`,
        ),
      );
    }

    const withCrashes = render(projectOverviewPage, {
      props: {
        data: {
          project: { slug: "garimpo" },
          fuzzTargetCount: 2,
          unacknowledgedCrashCount: 3,
          runsProblem: null,
          recentRuns: [],
          ciSchedules: [],
          ciSchedulesProblem: null,
        },
      },
    });
    assert.match(
      withCrashes.body,
      new RegExp(
        '<a[^>]*href="/projects/garimpo/fuzzing"[^>]*' +
          'class="(?!(?:[^"]*\\s)?min-h-9(?:\\s|"))[^"]*\\brounded-control\\b' +
          '[^"]*\\bbg-surface-subtle\\b[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-9\\b[^"]*"[^>]*>' +
          "(?:<!--.*?-->|\\s)*Open Fuzzing tab(?:<!--.*?-->|\\s)*</a>",
      ),
    );
    assert.match(
      withCrashes.body,
      new RegExp(
        '<a[^>]*href="/projects/garimpo/fuzzing"[^>]*' +
          'class="(?!(?:[^"]*\\s)?min-h-9(?:\\s|"))[^"]*\\brounded-control\\b' +
          '[^"]*\\bbg-status-warning-bg\\b[^"]*\\bmin-h-11\\b[^"]*\\bsm:min-h-9\\b[^"]*"[^>]*>' +
          "(?:<!--.*?-->|\\s)*Open Fuzzing tab(?:<!--.*?-->|\\s)*</a>",
      ),
    );

    const withBadge = render(projectOverviewPage, {
      props: {
        data: {
          project: { slug: "garimpo", defaultBranch: "main", visibility: "public" },
          fuzzTargetCount: 0,
          unacknowledgedCrashCount: 0,
          runsProblem: null,
          recentRuns: [],
          ciSchedules: [],
          ciSchedulesProblem: null,
          badge: {
            src: "https://garimpo-hooks.lorenzo.sh/badges/garimpo.svg",
            markdown:
              "[![Garimpo CI](https://garimpo-hooks.lorenzo.sh/badges/garimpo.svg)]" +
              "(https://garimpo.lorenzo.sh)",
          },
        },
      },
    });
    assert.match(
      withBadge.body,
      new RegExp(
        '<pre[^>]*tabindex="0"[^>]*role="region"[^>]*' +
          'aria-label="Status badge Markdown snippet"[^>]*overflow-x-auto',
      ),
    );
  });
});

describe("project detail layout server loader", () => {
  it("reports appVisible without waiting for the dispatch inputs in ci.toml", async () => {
    const controlProto = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts");
    const runsProto = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/runs.ts");
    const typesProto = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");
    const { GetDispatchInputsResponse } = controlProto;
    const { GetProjectFuzzSummaryResponse } = runsProto;
    const { ProjectMode, ProjectVisibility } = typesProto;

    let dispatchInputsCalls = 0;
    let projectVisible = true;
    const grpcServer = new Server();
    grpcServer.addService(
      {
        getProjectFuzzSummary: {
          path: "/garimpo.v1.RunsService/GetProjectFuzzSummary",
          requestStream: false,
          responseStream: false,
          requestSerialize: (/** @type {Buffer} */ value) => value,
          requestDeserialize: (/** @type {Buffer} */ bytes) => bytes,
          responseSerialize: (/** @type {Buffer} */ value) => value,
          responseDeserialize: (/** @type {Buffer} */ bytes) => bytes,
        },
        getDispatchInputs: {
          path: "/garimpo.v1.ControlService/GetDispatchInputs",
          requestStream: false,
          responseStream: false,
          requestSerialize: (/** @type {Buffer} */ value) => value,
          requestDeserialize: (/** @type {Buffer} */ bytes) => bytes,
          responseSerialize: (/** @type {Buffer} */ value) => value,
          responseDeserialize: (/** @type {Buffer} */ bytes) => bytes,
        },
      },
      {
        getProjectFuzzSummary: (
          /** @type {import("@grpc/grpc-js").ServerUnaryCall<Buffer, Buffer>} */ _call,
          /** @type {import("@grpc/grpc-js").sendUnaryData<Buffer>} */ callback,
        ) => {
          const payload = GetProjectFuzzSummaryResponse.toBinary({
            project: {
              id: 7n,
              publicId: "prj_07",
              slug: "garimpo",
              githubOwner: "lorenzolfm",
              githubRepo: "garimpo",
              githubRepoId: projectVisible ? 1007n : undefined,
              installationId: projectVisible ? 42n : undefined,
              defaultBranch: "main",
              visibility: ProjectVisibility.PUBLIC,
              trustedAuthorsOnly: true,
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              defaultLabels: [],
              enabled: true,
              managedInGit: true,
              mode: ProjectMode.GATE,
            },
            fuzzTargetCount: 1,
            unacknowledgedCrashGroupCount: 0,
          });
          callback(null, Buffer.from(payload));
        },
        getDispatchInputs: (
          /** @type {import("@grpc/grpc-js").ServerUnaryCall<Buffer, Buffer>} */ _call,
          /** @type {import("@grpc/grpc-js").sendUnaryData<Buffer>} */ callback,
        ) => {
          dispatchInputsCalls += 1;
          const payload = GetDispatchInputsResponse.toBinary({ inputs: [] });
          callback(null, Buffer.from(payload));
        },
      },
    );

    const port = await new Promise((resolve, reject) =>
      grpcServer.bindAsync("127.0.0.1:0", ServerCredentials.createInsecure(), (error, bound) =>
        error ? reject(error) : resolve(bound),
      ),
    );
    const previousGrpcUrl = process.env.GARIMPO_GRPC_URL;
    process.env.GARIMPO_GRPC_URL = `127.0.0.1:${port}`;
    const layoutVite = await createTestViteServer({ appType: "custom" });
    try {
      const { load } = await layoutVite.ssrLoadModule(
        "/src/routes/projects/[slug]/+layout.server.ts",
      );
      const { controlSession } = await layoutVite.ssrLoadModule("/src/lib/server/grpc.ts");
      const visit = () => controlSession.run("test-session", load, { params: { slug: "garimpo" } });
      const loaded = await visit();
      assert.equal(loaded.project.appVisible, true);

      projectVisible = false;
      const invisible = await visit();
      assert.equal(invisible.project.appVisible, false);
      assert.equal(dispatchInputsCalls, 0);
    } finally {
      if (previousGrpcUrl === undefined) {
        delete process.env.GARIMPO_GRPC_URL;
      } else {
        process.env.GARIMPO_GRPC_URL = previousGrpcUrl;
      }
      await layoutVite.close();
      grpcServer.forceShutdown();
    }
  });
});
