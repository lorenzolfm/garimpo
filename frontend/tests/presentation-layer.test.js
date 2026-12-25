import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { status as grpcStatus } from "@grpc/grpc-js";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/server/grpc")} */
let grpc;
/** @type {typeof import("../src/lib/server/ci")} */
let ci;
/** @type {typeof import("../src/lib/labels")} */
let labels;
/** @type {typeof import("../src/lib/runs")} */
let runsLib;
/** @type {import("svelte").Component<any>} */
let projectsPage;
/** @type {import("svelte").Component<any>} */
let runsPage;
/** @type {import("svelte").Component<any>} */
let runDetailPage;
/** @type {import("svelte").Component<any>} */
let adminPage;

before(async () => {
  process.env.NODE_ENV = "production";
  delete process.env.GARIMPO_RUN_ACTOR;
  process.env.GARIMPO_GITHUB_TOKEN = "test-token";
  process.env.GARIMPO_GRPC_URL = "127.0.0.1:50051";
  process.env.GARIMPO_ADMIN_GRPC_URL = "127.0.0.1:50052";
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  grpc = /** @type {typeof grpc} */ (await vite.ssrLoadModule("/src/lib/server/grpc.ts"));
  ci = /** @type {typeof ci} */ (await vite.ssrLoadModule("/src/lib/server/ci.ts"));
  labels = /** @type {typeof labels} */ (await vite.ssrLoadModule("/src/lib/labels.ts"));
  runsLib = /** @type {typeof runsLib} */ (await vite.ssrLoadModule("/src/lib/runs.ts"));
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
  runsPage = (await vite.ssrLoadModule("/src/routes/runs/+page.svelte")).default;
  runDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
  adminPage = (await vite.ssrLoadModule("/src/routes/admin/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

describe("unified gRPC error sanitization", () => {
  it("normalizes allowlisted messages and preserves rawMessage for internal checks", () => {
    const raw = "the password is the one the admin was made with: change it first";
    const err = Object.assign(new Error(raw), {
      code: grpcStatus.PERMISSION_DENIED,
      details: raw,
    });
    const info = grpc.describeGrpcError(err);
    assert.equal(info.rawMessage, raw);
    assert.equal(info.message, "The password is the one the admin was made with: change it first.");
    assert.equal(info.isPermissionDenied, true);
  });

  it("hides non-allowlisted gRPC errors and unexpected exceptions with generic copy", () => {
    const internal = Object.assign(new Error("sql: pq: relation secret_tokens does not exist"), {
      code: grpcStatus.INTERNAL,
      details: "sql: pq: relation secret_tokens does not exist",
    });
    assert.equal(ci.grpcProblem(internal), "An unexpected error occurred. Please try again.");

    const unexpected = new TypeError("Cannot read properties of undefined (reading 'foo')");
    assert.equal(ci.grpcProblem(unexpected), "An unexpected error occurred. Please try again.");
  });

  it("rejects malformed details and never substitutes an exception message", () => {
    const code = grpcStatus.INVALID_ARGUMENT;
    const fallback = "An unexpected error occurred. Please try again.";
    assert.equal(ci.grpcProblem({ code, details: { internal: true } }), fallback);
    assert.equal(ci.grpcProblem(Object.assign(new Error("internal"), { code })), fallback);
    assert.equal(ci.grpcProblem({ code, details: "", message: "internal" }), fallback);
  });

  it("uses control-plane phrasing for UNAVAILABLE and DEADLINE_EXCEEDED in grpcProblem", () => {
    const unavailable = Object.assign(new Error("14 UNAVAILABLE: connect ECONNREFUSED"), {
      code: grpcStatus.UNAVAILABLE,
      details: "connect ECONNREFUSED 127.0.0.1:50051",
    });
    assert.equal(
      ci.grpcProblem(unavailable),
      "Control plane is temporarily unavailable. Please try again.",
    );

    const timeout = Object.assign(new Error("4 DEADLINE_EXCEEDED"), {
      code: grpcStatus.DEADLINE_EXCEEDED,
      details: "Deadline exceeded",
    });
    assert.equal(ci.grpcProblem(timeout), "Control plane request timed out. Please try again.");
  });

  it("never exposes GARIMPO_RUN_ACTOR or NODE_ENV when runActor fails in production", () => {
    assert.throws(
      () => ci.runActor(),
      (caught) => {
        const userMessage = ci.grpcProblem(caught);
        assert.doesNotMatch(userMessage, /GARIMPO_RUN_ACTOR|NODE_ENV/);
        assert.match(userMessage, /server configuration/i);
        return true;
      },
    );
  });

  it("omits GARIMPO_GITHUB_TOKEN on GitHub 404 in resolveCommit", async (t) => {
    const request = t.mock.method(
      globalThis,
      "fetch",
      async () => new Response("Not Found", { status: 404 }),
    );
    const { Project } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");
    const project = Project.create({ githubOwner: "owner", githubRepo: "repo" });
    const result = await ci.resolveCommit(project, "release");
    const headers = new Headers(request.mock.calls[0].arguments[1]?.headers);
    assert.equal(headers.get("authorization"), "Bearer test-token");
    assert.equal(result.ok, false);
    if (!result.ok) {
      assert.doesNotMatch(result.problem, /GARIMPO_GITHUB_TOKEN|test-token/);
      assert.match(result.problem, /Could not find branch 'release' on GitHub/);
      assert.match(result.problem, /40-character commit SHA/);
    }
  });

  it("handles interrupted GitHub response bodies with commit recovery guidance", async (t) => {
    const response = new Response("unreadable");
    t.mock.method(response, "text", async () => {
      throw new Error("connection lost");
    });
    t.mock.method(globalThis, "fetch", async () => response);
    const { Project } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");
    const project = Project.create({ githubOwner: "owner", githubRepo: "repo" });
    const result = await ci.resolveCommit(project, "main");
    assert.equal(result.ok, false);
    if (!result.ok) {
      assert.match(result.problem, /40-character commit SHA/);
      assert.doesNotMatch(result.problem, /connection lost/);
    }
  });

  it("keeps public ID lookups anonymous and rejects unsafe IDs", async (t) => {
    const request = t.mock.method(globalThis, "fetch", async () =>
      Response.json({ id: Number.MAX_SAFE_INTEGER + 1 }),
    );
    const result = await ci.resolveGitHubRepoId("owner", "repo");
    assert.equal(result.ok, false);
    const options = request.mock.calls[0].arguments[1];
    assert.equal(options?.redirect, "error");
    assert.equal(new Headers(options?.headers).has("authorization"), false);
  });

  it("resolves public GitHub repository IDs automatically and fails safely on 404", async () => {
    const originalFetch = globalThis.fetch;
    try {
      globalThis.fetch = async () =>
        new Response(JSON.stringify({ id: 849201924 }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      const okResult = await ci.resolveGitHubRepoId("lorenzolfm", "garimpo");
      assert.deepEqual(okResult, { ok: true, repoId: 849201924n });

      globalThis.fetch = async () => new Response("Not Found", { status: 404 });
      const errResult = await ci.resolveGitHubRepoId("lorenzolfm", "private-repo");
      assert.equal(errResult.ok, false);
      if (!errResult.ok) {
        assert.doesNotMatch(errResult.problem, /GARIMPO_GITHUB_TOKEN/);
        assert.match(errResult.problem, /expand Advanced/i);
      }
    } finally {
      globalThis.fetch = originalFetch;
    }
  });
});

describe("project installation selection", () => {
  it("only reuses the installation of the same repository", async (t) => {
    const { actions } = await vite.ssrLoadModule("/src/routes/projects/+page.server.ts");
    const client = grpc.control();
    const project = {
      slug: "example",
      githubOwner: "Owner",
      githubRepo: "Repo",
      githubRepoId: 100n,
      installationId: 42n,
    };
    /** @param {unknown[]} args */
    function list(...args) {
      const reply = args.at(-1);
      assert.ok(typeof reply === "function");
      reply(null, { projects: [project] });
    }
    t.mock.method(client, "listProjects", list);
    /**
     * @param {import("../src/lib/proto/garimpo/v1/control").UpsertProjectRequest} _request
     * @param {unknown[]} args
     */
    function save(_request, ...args) {
      const reply = args.at(-1);
      assert.ok(typeof reply === "function");
      reply(null, { project });
    }
    const write = t.mock.method(client, "upsertProject", save);
    const fields = new URLSearchParams({
      slug: "example",
      owner: "other",
      repo: "repo",
      repoId: "100",
    });
    const submit = () =>
      actions.upsert({
        locals: { session: { token: "test-session", username: "admin", userId: "1" } },
        request: new Request("http://localhost/projects", { method: "POST", body: fields }),
      });
    const transfer = await submit();
    assert.equal(transfer.status, 400);
    assert.equal(transfer.data.advancedNeeded, true);
    fields.set("owner", "owner");
    fields.set("repoId", "101");
    const replaced = await submit();
    assert.equal(replaced.status, 400);
    assert.equal(write.mock.callCount(), 0);
    fields.set("repoId", "100");
    await assert.rejects(submit(), { status: 303, location: "/projects" });
    assert.equal(write.mock.calls[0].arguments[0].installationId, 42n);
    assert.equal(write.mock.calls[0].arguments[0].mode, undefined);
    assert.equal(write.mock.calls[0].arguments[0].defaultBranch, undefined);
    assert.equal(write.mock.calls[0].arguments[0].createOnly, false);
    fields.set("installationId", "55");
    fields.set("createOnly", "on");
    fields.set("mode", "shadow");
    for (const invalid of ["", "a..b", "a//b", ".hidden", "a/b.lock", "bad name", "-a", "a."]) {
      fields.set("defaultBranch", invalid);
      const failure = await submit();
      assert.equal(failure.status, 400);
      assert.equal(failure.data.values.createOnly, true);
      assert.equal(failure.data.values.mode, "shadow");
    }
    assert.equal(write.mock.callCount(), 1);
    fields.set("defaultBranch", "release/v2");
    await assert.rejects(submit(), { status: 303, location: "/projects" });
    const saved = write.mock.calls[1].arguments[0];
    const { ProjectMode } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");
    assert.equal(saved.installationId, 55n);
    assert.equal(saved.mode, ProjectMode.SHADOW);
    assert.equal(saved.defaultBranch, "release/v2");
    assert.equal(saved.createOnly, true);
  });
});

describe("display-label and permission-label catalog", () => {
  it("maps all run, job, trigger, cancel, os, and arch enums to readable labels", () => {
    assert.equal(labels.runStateLabel("pending"), "Pending");
    assert.equal(labels.runStateLabel("succeeded"), "Succeeded");
    assert.equal(labels.jobStateLabel("timed_out"), "Timed out");
    assert.equal(labels.jobStateLabel("worker_lost"), "Worker lost");
    assert.equal(labels.jobStateLabel("preempted"), "Preempted");
    assert.equal(labels.jobStateLabel("skipped"), "Skipped");
    assert.equal(labels.runTriggerLabel("pull_request"), "Pull request");
    assert.equal(labels.runCancelReasonLabel("user_requested"), "User requested");
    assert.equal(labels.workerOsLabel("darwin"), "macOS");
    assert.equal(labels.workerArchLabel("x86_64"), "x86-64");
    assert.equal(labels.workerArchLabel("aarch64"), "ARM64");
  });

  it("falls back safely for unknown(N) and future enum values", () => {
    assert.equal(labels.jobStateLabel("unknown(99)"), "Unknown");
    assert.equal(labels.jobStateLabel("unknown(-1)"), "Unknown");
    assert.equal(labels.runStateLabel("constructor"), "Constructor");
    assert.equal(labels.permissionLabel("constructor"), "Constructor");
    assert.equal(labels.runStateLabel("awaiting_approval"), "Awaiting approval");
    assert.equal(labels.workerOsLabel("unknown(7)"), "Unknown");
  });

  it("maps known admin RPC methods and formats unmapped method paths safely", () => {
    assert.equal(
      labels.permissionLabel("/garimpo.admin.v1.AdminService/SetCronEnabled"),
      "Toggle background crons",
    );
    assert.equal(
      labels.permissionLabel("/garimpo.admin.v1.AdminService/ListCrons"),
      "View background crons",
    );
    assert.equal(
      labels.permissionLabel("/garimpo.admin.v1.AdminService/ListPermissions"),
      "View admin permissions",
    );
    assert.equal(
      labels.permissionLabel("/garimpo.admin.v1.AdminService/RotateSigningKey"),
      "Rotate signing key",
    );
    assert.equal(labels.permissionLabel(""), "Unknown permission");
  });

  it("keeps machine-readable enum keys working for stateTone and isTerminalRun", () => {
    assert.equal(runsLib.isTerminalRun("succeeded"), true);
    assert.equal(runsLib.isTerminalRun("running"), false);
    assert.equal(runsLib.stateTone("timed_out"), "error");
    assert.equal(runsLib.stateTone("worker_lost"), "error");
    assert.equal(runsLib.stateTone("succeeded"), "ok");
  });
});

describe("SSR rendering of unified labels and alerts", () => {
  it("renders /projects without gh api CLI commands and shows inline AlertBanner", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          undeclaredState: { kind: "listed", repos: [] },
          projects: [
            {
              id: "2",
              slug: "garimpo-docs",
              repository: "lorenzolfm/garimpo-docs",
              githubRepoId: "1002",
              defaultBranch: "main",
              visibility: "private",
              mode: "gate",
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
        form: {
          action: "run",
          projectId: "2",
          values: null,
          advancedNeeded: false,
          problem:
            "Could not find branch 'release' on GitHub. " +
            "If this repository is private, paste a 40-character commit SHA to run manually.",
        },
      },
    });
    assert.doesNotMatch(body, /gh api/);
    assert.doesNotMatch(body, /GARIMPO_/);
    assert.match(body, /Advanced: enter repository and installation IDs manually/);
    assert.match(body, /role="alert"/);
    assert.match(body, /Could not find branch/);
  });

  it("renders readable labels on /runs and /runs/[id] with zero snake_case identifiers", () => {
    const run = {
      id: "42",
      projectId: "1",
      trigger: "pull_request",
      refName: "refs/heads/main",
      headSha: "0123456789abcdef0123456789abcdef01234567",
      actor: "lorenzolfm",
      state: "cancelled",
      priority: "normal",
      priorityReason: "human_sender",
      cancelReason: "user_requested",
      createdAt: "2026-12-13T15:00:00.000Z",
      startedAt: "2026-12-13T15:00:05.000Z",
      finishedAt: "2026-12-13T15:01:05.000Z",
    };

    const runsBody = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          runs: [run],
          projectSummaries: { 1: { slug: "garimpo", mode: "gate" } },
          projects: [{ id: "1", slug: "garimpo" }],
          filters: { projectId: null, state: null },
          show: 100,
          paging: { state: "complete" },
          problem: null,
        },
      },
    }).body;
    assert.match(runsBody, /Cancelled/);
    assert.match(runsBody, /Pull request/);
    assert.doesNotMatch(runsBody, /pull_request/);

    const detailBody = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #42",
          run,
          jobs: [
            {
              id: "101",
              name: "flake-check",
              kind: "step",
              state: "timed_out",
              attempt: 1,
              maxAttempts: 1,
              workerId: "7",
              exitCode: 124,
              summary: null,
              leaseExpiresAt: null,
              startedAt: "2026-12-13T15:00:05.000Z",
              finishedAt: "2026-12-13T15:01:05.000Z",
            },
            {
              id: "102",
              name: "fuzz-smoke",
              kind: "fuzz",
              state: "worker_lost",
              attempt: 1,
              maxAttempts: 1,
              workerId: "8",
              exitCode: null,
              summary: null,
              leaseExpiresAt: null,
              startedAt: "2026-12-13T15:00:05.000Z",
              finishedAt: "2026-12-13T15:01:05.000Z",
            },
          ],
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo" },
          workerNames: { 7: "homelab-nix-01", 8: "homelab-nix-02" },
        },
        form: null,
      },
    }).body;
    assert.match(detailBody, /Timed out/);
    assert.match(detailBody, /Worker lost/);
    assert.match(detailBody, /Pull request/);
    assert.match(detailBody, /User requested/);
    assert.doesNotMatch(detailBody, /timed_out|worker_lost|pull_request|user_requested/);
  });

  it("renders readable capability names on /admin with zero raw protobuf paths", () => {
    const { body } = render(adminPage, {
      props: {
        data: {
          publicId: "admin-1",
          passkeys: { status: "ok", items: [], truncated: false },
          crons: {
            status: "forbidden",
            requiredPermission: "/garimpo.admin.v1.AdminService/ListCrons",
            message: "Permission denied.",
          },
          permissions: {
            status: "ok",
            truncated: false,
            items: [
              {
                method: "/garimpo.admin.v1.AdminService/SetCronEnabled",
                grantedAt: "2026-12-13T15:00:00.000Z",
                granter: { kind: "at_creation" },
                status: { kind: "active" },
              },
              {
                method: "/garimpo.admin.v1.AdminService/ListPermissions",
                grantedAt: "2026-12-13T15:00:00.000Z",
                granter: { kind: "at_creation" },
                status: { kind: "active" },
              },
            ],
          },
        },
        form: {
          cronError: "Permission denied.",
          cronKey: "cleanup",
          cronPermissionDenied: true,
          requiredPermission: "/garimpo.admin.v1.AdminService/SetCronEnabled",
        },
      },
    });
    assert.match(body, /Toggle background crons/);
    assert.match(body, /View background crons/);
    assert.match(body, /View admin permissions/);
    assert.doesNotMatch(body, /\/garimpo\.admin\.v1\.AdminService\//);
  });
});
