import assert from "node:assert/strict";
import { execFile, spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import path from "node:path";
import { after, before, describe, it } from "node:test";
import { promisify } from "node:util";
import { startFakeGarimpo, token } from "./fake-garimpo.js";

const execFileAsync = promisify(execFile);

const PLAYWRIGHT_CANDIDATES = [
  ...(process.env.PLAYWRIGHT_PYTHON ? [process.env.PLAYWRIGHT_PYTHON] : []),
  "/opt/jules/playwright/bin/python",
  "python3",
];
const chromePath = existsSync("/usr/bin/google-chrome") ? "/usr/bin/google-chrome" : "";

const PLAYWRIGHT_PROBE =
  "import os, sys; from playwright.sync_api import sync_playwright; " +
  "p = sync_playwright().start(); " +
  "exe = sys.argv[1] or p.chromium.executable_path; " +
  "p.stop(); " +
  "sys.exit(0 if exe and os.path.exists(exe) else 1)";

/** @returns {string | null} */
function findPlaywrightPython() {
  for (const candidate of PLAYWRIGHT_CANDIDATES) {
    if (candidate.startsWith("/") && !existsSync(candidate)) {
      continue;
    }
    const probe = spawnSync(candidate, ["-c", PLAYWRIGHT_PROBE, chromePath], {
      stdio: "ignore",
      timeout: 10_000,
    });
    if (probe.status === 0) {
      return candidate;
    }
  }
  return null;
}

const playwrightPython = findPlaywrightPython();

/** @param {number} minutesAgo */
function ts(minutesAgo) {
  return { seconds: BigInt(Math.floor(Date.now() / 1000) - minutesAgo * 60), nanos: 0 };
}

/** @param {number} minutesAhead */
function tsFuture(minutesAhead) {
  return { seconds: BigInt(Math.floor(Date.now() / 1000) + minutesAhead * 60), nanos: 0 };
}

const PYTHON_DRIVER = String.raw`
import json
import os
import sys
from playwright.sync_api import sync_playwright

origin = sys.argv[1]
session_token = sys.argv[2]
chrome_path = sys.argv[3]
shot_dir = sys.argv[4]
viewports = json.loads(sys.argv[5])

routes = [
    ("inbox", "/inbox"),
    ("home", "/"),
]

results = {}

with sync_playwright() as p:
    launch_kwargs = {"headless": True, "args": ["--no-sandbox"]}
    if chrome_path:
        launch_kwargs["executable_path"] = chrome_path
    browser = p.chromium.launch(**launch_kwargs)
    try:
        for vp in viewports:
            vp_name = vp["name"]
            width = vp["width"]
            height = vp["height"]
            context = browser.new_context(viewport={"width": width, "height": height})
            context.add_cookies([
                {
                    "name": "garimpo_session",
                    "value": session_token,
                    "url": origin,
                }
            ])
            page = context.new_page()
            for route_name, route_path in routes:
                page_errors = []
                page.on("pageerror", lambda err: page_errors.append(str(err)))
                response = page.goto(f"{origin}{route_path}", wait_until="load")
                status = response.status if response is not None else None
                page.evaluate("() => document.fonts ? document.fonts.ready : Promise.resolve()")
                page.wait_for_timeout(350)
                metrics = page.evaluate("""() => {
                    const doc = document.documentElement;
                    const header = document.querySelector('section[aria-labelledby="page-title"]');
                    const headerRect = header ? header.getBoundingClientRect() : null;
                    const rows = [...document.querySelectorAll('[data-inbox-row] > div')];
                    const rowTops = rows.map(r => r.getBoundingClientRect().top);
                    const rowHeights = rows.map(r => r.getBoundingClientRect().height);
                    const cardHeadings = [...document.querySelectorAll('main h2')];
                    return {
                        scrollWidth: doc.scrollWidth,
                        clientWidth: doc.clientWidth,
                        headerHeight: headerRect ? headerRect.height : 0,
                        rowCount: rows.length,
                        firstRowTop: rowTops.length ? Math.min(...rowTops) : null,
                        maxRowHeight: rowHeights.length ? Math.max(...rowHeights) : 0,
                        cardCount: cardHeadings.length,
                    };
                }""")
                metrics["status"] = status
                metrics["pageErrors"] = page_errors
                key = f"{route_name}-{vp_name}"
                results[key] = metrics
                if shot_dir:
                    out_path = os.path.join(shot_dir, f"{key}.png")
                    page.screenshot(path=out_path, full_page=False)
            context.close()
    finally:
        browser.close()

print(json.dumps(results))
`;

describe("visual regression at 1280px and 1440px", () => {
  /** @type {Awaited<ReturnType<typeof startFakeGarimpo>> | undefined} */
  let garimpo;

  before(async () => {
    if (!playwrightPython) {
      return;
    }
    garimpo = await startFakeGarimpo();
    const { AdminService } = await garimpo.vite.ssrLoadModule(
      "/src/lib/proto/garimpo/admin/v1/admin.ts",
    );
    const garimpoProto = await garimpo.vite.ssrLoadModule("/src/lib/proto/garimpo/v1/garimpo.ts");
    const types = await garimpo.vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts");
    const loops = await garimpo.vite.ssrLoadModule("/src/lib/proto/garimpo/v1/loops.ts");
    const control = await garimpo.vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts");
    const schedules = await garimpo.vite.ssrLoadModule("/src/lib/proto/garimpo/v1/schedules.ts");

    garimpo.register(AdminService, () => ({ publicId: "admin", totpEnabled: true }));
    garimpo.register(
      garimpoProto.GarimpoService,
      (method) => (method === "Ping" ? { message: "pong" } : {}),
      "any",
    );

    /** @param {Record<string, any>} overrides */
    const mkMember = (overrides) => ({
      item: { kind: loops.InboxKind.FINDING, id: "a".repeat(64) },
      title: "Disk usage at 94% on media",
      state: loops.InboxState.SUGGESTED,
      grade: loops.InboxGrade.HIGH,
      ruledGrade: loops.InboxGrade.HIGH,
      reason: "Disk is almost full",
      subject: "media",
      comebacks: 0,
      changedAt: ts(18),
      recommendedFix: "Prune old container images",
      ...overrides,
    });

    /** @param {any[]} members @param {Record<string, any>} overrides */
    const mkRow = (members, overrides = {}) => ({
      title: members[0].title,
      grade: members[0].grade,
      reason: members[0].reason,
      problems: members.length,
      startedAt: ts(95),
      members,
      ...overrides,
    });

    const criticalMember = mkMember({
      item: { kind: loops.InboxKind.FINDING, id: "1".repeat(64) },
      title: "TLS certificate for homelab expires in 18 hours",
      grade: loops.InboxGrade.CRITICAL,
      ruledGrade: loops.InboxGrade.CRITICAL,
      reason: "Certificate expires soon",
      subject: "caddy",
    });

    const reliabilityRows = [
      mkRow([
        mkMember({
          item: { kind: loops.InboxKind.FINDING, id: "2".repeat(64) },
          title: "Disk usage at 94% on media",
          state: loops.InboxState.SUGGESTED,
          grade: loops.InboxGrade.HIGH,
          ruledGrade: loops.InboxGrade.HIGH,
          subject: "media",
        }),
      ]),
      mkRow([
        mkMember({
          item: { kind: loops.InboxKind.INSIGHT, id: "12" },
          title: "Flaky schedule test fails on leap-minute boundaries",
          state: loops.InboxState.IN_PROGRESS,
          grade: loops.InboxGrade.MEDIUM,
          ruledGrade: loops.InboxGrade.MEDIUM,
          projectSlug: "garimpo",
          subject: "",
          loopName: "ci-health",
        }),
      ]),
      mkRow([
        mkMember({
          item: { kind: loops.InboxKind.FINDING, id: "3".repeat(64) },
          title: "Prometheus scrape latency above 2s on node-2",
          state: loops.InboxState.FILED,
          grade: loops.InboxGrade.MEDIUM,
          ruledGrade: loops.InboxGrade.MEDIUM,
          subject: "node-2",
        }),
      ]),
    ];

    const performanceRows = [
      mkRow([
        mkMember({
          item: { kind: loops.InboxKind.INSIGHT, id: "18" },
          title: "Frontend bundle grew by 42 KB after icon import",
          state: loops.InboxState.READY_FOR_REVIEW,
          grade: loops.InboxGrade.LOW,
          ruledGrade: loops.InboxGrade.LOW,
          projectSlug: "garimpo",
          subject: "",
          loopName: "perf",
        }),
      ]),
    ];

    garimpo.register(loops.LoopsService, (method) => {
      if (method === "CountActNow") {
        return { problems: 1, isPartial: false };
      }
      if (method === "GetInboxSummary") {
        return {
          actNow: 1,
          needsYou: 5,
          inFlight: 2,
          snoozed: 1,
          done: 14,
          pendingByKind: { findings: 3, insights: 2, suggestions: 0 },
        };
      }
      if (method === "ListInbox") {
        return {
          actNow: [mkRow([criticalMember], { startedAt: ts(240) })],
          actNowTotal: 1,
          checks: [
            { source: loops.InboxCheckSource.SENTINEL, checkedAt: ts(12) },
            { source: loops.InboxCheckSource.INSIGHTS, checkedAt: ts(15) },
          ],
          groups: [
            {
              key: "reliability",
              name: "Reliability",
              suggested: 1,
              held: 0,
              inProgress: 2,
              readyForReview: 0,
              newByDay: [0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1, 1],
              rowsTotal: 3,
              rows: reliabilityRows,
            },
            {
              key: "performance",
              name: "Performance",
              suggested: 0,
              held: 0,
              inProgress: 0,
              readyForReview: 1,
              newByDay: [0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0],
              rowsTotal: 1,
              rows: performanceRows,
            },
          ],
          stopped: [],
          stoppedTotal: 0,
          needsYou: 5,
          inFlight: 2,
          snoozed: 1,
          done: 14,
          projectSlugs: ["garimpo"],
          missing: [],
        };
      }
      return {};
    });

    garimpo.register(
      control.ControlService,
      (method, request) => {
        if (method === "ListWorkers") {
          return {
            workers: [
              {
                id: 1n,
                name: "builder-01",
                status: types.WorkerStatus.ONLINE,
                os: types.WorkerOs.LINUX,
                arch: types.WorkerArch.X86_64,
                maxConcurrency: 8,
                paused: false,
                acceptingWork: true,
                lastHeartbeatAt: ts(1),
                createdAt: ts(1440),
              },
              {
                id: 2n,
                name: "builder-02",
                status: types.WorkerStatus.ONLINE,
                os: types.WorkerOs.LINUX,
                arch: types.WorkerArch.AARCH64,
                maxConcurrency: 8,
                paused: false,
                acceptingWork: true,
                lastHeartbeatAt: ts(2),
                createdAt: ts(1440),
              },
            ],
          };
        }
        if (method === "ListProjects") {
          return {
            projects: [
              {
                id: 1n,
                slug: "garimpo",
                githubOwner: "lorenzolfm",
                githubRepo: "garimpo",
                defaultBranch: "main",
                enabled: true,
                createdAt: ts(4320),
              },
              {
                id: 2n,
                slug: "homelab",
                githubOwner: "lorenzolfm",
                githubRepo: "homelab",
                defaultBranch: "main",
                enabled: true,
                createdAt: ts(4320),
              },
            ],
          };
        }
        if (method === "ListRuns") {
          const allRuns = [
            {
              id: 842n,
              projectId: 1n,
              triggerEvent: types.RunTriggerEvent.PUSH,
              refName: "refs/heads/main",
              headSha: "a1b2c3d4e5f6",
              state: types.RunState.RUNNING,
              createdAt: ts(6),
              startedAt: ts(5),
            },
            {
              id: 841n,
              projectId: 1n,
              triggerEvent: types.RunTriggerEvent.PUSH,
              refName: "refs/heads/main",
              headSha: "9f8e7d6c5b4a",
              state: types.RunState.FAILED,
              createdAt: ts(45),
              startedAt: ts(44),
              finishedAt: ts(40),
            },
            {
              id: 840n,
              projectId: 2n,
              triggerEvent: types.RunTriggerEvent.PUSH,
              refName: "refs/heads/main",
              headSha: "1234567890ab",
              state: types.RunState.SUCCEEDED,
              createdAt: ts(90),
              startedAt: ts(89),
              finishedAt: ts(85),
            },
          ];
          const filtered = request?.state
            ? allRuns.filter((run) => run.state === request.state)
            : allRuns;
          return { runs: filtered };
        }
        if (method === "ListInsights") {
          return {
            insights: [
              {
                id: 12n,
                projectId: 1n,
                metric: types.InsightMetric.RUN_DURATION_P95,
                title: "Flaky schedule test fails on leap-minute boundaries",
                action: "Pin clock in schedule test suite",
                baselineValue: 120,
                baselineSampleCount: 20,
                thresholdRatio: 0.2,
                reflectWindowDays: 7,
                reflectMinRuns: 5,
                lifecycle: { oneofKind: "open", open: {} },
                signalKind: types.InsightSignalKind.FUZZ,
                createdAt: ts(120),
                updatedAt: ts(30),
              },
              {
                id: 18n,
                projectId: 1n,
                metric: types.InsightMetric.RUN_DURATION_P50,
                title: "Frontend bundle grew by 42 KB after icon import",
                action: "Deduplicate lifecycle SVG paths",
                baselineValue: 90,
                baselineSampleCount: 15,
                thresholdRatio: 0.15,
                reflectWindowDays: 7,
                reflectMinRuns: 5,
                lifecycle: { oneofKind: "open", open: {} },
                signalKind: types.InsightSignalKind.MUTATION,
                createdAt: ts(180),
                updatedAt: ts(45),
              },
            ],
          };
        }
        return {};
      },
      "any",
    );

    garimpo.register(
      schedules.SchedulesService,
      (method) => {
        if (method === "ListSlots") {
          return {
            slots: [
              {
                publicId: "slot-1",
                projectPublicId: "proj-1",
                projectSlug: "garimpo",
                kind: schedules.BatchKind.FUZZ,
                capacityUnit: "builder-01",
                startsAt: tsFuture(180),
                endsAt: tsFuture(240),
                status: schedules.SlotStatus.SCHEDULED,
                hasCrashedJob: false,
                createdAt: ts(300),
              },
            ],
          };
        }
        return {};
      },
      "any",
    );
  });

  after(async () => {
    await garimpo?.stop();
  });

  it("keeps Inbox <=40px above the fold and Home balanced without overflow", async (t) => {
    if (!playwrightPython || !garimpo) {
      t.skip("Playwright browser runtime is unavailable in this environment");
      return;
    }

    const visualSystem = await garimpo.vite.ssrLoadModule("/src/lib/visual-system.ts");
    const shotDir = process.env.CAPTURE_SCREENSHOT_DIR
      ? path.resolve(process.env.CAPTURE_SCREENSHOT_DIR)
      : "";
    const { stdout } = await execFileAsync(
      playwrightPython,
      [
        "-c",
        PYTHON_DRIVER,
        garimpo.origin,
        token,
        chromePath,
        shotDir,
        JSON.stringify(visualSystem.VISUAL_VIEWPORTS),
      ],
      { encoding: "utf8", timeout: 60_000 },
    );
    const metrics = JSON.parse(stdout);
    const maxRowHeightAllowed = visualSystem.COMPACT_ROW_MAX_HEIGHT_PX + 0.5;

    for (const { name: vp } of visualSystem.VISUAL_VIEWPORTS) {
      const inbox = metrics[`inbox-${vp}`];
      assert.ok(inbox, `missing metrics for inbox-${vp}`);
      assert.equal(inbox.status, 200, `inbox-${vp} returned HTTP ${inbox.status}`);
      assert.deepEqual(inbox.pageErrors, [], `inbox-${vp} page errors`);
      assert.ok(
        inbox.scrollWidth <= inbox.clientWidth,
        `inbox-${vp} horizontal overflow: ${inbox.scrollWidth} > ${inbox.clientWidth}`,
      );
      assert.ok(
        inbox.headerHeight > 0 && inbox.headerHeight <= 96,
        `inbox-${vp} header should be compact single-line bar, got ${inbox.headerHeight}px`,
      );
      assert.ok(inbox.rowCount >= 4, `inbox-${vp} should render rows, got ${inbox.rowCount}`);
      assert.ok(
        inbox.firstRowTop !== null && inbox.firstRowTop < 320,
        `inbox-${vp} first row should start above 320px, got ${inbox.firstRowTop}px`,
      );
      const maxPx = visualSystem.COMPACT_ROW_MAX_HEIGHT_PX;
      assert.ok(
        inbox.maxRowHeight <= maxRowHeightAllowed,
        `inbox-${vp} collapsed desktop rows must be <= ${maxPx}px, got ${inbox.maxRowHeight}px`,
      );

      const home = metrics[`home-${vp}`];
      assert.ok(home, `missing metrics for home-${vp}`);
      assert.equal(home.status, 200, `home-${vp} returned HTTP ${home.status}`);
      assert.deepEqual(home.pageErrors, [], `home-${vp} page errors`);
      assert.ok(
        home.scrollWidth <= home.clientWidth,
        `home-${vp} horizontal overflow: ${home.scrollWidth} > ${home.clientWidth}`,
      );
      assert.ok(
        home.headerHeight > 0 && home.headerHeight <= 96,
        `home-${vp} header should be compact single-line bar, got ${home.headerHeight}px`,
      );
      assert.ok(
        home.cardCount >= 4,
        `home-${vp} should render briefing cards, got ${home.cardCount}`,
      );
    }
  });
});
