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
    const inboxProto = await garimpo.vite.ssrLoadModule("/src/lib/proto/garimpo/v1/inbox.ts");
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
      item: { kind: inboxProto.InboxKind.INSIGHT, id: "4" },
      title: "Disk usage at 94% on media",
      state: inboxProto.InboxState.SUGGESTED,
      grade: inboxProto.InboxGrade.HIGH,
      ruledGrade: inboxProto.InboxGrade.HIGH,
      reason: "Disk is almost full",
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
      item: { kind: inboxProto.InboxKind.INSIGHT, id: "1" },
      title: "TLS certificate for homelab expires in 18 hours",
      grade: inboxProto.InboxGrade.CRITICAL,
      ruledGrade: inboxProto.InboxGrade.CRITICAL,
      reason: "Certificate expires soon",
    });

    const reliabilityRows = [
      mkRow([
        mkMember({
          item: { kind: inboxProto.InboxKind.INSIGHT, id: "2" },
          title: "Disk usage at 94% on media",
          state: inboxProto.InboxState.SUGGESTED,
          grade: inboxProto.InboxGrade.HIGH,
          ruledGrade: inboxProto.InboxGrade.HIGH,
        }),
      ]),
      mkRow([
        mkMember({
          item: { kind: inboxProto.InboxKind.INSIGHT, id: "12" },
          title: "Flaky schedule test fails on leap-minute boundaries",
          state: inboxProto.InboxState.MEASURING,
          grade: inboxProto.InboxGrade.MEDIUM,
          ruledGrade: inboxProto.InboxGrade.MEDIUM,
          projectSlug: "garimpo",
        }),
      ]),
      mkRow([
        mkMember({
          item: { kind: inboxProto.InboxKind.INSIGHT, id: "3" },
          title: "Prometheus scrape latency above 2s on node-2",
          state: inboxProto.InboxState.FILED,
          grade: inboxProto.InboxGrade.MEDIUM,
          ruledGrade: inboxProto.InboxGrade.MEDIUM,
        }),
      ]),
    ];

    const performanceRows = [
      mkRow([
        mkMember({
          item: { kind: inboxProto.InboxKind.INSIGHT, id: "18" },
          title: "Frontend bundle grew by 42 KB after icon import",
          state: inboxProto.InboxState.SUGGESTED,
          grade: inboxProto.InboxGrade.LOW,
          ruledGrade: inboxProto.InboxGrade.LOW,
          projectSlug: "garimpo",
        }),
      ]),
    ];

    garimpo.register(inboxProto.LoopsService, (method) => {
      if (method === "GetInboxItem")
        return {
          member: mkMember({}),
          solutions: [{ title: "Repair disk" }],
          origin: inboxProto.InboxOrigin.RULES,
          start: { oneofKind: "ready", ready: { verb: inboxProto.InboxVerb.OPEN } },
        };
      if (method === "CountActNow") {
        return { problems: 1, isPartial: false };
      }
      if (method === "GetInboxSummary") {
        return {
          actNow: 1,
          needsYou: 5,
          pendingByKind: { insights: 5 },
          inFlight: 2,
          snoozed: 1,
          done: 14,
        };
      }
      if (method === "ListInbox") {
        return {
          actNow: [mkRow([criticalMember], { startedAt: ts(240) })],
          actNowTotal: 1,
          checks: [{ source: inboxProto.InboxCheckSource.INSIGHTS, checkedAt: ts(15) }],
          groups: [
            {
              key: "reliability",
              name: "Reliability",
              suggested: 1,
              inProgress: 2,
              newByDay: [0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1, 1],
              rowsTotal: 3,
              rows: reliabilityRows,
            },
            {
              key: "performance",
              name: "Performance",
              suggested: 0,
              inProgress: 0,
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

    const project = {
      id: 1n,
      slug: "garimpo",
      publicId: "019c1234-5678-7abc-8def-aaaaaaaaaaaa",
      githubOwner: "lorenzolfm",
      githubRepo: "garimpo",
      visibility: 2,
      mode: 1,
      defaultBranch: "main",
    };
    const runs = await garimpo.vite.ssrLoadModule("/src/lib/proto/garimpo/v1/runs.ts");
    const projects = await garimpo.vite.ssrLoadModule("/src/lib/proto/garimpo/v1/projects.ts");
    garimpo.register(projects.ProjectsService, () => ({ project, projects: [{ project }] }));
    garimpo.register(runs.RunsService, (name, request) => {
      if (name === "GetCrashReport") {
        return {
          project,
          artifact: { publicId: request.artifactPublicId },
          kind: 1,
          filename: "crash",
        };
      }
      return { project };
    });
    garimpo.register(
      control.ControlService,
      (method, request) => {
        if (method === "WatchRun" || method === "GetRun") {
          return {
            run: {
              id: 842n,
              projectId: 1n,
              state: types.RunState.RUNNING,
              triggerEvent: types.RunTriggerEvent.PUSH,
              createdAt: ts(6),
            },
            jobs: [
              {
                id: 12n,
                runId: 842n,
                name: "build",
                kind: types.JobKind.STEP,
                state: types.JobState.RUNNING,
                attempt: 1,
                startedAt: ts(5),
              },
            ],
          };
        }
        if (method === "StreamJobLogs") {
          return {
            chunk: {
              jobId: 12n,
              seq: 1n,
              stream: types.JobLogStream.STDOUT,
              data: Buffer.from("browser received live output\n"),
            },
          };
        }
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
                mode: 1,
                githubOwner: "lorenzolfm",
                githubRepo: "garimpo",
                defaultBranch: "main",
                enabled: true,
                createdAt: ts(4320),
              },
              {
                id: 2n,
                slug: "homelab",
                mode: 1,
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
          if (request.triggerEvent === types.RunTriggerEvent.IDLE) return {};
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
      true,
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
      true,
    );
  });

  after(async () => {
    await garimpo?.stop();
  });

  it("opens control pages and follows live logs with the visitor session", async (t) => {
    if (!playwrightPython || !garimpo) {
      t.skip("Playwright browser runtime is unavailable in this environment");
      return;
    }
    const driver = String.raw`
import sys
from playwright.sync_api import sync_playwright, expect

origin, token, chrome = sys.argv[1:]
with sync_playwright() as p:
    browser = p.chromium.launch(executable_path=chrome or None)
    page = browser.new_page()
    page.goto(origin + "/projects")
    assert page.url.startswith(origin + "/login")
    page.context.add_cookies([{"name": "garimpo_session", "value": token, "url": origin}])
    for path in [
        "/", "/inbox", "/inbox/checks", "/inbox/insight/4", "/machines", "/performance",
        "/projects", "/projects/garimpo", "/projects/garimpo/fuzzing", "/projects/garimpo/mutants",
        "/projects/garimpo/crashes/019c1234-5678-7abc-8def-0123456789ab",
        "/projects/garimpo/notifications", "/projects/garimpo/secrets",
        "/projects/garimpo/webhooks",
        "/schedule", "/runs", "/runs/842?job=12",
    ]:
        response = page.goto(origin + path, wait_until="domcontentloaded")
        assert response.ok and page.url == origin + path, (path, response.status, page.url)
    expect(page.get_by_text("browser received live output")).to_be_visible(timeout=10000)
    browser.close()
`;
    await execFileAsync(playwrightPython, ["-c", driver, garimpo.origin, token, chromePath], {
      timeout: 90000,
    });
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

const ADMIN_FOCUS_DRIVER = String.raw`
import sys
from playwright.sync_api import expect, sync_playwright

origin, token, chrome_path = sys.argv[1:]
with sync_playwright() as p:
    browser = p.chromium.launch(executable_path=chrome_path or None)
    try:
        page = browser.new_page(viewport={"width": 390, "height": 844})
        page.context.add_cookies([{"name": "garimpo_session", "value": token, "url": origin}])
        page.add_init_script("delete window.PublicKeyCredential")
        page.goto(origin + "/admin/totp", wait_until="networkidle")
        page.locator("#startTotpEnrollment").click()
        page.locator("#confirmPassword").fill("test")
        page.locator("#totpCode").fill("123456")
        page.locator('form[action="?/confirm"] button[type=submit]').click()
        expect(page.locator("#copyRecoveryCodes")).to_be_focused()

        page.goto(origin + "/admin/passkeys")
        expect(page.get_by_text("WebAuthn passkeys are not supported")).to_be_visible()
        for key, target in [("B", "C"), ("C", "A"), ("A", None)]:
            page.get_by_role("button", name="Remove passkey " + key).click()
            page.locator("input[name=password]").fill("test")
            page.locator("input[name=secondFactorCode]").fill("123456")
            page.get_by_role("button", name="Confirm removal").click()
            if target:
                expect(page.get_by_role("button", name="Remove passkey " + target)).to_be_focused()
            else:
                expect(page.get_by_text("Passkey removed.", exact=True)).to_be_focused()

        page.goto(origin + "/admin/totp", wait_until="networkidle")
        page.locator("#removePassword").fill("test")
        page.locator("#removeSecondFactorCode").fill("123456")
        page.get_by_role("button", name="Remove TOTP").click()
        expect(page.locator("#startTotpEnrollment")).to_be_focused()

        page.goto(origin + "/admin/permissions", wait_until="networkidle")
        trigger = page.locator("#revoke-perm-1")
        trigger.evaluate("button => button.click()")
        page.get_by_role("button", name="Cancel", exact=True).click()
        expect(trigger).to_be_focused()
        for index, target in [(1, "#revoke-perm-2"), (2, "#revoke-perm-0"), (0, "#rpc-method")]:
            page.locator("#target-admin-id").focus()
            page.locator(f"#revoke-perm-{index}").evaluate("button => button.click()")
            page.get_by_role("dialog").locator("input[type=password]").fill("test")
            page.get_by_role("button", name="Revoke permission", exact=True).click()
            expect(page.locator(target)).to_be_focused()

        page.locator('[title="Custom date"]').click()
        expiry = page.locator("#custom-expiry")
        expect(expiry).to_have_attribute("aria-invalid", "true")
        expect(expiry).to_have_attribute("aria-describedby", "custom-expiry-feedback")
        expect(page.locator("#custom-expiry-feedback")).to_have_attribute("role", "alert")
    finally:
        browser.close()
`;

it("moves focus after admin actions even without WebAuthn or a focused trigger", async (t) => {
  if (!playwrightPython) {
    t.skip("Playwright browser runtime is unavailable in this environment");
    return;
  }
  const app = await startFakeGarimpo();
  try {
    const { AdminService } = await app.vite.ssrLoadModule(
      "/src/lib/proto/garimpo/admin/v1/admin.ts",
    );
    const { LoopsService } = await app.vite.ssrLoadModule("/src/lib/proto/garimpo/v1/inbox.ts");
    const publicId = "019343c3-40f2-7c92-bb16-ec60c384e04e";
    let totpEnabled = false;
    let passkeys = ["A", "B", "C"].map((name) => ({ name, credentialId: Buffer.from(name) }));
    const methods = ["ListPermissions", "ListCrons", "SetCronEnabled"];
    const revoked = new Set();
    app.register(LoopsService, () => ({ pendingByKind: {} }));
    app.register(AdminService, (name, request) => {
      switch (name) {
        case "WhoAmI":
          return { publicId, totpEnabled };
        case "EnrolTotp":
          return { otpauthUri: "otpauth://totp/Test?secret=ABCDEF" };
        case "ConfirmTotp":
          totpEnabled = true;
          return { recoveryCodes: ["test-code"] };
        case "RemoveTotp":
          totpEnabled = false;
          return {};
        case "ListPasskeys":
          return { passkeys };
        case "RemovePasskey":
          passkeys = passkeys.filter((key) => !key.credentialId.equals(request.credentialId));
          return {};
        case "ListPermissions":
          return {
            permissions: methods.map((rpc) => {
              const method = "/garimpo.admin.v1.AdminService/" + rpc;
              return {
                method,
                granter: { oneofKind: "atCreation", atCreation: {} },
                revocation: revoked.has(method) ? { by: publicId } : undefined,
              };
            }),
          };
        case "RevokePermission":
          revoked.add(request.method);
          return {};
        default:
          assert.fail(`Unexpected admin method ${name}`);
      }
    });
    await execFileAsync(
      playwrightPython,
      ["-c", ADMIN_FOCUS_DRIVER, app.origin, token, chromePath],
      {
        timeout: 60_000,
      },
    );
  } finally {
    await app.stop();
  }
});
