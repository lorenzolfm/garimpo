import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, beforeEach, describe, it } from "node:test";
import { Server, ServerCredentials, status } from "@grpc/grpc-js";
import { createServer } from "vite";

const token = "test-admin-token";
const password = "test-admin-password";
const fingerprint = "1234567890abcdef";
const path = `/inbox/finding/${fingerprint}`;
const digest = "5e1ec7ed";
const at = { seconds: 1_790_000_000n, nanos: 0 };
const rpc = new Server();

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {import("node:http").Server} */
let http;
/** @type {string} */
let origin;
/** @type {typeof import("../src/lib/inbox-item")} */
let lib;
/** @type {typeof import("../src/lib/proto/garimpo/v1/loops")} */
let proto;
/** @type {typeof import("../src/lib/proto/garimpo/v1/analyses")} */
let analyses;
/** @type {{ method: string; request: any }[]} */
let calls;
/** @type {import("../src/lib/proto/garimpo/v1/loops").GetInboxItemResponse} */
let item;
/** @type {Record<string, { code: number; message: string }>} */
let refusals;
/** @type {"idle" | "failed"} */
let filing;

/**
 * @param {import("@protobuf-ts/runtime-rpc").ServiceType} service
 * @param {(name: string, request: any) => object} answer
 */
function register(service, answer) {
  /** @type {Record<string, import("@grpc/grpc-js").MethodDefinition<any, any>>} */
  const definition = {};
  /** @type {import("@grpc/grpc-js").UntypedServiceImplementation} */
  const implementation = {};
  for (const method of service.methods) {
    definition[method.name] = {
      path: `/${service.typeName}/${method.name}`,
      requestStream: false,
      responseStream: false,
      requestSerialize: (data) => Buffer.from(method.I.toBinary(data)),
      requestDeserialize: (data) => method.I.fromBinary(data),
      responseSerialize: (data) => Buffer.from(method.O.toBinary(data)),
      responseDeserialize: (data) => method.O.fromBinary(data),
    };
    implementation[method.name] = (
      /** @type {import("@grpc/grpc-js").ServerUnaryCall<any, any>} */ call,
      /** @type {import("@grpc/grpc-js").sendUnaryData<any>} */ reply,
    ) => {
      try {
        const refusal = refusals[method.name];
        if (refusal) {
          throw Object.assign(new Error(refusal.message), {
            code: refusal.code,
            details: refusal.message,
          });
        }
        reply(null, method.O.create(answer(method.name, call.request)));
      } catch (error) {
        reply(/** @type {Error} */ (error));
      }
    };
  }
  rpc.addService(definition, implementation);
}

before(async () => {
  const port = await new Promise((resolve, reject) => {
    rpc.bindAsync("127.0.0.1:0", ServerCredentials.createInsecure(), (error, port) => {
      if (error) reject(error);
      else resolve(port);
    });
  });
  process.env.GARIMPO_GRPC_URL = process.env.GARIMPO_ADMIN_GRPC_URL = `127.0.0.1:${port}`;
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
  });
  const { AdminService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/admin/v1/admin.ts");
  const { SentinelService } = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/sentinel.ts");
  proto = /** @type {typeof proto} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/loops.ts")
  );
  analyses = /** @type {typeof analyses} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/analyses.ts")
  );
  lib = /** @type {typeof lib} */ (await vite.ssrLoadModule("/src/lib/inbox-item.ts"));
  register(AdminService, (method, request) => {
    if (method === "VerifyStepUp") {
      calls.push({ method, request });
      if (request.proof.by.password?.password !== password) {
        throw Object.assign(new Error("Verify your credentials."), {
          code: status.PERMISSION_DENIED,
        });
      }
    }
    return method === "WhoAmI" ? { publicId: "admin", totpEnabled: true } : {};
  });
  register(SentinelService, () => ({
    finding: { fingerprint },
    filing: { oneofKind: filing, [filing]: {} },
  }));
  register(proto.LoopsService, (method, request) => {
    if (method === "CountActNow") return {};
    calls.push({ method, request });
    if (method === "StartInboxItem") {
      return { outcome: { oneofKind: "queuedActionId", queuedActionId: 99n } };
    }
    return method === "GetInboxItem" ? item : {};
  });
  http = createHttpServer((request, response) => {
    vite.middlewares(request, response);
  });
  http.listen(0, "127.0.0.1");
  await once(http, "listening");
  const address = /** @type {import("node:net").AddressInfo} */ (http.address());
  origin = `http://127.0.0.1:${address.port}`;
});

after(async () => {
  http.closeAllConnections();
  http.close();
  await vite.close();
  rpc.forceShutdown();
});

/** @param {number} option */
function solution(option) {
  const { SuggestionLevel: Level } = analyses;
  return proto.InboxSolution.create({
    option,
    title: `Way ${option}`,
    summary: "The pool runs out. This gives it room.",
    impact: { level: Level.HIGH },
    scope: { level: Level.LOW },
    risk: { level: Level.HIGH, note: "It restarts the app." },
    text: { title: "Pool is empty", body: `## Problem\n\nWay ${option} <b>here</b>` },
  });
}

beforeEach(() => {
  calls = [];
  refusals = {};
  filing = "idle";
  const kind = proto.InboxKind.FINDING;
  item = proto.GetInboxItemResponse.create({
    member: {
      item: { kind, id: fingerprint },
      title: "Payments fail when the pool is empty",
      subject: "payroll",
      state: proto.InboxState.SUGGESTED,
      grade: proto.InboxGrade.HIGH,
      ruledGrade: proto.InboxGrade.HIGH,
      reason: "it becomes critical if nobody acts.",
      startedAt: at,
      changedAt: at,
    },
    goal: "Reliability",
    claims: [
      { text: "One payment in ten fails.", sourceIds: ["e1"] },
      { text: "The pool has 5 connections.", sourceIds: ["e1", "e2"] },
    ],
    sources: [
      {
        id: "e1",
        label: "Metric",
        text: "7, for <i>app</i>",
        url: "https://grafana.example/a",
        at,
      },
      { id: "e2", label: "Failed run", text: "Run 42", url: "/runs/42", at },
      { id: "e3", label: "Bad link", text: "x", url: "javascript:alert(1)", at },
    ],
    solutions: [solution(0)],
    origin: proto.InboxOrigin.MODEL,
    start: {
      oneofKind: "ready",
      ready: {
        verb: proto.InboxVerb.OPEN,
        repository: "acme/ops",
        labels: ["sentinel"],
        ending: "Filed by garimpo.",
        digest,
        warning: "",
      },
    },
    chart: {
      label: "Value in each sweep",
      points: [1, 2, 3].map((step) => ({ unixSeconds: BigInt(step * 600), value: step })),
      line: { label: "reported when > 2", value: 2 },
    },
    activity: "Sentinel saw it in 3 sweeps.",
    events: [
      { at, title: "Sentinel found it", text: "7 is above 2." },
      { at, title: "The analyst looked into it", points: ["Checked: max is 7"] },
      { at, title: "Snoozed", isByPerson: true, email: "ada@example.com" },
    ],
    previous: { item: { kind, id: "a".repeat(16) }, title: "Before it" },
    next: { item: { kind: proto.InboxKind.INSIGHT, id: "12" }, title: "After it" },
  });
});

/**
 * @param {string} path
 * @param {{ fields?: [string, string][]; cookie?: string; accept?: string }} [options]
 */
async function visit(path, { fields, cookie, accept = "text/html" } = {}) {
  const response = await fetch(`${origin}${path}`, {
    method: fields ? "POST" : "GET",
    headers: { cookie: cookie ?? `garimpo_session=${token}`, origin, accept },
    body: fields ? new URLSearchParams(fields) : undefined,
    redirect: "manual",
  });
  const body = (await response.text()).replaceAll(/<!--[^>]*-->/g, "");
  return { status: response.status, location: response.headers.get("location"), body };
}

/** @param {string} method */
const requestOf = (method) => calls.find((call) => call.method === method)?.request;

/**
 * @param {string} body
 * @returns {string[]}
 */
const cardsOf = (body) => body.match(/<article[^]*?<\/article>/g) ?? [];

/** @param {string} body */
function cardOf(body) {
  const [card] = cardsOf(body);
  assert.ok(card, "the page has a solution");
  return card;
}

describe("item page", () => {
  it("shows what happens, each claim with a chip for its source, and where it is", async () => {
    const { status: code, body } = await visit(path);
    assert.equal(code, 200);
    assert.match(body, /<h1[^>]*>\s*Payments fail when the pool is empty\s*<\/h1>/);
    assert.match(body, /One payment in ten fails\.\s*<button[^>]*aria-label="Source: Metric"/);
    assert.equal(body.match(/aria-label="Source: /g)?.length, 3);
    assert.match(body, /aria-label="Breadcrumb"[^]*?href="\/inbox"[^]*?Reliability/);
    assert.match(body, new RegExp(`href="/inbox/finding/a{16}"[^>]*aria-label="Previous item: `));
    assert.match(body, /href="\/inbox\/insight\/12"[^>]*aria-label="Next item: After it"/);
  });

  it("shows one, two or three solutions, and the first is the recommended one", async () => {
    const headings = [
      ["Recommended solution"],
      ["Recommended solution", "Alternate approach"],
      ["Recommended solution", "Alternate approach 1", "Alternate approach 2"],
    ];
    for (const expected of headings) {
      item.solutions = expected.map((_, option) => solution(option));
      const cards = cardsOf((await visit(path)).body);
      assert.equal(cards.length, expected.length);
      cards.forEach((card, index) => {
        assert.ok(card.includes(expected[index]), card);
        assert.ok(card.includes(`Way ${index}`));
        const letter = "ABC"[index];
        assert.ok(card.includes(`aria-label="Edit the prompt of solution ${letter}"`));
        assert.ok(card.includes(`aria-label="Copy the prompt of solution ${letter}"`));
        assert.ok(card.includes(`aria-label="Start solution ${letter}: Way ${index}"`));
      });
    }
  });

  it("colors a tag by what it means for the person and always says it in words", async () => {
    const { tagView } = lib;
    assert.deepEqual(tagView("impact", "high"), { tone: "ok", label: "Impact: High" });
    assert.deepEqual(tagView("risk", "high"), { tone: "error", label: "Risk: High" });
    assert.deepEqual(tagView("risk", "low"), { tone: "ok", label: "Risk: Low" });
    assert.deepEqual(tagView("scope", null), { tone: "neutral", label: "Scope: not rated" });
    const card = cardOf((await visit(path)).body);
    for (const label of ["Impact: High", "Scope: Low", "Risk: High", "It restarts the app."]) {
      assert.ok(card.includes(label), label);
    }
  });

  it("shows the text that Start files and says what Start does", async () => {
    const { body } = await visit(path);
    const card = cardOf(body);
    assert.match(card, /<pre[^>]*>## Problem\n\nWay 0 &lt;b>here/);
    assert.match(card, /name="body"[^>]*value="## Problem\n\nWay 0 &lt;b>here&lt;\/b>"/);
    assert.match(card, new RegExp(`name="digest"[^>]*value="${digest}"`));
    assert.match(card, /Filed by garimpo\./);
    assert.match(body, /Start opens an issue in acme\/ops with the text you see\./);
    assert.match(body, /Nothing is sent before that\./);
    assert.equal(calls.length, 1);
  });

  it("says who wrote it when no model did, and never shows an empty tab", async () => {
    Object.assign(item, {
      origin: proto.InboxOrigin.RUNBOOK,
      claims: [],
      sources: [],
      chart: undefined,
      events: [],
    });
    const { body } = await visit(path);
    assert.match(body, /No model wrote this/);
    assert.equal(cardsOf(body).length, 1);
    assert.match(body, /This item has no source that garimpo can show here/);
    assert.match(body, /Sentinel saw it in 3 sweeps/);
  });

  it("says why it can't be started and offers no button for it", async () => {
    item.start = {
      oneofKind: "blockedReason",
      blockedReason: "An open issue already tracks it.",
    };
    const { body } = await visit(path);
    assert.match(body, /You can't start it: An open issue already tracks it\./);
    assert.doesNotMatch(body, /aria-label="Start solution/);
    assert.match(body, /aria-label="Copy the prompt of solution A"/);
  });

  it("shows a text that can't be edited as it is", async () => {
    assert.ok(item.start.oneofKind === "ready");
    item.start.ready.verb = proto.InboxVerb.NOTE_AND_CLOSE;
    item.start.ready.issueNumber = 42n;
    item.start.ready.fixedText = "It stopped.";
    const { body } = await visit(path);
    const card = cardOf(body);
    assert.match(card, /<pre[^>]*>It stopped\.<\/pre>/);
    assert.doesNotMatch(card, /Edit the prompt|name="body"/);
    assert.match(body, /Start closes acme\/ops#42 with the text you see\./);
  });

  it("numbers the activity and names who acted", async () => {
    const { body } = await visit(path);
    assert.match(body, /Checked: max is 7/);
    assert.match(body, /Snoozed\s*<span[^>]*>by ada@example\.com/);
    assert.deepEqual(
      [...body.matchAll(/font-mono text-xs text-fg-secondary">(\d)</g)].map(([, step]) => step),
      ["1", "2", "3"],
    );
  });

  it("lists each source with its link and draws the threshold", async () => {
    const { body } = await visit(path);
    assert.match(body, /id="source-e1"/);
    assert.match(body, /7, for &lt;i>app/);
    assert.match(body, /href="https:\/\/grafana\.example\/a"[^>]*rel="noopener noreferrer"/);
    assert.match(body, /href="\/runs\/42"/);
    assert.doesNotMatch(body, /href="javascript:/);
    assert.match(body, /reported when > 2|reported when &gt; 2/);
  });

  it("fits a phone: each button is big enough and long text wraps", async () => {
    item.solutions = [0, 1, 2].map(solution);
    const { body } = await visit(path);
    for (const [button] of body.matchAll(/<button[^>]*aria-label="(?:Start|Edit)[^>]*>/g)) {
      assert.match(button, /min-h-11/);
    }
    assert.match(body, /<pre[^>]*whitespace-pre-wrap[^>]*wrap-anywhere/s);
    assert.match(body, /aria-label="Next item[^>]*min-h-11 min-w-11/);
  });

  it("refuses an address that is no item, and asks for a session", async () => {
    for (const wrong of ["finding/xyz", "insight/0", "suggestion/12", "thing/1"]) {
      assert.equal((await visit(`/inbox/${wrong}`)).status, 404, wrong);
    }
    assert.equal(calls.length, 0);
    const anonymous = await visit(path, { cookie: "" });
    assert.equal(anonymous.status, 303);
    assert.match(anonymous.location ?? "", /^\/login/);
    refusals.GetInboxItem = { code: status.NOT_FOUND, message: "no such item" };
    assert.equal((await visit(path)).status, 404);
  });
});

describe("old addresses", () => {
  it("lead to the item, and keep what they carried", async () => {
    const suggestion = "01900000-0000-7000-8000-000000000003";
    for (const [old, now] of [
      [`/sentinel/${fingerprint}`, path],
      [`/sentinel/${fingerprint}?action=99`, `${path}?action=99`],
      [`/suggestions/${suggestion}`, `/inbox/suggestion/${suggestion}`],
      ["/insights?focus=12", "/inbox/insight/12"],
    ]) {
      const { status: code, location } = await visit(old);
      assert.deepEqual([code, location], [308, now]);
    }
  });
});

describe("item actions", () => {
  /** @type {[string, string][]} */
  const start = [
    ["option", "0"],
    ["solution", "Way 0"],
    ["digest", digest],
    ["title", "My title"],
    ["body", "My <own> words\r\n\r\n- `x`  "],
  ];

  it("files the edited prompt exactly, and only after a fresh proof", async () => {
    const send = (/** @type {[string, string][]} */ ...more) =>
      visit(`${path}?/start`, { fields: [...start, ...more] });
    assert.equal((await send()).status, 400);
    assert.equal((await send(["password", "wrong"])).status, 403);
    assert.equal(requestOf("StartInboxItem"), undefined);
    const started = await send(["password", password]);
    assert.deepEqual([started.status, started.location], [303, `${path}?action=99`]);
    const { item: filed, option, text, digest: sent, solutionTitle } = requestOf("StartInboxItem");
    assert.deepEqual(filed.id, fingerprint);
    assert.deepEqual([option, sent, solutionTitle], [0, digest, "Way 0"]);
    assert.deepEqual([text.title, text.body], ["My title", "My <own> words\n\n- `x`  "]);
    const anonymous = { fields: start, cookie: "" };
    assert.match((await visit(`${path}?/start`, anonymous)).location ?? "", /^\/login/);
  });

  it("refuses to start with nothing written", async () => {
    for (const empty of ["title", "body", "option"]) {
      /** @type {[string, string][]} */
      const fields = start.map(([name, value]) => [name, name === empty ? " " : value]);
      fields.push(["password", password]);
      assert.equal((await visit(`${path}?/start`, { fields })).status, 400, empty);
    }
    assert.equal(calls.filter(({ method }) => method !== "GetInboxItem").length, 0);
  });

  it("says when it waits for GitHub and when GitHub refused", async () => {
    const { start } = item;
    item.start = { oneofKind: "queued", queued: {} };
    assert.match((await visit(`${path}?action=99`)).body, /Started\. It waits for GitHub/);
    item.start = start;
    filing = "failed";
    assert.match((await visit(`${path}?action=99`)).body, /GitHub didn't take it/);
    assert.doesNotMatch((await visit(path)).body, /GitHub didn't take it/);
  });

  it("needs a reason to archive", async () => {
    const archive = (/** @type {string} */ reason, note = "") =>
      visit(`${path}?/archive`, {
        fields: [
          ["reason", reason],
          ["note", note],
        ],
      });
    assert.equal((await archive("")).status, 400);
    assert.equal((await archive("boring")).status, 400);
    assert.equal((await archive("wrong", "x".repeat(1_001))).status, 400);
    assert.equal(requestOf("ArchiveInboxItem"), undefined);
    const { InboxArchiveReason: Reason } = proto;
    for (const [name, reason] of /** @type {const} */ ([
      ["not-worth-it", Reason.NOT_WORTH_IT],
      ["expected", Reason.EXPECTED],
      ["wrong", Reason.WRONG],
    ])) {
      calls = [];
      assert.equal((await archive(name, " A planned restart. ")).status, 200);
      const sent = requestOf("ArchiveInboxItem");
      assert.deepEqual([sent.reason, sent.note], [reason, "A planned restart."]);
    }
  });

  it("marks an item as useful and snoozes it for an offered time", async () => {
    await visit(`${path}?/heart`, { fields: [["hearted", "1"]] });
    assert.equal(requestOf("SetInboxHeart").isHearted, true);
    item.isHearted = true;
    assert.match((await visit(path)).body, /aria-pressed="true"[^>]*>\s*<span[^>]*>♥/);
    assert.equal((await visit(`${path}?/snooze`, { fields: [["hours", "25"]] })).status, 400);
    await visit(`${path}?/snooze`, { fields: [["hours", "168"]] });
    assert.equal(requestOf("SnoozeInboxItem").hours, 168);
  });
});

describe("item helpers", () => {
  it("moves with j and k and stops at the ends", () => {
    const before = { kind: /** @type {const} */ ("finding"), id: "a", title: "Before" };
    const next = { kind: /** @type {const} */ ("insight"), id: "1", title: "Next" };
    assert.equal(lib.neighbourOfKey("j", { previous: before, next }), next);
    assert.equal(lib.neighbourOfKey("k", { previous: before, next }), before);
    assert.equal(lib.neighbourOfKey("j", { previous: before, next: null }), null);
    assert.equal(lib.neighbourOfKey("x", { previous: before, next }), null);
  });

  it("copies the title only when it is part of the issue", () => {
    assert.equal(lib.promptText("Title", "Body", true), "# Title\n\nBody");
    assert.equal(lib.promptText("Title", "Body", false), "Body");
  });

  it("reads every answer to a start as a redirect or a visible problem", async () => {
    const { readFilingOutcome } = await vite.ssrLoadModule("/src/lib/sentinel.ts");
    const problem = "Verify your credentials.";
    for (const result of [
      { type: "failure", data: { problem } },
      { type: "error", error: { message: problem } },
      { message: problem },
    ]) {
      assert.deepEqual(readFilingOutcome(result), { kind: "failed", problem });
    }
    for (const result of [null, undefined, "", { type: "success" }, { type: "redirect" }]) {
      assert.deepEqual(readFilingOutcome(result), {
        kind: "failed",
        problem: "Could not file GitHub issue.",
      });
    }
    const location = `${path}?action=99`;
    assert.deepEqual(readFilingOutcome({ type: "redirect", location }), {
      kind: "redirect",
      location,
    });
  });
});
