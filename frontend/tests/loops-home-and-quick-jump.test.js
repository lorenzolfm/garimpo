import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { startFakeGarimpo, token } from "./fake-garimpo.js";

/** @type {Awaited<ReturnType<typeof startFakeGarimpo>>} */
let garimpo;
/** @type {typeof import("../src/lib/loops-home")} */
let loopsHome;
/** @type {typeof import("../src/lib/old-addresses")} */
let oldAddresses;
/** @type {typeof import("../src/lib/quick-jump")} */
let quickJump;

const NOW_SECONDS = BigInt(Math.floor(Date.now() / 1000) - 300);

before(async () => {
  garimpo = await startFakeGarimpo();
  const [adminProto, controlProto, loopsProto, sentinelProto] = await Promise.all([
    garimpo.vite.ssrLoadModule("/src/lib/proto/garimpo/admin/v1/admin.ts"),
    garimpo.vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts"),
    garimpo.vite.ssrLoadModule("/src/lib/proto/garimpo/v1/loops.ts"),
    garimpo.vite.ssrLoadModule("/src/lib/proto/garimpo/v1/sentinel.ts"),
  ]);

  loopsHome = /** @type {typeof import("../src/lib/loops-home")} */ (
    await garimpo.vite.ssrLoadModule("/src/lib/loops-home.ts")
  );
  oldAddresses = /** @type {typeof import("../src/lib/old-addresses")} */ (
    await garimpo.vite.ssrLoadModule("/src/lib/old-addresses.ts")
  );
  quickJump = /** @type {typeof import("../src/lib/quick-jump")} */ (
    await garimpo.vite.ssrLoadModule("/src/lib/quick-jump.ts")
  );

  garimpo.register(
    adminProto.AdminService,
    (name) => {
      if (name === "WhoAmI") {
        return {
          publicId: "admin-1",
          mustChangePassword: false,
          totpEnabled: false,
        };
      }
      return {};
    },
    "any",
  );

  garimpo.register(
    controlProto.ControlService,
    (name) => {
      if (name === "ListProjects") {
        return {
          projects: [
            { id: 1n, slug: "garimpo", githubOwner: "lorenzolfm", githubRepo: "garimpo" },
            { id: 2n, slug: "lune", githubOwner: "lorenzolfm", githubRepo: "lune" },
          ],
        };
      }
      if (name === "ListRuns") {
        return {
          runs: [
            {
              id: 412n,
              projectId: 1n,
              refName: "main",
              headSha: "abcdef1234567890",
              actor: "lorenzo",
            },
          ],
        };
      }
      if (name === "GetRun") {
        return {
          run: {
            id: 412n,
            projectId: 1n,
            refName: "main",
            headSha: "abcdef1234567890",
            actor: "lorenzo",
          },
        };
      }
      return {};
    },
    false,
  );

  garimpo.register(
    loopsProto.LoopsService,
    (name) => {
      if (name === "GetInboxSummary") {
        return {
          actNow: 2,
          needsYou: 3,
          inFlight: 1,
          snoozed: 0,
          done: 4,
          isPartial: false,
        };
      }
      if (name === "ListLoops") {
        return {
          loops: [
            {
              id: "builtin:reliability:garimpo",
              projectSlug: "garimpo",
              name: "Reliability",
              kind: loopsProto.LoopKind.RELIABILITY,
              health: loopsProto.LoopHealth.CRITICAL,
              newByDay: [0, 0, 1, 0, 2, 1, 0, 1, 2, 3, 1, 2, 2, 3],
              counts: { needsYou: 2, inFlight: 1, snoozed: 0, done: 4 },
              topItems: [
                {
                  title: "Worker pod OOMKilled on main",
                  sharesCause: false,
                  grade: loopsProto.InboxGrade.CRITICAL,
                  reason: "Critical finding",
                  startedAt: { seconds: NOW_SECONDS, nanos: 0 },
                  problems: 1,
                  members: [
                    {
                      item: { kind: loopsProto.InboxKind.FINDING, id: "aaaaaaaaaaaaaaaa" },
                      title: "Worker pod OOMKilled on main",
                      subject: "garimpo",
                      projectSlug: "garimpo",
                      state: loopsProto.InboxState.SUGGESTED,
                      grade: loopsProto.InboxGrade.CRITICAL,
                      reason: "Critical finding",
                      ruledGrade: loopsProto.InboxGrade.CRITICAL,
                      startedAt: { seconds: NOW_SECONDS, nanos: 0 },
                      changedAt: { seconds: NOW_SECONDS, nanos: 0 },
                      comebacks: 0,
                    },
                  ],
                  recommendedFix: "",
                  note: "",
                  isEvent: false,
                },
              ],
              paused: false,
              lastActivityAt: { seconds: NOW_SECONDS, nanos: 0 },
            },
            {
              id: "builtin:ci-speed:garimpo",
              projectSlug: "garimpo",
              name: "CI speed and tests",
              kind: loopsProto.LoopKind.CI_SPEED,
              health: loopsProto.LoopHealth.ATTENTION,
              newByDay: [0, 0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 1, 0, 1],
              counts: { needsYou: 1, inFlight: 0, snoozed: 0, done: 2 },
              topItems: [
                {
                  title: "cargo test slowed 38%",
                  sharesCause: false,
                  grade: loopsProto.InboxGrade.MEDIUM,
                  reason: "Regression in CI",
                  startedAt: { seconds: NOW_SECONDS, nanos: 0 },
                  problems: 1,
                  members: [
                    {
                      item: { kind: loopsProto.InboxKind.INSIGHT, id: "42" },
                      title: "cargo test slowed 38%",
                      subject: "garimpo",
                      projectSlug: "garimpo",
                      state: loopsProto.InboxState.SUGGESTED,
                      grade: loopsProto.InboxGrade.MEDIUM,
                      reason: "Regression in CI",
                      ruledGrade: loopsProto.InboxGrade.MEDIUM,
                      startedAt: { seconds: NOW_SECONDS, nanos: 0 },
                      changedAt: { seconds: NOW_SECONDS, nanos: 0 },
                      comebacks: 0,
                    },
                  ],
                  recommendedFix: "",
                  note: "",
                  isEvent: false,
                },
              ],
              paused: false,
              lastActivityAt: { seconds: NOW_SECONDS, nanos: 0 },
            },
            {
              id: "01950000-0000-7000-8000-000000000001",
              projectSlug: "lune",
              name: "Trustworthy tests",
              kind: loopsProto.LoopKind.CUSTOM,
              health: loopsProto.LoopHealth.HEALTHY,
              newByDay: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
              counts: { needsYou: 0, inFlight: 0, snoozed: 0, done: 1 },
              topItems: [],
              paused: false,
              loopPublicId: "01950000-0000-7000-8000-000000000001",
            },
          ],
          projectSlugs: ["garimpo", "lune"],
          missing: [],
          isCut: false,
          sentinelPaused: false,
        };
      }
      if (name === "ListInbox") {
        return {
          checks: [],
          needsYou: 2,
          inFlight: 1,
          snoozed: 0,
          done: 3,
          actNow: [
            {
              title: "Worker pod OOMKilled on main",
              sharesCause: false,
              grade: loopsProto.InboxGrade.CRITICAL,
              reason: "Critical finding",
              startedAt: { seconds: NOW_SECONDS, nanos: 0 },
              problems: 1,
              members: [
                {
                  item: { kind: loopsProto.InboxKind.FINDING, id: "aaaaaaaaaaaaaaaa" },
                  title: "Worker pod OOMKilled on main",
                  subject: "garimpo",
                  projectSlug: "garimpo",
                  state: loopsProto.InboxState.SUGGESTED,
                  grade: loopsProto.InboxGrade.CRITICAL,
                  reason: "Critical finding",
                  ruledGrade: loopsProto.InboxGrade.CRITICAL,
                  startedAt: { seconds: NOW_SECONDS, nanos: 0 },
                  changedAt: { seconds: NOW_SECONDS, nanos: 0 },
                  comebacks: 0,
                },
              ],
              recommendedFix: "",
              note: "",
              isEvent: false,
            },
          ],
          actNowTotal: 1,
          stopped: [],
          stoppedTotal: 0,
          groups: [],
          projectSlugs: ["garimpo", "lune"],
          missing: [],
          isCut: false,
          sentinelPaused: false,
        };
      }
      if (name === "ListSourceChecks") {
        return {
          checks: [
            {
              source: loopsProto.InboxCheckSource.SENTINEL,
              checkedAt: { seconds: NOW_SECONDS, nanos: 0 },
            },
            {
              source: loopsProto.InboxCheckSource.INSIGHTS,
              checkedAt: { seconds: NOW_SECONDS, nanos: 0 },
            },
          ],
        };
      }
      return {};
    },
    true,
  );

  garimpo.register(
    sentinelProto.SentinelService,
    (name) => {
      if (name === "GetSentinelStatus") {
        return {
          budget: {
            maxPerHour: 5,
            maxPerDay: 20,
            suggestedLastHour: 1,
            suggestedLastDay: 3,
            criticalLastHour: 1,
            criticalLastDay: 1,
          },
        };
      }
      if (name === "GetLearning") {
        return {
          probes: [],
          changes: [],
        };
      }
      return {};
    },
    false,
  );
});

after(async () => {
  await garimpo.stop();
});

describe("loops-home pure helpers", () => {
  it("parses and builds URL-backed filter and sort queries", () => {
    const query = loopsHome.parseLoopsQuery(
      new URLSearchParams("project=garimpo&health=critical&starred=1&sort=name"),
    );
    assert.deepEqual(query, {
      project: "garimpo",
      health: "critical",
      starred: true,
      sort: "name",
    });
    assert.equal(
      loopsHome.loopsHref(query),
      "/loops?project=garimpo&health=critical&starred=1&sort=name",
    );
    assert.equal(
      loopsHome.loopsHref(query, { project: null, health: null, starred: false, sort: "health" }),
      "/loops",
    );
  });

  it("filters by project, health, and starred and sorts by health, date, and name", () => {
    /** @type {import("../src/lib/loops-home").LoopCardView[]} */
    const cards = [
      {
        id: "builtin:ci-speed:lune",
        projectSlug: "lune",
        name: "CI speed and tests",
        kind: "builtin-ci-speed",
        health: "healthy",
        newByDay: [0, 0],
        counts: { needsYou: 0, inFlight: 0, snoozed: 0, done: 1 },
        topItems: [],
        paused: false,
        lastActivityAt: "2026-12-28T10:00:00.000Z",
        createdAt: null,
        loopPublicId: null,
      },
      {
        id: "builtin:reliability:garimpo",
        projectSlug: "garimpo",
        name: "Reliability",
        kind: "builtin-reliability",
        health: "critical",
        newByDay: [1, 2],
        counts: { needsYou: 2, inFlight: 0, snoozed: 0, done: 0 },
        topItems: [],
        paused: false,
        lastActivityAt: "2026-12-27T10:00:00.000Z",
        createdAt: null,
        loopPublicId: null,
      },
    ];
    const starred = new Set(["builtin:ci-speed:lune"]);

    assert.deepEqual(
      loopsHome
        .filterAndSortLoops(
          cards,
          { project: null, health: null, starred: false, sort: "health" },
          starred,
        )
        .map((c) => c.id),
      ["builtin:reliability:garimpo", "builtin:ci-speed:lune"],
    );
    assert.deepEqual(
      loopsHome
        .filterAndSortLoops(
          cards,
          { project: null, health: null, starred: false, sort: "date" },
          starred,
        )
        .map((c) => c.id),
      ["builtin:ci-speed:lune", "builtin:reliability:garimpo"],
    );
    assert.deepEqual(
      loopsHome
        .filterAndSortLoops(
          cards,
          { project: null, health: null, starred: true, sort: "health" },
          starred,
        )
        .map((c) => c.id),
      ["builtin:ci-speed:lune"],
    );
  });
});

describe("legacy redirects to built-in loops", () => {
  it("maps /sentinel, /insights, and /sentinel/learning to built-in loops while preserving deep links", () => {
    assert.equal(oldAddresses.sentinelAddress(new URLSearchParams()), "/loops/reliability");
    assert.equal(
      oldAddresses.sentinelAddress(new URLSearchParams("project=garimpo&state=open")),
      "/loops/reliability?project=garimpo&tray=in-flight&state=filed",
    );
    assert.equal(oldAddresses.insightsAddress(new URLSearchParams()), "/loops/ci-speed");
    assert.equal(
      oldAddresses.insightsAddress(new URLSearchParams("project=garimpo&stage=tracking")),
      "/loops/ci-speed?project=garimpo&tray=in-flight&state=measuring",
    );
    assert.equal(
      oldAddresses.insightsAddress(new URLSearchParams("focus=42")),
      "/inbox/insight/42",
    );
    assert.equal(oldAddresses.LEARNING_ADDRESS, "/loops/reliability?tab=learning");
  });
});

describe("quick-jump helpers and /api/quick-jump endpoint", () => {
  it("parses numeric IDs and matches multi-token text", () => {
    assert.equal(quickJump.parseNumericQuickJumpQuery("#412"), "412");
    assert.equal(quickJump.parseNumericQuickJumpQuery("412"), "412");
    assert.equal(quickJump.parseNumericQuickJumpQuery("worker"), null);
    assert.equal(
      quickJump.quickJumpMatchesText("oom garimpo", "Worker pod OOMKilled", "garimpo"),
      true,
    );
    assert.equal(
      quickJump.quickJumpMatchesText("oom lune", "Worker pod OOMKilled", "garimpo"),
      false,
    );
  });

  it("returns matching loops, findings, runs, and projects from /api/quick-jump", async () => {
    const res = await fetch(`${garimpo.origin}/api/quick-jump?q=garimpo`, {
      headers: { cookie: `garimpo_session=${token}` },
    });
    assert.equal(res.status, 200);
    const payload = await res.json();
    const categories = new Set(
      payload.items.map((/** @type {{ category: string }} */ item) => item.category),
    );
    assert.equal(categories.has("loop"), true);
    assert.equal(categories.has("finding"), true);
    assert.equal(categories.has("project"), true);

    const runRes = await fetch(`${garimpo.origin}/api/quick-jump?q=412`, {
      headers: { cookie: `garimpo_session=${token}` },
    });
    assert.equal(runRes.status, 200);
    const runPayload = await runRes.json();
    assert.equal(
      runPayload.items.some(
        (/** @type {{ category: string; href: string }} */ item) =>
          item.category === "run" && item.href === "/runs/412",
      ),
      true,
    );
  });
});

describe("/loops and built-in loop SSR routes", () => {
  it("renders /loops home with built-in and custom cards, sparklines, counts, and Start actions", async () => {
    const res = await garimpo.page("/loops");
    assert.equal(res.status, 200);
    assert.match(res.body, /<h1[^>]*>\s*Loops\s*<\/h1>/);
    assert.match(res.body, /Standing checks and agent loops across your projects\./);
    assert.match(res.body, /Reliability/);
    assert.match(res.body, /CI speed and tests/);
    assert.match(res.body, /Trustworthy tests/);
    assert.match(res.body, /Built-in/);
    assert.match(res.body, /Worker pod OOMKilled on main/);
    assert.match(res.body, /\/inbox\/finding\/aaaaaaaaaaaaaaaa#solutions/);
  });

  it("renders /loops/reliability with Items, Sweeps & budgets, and Learning tabs", async () => {
    const itemsRes = await garimpo.page("/loops/reliability?project=garimpo");
    assert.equal(itemsRes.status, 200);
    assert.match(itemsRes.body, /Reliability/);
    assert.match(itemsRes.body, /Worker pod OOMKilled on main/);
    assert.match(itemsRes.body, /Sweeps &amp; budgets/);
    assert.match(itemsRes.body, /Learning/);

    const sweepsRes = await garimpo.page("/loops/reliability?tab=sweeps");
    assert.equal(sweepsRes.status, 200);
    assert.match(sweepsRes.body, /Sentinel sweeps and budgets/);
    assert.match(sweepsRes.body, /1 of 5/);

    const learningRes = await garimpo.page("/loops/reliability?tab=learning");
    assert.equal(learningRes.status, 200);
    assert.match(learningRes.body, /Sentinel suggests changes to itself/);
  });

  it("renders /loops/ci-speed and returns 404 for unknown built-in slugs", async () => {
    const ciRes = await garimpo.page("/loops/ci-speed?project=garimpo");
    assert.equal(ciRes.status, 200);
    assert.match(ciRes.body, /CI speed and tests/);

    const badRes = await garimpo.page("/loops/nonexistent");
    assert.equal(badRes.status, 404);
  });
});
