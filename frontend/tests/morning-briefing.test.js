import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { status as grpcStatus } from "@grpc/grpc-js";
import { createServer } from "vite";

const NOW_ISO = "2026-12-17T08:00:00.000Z";
const VALID_FINGERPRINT_A = "aaaa1111bbbb2222";
const VALID_FINGERPRINT_B = "bbbb3333cccc4444";
const VALID_FINGERPRINT_C = "cccc5555dddd6666";
const VALID_FINGERPRINT_D = "dddd7777eeee8888";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("../src/lib/morning-briefing")} */
let briefing;
/** @type {typeof import("../src/lib/machines")} */
let machines;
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
  machines = /** @type {typeof machines} */ (await vite.ssrLoadModule("/src/lib/machines.ts"));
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
    priorityReason: "default",
    refName: "refs/heads/main",
    headSha: "abcdef1234567890abcdef1234567890abcdef12",
    actor: "lorenzolfm",
    state: "succeeded",
    cancelReason: null,
    supersededByRunId: null,
    createdAt: "2026-12-17T07:30:00.000Z",
    startedAt: "2026-12-17T07:31:00.000Z",
    finishedAt: "2026-12-17T07:35:00.000Z",
    ...overrides,
  };
}

/**
 * @param {Partial<import("../src/lib/insights").ListedInsightView>} overrides
 * @returns {import("../src/lib/insights").ListedInsightView}
 */
function makeInsight(overrides = {}) {
  return {
    id: "10",
    projectId: "1",
    signalKind: "fuzz",
    title: "Crash in parser fuzz target",
    confidence: 0.9,
    rankScore: 85,
    state: "open",
    ...overrides,
  };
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
    failureReason: null,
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
    heldRuns: { status: "ok", data: { runs: [], hasMore: false } },
    insights: { status: "ok", data: [] },
    findings: { status: "ok", data: { findings: [], hasMore: false } },
    slots: { status: "ok", data: [] },
    ...overrides,
  };
}

describe("morning briefing branch matching and parsers", () => {
  it("matches refs/heads/ and bare branch names while rejecting pull refs", () => {
    assert.equal(briefing.matchesDefaultBranch("refs/heads/main", "main"), true);
    assert.equal(briefing.matchesDefaultBranch("main", "main"), true);
    assert.equal(briefing.matchesDefaultBranch("refs/heads/trunk", "refs/heads/trunk"), true);
    assert.equal(briefing.matchesDefaultBranch("refs/heads/feature/x", "main"), false);
    assert.equal(briefing.matchesDefaultBranch("refs/pull/42/merge", "main"), false);
    assert.equal(briefing.matchesDefaultBranch("", "main"), false);
    assert.equal(briefing.matchesDefaultBranch("refs/heads/main", ""), false);
  });

  it("parses finding states and validated detail links", () => {
    assert.equal(briefing.parseFindingState("open"), "open");
    assert.equal(briefing.parseFindingState("closed completed"), "closed completed");
    assert.equal(briefing.parseFindingState(""), "unknown");

    assert.equal(
      briefing.findingHref(VALID_FINGERPRINT_A),
      `/inbox/finding/${VALID_FINGERPRINT_A}`,
    );
    assert.equal(briefing.findingHref("short"), "/inbox?kind=finding");
    assert.equal(briefing.findingHref("../admin"), "/inbox?kind=finding");
  });

  it("derives closed BriefingViewState variants from overview state and briefing", () => {
    const sample = briefing.deriveMorningBriefing(makeSources(), NOW_ISO);
    assert.deepEqual(briefing.deriveBriefingViewState("checking", undefined), { kind: "checking" });
    assert.deepEqual(briefing.deriveBriefingViewState("connected", undefined), { kind: "loading" });
    assert.deepEqual(briefing.deriveBriefingViewState("connected", sample), {
      kind: "ready",
      briefing: sample,
    });
    assert.deepEqual(briefing.deriveBriefingViewState("error", sample), { kind: "disconnected" });
  });
});

describe("deriveMorningBriefing", () => {
  it("computes worker capacity totals, excludes unknown and revoked, and counts paused", () => {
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
            makeWorker({ id: "5", status: "revoked", maxConcurrency: 16, paused: true }),
            makeWorker({ id: "6", status: "unknown", maxConcurrency: 3, paused: true }),
            makeWorker({ id: "7", status: "online", maxConcurrency: Number.NaN }),
            makeWorker({ id: "8", status: "gated", maxConcurrency: 1, acceptingWork: false }),
          ],
        },
      }),
      NOW_ISO,
    );

    assert.equal(derived.capacity.status, "ok");
    assert.deepEqual(derived.capacity.data, {
      online: 3,
      gated: 1,
      offline: 1,
      draining: 1,
      paused: 1,
      totalWorkers: 6,
      totalSlots: 21,
      onlineSlots: 6,
      heldSlots: 0,
    });
  });

  it("subtracts blockedCiSlots, counts paused across states, and matches summarizeFleet", () => {
    const workers = [
      makeWorker({ id: "1", status: "online", maxConcurrency: 4, blockedCiSlots: 2 }),
      makeWorker({
        id: "2",
        status: "online",
        maxConcurrency: 4,
        paused: true,
        acceptingWork: false,
      }),
      makeWorker({
        id: "3",
        status: "online",
        maxConcurrency: 3,
        blockedCiSlots: 5,
      }),
      makeWorker({ id: "4", status: "gated", maxConcurrency: 2, paused: true }),
      makeWorker({ id: "5", status: "draining", maxConcurrency: 2, paused: true }),
      makeWorker({ id: "6", status: "offline", maxConcurrency: 4, paused: true }),
      makeWorker({ id: "7", status: "unknown", maxConcurrency: 8, paused: true }),
      makeWorker({ id: "8", status: "revoked", maxConcurrency: 6, paused: true }),
    ];

    const derived = briefing.deriveMorningBriefing(
      makeSources({ workers: { status: "ok", data: workers } }),
      NOW_ISO,
    );
    const fleet = machines.summarizeFleet(workers);

    assert.equal(derived.capacity.status, "ok");
    assert.deepEqual(derived.capacity.data, {
      online: fleet.online,
      gated: fleet.gated,
      offline: fleet.offline,
      draining: fleet.draining,
      paused: fleet.paused,
      totalWorkers: fleet.online + fleet.gated + fleet.draining + fleet.offline,
      totalSlots: fleet.totalSlots,
      onlineSlots: fleet.readySlots,
      heldSlots: 4,
    });
    assert.equal(derived.capacity.data.onlineSlots, 3);
    assert.equal(derived.capacity.data.paused, 4);
  });

  it("subtracts blockedCiSlots on a single online worker and tracks heldSlots", () => {
    const derived = briefing.deriveMorningBriefing(
      makeSources({
        workers: {
          status: "ok",
          data: [makeWorker({ id: "1", status: "online", maxConcurrency: 4, blockedCiSlots: 2 })],
        },
      }),
      NOW_ISO,
    );

    assert.equal(derived.capacity.status, "ok");
    assert.equal(derived.capacity.data.onlineSlots, 2);
    assert.equal(derived.capacity.data.heldSlots, 2);
    assert.equal(derived.capacity.data.totalSlots, 4);
  });

  it("ignores blockedCiSlots on paused, non-accepting, and draining workers", () => {
    const derived = briefing.deriveMorningBriefing(
      makeSources({
        workers: {
          status: "ok",
          data: [
            makeWorker({
              id: "1",
              status: "online",
              maxConcurrency: 4,
              paused: true,
              acceptingWork: true,
              blockedCiSlots: 2,
            }),
            makeWorker({
              id: "2",
              status: "online",
              maxConcurrency: 4,
              paused: false,
              acceptingWork: false,
              blockedCiSlots: 2,
            }),
            makeWorker({
              id: "3",
              status: "draining",
              maxConcurrency: 4,
              acceptingWork: false,
              blockedCiSlots: 2,
            }),
          ],
        },
      }),
      NOW_ISO,
    );

    assert.equal(derived.capacity.status, "ok");
    assert.deepEqual(derived.capacity.data, {
      online: 2,
      gated: 0,
      offline: 0,
      draining: 1,
      paused: 1,
      totalWorkers: 3,
      totalSlots: 12,
      onlineSlots: 0,
      heldSlots: 0,
    });
  });

  it("derives capacity status badges and constraint summaries and rejects illegal states", () => {
    const base = {
      online: 2,
      gated: 0,
      offline: 0,
      draining: 0,
      paused: 0,
      totalWorkers: 2,
      totalSlots: 8,
      onlineSlots: 4,
      heldSlots: 0,
    };

    assert.deepEqual(briefing.capacityStatusBadge(base), { tone: "ok", label: "4 ready" });
    assert.deepEqual(briefing.capacityStatusBadge({ ...base, onlineSlots: 0, paused: 2 }), {
      tone: "warning",
      label: "0 ready",
    });
    assert.deepEqual(
      briefing.capacityStatusBadge({ ...base, online: 0, offline: 2, onlineSlots: 0 }),
      { tone: "warning", label: "0 online" },
    );

    assert.equal(briefing.capacityConstraintSummary(base), null);
    assert.equal(
      briefing.capacityConstraintSummary({ ...base, heldSlots: 1 }),
      "1 slot held by batch",
    );
    assert.equal(briefing.capacityConstraintSummary({ ...base, paused: 1 }), "1 worker paused");
    assert.equal(
      briefing.capacityConstraintSummary({ ...base, heldSlots: 2, paused: 2 }),
      "2 slots held by batch · 2 workers paused",
    );

    const invalidCases = [
      { ...base, online: 0, offline: 2, onlineSlots: 2 },
      { ...base, onlineSlots: 0, heldSlots: 2 },
      { ...base, paused: 3 },
      { ...base, onlineSlots: 6, heldSlots: 3 },
      { ...base, totalWorkers: 1 },
      { ...base, onlineSlots: -1 },
      { ...base, heldSlots: Number.NaN },
    ];
    for (const invalid of invalidCases) {
      assert.throws(() => briefing.capacityStatusBadge(invalid), /Invariant violation/);
      assert.throws(() => briefing.capacityConstraintSummary(invalid), /Invariant violation/);
    }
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

  it("preserves priority and bot sender and orders pending runs by priority then creation", () => {
    const derived = briefing.deriveMorningBriefing(
      makeSources({
        projects: {
          status: "ok",
          data: [{ id: "1", slug: "garimpo", defaultBranch: "main", enabled: true }],
        },
        runs: {
          status: "ok",
          data: [
            makeRun({
              id: "201",
              state: "pending",
              trigger: "pull_request",
              priority: "low",
              prSenderIsBot: true,
              createdAt: "2026-12-17T07:10:00.000Z",
            }),
            makeRun({
              id: "202",
              state: "pending",
              trigger: "pull_request",
              priority: "normal",
              prSenderIsBot: false,
              createdAt: "2026-12-17T07:20:00.000Z",
            }),
            makeRun({
              id: "203",
              state: "pending",
              trigger: "push",
              priority: "high",
              createdAt: "2026-12-17T07:25:00.000Z",
            }),
            makeRun({
              id: "204",
              state: "pending",
              trigger: "push",
              priority: "high",
              createdAt: "2026-12-17T07:15:00.000Z",
            }),
            makeRun({
              id: "205",
              state: "running",
              trigger: "push",
              priority: "high",
              createdAt: "2026-12-17T07:05:00.000Z",
            }),
          ],
        },
      }),
      NOW_ISO,
    );

    assert.equal(derived.activeRuns.status, "ok");
    assert.deepEqual(
      derived.activeRuns.data.items.map((item) => ({
        id: item.id,
        state: item.state,
        priority: item.priority,
        prSenderIsBot: item.prSenderIsBot,
      })),
      [
        { id: "205", state: "running", priority: "high", prSenderIsBot: undefined },
        { id: "204", state: "pending", priority: "high", prSenderIsBot: undefined },
        { id: "203", state: "pending", priority: "high", prSenderIsBot: undefined },
        { id: "202", state: "pending", priority: "normal", prSenderIsBot: false },
        { id: "201", state: "pending", priority: "low", prSenderIsBot: true },
      ],
    );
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

  it("ranks open insights, flags truncation, and links Sentinel findings to details", () => {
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
            makeInsight({ id: "3", title: "Finished item", rankScore: 99, state: "improved" }),
          ],
        },
        findings: {
          status: "ok",
          data: {
            hasMore: true,
            findings: [
              {
                fingerprint: VALID_FINGERPRINT_A,
                title: "Info drift",
                subject: "worker-1",
                grade: "low",
                state: "open",
                lastSeen: "2026-12-17T07:50:00.000Z",
              },
              {
                fingerprint: VALID_FINGERPRINT_B,
                title: "Disk critical",
                subject: "homelab-1",
                grade: "critical",
                state: "open",
                lastSeen: "2026-12-17T07:40:00.000Z",
              },
              {
                fingerprint: VALID_FINGERPRINT_C,
                title: "Muted alert",
                subject: "homelab-2",
                grade: "critical",
                state: "muted",
                lastSeen: "2026-12-17T07:59:00.000Z",
              },
              {
                fingerprint: VALID_FINGERPRINT_D,
                title: "Queue warning",
                subject: "control",
                grade: "medium",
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
    assert.equal(derived.alerts.insights.data.hasMore, false);
    assert.deepEqual(
      derived.alerts.insights.data.items.map((item) => item.title),
      ["Highest rank", "Lower rank"],
    );

    assert.equal(derived.alerts.findings.status, "ok");
    assert.equal(derived.alerts.findings.data.openCount, 3);
    assert.equal(derived.alerts.findings.data.hasMore, true);
    assert.deepEqual(
      derived.alerts.findings.data.items.map((item) => [item.fingerprint, item.grade, item.href]),
      [
        [VALID_FINGERPRINT_B, "critical", `/inbox/finding/${VALID_FINGERPRINT_B}`],
        [VALID_FINGERPRINT_D, "medium", `/inbox/finding/${VALID_FINGERPRINT_D}`],
        [VALID_FINGERPRINT_A, "low", `/inbox/finding/${VALID_FINGERPRINT_A}`],
      ],
    );
  });

  it("puts the surest and then the newest insight first when their ranks are equal", async () => {
    const { rankInsights } = await vite.ssrLoadModule("/src/lib/insights.ts");
    const ranked = rankInsights([
      makeInsight({ id: "99" }),
      makeInsight({ id: "100" }),
      makeInsight({ id: "3", confidence: 0.95 }),
      makeInsight({ id: "2", rankScore: 90, confidence: 0.1 }),
    ]);
    assert.deepEqual(
      ranked.map((/** @type {{ id: string }} */ { id }) => id),
      ["2", "3", "100", "99"],
    );
  });

  it("sets insights hasMore when the fetch limit is saturated", () => {
    const insights = Array.from({ length: briefing.BRIEFING_INSIGHTS_LIMIT }, (_, index) =>
      makeInsight({
        id: String(index + 1),
        title: `Insight ${index + 1}`,
        rankScore: 100 - (index % 10),
        state: index < 25 ? "tracking" : "open",
      }),
    );

    const derived = briefing.deriveMorningBriefing(
      makeSources({
        insights: { status: "ok", data: insights },
      }),
      NOW_ISO,
    );

    assert.equal(derived.alerts.insights.status, "ok");
    assert.equal(derived.alerts.insights.data.openCount, briefing.BRIEFING_INSIGHTS_LIMIT - 25);
    assert.equal(derived.alerts.insights.data.hasMore, true);
    assert.equal(derived.alerts.insights.data.items.length, briefing.BRIEFING_INSIGHTS_MAX);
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

  it("rejects invalid timestamps, duplicate project IDs, and blank error messages", () => {
    assert.throws(
      () => briefing.deriveMorningBriefing(makeSources(), "not-a-timestamp"),
      /requires valid ISO now/,
    );
    assert.throws(
      () =>
        briefing.deriveMorningBriefing(
          makeSources({
            projects: {
              status: "ok",
              data: [
                { id: "1", slug: "garimpo", defaultBranch: "main", enabled: true },
                { id: "1", slug: "garimpo-dup", defaultBranch: "main", enabled: true },
              ],
            },
          }),
          NOW_ISO,
        ),
      /duplicate project id/,
    );
    assert.throws(
      () => briefing.makeBriefingErrorState("   ", NOW_ISO),
      /briefing error problem must be non-empty/,
    );
  });
});

describe("loadMorningBriefing parallel partial-failure isolation and auth", () => {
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
      listHeldRuns: async () => ({
        runs: [makeRun({ id: "12", projectId: "1", state: "held" })],
        hasMore: false,
      }),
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
    assert.deepEqual(result.activeRuns.data.held, { count: 1, hasMore: false });
    assert.equal(result.defaultBranchFailures.status, "ok");
    assert.equal(result.defaultBranchFailures.data.failureCount, 1);
    assert.equal(result.alerts.insights.status, "ok");
    assert.equal(result.alerts.insights.data.openCount, 1);
    assert.equal(result.alerts.findings.status, "error");
    assert.match(result.alerts.findings.problem, /Sentinel is temporarily unavailable/);
    assert.equal(result.schedule.status, "error");
    assert.match(result.schedule.problem, /Schedule service is temporarily unavailable/);
  });

  it("redirects unauthenticated callers from load as defense in depth", () => {
    assert.throws(
      () =>
        pageServer.load(
          /** @type {any} */ ({
            depends: () => {},
            locals: { session: null },
          }),
        ),
      (caught) =>
        typeof caught === "object" &&
        caught !== null &&
        "status" in caught &&
        caught.status === 303 &&
        "location" in caught &&
        caught.location === "/login",
    );
  });
});

describe("MorningBriefingCards SSR", () => {
  it("renders all five signal groups with one-click detail links and non-live badges", () => {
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
                fingerprint: VALID_FINGERPRINT_A,
                title: "High disk usage",
                subject: "homelab-1",
                grade: "medium",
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
      props: { state: { kind: "ready", briefing: data }, onRetry: () => {} },
    });

    assert.match(body, /href="\/machines"/);
    assert.match(body, /href="\/runs"/);
    assert.match(body, /href="\/runs\/501"/);
    assert.match(body, /href="\/runs\/500"/);
    assert.match(body, /href="\/projects"/);
    assert.match(body, /href="\/inbox\?kind=insight"/);
    assert.match(body, /href="\/inbox\?kind=finding"/);
    assert.match(body, /href="\/inbox\/insight\/11"/);
    assert.match(body, new RegExp(`href="/inbox/finding/${VALID_FINGERPRINT_A}"`));
    assert.match(body, /href="\/schedule"/);
    assert.match(body, /href="\/schedule\?slot=slot-1"/);
    assert.match(body, /12/);
    assert.match(body, /Fuzz crash/);
    assert.match(body, /High disk usage/);
    assert.match(body, /<\/svg>(?:<!--[^>]*-->|\s)*Medium/);
    assert.doesNotMatch(body, />warning</);
    assert.doesNotMatch(body, /title="garimpo #501"/);
    assert.doesNotMatch(body, /title="garimpo #500"/);
    assert.doesNotMatch(body, /title="Fuzz crash"/);
    assert.doesNotMatch(body, /title="High disk usage"/);
    assert.doesNotMatch(body, /title="garimpo"/);
    assert.match(
      body,
      /class="[^"]*\bline-clamp-2\b[^"]*\bbreak-words\b[^"]*"[^>]*>[\s\S]*?Fuzz crash/,
    );
    const statusRegions = body.match(/role="status"/g) ?? [];
    assert.equal(statusRegions.length, 1);
    assert.match(body, /<span role="status" class="sr-only">\s*<\/span>/);

    const targetSizePattern =
      '<a[^>]*class="[^"]*\\bmin-h-9\\b[^"]*\\bpx-2\\b[^"]*-mx-2[^"]*\\bpy-1\\.5\\b[^"]*"[^>]*>';
    for (const label of [
      "Machines",
      "All runs",
      "Projects",
      "All insights",
      "All findings",
      "Schedule",
    ]) {
      assert.match(
        body,
        new RegExp(`${targetSizePattern}${label}</a>`),
        `expected 36px target height classes on card link "${label}"`,
      );
    }
  });

  it("renders onboarding empty states, unknown severities safely, and isolated errors", () => {
    const data = briefing.deriveMorningBriefing(
      makeSources({
        findings: { status: "error", problem: "Sentinel is temporarily unavailable." },
      }),
      NOW_ISO,
    );

    const { body } = render(cardsComponent, {
      props: { state: { kind: "ready", briefing: data }, retrying: true, onRetry: () => {} },
    });

    const targetSizePattern =
      '<a[^>]*class="[^"]*\\bmin-h-9\\b[^"]*\\bpx-2\\b[^"]*-mx-2[^"]*\\bpy-1\\.5\\b[^"]*"[^>]*>';
    for (const label of [
      "Pair a machine",
      "Inspect recent runs",
      "Register a project",
      "Book a window",
    ]) {
      assert.match(
        body,
        new RegExp(`${targetSizePattern}${label}</a>`),
        `expected 36px target height classes on empty-state link "${label}"`,
      );
    }
    assert.match(body, /No open insights/);
    assert.match(body, /Sentinel is temporarily unavailable\./);
    assert.match(body, /role="alert"[^>]*>[\s\S]*?Sentinel is temporarily unavailable\./);
    const errorStatusRegions = body.match(/role="status"/g) ?? [];
    assert.equal(errorStatusRegions.length, 1);
    assert.match(body, /aria-label="Retry loading Sentinel findings"/);
    assert.match(body, /Retrying…/);
    assert.match(body, /disabled=""/);
  });

  it("renders distinct checking, loading, and disconnected copy", () => {
    const checking = render(cardsComponent, {
      props: { state: { kind: "checking" } },
    });
    assert.match(
      checking.body,
      /<span role="status" class="sr-only">Checking control plane status…<\/span>/,
    );

    const loading = render(cardsComponent, {
      props: { state: { kind: "loading" } },
    });
    assert.match(
      loading.body,
      /<span role="status" class="sr-only">Loading morning briefing…<\/span>/,
    );
    assert.doesNotMatch(loading.body, /Checking control plane status…/);

    const disconnected = render(cardsComponent, {
      props: { state: { kind: "disconnected" } },
    });
    assert.match(disconnected.body, /<span role="status" class="sr-only">\s*<\/span>/);
    assert.match(disconnected.body, /Status unavailable while disconnected\./);
    assert.match(disconnected.body, /opacity-75/);
  });

  it("counts all config failures while limiting previews", () => {
    const count = briefing.BRIEFING_FAILURES_MAX + 1;
    const projects = Array.from({ length: count }, (_, index) => ({
      id: String(index + 1),
      slug: `project-${index}`,
      enabled: true,
      defaultBranch: "main",
      configSyncError: "invalid config",
      configSyncErrorAt: NOW_ISO,
    }));
    const data = briefing.deriveMorningBriefing(
      makeSources({ projects: { status: "ok", data: projects } }),
      NOW_ISO,
    );
    assert.equal(data.defaultBranchFailures.status, "ok");
    assert.equal(data.defaultBranchFailures.data.configSyncErrorCount, count);
    assert.equal(data.defaultBranchFailures.data.configSyncErrors.length, count - 1);
  });

  it("flags projects with config sync errors instead of showing all-green", () => {
    const data = briefing.deriveMorningBriefing(
      makeSources({
        projects: {
          status: "ok",
          data: [
            {
              id: "1",
              slug: "garimpo",
              defaultBranch: "main",
              enabled: true,
              configSyncError: "parse error at line 14\nunknown field `fuzz_timeout`",
              configSyncErrorAt: NOW_ISO,
            },
            {
              id: "2",
              slug: "disabled-repo",
              defaultBranch: "main",
              enabled: false,
              configSyncError: "ignored when disabled",
              configSyncErrorAt: NOW_ISO,
            },
          ],
        },
        runs: {
          status: "ok",
          data: [makeRun({ id: "600", projectId: "1", state: "succeeded" })],
        },
      }),
      NOW_ISO,
    );

    assert.equal(data.defaultBranchFailures.status, "ok");
    assert.equal(data.defaultBranchFailures.data.failureCount, 0);
    assert.equal(data.defaultBranchFailures.data.configSyncErrorCount, 1);
    assert.equal(data.defaultBranchFailures.data.configSyncErrors[0].href, "/projects/garimpo");

    const { body } = render(cardsComponent, {
      props: { state: { kind: "ready", briefing: data }, onRetry: () => {} },
    });

    assert.doesNotMatch(body, /All default branches green/);
    assert.match(body, /1 config sync error/);
    assert.match(body, /href="\/projects\/garimpo"/);
    assert.match(body, /parse error at line 14 unknown field `fuzz_timeout`/);
    assert.doesNotMatch(body, /title="parse error at line 14/);
    assert.match(
      body,
      /<p[^>]*class="[^"]*\bbreak-words\b[^"]*"[^>]*>[\s\S]*?parse error at line 14/,
    );
  });

  it("separates running, waiting, pending, and held counts and orders active runs", () => {
    const data = briefing.deriveMorningBriefing(
      makeSources({
        projects: {
          status: "ok",
          data: [{ id: "1", slug: "garimpo", defaultBranch: "main", enabled: true }],
        },
        runs: {
          status: "ok",
          data: [
            makeRun({ id: "705", state: "running", refName: "refs/pull/10/head" }),
            makeRun({ id: "703", state: "pending", refName: "refs/heads/feat-p" }),
            makeRun({ id: "702", state: "waiting", refName: "refs/heads/feat-w" }),
            makeRun({ id: "701", state: "running", refName: "refs/heads/main" }),
            makeRun({ id: "700", state: "succeeded", refName: "refs/heads/main" }),
          ],
        },
        heldRuns: {
          status: "ok",
          data: {
            runs: [
              makeRun({ id: "705", state: "held", refName: "refs/pull/10/head" }),
              makeRun({ id: "4", state: "held", refName: "refs/pull/9/head" }),
            ],
            hasMore: true,
          },
        },
      }),
      NOW_ISO,
    );

    assert.equal(data.activeRuns.status, "ok");
    assert.equal(data.activeRuns.data.runningCount, 2);
    assert.equal(data.activeRuns.data.waitingCount, 1);
    assert.equal(data.activeRuns.data.pendingCount, 1);
    assert.deepEqual(data.activeRuns.data.held, { count: 1, hasMore: true });
    assert.deepEqual(
      data.activeRuns.data.items.map((item) => [item.id, item.state]),
      [
        ["705", "running"],
        ["701", "running"],
        ["702", "waiting"],
        ["703", "pending"],
        ["4", "held"],
      ],
    );
  });

  it("surfaces held runs on MorningBriefingCards without showing the idle queue message", () => {
    const data = briefing.deriveMorningBriefing(
      makeSources({
        projects: {
          status: "ok",
          data: [{ id: "1", slug: "garimpo", defaultBranch: "main", enabled: true }],
        },
        heldRuns: {
          status: "ok",
          data: {
            runs: [
              makeRun({
                id: "801",
                state: "held",
                trigger: "pull_request",
                refName: "refs/pull/42/head",
                actor: "renovate[bot]",
              }),
            ],
            hasMore: false,
          },
        },
      }),
      NOW_ISO,
    );

    const { body } = render(cardsComponent, {
      props: { state: { kind: "ready", briefing: data }, onRetry: () => {} },
    });

    assert.doesNotMatch(body, /Queue is idle\./);
    assert.match(body, /0 running/);
    assert.match(body, /0 waiting/);
    assert.match(body, /0 pending/);
    assert.match(
      body,
      new RegExp(
        '<a[^>]*href="/runs\\?state=held"[^>]*' +
          'class="[^"]*\\bmin-h-11\\b[^"]*\\bunderline\\b[^"]*\\bsm:min-h-9\\b[^"]*"[^>]*>' +
          "[\\s\\S]*?1 held",
      ),
    );
    assert.match(body, /#801/);
  });

  it("renders inline prose inbox link without negative margins or block height", () => {
    const base = briefing.deriveMorningBriefing(makeSources(), NOW_ISO);
    const data = {
      ...base,
      alerts: {
        ...base.alerts,
        findings: {
          status: /** @type {const} */ ("ok"),
          data: { openCount: 2, hasMore: false, items: [] },
        },
      },
    };
    const { body } = render(cardsComponent, {
      props: { state: { kind: "ready", briefing: data }, onRetry: () => {} },
    });
    const [proseLink] = body.match(/<a[^>]*href="\/inbox\?kind=finding"[^>]*>inbox<\/a>/) ?? [];
    assert.ok(proseLink, "expected inline inbox link inside findings prose");
    assert.match(proseLink, /\bunderline\b/);
    assert.doesNotMatch(proseLink, /-mx-2/);
    assert.doesNotMatch(proseLink, /\bmin-h-9\b/);
  });

  it("renders priority badges and tooltips on Active & Queued Runs rows", () => {
    const data = briefing.deriveMorningBriefing(
      makeSources({
        projects: {
          status: "ok",
          data: [{ id: "1", slug: "garimpo", defaultBranch: "main", enabled: true }],
        },
        runs: {
          status: "ok",
          data: [
            makeRun({
              id: "701",
              projectId: "1",
              state: "pending",
              trigger: "pull_request",
              priority: "low",
              priorityReason: "bot_sender",
              prSenderIsBot: true,
              createdAt: "2026-12-17T07:20:00.000Z",
            }),
            makeRun({
              id: "702",
              projectId: "1",
              state: "pending",
              trigger: "push",
              priority: "high",
              priorityReason: "push",
              createdAt: "2026-12-17T07:25:00.000Z",
            }),
          ],
        },
      }),
      NOW_ISO,
    );

    const { body } = render(cardsComponent, {
      props: { state: { kind: "ready", briefing: data }, onRetry: () => {} },
    });

    assert.match(body, /title="high priority \(push\)"[^>]*>[\s\S]*?High/);
    assert.match(body, /title="low priority \(bot sender\)"[^>]*>[\s\S]*?Low/);
    assert.match(body, /title="Pull request event sent by a bot"[^>]*>\s*bot\s*<\/span>/);
    assert.ok(
      body.indexOf("/runs/702") < body.indexOf("/runs/701"),
      "expected high-priority pending run #702 to render before low-priority #701",
    );
  });

  it("renders warning badge and paused count when online workers have zero ready slots", () => {
    const data = briefing.deriveMorningBriefing(
      makeSources({
        workers: {
          status: "ok",
          data: [
            makeWorker({
              id: "1",
              status: "online",
              maxConcurrency: 4,
              paused: true,
              acceptingWork: false,
            }),
            makeWorker({
              id: "2",
              status: "online",
              maxConcurrency: 4,
              paused: true,
              acceptingWork: false,
            }),
          ],
        },
      }),
      NOW_ISO,
    );

    const { body } = render(cardsComponent, {
      props: { state: { kind: "ready", briefing: data }, onRetry: () => {} },
    });

    assert.match(body, /0[\s\S]*?\/[\s\S]*?8/);
    assert.match(body, /Ready concurrency slots/);
    assert.match(body, /border-status-warning-border[\s\S]*?0 ready/);
    assert.doesNotMatch(body, /border-status-ok-border[\s\S]*?ready/);
    assert.match(body, /2 workers paused/);
    assert.match(body, /Paused/);
  });

  it("renders held slot constraints and five-column fleet strip on capacity card", () => {
    const data = briefing.deriveMorningBriefing(
      makeSources({
        workers: {
          status: "ok",
          data: [
            makeWorker({ id: "1", status: "online", maxConcurrency: 6, blockedCiSlots: 2 }),
            makeWorker({ id: "2", status: "online", maxConcurrency: 4, paused: true }),
            makeWorker({ id: "3", status: "draining", maxConcurrency: 2 }),
            makeWorker({ id: "4", status: "offline", maxConcurrency: 2 }),
          ],
        },
      }),
      NOW_ISO,
    );

    const { body } = render(cardsComponent, {
      props: { state: { kind: "ready", briefing: data }, onRetry: () => {} },
    });

    assert.match(body, /4[\s\S]*?\/[\s\S]*?14/);
    assert.match(body, /border-status-ok-border[\s\S]*?4 ready/);
    assert.match(body, /2 slots held by batch · 1 worker paused/);
    assert.match(body, /<dl[^>]*class="[^"]*\bgrid-cols-2\b[^"]*\bsm:grid-cols-5\b[^"]*"/);
    assert.doesNotMatch(body, /text-\[9px\]|text-\[10px\]/);
    for (const heading of ["Online", "Gated", "Draining", "Paused", "Offline"]) {
      assert.match(
        body,
        new RegExp(`<dt[^>]*class="[^"]*\\btext-xs\\b[^"]*"[^>]*>${heading}</dt>`),
        `expected text-xs capacity label for "${heading}"`,
      );
      assert.doesNotMatch(
        body,
        new RegExp(`<dt[^>]*class="[^"]*\\btruncate\\b[^"]*"[^>]*>${heading}</dt>`),
        `expected non-truncated capacity label for "${heading}"`,
      );
    }
  });

  it("distinguishes zero online workers from zero ready slots in status badge", () => {
    const data = briefing.deriveMorningBriefing(
      makeSources({
        workers: {
          status: "ok",
          data: [makeWorker({ id: "1", status: "offline", maxConcurrency: 4 })],
        },
      }),
      NOW_ISO,
    );

    const { body } = render(cardsComponent, {
      props: { state: { kind: "ready", briefing: data }, onRetry: () => {} },
    });

    assert.match(body, /border-status-warning-border[\s\S]*?0 online/);
  });

  it("renders 0 ready warning without constraint when online worker stops accepting", () => {
    const data = briefing.deriveMorningBriefing(
      makeSources({
        workers: {
          status: "ok",
          data: [
            makeWorker({
              id: "1",
              status: "online",
              maxConcurrency: 4,
              paused: false,
              acceptingWork: false,
            }),
          ],
        },
      }),
      NOW_ISO,
    );

    const { body } = render(cardsComponent, {
      props: { state: { kind: "ready", briefing: data }, onRetry: () => {} },
    });

    assert.match(body, /0[\s\S]*?\/[\s\S]*?4/);
    assert.match(body, /border-status-warning-border[\s\S]*?0 ready/);
    assert.doesNotMatch(body, /held by batch/);
    assert.doesNotMatch(body, /worker paused|workers paused/);
  });
});
