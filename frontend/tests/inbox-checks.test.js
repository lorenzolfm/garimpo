import assert from "node:assert/strict";
import { after, before, beforeEach, describe, it } from "node:test";
import { status } from "@grpc/grpc-js";
import { refused, startFakeGarimpo } from "./fake-garimpo.js";

const path = "/inbox/checks";
const at = { seconds: 1_700_000_000n, nanos: 0 };

/** @type {Awaited<ReturnType<typeof startFakeGarimpo>>} */
let garimpo;
/** @type {typeof import("../src/lib/proto/garimpo/v1/inbox")} */
let inboxProto;
/** @type {string[]} */
let calls;
/** @type {Record<string, { code: number; message: string }>} */
let refusals;
/** @type {import("../src/lib/proto/garimpo/v1/inbox").InboxCheck[]} */
let checks;
before(async () => {
  garimpo = await startFakeGarimpo();
  const { vite, register } = garimpo;
  const admin = await vite.ssrLoadModule("/src/lib/proto/garimpo/admin/v1/admin.ts");
  const control = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts");
  inboxProto = /** @type {typeof inboxProto} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/inbox.ts")
  );
  /**
   * @param {(method: string, request: any) => object} answer
   * @returns {(method: string, request: any) => object}
   */
  const noted = (answer) => (method, request) => {
    calls.push(method);
    if (refusals[method]) throw refused(refusals[method]);
    return answer(method, request);
  };
  register(admin.AdminService, () => ({ publicId: "admin", totpEnabled: true }));
  register(
    inboxProto.LoopsService,
    noted((method) =>
      method === "ListInbox" || method === "ListSourceChecks" ? { checks } : { pendingByKind: {} },
    ),
  );
  register(
    control.ControlService,
    noted((method) => (method === "SweepInsights" ? { created: 3, updated: 4 } : {})),
    false,
  );
});

after(() => garimpo.stop());

beforeEach(() => {
  calls = [];
  refusals = {};
  const { InboxCheckSource: Source } = inboxProto;
  checks = [{ source: Source.INSIGHTS, checkedAt: { ...at, seconds: at.seconds + 3_600n } }];
});

/** @param {string} body */
const plain = (body) => body.replaceAll(/<!--[^>]*-->/g, "").replaceAll(/\s+/g, " ");

async function read(at = path) {
  const { status: code, body } = await garimpo.page(at);
  assert.equal(code, 200);
  return plain(body);
}

/** @param {string} action */
async function checkNow(action = "/inbox?/check") {
  const { status: code, body } = await garimpo.submit(action, []);
  assert.equal(code, 200);
  return plain(body);
}

describe("Check now", () => {
  it("runs the insight sweep once and reports the counts", async () => {
    await read("/inbox");
    const body = await checkNow();
    assert.equal(calls.filter((method) => method === "SweepInsights").length, 1);
    assert.match(body, /CI insights checked/);
    assert.match(body, /3 new, 4 updated\./);
    assert.ok(calls.lastIndexOf("ListInbox") > calls.lastIndexOf("SweepInsights"));
  });

  it("keeps the place in the inbox, and is one big button on a phone", async () => {
    const body = await read("/inbox?tray=done&kind=insight");
    assert.match(body, /<form[^>]*action="\?\/check&amp;tray=done&amp;kind=insight"/);
    const [button] = body.match(/<button[^>]*type="submit"[^>]*>\s*Check now/) ?? [];
    assert.match(button ?? "", /min-h-11/);
    assert.equal(body.match(/>\s*Check now\s*</g)?.length, 1);
    assert.match(body, /href="\/inbox\/checks"[^>]*min-h-11|min-h-11[^>]*href="\/inbox\/checks"/);
  });

  it("asks for a session", async () => {
    const response = await fetch(`${garimpo.origin}/inbox?/check`, {
      method: "POST",
      headers: { origin: garimpo.origin, accept: "text/html" },
      body: new URLSearchParams(),
      redirect: "manual",
    });
    assert.equal(response.status, 303);
    assert.match(response.headers.get("location") ?? "", /^\/login/);
    assert.deepEqual(calls, []);
  });

  it("says when the last sweep ran, and which source never did", async () => {
    assert.match(await read("/inbox"), /Last checked <time[^>]*datetime="2023-11-14T23:13:20/);
    checks = [];
    assert.match(await read("/inbox"), /Never checked\./);
  });

  it("names the source that keeps failing, since when and why", async () => {
    checks[0].failure = { since: at, error: "GitHub answered <502>" };
    const body = await read("/inbox");
    assert.match(body, /CI insights can't be checked/);
    assert.match(
      body,
      /It started to fail .*="2023-11-14 19:13:20 GMT-3">\d+ d ago<.*GitHub answered &lt;502/,
    );
  });
});

describe("checks page", () => {
  it("requires a signed-in admin", async () => {
    const anonymous = await fetch(garimpo.origin + path, { redirect: "manual" });
    assert.equal(anonymous.status, 303);
    assert.match(anonymous.headers.get("location") ?? "", /^\/login/);
  });

  it("shows when each source last worked and which one fails", async () => {
    checks = [{ ...checks[0], failure: { since: at, error: "GitHub is down" } }];
    const body = await read();
    assert.match(body, /Failing.*Last worked .*It started to fail .*GitHub is down/);
    assert.ok(calls.includes("ListSourceChecks"));
    assert.ok(!calls.includes("ListInbox"));
  });

  it("links back to the inbox", async () => {
    assert.match(await read(), /<a href="\/inbox"[^>]*>← Inbox/);
  });
});
