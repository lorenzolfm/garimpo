import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { status as grpcStatus } from "@grpc/grpc-js";
import { createServer } from "vite";

const NOW_ISO = "2026-12-17T08:00:00.000Z";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("../src/lib/morning-briefing")} */
let briefing;
/** @type {typeof import("../src/routes/+page.server")} */
let pageServer;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {import("svelte").Component<any>} */
let cardsComponent;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  briefing = /** @type {typeof briefing} */ (
    await vite.ssrLoadModule("/src/lib/morning-briefing.ts")
  );
  pageServer = /** @type {typeof pageServer} */ (
    await vite.ssrLoadModule("/src/routes/+page.server.ts")
  );
  cardsComponent = (await vite.ssrLoadModule("/src/routes/MorningBriefingCards.svelte")).default;
});

after(async () => {
  await vite.close();
});

/**
 * @param {Partial<import("../src/lib/machines").WorkerView>} overrides
 * @returns {import("../src/lib/machines").WorkerView}
 */
function makeWorker(overrides = {}) {
  return {
    id: "1",
    name: "homelab-1",
    status: "online",
    os: "linux",
    arch: "x86_64",
    cpuCores: 16,
    memoryMib: 32768,
    diskFreeMib: "204800",
    capabilities: ["nix"],
    labels: ["homelab-1"],
    maxConcurrency: 4,
    paused: false,
    acceptingWork: true,
    lastHeartbeatAt: NOW_ISO,
    revokedAt: null,
    ...overrides,
  };
}

/**
 * @param {Partial<import("../src/lib/runs").RunView>} overrides
 * @returns {import("../src/lib/runs").RunView}
 */
function makeRun(overrides = {}) {
  return {
    id: "100",
    projectId: "1",
    trigger: "push",
    priority: "normal",
    refName: "refs/heads/main",
    headSha: "abcdef1234567890abcdef1234567890abcdef12",
    actor: "lorenzolfm",
    state: "succeeded",
    cancelReason: null,
    createdAt: "2026-12-17T07:30:00.000Z",
    startedAt: "2026-12-17T07:31:00.000Z",
    finishedAt: "2026-12-17T07:35:00.000Z",
    ...overrides,
  };
}

/**
 * @param {Record<string, unknown>} overrides
 * @returns {import("../src/lib/insights").StitchInsightView}
 */
function makeInsight(overrides = {}) {
  return /** @type {import("../src/lib/insights").StitchInsightView} */ ({
    id: "10",
    projectId: "1",
    signalKind: "fuzz",
    fingerprint: "fp-1",
    metric: "failure_rate",
    scope: { kind: "project" },
    title: "Crash in parser fuzz target",
    summary: "Reproducible crash in parser.",
    action: "Fix bounds check",
    evidence: {
      summary: "3 crashes overnight",
      metricName: null,
      query: null,
      link: null,
      linkLabel: null,
      sampleCount: 3,
      details: [],
    },
    options: [],
    expectedImpact: null,
    confidence: 0.9,
    rankScore: 85,
    chosenOption: null,
    baselineValue: 0,
    baselineWindowStart: null,
    baselineWindowEnd: null,
    baselineSampleCount: 10,
    thresholdRatio: 1.5,
    reflectWindowDays: 7,
    reflectMinRuns: 5,
    createdAt: "2026-12-17T06:00:00.000Z",
    updatedAt: "2026-12-17T06:00:00.000Z",
    state: "open",
    githubIssueNumber: null,
    ...overrides,
  });
}

/**
 * @param {Partial<import("../src/lib/schedule").SlotView>} overrides
 * @returns {import("../src/lib/schedule").SlotView}
 */
function makeSlot(overrides = {}) {
  return {
    publicId: "01940000-0000-7000-8000-000000000001",
    projectPublicId: "01940000-0000-7000-8000-000000000100",
    projectSlug: "garimpo",
    schedulePublicId: null,
    scheduleDate: "2026-12-17",
    scheduleTimeZone: "UTC",
    kind: "fuzz",
    capacityUnit: "homelab-1",
    startsAt: "2026-12-17T09:00:00.000Z",
    endsAt: "2026-12-17T11:00:00.000Z",
    status: "scheduled",
    runId: null,
    runPublicId: null,
    runState: null,
    hasCrashedJob: false,
    createdAt: NOW_ISO,
    updatedAt: NOW_ISO,
    shardIndex: null,
    shardCount: null,
    ...overrides,
  };
}

/**
 * @param {Partial<import("../src/lib/morning-briefing").MorningBriefingSources>} overrides
 * @returns {import("../src/lib/morning-briefing").MorningBriefingSources}
 */
function makeSources(overrides = {}) {
  return {
    workers: { status: "ok", data: [] },
    projects: { status: "ok", data: [] },
    runs: { status: "ok", data: [] },
    insights: { status: "ok", data: [] },
    findings: { status: "ok", data: { findings: [], hasMore: false } },
    slots: { status: "ok", data: [] },
    ...overrides,
  };
}

describe("morning briefing branch matching", () => {
  it("matches refs/heads/ and bare branch names while rejecting pull refs", () => {
    assert.equal(briefing.matchesDefaultBranch("refs/heads/main", "main"), true);
    assert.equal(briefing.matchesDefaultBranch("main", "main"), true);
    assert.equal(briefing.matchesDefaultBranch("refs/heads/trunk", "refs/heads/trunk"), true);
    assert.equal(briefing.matchesDefaultBranch("refs/heads/feature/x", "main"), false);
    assert.equal(briefing.matchesDefaultBranch("refs/pull/42/merge", "main"), false);
    assert.equal(briefing.matchesDefaultBranch("", "main"), false);
    assert.equal(briefing.matchesDefaultBranch("refs/heads/main", ""), false);
  });
});

describe("deriveMorningBriefing", () => {
  it("computes worker capacity totals and excludes revoked workers", () => {
    const derived = briefing.deriveMorningBriefing(
      makeSources({
        workers: {
          status: "ok",
          data: [
            makeWorker({ id: "1", status: "online", maxConcurrency: 6 }),
            makeWorker({
              id: "2",
              status: "online",
              maxConcurrency: 4,
              paused: true,
              acceptingWork: false,
            }),
            makeWorker({ id: "3", status: "draining", maxConcurrency: 2 }),
            makeWorker({ id: "4", status: "offline", maxConcurrency: 8 }),
            makeWorker({ id: "5", status: "revoked", maxConcurrency: 16 }),
          ],
        },
      }),
      NOW_ISO,
    );

    assert.equal(derived.capacity.status, "ok");
    assert.deepEqual(derived.capacity.data, {
      online: 2,
      offline: 1,
      draining: 1,
      totalWorkers: 4,
      totalSlots: 20,
      onlineSlots: 6,
    });
  });

  it("prioritizes running runs ahead of pending runs and falls back when projects fail", () => {
    const derived = briefing.deriveMorningBriefing(
      makeSources({
        projects: { status: "error", problem: "Control plane unavailable." },
        runs: {
          status: "ok",
          data: [
            makeRun({ id: "105", projectId: "9", state: "pending", refName: "refs/heads/dev" }),
            makeRun({ id: "104", projectId: "9", state: "running", refName: "refs/heads/main" }),
            makeRun({ id: "103", projectId: "9", state: "succeeded" }),
            makeRun({ id: "102", projectId: "9", state: "pending" }),
          ],
        },
      }),
      NOW_ISO,
    );

    assert.equal(derived.activeRuns.status, "ok");
    assert.equal(derived.activeRuns.data.runningCount, 1);
    assert.equal(derived.activeRuns.data.pendingCount, 2);
    assert.deepEqual(
      derived.activeRuns.data.items.map((item) => [item.id, item.state, item.projectSlug]),
      [
        ["104", "running", "project #9"],
        ["105", "pending", "project #9"],
        ["102", "pending", "project #9"],
      ],
    );
    assert.equal(derived.activeRuns.data.items[0].href, "/runs/104");
    assert.equal(derived.defaultBranchFailures.status, "error");
  });

  it("filters failed runs strictly to each project default branch", () => {
    const derived = briefing.deriveMorningBriefing(
      makeSources({
        projects: {
          status: "ok",
          data: [
            { id: "1", slug: "garimpo", defaultBranch: "main", enabled: true },
            { id: "2", slug: "homelab", defaultBranch: "trunk", enabled: true },
          ],
        },
        runs: {
          status: "ok",
          data: [
            makeRun({ id: "205", projectId: "1", state: "failed", refName: "refs/heads/main" }),
            makeRun({ id: "204", projectId: "1", state: "failed", refName: "refs/heads/feat-a" }),
            makeRun({ id: "203", projectId: "2", state: "failed", refName: "trunk" }),
            makeRun({ id: "202", projectId: "2", state: "succeeded", refName: "refs/heads/trunk" }),
            makeRun({ id: "201", projectId: "1", state: "failed", refName: "refs/pull/12/merge" }),
          ],
        },
      }),
      NOW_ISO,
    );

    assert.equal(derived.defaultBranchFailures.status, "ok");
    assert.equal(derived.defaultBranchFailures.data.totalProjects, 2);
    assert.equal(derived.defaultBranchFailures.data.failureCount, 2);
    assert.deepEqual(
      derived.defaultBranchFailures.data.items.map((item) => ({
        id: item.id,
        slug: item.projectSlug,
        branch: item.branch,
        href: item.href,
      })),
      [
        { id: "205", slug: "garimpo", branch: "main", href: "/runs/205" },
        { id: "203", slug: "homelab", branch: "trunk", href: "/runs/203" },
      ],
    );
  });

  it("ranks open insights, sorts sentinel findings by severity, and keeps them isolated", () => {
    const derived = briefing.deriveMorningBriefing(
      makeSources({
        projects: {
          status: "ok",
          data: [{ id: "1", slug: "garimpo", defaultBranch: "main", enabled: true }],
        },
        insights: {
          status: "ok",
          data: [
            makeInsight({ id: "1", title: "Lower rank", rankScore: 40, state: "open" }),
            makeInsight({ id: "2", title: "Highest rank", rankScore: 95, state: "open" }),
            makeInsight({ id: "3", title: "Dismissed item", rankScore: 99, state: "dismissed" }),
          ],
        },
        findings: {
          status: "ok",
          data: {
            hasMore: true,
            findings: [
              {
                fingerprint: "aaaa",
                title: "Info drift",
                subject: "worker-1",
                severity: "info",
                state: "open",
                lastSeen: "2026-12-17T07:50:00.000Z",
              },
              {
                fingerprint: "bbbb",
                title: "Disk critical",
                subject: "homelab-1",
                severity: "critical",
                state: "open",
                lastSeen: "2026-12-17T07:40:00.000Z",
              },
              {
                fingerprint: "cccc",
                title: "Muted alert",
                subject: "homelab-2",
                severity: "critical",
                state: "muted",
                lastSeen: "2026-12-17T07:59:00.000Z",
              },
              {
                fingerprint: "dddd",
                title: "Queue warning",
                subject: "control",
                severity: "warning",
                state: "open",
                lastSeen: "2026-12-17T07:55:00.000Z",
              },
            ],
          },
        },
      }),
      NOW_ISO,
    );

    assert.equal(derived.alerts.insights.status, "ok");
    assert.equal(derived.alerts.insights.data.openCount, 2);
    assert.deepEqual(
      derived.alerts.insights.data.items.map((item) => item.title),
      ["Highest rank", "Lower rank"],
    );

    assert.equal(derived.alerts.findings.status, "ok");
    assert.equal(derived.alerts.findings.data.openCount, 3);
    assert.equal(derived.alerts.findings.data.hasMore, true);
    assert.deepEqual(
      derived.alerts.findings.data.items.map((item) => [item.fingerprint, item.severity]),
      [
        ["bbbb", "critical"],
        ["dddd", "warning"],
        ["aaaa", "info"],
      ],
    );
  });

  it("filters schedule slots to active and upcoming scheduled windows ordered active-first", () => {
    const derived = briefing.deriveMorningBriefing(
      makeSources({
        slots: {
          status: "ok",
          data: [
            makeSlot({
              publicId: "slot-later",
              status: "scheduled",
              startsAt: "2026-12-17T12:00:00.000Z",
              endsAt: "2026-12-17T14:00:00.000Z",
            }),
            makeSlot({
              publicId: "slot-past",
              status: "scheduled",
              startsAt: "2026-12-17T04:00:00.000Z",
              endsAt: "2026-12-17T06:00:00.000Z",
            }),
            makeSlot({
              publicId: "slot-cancelled",
              status: "cancelled",
              startsAt: "2026-12-17T10:00:00.000Z",
              endsAt: "2026-12-17T11:00:00.000Z",
            }),
            makeSlot({
              publicId: "slot-active",
              status: "active",
              kind: "mutation",
              startsAt: "2026-12-17T07:30:00.000Z",
              endsAt: "2026-12-17T09:30:00.000Z",
            }),
            makeSlot({
              publicId: "slot-soon",
              status: "scheduled",
              startsAt: "2026-12-17T08:30:00.000Z",
              endsAt: "2026-12-17T10:30:00.000Z",
            }),
          ],
        },
      }),
      NOW_ISO,
    );

    assert.equal(derived.schedule.status, "ok");
    assert.equal(derived.schedule.data.activeCount, 1);
    assert.equal(derived.schedule.data.scheduledCount, 2);
    assert.deepEqual(
      derived.schedule.data.items.map((item) => item.publicId),
      ["slot-active", "slot-soon", "slot-later"],
    );
    assert.equal(derived.schedule.data.items[0].href, "/schedule?slot=slot-active");
  });
});

describe("loadMorningBriefing parallel partial-failure isolation", () => {
  it("keeps healthy sections populated when Sentinel and Schedules RPCs fail", async () => {
    const unavailable = Object.assign(new Error("14 UNAVAILABLE: upstream down"), {
      code: grpcStatus.UNAVAILABLE,
    });
    const result = await pageServer._loadMorningBriefing({
      now: () => new Date(NOW_ISO),
      listWorkers: async () => [makeWorker({ id: "1", status: "online", maxConcurrency: 8 })],
      listProjects: async () => [
        { id: "1", slug: "garimpo", defaultBranch: "main", enabled: true },
      ],
      listRecentRuns: async () => [
        makeRun({ id: "301", projectId: "1", state: "running" }),
        makeRun({ id: "300", projectId: "1", state: "failed", refName: "refs/heads/main" }),
      ],
      listInsights: async () => [makeInsight({ id: "77", title: "Slow nix-eval job" })],
      listSlots: async () => {
        throw unavailable;
      },
      listOpenFindings: async () => {
        throw unavailable;
      },
    });

    assert.equal(result.capacity.status, "ok");
    assert.equal(result.capacity.data.totalSlots, 8);
    assert.equal(result.activeRuns.status, "ok");
    assert.equal(result.activeRuns.data.runningCount, 1);
    assert.equal(result.defaultBranchFailures.status, "ok");
    assert.equal(result.defaultBranchFailures.data.failureCount, 1);
    assert.equal(result.alerts.insights.status, "ok");
    assert.equal(result.alerts.insights.data.openCount, 1);
    assert.equal(result.alerts.findings.status, "error");
    assert.match(result.alerts.findings.problem, /Sentinel is temporarily unavailable/);
    assert.equal(result.schedule.status, "error");
    assert.match(result.schedule.problem, /Schedule service is temporarily unavailable/);
  });
});

describe("MorningBriefingCards SSR", () => {
  it("renders all five signal groups with one-click detail and section links", () => {
    const data = briefing.deriveMorningBriefing(
      makeSources({
        workers: { status: "ok", data: [makeWorker({ id: "1", maxConcurrency: 12 })] },
        projects: {
          status: "ok",
          data: [{ id: "1", slug: "garimpo", defaultBranch: "main", enabled: true }],
        },
        runs: {
          status: "ok",
          data: [
            makeRun({ id: "501", projectId: "1", state: "running" }),
            makeRun({ id: "500", projectId: "1", state: "failed", refName: "refs/heads/main" }),
          ],
        },
        insights: { status: "ok", data: [makeInsight({ id: "11", title: "Fuzz crash" })] },
        findings: {
          status: "ok",
          data: {
            hasMore: false,
            findings: [
              {
                fingerprint: "abcd1234",
                title: "High disk usage",
                subject: "homelab-1",
                severity: "warning",
                state: "open",
                lastSeen: NOW_ISO,
              },
            ],
          },
        },
        slots: { status: "ok", data: [makeSlot({ publicId: "slot-1", status: "scheduled" })] },
      }),
      NOW_ISO,
    );

    const { body } = render(cardsComponent, {
      props: { mode: "connected", briefing: data, onRetry: () => {} },
    });

    assert.match(body, /href="\/machines"/);
    assert.match(body, /href="\/runs"/);
    assert.match(body, /href="\/runs\/501"/);
    assert.match(body, /href="\/runs\/500"/);
    assert.match(body, /href="\/projects"/);
    assert.match(body, /href="\/insights"/);
    assert.match(body, /href="\/sentinel"/);
    assert.match(body, /href="\/schedule"/);
    assert.match(body, /href="\/schedule\?slot=slot-1"/);
    assert.match(body, /12/);
    assert.match(body, /Fuzz crash/);
    assert.match(body, /High disk usage/);
  });

  it("renders onboarding empty states and isolated partial error notices", () => {
    const data = briefing.deriveMorningBriefing(
      makeSources({
        findings: { status: "error", problem: "Sentinel is temporarily unavailable." },
      }),
      NOW_ISO,
    );

    const { body } = render(cardsComponent, {
      props: { mode: "connected", briefing: data, onRetry: () => {} },
    });

    assert.match(body, /Pair a machine/);
    assert.match(body, /Register a project/);
    assert.match(body, /Book a window/);
    assert.match(body, /No open Stitch-Loop insights/);
    assert.match(body, /Sentinel is temporarily unavailable\./);
    assert.match(body, /aria-label="Retry loading Sentinel findings"/);
  });

  it("renders disconnected copy when mode is error", () => {
    const { body } = render(cardsComponent, {
      props: { mode: "error" },
    });

    assert.match(body, /Status unavailable while disconnected\./);
    assert.match(body, /opacity-75/);
  });
});
