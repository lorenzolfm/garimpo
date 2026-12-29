import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, beforeEach, describe, it } from "node:test";
import { status } from "@grpc/grpc-js";
import { refused, startFakeGarimpo, token } from "./fake-garimpo.js";

const projectId = "01900000-0000-7000-8000-000000000001";
const loopId = "01900000-0000-7000-8000-000000000002";
const suggestionId = "01900000-0000-7000-8000-000000000003";
const issueUrl = "https://github.com/acme/elo/issues/7";
const suggestionPath = `/inbox/suggestion/${suggestionId}`;
const screensPath = `/suggestions/${suggestionId}/screens`;
const at = { seconds: 1_790_000_000n, nanos: 0 };

/** @type {Awaited<ReturnType<typeof startFakeGarimpo>>} */
let app;
/** @type {typeof import("../src/lib/loops")} */
let lib;
/** @type {typeof import("../src/lib/list-focus")} */
let listFocus;
/** @type {typeof import("../src/lib/components/loops/loop-ui")} */
let loopUi;
/** @type {typeof import("../src/lib/proto/garimpo/v1/loops")} */
let proto;
/** @type {typeof import("../src/lib/proto/garimpo/v1/analyses")} */
let analyses;
/** @type {{ method: string; request: any }[]} */
let calls;
/** @type {import("../src/lib/proto/garimpo/v1/loops").GetSuggestionResponse} */
let detail;
/** @type {import("../src/lib/proto/garimpo/v1/loops").Loop[]} */
let loops;
/** @type {import("../src/lib/proto/garimpo/v1/loops").LoopTemplate[]} */
let templates;
/** @type {import("../src/lib/proto/garimpo/v1/loops").ContextItem[]} */
let contextItems;
/** @type {{ code: number; message: string } | null} */
let refusal;

before(async () => {
  app = await startFakeGarimpo();
  const { register, vite } = app;
  const { AdminService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/admin/v1/admin.ts");
  proto = /** @type {typeof proto} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/loops.ts")
  );
  analyses = /** @type {typeof analyses} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/analyses.ts")
  );
  lib = /** @type {typeof lib} */ (await vite.ssrLoadModule("/src/lib/loops.ts"));
  listFocus = /** @type {typeof listFocus} */ (await vite.ssrLoadModule("/src/lib/list-focus.ts"));
  loopUi = /** @type {typeof loopUi} */ (
    await vite.ssrLoadModule("/src/lib/components/loops/loop-ui.ts")
  );
  register(AdminService, () => ({ publicId: "admin", totpEnabled: true }));
  const { RunsService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/runs.ts");
  const project = {
    id: 7n,
    publicId: projectId,
    slug: "elo",
    githubOwner: "acme",
    githubRepo: "elo",
    githubRepoId: 90256n,
    installationId: 42n,
    defaultBranch: "main",
    visibility: 2,
    enabled: true,
    createdAt: at,
    updatedAt: at,
    mode: 1,
  };
  register(RunsService, () => ({ project }), false);
  register(proto.LoopsService, (method, request) => {
    if (method === "CountActNow") return {};
    if (method === "GetInboxSummary") return { pendingByKind: {} };
    calls.push({ method, request });
    if (refusal && !method.startsWith("Get") && !method.startsWith("List")) {
      throw refused(refusal);
    }
    switch (method) {
      case "GetLoop":
        return {
          projectSlug: "elo",
          loop: loops[0],
          runs: loops[0].lastRun ? [loops[0].lastRun] : [],
          suggestions: detail.item?.suggestion ? [detail.item.suggestion] : [],
          template: loops[0].settings?.template
            ? templates.find(
                (candidate) => candidate.settings?.template === loops[0].settings?.template,
              )
            : undefined,
        };
      case "GetProjectLoops":
        return { projectPublicId: projectId, loops, templates, context: contextItems };
      case "GetSuggestion":
        return detail;
      case "GetInboxItem":
        return inboxItem();
      case "CreateLoop":
        return { loopPublicId: loopId };
      case "GetDesignScreen":
        return { imageWebp: new Uint8Array([82, 73, 70, 70]) };
      default:
        return {};
    }
  });
});

after(async () => {
  await app.stop();
});

/** @param {string} issueBody */
function option(issueBody) {
  return analyses.SuggestionOption.create({
    title: "Fake the clock",
    summary: "Stop reading the time.",
    impact: "No reruns.",
    scope: "One file.",
    risk: "Little.",
    riskLevel: analyses.SuggestionLevel.LOW,
    issueTitle: "The clock test is flaky",
    issueBody,
  });
}

function inboxItem() {
  const suggestion = detail.item?.suggestion;
  assert.ok(suggestion);
  const isNew = suggestion.state === proto.SuggestionState.NEW;
  const item = { kind: proto.InboxKind.SUGGESTION, id: suggestionId };
  const solutions = detail.options.map(({ title, summary, issueTitle, issueBody }, option) => ({
    option,
    title,
    summary,
    impact: { level: analyses.SuggestionLevel.HIGH, note: "No reruns." },
    text: { title: issueTitle, body: issueBody },
  }));
  solutions.unshift(...solutions.splice(detail.recommendedOption, 1));
  return {
    member: {
      item,
      title: suggestion.title,
      projectSlug: "elo",
      loopName: "Tests",
      state: isNew ? proto.InboxState.SUGGESTED : proto.InboxState.FILED,
      grade: proto.InboxGrade.MEDIUM,
      ruledGrade: proto.InboxGrade.MEDIUM,
      reason: "it helps a lot.",
      startedAt: at,
      changedAt: at,
    },
    goal: "Tests",
    claims: [{ text: suggestion.problem }],
    sources: [{ id: "run1", label: "Run 42", text: "It failed.", url: "/runs/42", at }],
    solutions,
    recommendedOption: detail.recommendedOption,
    chosenOption: detail.chosenOption,
    origin: proto.InboxOrigin.LOOP,
    start: isNew
      ? {
          oneofKind: "ready",
          ready: {
            verb: proto.InboxVerb.OPEN,
            repository: "acme/elo",
            labels: ["garimpo-loop"],
            ending: detail.issueFooter,
            warning: detail.startWasInterrupted ? "An earlier start didn't finish." : "",
          },
        }
      : { oneofKind: "blockedReason", blockedReason: "It is started." },
    activity: "The loop suggested it.",
    events: [{ at, title: "The loop suggested it" }],
  };
}

beforeEach(() => {
  calls = [];
  refusal = null;
  contextItems = [];
  const suggestion = proto.Suggestion.create({
    publicId: suggestionId,
    title: "The clock test is flaky",
    problem: "It fails <b>once</b> a week.",
    impact: analyses.SuggestionLevel.HIGH,
    state: proto.SuggestionState.NEW,
    createdAt: at,
    stateChangedAt: at,
  });
  const item = { suggestion, loopPublicId: loopId, loopName: "Tests", projectSlug: "elo" };
  detail = proto.GetSuggestionResponse.create({
    item,
    options: [option("Body one"), option("Body two")],
    recommendedOption: 1,
    runs: [{ note: "It failed.", runId: 42n, state: 4, refName: "main", headSha: "a".repeat(40) }],
    events: [{ state: proto.SuggestionState.NEW, at }],
    issueFooter: "Started by a person.",
    repository: "acme/elo",
    canFile: true,
  });
  const template = (
    /** @type {string} */ slug,
    /** @type {string} */ name,
    /** @type {number} */ area,
    /** @type {number} */ pages,
  ) =>
    proto.LoopTemplate.create({
      area,
      purpose: `Purpose of ${name}.`,
      evidence: "Cite the page.",
      pages,
      settings: {
        name,
        objective: `Objective of ${name}.`,
        cadence: proto.LoopCadence.WEEKLY,
        runsPerWeekMax: 2,
        tokensPerWeekMax: 5_000_000n,
        template: slug,
      },
    });
  const { LoopTemplateArea: Area, LoopTemplatePages: Pages } = proto;
  templates = [
    template("better-page", "Better page", Area.PRODUCT, Pages.REDESIGNED),
    template("competitor-parity", "Parity", Area.GROWTH, Pages.NEEDED_WITH_COMPETITORS),
    template("ci-speed", "CI speed", Area.ENGINEERING, Pages.UNUSED),
  ];
  loops = [
    proto.Loop.create({
      publicId: loopId,
      settings: {
        name: "Tests",
        objective: "Trust the tests.",
        cadence: proto.LoopCadence.WEEKLY,
        reads: [proto.LoopRead.RUNS],
        runsPerWeekMax: 3,
        tokensPerWeekMax: 5_000_000n,
      },
      use: { runs: 1, tokens: 1_200_000n, costMicrousd: 1_500_000n },
      lastRun: {
        publicId: loopId,
        trigger: analyses.AnalysisTrigger.CADENCE,
        state: analyses.AnalysisState.COMPLETED,
        inputTokens: 1_000_000n,
        outputTokens: 200_000n,
        costMicrousd: 1_500_000n,
        requestedAt: at,
        finishedAt: at,
        rejections: [
          {
            item: analyses.AnalysisItem.SUGGESTION,
            title: "A feeling",
            reason: analyses.AnalysisRejectionReason.CITES_NOTHING,
          },
        ],
      },
      newSuggestions: 1,
    }),
  ];
});

/** @param {string} path */
const page = (path) => app.page(path);

/**
 * @param {string} path
 * @param {[string, string][]} fields
 */
const submit = (path, fields) => app.submit(path, fields);

/** @param {string} method */
function requestOf(method) {
  return calls.find((call) => call.method === method)?.request;
}

describe("suggestion", () => {
  it("puts the recommended option first and shows the text that Start files", async () => {
    const { body } = await page(suggestionPath);
    const first = body.indexOf('id="solution-1"');
    const second = body.indexOf('id="solution-2"');
    assert.ok(first > 0 && second > first);
    const recommended = body.slice(first, second);
    assert.match(recommended, /name="option"[^>]*value="1"/);
    assert.match(recommended, /name="body"[^>]*value="Body two"/);
    assert.match(body.slice(second), /name="body"[^>]*value="Body one"/);
    assert.match(body, /href="\/runs\/42"/);
    assert.match(body, /It fails &lt;b>once/);
    assert.doesNotMatch(body, /lune start/);
  });

  it("files exactly the text that the person sends", async () => {
    const { status: code, body } = await submit(`${suggestionPath}?/start`, [
      ["option", "0"],
      ["title", "Mine"],
      ["body", " Edited\n\n- `x` "],
    ]);
    assert.equal(code, 200);
    assert.match(body, /The issue is filed/);
    const { item, option: chosen, text } = requestOf("StartInboxItem");
    assert.deepEqual([item.kind, item.id], [proto.InboxKind.SUGGESTION, suggestionId]);
    assert.deepEqual([chosen, text.title, text.body], [0, "Mine", " Edited\n\n- `x` "]);
  });

  it("keeps the address of an issue that wasn't recorded in front of the person", async () => {
    refusal = { code: status.ABORTED, message: `GitHub has the issue: ${issueUrl}` };
    const sent = await submit(`${suggestionPath}?/start`, [
      ["option", "0"],
      ["title", "Mine"],
      ["body", "Edited"],
    ]);
    assert.equal(sent.status, 409);
    assert.ok(sent.body.includes(issueUrl));
  });

  it("offers the ship command once started and a reflection once merged", async () => {
    assert.ok(detail.item?.suggestion);
    const { suggestion } = detail.item;
    Object.assign(suggestion, { state: proto.SuggestionState.STARTED, issueNumber: 7, issueUrl });
    detail.chosenOption = 0;
    const started = (await page(suggestionPath)).body;
    assert.ok(started.includes(`lune start --ship ${issueUrl}`));
    assert.match(started, /You can't start it: It is started\./);
    assert.doesNotMatch(started, /aria-label="Start solution|\?\/reflect/);
    suggestion.state = proto.SuggestionState.MERGED;
    suggestion.pullRequestNumber = 8;
    suggestion.pullRequestUrl = "https://github.com/acme/elo/pull/8";
    assert.match((await page(suggestionPath)).body, /Did it work\?/);
    await submit(`${suggestionPath}?/reflect`, [
      ["outcome", "worked"],
      ["note", ""],
    ]);
    const reflected = requestOf("ReflectSuggestion");
    assert.deepEqual(
      [reflected.outcome, reflected.note],
      [proto.SuggestionOutcome.WORKED, undefined],
    );
  });

  it("warns when an earlier start may have left an issue", async () => {
    detail.startWasInterrupted = true;
    assert.match((await page(suggestionPath)).body, /An earlier start didn't finish/);
  });

  it("chooses options by number", () => {
    assert.deepEqual(
      ["1", "2", "3", "a"].map((key) => lib.optionOfKey(key, 2)),
      [0, 1, null, null],
    );
  });

  it("puts only a plain address in the command to copy", () => {
    for (const bad of [
      "https://a/1; rm x",
      "https://a/$(x)",
      "javascript:alert(1)",
      "https://a'",
    ]) {
      assert.throws(() => lib.shipCommand(bad), /plain characters/);
    }
  });
});

const pageEvidence = () => ({
  url: "https://shop.example/checkout",
  label: "Checkout",
  isCompetitor: false,
  note: "The total <b>hides</b>.",
  screen: {
    publicId: "01900000-0000-7000-8000-000000000041",
    viewport: analyses.DesignViewport.MOBILE,
    width: 390,
    height: 844,
  },
  capturedAt: at,
  item: { area: "accessibility", element: "<p.hint>", detail: "has a contrast of 2:1" },
  measure: { name: "lcp_ms", value: 4200 },
});

describe("evidence of a template", () => {
  it("shows each page with its element, its number and a way to redraw it", async () => {
    const theirs = { ...pageEvidence(), url: "https://rival.example/", isCompetitor: true };
    detail.pages = [pageEvidence(), theirs];
    detail.comparison = [{ aspect: "Guest checkout", ours: "Not shown", theirs: "Yes" }];
    const { status: code, body } = await page(suggestionPath);
    assert.equal(code, 200);
    assert.ok(body.includes(`src="${screensPath}/${detail.pages[0].screen?.publicId}"`));
    assert.match(body, /&lt;p\.hint>/);
    assert.match(body, /The total &lt;b>hides/);
    assert.match(body, /Largest contentful paint: 4,200 ms/);
    assert.match(body, /Competitor</);
    assert.match(body, /<th scope="row"[^>]*>\s*Guest checkout/);
    const links = body.match(/href="[^"]*template=better-page[^"]*"/g) ?? [];
    assert.equal(links.length, 1);
    const href = links[0].slice(6, -1).replaceAll("&amp;", "&");
    const redraw = (await page(href)).body;
    assert.match(redraw, /name="page_url"[^>]*value="https:\/\/shop\.example\/checkout"/);
    assert.match(redraw, /Solve this: The clock test is flaky/);
  });

  it("refuses a page whose address isn't http(s)", async () => {
    detail.pages = [{ ...pageEvidence(), url: "javascript:alert(1)" }];
    assert.notEqual((await page(suggestionPath)).status, 200);
  });

  it("draws the points of a signal and lists them", async () => {
    const points = [1, 2, 3, 9].map((step) => ({
      unixSeconds: 1_790_000_000n + BigInt(step * 60),
      value: step / 2,
    }));
    detail.signals = [
      proto.SuggestionSignal.create({ note: "Orders fall.", query: "up", measure: "max", points }),
    ];
    const { body } = await page(suggestionPath);
    assert.match(body, /aria-label="Chart of Orders fall\.: from 0\.5 to 4\.5, 4 points/);
    assert.match(body, /Values of Orders fall/);
    const view = points.map(({ unixSeconds, value }) => ({
      at: new Date(Number(unixSeconds) * 1_000).toISOString(),
      value,
    }));
    const chart = lib.chartOf(view, 80, 90);
    assert.equal(chart?.path, "M0.0 80.0L10.0 70.0L20.0 60.0M80.0 0.0");
    assert.deepEqual([chart?.low, chart?.high, chart?.zeroY], [0, 4.5, 90]);
    assert.equal(chart?.lineY, null);
    const above = lib.chartOf(view, 80, 90, 9);
    assert.deepEqual([above?.high, above?.lineY], [9, 0], "a line above the points is in view");
    const below = lib.chartOf(
      view.map((point) => ({ ...point, value: -point.value })),
      80,
      90,
    );
    assert.equal(below?.zeroY, 0);
    assert.equal(lib.chartOf(view.slice(1, 2), 80, 90), null);
  });

  it("scrubs charts by pointer and keyboard and renders single-point series", async () => {
    const placed = [{ x: 0 }, { x: 200 }, { x: 400 }, { x: 600 }];
    assert.equal(lib.nearestChartPointIndex(placed, 10, 10, 0, 600), null);
    assert.equal(lib.nearestChartPointIndex(placed, 10, 10, -5, 600), null);
    assert.equal(lib.nearestChartPointIndex([], 10, 0, 100, 600), null);
    assert.equal(lib.nearestChartPointIndex(placed, 10, 10, 300, 600), 0);
    assert.equal(lib.nearestChartPointIndex(placed, 110, 10, 300, 600), 1);
    assert.equal(lib.nearestChartPointIndex(placed, 310, 10, 300, 600), 3);
    assert.equal(
      lib.nearestChartPointIndex([{ x: Number.NaN }, { x: 200 }, { x: 400 }], 110, 10, 300, 600),
      1,
    );
    assert.equal(
      lib.nearestChartPointIndex([{ x: Number.NaN }, { x: Number.NaN }], 110, 10, 300, 600),
      null,
    );
    assert.equal(lib.nearestChartPointIndex(placed, 1e308, -1e308, 1e-10, 600), null);

    assert.equal(lib.stepChartPointIndex("ArrowLeft", 3, 4), 2);
    assert.equal(lib.stepChartPointIndex("ArrowLeft", 0, 4), 0);
    assert.equal(lib.stepChartPointIndex("ArrowDown", 3, 4), 2);
    assert.equal(lib.stepChartPointIndex("ArrowRight", 0, 4), 1);
    assert.equal(lib.stepChartPointIndex("ArrowRight", 3, 4), 3);
    assert.equal(lib.stepChartPointIndex("ArrowUp", 0, 4), 1);
    assert.equal(lib.stepChartPointIndex("PageUp", 2, 21), 4);
    assert.equal(lib.stepChartPointIndex("PageDown", 4, 21), 2);
    assert.equal(lib.stepChartPointIndex("Home", 2, 4), 0);
    assert.equal(lib.stepChartPointIndex("End", 1, 4), 3);
    assert.equal(lib.stepChartPointIndex("Tab", 1, 4), null);
    assert.equal(lib.stepChartPointIndex("ArrowLeft", 0, 0), null);
    assert.equal(lib.stepChartPointIndex("ArrowLeft", Number.NaN, 4), null);
    assert.equal(lib.stepChartPointIndex("ArrowLeft", 1.5, 4), null);
    assert.equal(lib.stepChartPointIndex("ArrowLeft", 1, 4.5), null);

    assert.deepEqual(
      lib.formatChartAxisBounds("2026-12-27T08:00:00Z", "2026-12-27T14:00:00Z", "UTC"),
      ["08:00", "14:00"],
    );
    assert.deepEqual(
      lib.formatChartAxisBounds("2026-12-27T08:00:15Z", "2026-12-27T08:00:45Z", "UTC"),
      ["08:00:15", "08:00:45"],
    );
    assert.deepEqual(
      lib.formatChartAxisBounds("2026-12-26T08:00:00Z", "2026-12-27T14:00:00Z", "UTC"),
      ["12-26 08:00", "12-27 14:00"],
    );
    assert.deepEqual(
      lib.formatChartAxisBounds("2025-12-31T23:00:00Z", "2026-01-01T01:00:00Z", "UTC"),
      ["2025-12-31 23:00", "2026-01-01 01:00"],
    );
    assert.deepEqual(lib.formatChartAxisBounds("invalid", "2026-12-27T14:00:00Z", "UTC"), [
      "—",
      "2026-12-27 14:00",
    ]);

    const { render } = await app.vite.ssrLoadModule("svelte/server");
    const SignalChart = (
      await app.vite.ssrLoadModule("/src/lib/components/loops/SignalChart.svelte")
    ).default;

    const multi = render(SignalChart, {
      props: {
        label: "p95 latency",
        points: [
          { at: "2026-12-27T08:00:00Z", value: 225 },
          { at: "2026-12-27T11:00:00Z", value: 310 },
          { at: "2026-12-27T14:00:00Z", value: 412 },
        ],
        line: { label: "Baseline", value: 280 },
      },
    });
    assert.match(multi.body, /role="slider"/);
    assert.match(multi.body, /tabindex="0"/);
    assert.match(multi.body, /touch-none/);
    assert.match(multi.body, /cursor-crosshair/);
    assert.match(multi.body, /aria-valuemin="1"/);
    assert.match(multi.body, /aria-valuemax="3"/);
    assert.match(multi.body, /aria-valuenow="3"/);
    assert.match(multi.body, /aria-valuetext="412 at 2026-12-27 14:00:00 UTC, point 3 of 3"/);
    assert.doesNotMatch(multi.body, /aria-live=/);
    assert.match(multi.body, /<time datetime="2026-12-27T08:00:00Z"[^>]*>08:00<\/time>/);
    assert.match(multi.body, /<time datetime="2026-12-27T14:00:00Z"[^>]*>14:00<\/time>/);
    assert.match(multi.body, /<summary[^>]*min-h-7[^>]*>\s*Values \(3\)\s*<\/summary>/);
    assert.match(
      multi.body,
      /tabindex="0"[^>]*role="region"[^>]*aria-label="Values of p95 latency"/,
    );
    assert.match(multi.body, /sticky top-0/);

    const badTime = render(SignalChart, {
      props: {
        label: "bad timestamps",
        points: [
          { at: "invalid", value: 10 },
          { at: "2026-12-27T14:00:00Z", value: 20 },
        ],
      },
    });
    assert.doesNotMatch(badTime.body, /<time datetime="invalid"/);
    assert.match(badTime.body, /<span>—<\/span>/);

    const single = render(SignalChart, {
      props: {
        label: "single sample",
        points: [{ at: "2026-12-27T14:00:00Z", value: 412 }],
        line: { label: "Baseline", value: 280 },
      },
    });
    assert.match(single.body, /<figure/);
    assert.match(single.body, />412</);
    assert.match(single.body, /2026-12-27 14:00:00 UTC/);
    assert.match(single.body, /Baseline \(280\)/);
    assert.match(single.body, /Values \(1\)/);

    const empty = render(SignalChart, {
      props: { label: "empty series", points: [] },
    });
    assert.doesNotMatch(empty.body, /<figure/);
  });
});

const versionIds = ["01900000-0000-7000-8000-000000000011", "01900000-0000-7000-8000-000000000012"];
const screenId = "01900000-0000-7000-8000-000000000021";
const commentId = "01900000-0000-7000-8000-000000000031";

function designed() {
  const screens = [
    { publicId: screenId, viewport: analyses.DesignViewport.DESKTOP, width: 1280, height: 900 },
  ];
  detail.runs = [];
  detail.design = proto.Design.create({
    pageUrl: "https://shop.example/pans",
    capturedAt: at,
    system: {
      colors: [{ value: "#0050c8", uses: 9 }],
      inconsistencies: ["The page draws a button in 4 ways."],
    },
    screens,
    versions: versionIds.map((publicId, option) => ({
      publicId,
      option,
      number: 1,
      rationale: "The price comes first.",
      improves: [proto.DesignGoal.CONVERSION],
      html: '<h1 title="x">R$ 90</h1>',
      css: "h1 { color: #0050c8 }",
      accessible: option === 0,
      findings:
        option === 0
          ? []
          : [
              {
                check: proto.DesignCheck.CONTRAST,
                blocks: true,
                viewport: analyses.DesignViewport.MOBILE,
                element: "<p.price>",
                detail: "has a contrast of 2:1",
              },
            ],
      screens,
      comments: [
        {
          publicId: commentId,
          viewport: analyses.DesignViewport.DESKTOP,
          region: { left: 100, top: 0, width: 200, height: 50 },
          body: "Bigger",
        },
      ],
      issueTitle: `Design ${option}`,
      issueBody: `Body of design ${option}`,
      createdAt: at,
    })),
    versionsPerOptionMax: 8,
  });
  return detail.design;
}

describe("design canvas", () => {
  it("shows the page and each version in a frame that can't run or reach anything", async () => {
    designed();
    detail.recommendedOption = 0;
    const { status: code, body } = await page(suggestionPath);
    assert.equal(code, 200);
    assert.ok(body.includes(`src="${screensPath}/${screenId}"`));
    const frames = body.match(/<iframe.*?><\/iframe>/gs) ?? [];
    assert.equal(frames.length, 2);
    for (const frame of frames) {
      assert.match(frame, /sandbox=""/);
      assert.match(frame, /\sinert/);
      assert.match(frame, /default-src 'none'/);
      assert.doesNotMatch(frame, /allow-/);
    }
    assert.match(body, /4 ways/);
    assert.match(body, /name="body"[^>]*value="Body of design 0"/);
    assert.match(body, new RegExp(`name="version"[^>]*value="${versionIds[0]}"`));
  });

  it("offers no start for an option whose versions all fail the checks", async () => {
    designed();
    detail.recommendedOption = 1;
    const { body } = await page(suggestionPath);
    assert.match(body, /No version of this design passes the checks/);
    const starts = body.match(/<button[^>]*aria-label="Start solution[^>]*>/g) ?? [];
    assert.deepEqual(
      starts.map((button) => /\sdisabled(?=[\s>=])/.test(button)),
      [true, false],
    );
  });

  it("files the picked version", async () => {
    designed();
    const fields = /** @type {[string, string][]} */ ([
      ["option", "0"],
      ["version", versionIds[0]],
      ["title", "Mine"],
      ["body", "Edited"],
    ]);
    assert.equal((await submit(`${suggestionPath}?/start`, fields)).status, 200);
    assert.equal(requestOf("StartInboxItem").designVersionPublicId, versionIds[0]);
    fields[1][1] = "nope";
    assert.equal((await submit(`${suggestionPath}?/start`, fields)).status, 400);
  });

  it("comments on a region, on the page, and refuses what isn't a region", async () => {
    designed();
    const comment = (/** @type {string} */ version, /** @type {string} */ region) =>
      submit(`${suggestionPath}?/comment`, [
        ["version", version],
        ["viewport", "mobile"],
        ["region", region],
        ["comment", " Bigger "],
      ]);
    assert.equal((await comment(versionIds[0], "100,0,200,50")).status, 200);
    const marked = requestOf("CommentOnDesign");
    assert.deepEqual(
      [marked.versionPublicId, marked.viewport, marked.body],
      [versionIds[0], analyses.DesignViewport.MOBILE, "Bigger"],
    );
    assert.deepEqual(marked.region, {
      left: 100,
      top: 0,
      width: 200,
      height: 50,
    });
    calls = [];
    await comment("", "");
    const whole = requestOf("CommentOnDesign");
    assert.deepEqual([whole.versionPublicId, whole.region], [undefined, undefined]);
    calls = [];
    for (const [version, region] of [
      [versionIds[0], "1,2,3"],
      [versionIds[0], "-1,0,10,10"],
      ["x", ""],
    ]) {
      assert.equal((await comment(version, region)).status, 400);
    }
    assert.equal(requestOf("CommentOnDesign"), undefined);
  });

  it("asks for a revision and removes a comment", async () => {
    const design = designed();
    await submit(`${suggestionPath}?/revise`, [["version", versionIds[1]]]);
    assert.equal(requestOf("ReviseDesign").versionPublicId, versionIds[1]);
    await submit(`${suggestionPath}?/uncomment`, [["comment", commentId]]);
    assert.equal(requestOf("RemoveDesignComment").commentPublicId, commentId);
    design.revision = proto.LoopRun.create({
      publicId: loopId,
      trigger: analyses.AnalysisTrigger.MANUAL,
      state: analyses.AnalysisState.QUEUED,
    });
    design.revisedVersionPublicId = versionIds[1];
    assert.match((await page(suggestionPath)).body, /waits for an analyst runner with a browser/);
  });

  it("serves a screen as an image and nothing else", async () => {
    const path = `${app.origin}${screensPath}/${screenId}`;
    const response = await fetch(path, { headers: { cookie: `garimpo_session=${token}` } });
    assert.equal(response.headers.get("content-type"), "image/webp");
    assert.equal(response.headers.get("x-content-type-options"), "nosniff");
    assert.equal((await response.arrayBuffer()).byteLength, 4);
    assert.equal((await fetch(path, { redirect: "manual" })).status, 303);
  });
});

describe("loop templates", () => {
  it("groups them by area and opens the form of the chosen one", async () => {
    const gallery = (await page("/projects/elo/loops")).body;
    for (const text of ["Product", "Growth", "Engineering", "Purpose of Parity."]) {
      assert.ok(gallery.includes(text), text);
    }
    assert.match(gallery, /href="\?template=ci-speed#new-loop"/);
    assert.doesNotMatch(gallery, /name="objective"/);
    const parity = (await page("/projects/elo/loops?template=competitor-parity")).body;
    assert.match(parity, /type="hidden"[^>]*name="template"[^>]*value="competitor-parity"/);
    assert.match(parity, /type="hidden"[^>]*name="own_pages"/);
    assert.match(parity, /type="hidden"[^>]*name="competitor_pages"/);
    assert.match(
      parity,
      /<input[^>]*required[^>]*placeholder="https:\/\/shop\.example\/"[^>]*type="url"/,
    );
    assert.match(
      parity,
      /<input[^>]*required[^>]*placeholder="https:\/\/rival\.example\/"[^>]*type="url"/,
    );
    assert.match(parity, /0 \/ 8/);
    assert.match(parity, /5M tokens\/week/);
    assert.doesNotMatch(parity, /name="page_url"/);
    const speed = (await page("/projects/elo/loops?template=ci-speed")).body;
    assert.doesNotMatch(speed, /name="(?:own_pages|competitor_pages|page_url)"/);
    const own = (await page("/projects/elo/loops?template=own")).body;
    assert.match(own, /name="own_pages"/);
    assert.match(own, /name="page_url"/);
    assert.doesNotMatch(own, /name="template"/);
    const unknown = (await page("/projects/elo/loops?template=nope")).body;
    assert.match(unknown, /Purpose of Parity/);
  });

  it("creates a loop with its template and its pages", async () => {
    const fields = /** @type {[string, string][]} */ ([
      ["template", "competitor-parity"],
      ["name", "Parity"],
      ["objective", "Know the gaps."],
      ["cadence", "weekly"],
      ["runs_per_week_max", "1"],
      ["tokens_per_week_max", "5000000"],
      ["own_pages", "https://shop.example/ | Home\r\n\r\nhttps://shop.example/cart/\r\n"],
      ["competitor_pages", "https://rival.example/ | Rival | home"],
    ]);
    const { result } = await fetchProjectAction("create", fields);
    assert.equal(result.type, "redirect");
    const { settings } = requestOf("CreateLoop");
    assert.equal(settings.template, "competitor-parity");
    assert.deepEqual(settings.tour, [
      { url: "https://shop.example/", label: "Home", isCompetitor: false },
      { url: "https://shop.example/cart/", label: "/cart", isCompetitor: false },
      { url: "https://rival.example/", label: "Rival | home", isCompetitor: true },
    ]);
    calls = [];
    fields.push(["page_url", "https://shop.example/"]);
    const both = await fetchProjectAction("create", fields);
    assert.match(JSON.stringify(both.result), /Choose one of the two/);
    assert.equal(requestOf("CreateLoop"), undefined);
  });

  it("says which line of the pages is wrong", () => {
    const many = Array.from({ length: 9 }, (_, index) => `https://a.example/${index}`).join("\n");
    for (const [own, competitors, expected] of [
      ["http://a.example/", "", /Check "http:\/\/a\.example\/"/],
      ["https://a.example/ Home", "", /Each page needs an https:/],
      ["https://", "", /Each page needs an https:/],
      ["https://a.example/", "https://a.example/ | Us", /twice/],
      ["", "https://rival.example/", /Add a page of this product/],
      [many, "", /at most 8 pages/],
      [`https://a.example/ | ${"x".repeat(81)}`, "", /at most 80 characters/],
    ]) {
      const read = lib.readTour(String(own), String(competitors));
      assert.match(String(read), /** @type {RegExp} */ (expected));
    }
    assert.deepEqual(lib.readTour("", ""), []);
  });

  it("shows the template and the pages of a loop and keeps them in its settings", async () => {
    Object.assign(loops[0].settings ?? {}, {
      template: "competitor-parity",
      tour: [
        { url: "https://shop.example/", label: "Home", isCompetitor: false },
        { url: "https://rival.example/", label: "Rival", isCompetitor: true },
      ],
    });
    const { body } = await page(`/projects/elo/loops/${loopId}`);
    assert.match(body, /Template: Parity/);
    assert.match(body, /href="https:\/\/rival\.example\/"/);
    assert.match(body, /name="own_pages"[^>]*value="https:\/\/shop\.example\/ \| Home"/);
    assert.match(body, /name="competitor_pages"[^>]*value="https:\/\/rival\.example\/ \| Rival"/);
    assert.match(body, /2 \/ 8/);
  });

  it("keeps showing pages that a template doesn't ask for", () => {
    const tour = [{ url: "https://rival.example/", label: "Rival", isCompetitor: true }];
    assert.deepEqual(lib.pagesAsked("unused", { pageUrl: null, tour }), {
      redesign: "no",
      own: "optional",
      competitors: "optional",
    });
  });
});

describe("loops of a project", () => {
  it("creates a loop and opens it", async () => {
    const fields = /** @type {[string, string][]} */ ([
      ["name", "Tests"],
      ["objective", "Trust the tests."],
      ["cadence", "daily"],
      ["reads", "job_logs"],
      ["runs_per_week_max", "3"],
      ["tokens_per_week_max", "5000000"],
    ]);
    const sent = async () => (await fetchProjectAction("create", fields)).result;
    assert.match(JSON.stringify(await sent()), /Let the loop read runs/);
    assert.equal(requestOf("CreateLoop"), undefined);
    fields.push(["reads", "runs"]);
    assert.equal((await sent()).location, `/projects/elo/loops/${loopId}`);
    const { projectPublicId, settings } = requestOf("CreateLoop");
    assert.equal(projectPublicId, projectId);
    assert.equal(settings.cadence, proto.LoopCadence.DAILY);
    assert.deepEqual(settings.reads, [proto.LoopRead.RUNS, proto.LoopRead.JOB_LOGS]);
    assert.equal(settings.tokensPerWeekMax, 5_000_000n);
  });

  it("needs nothing else to read when it has a page", async () => {
    const fields = /** @type {[string, string][]} */ ([
      ["name", "A better page"],
      ["objective", "Make it clearer."],
      ["cadence", "manual"],
      ["runs_per_week_max", "20"],
      ["tokens_per_week_max", "5000000"],
      ["page_url", "http://shop.example/"],
    ]);
    const { result } = await fetchProjectAction("create", fields);
    assert.match(JSON.stringify(result), /needs an https/);
    fields[5][1] = "https://shop.example/";
    await fetchProjectAction("create", fields);
    const { settings } = requestOf("CreateLoop");
    assert.deepEqual([settings.pageUrl, settings.reads], ["https://shop.example/", []]);
  });

  it("says what the week has used and why a loop can't run", async () => {
    const server = /** @type {typeof import("../src/lib/server/loops")} */ (
      await app.vite.ssrLoadModule("/src/lib/server/loops.ts")
    );
    const view = server.loopView(loops[0]);
    assert.equal(lib.usageText(view), "1 of 3 runs · 1.2M of 5M tokens · $1.50");
    assert.equal(lib.runBlocker(view), null);
    assert.match(lib.runBlocker({ ...view, paused: true }) ?? "", /Resume/);
    assert.match(lib.runBlocker({ ...view, spent: "tokens" }) ?? "", /used its tokens/);
    assert.equal(view.lastRun?.rejections[0].reason, "cites_nothing");
  });

  it("puts every state in one column of the board", () => {
    const states = lib.BOARD_COLUMNS.flatMap((column) => column.states);
    assert.equal(new Set(states).size, states.length);
    assert.equal(states.length, 8);
  });

  it("filters suggestions by status tabs and shows Paused badge", async () => {
    const sample = (/** @type {string} */ id, /** @type {any} */ state) => ({
      publicId: id,
      title: `Suggestion ${id}`,
      problem: "Detail",
      impact: /** @type {const} */ ("high"),
      state,
      issueNumber: null,
      issueUrl: null,
      pullRequestNumber: null,
      pullRequestUrl: null,
      dismissReason: null,
      outcome: null,
      outcomeNote: null,
      createdAt: null,
      stateChangedAt: null,
    });
    const board = lib.boardOf([sample("s1", "in_progress"), sample("s2", "ready_for_review")]);
    assert.equal(loopUi.defaultSuggestionTab(board), "progress");
    assert.equal(loopUi.defaultSuggestionTab(lib.boardOf([])), "all");

    const tabs = loopUi.buildSuggestionTabs(board);
    assert.deepEqual(
      tabs.map((tab) => [tab.id, tab.label]),
      [
        ["all", "All 2"],
        ["new", "New 0"],
        ["progress", "In progress 1"],
        ["review", "Ready for review 1"],
        ["reflect", "Reflect 0"],
        ["done", "Done 0"],
      ],
    );
    assert.equal(loopUi.visibleSuggestionsForTab(board, "all").suggestions.length, 2);
    assert.equal(loopUi.visibleSuggestionsForTab(board, "progress").suggestions[0].publicId, "s1");
    const empty = loopUi.visibleSuggestionsForTab(board, "reflect");
    assert.deepEqual(empty, { suggestions: [], emptyMessage: "Nothing shipped yet" });
    assert.throws(() => loopUi.visibleSuggestionsForTab([], "done"), /Invariant violation/);

    const activeBody = (await page(`/projects/elo/loops/${loopId}`)).body;
    assert.match(activeBody, /role="tablist"/);
    assert.match(activeBody, /All 1/);
    assert.match(activeBody, /New 1/);
    assert.match(activeBody, /role="tabpanel"/);
    assert.match(activeBody, new RegExp(`href="/inbox/suggestion/${suggestionId}"`));
    assert.doesNotMatch(activeBody, /xl:grid-cols-5/);
    assert.doesNotMatch(activeBody, />Paused</);

    loops[0].paused = true;
    const pausedBody = (await page(`/projects/elo/loops/${loopId}`)).body;
    assert.match(pausedBody, />Paused</);
    assert.match(pausedBody, />Resume</);
  });

  it("collapses New loop gallery and requires two-step context removal", async () => {
    const contextId = "01900000-0000-7000-8000-000000000099";
    contextItems = [
      proto.ContextItem.create({
        publicId: contextId,
        kind: proto.ContextKind.NOTE,
        title: "Design notes",
        body: "Keep it scannable.",
      }),
    ];

    const open = /<details open[^>]*>\s*<summary[^>]*>\s*<h2 id="new-loop-heading"/;
    const withLoops = (await page("/projects/elo/loops")).body;
    assert.match(withLoops, /<details class="rounded-card border border-border-subtle p-5">/);
    assert.match(withLoops, new RegExp(`id="remove-context-trigger-${contextId}"`));
    assert.match(withLoops, /aria-expanded="false"/);
    assert.doesNotMatch(withLoops, /action="\?\/remove"/);

    const chosenBody = (await page("/projects/elo/loops?template=ci-speed")).body;
    assert.match(chosenBody, open);
    const allTemplates = chosenBody.match(/href="([^"]*)#new-loop"[^>]*>All templates</);
    assert.ok(allTemplates);
    const galleryBody = (await page(`/projects/elo/loops${allTemplates[1]}`)).body;
    assert.match(galleryBody, open);
    assert.match(galleryBody, /Purpose of Parity/);

    loops = [];
    const emptyLoops = (await page("/projects/elo/loops")).body;
    assert.match(emptyLoops, open);
  });

  it("serializes structured tour rows, checks https URLs, and formats token budgets", () => {
    const rows = loopUi.tourRowsFrom(
      [{ url: "https://shop.example/", label: "Home", isCompetitor: false }],
      false,
      true,
    );
    assert.deepEqual(rows, [{ id: 1, url: "https://shop.example/", label: "Home" }]);
    assert.deepEqual(loopUi.tourRowsFrom([], false, true), [{ id: 1, url: "", label: "" }]);
    assert.deepEqual(loopUi.tourRowsFrom([], false, false), []);

    assert.equal(
      loopUi.serializeTourRows([
        { url: " https://shop.example/ ", label: " Home " },
        { url: "https://shop.example/pricing", label: "" },
        { url: "", label: "" },
      ]),
      "https://shop.example/ | Home\nhttps://shop.example/pricing",
    );
    const piped = loopUi.serializeTourRows([
      { url: "https://a.example/?tags=x|y", label: "A | B" },
    ]);
    assert.deepEqual(lib.readTour(piped, ""), [
      { url: "https://a.example/?tags=x%7Cy", label: "A | B", isCompetitor: false },
    ]);
    for (const typed of ["", "h", "https:/", "https://"]) {
      assert.equal(loopUi.tourRowUrlError(typed), null, typed);
    }
    assert.equal(loopUi.tourRowUrlError("https://shop.example/"), null);
    assert.match(loopUi.tourRowUrlError("http://shop.example/") ?? "", /https:\/\//);
    assert.match(loopUi.tourRowUrlError("https://bad url") ?? "", /valid https:\/\//);

    const eight = Array.from({ length: 8 }, (_, i) => ({
      id: i + 1,
      url: `https://a.example/${i}`,
      label: "",
    }));
    assert.equal(loopUi.countConfiguredTourRows(eight, []), 8);
    assert.equal(loopUi.canAddTourRow(eight, []), false);
    assert.equal(loopUi.canAddTourRow(eight.slice(0, 7), []), true);

    assert.equal(loopUi.tokenBudgetHelper(5_000_000), "5M tokens/week");
    assert.equal(loopUi.tokenBudgetHelper(1_500_000), "1.5M tokens/week");
    assert.equal(loopUi.tokenBudgetHelper(500_000), "500K tokens/week");
    for (const invalid of [null, undefined, 0, 99_999, 100_000_001]) {
      assert.equal(loopUi.tokenBudgetHelper(invalid), "100K–100M tokens/week");
    }
  });

  it("renders repo file context, warnings, and inline edits", async () => {
    const repoContextId = "01900000-0000-7000-8000-000000000081";
    const oversizedContextId = "01900000-0000-7000-8000-000000000082";
    const designSystemId = "01900000-0000-7000-8000-000000000083";
    contextItems = [
      proto.ContextItem.create({
        publicId: repoContextId,
        kind: proto.ContextKind.REPO_FILE,
        title: "Performance skill",
        filePath: ".claude/skills/perf.md",
        asInstruction: true,
        body: "Always check p95 before suggesting changes.",
      }),
      proto.ContextItem.create({
        publicId: oversizedContextId,
        kind: proto.ContextKind.REPO_FILE,
        title: "Large spec",
        filePath: "docs/large-spec.md",
        asInstruction: false,
      }),
      proto.ContextItem.create({
        publicId: designSystemId,
        kind: proto.ContextKind.DESIGN_SYSTEM,
        title: "Generated tokens",
        body: "Palette and type scale.",
      }),
    ];
    loops[0].lastRun = proto.LoopRun.create({
      publicId: "01900000-0000-7000-8000-000000000091",
      trigger: analyses.AnalysisTrigger.MANUAL,
      state: analyses.AnalysisState.COMPLETED,
      attempts: 1,
      requestedAt: at,
      finishedAt: at,
      contextFiles: [
        {
          title: "Performance skill",
          filePath: ".claude/skills/perf.md",
          commitSha: "8eb6fc80123456789abcdef0123456789abcdef0",
          byteLen: 2048,
          status: proto.ContextFileStatus.LOADED,
        },
        {
          title: "Large spec",
          filePath: "docs/large-spec.md",
          commitSha: "8eb6fc80123456789abcdef0123456789abcdef0",
          byteLen: 49357,
          status: proto.ContextFileStatus.OVERSIZED,
        },
      ],
    });

    const rendered = (await page("/projects/elo/loops")).body;
    const text = rendered.replaceAll(/<!--[^>]*-->/g, "").replaceAll(/\s+/g, " ");
    assert.match(text, /Repository files are read from the default branch with secrets masked/);
    assert.match(text, /Last run skipped 1 context file/);
    assert.match(text, /docs\/large-spec\.md exceeded 32 KiB \(48\.2 KiB\)/);
    assert.match(text, /\.claude\/skills\/perf\.md/);
    assert.match(text, /8eb6fc8/);
    assert.match(text, />Instruction</);
    assert.match(text, />Oversized</);
    assert.match(rendered, new RegExp(`id="edit-context-trigger-${repoContextId}"`));
    assert.doesNotMatch(rendered, new RegExp(`id="edit-context-trigger-${designSystemId}"`));

    calls = [];
    const added = await submit("/projects/elo/loops?/add", [
      ["kind", "repo_file"],
      ["title", "Architecture"],
      ["file_path", "docs/architecture.md"],
      ["as_instruction", "true"],
      ["body", "System overview"],
    ]);
    assert.equal(added.status, 200);
    const addReq = requestOf("AddContextItem");
    assert.equal(addReq.kind, proto.ContextKind.REPO_FILE);
    assert.equal(addReq.title, "Architecture");
    assert.equal(addReq.filePath, "docs/architecture.md");
    assert.equal(addReq.asInstruction, true);
    assert.equal(addReq.body, "System overview");

    calls = [];
    for (const badPath of ["../secret.md", "/etc/passwd", "docs//arch.md", "docs/./arch.md"]) {
      const rejected = await submit("/projects/elo/loops?/add", [
        ["kind", "repo_file"],
        ["title", "Bad"],
        ["file_path", badPath],
      ]);
      assert.equal(rejected.status, 400, badPath);
    }
    assert.equal(requestOf("AddContextItem"), undefined);

    calls = [];
    const edited = await submit("/projects/elo/loops?/edit", [
      ["id", repoContextId],
      ["kind", "repo_file"],
      ["title", "Updated perf skill"],
      ["file_path", ".claude/skills/perf-v2.md"],
      ["body", "Refreshed notes"],
    ]);
    assert.equal(edited.status, 200);
    const editReq = requestOf("UpdateContextItem");
    assert.equal(editReq.itemPublicId, repoContextId);
    assert.equal(editReq.kind, proto.ContextKind.REPO_FILE);
    assert.equal(editReq.title, "Updated perf skill");
    assert.equal(editReq.filePath, ".claude/skills/perf-v2.md");
    assert.equal(editReq.asInstruction, false);
    assert.equal(editReq.body, "Refreshed notes");

    const picked = lib.latestRunContextFiles([
      {
        lastRun: {
          requestedAt: "not-a-date",
          contextFiles: [
            { title: "Bad", filePath: "bad.md", commitSha: null, byteLen: null, status: "missing" },
          ],
        },
      },
      {
        lastRun: {
          requestedAt: "2026-12-29T12:00:00Z",
          contextFiles: [
            { title: "Good", filePath: "ok.md", commitSha: null, byteLen: null, status: "loaded" },
          ],
        },
      },
    ]);
    assert.equal(picked[0]?.filePath, "ok.md");
  });

  it("hardens context drafts, busy locking, path validation, and focus", async () => {
    const source = readFileSync("src/routes/projects/[slug]/loops/+page.svelte", "utf8");

    assert.match(source, /let addTitle = \$state\(""\);/);
    assert.match(source, /let addUrl = \$state\(""\);/);
    assert.match(source, /let addFilePath = \$state\(""\);/);
    assert.match(source, /let addBody = \$state\(""\);/);
    assert.match(source, /bind:value=\{addTitle\}/);
    assert.match(source, /bind:value=\{addUrl\}/);
    assert.match(source, /bind:value=\{addFilePath\}/);
    assert.match(source, /bind:value=\{addBody\}/);

    const updateCalls = [...source.matchAll(/\bawait update\(([^)]*)\)/g)].map((m) => m[1].trim());
    assert.equal(updateCalls.length, 3);
    for (const arg of updateCalls) {
      assert.equal(arg, "{ reset: false }");
    }

    assert.match(
      source,
      new RegExp(
        "const contextBusy = \\$derived\\(\\s*adding \\|\\| " +
          "\\(editing\\?\\.isSending \\?\\? false\\) \\|\\| " +
          "\\(removal\\?\\.isSending \\?\\? false\\),\\s*\\);",
      ),
    );
    assert.match(source, /if \(contextBusy \|\| item\.kind === "design_system"\)/);
    assert.match(source, /async function toggleRemoval[\s\S]*?if \(contextBusy\)/);
    const disabledBusyMatches = source.match(/disabled=\{contextBusy/g) ?? [];
    assert.ok(
      disabledBusyMatches.length >= 7,
      `expected contextBusy on row/panel/Add controls, found ${disabledBusyMatches.length}`,
    );

    assert.match(source, /bind:element=\{editKindSelect\}/);
    assert.match(
      source,
      /async function toggleEdit[\s\S]*?await tick\(\);\s*editKindSelect\?\.focus\(\);/,
    );
    assert.match(
      source,
      /id=\{editPanelId\}[\s\S]*?use:escapeDismiss=\{\(\) => closeEdit\(item\.publicId\)\}/,
    );
    assert.match(
      source,
      /id=\{confirmPanelId\}[\s\S]*?use:escapeDismiss=\{\(\) => closeRemoval\(item\.publicId\)\}/,
    );
    assert.match(source, /event\.key !== "Escape"[\s\S]*?contextBusy/);

    assert.match(source, /captureDeleteFocusNeighbors\(/);
    assert.match(source, /deleteFocusCandidateIds\(/);
    assert.match(source, /focusEnabledById\("add-context-trigger"\)/);

    assert.match(source, /isSafeRepoFilePath\(trimmed\)/);
    assert.match(source, /aria-invalid=\{editFilePathError !== null \? "true" : undefined\}/);
    assert.match(source, /aria-describedby=\{editFilePathError !== null/);
    assert.match(source, /aria-invalid=\{addFilePathError !== null \? "true" : undefined\}/);
    assert.match(source, /aria-describedby=\{addFilePathError !== null/);
    assert.match(source, /if \(editFilePathError !== null\)\s*\{\s*cancel\(\);/);
    assert.match(source, /if \(addFilePathError !== null\)\s*\{\s*cancel\(\);/);

    const contextSection = source.slice(source.indexOf('<section aria-labelledby="context"'));
    assert.match(contextSection, /<AlertBanner tone=\{activeContextFeedback\.tone\}>/);
    assert.match(contextSection, /\{activeContextFeedback\.text\}<\/AlertBanner>/);

    assert.equal(lib.isSafeRepoFilePath("docs/architecture.md"), true);
    assert.equal(lib.isSafeRepoFilePath(".claude/skills/perf.md"), true);
    for (const unsafe of [
      "",
      "/docs/loop-rules.md",
      "../secret.md",
      "docs/../secret.md",
      "docs//arch.md",
      "docs/./arch.md",
      "docs/",
    ]) {
      assert.equal(lib.isSafeRepoFilePath(unsafe), false, unsafe);
    }

    const ids = ["c1", "c2", "c3"];
    const firstNeighbors = listFocus.captureDeleteFocusNeighbors(ids, "c1");
    assert.deepEqual(listFocus.deleteFocusCandidateIds(firstNeighbors, "deleted", "c2"), ["c2"]);
    assert.deepEqual(listFocus.deleteFocusCandidateIds(firstNeighbors, "retained", "c1"), [
      "c1",
      "c2",
    ]);

    const lastNeighbors = listFocus.captureDeleteFocusNeighbors(ids, "c3");
    assert.deepEqual(listFocus.deleteFocusCandidateIds(lastNeighbors, "deleted", "c1"), [
      "c2",
      "c1",
    ]);

    const onlyNeighbors = listFocus.captureDeleteFocusNeighbors(["c1"], "c1");
    assert.deepEqual(listFocus.deleteFocusCandidateIds(onlyNeighbors, "deleted", null), []);

    const rendered = (await page("/projects/elo/loops")).body;
    assert.match(rendered, /<summary id="add-context-trigger"[^>]*>Add context<\/summary>/);

    const nonJsBadPath = await submit("/projects/elo/loops?/add", [
      ["kind", "repo_file"],
      ["title", "Bad path"],
      ["file_path", "/docs/loop-rules.md"],
    ]);
    assert.equal(nonJsBadPath.status, 400);
    assert.match(nonJsBadPath.body, /role="alert"/);
    assert.match(nonJsBadPath.body, /Give a relative repository path like docs\/architecture\.md/);
  });
});

/**
 * @param {string} action
 * @param {[string, string][]} fields
 */
async function fetchProjectAction(action, fields) {
  return { result: await app.act(`/projects/elo/loops?/${action}`, fields) };
}
