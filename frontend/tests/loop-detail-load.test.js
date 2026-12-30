import assert from "node:assert/strict";
import { after, before, beforeEach, describe, it } from "node:test";
import { status } from "@grpc/grpc-js";
import { refused, startFakeGarimpo } from "./fake-garimpo.js";

const projectSlug = "elo";
const loopId = "0198b2f0-0000-7000-8000-000000000010";
const path = `/projects/${projectSlug}/loops/${loopId}`;

/** @type {Awaited<ReturnType<typeof startFakeGarimpo>>} */
let garimpo;
/** @type {typeof import("../src/lib/proto/garimpo/v1/loops")} */
let loops;
/** @type {string[]} */
let calls;
/** @type {Record<string, { code: number; message: string }>} */
let refusals;
/** @type {import("../src/lib/proto/garimpo/v1/loops").GetLoopResponse} */
let loopResponse;

before(async () => {
  garimpo = await startFakeGarimpo();
  const { vite, register } = garimpo;
  const admin = await vite.ssrLoadModule("/src/lib/proto/garimpo/admin/v1/admin.ts");
  const runs = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/runs.ts");
  loops = /** @type {typeof loops} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/loops.ts")
  );
  register(admin.AdminService, () => ({ publicId: "admin", totpEnabled: true }));
  register(
    runs.RunsService,
    () => ({
      project: {
        publicId: "0198b2f0-0000-7000-8000-000000000001",
        slug: projectSlug,
        githubOwner: "acme",
        githubRepo: projectSlug,
        defaultBranch: "main",
        visibility: 1,
        mode: 1,
        enabled: true,
      },
      fuzzTargetCount: 0,
      unacknowledgedCrashCount: 0,
    }),
    false,
  );
  register(loops.LoopsService, (method) => {
    calls.push(method);
    if (refusals[method]) throw refused(refusals[method]);
    if (method === "GetLoop") return loopResponse;
    return {};
  });
});

after(() => garimpo.stop());

beforeEach(() => {
  calls = [];
  refusals = {};
  const settings = {
    name: "UX review",
    objective: "Walk the key journeys and find friction.",
    cadence: loops.LoopCadence.WEEKLY,
    reads: [loops.LoopRead.INSIGHTS],
    runsPerWeekMax: 2,
    tokensPerWeekMax: 5_000_000n,
    template: "ux-review",
    tour: [{ url: "https://elo.example/", label: "Home", isCompetitor: false }],
  };
  loopResponse = loops.GetLoopResponse.create({
    projectSlug,
    loop: {
      publicId: loopId,
      settings,
      paused: false,
      use: { runs: 0, tokens: 0n, spent: loops.LoopSpentBudget.UNSPECIFIED },
      newSuggestions: 0,
    },
    runs: [],
    suggestions: [],
    template: {
      area: loops.LoopTemplateArea.PRODUCT,
      purpose: "Walk the key journeys, find friction and propose fixes.",
      evidence: "Cite the screenshot of each page.",
      pages: loops.LoopTemplatePages.NEEDED,
      settings,
    },
  });
});

/** @param {string} body */
const plain = (body) => body.replaceAll(/<!--[^>]*-->/g, "").replaceAll(/\s+/g, " ");

describe("loop detail loader", () => {
  it("loads a templated loop via GetLoop only and renders template and form pages", async () => {
    const { status: code, body } = await garimpo.page(path);
    assert.equal(code, 200);
    const text = plain(body);
    assert.deepEqual(
      calls.filter((method) => method === "GetLoop" || method === "GetProjectLoops"),
      ["GetLoop"],
    );
    assert.match(text, /Template: UX review/);
    assert.match(text, /Tour pages/);
    assert.match(text, /Pages to visit<\/legend>/);
  });

  it("loads a custom loop via GetLoop only and omits the template label", async () => {
    loopResponse = loops.GetLoopResponse.create({
      projectSlug,
      loop: {
        publicId: loopId,
        settings: {
          name: "Custom loop",
          objective: "Keep the tests trustworthy.",
          cadence: loops.LoopCadence.WEEKLY,
          reads: [loops.LoopRead.RUNS],
          runsPerWeekMax: 2,
          tokensPerWeekMax: 100_000n,
          tour: [],
        },
        paused: false,
        use: { runs: 0, tokens: 0n, spent: loops.LoopSpentBudget.UNSPECIFIED },
        newSuggestions: 0,
      },
      runs: [],
      suggestions: [],
    });
    const { status: code, body } = await garimpo.page(path);
    assert.equal(code, 200);
    const text = plain(body);
    assert.deepEqual(
      calls.filter((method) => method === "GetLoop" || method === "GetProjectLoops"),
      ["GetLoop"],
    );
    assert.doesNotMatch(text, /Template:/);
    assert.match(text, /Pages to visit \(optional\)/);
  });

  it("maps GetLoop errors via loopsProblem without calling GetProjectLoops", async () => {
    refusals.GetLoop = { code: status.NOT_FOUND, message: "no such loop" };
    const { status: code } = await garimpo.page(path);
    assert.equal(code, 404);
    assert.ok(!calls.includes("GetProjectLoops"));
  });

  it("rejects a GetLoop response whose template disagrees with the loop", async () => {
    assert.ok(loopResponse.template?.settings);
    loopResponse.template.settings.template = "ci-speed";
    assert.equal((await garimpo.page(path)).status, 500);

    assert.ok(loopResponse.loop?.settings);
    loopResponse.loop.settings.template = undefined;
    assert.equal((await garimpo.page(path)).status, 500);
  });

  it("renders per-run loaded context files with short SHAs and skipped file warnings", async () => {
    const analyses = await garimpo.vite.ssrLoadModule("/src/lib/proto/garimpo/v1/analyses.ts");
    loopResponse.runs = [
      loops.LoopRun.create({
        publicId: "0198b2f0-0000-7000-8000-000000000099",
        trigger: analyses.AnalysisTrigger.MANUAL,
        state: analyses.AnalysisState.COMPLETED,
        attempts: 1,
        contextFiles: [
          {
            title: "Architecture",
            filePath: "docs/architecture.md",
            commitSha: "8eb6fc80123456789abcdef0123456789abcdef0",
            byteLen: 4200,
            status: loops.ContextFileStatus.LOADED,
          },
          {
            title: "Missing doc",
            filePath: "docs/missing.md",
            status: loops.ContextFileStatus.MISSING,
          },
          {
            title: "Missing doc",
            filePath: "docs/missing.md",
            status: loops.ContextFileStatus.MISSING,
          },
        ],
      }),
    ];
    const { status: code, body } = await garimpo.page(path);
    assert.equal(code, 200);
    const text = plain(body);
    assert.match(text, /Context files/);
    assert.match(text, /docs\/architecture\.md/);
    assert.match(text, /8eb6fc8/);
    assert.match(text, /4\.1 KiB/);
    assert.match(text, /docs\/missing\.md was not found on the default branch/);
  });
});
