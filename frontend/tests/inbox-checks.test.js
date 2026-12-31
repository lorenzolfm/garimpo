import assert from "node:assert/strict";
import { after, before, beforeEach, describe, it } from "node:test";
import { status } from "@grpc/grpc-js";
import { refused, startFakeGarimpo } from "./fake-garimpo.js";

const path = "/inbox/checks";
const fingerprint = "1234567890abcdef";
const digest = "ab".repeat(32);
const at = { seconds: 1_700_000_000n, nanos: 0 };

/** @type {Awaited<ReturnType<typeof startFakeGarimpo>>} */
let garimpo;
/** @type {typeof import("../src/lib/proto/garimpo/v1/inbox")} */
let inboxProto;
/** @type {typeof import("../src/lib/proto/garimpo/v1/sentinel")} */
let sentinel;
/** @type {string[]} */
let calls;
/** @type {Record<string, { code: number; message: string }>} */
let refusals;
/** @type {import("../src/lib/proto/garimpo/v1/inbox").InboxCheck[]} */
let checks;
/** @type {import("../src/lib/proto/garimpo/v1/sentinel").GetSentinelStatusResponse} */
let sentinelStatus;
/** @type {import("../src/lib/proto/garimpo/v1/sentinel").SentinelScorecard | undefined} */
let scorecard;
/** @type {import("../src/lib/proto/garimpo/v1/sentinel").SentinelChange} */
let change;
/** @type {import("../src/lib/proto/garimpo/v1/sentinel").DecideChangeRequest | undefined} */
let decided;
const lastDecided = () => decided;

/**
 * @param {string} method
 * @param {any} request
 */
function answerSentinel(method, request) {
  switch (method) {
    case "GetSentinelStatus":
      return sentinelStatus;
    case "GetLearning":
      return { scorecard, changes: [change] };
    case "DecideChange":
      if (request.digest !== change.digest) {
        const message = "the suggested change is different now: read it again";
        throw refused({ code: status.ABORTED, message });
      }
      decided = request;
      change = { ...change, status: [0, 2, 3, 4][request.decision] };
      return { change };
    case "SweepNow":
      return {
        findingsObserved: 2,
        probeFailures: 1,
        tally: sentinel.SentinelTally.create({ opened: 1, quieted: 2, kept: 9 }),
      };
    default:
      return {};
  }
}

before(async () => {
  garimpo = await startFakeGarimpo();
  const { vite, register } = garimpo;
  const admin = await vite.ssrLoadModule("/src/lib/proto/garimpo/admin/v1/admin.ts");
  const control = await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/control.ts");
  inboxProto = /** @type {typeof inboxProto} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/inbox.ts")
  );
  sentinel = /** @type {typeof sentinel} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/sentinel.ts")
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
    noted((method) => (method === "ListInbox" || method === "ListSourceChecks" ? { checks } : {})),
  );
  register(sentinel.SentinelService, noted(answerSentinel), false);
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
  scorecard = decided = undefined;
  const { InboxCheckSource: Source } = inboxProto;
  checks = [
    { source: Source.SENTINEL, checkedAt: at },
    { source: Source.INSIGHTS, checkedAt: { ...at, seconds: at.seconds + 3_600n } },
  ];
  sentinelStatus = sentinel.GetSentinelStatusResponse.create({
    budget: {
      suggestedLastHour: 2,
      maxPerHour: 5,
      suggestedLastDay: 4,
      maxPerDay: 20,
      criticalLastHour: 1,
      criticalLastDay: 3,
    },
    lastSweep: {
      findingsObserved: 7,
      probeFailures: 1,
      failedProbes: [{ probe: "api-errors", error: "Loki said <b>no</b>" }],
      tally: { opened: 1, held: 6 },
      stepsTotal: 30,
      steps: [
        {
          fingerprint,
          title: "Disk is 91% full",
          decided: sentinel.SentinelDecided.HELD,
          reason: "this hour's suggestions are used up",
          issueUrl: "https://github.com/acme/ops/issues/42",
        },
        { fingerprint: "f".repeat(16), title: "", decided: 1, issueUrl: "javascript:alert(1)" },
      ],
    },
  });
  change = {
    id: 5n,
    title: "Change threshold of api-errors from 5 to 9",
    status: 1,
    evidence: ["Nobody acted on api: <b>errors</b> (measured 7)"],
    affected: 6,
    fileText: '[[metric_probe]]\nname = "api-errors"\nthreshold = 9\n',
    fingerprints: [fingerprint],
    digest,
    suggestedAt: at,
  };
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
  it("runs both sweeps once and says what each one found", async () => {
    const body = await checkNow();
    assert.equal(calls.filter((method) => method === "SweepNow").length, 1);
    assert.equal(calls.filter((method) => method === "SweepInsights").length, 1);
    assert.match(body, /Sentinel checked/);
    assert.match(body, /It saw 2 findings, and 3 changed\. 1 probe failed\./);
    assert.match(body, /CI insights checked/);
    assert.match(body, /3 new, 4 updated\./);
    assert.ok(calls.lastIndexOf("ListInbox") > calls.lastIndexOf("SweepInsights"));
  });

  it("still runs the other source when one fails, and names the one that failed", async () => {
    refusals.SweepNow = { code: status.UNAVAILABLE, message: "down" };
    let body = await checkNow();
    assert.match(body, /Sentinel failed/);
    assert.match(body, /Sentinel is temporarily unavailable/);
    assert.match(body, /CI insights checked/);

    refusals = {
      SweepInsights: { code: status.FAILED_PRECONDITION, message: "Grafana <said> no" },
    };
    body = await checkNow();
    assert.match(body, /Sentinel checked/);
    assert.match(body, /CI insights failed/);
    assert.match(body, /Grafana &lt;said> no/);
  });

  it("skips Sentinel while it is paused, and says why", async () => {
    sentinelStatus.pause = { pausedAt: at, reason: "Noisy deploy" };
    assert.match(await checkNow(), /Sentinel skipped.*It is paused, so it was skipped: Noisy/);
    assert.ok(!calls.includes("SweepNow"));
    assert.ok(calls.includes("SweepInsights"));
  });

  it("checks the probes of the projects even without a sentinel.toml", async () => {
    sentinelStatus = sentinel.GetSentinelStatusResponse.create({});
    assert.match(await checkNow(), /Sentinel checked.*It saw 2 findings/);
    assert.equal(calls.filter((method) => method === "SweepNow").length, 1);
  });

  it("keeps the place in the inbox, and is one big button on a phone", async () => {
    const body = await read("/inbox?tray=done&kind=finding");
    assert.match(body, /<form[^>]*action="\?\/check&amp;tray=done&amp;kind=finding"/);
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
    assert.match(await read("/inbox"), /Last checked <time[^>]*datetime="2023-11-14T22:13:20/);
    checks = [checks[1]];
    assert.match(await read("/inbox"), /Last checked .*Sentinel never ran\./);
    checks = [];
    assert.match(await read("/inbox"), /Never checked\./);
  });

  it("names the source that keeps failing, since when and why", async () => {
    checks[1].failure = { since: at, error: "Grafana answered <502>" };
    const body = await read("/inbox");
    assert.match(body, /CI insights can't be checked/);
    assert.match(
      body,
      /It started to fail .*="2023-11-14 19:13:20 GMT-3">\d+ d ago<.*Grafana answered &lt;502/,
    );
    assert.doesNotMatch(body, /Sentinel can't be checked/);
  });
});

describe("checks page", () => {
  it("requires a signed-in admin", async () => {
    const anonymous = await fetch(garimpo.origin + path, { redirect: "manual" });
    assert.equal(anonymous.status, 303);
    assert.match(anonymous.headers.get("location") ?? "", /^\/login/);
  });

  it("shows the budgets, with the share of the critical ones", async () => {
    const body = await read();
    assert.match(body, /This hour<\/dt> <dd[^>]*>2 of 5</);
    assert.match(body, /Today<\/dt> <dd[^>]*>4 of 20</);
    assert.match(body, /Critical, this hour<\/dt> <dd[^>]*>1 of 5</);
    assert.match(body, /Critical, today<\/dt> <dd[^>]*>3 of 20</);
  });

  it("shows what the last sweep decided, with a link to each finding", async () => {
    const body = await read();
    assert.match(body, /It saw 7 findings, and 1 check failed\./);
    assert.match(body, /title="api-errors"[^>]*>Api errors<\/span>: Loki said &lt;b>no/);
    assert.match(body, /href="\/inbox\/finding\/1234567890abcdef"[^>]*>\s*Disk is 91% full/);
    assert.match(body, /this hour's suggestions are used up/);
    assert.match(body, /href="https:\/\/github\.com\/acme\/ops\/issues\/42"/);
    assert.match(
      body,
      new RegExp(`href="/inbox/finding/${"f".repeat(16)}"[^>]*>\\s*${"f".repeat(16)}`),
    );
    assert.doesNotMatch(body, /javascript:/);
    assert.match(body, /Only the first 2 of 30 are here\./);
  });

  it("says that Sentinel is paused, that it never swept, or what it can't do", async () => {
    sentinelStatus.pause = { pausedAt: at, reason: "Noisy <deploy>" };
    sentinelStatus.lastSweep = undefined;
    const paused = await read();
    assert.match(paused, /Sentinel was paused <time[^>]*>\d+ d ago<.*Noisy &lt;deploy>/);
    assert.match(paused, /No sweep yet\./);
    sentinelStatus = sentinel.GetSentinelStatusResponse.create({});
    const missing = await read();
    assert.match(missing, /Sentinel isn't set up on this server yet\. .*it can't file issues/);
    assert.doesNotMatch(missing, /sentinel\.toml|SENTINEL_|\bprobes?\b/);
  });

  it("shows when each source last worked and which one fails", async () => {
    checks = [{ ...checks[0], failure: { since: at, error: "Prometheus is down" } }];
    const body = await read();
    assert.match(body, /Failing.*Last worked .*It started to fail .*Prometheus is down/);
    assert.match(body, /CI insights<\/span>.*Never worked yet/);
    assert.ok(calls.includes("ListSourceChecks"));
    assert.ok(!calls.includes("ListInbox"));
  });

  it("still shows the rest when one part doesn't load", async () => {
    refusals.GetSentinelStatus = { code: status.UNAVAILABLE, message: "down" };
    let body = await read();
    assert.match(body, /Sentinel is temporarily unavailable/);
    assert.match(body, /Last worked/);
    assert.match(body, /Change threshold of api-errors/);
    refusals = { ListSourceChecks: { code: status.INTERNAL, message: "broken" } };
    body = await read();
    assert.match(body, /2 of 5/);
    assert.doesNotMatch(body, /Last worked|Never worked/);
    assert.ok(!calls.includes("ListInbox"));
  });

  it("refuses malformed source checks without breaking the rest of the page", async () => {
    const { InboxCheckSource: Source } = inboxProto;
    for (const malformed of [
      [
        { source: Source.SENTINEL, checkedAt: at },
        { source: Source.SENTINEL, checkedAt: at },
      ],
      [{ source: Source.SENTINEL }],
      [{ source: Source.SENTINEL, failure: { error: "Prometheus is down" } }],
      [{ source: Source.SENTINEL, failure: { since: at, error: "   " } }],
    ]) {
      checks = malformed;
      const body = await read();
      assert.match(body, /2 of 5/);
      assert.doesNotMatch(body, /Last worked|Never worked/);
    }
  });

  it("links back to the inbox", async () => {
    assert.match(await read(), /<a href="\/inbox"[^>]*>← Inbox/);
  });
});

describe("learning", () => {
  it("shows how useful the findings were", async () => {
    assert.match(await read(), /id="learning"/);
    assert.match(await read(), /No numbers yet/);
    const tallies = { raised: 9, acted: 2, dismissed: 3, ignored: 3, undecided: 1 };
    scorecard = {
      since: { seconds: 1_697_580_800n, nanos: 0 },
      until: at,
      total: { ...tallies, precision: 0.25, minutesToAction: 90 },
      fixes: { gone: 4, reduced: 0, unchanged: 1, tooEarly: 0, unknown: 0 },
      regrades: { up: 6, down: 7 },
      opinions: { useful: 11, notWorthIt: 12, expected: 13, wrong: 14 },
      probes: [
        {
          probe: "api-errors",
          project: "shop",
          kind: 1,
          tallies,
          regrades: { up: 2, down: 1 },
          opinions: { useful: 0, notWorthIt: 3, expected: 0, wrong: 1 },
        },
      ],
    };
    const body = await read();
    assert.match(body, /25%/);
    assert.match(body, />2 h</);
    assert.match(body, /metric · <a[^>]*href="\/projects\/shop"[^>]*>shop<\/a>/);
    assert.match(body, /Grade raised by a person<\/dt> <dd[^>]*>6</);
    assert.match(body, /Grade lowered by a person<\/dt> <dd[^>]*>7</);
    assert.match(body, /2 up, 1 down/);
    assert.match(body, /Expected<\/dt> <dd[^>]*>13</);
    assert.match(body, /3 not worth it, 1 wrong/);
  });

  it("refuses a precision that is not a ratio, and still shows the rest", async () => {
    const tallies = { raised: 1, acted: 1, dismissed: 0, ignored: 0, undecided: 0 };
    for (const precision of [Number.NaN, -0.5, 1.5]) {
      scorecard = { ...sentinel.SentinelScorecard.create(), total: { ...tallies, precision } };
      const body = await read();
      assert.doesNotMatch(body, /Is Sentinel worth your attention/);
      assert.match(body, /Last worked/);
    }
  });

  it("offers a suggested change with its evidence and applies nothing by itself", async () => {
    const body = await read();
    assert.match(body, /Change threshold of api-errors from 5 to 9/);
    assert.match(body, /Nobody acted on api: &lt;b/);
    assert.match(body, /threshold = 9/);
    assert.ok(body.includes(`href="/inbox/finding/${fingerprint}"`));
    assert.match(body, /aria-label="Accept: Change threshold/);
    assert.match(body, /aria-label="Reject: Change threshold/);
    for (const [button] of body.matchAll(/<button[^>]*aria-label="(?:Accept|Reject): [^>]*>/g)) {
      assert.match(button, /min-h-11/);
    }
    assert.doesNotMatch(body, /aria-label="Revert:/);
    assert.equal(decided, undefined);
  });

  it("accepts the change that was shown, and reverts it", async () => {
    /** @param {string} action @param {string} id @param {string} digest */
    const decide = (action, id, digest) =>
      garimpo.submit(`${path}?/${action}`, [
        ["id", id],
        ["digest", digest],
      ]);
    assert.equal((await decide("accept", "x", digest)).status, 400);
    assert.equal((await decide("accept", "5", "")).status, 400);
    assert.equal(decided, undefined);
    const stale = await decide("accept", "5", "cd".repeat(32));
    assert.equal(stale.status, 409);
    assert.match(stale.body, /read it again/);

    const accepted = await decide("accept", "5", digest);
    assert.equal(accepted.status, 200);
    assert.deepEqual([lastDecided()?.id, lastDecided()?.decision], [5n, 1]);
    assert.match(accepted.body, /It counts from the next sweep/);
    assert.match(accepted.body, /aria-label="Revert: Change threshold/);
    assert.doesNotMatch(accepted.body, /aria-label="Accept:/);

    assert.equal((await decide("revert", "5", digest)).status, 200);
    assert.equal(lastDecided()?.decision, 3);
    assert.match(await read(), /Rejected and reverted/);
  });

  it("rejects a change", async () => {
    const rejected = await garimpo.submit(`${path}?/reject`, [
      ["id", "5"],
      ["digest", digest],
    ]);
    assert.equal(rejected.status, 200);
    assert.equal(lastDecided()?.decision, 2);
  });

  it("reads ratios and times aloud", async () => {
    const { percent, timeToAction } = await garimpo.vite.ssrLoadModule("/src/lib/sentinel.ts");
    assert.deepEqual([percent(null), percent(0), percent(0.257)], ["—", "0%", "26%"]);
    assert.deepEqual([null, 0, 59, 60, 2_879, 4_320].map(timeToAction), [
      "—",
      "0 min",
      "59 min",
      "1 h",
      "2 days",
      "3 days",
    ]);
  });
});
