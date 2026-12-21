import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

const EXTRACTED_ELEMENTS_MAX = 64;

const NO_PUBLISHERS = {
  kind: /** @type {const} */ ("loaded"),
  inventory: { machines: [], machinesMax: 64, usedBytes: "0", maxBytes: "10737418240" },
};

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/run-detail-controls")} */
let runDetailControls;
/** @type {import("svelte").Component<any>} */
let runDetailPage;
/** @type {import("svelte").Component<any>} */
let runsPage;
/** @type {import("svelte").Component<any>} */
let projectsPage;
/** @type {import("svelte").Component<any>} */
let machinesPage;
/** @type {import("svelte").Component<any>} */
let adminPage;
/** @type {import("svelte").Component<any>} */
let adminTotpPage;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  runDetailControls = /** @type {typeof import("../src/lib/run-detail-controls")} */ (
    await vite.ssrLoadModule("/src/lib/run-detail-controls.ts")
  );
  runDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
  runsPage = (await vite.ssrLoadModule("/src/routes/runs/+page.svelte")).default;
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
  machinesPage = (await vite.ssrLoadModule("/src/routes/machines/+page.svelte")).default;
  adminPage = (await vite.ssrLoadModule("/src/routes/admin/+page.svelte")).default;
  adminTotpPage = (await vite.ssrLoadModule("/src/routes/admin/totp/+page.svelte")).default;
});

after(async () => {
  if (vite !== undefined) {
    await vite.close();
  }
});

/**
 * @param {string} value
 * @returns {string}
 */
function escapeRegExp(value) {
  assert.equal(typeof value, "string", "escapeRegExp value must be a string");
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/**
 * @param {string} html
 * @param {"a" | "button"} tagName
 * @returns {string[]}
 */
function extractElements(html, tagName) {
  assert.ok(html.length > 0, `expected non-empty HTML when extracting <${tagName}>`);
  const pattern = new RegExp(`<${tagName}\\b[^>]*>[\\s\\S]*?<\\/${tagName}>`, "g");
  const elements = [...html.matchAll(pattern)].map((match) => match[0]);
  assert.ok(
    elements.length <= EXTRACTED_ELEMENTS_MAX,
    `extracted <${tagName}> count ${elements.length} exceeded ${EXTRACTED_ELEMENTS_MAX}`,
  );
  return elements;
}

/**
 * @param {string} raw
 * @returns {string}
 */
function normalizeInnerText(raw) {
  return raw
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(/<[^>]+>/g, "")
    .replace(/&rarr;/g, "→")
    .replace(/\s+/g, " ")
    .trim();
}

/**
 * @param {string} html
 * @param {"a" | "button"} tagName
 * @param {string} expectedText
 * @param {{
 *   attrs?: Record<string, string>;
 *   booleanAttrs?: string[];
 *   classes?: string[];
 * }} expectations
 */
function assertSingleControl(html, tagName, expectedText, expectations) {
  assert.ok(expectedText.trim().length > 0, "expectedText must be non-empty");
  const elements = extractElements(html, tagName);
  const tagPattern = new RegExp(`^<${tagName}\\b([^>]*)>([\\s\\S]*?)<\\/${tagName}>$`);
  const attrs = Object.entries(expectations.attrs ?? {});
  const booleanAttrs = expectations.booleanAttrs ?? [];
  const classes = expectations.classes ?? [];

  const matching = elements.filter((elementHtml) => {
    const match = tagPattern.exec(elementHtml);
    if (match === null) {
      return false;
    }
    const [, openAttrs, innerHtml] = match;
    if (normalizeInnerText(innerHtml) !== expectedText) {
      return false;
    }
    for (const [name, value] of attrs) {
      const attrPattern = new RegExp(`\\b${escapeRegExp(name)}="${escapeRegExp(value)}"`);
      if (!attrPattern.test(openAttrs)) {
        return false;
      }
    }
    for (const name of booleanAttrs) {
      const boolPattern = new RegExp(`\\b${escapeRegExp(name)}(?=[\\s=/>]|$)`);
      if (!boolPattern.test(openAttrs)) {
        return false;
      }
    }
    if (classes.length > 0) {
      const classMatch = /\bclass="([^"]*)"/.exec(openAttrs);
      if (classMatch === null) {
        return false;
      }
      const tokenSet = new Set(classMatch[1].trim().split(/\s+/));
      for (const token of classes) {
        if (!tokenSet.has(token)) {
          return false;
        }
      }
    }
    return true;
  });

  assert.equal(
    matching.length,
    1,
    `expected 1 <${tagName}> with text "${expectedText}" and ${JSON.stringify(expectations)}, ` +
      `found ${matching.length}`,
  );
}

const sampleRun = {
  id: "142",
  projectId: "1",
  trigger: "push",
  refName: "refs/heads/main",
  headSha: "a8f3c1d9e0f1234567890abcdef1234567890abc",
  actor: "lorenzo",
  state: "running",
  priority: "high",
  cancelReason: null,
  createdAt: "2026-12-14T14:22:08.000Z",
  startedAt: "2026-12-14T14:22:10.000Z",
  finishedAt: null,
};

const sampleJob = {
  id: "job-1",
  name: "nix-flake-check",
  kind: "flake_check",
  state: "running",
  attempt: 1,
  maxAttempts: 1,
  workerId: "eu-west-01",
  exitCode: null,
  summary: null,
  leaseExpiresAt: null,
  startedAt: "2026-12-14T14:22:14.000Z",
  finishedAt: null,
};

describe("operational contrast and target sizes", () => {
  it("renders /runs/[id] with accessible tokens, min-h-9 targets, and log controls", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #142",
          run: sampleRun,
          jobs: [sampleJob],
          project: { slug: "garimpo", repository: "lorenzolfm/garimpo", mode: "gate" },
          workerNames: {},
        },
        form: null,
      },
    });

    assert.doesNotMatch(body, /\btext-zinc-500\b/);
    assert.doesNotMatch(body, /\btext-zinc-600\b/);
    assert.match(body, /text-fg-secondary/);
    assert.match(body, /text-fg-muted/);
    assert.match(body, /<h2\b[^>]*>\s*nix-flake-check\s*<\/h2>/);
    assertSingleControl(body, "a", "← Runs", {
      attrs: { href: "/runs" },
      classes: ["min-h-9"],
    });
    assertSingleControl(body, "button", "Cancel run", {
      attrs: { type: "button" },
      classes: ["min-h-9"],
    });
    assert.doesNotMatch(body, /action="\?\/cancel"/);
    assertSingleControl(body, "button", "Copy logs", {
      attrs: { type: "button", "aria-label": "Copy logs for nix-flake-check" },
      booleanAttrs: ["disabled"],
      classes: ["rounded-control", "bg-surface-subtle"],
    });
    assert.match(body, /<div class="relative">\s*<pre[^>]*tabindex="0"/);
    assert.match(body, /role="status"[^>]*aria-live="polite"[^>]*aria-atomic="true"/);
  });

  it("renders /runs with accessible table headers and min-h-7 run links", () => {
    const { body } = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          problem: null,
          runs: [sampleRun],
          projectSummaries: { 1: { slug: "garimpo", mode: "gate" } },
          projects: [],
          filters: { projectId: null, state: null },
          show: 50,
          paging: { state: "complete" },
        },
      },
    });

    assert.doesNotMatch(body, /\btext-zinc-500\b/);
    assert.match(body, /<thead[^>]*text-fg-muted/);
    assertSingleControl(body, "a", "#142", {
      attrs: { href: "/runs/142" },
      classes: ["min-h-7", "min-w-7"],
    });
  });

  it("renders /projects with accessible labels, placeholders, and min-h-7 repository link", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: null,
          projects: [
            {
              id: "1",
              slug: "garimpo",
              repository: "lorenzolfm/garimpo",
              githubRepoId: "1001",
              visibility: "public",
              labels: ["nix"],
              trustedAuthors: ["lorenzolfm"],
              allowForks: false,
              enabled: false,
              managedInGit: true,
              mode: "gate",
              defaultBranch: "main",
              appInstalled: true,
              appVisible: true,
              lastRunHasX8664LinuxChecks: null,
            },
          ],
          undeclaredState: { kind: "listed", repos: [] },
        },
        form: null,
      },
    });

    assert.doesNotMatch(body, /\btext-zinc-500\b/);
    assert.doesNotMatch(body, /\bplaceholder:text-zinc-600\b/);
    assert.match(body, /placeholder:text-fg-muted/);
    assertSingleControl(body, "a", "lorenzolfm/garimpo", {
      attrs: { href: "https://github.com/lorenzolfm/garimpo" },
      classes: ["min-h-7"],
    });
  });

  it("renders /machines with accessible table headers", () => {
    const { body } = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: null,
          workers: [
            {
              id: "7",
              name: "eu-west-01",
              status: "online",
              os: "linux",
              arch: "x86_64",
              cpuCores: 8,
              memoryMib: 16384,
              diskFreeMib: "102400",
              capabilities: ["nix"],
              labels: ["nix"],
              maxConcurrency: 2,
              paused: false,
              acceptingWork: true,
              lastHeartbeatAt: "2026-12-14T14:22:00.000Z",
              revokedAt: null,
            },
          ],
        },
      },
    });

    assert.doesNotMatch(body, /\btext-zinc-500\b/);
    assert.match(body, /<thead[^>]*text-fg-muted/);
  });

  it("renders /admin with min-h-9 card links and accessible cron metadata", () => {
    const { body } = render(adminPage, {
      props: {
        data: {
          pageTitle: "Admin",
          publicId: "adm_1234567890",
          totpEnabled: true,
          passkeys: { status: "ok", items: [] },
          crons: {
            status: "ok",
            items: [
              {
                key: "cleanup",
                intervalSeconds: 3600,
                timeoutSeconds: 300,
                state: { kind: "never_changed" },
              },
              {
                key: "sync",
                intervalSeconds: 600,
                timeoutSeconds: 60,
                state: {
                  kind: "changed",
                  enabled: true,
                  at: "2026-12-14T12:00:00.000Z",
                  by: "adm_1234567890",
                },
              },
            ],
          },
          permissions: { status: "ok", items: [], truncated: false },
        },
        form: null,
      },
    });

    assert.doesNotMatch(body, /\btext-zinc-500\b/);
    assert.doesNotMatch(body, /\btext-zinc-600\b/);
    assertSingleControl(body, "a", "Change password →", {
      attrs: { href: "/admin/password" },
      classes: ["min-h-9"],
    });
    assertSingleControl(body, "a", "Manage TOTP →", {
      attrs: { href: "/admin/totp" },
      classes: ["min-h-9"],
    });
    assertSingleControl(body, "a", "Manage passkeys →", {
      attrs: { href: "/admin/passkeys" },
      classes: ["min-h-9"],
    });
    assert.match(body, /text-fg-muted[^>]*>Never changed<\/span>/);
  });

  it("renders /admin/totp with accessible placeholders and shared CopyButton controls", () => {
    const { body } = render(adminTotpPage, {
      props: {
        form: {
          enrollment: {
            secret: "JBSWY3DPEHPK3PXP",
            otpauthUri: "otpauth://totp/garimpo:admin?secret=JBSWY3DPEHPK3PXP",
          },
        },
      },
    });

    assert.doesNotMatch(body, /\bplaceholder-zinc-500\b/);
    assert.match(body, /placeholder:text-fg-muted/);
    assertSingleControl(body, "button", "Copy secret", {
      attrs: { type: "button" },
      classes: ["rounded-control", "bg-surface-subtle"],
    });
    assertSingleControl(body, "button", "Copy URI", {
      attrs: { type: "button" },
      classes: ["rounded-control", "bg-surface-subtle"],
    });
  });
});

describe("run detail live log and cancel controls state machine", () => {
  it("enforces legal cancel confirmation transitions and resets on terminal or run change", () => {
    const { transitionCancelFlow } = runDetailControls;

    assert.equal(transitionCancelFlow("idle", { kind: "dismiss" }), "idle");
    assert.equal(transitionCancelFlow("idle", { kind: "submit" }), "idle");
    assert.equal(transitionCancelFlow("idle", { kind: "request" }), "confirming");
    assert.equal(transitionCancelFlow("confirming", { kind: "dismiss" }), "idle");
    assert.equal(transitionCancelFlow("confirming", { kind: "submit" }), "submitting");
    assert.equal(transitionCancelFlow("submitting", { kind: "dismiss" }), "submitting");
    assert.equal(transitionCancelFlow("submitting", { kind: "request" }), "submitting");
    assert.equal(transitionCancelFlow("submitting", { kind: "settled" }), "idle");
    assert.equal(transitionCancelFlow("submitting", { kind: "run_terminal" }), "idle");
    assert.equal(transitionCancelFlow("confirming", { kind: "run_changed" }), "idle");
  });

  it("tracks copied and failed copy feedback with scoped Label-in-Name labels", () => {
    const {
      clearCopyFeedbackIfMatching,
      copyButtonAriaLabel,
      copyButtonText,
      copyFeedbackCopied,
      copyFeedbackFailed,
    } = runDetailControls;

    const idle = /** @type {const} */ ({ kind: "idle" });
    assert.equal(copyButtonText(idle, "job-1"), "Copy logs");
    assert.equal(copyButtonAriaLabel(idle, "job-1", "clippy"), "Copy logs for clippy");

    const copied = copyFeedbackCopied("job-1");
    assert.equal(copyButtonText(copied, "job-1"), "Copied");
    assert.equal(copyButtonAriaLabel(copied, "job-1", "clippy"), "Copied logs for clippy");
    assert.equal(copyButtonText(copied, "job-2"), "Copy logs");
    assert.deepEqual(clearCopyFeedbackIfMatching(copied, "job-2"), copied);
    assert.deepEqual(clearCopyFeedbackIfMatching(copied, "job-1"), idle);

    const failed = copyFeedbackFailed("job-1");
    assert.equal(copyButtonText(failed, "job-1"), "Copy failed");
    assert.equal(copyButtonAriaLabel(failed, "job-1", "clippy"), "Copy failed for clippy");
    assert.deepEqual(clearCopyFeedbackIfMatching(failed, "job-1"), idle);

    assert.throws(() => copyFeedbackCopied("   "), /jobId must be non-empty/);
    assert.throws(() => copyButtonAriaLabel(idle, "job-1", ""), /jobName must be non-empty/);
  });

  it("bounds retries per stream and stops immediately on a closed source", () => {
    const { createStreamRetryBudget, isAutoScrollPaused } = runDetailControls;
    const budget = createStreamRetryBudget();
    assert.equal(budget.error(false, 0), "retrying");
    assert.equal(budget.error(false, 0), "retrying");
    assert.equal(budget.error(false, 0), "retrying");
    assert.equal(budget.error(false, 0), "disconnected");
    const reloaded = createStreamRetryBudget();
    assert.equal(reloaded.error(false, 0), "retrying");
    assert.equal(reloaded.error(true, 0), "disconnected");
    assert.equal(reloaded.error(false, 0), "disconnected");
    assert.equal(
      isAutoScrollPaused("disconnected", { scrollHeight: 1000, scrollTop: 0, clientHeight: 400 }),
      false,
    );
  });

  it("pauses auto-scroll only on active streams at or above the slack threshold", () => {
    const { SCROLL_SLACK_PX, isAutoScrollPaused } = runDetailControls;

    assert.equal(
      isAutoScrollPaused("live", { scrollHeight: 1000, scrollTop: 553, clientHeight: 400 }),
      false,
    );
    assert.equal(
      isAutoScrollPaused("live", { scrollHeight: 1000, scrollTop: 552, clientHeight: 400 }),
      true,
    );
    assert.equal(
      isAutoScrollPaused("retrying", { scrollHeight: 1000, scrollTop: 0, clientHeight: 400 }),
      true,
    );
    assert.equal(
      isAutoScrollPaused("ended", { scrollHeight: 1000, scrollTop: 0, clientHeight: 400 }),
      false,
    );
    assert.equal(
      isAutoScrollPaused("paused", { scrollHeight: 1000, scrollTop: 0, clientHeight: 400 }),
      false,
    );
    assert.throws(
      () =>
        isAutoScrollPaused(/** @type {any} */ ("unknown"), {
          scrollHeight: 1000,
          scrollTop: 0,
          clientHeight: 400,
        }),
      /unexpected variant/,
    );
    assert.throws(
      () => isAutoScrollPaused("live", { scrollHeight: 1000, scrollTop: 0, clientHeight: 400 }, -1),
      /slackPx must be finite/,
    );
    assert.throws(
      () =>
        isAutoScrollPaused(
          "live",
          { scrollHeight: Number.NaN, scrollTop: 0, clientHeight: 400 },
          SCROLL_SLACK_PX,
        ),
      /scroll metrics must be finite/,
    );
  });

  it("limits short-lived SSE reconnects but recovers from isolated drops", () => {
    const busy = runDetailControls.createStreamRetryBudget();
    const stable = runDetailControls.createStreamRetryBudget();
    for (let attempt = 0; attempt < 5; attempt++) {
      const now = attempt * 30_000;
      stable.open(now);
      assert.equal(stable.error(false, now + 15_000), "retrying");
      if (attempt < 4) {
        busy.open(now);
        assert.equal(busy.error(false, now + 10), attempt < 3 ? "retrying" : "disconnected");
      }
    }
  });

  it("serializes lastSeq cursors into the /runs/[id]/events query string", () => {
    const { buildRunEventsUrl, serializeStreamCursor } = runDetailControls;
    const empty = new Map();
    assert.equal(serializeStreamCursor(empty), "");
    assert.equal(buildRunEventsUrl("42", empty), "/runs/42/events");

    const cursors = new Map([
      ["12", 5n],
      ["3", 10n],
    ]);
    assert.equal(serializeStreamCursor(cursors), "3:10,12:5");
    const full = new Map(Array.from({ length: 128 }, (_, i) => [String(i + 1), 0n]));
    assert.equal(serializeStreamCursor(full).split(",").length, 128);
    full.set("129", 0n);
    assert.equal(buildRunEventsUrl("42", full), "/runs/42/events");
    assert.equal(buildRunEventsUrl("42", cursors), "/runs/42/events?lastEventId=3%3A10%2C12%3A5");
  });

  it("matches /, n, N, j, k shortcuts only outside editable targets and modifier chords", () => {
    const { matchRunDetailShortcut } = runDetailControls;
    const divTarget = { tagName: "DIV", isContentEditable: false };
    for (const target of [
      { tagName: "textarea" },
      { tagName: "SELECT" },
      { tagName: "OPTION" },
      { tagName: "DIV", isContentEditable: true },
      { tagName: "SPAN", closest: () => ({}) },
    ]) {
      assert.equal(matchRunDetailShortcut({ key: "j", target }), null);
      assert.equal(matchRunDetailShortcut({ key: "f", target }), null);
    }
    assert.equal(matchRunDetailShortcut({ key: "n", target: divTarget, isComposing: true }), null);

    assert.equal(matchRunDetailShortcut({ key: "f", target: divTarget }), "first_failure");
    assert.equal(matchRunDetailShortcut({ key: "f", ctrlKey: true, target: divTarget }), null);
    assert.equal(matchRunDetailShortcut({ key: "/", target: divTarget }), "focus_search");
    assert.equal(matchRunDetailShortcut({ key: "n", target: divTarget }), "next_match");
    assert.equal(matchRunDetailShortcut({ key: "N", target: divTarget }), "prev_match");
    assert.equal(matchRunDetailShortcut({ key: "j", target: divTarget }), "next_job");
    assert.equal(matchRunDetailShortcut({ key: "k", target: divTarget }), "prev_job");
    assert.equal(matchRunDetailShortcut({ key: "Escape", target: divTarget }), null);
    assert.equal(matchRunDetailShortcut({ key: "j", ctrlKey: true, target: divTarget }), null);
    assert.equal(matchRunDetailShortcut({ key: "n", metaKey: true, target: divTarget }), null);
    assert.equal(matchRunDetailShortcut({ key: "/", target: { tagName: "INPUT" } }), null);
  });
});
