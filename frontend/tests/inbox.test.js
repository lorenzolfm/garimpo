import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer as createHttpServer } from "node:http";
import { after, before, beforeEach, describe, it } from "node:test";
import { Server, ServerCredentials, status } from "@grpc/grpc-js";
import { createServer } from "vite";

const token = "test-admin-token";
const fingerprint = "a".repeat(64);
const suggestionId = "01900000-0000-7000-8000-000000000003";
const rpc = new Server();

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {import("node:http").Server} */
let http;
/** @type {string} */
let origin;
/** @type {typeof import("../src/lib/inbox")} */
let lib;
/** @type {typeof import("../src/lib/proto/garimpo/v1/loops")} */
let proto;
/** @type {{ method: string; request: any }[]} */
let calls;
/** @type {import("../src/lib/proto/garimpo/v1/loops").ListInboxResponse} */
let inbox;
/** @type {{ problems: number; isPartial: boolean }} */
let actNow;
/** @type {Record<string, { code: number; message: string }>} */
let refusals;

/** @param {number} minutes */
function ago(minutes) {
  return { seconds: BigInt(Math.floor(Date.now() / 1000) - minutes * 60), nanos: 0 };
}

/** @param {string} iso */
function at(iso) {
  return { seconds: BigInt(Date.parse(iso) / 1000), nanos: 0 };
}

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
        assert.deepEqual(call.metadata.get("authorization"), [`Bearer ${token}`]);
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
  proto = /** @type {typeof proto} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/loops.ts")
  );
  lib = /** @type {typeof lib} */ (await vite.ssrLoadModule("/src/lib/inbox.ts"));
  register(AdminService, () => ({ publicId: "admin", totpEnabled: true }));
  register(proto.LoopsService, (method, request) => {
    if (method === "CountActNow") return actNow;
    if (method === "GetInboxSummary") {
      return {
        actNow: actNow.problems,
        needsYou: inbox.needsYou,
        inFlight: inbox.inFlight,
        snoozed: inbox.snoozed,
        done: inbox.done,
        pendingByKind: { findings: 1, insights: 1, suggestions: 0 },
        isPartial: actNow.isPartial,
        missing: inbox.missing,
        isCut: inbox.isCut,
        sentinelPaused: inbox.sentinelPaused,
      };
    }
    calls.push({ method, request });
    switch (method) {
      case "ListInbox":
        return inbox;
      case "SetInboxGrade":
        return { grade: proto.InboxGrade.HIGH, reason: "You chose this grade." };
      default:
        return {};
    }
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

/**
 * @param {Partial<import("../src/lib/proto/garimpo/v1/loops").InboxMember>} member
 */
function member(member) {
  return proto.InboxMember.create({
    item: { kind: proto.InboxKind.FINDING, id: fingerprint },
    title: "Disk is 91% full",
    subject: "nas",
    state: proto.InboxState.SUGGESTED,
    grade: proto.InboxGrade.HIGH,
    ruledGrade: proto.InboxGrade.HIGH,
    reason: "It becomes critical if nobody acts.",
    startedAt: ago(130),
    changedAt: ago(5),
    ...member,
  });
}

/**
 * @param {import("../src/lib/proto/garimpo/v1/loops").InboxMember[]} members
 * @param {Partial<import("../src/lib/proto/garimpo/v1/loops").InboxRow>} [over]
 */
function row(members, over = {}) {
  const [{ title, grade, reason, startedAt }] = members;
  const shown = { title, grade, reason, startedAt, members, problems: 1 };
  return proto.InboxRow.create({ ...shown, ...over });
}

/**
 * @param {string} key
 * @param {string} name
 * @param {import("../src/lib/proto/garimpo/v1/loops").InboxRow[]} rows
 */
function group(key, name, rows, rowsTotal = rows.length) {
  return proto.InboxGroup.create({
    key,
    name,
    suggested: 4,
    inProgress: 5,
    readyForReview: 6,
    newByDay: [0, 0, 0, 0, 0, 1, 1, 0, 0, 1, 0, 0, 2, 2],
    rowsTotal,
    rows,
  });
}

function insight() {
  return member({
    item: { kind: proto.InboxKind.INSIGHT, id: "12" },
    title: "The lint check is slow",
    subject: "",
    projectSlug: "elo",
    grade: proto.InboxGrade.LOW,
    ruledGrade: proto.InboxGrade.LOW,
  });
}

function suggestion() {
  return member({
    item: { kind: proto.InboxKind.SUGGESTION, id: suggestionId },
    title: "Fake the <b>clock</b>",
    subject: "",
    projectSlug: "elo",
    loopName: "Trustworthy tests",
    state: proto.InboxState.READY_FOR_REVIEW,
    grade: proto.InboxGrade.MEDIUM,
    ruledGrade: proto.InboxGrade.MEDIUM,
  });
}

beforeEach(() => {
  calls = [];
  refusals = {};
  actNow = { problems: 0, isPartial: false };
  inbox = proto.ListInboxResponse.create({
    needsYou: 3,
    inFlight: 2,
    done: 9,
    snoozed: 1,
    projectSlugs: ["elo", "garimpo"],
    groups: [
      group("reliability", "Reliability", [row([member({})])], 12),
      group("tests", "Tests", [row([insight()])]),
      group("loop:1", "Trustworthy tests", [row([suggestion()])]),
    ],
  });
});

/**
 * @param {string} path
 * @param {{ cookie?: string; fields?: [string, string][] }} [options]
 */
async function visit(path, { cookie = "", fields } = {}) {
  const response = await fetch(`${origin}${path}`, {
    method: fields ? "POST" : "GET",
    headers: { cookie: `garimpo_session=${token}; ${cookie}`, origin, accept: "text/html" },
    body: fields ? new URLSearchParams(fields) : undefined,
    redirect: "manual",
  });
  const body = (await response.text()).replaceAll(/<!--[^>]*-->/g, "");
  return { status: response.status, headers: response.headers, body };
}

/** @param {string} method */
const requestOf = (method) => calls.find((call) => call.method === method)?.request;

describe("inbox page", () => {
  it("lists the three kinds together, each with its kind, grade and own page", async () => {
    const { status: code, body } = await visit("/inbox");
    assert.equal(code, 200);
    assert.equal(calls.length, 1);
    assert.equal(requestOf("ListInbox").tray, proto.InboxTray.NEEDS_YOU);
    assert.equal(requestOf("ListInbox").grouping, proto.InboxGrouping.GOAL);
    for (const page of [`finding/${fingerprint}`, "insight/12", `suggestion/${suggestionId}`]) {
      assert.match(body, new RegExp(`<a[^>]*href="/inbox/${page}"`));
    }
    for (const kind of ["Finding", "CI insight", "Suggestion"]) {
      assert.match(body, new RegExp(`>\\s*${kind}\\s*<`));
    }
    for (const grade of ["High", "Medium", "Low"]) {
      assert.match(body, new RegExp(`</svg>\\s*${grade}\\s*<`));
    }
    assert.match(body, /Fake the &lt;b>clock/);
    assert.match(body, /aria-current="page"[^>]*>\s*Needs you/);
  });

  it("shows each group with its counts, its week and a way to see all of it", async () => {
    const { body } = await visit("/inbox");
    assert.match(
      body,
      new RegExp(
        '<section[^>]*data-group="reliability"[^>]*>\\s*<h2[^>]*>\\s*' +
          '<button[^>]*aria-expanded="true"[^>]*aria-controls="[^"]+"',
      ),
    );
    assert.doesNotMatch(body, /<summary[^>]*>[\s\S]*?<h2/);
    assert.match(body, /5 new this week/);
    assert.match(body, /3 more than last week/);
    assert.match(body, /Suggestions <b[^>]*>4</);
    assert.match(body, /In progress <b[^>]*>5</);
    assert.match(body, /Ready for review <b[^>]*>6</);
    assert.match(body, /href="\/inbox\?group=reliability"[^>]*>\s*Show all 12/);
    assert.doesNotMatch(body, /Show all 1\b/);
  });

  it("offers Start only where a person can file, and it leads to the text to check", async () => {
    const { body } = await visit("/inbox");
    assert.match(body, new RegExp(`href="/inbox/finding/${fingerprint}#solutions"[^>]*>\\s*Start`));
    assert.match(body, /aria-label="Start: The lint check is slow"/);
    assert.doesNotMatch(body, /aria-label="Start: Fake the/);
  });

  it("pins what is critical above everything and says how long it is open", async () => {
    inbox.actNowTotal = 1;
    inbox.actNow = [
      row([
        member({ title: "shop is down", grade: proto.InboxGrade.CRITICAL, startedAt: ago(130) }),
      ]),
    ];
    const { body } = await visit("/inbox");
    assert.match(body, /open for\s*<time[^>]*title="[^"]+"[^>]*>2 h 10 min</);
    assert.ok(body.indexOf("shop is down") < body.indexOf("Disk is 91% full"));
    assert.doesNotMatch(body, /Nothing to act on now/);
  });

  it("is one quiet line when nothing is critical, and claims it only when it knows", async () => {
    const withWaiting = (await visit("/inbox")).body;
    assert.match(withWaiting, /Nothing critical\./);
    assert.doesNotMatch(withWaiting, /Nothing to act on now\./);

    inbox.needsYou = 0;
    inbox.groups = [];
    assert.match((await visit("/inbox")).body, /Nothing to act on now\./);

    inbox.sentinelPaused = true;
    const paused = (await visit("/inbox")).body;
    assert.match(paused, /Sentinel is paused/);
    assert.doesNotMatch(paused, /Nothing to act on now/);
    assert.doesNotMatch(paused, /Nothing critical/);
  });

  it("still shows the other sources when one is missing, and names it", async () => {
    inbox.missing = [proto.InboxKind.FINDING];
    const { status: code, body } = await visit("/inbox");
    assert.equal(code, 200);
    assert.match(body, /Sentinel findings didn't load/);
    assert.match(body, /something urgent may be missing/);
    assert.match(body, /The lint check is slow/);
    assert.doesNotMatch(body, /Nothing to act on now/);
  });

  it("opens a row that shares a cause to its members", async () => {
    const members = ["bazarr", "sonarr"].map((subject, index) =>
      member({
        item: { kind: proto.InboxKind.FINDING, id: String(index).repeat(64) },
        title: `${subject} keeps restarting`,
        subject,
      }),
    );
    inbox.groups = [
      group("reliability", "Reliability", [
        row(members, { title: "2 services restarting", sharesCause: true, problems: 2 }),
      ]),
    ];
    const { body } = await visit("/inbox");
    assert.match(
      body,
      /<button[^>]*aria-expanded="false"[^>]*>\s*<span[^>]*>\s*2 services restarting since /,
    );
    assert.match(body, /2 together/);
    assert.doesNotMatch(body, /aria-label="Start: 2 services/);
  });

  it("keeps the recommended fix out of collapsed rows so rows stay single-line", async () => {
    const fixed = member({ recommendedFix: "Delete <old> images" });
    const shared = ["bazarr", "sonarr"].map((subject, index) =>
      member({ item: { kind: proto.InboxKind.FINDING, id: String(index).repeat(64) }, subject }),
    );
    inbox.groups = [
      group("reliability", "Reliability", [
        row([fixed], { recommendedFix: "Delete <old> images" }),
        row(shared, { sharesCause: true, problems: 2, recommendedFix: "Add a second disk" }),
        row([insight()]),
      ]),
    ];
    const { body } = await visit("/inbox");
    const [mainHtml = ""] = body.match(/<main[\s\S]*?<\/main>/) ?? [];
    assert.doesNotMatch(mainHtml, /<span[^>]*>Fix:<\/span>/);
    assert.doesNotMatch(mainHtml, /Delete &lt;old> images/);
    assert.doesNotMatch(mainHtml, /Add a second disk/);
    assert.match(mainHtml, /2 together/);
  });

  it("keeps correlation notes out of collapsed rows and omits since on events", async () => {
    const members = ["api", "blog", "cart"].map((subject, index) =>
      member({
        item: { kind: proto.InboxKind.FINDING, id: String(index).repeat(64) },
        title: `${subject} restarted 4 times in the last hour`,
        subject,
      }),
    );
    const note = "node-1 restarted at 09:12 UTC, just before these programs did.";
    const title = "3 programs restarted at the same time";
    inbox.groups = [
      group("reliability", "Reliability", [
        row(members, { title, sharesCause: true, isEvent: true, problems: 3, note }),
      ]),
    ];
    const { body } = await visit("/inbox");
    assert.match(body, /restarted at the same time\s*<\/span>/, "an event has no since");
    const [found = ""] = body.match(/restarted at the same time\s*<\/span>[^]*?<\/li>/) ?? [];
    assert.doesNotMatch(found, /node-1 restarted at 09:12 UTC/);
    assert.doesNotMatch(found, /Fix:/);
  });

  it("counts a finding and the insight made from it as one problem", async () => {
    const pair = row([
      member({ grade: proto.InboxGrade.CRITICAL, state: proto.InboxState.FILED }),
      member({
        item: { kind: proto.InboxKind.INSIGHT, id: "12" },
        title: "Clean the disk",
        state: proto.InboxState.FILED,
      }),
    ]);
    inbox.actNowTotal = 1;
    inbox.actNow = [pair];
    inbox.groups = [];
    const { body } = await visit("/inbox?tray=in-flight");
    assert.doesNotMatch(body, /together|Only the 1/);
    assert.doesNotMatch(body, /aria-label="Start:/);
    assert.match(body, /Nothing else is in flight/);
    inbox.actNowTotal = 5;
    assert.match((await visit("/inbox?tray=in-flight")).body, /Only the 1 that have been open/);
  });

  it("filters muted findings, so that they can still be found", async () => {
    const { body } = await visit("/inbox?tray=done&kind=finding&state=muted");
    const { tray, kind, state } = requestOf("ListInbox");
    assert.deepEqual(
      [tray, kind, state],
      [proto.InboxTray.DONE, proto.InboxKind.FINDING, proto.InboxState.MUTED],
    );
    assert.match(body, /<option[^>]*value="muted"[^>]*selected/);
  });

  it("keeps what stopped on its own in a closed group after the list", async () => {
    assert.doesNotMatch((await visit("/inbox")).body, /Stopped on its own/);
    inbox.stopped = [
      row([
        member({
          title: "Pool was empty",
          state: proto.InboxState.STOPPED,
          startedAt: at("2026-12-20T03:10:00Z"),
          stoppedAt: at("2026-12-20T04:25:00Z"),
          comebacks: 1,
        }),
      ]),
    ];
    inbox.stoppedTotal = 1;
    const { body } = await visit("/inbox");
    const [group = ""] = body.match(/<details[^>]*data-group="stopped"[^]*?<\/details>/) ?? [];
    assert.doesNotMatch(group, /^<details[^>]*\sopen/, "it is closed");
    assert.match(group, /<h2[^>]*>Stopped on its own<\/h2>\s*<span[^>]*>1</);
    assert.match(group, new RegExp(`href="/inbox/finding/${fingerprint}"[^>]*>\\s*Pool was empty`));
    assert.match(group, /started\s*<time datetime="2026-12-20T03:10:00[^>]*>Dec 20, 00:10</);
    assert.match(group, /stopped\s*<time[^>]*title="2026-12-20 01:25:00 GMT-3">Dec 20, 01:25</);
    assert.match(group, /came back once/);
    assert.doesNotMatch(group, /Start:|See everything/);
    assert.ok(body.indexOf("The lint check is slow") < body.indexOf(group));
    assert.match(body, /Needs you\s*<[^>]*>\s*3\s*</, "the count is the server's");
  });

  it("says when not all that stopped is here and leads to the rest", async () => {
    inbox.groups = [];
    inbox.stopped = [row([member({ state: proto.InboxState.STOPPED, stoppedAt: ago(60) })])];
    inbox.stoppedTotal = 51;
    const { body } = await visit("/inbox?q=disk");
    assert.match(body, /Only the newest 1 are here/);
    assert.match(body, /Nothing that needs you matches/);
    const [, href = ""] = body.match(/href="([^"]*)"[^>]*>\s*See everything that stopped/) ?? [];
    const { pathname, searchParams } = new URL(href.replaceAll("&amp;", "&"), origin);
    assert.equal(pathname, "/inbox");
    assert.deepEqual(Object.fromEntries(searchParams), {
      tray: "done",
      state: "stopped",
      q: "disk",
    });
  });

  it("says how often a finding came back", async () => {
    assert.doesNotMatch((await visit("/inbox")).body, /came back/);
    const note = "it stopped for now, but it keeps coming back";
    const held = { state: proto.InboxState.HELD, note, stoppedAt: ago(60), comebacks: 4 };
    inbox.groups = [group("reliability", "Reliability", [row([member(held)])])];
    const { body } = await visit("/inbox");
    assert.match(body, /title="in the last 7 days"[^>]*>\s*came back 4 times\s*</);
    assert.match(body, /Held: it stopped for now, but it keeps coming back/);
  });

  it("sends the search, the filters and the page to the server and keeps them", async () => {
    inbox.groups = [group("project:elo", "elo", [row([insight()])], 230)];
    const { body } = await visit(
      "/inbox?tray=in-flight&q=disk+full&project=elo&kind=finding&grade=high&state=filed" +
        "&group=project:elo&skip=50",
      { cookie: "inbox-grouping=project" },
    );
    const {
      tray,
      search,
      projectSlug,
      kind,
      grade,
      state,
      grouping,
      group: key,
      skip,
    } = requestOf("ListInbox");
    assert.deepEqual(
      [tray, search, projectSlug, kind, grade, state, grouping, key, skip],
      [
        proto.InboxTray.IN_FLIGHT,
        "disk full",
        "elo",
        proto.InboxKind.FINDING,
        proto.InboxGrade.HIGH,
        proto.InboxState.FILED,
        proto.InboxGrouping.PROJECT,
        "project:elo",
        50,
      ],
    );
    assert.match(body, /51–51/);
    assert.match(body, /of 230/);
    assert.match(body, /<a[^>]*href="[^"]*q=disk\+full[^"]*skip=51"[^>]*>Next/);
    assert.match(body, /<option[^>]*value="elo"[^>]*selected/);
  });

  it("drops what isn't a filter instead of failing", async () => {
    await visit("/inbox?tray=x&grade=urgent&state=closed&skip=-4");
    const { tray, grade, state, skip } = requestOf("ListInbox");
    assert.deepEqual([tray, grade, state, skip], [proto.InboxTray.NEEDS_YOU, 0, 0, 0]);
  });

  it("says what to do when a tray or a search is empty", async () => {
    inbox.groups = [];
    assert.match((await visit("/inbox")).body, /Nothing needs you/);
    assert.match((await visit("/inbox?tray=in-flight")).body, /Nothing is in flight/);
    assert.match((await visit("/inbox?tray=snoozed")).body, /Nothing is snoozed/);
    assert.match((await visit("/inbox?tray=done")).body, /Nothing is done yet/);
    const searched = (await visit("/inbox?q=zebra")).body;
    assert.match(searched, /Nothing matches/);
    assert.match(searched, /Clear the search and the filters/);
  });

  it("says so when an open group has nothing in the tray", async () => {
    inbox.groups = [group("reliability", "Reliability", [])];
    const { body } = await visit("/inbox?tray=snoozed&group=reliability");
    assert.match(body, /Nothing from this group is here/);
    const [card = ""] =
      body.match(/<section[^>]*data-group="reliability"[\s\S]*?<\/section>/) ?? [];
    assert.match(card, /<h2[^>]*>[\s\S]*?Reliability/);
    assert.doesNotMatch(card, /<h2[^>]*>\s*<button[^>]*aria-expanded/);
  });

  it("doesn't call the inbox empty while a source is missing", async () => {
    inbox.groups = [];
    inbox.missing = [proto.InboxKind.INSIGHT, proto.InboxKind.SUGGESTION];
    const { body } = await visit("/inbox");
    assert.match(body, /CI insights and Loop suggestions may have more/);
    assert.doesNotMatch(body, /Nothing needs you/);
  });

  it("is an error page when nothing loads", async () => {
    refusals.ListInbox = { code: status.UNAVAILABLE, message: "down" };
    const { status: code, body } = await visit("/inbox");
    assert.equal(code, 503);
    assert.match(body, /Something went wrong/);
  });

  it("asks for a session first", async () => {
    const response = await fetch(`${origin}/inbox`, { redirect: "manual" });
    assert.equal(response.status, 303);
    assert.equal(calls.length, 0);
  });
});

describe("inbox actions", () => {
  it("remembers the grouping and comes back to the same place", async () => {
    const answer = await visit("/inbox?/group&grade=high", { fields: [["by", "project"]] });
    assert.equal(answer.status, 303);
    assert.equal(answer.headers.get("location"), "/inbox?grade=high");
    const cookie = answer.headers.get("set-cookie") ?? "";
    assert.match(cookie, /inbox-grouping=project; Max-Age=31536000; Path=\/inbox/);
    assert.equal((await visit("/inbox?/group", { fields: [["by", "color"]] })).status, 400);
  });

  it("changes a grade, or goes back to the rules, and says what it is now", async () => {
    /** @param {string} grade @returns {[string, string][]} */
    const fields = (grade) => [
      ["kind", "finding"],
      ["id", fingerprint],
      ["grade", grade],
    ];
    const { body } = await visit("/inbox?/grade", { fields: fields("critical") });
    assert.match(body, /The grade is now High\. You chose this grade\./);
    const asked = requestOf("SetInboxGrade");
    assert.deepEqual(
      [asked.item.kind, asked.item.id, asked.grade],
      [proto.InboxKind.FINDING, fingerprint, proto.InboxGrade.CRITICAL],
    );
    calls = [];
    await visit("/inbox?/grade", { fields: fields("rules") });
    assert.equal(requestOf("SetInboxGrade").grade, proto.InboxGrade.UNSPECIFIED);
    calls = [];
    assert.equal((await visit("/inbox?/grade", { fields: fields("urgent") })).status, 400);
    assert.equal(requestOf("SetInboxGrade"), undefined);
  });

  it("says why a grade wasn't changed", async () => {
    refusals.SetInboxGrade = { code: status.NOT_FOUND, message: "It is gone" };
    const answer = await visit("/inbox?/grade", {
      fields: [
        ["kind", "insight"],
        ["id", "12"],
        ["grade", "low"],
      ],
    });
    assert.equal(answer.status, 404);
    assert.match(answer.body, /role="alert"/);
  });
});

describe("Act now in the navigation", () => {
  it("counts on every page, even a missing one, and stays quiet at zero", async () => {
    assert.doesNotMatch((await visit("/no-such-page")).body, /data-act-now/);
    actNow = { problems: 3, isPartial: false };
    assert.match(
      (await visit("/no-such-page")).body,
      /data-act-now[\s\S]{0,400}\(3 to act on now\)/,
    );
    actNow = { problems: 3, isPartial: true };
    assert.match((await visit("/no-such-page")).body, /at least 3 to act on now/);
  });

  it("never breaks a page when the count fails", async () => {
    refusals.GetInboxSummary = { code: status.UNAVAILABLE, message: "down" };
    const { status: code, body } = await visit("/inbox");
    assert.equal(code, 200);
    assert.doesNotMatch(body, /data-act-now/);
  });
});

describe("inbox helpers", () => {
  it("moves between rows with j and k and stops at the ends", () => {
    assert.equal(lib.nextRowIndex("j", -1, 3), 0);
    assert.equal(lib.nextRowIndex("k", -1, 3), 2);
    assert.equal(lib.nextRowIndex("j", 2, 3), 2);
    assert.equal(lib.nextRowIndex("k", 1, 3), 0);
    assert.equal(lib.nextRowIndex("j", -1, 0), null);
    assert.equal(lib.nextRowIndex("x", 0, 3), null);
  });

  it("writes ages and durations for people", () => {
    const now = Date.parse("2026-12-24T12:00:00Z");
    assert.equal(lib.ageText("2026-12-24T11:59:30Z", now), "now");
    assert.equal(lib.ageText("2026-12-24T11:01:00Z", now), "59 min");
    assert.equal(lib.ageText("2026-12-23T12:00:01Z", now), "23 h");
    assert.equal(lib.ageText("2026-12-20T11:00:00Z", now), "4 d");
    assert.equal(lib.ageText("2026-12-24T12:05:00Z", now), "now");
    assert.equal(lib.openForText("2026-12-24T11:59:30Z", now), "less than a minute");
    assert.equal(lib.openForText("2026-12-24T09:00:00Z", now), "3 h");
    assert.equal(lib.openForText("2026-12-22T09:30:00Z", now), "2 d 2 h");
  });

  it("says when something last happened", () => {
    const now = Date.parse("2026-12-24T12:00:00Z");
    assert.equal(lib.activityText("2026-12-24T11:59:30Z", now), "just now");
    assert.equal(lib.activityText("2026-12-24T09:00:00Z", now), "3 h ago");
    assert.equal(lib.activityText("2026-12-24T12:00:30Z", now), "just now");
    assert.equal(lib.activityText("2026-12-24T18:00:00Z", now), "in 6 h");
    assert.equal(lib.dueText("2026-12-26T12:00:00Z", now), "in 2 d");
    assert.equal(lib.dueText("2026-12-24T09:00:00Z", now), "due now");
  });

  it("takes a person as away after five minutes without input", () => {
    assert.equal(lib.isAway(0, lib.AWAY_AFTER_MS - 1), false);
    assert.equal(lib.isAway(0, lib.AWAY_AFTER_MS), true);
  });

  it("says since when in one zone, with the day when it isn't today", () => {
    const now = Date.parse("2026-12-24T01:00:00Z");
    assert.equal(lib.sinceText("2026-12-23T23:05:00Z", now, "America/Sao_Paulo"), "since 20:05");
    assert.equal(lib.sinceText("2026-12-23T23:05:00Z", now, "UTC"), "since Dec 23, 23:05");
    assert.equal(lib.momentText("2026-12-24T00:05:00Z", now, "UTC"), "00:05");
  });

  it("turns each severity into the grade word that the inbox shows", () => {
    const words = ["critical", "high", "warning", "info", "unknown"].map(lib.severityLabel);
    assert.deepEqual(words, ["Critical", "High", "Medium", "Low", "Not graded"]);
    assert.equal(lib.gradeOfSeverity("toString"), null);
  });

  it("names a check in words", () => {
    assert.equal(lib.checkName("container-restarts"), "Container restarts");
    assert.equal(lib.checkName("p95_latency"), "P95 latency");
  });

  it("counts the times that a finding came back in words", () => {
    assert.equal(lib.comebacksText(1), "came back once");
    assert.equal(lib.comebacksText(2), "came back 2 times");
  });

  it("compares this week with the one before", () => {
    assert.equal(
      lib.weekOf([...Array(7).fill(1), ...Array(7).fill(1)]).change,
      "same as last week",
    );
    assert.equal(
      lib.weekOf([...Array(7).fill(1), ...Array(7).fill(0)]).change,
      "7 fewer than last week",
    );
  });

  it("says what a held item waits for", () => {
    assert.equal(
      lib.stateText({ state: "held", note: "this hour's suggestions are used up" }),
      "Held: this hour's suggestions are used up",
    );
  });

  it("offers every grade, state and kind of the server", () => {
    /** @param {Record<string, string | number>} names */
    const count = (names) =>
      Object.values(names).filter((value) => typeof value === "number").length;
    assert.equal(lib.INBOX_GRADES.length + 1, count(proto.InboxGrade));
    assert.equal(lib.INBOX_STATES.length + 1, count(proto.InboxState));
    assert.equal(lib.INBOX_KINDS.length + 1, count(proto.InboxKind));
    assert.equal(lib.INBOX_TRAYS.length + 1, count(proto.InboxTray));
  });

  it("guards InboxRow Change grade submissions per member key", async () => {
    const { readFile } = await import("node:fs/promises");
    const source = await readFile(
      new URL("../src/lib/components/inbox/InboxRow.svelte", import.meta.url),
      "utf8",
    );
    assert.match(source, /const pendingGrades = new SvelteSet<string>\(\);/);
    assert.match(source, /if \(pendingGrades\.has\(key\)\)\s*\{\s*cancel\(\);\s*return;\s*\}/);
    assert.match(
      source,
      new RegExp(
        "action=\\{gradeAction\\}[\\s\\S]*?" +
          "use:enhance=\\{submittingGrade\\(\\(\\) => memberKey\\(item\\)\\)\\}" +
          "[\\s\\S]*?disabled=\\{isGrading\\}[\\s\\S]*?Change grade",
      ),
    );
  });
});
