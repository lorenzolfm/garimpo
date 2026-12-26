import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/runs").parseRunsShow} */
let parseRunsShow;
/** @type {typeof import("../src/lib/runs").runsPaging} */
let runsPaging;
/** @type {number} */
let RUNS_SHOW_MAX;
/** @type {number} */
let RUNS_SHOW_STEP;
/** @type {typeof import("../src/lib/server/ci").collectRunsPages} */
let collectRunsPages;
/** @type {number} */
let RUNS_FETCH_MAX;
/** @type {number} */
let RUNS_LOAD_TIMEOUT_MS;
/** @type {import("svelte").Component<any>} */
let runsPage;

/**
 * @param {bigint} id
 * @returns {import("../src/lib/proto/garimpo/v1/types").Run}
 */
function protoRun(id) {
  return {
    id,
    projectId: 1n,
    triggerEvent: 1,
    priority: 1,
    priorityReason: 1,
    refName: "refs/heads/main",
    headSha: "a".repeat(40),
    actor: "lorenzolfm",
    state: 3,
    failureCause: 0,
    version: 1n,
    annotationsVersion: 0n,
    inputs: {},
  };
}

/**
 * @param {string} id
 * @returns {import("../src/lib/runs").RunView}
 */
function sampleRunView(id) {
  return {
    id,
    projectId: "1",
    trigger: "push",
    priority: "high",
    priorityReason: "push",
    refName: "refs/heads/main",
    headSha: "a".repeat(40),
    actor: "lorenzolfm",
    state: "succeeded",
    cancelReason: null,
    supersededByRunId: null,
    createdAt: "2026-12-14T12:00:00.000Z",
    startedAt: "2026-12-14T12:00:01.000Z",
    finishedAt: "2026-12-14T12:00:10.000Z",
  };
}

/**
 * @template T
 * @param {T} response
 */
function respond(response) {
  /**
   * @param {unknown} _request
   * @param {unknown} _metadata
   * @param {unknown} _options
   * @param {import("@grpc/grpc-js").requestCallback<T>} reply
   */
  return function (_request, _metadata, _options, reply) {
    reply(null, response);
  };
}

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ parseRunsShow, runsPaging, RUNS_SHOW_MAX, RUNS_SHOW_STEP } =
    await vite.ssrLoadModule("/src/lib/runs.ts"));
  ({ collectRunsPages, RUNS_FETCH_MAX, RUNS_LOAD_TIMEOUT_MS } =
    await vite.ssrLoadModule("/src/lib/server/ci.ts"));
  runsPage = (await vite.ssrLoadModule("/src/routes/runs/+page.svelte")).default;
});

after(async () => {
  await vite.close();
});

describe("parseRunsShow and runsPaging", () => {
  it("parses positive counts, clamps large numbers consistently, and rejects invalid input", () => {
    assert.equal(parseRunsShow(null), RUNS_SHOW_STEP);
    assert.equal(parseRunsShow(""), RUNS_SHOW_STEP);
    assert.equal(parseRunsShow("0"), RUNS_SHOW_STEP);
    assert.equal(parseRunsShow("-1"), RUNS_SHOW_STEP);
    assert.equal(parseRunsShow("0100"), RUNS_SHOW_STEP);
    assert.equal(parseRunsShow("abc"), RUNS_SHOW_STEP);
    assert.equal(parseRunsShow("1".repeat(19)), RUNS_SHOW_STEP);
    assert.equal(parseRunsShow("1"), 1);
    assert.equal(parseRunsShow("250"), 250);
    assert.equal(parseRunsShow(String(RUNS_SHOW_MAX)), RUNS_SHOW_MAX);
    assert.equal(parseRunsShow("999999"), RUNS_SHOW_MAX);
    assert.equal(parseRunsShow("1000000"), RUNS_SHOW_MAX);
  });

  it("distinguishes complete, more, and capped paging states", () => {
    assert.deepEqual(runsPaging(100, false), { state: "complete" });
    assert.deepEqual(runsPaging(RUNS_SHOW_MAX, false), { state: "complete" });
    assert.deepEqual(runsPaging(100, true), { state: "more", nextShow: 100 + RUNS_SHOW_STEP });
    assert.deepEqual(runsPaging(RUNS_SHOW_MAX - 10, true), {
      state: "more",
      nextShow: RUNS_SHOW_MAX,
    });
    assert.deepEqual(runsPaging(RUNS_SHOW_MAX, true), { state: "capped" });
  });
});

describe("runView", () => {
  it("keeps known priorities and omits unspecified or unfamiliar values", async () => {
    const { runView } = await vite.ssrLoadModule("/src/lib/server/ci.ts");
    const priorities = [1, 2, 3, 0, 99];
    assert.deepEqual(
      priorities.map((priority) => runView({ ...protoRun(1n), priority }).priority),
      ["high", "normal", "low", null, null],
    );
  });

  it("names every priority reason and omits unspecified or unfamiliar values", async () => {
    const { runView } = await vite.ssrLoadModule("/src/lib/server/ci.ts");
    const reasons = [1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 99];
    assert.deepEqual(
      reasons.map((priorityReason) => runView({ ...protoRun(1n), priorityReason }).priorityReason),
      [
        "push",
        "project_setting",
        "human_sender",
        "earlier_human_push",
        "bot_sender",
        "started_by_person",
        "sender_type_unavailable",
        "bot_actor",
        "default",
        null,
        null,
      ],
    );
  });
});

describe("collectRunsPages", () => {
  it("fetches pages until show is satisfied and preserves strict descending order", async () => {
    const show = RUNS_FETCH_MAX + 50;
    /** @type {Array<{ request: { limit: number; beforeId?: bigint }; timeoutMs: number }>} */
    const calls = [];
    const result = await collectRunsPages(show, async (request, timeoutMs) => {
      calls.push({ request, timeoutMs });
      if (calls.length === 1) {
        const runs = Array.from({ length: RUNS_FETCH_MAX }, (_, idx) =>
          protoRun(BigInt(400 - idx)),
        );
        return { runs, nextBeforeId: runs[runs.length - 1].id };
      }
      const runs = Array.from({ length: 50 }, (_, idx) =>
        protoRun(BigInt(400 - RUNS_FETCH_MAX - idx)),
      );
      return { runs, nextBeforeId: runs[runs.length - 1].id };
    });

    assert.equal(calls.length, 2);
    assert.deepEqual(calls[0].request, { limit: RUNS_FETCH_MAX, beforeId: undefined });
    assert.deepEqual(calls[1].request, {
      limit: 50,
      beforeId: BigInt(400 - RUNS_FETCH_MAX + 1),
    });
    assert.equal(result.runs.length, show);
    assert.equal(result.hasOlder, true);
  });

  it("rejects non-descending ids, short pages with cursors, and mismatched cursors", async () => {
    await assert.rejects(
      () =>
        collectRunsPages(10, async () => ({
          runs: [protoRun(5n), protoRun(5n)],
          nextBeforeId: undefined,
        })),
      /strictly descending/,
    );
    await assert.rejects(
      () =>
        collectRunsPages(10, async () => ({
          runs: [protoRun(5n)],
          nextBeforeId: 5n,
        })),
      /short page/,
    );
    await assert.rejects(
      () =>
        collectRunsPages(2, async () => ({
          runs: [protoRun(5n), protoRun(4n)],
          nextBeforeId: 5n,
        })),
      /last run id/,
    );
  });

  it("stops when the total paging deadline expires", async () => {
    let clock = 1_000;
    await assert.rejects(
      () =>
        collectRunsPages(
          RUNS_FETCH_MAX + 1,
          async () => {
            clock += RUNS_LOAD_TIMEOUT_MS;
            const runs = Array.from({ length: RUNS_FETCH_MAX }, (_, idx) =>
              protoRun(BigInt(500 - idx)),
            );
            return { runs, nextBeforeId: runs[runs.length - 1].id };
          },
          () => clock,
        ),
      /timed out/,
    );
  });
});

describe("runs page rendering", () => {
  it("renders Load older runs when paging state is more", () => {
    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          runs: [sampleRunView("2"), sampleRunView("1")],
          projectSummaries: { 1: { slug: "garimpo", mode: "gate" } },
          projects: [],
          filters: { projectId: null, state: null },
          show: 100,
          paging: { state: "more", nextShow: 200 },
          problem: null,
        },
      },
    });
    assert.match(body, /Load older runs/);
    assert.doesNotMatch(body, /that's all/);
  });

  it("renders display limit reached instead of claiming all runs when capped", () => {
    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          runs: [sampleRunView("2"), sampleRunView("1")],
          projectSummaries: { 1: { slug: "garimpo", mode: "gate" } },
          projects: [],
          filters: { projectId: null, state: null },
          show: RUNS_SHOW_MAX,
          paging: { state: "capped" },
          problem: null,
        },
      },
    });
    assert.match(body, /display limit reached/);
    assert.doesNotMatch(body, /that's all/);
    assert.doesNotMatch(body, /Load older runs/);
  });

  it("pluralizes the completion footer for singular and plural run counts", () => {
    const single = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          runs: [sampleRunView("1")],
          projectSummaries: { 1: { slug: "garimpo", mode: "gate" } },
          projects: [],
          filters: { projectId: null, state: null },
          show: 100,
          paging: { state: "complete" },
          problem: null,
        },
      },
    });
    assert.match(single.body, /1 run: that's all\./);

    const multiple = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          runs: [sampleRunView("2"), sampleRunView("1")],
          projectSummaries: { 1: { slug: "garimpo", mode: "gate" } },
          projects: [],
          filters: { projectId: null, state: null },
          show: 100,
          paging: { state: "complete" },
          problem: null,
        },
      },
    });
    assert.match(multiple.body, /2 runs: that's all of them\./);
  });
});

describe("project drill-down", () => {
  it("resolves slugs without widening an unknown filter or reinterpreting IDs", async (t) => {
    const { load } = await vite.ssrLoadModule("/src/routes/runs/+page.server.ts");
    const { control } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { Project } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");
    const projects = [
      Project.create({ id: 1n, slug: "42" }),
      Project.create({ id: 42n, slug: "garimpo" }),
    ];
    const client = control();
    t.mock.method(client, "listProjects", respond({ projects }));
    const rpc = t.mock.method(client, "listRuns", respond({ runs: [] }));
    const locals = {
      session: {
        status: "authenticated",
        token: "test-session-token",
        publicId: "01955555-5555-7555-8555-555555555555",
        totpEnabled: false,
      },
    };
    /** @param {string} project */
    const visit = (project) =>
      load({
        depends() {},
        locals,
        url: new URL(`http://localhost/runs?project=${project}&state=failed`),
      });
    const unknown = await visit("missing");
    assert.equal(unknown.unknownProjectSlug, "missing");
    assert.equal(rpc.mock.callCount(), 0);
    const { body } = render(runsPage, { props: { data: unknown } });
    assert.match(body, /missing \(unknown\)/);
    assert.match(body, /Project 'missing' not found/);

    const bySlug = await visit("garimpo");
    assert.deepEqual(bySlug.filters, {
      projectId: "42",
      state: "failed",
      branch: null,
      trigger: null,
      actor: null,
      sha: null,
    });
    assert.equal(rpc.mock.calls[0].arguments[0].projectId, 42n);
    assert.equal(rpc.mock.calls[0].arguments[0].state, 4);
    const byId = await visit("1");
    assert.equal(byId.filters.projectId, "1");
    assert.equal(rpc.mock.calls[1].arguments[0].projectId, 1n);
    assert.match(
      render(runsPage, { props: { data: byId } }).body,
      /href="\/performance\?project=42"/,
    );
  });

  it("forwards all query filters to ListRuns and rejects invalid inputs", async (t) => {
    const { load } = await vite.ssrLoadModule("/src/routes/runs/+page.server.ts");
    const { control } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const { Project, RunState, RunTriggerEvent } = await vite.ssrLoadModule(
      "/src/lib/proto/garimpo/v1/types.ts",
    );
    const projects = [Project.create({ id: 7n, slug: "garimpo" })];
    const client = control();
    t.mock.method(client, "listProjects", respond({ projects }));
    const rpc = t.mock.method(client, "listRuns", respond({ runs: [] }));

    const locals = {
      session: {
        status: "authenticated",
        token: "test-session-token",
        publicId: "01955555-5555-7555-8555-555555555555",
        totpEnabled: false,
      },
    };

    const filtered = await load({
      depends() {},
      locals,
      url: new URL(
        "http://localhost/runs?project=garimpo&state=failed&branch=main" +
          "&trigger=pull_request&actor=alice&sha=DEADBEEF",
      ),
    });
    assert.equal(filtered.problem, null);
    assert.deepEqual(filtered.filters, {
      projectId: "7",
      state: "failed",
      branch: "main",
      trigger: "pull_request",
      actor: "alice",
      sha: "deadbeef",
    });
    assert.equal(rpc.mock.callCount(), 1);
    assert.deepEqual(rpc.mock.calls[0].arguments[0], {
      limit: 100,
      beforeId: undefined,
      projectId: 7n,
      state: RunState.FAILED,
      refName: "main",
      triggerEvent: RunTriggerEvent.PULL_REQUEST,
      actor: "alice",
      headSha: "deadbeef",
    });

    const badSha = await load({
      depends() {},
      locals,
      url: new URL("http://localhost/runs?project=garimpo&sha=not-hex"),
    });
    assert.match(badSha.problem ?? "", /Invalid commit SHA filter/);
    assert.equal(badSha.filters.projectId, "7");
    assert.equal(badSha.unknownProjectSlug, null);
    const unknown = await load({
      depends() {},
      locals,
      url: new URL("http://localhost/runs?project=missing&actor=bad--login"),
    });
    assert.equal(unknown.unknownProjectSlug, "missing");
    assert.match(unknown.problem ?? "", /Invalid actor filter/);
    assert.equal(rpc.mock.callCount(), 1);

    const badState = await load({
      depends() {},
      locals,
      url: new URL("http://localhost/runs?state=bogus"),
    });
    assert.match(badState.problem ?? "", /Invalid state filter/);
    const { body } = render(runsPage, { props: { data: badState } });
    const clear = body.replace(/<!--.*?-->/g, "").match(/<button([^>]*)>Clear filters/);
    assert.ok(clear);
    assert.doesNotMatch(clear[1], /\sdisabled(?:\s|=|$)/);
    assert.equal(rpc.mock.callCount(), 1);

    const badTrigger = await load({
      depends() {},
      locals,
      url: new URL("http://localhost/runs?trigger=bogus"),
    });
    assert.match(badTrigger.problem ?? "", /Invalid trigger filter/);
    assert.equal(rpc.mock.callCount(), 1);
  });

  it("keeps all filters across pages and rejects an unfiltered response", async (t) => {
    const { load } = await vite.ssrLoadModule("/src/routes/runs/+page.server.ts");
    const { control } = await vite.ssrLoadModule("/src/lib/server/grpc.ts");
    const client = control();
    t.mock.method(client, "listProjects", respond({ projects: [] }));
    const runs = Array.from({ length: RUNS_FETCH_MAX }, (_, index) =>
      protoRun(BigInt(RUNS_FETCH_MAX + 1 - index)),
    );
    const rpc = t.mock.method(client, "listRuns", respond({ runs: [protoRun(1n)] }));
    rpc.mock.mockImplementationOnce(respond({ runs, nextBeforeId: 2n }));
    const locals = {
      session: {
        status: "authenticated",
        token: "test-session-token",
        publicId: "01955555-5555-7555-8555-555555555555",
        totpEnabled: false,
      },
    };
    const url = new URL(
      "http://localhost/runs?project=1&state=succeeded&branch=main" +
        `&trigger=push&actor=lorenzolfm&sha=AAAA&show=${RUNS_FETCH_MAX + 1}`,
    );
    const result = await load({ depends() {}, locals, url });
    assert.equal(result.problem, null);
    assert.equal(result.runs.length, RUNS_FETCH_MAX + 1);
    assert.equal(result.runs.at(-1).id, "1");
    assert.equal(result.paging.state, "complete");
    assert.equal(rpc.mock.callCount(), 2);
    assert.deepEqual(rpc.mock.calls[1].arguments[0], {
      ...rpc.mock.calls[0].arguments[0],
      beforeId: 2n,
      limit: 1,
    });

    const log = t.mock.method(console, "error", () => {});
    for (const [field, value] of [
      ["state", "failed"],
      ["branch", "other"],
      ["trigger", "manual"],
      ["actor", "other"],
      ["sha", "bbbb"],
    ]) {
      const mismatch = new URL(url);
      mismatch.searchParams.set(field, value);
      const rejected = await load({ depends() {}, locals, url: mismatch });
      assert.ok(rejected.problem, field);
      assert.deepEqual(rejected.runs, []);
      assert.equal(rejected.paging, null);
    }
    assert.ok(log.mock.callCount() >= 5);
  });
});
