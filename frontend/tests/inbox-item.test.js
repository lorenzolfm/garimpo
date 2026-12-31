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
/** @type {typeof import("../src/lib/proto/garimpo/v1/inbox")} */
let proto;
/** @type {typeof import("../src/lib/proto/garimpo/v1/analyses")} */
let analyses;
/** @type {{ method: string; request: any }[]} */
let calls;
/** @type {import("../src/lib/proto/garimpo/v1/inbox").GetInboxItemResponse} */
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
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/inbox.ts")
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
    if (method === "GetInboxSummary") return { pendingByKind: {} };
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
  const { SolutionLevel: Level } = analyses;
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

  it("says when a finding stopped and how often it came back", async () => {
    assert.doesNotMatch((await visit(path)).body, /came back|>stopped </);
    assert.ok(item.member);
    item.member.stoppedAt = at;
    item.member.comebacks = 2;
    const { body } = await visit(path);
    assert.match(body, /stopped <time[^>]*>[^<]* ago</);
    assert.match(body, /came back 2 times in the last 7 days/);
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
        assert.doesNotMatch(
          card,
          new RegExp(`aria-label="Edit the prompt of solution ${letter}"[^>]*aria-pressed`),
        );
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
    assert.match(card, /<h4[^>]*>Problem<\/h4>\s*<p[^>]*>Way 0 &lt;b>here/);
    assert.match(card, /name="body"[^>]*value="## Problem\n\nWay 0 &lt;b>here&lt;\/b>"/);
    assert.match(card, new RegExp(`name="digest"[^>]*value="${digest}"`));
    assert.match(card, /Filed by garimpo\./);
    assert.match(body, /Start opens an issue in acme\/ops with the brief below\./);
    assert.match(body, /Nothing is sent before that\./);
    assert.equal(calls.length, 1);
  });

  it("keeps the full brief folded, and renders its Markdown", async () => {
    const [first, second] = [solution(0), solution(1)];
    assert.ok(first.text);
    first.text.body =
      "## Evidence\n\n| What | Value |\n| --- | --- |\n| Disk | **91%** |\n\n```sh\ndf -h\n```";
    item.solutions = [first, second];
    const { body } = await visit(path);
    const [card] = cardsOf(body);
    const [brief = ""] = card.match(/<details[^]*?<\/details>/) ?? [];
    assert.doesNotMatch(brief, /^<details[^>]*\sopen/);
    assert.match(brief, /<summary[^]*?Show the full brief/);
    assert.match(brief, /<th[^>]*>What<\/th>/);
    assert.match(brief, /<strong[^>]*>91%<\/strong>/);
    assert.match(brief, /<pre[^>]*><code>df -h<\/code><\/pre>/);
    assert.doesNotMatch(brief, /## Evidence|\*\*91|```/);
    for (const button of ["Edit the prompt of", "Copy the prompt of", "Start"]) {
      assert.ok(card.replace(brief, "").includes(`aria-label="${button} solution A`), button);
    }
  });

  it("answers what is wrong, why it matters and what to do, above the tabs", async () => {
    Object.assign(item, {
      whatIsWrong: "One payment in ten fails.",
      whyItMatters: "People can't pay with `card`.",
    });
    const { body } = await visit(path);
    const header = body.slice(body.indexOf("<h1"), body.indexOf('role="tablist"'));
    const text = header.replaceAll(/<[^>]*>/g, " ").replaceAll(/\s+/g, " ");
    assert.match(
      text,
      /What is wrong One payment in ten fails\. Metric Why it matters People can't pay with card/,
    );
    assert.match(text, /What to do Way 0 The pool runs out\. This gives it room\./);
    assert.match(text, /What garimpo found The pool has 5 connections\. Metric Failed run/);
    assert.equal(text.match(/One payment in ten fails/g)?.length, 1, "it isn't repeated");
    assert.match(header, /<code[^>]*>card<\/code>/);
    assert.match(header, /href="#solution-1"[^>]*>Way 0</);
    assert.equal(header.match(/aria-label="Source: /g)?.length, 3);
  });

  it("leaves out the answers that an older server doesn't give", async () => {
    const { body } = await visit(path);
    assert.doesNotMatch(body, /What is wrong|Why it matters/);
    assert.match(body, /What to do/);
    assert.match(body, /What garimpo found[^]*One payment in ten fails/);
  });

  it("says that it recommends nothing, and still offers a way to start", async () => {
    const start = { ...solution(0), title: "Find the cause", scope: undefined };
    Object.assign(item, {
      noRecommendation: "garimpo has no fix for this one. Look first at the pool's log.",
      solutions: [start],
      origin: proto.InboxOrigin.EVIDENCE,
    });
    const { body } = await visit(path);
    const header = body.slice(body.indexOf("<h1"), body.indexOf('role="tablist"'));
    assert.match(header, /What to do[^]*garimpo has no fix for this one\. Look first at the pool/);
    assert.match(header, /href="#solution-1"[^>]*>See where to start</);
    assert.doesNotMatch(body, /[Rr]ecommended solution|not rated/);
    const card = cardOf(body);
    assert.match(card, /Where to start/);
    assert.match(card, /aria-label="Start solution A: Find the cause"/);
    assert.match(card, /border-border-subtle/);
    assert.doesNotMatch(card, /border-fg-primary/);
    assert.match(body, /No model wrote this\. It is the evidence/);
  });

  it("recommends the runbook of an alert, and shows its steps once, in the solution", async () => {
    const text = "Restart the pool.\nkubectl -n shop rollout restart deploy/pool\n";
    item.sources.push(proto.InboxSource.create({ id: "runbook", label: "Runbook", text }));
    const summary = "Restart the pool. kubectl -n shop rollout …";
    const unrated = { impact: undefined, scope: undefined, risk: undefined };
    const first = { ...solution(0), ...unrated, title: "Follow the runbook", summary };
    Object.assign(item, {
      solutions: [{ ...first, isRunbook: true }, solution(1)],
      origin: proto.InboxOrigin.RUNBOOK,
    });
    const { body } = await visit(path);
    const header = body.slice(body.indexOf("<h1"), body.indexOf('role="tablist"'));
    assert.match(header, /href="#solution-1"[^>]*>Follow the runbook</);
    assert.match(header, /Step 1 of 2: Restart the pool\./);
    assert.doesNotMatch(header, /rollout …/);
    assert.match(body, /No model wrote this\. These are the steps of the runbook/);
    const [card, other] = cardsOf(body);
    assert.match(card, /Recommended solution[^]*From the runbook/);
    assert.match(card, /id="source-runbook"[^]*Restart the pool\./);
    assert.match(card, /Copy the command: kubectl -n shop rollout restart deploy\/pool"/);
    assert.match(card, /aria-label="Start solution A: Follow the runbook"/);
    assert.match(card, /aria-label="Edit the prompt of solution A"/);
    assert.match(card, /aria-label="Copy the prompt of solution A"/);
    assert.doesNotMatch(card, /not rated|rollout …/);
    assert.doesNotMatch(other, /From the runbook/);
    assert.equal(body.match(/id="source-runbook"/g)?.length, 1);
  });

  it("links a runbook that is only an address", async () => {
    const text = "https://wiki.example/runbooks/pool";
    item.sources.push(proto.InboxSource.create({ id: "runbook", label: "Runbook", text }));
    const { body } = await visit(path);
    assert.match(body, /href="https:\/\/wiki\.example\/runbooks\/pool" rel="noopener noreferrer"/);
    for (const [step, link] of [
      [" <https://wiki.example/a?b=c> ", "https://wiki.example/a?b=c"],
      ["http://wiki.example", "http://wiki.example"],
      ["See https://wiki.example/a", null],
      ["javascript:alert(1)", null],
      ["https://", null],
    ]) {
      assert.equal(lib.stepLink(/** @type {string} */ (step)), link);
    }
  });

  it("opens the header of a runbook with its first step", () => {
    const opening = (/** @type {string} */ text) =>
      lib.runbookOpening(
        /** @type {any} */ ({
          sources: [
            { id: "facts", text: "No." },
            { id: "runbook", text },
          ],
        }),
      );
    assert.equal(opening("Free the disk."), "Free the disk.");
    assert.equal(opening("Free the disk.\nRun it again."), "Step 1 of 2: Free the disk.");
    assert.equal(opening("kubectl get pods\nRead it."), "Step 1 of 2: `kubectl get pods`");
    assert.equal(opening("<https://wiki.example/a>"), "Open https://wiki.example/a");
    assert.equal(opening(""), null);
  });

  it("shows the runbook as numbered steps with a copy button for each command", async () => {
    item.sources.push(
      proto.InboxSource.create({
        id: "runbook",
        label: "Runbook",
        text:
          "kubectl -n shop describe pod api-0   # Events: which <mount>?\n" +
          "Check the workers (`garimpo admin worker list`) and\ntheir labels.",
      }),
    );
    const { body } = await visit(path);
    const [runbook = ""] = body.match(/<section[^>]*id="source-runbook"[^]*?<\/section>/) ?? [];
    assert.equal(runbook.match(/<li/g)?.length, 2);
    assert.match(runbook, /Events: which &lt;mount>\?/);
    assert.deepEqual(
      [...runbook.matchAll(/aria-label="Copy the command: ([^"]*)"/g)].map(([, it]) => it),
      ["kubectl -n shop describe pod api-0", "garimpo admin worker list"],
    );
    assert.doesNotMatch(body.replace(/<script[^]*$/, "").replace(runbook, ""), /their labels/);
  });

  it("says who wrote it when no model did, and never shows an empty tab", async () => {
    Object.assign(item, {
      origin: proto.InboxOrigin.EVIDENCE,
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
    assert.match(card, /<p[^>]*>It stopped\.<\/p>/);
    assert.doesNotMatch(card, /Edit the prompt|name="body"/);
    assert.match(body, /Start closes acme\/ops#42 with the brief below\./);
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

  it("keeps the technical detail of a fact folded, and its age short", async () => {
    const hours = { seconds: BigInt(Math.floor(Date.now() / 1000) - 6 * 3_600), nanos: 0 };
    item.sources = [
      proto.InboxSource.create({
        id: "e1",
        label: "Deploy time",
        text: "11 minutes on `acme-shop`. The limit is 10.",
        technicalDetail: 'max(deploy_seconds{project="acme-shop"}) / 60',
        at: hours,
      }),
      proto.InboxSource.create({ id: "e2", label: "Raw", text: '{"value":11,"unit":"min"}' }),
      proto.InboxSource.create({ id: "e3", label: "Long", text: "word ".repeat(200) }),
    ];
    const { body } = await visit(path);
    /** @param {string} id */
    const factOf = (id) => body.match(new RegExp(`<li[^>]*id="source-${id}"[^]*?</li>`))?.[0] ?? "";
    const [line, detail] = factOf("e1").split("<details");
    assert.match(line, /11 minutes on <code[^>]*>acme-shop<\/code>\. The limit is 10\./);
    assert.match(line, /<time[^>]*title="[^"]* GMT-3">6 h ago<\/time>/);
    assert.doesNotMatch(line, /deploy_seconds/);
    assert.match(detail, /^[^>]*>\s*<summary[^>]*>Technical detail[^]*deploy_seconds\{project=/);
    assert.doesNotMatch(detail, /^[^>]*\sopen/);
    assert.doesNotMatch(factOf("e2").split("<details")[0], /\{/);
    assert.match(factOf("e2"), /"value": 11,\n/);
    const [short, whole] = factOf("e3").split("<details");
    assert.ok((short.match(/word/g)?.length ?? 0) < 60);
    assert.equal(whole.match(/word/g)?.length, 200);
    assert.match(whole, /Show all of it/);
  });

  it("fits a phone: each button is big enough and long text wraps", async () => {
    item.solutions = [0, 1, 2].map(solution);
    const { body } = await visit(path);
    for (const [button] of body.matchAll(/<button[^>]*aria-label="(?:Start|Edit)[^>]*>/g)) {
      assert.match(button, /min-h-11/);
    }
    assert.match(body, /aria-label="Prompt of solution A"[^>]*wrap-anywhere/s);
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
  /** @param {string[][]} addresses */
  async function leadTo(addresses) {
    for (const [old, now] of addresses) {
      const { status: code, location } = await visit(old);
      assert.deepEqual([code, location], [308, now], old);
    }
  }

  it("returns 404 for retired pages", async () => {
    const id = "01900000-0000-7000-8000-000000000003";
    for (const old of [
      "/projects/elo/loops",
      "/projects/elo/loops/1",
      `/suggestions/${id}`,
      `/inbox/suggestion/${id}`,
    ]) {
      assert.equal((await visit(old)).status, 404, old);
    }
  });

  it("lead to the item, and keep what they carried", async () => {
    await leadTo([
      [`/sentinel/${fingerprint}`, path],
      [`/sentinel/${fingerprint}?action=99`, `${path}?action=99`],
      ["/insights?focus=12", "/inbox/insight/12"],
      ["/insights?project=elo&signal=metrics&focus=12", "/inbox/insight/12"],
    ]);
  });

  it("of the insights lead to the inbox with the project and the stage", async () => {
    const insights = "/inbox?kind=insight";
    const flying = "/inbox?tray=in-flight";
    const done = "/inbox?tray=done&kind=insight";
    await leadTo([
      ["/insights", insights],
      ["/insights?signal=fuzz", insights],
      ["/insights?project=elo", "/inbox?project=elo&kind=insight"],
      ["/insights?project=elo&signal=mutation", "/inbox?project=elo&kind=insight"],
      ["/insights?stage=open", `${insights}&state=suggested`],
      ["/insights?stage=issue_filed", `${flying}&kind=insight&state=filed`],
      [
        "/insights?stage=tracking&project=elo",
        `${flying}&project=elo&kind=insight&state=measuring`,
      ],
      ["/insights?stage=improved", `${done}&state=resolved`],
      ["/insights?stage=no_change", `${done}&state=resolved`],
      ["/insights?stage=worse&dismissed=1", `${done}&state=resolved`],
      ["/insights?dismissed=1", done],
      ["/insights?stage=constructor&focus=../admin", insights],
    ]);
  });

  it("of Sentinel lead to the inbox with the state", async () => {
    const findings = "/inbox?kind=finding";
    const flying = "/inbox?tray=in-flight&kind=finding&state=filed";
    const done = "/inbox?tray=done&kind=finding";
    await leadTo([
      ["/sentinel", findings],
      ["/sentinel?state=suggested", `${findings}&state=suggested`],
      ["/sentinel?state=held&severity=warning", `${findings}&state=held`],
      ["/sentinel?state=open&after=1700000000000000:1234567890abcdef", flying],
      ["/sentinel?state=quiet", flying],
      ["/sentinel?state=closedCompleted", `${done}&state=closed`],
      ["/sentinel?state=closedNotPlanned", `${done}&state=closed`],
      ["/sentinel?state=muted", `${done}&state=muted`],
      ["/sentinel?state=__proto__", findings],
      ["/sentinel/learning", "/inbox/checks#learning"],
    ]);
    assert.equal(calls.length, 0);
  });

  it("keep every filter that the inbox reads", async () => {
    const { parseInboxQuery, inboxHref } = await vite.ssrLoadModule("/src/lib/inbox.ts");
    const { insightsAddress, sentinelAddress } = await vite.ssrLoadModule(
      "/src/lib/old-addresses.ts",
    );
    const stages = ["open", "issue_filed", "tracking", "improved", "no_change", "worse"];
    const states = [
      "suggested",
      "held",
      "open",
      "quiet",
      "closedCompleted",
      "closedNotPlanned",
      "muted",
    ];
    for (const address of [
      ...stages.map((stage) => insightsAddress(new URLSearchParams({ stage }))),
      ...states.map((state) => sentinelAddress(new URLSearchParams({ state }))),
    ]) {
      const query = parseInboxQuery(new URL(address, origin).searchParams);
      assert.ok(query.state, address);
      assert.equal(inboxHref(query), address);
    }
  });
});

describe("one problem", () => {
  it("leads from the copy that nobody started to the finding", async () => {
    item.coveringFingerprint = fingerprint;
    const { status: code, location } = await visit("/inbox/insight/12");
    assert.deepEqual([code, location], [307, path]);
  });

  it("names the other item of the problem and says who started it", async () => {
    item.start = { oneofKind: "blockedReason", blockedReason: "Someone already started it." };
    item.sameProblem = [
      {
        item: { kind: proto.InboxKind.INSIGHT, id: "12" },
        title: "Give the <pool> room",
        isUnderWay: true,
      },
    ];
    const { body } = await visit(path);
    assert.match(body, /You can't start it: Someone already started it\./);
    assert.match(body, /Same problem: <a[^>]*href="\/inbox\/insight\/12"[^>]*>Give the &lt;pool>/);
    assert.match(body, /\(CI insight, already started\)/);
    assert.doesNotMatch(body, /aria-label="Start solution/);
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

  it("mutes and snoozes a finding in every state but muted, and unmutes that one", async () => {
    const { InboxState: State } = proto;
    assert.ok(item.member);
    for (const state of [State.SUGGESTED, State.HELD, State.FILED, State.SNOOZED, State.CLOSED]) {
      item.member.state = state;
      const { body } = await visit(path);
      assert.match(body, /<button[^>]*aria-expanded="false"[^>]*>\s*Archive/, State[state]);
      assert.match(body, /action="\?\/snooze"/, State[state]);
      assert.doesNotMatch(body, /action="\?\/unmute"/, State[state]);
    }
    item.member.state = State.MUTED;
    item.canUnmute = true;
    const { body } = await visit(path);
    assert.doesNotMatch(body, /action="\?\/snooze"|>\s*Archive\s*</);
    assert.match(body, /action="\?\/unmute"[^]*?<button[^>]*min-h-11[^>]*>\s*Unmute/);
    const unmuted = await visit(`${path}?/unmute`, { fields: [] });
    assert.equal(unmuted.status, 200);
    assert.match(unmuted.body, /Unmuted\. It is held until the next sweep decides\./);
    assert.equal(requestOf("UnmuteInboxItem").item.id, fingerprint);
  });

  it("dismisses an insight and hands it off from its page", async () => {
    const insight = "/inbox/insight/12";
    assert.ok(item.member);
    item.member.item = { kind: proto.InboxKind.INSIGHT, id: "12" };
    const started = await visit(`${insight}?/start`, {
      fields: start.filter(([name]) => name !== "digest"),
    });
    assert.equal(started.status, 200);
    assert.match(started.body, /Started\. The issue is filed\./);
    assert.equal(requestOf("StartInboxItem").item.id, "12");
    const dismissed = await visit(`${insight}?/archive`, { fields: [["reason", "not-worth-it"]] });
    assert.equal(dismissed.status, 200);
    const sent = requestOf("ArchiveInboxItem");
    assert.deepEqual([sent.item.kind, sent.item.id], [proto.InboxKind.INSIGHT, "12"]);
  });

  it("says why a finding couldn't be unmuted", async () => {
    refusals.UnmuteInboxItem = { code: status.FAILED_PRECONDITION, message: "It isn't muted." };
    const { body } = await visit(`${path}?/unmute`, { fields: [] });
    assert.match(body, /It isn't muted\./);
  });
});

describe("checking a fix", () => {
  /** @type {import("../src/lib/fix-check").PlanEdit} */
  let edit;

  beforeEach(() => {
    const { FixComparison, FixRole } = proto;
    item.plan = proto.FixPlan.create({
      digest: "0123456789abcdef",
      checks: [
        {
          title: "Errors",
          role: FixRole.PROBLEM,
          source: "Metrics",
          query: 'rate(errors{app="<b>"}[10m])',
          comparison: FixComparison.ABOVE,
          threshold: 5,
          windowMinutes: 10,
          before: 9,
        },
        {
          title: "Restarts",
          role: FixRole.GUARD,
          source: "Metrics",
          query: "restarts",
          comparison: FixComparison.ABOVE,
          threshold: 2,
          windowMinutes: 60,
        },
      ],
      watchHours: 24,
      watchHoursMin: 24,
      watchHoursMax: 720,
      checksMax: 8,
      starts: "garimpo waits until the fix runs.",
      notes: ["garimpo can't read a database here."],
    });
    edit = {
      digest: "0123456789abcdef",
      watchHours: 48,
      kept: [{ position: 0, comparison: "at-least", threshold: 2.5 }],
      added: [
        {
          title: "Queue",
          source: "database",
          query: "SELECT count(*) FROM queue",
          comparison: "above",
          threshold: 10,
        },
      ],
    };
  });

  function judged() {
    const { FixStage, FixVerdict } = proto;
    assert.ok(item.plan && item.member);
    item.member.state = proto.InboxState.GOT_WORSE;
    item.fix = proto.InboxFix.create({
      stage: FixStage.JUDGED,
      plan: item.plan,
      solution: "Way 0",
      startedAt: at,
      pullRequestUrl: "https://github.com/acme/ops/pull/8",
      pullRequestNumber: 8,
      mergedAt: at,
      deployedAt: at,
      version: "a".repeat(40),
      decision: {
        verdict: FixVerdict.WORSE,
        verdictOfGarimpo: FixVerdict.WORSE,
        reason: "Restarts: 7 now, 0 before.",
        at,
      },
      rows: [
        {
          check: item.plan.checks[0],
          beforeDeploy: { label: "", at, outcome: { oneofKind: "value", value: 12 } },
          readings: [
            { label: "Soon after", at, outcome: { oneofKind: "value", value: 1.5 } },
            { label: "At the end", at, outcome: { oneofKind: "unreadable", unreadable: "<i>" } },
          ],
          verdict: FixVerdict.CANT_TELL,
        },
        {
          check: item.plan.checks[1],
          atStart: { label: "", at, outcome: { oneofKind: "quiet", quiet: {} } },
          readings: [{ label: "Soon after", at, outcome: { oneofKind: "value", value: 7 } }],
          verdict: FixVerdict.WORSE,
        },
      ],
      rollBack: "Roll back pull request #8.",
      comment: "garimpo checked the fix: **Worse**.",
      canReopen: true,
      tried: [{ solution: "Way 9", verdict: FixVerdict.NOT_FIXED, reason: "Still 9.", at }],
    });
  }

  it("shows the plan before the start, with the query and the value before", async () => {
    const { body } = await visit(path);
    assert.match(body, /How garimpo checks the fix/);
    assert.match(body, /garimpo waits until the fix runs\./);
    assert.match(body, /Still a problem while the value is\s+> 5, over 10 minutes\. Before:\s+9\./);
    assert.match(body, /Worse if the value is\s+> 2, over 1 hour\./);
    assert.match(body, /rate\(errors\{app="&lt;b>"}\[10m]\)/);
    assert.match(body, /garimpo can't read a database here\./);
    assert.doesNotMatch(body, /Did the fix work\?/);
  });

  it("sends the plan as the person edited it, and refuses one it can't read", async () => {
    const start = (/** @type {string} */ plan) =>
      visit(`${path}?/start`, {
        fields: [
          ["option", "0"],
          ["digest", digest],
          ["title", "Mine"],
          ["body", "Words"],
          ["password", password],
          ["plan", plan],
        ],
      });
    const [added] = edit.added;
    for (const wrong of [
      "{",
      "[]",
      JSON.stringify({ ...edit, watchHours: -1 }),
      JSON.stringify({ ...edit, kept: [{ ...edit.kept[0], comparison: "equals" }] }),
      JSON.stringify({ ...edit, added: [{ ...added, threshold: "10" }] }),
      JSON.stringify({ ...edit, added: [{ ...added, source: "shell" }] }),
      JSON.stringify({ ...edit, digest: "x".repeat(70_000) }),
    ]) {
      assert.equal((await start(wrong)).status, 400, wrong.slice(0, 80));
    }
    assert.equal(requestOf("StartInboxItem"), undefined);
    assert.equal((await start(JSON.stringify(edit))).status, 303);
    const { plan } = requestOf("StartInboxItem");
    const { FixComparison, FixSource } = proto;
    assert.deepEqual([plan.digest, plan.watchHours], [edit.digest, 48]);
    assert.deepEqual(
      plan.checks.map((/** @type {any} */ { check }) => check),
      [
        {
          oneofKind: "kept",
          kept: { position: 0, comparison: FixComparison.AT_LEAST, threshold: 2.5 },
        },
        {
          oneofKind: "added",
          added: {
            title: "Queue",
            source: FixSource.DATABASE,
            query: "SELECT count(*) FROM queue",
            comparison: FixComparison.ABOVE,
            threshold: 10,
          },
        },
      ],
    );
  });

  it("shows each value before and after, the verdict and what to roll back", async () => {
    judged();
    const { body } = await visit(path);
    assert.match(body, /Did the fix work\?/);
    assert.match(body, /Restarts: 7 now, 0 before\./);
    assert.match(body, /Roll back pull request #8\./);
    const [table] = body.match(/<table[^]*?<\/table>/) ?? [];
    assert.ok(table, "expected DataTable markup for fix readings");
    assert.match(
      table,
      /<caption[^>]*class="sr-only"[^>]*>\s*Values before and after\s*<\/caption>/,
    );
    const [region] =
      body.match(/<div[^>]*role="region"[^>]*aria-label="Values before and after"[^>]*>/) ?? [];
    assert.ok(region, "expected accessible region wrapper around DataTable");
    assert.doesNotMatch(region, /\btabindex="0"/);
    const [, first, second] = (table ?? "").split("<tr>").slice(1);
    const cells = (/** @type {string} */ row) =>
      [...row.matchAll(/<td[^>]*>([^]*?)<\/td>/g)].map(([, cell]) =>
        cell
          .replaceAll(/<[a-z/][^>]*>/g, " ")
          .replaceAll(/\s+/g, " ")
          .trim(),
      );
    assert.deepEqual(cells(first).slice(0, 2), [
      "12 just before the deploy 9 at the start",
      "1.5 soon after Not read: &lt;i> at the end",
    ]);
    assert.match(cells(first)[2], /Can't tell/);
    assert.deepEqual(cells(second).slice(0, 2), ["Nothing found at the start", "7 soon after"]);
    assert.match(cells(second)[2], /Worse/);
    assert.match(body, /href="https:\/\/github\.com\/acme\/ops\/pull\/8"/);
    assert.match(body, /Already tried[^]*Not fixed[^]*Way 9[^]*Still 9\./);
    assert.match(body, /garimpo checked the fix: \*\*Worse\*\*\./);
    assert.doesNotMatch(body, />\s*Check now\s*</);
    for (const method of ["AnswerFixIssue", "OverruleFix", "CheckFixNow"]) {
      assert.equal(requestOf(method), undefined, "looking at the page does nothing");
    }
  });

  it("offers Check now while garimpo can't tell which version runs", async () => {
    judged();
    assert.ok(item.fix);
    item.fix.stage = proto.FixStage.STUCK;
    item.fix.stuckReason = "garimpo can't tell which version runs.";
    item.fix.decision = undefined;
    const { body } = await visit(path);
    assert.match(body, /can't tell which version runs/);
    assert.match(body, />\s*Check now\s*</);
    assert.equal((await visit(`${path}?/checkNow`, { fields: [] })).status, 200);
    assert.equal(requestOf("CheckFixNow").item.id, fingerprint);
  });

  it("lets a person overrule each verdict", async () => {
    const overrule = (/** @type {string} */ verdict) =>
      visit(`${path}?/overrule`, { fields: [["verdict", verdict]] });
    assert.equal((await overrule("great")).status, 400);
    assert.equal(requestOf("OverruleFix"), undefined);
    const { FixVerdict } = proto;
    for (const [name, verdict] of /** @type {const} */ ([
      ["fixed", FixVerdict.FIXED],
      ["not-fixed", FixVerdict.NOT_FIXED],
      ["worse", FixVerdict.WORSE],
      ["cant-tell", FixVerdict.CANT_TELL],
    ])) {
      calls = [];
      assert.equal((await overrule(name)).status, 200);
      assert.equal(requestOf("OverruleFix").verdict, verdict);
    }
  });

  it("answers on GitHub only on a click, with a fresh proof for a finding", async () => {
    const answer = (
      /** @type {string} */ where,
      /** @type {string} */ what,
      /** @type {[string, string][]} */ ...more
    ) => visit(`${where}?/answerFix`, { fields: [["answer", what], ...more] });
    assert.equal((await answer(path, "delete", ["password", password])).status, 400);
    assert.equal((await answer(path, "comment")).status, 400);
    assert.equal((await answer(path, "comment", ["password", "wrong"])).status, 403);
    assert.equal(requestOf("AnswerFixIssue"), undefined);
    const { FixAnswer } = proto;
    assert.equal((await answer(path, "comment", ["password", password])).status, 303);
    assert.equal(requestOf("AnswerFixIssue").answer, FixAnswer.COMMENT);
    calls = [];
    assert.equal((await answer("/inbox/insight/12", "reopen")).status, 200);
    assert.equal(requestOf("AnswerFixIssue").answer, FixAnswer.REOPEN);
  });

  it("has a name for each new state", async () => {
    const { InboxState: State } = proto;
    for (const [state, name] of /** @type {const} */ ([
      [State.VERIFYING, "Verifying"],
      [State.FIXED, "Fixed"],
      [State.NOT_FIXED, "Not fixed"],
      [State.GOT_WORSE, "Got worse"],
      [State.CANT_TELL, "Can't tell"],
      [State.CHECK_NOW, "Check now"],
    ])) {
      assert.ok(item.member);
      item.member.state = state;
      const { body } = await visit(path);
      assert.ok(body.includes(name), name);
    }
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

  it("splits a runbook into commands and steps", () => {
    /** @type {[string, (string | [string, string | null])[]][]} */
    const runbooks = [
      [
        "kubectl -n shop get pods -l app=api\nkubectl -n shop describe pod api-0   # quota?",
        [
          ["kubectl -n shop get pods -l app=api", null],
          ["kubectl -n shop describe pod api-0", "quota?"],
        ],
      ],
      [
        "Raise the container's memory limit or find the leak:\ncompare its working set with it.",
        ["Raise the container's memory limit or find the leak: compare its working set with it."],
      ],
      [
        "Below 15% free on / the kubelet deletes images.\nFind what grew: `du -xhd1 /nix` on it.",
        [
          "Below 15% free on / the kubelet deletes images.",
          "Find what grew: `du -xhd1 /nix` on it.",
        ],
      ],
      [
        "SELECT relname FROM pg_class\n  WHERE relkind = 'r' LIMIT 10;\nCheck the table that grew.",
        [
          ["SELECT relname FROM pg_class\n  WHERE relkind = 'r' LIMIT 10;", null],
          "Check the table that grew.",
        ],
      ],
      [
        "argocd app diff shop; argocd app get shop   # which one differs\nA failed hook blocks it.",
        [
          ["argocd app diff shop; argocd app get shop", "which one differs"],
          "A failed hook blocks it.",
        ],
      ],
      [
        "kubectl -n shop describe pod api-0, then the logs of its pods.",
        [["kubectl -n shop describe pod api-0", "then the logs of its pods."]],
      ],
      [
        "kubectl top pods -A --sort-by=memory | head\n/machines shows which workers are online.",
        [
          ["kubectl top pods -A --sort-by=memory | head", null],
          "/machines shows which workers are online.",
        ],
      ],
      [
        "1. Open the run\n2. Read its log\n\n```sh\njournalctl -u api \\\n  --since today\n```",
        ["Open the run", "Read its log", ["journalctl -u api \\\n  --since today", null]],
      ],
      ["- Save it\n\n```\n- name: api\n```", ["Save it", ["- name: api", null]]],
      [
        "SELECT the slow query first,\nthen read its plan",
        [["SELECT the slow query first,", null], "then read its plan"],
      ],
      ["garimpo never retries it.", ["garimpo never retries it."]],
      ["", []],
    ];
    for (const [text, expected] of runbooks) {
      const steps = lib
        .runbookSteps(text)
        .map((step) => (step.kind === "text" ? step.text : [step.command, step.note]));
      assert.deepEqual(steps, expected, text);
    }
  });

  it("splits code from text only where it is closed", () => {
    assert.deepEqual(lib.textParts("Run `df -h` now"), [
      { isCode: false, text: "Run " },
      { isCode: true, text: "df -h" },
      { isCode: false, text: " now" },
    ]);
    assert.deepEqual(lib.textParts("a ` b"), [{ isCode: false, text: "a ` b" }]);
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

  it("keeps archive draft on failure/error and resets on success/redirect", () => {
    const draft = {
      isOpen: true,
      reason: /** @type {const} */ ("expected"),
      note: "Planned maintenance window.",
    };
    const afterFailure = lib.archiveAfterSubmit(draft, "failure");
    assert.deepEqual(afterFailure, draft);
    assert.notEqual(afterFailure, draft);
    const afterError = lib.archiveAfterSubmit(draft, "error");
    assert.deepEqual(afterError, draft);
    assert.notEqual(afterError, draft);
    assert.deepEqual(lib.archiveAfterSubmit(draft, "success"), {
      isOpen: false,
      reason: null,
      note: "",
    });
    assert.deepEqual(lib.archiveAfterSubmit(draft, "redirect"), {
      isOpen: false,
      reason: null,
      note: "",
    });
    assert.throws(
      () => lib.archiveAfterSubmit({ isOpen: false, reason: null, note: "" }, "failure"),
      /Invariant violation/,
    );
    assert.throws(
      () =>
        lib.archiveAfterSubmit(
          {
            isOpen: true,
            reason: /** @type {any} */ ("bogus"),
            note: "",
          },
          "failure",
        ),
      /Invariant violation/,
    );
    assert.throws(
      () => lib.archiveAfterSubmit(draft, /** @type {any} */ ("unexpected")),
      /Invariant violation/,
    );
  });

  it("dismisses archive on bare Escape when open and idle, and focuses a connected trigger", () => {
    assert.equal(lib.shouldDismissArchiveOnKey({ key: "Escape" }, true, "none"), true);
    assert.equal(lib.shouldDismissArchiveOnKey({ key: "Escape" }, false, "none"), false);
    assert.equal(lib.shouldDismissArchiveOnKey({ key: "Escape" }, true, "action"), false);
    assert.equal(lib.shouldDismissArchiveOnKey({ key: "Escape" }, true, "archive"), false);
    assert.equal(
      lib.shouldDismissArchiveOnKey({ key: "Escape", isComposing: true }, true, "none"),
      false,
    );
    assert.equal(
      lib.shouldDismissArchiveOnKey({ key: "Escape", defaultPrevented: true }, true, "none"),
      false,
    );
    for (const modifier of ["altKey", "ctrlKey", "metaKey", "shiftKey"]) {
      assert.equal(
        lib.shouldDismissArchiveOnKey({ key: "Escape", [modifier]: true }, true, "none"),
        false,
      );
    }
    assert.equal(lib.shouldDismissArchiveOnKey({ key: "Enter" }, true, "none"), false);
    assert.throws(
      () => lib.shouldDismissArchiveOnKey({ key: "Escape" }, true, /** @type {any} */ ("other")),
      /Invariant violation/,
    );

    let focused = 0;
    const connected = { isConnected: true, focus: () => (focused += 1) };
    const disconnected = { isConnected: false, focus: () => (focused += 1) };
    assert.equal(lib.restoreArchiveTriggerFocus(undefined), false);
    assert.equal(lib.restoreArchiveTriggerFocus(null), false);
    assert.equal(lib.restoreArchiveTriggerFocus(disconnected), false);
    assert.equal(focused, 0);
    assert.equal(lib.restoreArchiveTriggerFocus(connected), true);
    assert.equal(focused, 1);
  });

  it("isolates sibling actions from archive draft and wires note/focus/pending", async () => {
    const { readFile } = await import("node:fs/promises");
    const source = await readFile(
      new URL("../src/lib/components/inbox/ItemHeader.svelte", import.meta.url),
      "utf8",
    );
    assert.match(source, /action="\?\/heart"[^>]*use:enhance=\{submittingAction\}/);
    assert.match(source, /action="\?\/unmute"[^>]*use:enhance=\{submittingAction\}/);
    assert.match(source, /action="\?\/snooze"[\s\S]*?use:enhance=\{submittingAction\}/);
    assert.match(
      source,
      new RegExp(
        'action="\\?/archive"[\\s\\S]*?use:enhance=\\{submittingArchive\\}' +
          "[\\s\\S]*?onkeydown=\\{handleArchiveKeydown\\}",
      ),
    );
    assert.match(
      source,
      new RegExp(
        "<Button[\\s\\S]*?bind:element=\\{archiveButton\\}" +
          "[\\s\\S]*?disabled=\\{isPending\\}[\\s\\S]*?>\\s*Archive",
      ),
    );
    assert.match(source, /\{#if isArchiveOpen\}/);
    assert.match(source, /<TextInput[\s\S]*?name="note"[\s\S]*?bind:value=\{note\}/);
    assert.match(source, /\{isArchivingPending \? "Archiving…" : "Archive it"\}/);
    assert.match(
      source,
      /disabled=\{isPending\}[\s\S]*?onclick=\{\(\) => void closeArchiveAndRestoreFocus\(\)\}/,
    );
  });

  it("guards FixResult answer forms and ItemDetail checkNow against double submit", async () => {
    const { readFile } = await import("node:fs/promises");
    const [fixResultSource, itemDetailSource, solutionCardSource] = await Promise.all([
      readFile(new URL("../src/lib/components/inbox/FixResult.svelte", import.meta.url), "utf8"),
      readFile(new URL("../src/lib/components/inbox/ItemDetail.svelte", import.meta.url), "utf8"),
      readFile(new URL("../src/lib/components/inbox/SolutionCard.svelte", import.meta.url), "utf8"),
    ]);
    assert.match(
      fixResultSource,
      /<DataTable[\s\S]*?variant="embedded"[\s\S]*?caption="Values before and after"/,
    );
    assert.match(
      fixResultSource,
      new RegExp(
        'action="\\?/answerFix"[^>]*use:enhance=\\{submittingAnswer\\}' +
          "[\\s\\S]*?disabled=\\{isPending\\}[\\s\\S]*?Reopen the issue",
      ),
    );
    assert.match(
      fixResultSource,
      new RegExp(
        'action="\\?/answerFix"[^>]*use:enhance=\\{submittingAnswer\\}' +
          "[\\s\\S]*?disabled=\\{isPending\\}[\\s\\S]*?Add this comment",
      ),
    );
    assert.match(fixResultSource, /if \(isPending\)\s*\{\s*input\.cancel\(\);\s*return;\s*\}/);
    assert.match(fixResultSource, /if \(cancelled\)\s*\{\s*isPending = false;\s*return;\s*\}/);
    assert.match(itemDetailSource, /if \(isCheckingNow\)\s*\{\s*cancel\(\);\s*return;\s*\}/);
    assert.match(
      itemDetailSource,
      new RegExp(
        'action="\\?/checkNow"[^>]*use:enhance=\\{checkingNow\\}' +
          "[\\s\\S]*?disabled=\\{isCheckingNow\\}[\\s\\S]*?Check now",
      ),
    );
    assert.doesNotMatch(solutionCardSource, /aria-pressed=\{isEditing\}/);
  });
});
