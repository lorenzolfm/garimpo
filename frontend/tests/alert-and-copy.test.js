import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

const TAG_SCAN_STEPS_MAX = 4096;
const EXTRACTED_ELEMENTS_MAX = 64;

const NO_PUBLISHERS = {
  kind: /** @type {const} */ ("loaded"),
  inventory: { machines: [], machinesMax: 64, usedBytes: "0", maxBytes: "10737418240" },
};

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("svelte").createRawSnippet} */
let createRawSnippet;
/** @type {typeof import("../src/lib/copy-button")} */
let copyButton;
/** @type {import("svelte").Component<any>} */
let AlertBanner;
/** @type {import("svelte").Component<any>} */
let CopyButton;
/** @type {import("svelte").Component<any>} */
let machinesPage;
/** @type {import("svelte").Component<any>} */
let runsPage;
/** @type {import("svelte").Component<any>} */
let runDetailPage;
/** @type {import("svelte").Component<any>} */
let projectsPage;
/** @type {import("svelte").Component<any>} */
let adminPage;
/** @type {import("svelte").Component<any>} */
let passkeysPage;
/** @type {import("svelte").Component<any>} */
let totpPage;

/** @param {string} text */
const textSnippet = (text) => createRawSnippet(() => ({ render: () => `<span>${text}</span>` }));

/**
 * Extract each `<div ... role="<role>" ...>...</div>` block with proper nested `<div>` depth
 * tracking so assertions stay scoped to a single alert/status banner element.
 * @param {string} html
 * @param {"alert" | "status"} role
 * @returns {string[]}
 */
function extractRoleDivs(html, role) {
  assert.ok(html.length > 0, `expected non-empty HTML when extracting role="${role}" divs`);
  const openPattern = new RegExp(`<div\\b[^>]*\\brole="${role}"[^>]*>`, "g");
  const divTagPattern = /<\/?div\b[^>]*>/g;
  /** @type {string[]} */
  const blocks = [];

  for (const startMatch of html.matchAll(openPattern)) {
    assert.ok(
      blocks.length < EXTRACTED_ELEMENTS_MAX,
      `extracted role="${role}" divs exceeded ${EXTRACTED_ELEMENTS_MAX}`,
    );
    const startIndex = startMatch.index;
    assert.ok(startIndex !== undefined, "regex match index must be defined");
    divTagPattern.lastIndex = startIndex + startMatch[0].length;

    let depth = 1;
    let steps = 0;
    let endIndex = -1;
    while (depth > 0) {
      steps += 1;
      assert.ok(steps <= TAG_SCAN_STEPS_MAX, `div tag scan exceeded ${TAG_SCAN_STEPS_MAX} steps`);
      const nextTag = divTagPattern.exec(html);
      assert.ok(nextTag !== null, `unclosed <div role="${role}"> in rendered HTML`);
      if (nextTag[0].startsWith("</")) {
        depth -= 1;
        if (depth === 0) {
          endIndex = divTagPattern.lastIndex;
        }
      } else {
        depth += 1;
      }
    }
    blocks.push(html.slice(startIndex, endIndex));
  }

  return blocks;
}

/**
 * @param {string} html
 * @param {string} expectedText
 */
function assertAlertBannerContaining(html, expectedText) {
  assert.ok(expectedText.trim().length > 0, "expectedText must be non-empty");
  const alerts = extractRoleDivs(html, "alert");
  const matching = alerts.filter((block) => block.includes(expectedText));
  assert.equal(
    matching.length,
    1,
    `expected 1 role="alert" banner containing "${expectedText}", found ${matching.length}`,
  );
}

/**
 * @param {string} html
 * @param {string} expectedLabel
 */
function assertCopyButtonMarkup(html, expectedLabel) {
  assert.ok(expectedLabel.trim().length > 0, "expectedLabel must be non-empty");
  const escaped = expectedLabel.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const wrapperPattern = new RegExp(
    `<span[^>]*class="inline-flex"[^>]*>[\\s\\S]*?` +
      `<button type="button"[^>]*>(?:<!--.*?-->|\\s)*${escaped}(?:<!--.*?-->|\\s)*</button>` +
      `[\\s\\S]*?` +
      `<span[^>]*role="status"[^>]*aria-live="polite"[^>]*aria-atomic="true"` +
      `[^>]*class="sr-only"[^>]*>` +
      `[\\s\\S]*?</span>[\\s\\S]*?</span>`,
  );
  assert.match(
    html,
    wrapperPattern,
    `expected CopyButton "${expectedLabel}" paired with persistent sr-only polite live region`,
  );
}

/**
 * Create a deferred promise with explicit resolve/reject handles for deterministic async tests.
 */
function deferred() {
  /** @type {() => void} */
  let resolve = () => {};
  /** @type {(error: unknown) => void} */
  let reject = () => {};
  const promise = new Promise((res, rej) => {
    resolve = () => res(undefined);
    reject = rej;
  });
  return { promise, resolve, reject };
}

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ({ createRawSnippet } = await vite.ssrLoadModule("svelte"));
  copyButton = /** @type {typeof import("../src/lib/copy-button")} */ (
    await vite.ssrLoadModule("/src/lib/copy-button.ts")
  );
  AlertBanner = (await vite.ssrLoadModule("/src/lib/components/ui/AlertBanner.svelte")).default;
  CopyButton = (await vite.ssrLoadModule("/src/lib/components/ui/CopyButton.svelte")).default;
  machinesPage = (await vite.ssrLoadModule("/src/routes/machines/+page.svelte")).default;
  runsPage = (await vite.ssrLoadModule("/src/routes/runs/+page.svelte")).default;
  runDetailPage = (await vite.ssrLoadModule("/src/routes/runs/[id]/+page.svelte")).default;
  projectsPage = (await vite.ssrLoadModule("/src/routes/projects/+page.svelte")).default;
  adminPage = (await vite.ssrLoadModule("/src/routes/admin/+page.svelte")).default;
  passkeysPage = (await vite.ssrLoadModule("/src/routes/admin/passkeys/+page.svelte")).default;
  totpPage = (await vite.ssrLoadModule("/src/routes/admin/totp/+page.svelte")).default;
});

after(async () => {
  if (vite !== undefined) {
    await vite.close();
  }
});

describe("AlertBanner", () => {
  it("defaults to role=alert for error tone", () => {
    const { body } = render(AlertBanner, {
      props: { tone: "error", children: textSnippet("Backend down") },
    });
    assertAlertBannerContaining(body, "Backend down");
    assert.match(body, /bg-status-error-bg/);
  });

  for (const [tone, expectedClass] of [
    ["status", "bg-status-neutral-bg"],
    ["warning", "bg-status-warning-bg"],
    ["ok", "bg-status-ok-bg"],
  ]) {
    it(`defaults to role=status for ${tone} tone`, () => {
      const { body } = render(AlertBanner, {
        props: { tone, children: textSnippet(`Notice: ${tone}`) },
      });
      const statuses = extractRoleDivs(body, "status");
      assert.equal(statuses.length, 1);
      assert.ok(statuses[0].includes(expectedClass), `expected ${expectedClass} in ${statuses[0]}`);
      assert.ok(statuses[0].includes(`Notice: ${tone}`));
    });
  }

  it("supports explicit role overrides between alert and status", () => {
    const urgentWarning = render(AlertBanner, {
      props: { tone: "warning", role: "alert", children: textSnippet("Disk nearly full") },
    }).body;
    assertAlertBannerContaining(urgentWarning, "Disk nearly full");
    assert.ok(urgentWarning.includes("bg-status-warning-bg"));

    const passiveError = render(AlertBanner, {
      props: { tone: "error", role: "status", children: textSnippet("Degraded") },
    }).body;
    const statuses = extractRoleDivs(passiveError, "status");
    assert.equal(statuses.length, 1);
    assert.ok(statuses[0].includes("Degraded"));
  });

  it("renders optional action snippet, pass-through attributes, and custom classes", () => {
    const action = createRawSnippet(() => ({
      render: () => `<button type="button">Retry</button>`,
    }));
    const { body } = render(AlertBanner, {
      props: {
        tone: "error",
        "aria-label": "Control plane notice",
        "data-reason": "unreachable",
        class: "mt-6",
        children: textSnippet("Unreachable"),
        action,
      },
    });
    const alerts = extractRoleDivs(body, "alert");
    assert.equal(alerts.length, 1);
    assert.match(alerts[0], /aria-label="Control plane notice"/);
    assert.match(alerts[0], /data-reason="unreachable"/);
    assert.match(alerts[0], /mt-6/);
    assert.match(alerts[0], /sm:justify-between/);
    assert.match(alerts[0], /<button type="button">Retry<\/button>/);
  });

  it("rejects unknown tones, prototype keys, invalid roles, and aria-live overrides", () => {
    for (const badTone of ["info", "toString", "constructor"]) {
      assert.throws(
        () =>
          render(AlertBanner, {
            props: { tone: badTone, children: textSnippet("Invalid") },
          }).body,
        /unknown AlertTone/,
      );
    }

    assert.throws(
      () =>
        render(AlertBanner, {
          props: { tone: "error", role: "banner", children: textSnippet("Invalid role") },
        }).body,
      /unknown AlertRole/,
    );

    assert.throws(
      () =>
        render(AlertBanner, {
          props: { tone: "error", "aria-live": "off", children: textSnippet("Silenced") },
        }).body,
      /manages live politeness via role/,
    );
  });
});

describe("CopyButton", () => {
  it("composes Button with additive classes, variant/size props, and aria-label", () => {
    const { body } = render(CopyButton, {
      props: {
        value: "SECRET",
        label: "Copy secret",
        ariaLabels: {
          idle: "Copy TOTP secret",
          copied: "Copied TOTP secret",
          failed: "Copy failed for TOTP secret",
        },
        statusMessage: "Secret key copied",
        variant: "primary",
        size: "md",
        class: "font-mono",
      },
    });
    assertCopyButtonMarkup(body, "Copy secret");
    assert.match(body, /aria-label="Copy TOTP secret"/);
    assert.match(body, /bg-accent/);
    assert.match(body, /px-4 py-2\.5 text-sm/);
    assert.match(body, /font-mono/);
    assert.match(body, /rounded-control/);
  });

  it("applies secondary sm Button defaults when optional props are omitted", () => {
    const { body } = render(CopyButton, {
      props: {
        value: "del_123",
        label: "Copy ID",
      },
    });
    assertCopyButtonMarkup(body, "Copy ID");
    assert.match(body, /border-border-control/);
    assert.match(body, /bg-surface-subtle/);
    assert.match(body, /hover:bg-surface-elevated/);
    assert.match(body, /px-3\.5 py-1\.5 text-xs/);
    assert.match(body, /rounded-control/);
  });

  it("supports lazy value functions on CopyButtonController", async () => {
    /** @type {string[]} */
    const writes = [];
    /** @type {import("../src/lib/copy-button").CopyButtonState[]} */
    const states = [];
    /** @type {unknown[]} */
    const errors = [];
    const controller = copyButton.createCopyButtonController({
      writeText: async (text) => {
        writes.push(text);
      },
      flushTick: async () => {},
      scheduleTimeout: () => 1,
      clearScheduledTimeout: () => {},
      onStateChange: (next) => states.push(next),
      onError: (err) => errors.push(err),
    });

    await controller.copy(() => "line-1\nline-2");
    assert.deepEqual(writes, ["line-1\nline-2"]);
    assert.deepEqual(states, ["copied"]);
    assert.deepEqual(errors, []);

    await controller.copy(() => {
      throw new Error("getter boom");
    });
    assert.equal(controller.getState(), "failed");
    assert.equal(errors.length, 1);
    controller.dispose();
  });

  it("rejects blank accessible labels and live-region messages", () => {
    const baseProps = {
      value: "SECRET",
      label: "Copy secret",
      copiedLabel: "Copied",
      failedLabel: "Copy failed",
      statusMessage: "Secret key copied",
      errorMessage: "Could not copy secret key",
    };

    for (const field of ["label", "copiedLabel", "failedLabel", "statusMessage", "errorMessage"]) {
      assert.throws(
        () => render(CopyButton, { props: { ...baseProps, [field]: "   " } }).body,
        new RegExp(`CopyButton ${field} must be non-empty`),
      );
    }

    const ariaLabels = { idle: "Copy key", copied: "Copied key", failed: "Copy failed for key" };
    for (const state of ["idle", "copied", "failed"]) {
      const props = { ...baseProps, ariaLabels: { ...ariaLabels, [state]: "   " } };
      assert.throws(
        () => render(CopyButton, { props }).body,
        new RegExp(`CopyButton ariaLabels\\.${state} must be non-empty`),
      );
    }
  });

  it("renders Button styles, size, and aria-label when variant is set", () => {
    const { body } = render(CopyButton, {
      props: {
        value: 'slug = "garimpo"',
        label: "Copy TOML",
        variant: "primary",
        size: "sm",
        ariaLabels: {
          idle: "Copy TOML snippet for lorenzolfm/garimpo",
          copied: "Copied TOML snippet for lorenzolfm/garimpo",
          failed: "Copy failed for lorenzolfm/garimpo",
        },
      },
    });
    assertCopyButtonMarkup(body, "Copy TOML");
    assert.match(body, /aria-label="Copy TOML snippet for lorenzolfm\/garimpo"/);
    assert.match(body, /bg-accent/);
    assert.match(body, /px-3\.5 py-1\.5 text-xs/);
    assert.doesNotMatch(body, /bg-surface-subtle/);
  });

  it("passes aria-label to the plain button only when ariaLabels is provided", () => {
    const withAria = render(CopyButton, {
      props: {
        value: "SECRET",
        label: "Copy",
        ariaLabels: {
          idle: "Copy secret token",
          copied: "Copied secret token",
          failed: "Copy failed for secret token",
        },
      },
    }).body;
    assertCopyButtonMarkup(withAria, "Copy");
    assert.match(withAria, /aria-label="Copy secret token"/);
    assert.match(withAria, /bg-surface-subtle/);

    const withoutAria = render(CopyButton, {
      props: {
        value: "SECRET",
        label: "Copy",
      },
    }).body;
    assert.doesNotMatch(withoutAria, /aria-label=/);
  });
});

describe("CopyButton state machine and async controller", () => {
  const sampleLabels = {
    label: "Copy secret",
    copiedLabel: "Copied",
    failedLabel: "Copy failed",
    statusMessage: "Secret key copied",
    errorMessage: "Could not copy secret key",
  };

  /**
   * Fake timer harness for deterministic timeout testing.
   */
  function createFakeTimers() {
    let nextId = 1;
    /** @type {Map<number, { callback: () => void; delayMs: number }>} */
    const scheduled = new Map();
    /** @type {number[]} */
    const cleared = [];

    return {
      scheduled,
      cleared,
      /**
       * @param {() => void} callback
       * @param {number} delayMs
       */
      scheduleTimeout(callback, delayMs) {
        const id = nextId;
        nextId += 1;
        scheduled.set(id, { callback, delayMs });
        return id;
      },
      /** @param {number} id */
      clearScheduledTimeout(id) {
        cleared.push(id);
        scheduled.delete(id);
      },
      fireAll() {
        const entries = [...scheduled.entries()];
        scheduled.clear();
        for (const [, entry] of entries) {
          entry.callback();
        }
      },
    };
  }

  it("derives coupled button and live-region text for every CopyButtonState", () => {
    assert.deepEqual(copyButton.resolveCopyButtonView("idle", sampleLabels), {
      buttonText: "Copy secret",
      statusText: "",
      ariaLabel: undefined,
    });
    assert.deepEqual(copyButton.resolveCopyButtonView("copied", sampleLabels), {
      buttonText: "Copied",
      statusText: "Secret key copied",
      ariaLabel: undefined,
    });
    assert.deepEqual(copyButton.resolveCopyButtonView("failed", sampleLabels), {
      buttonText: "Copy failed",
      statusText: "Could not copy secret key",
      ariaLabel: undefined,
    });
    assert.throws(
      () => copyButton.resolveCopyButtonView(/** @type {any} */ ("pending"), sampleLabels),
      /unexpected CopyButtonState/,
    );
  });

  it("resolves the aria-label for each state", () => {
    const withPerStateAria = {
      ...sampleLabels,
      ariaLabels: {
        idle: "Copy TOML snippet for org/alpha",
        copied: "Copied TOML snippet for org/alpha",
        failed: "Copy failed for org/alpha",
      },
    };
    assert.deepEqual(copyButton.resolveCopyButtonView("idle", withPerStateAria), {
      buttonText: "Copy secret",
      statusText: "",
      ariaLabel: "Copy TOML snippet for org/alpha",
    });
    assert.deepEqual(copyButton.resolveCopyButtonView("copied", withPerStateAria), {
      buttonText: "Copied",
      statusText: "Secret key copied",
      ariaLabel: "Copied TOML snippet for org/alpha",
    });
    assert.deepEqual(copyButton.resolveCopyButtonView("failed", withPerStateAria), {
      buttonText: "Copy failed",
      statusText: "Could not copy secret key",
      ariaLabel: "Copy failed for org/alpha",
    });
  });

  it("maps CopyButtonState and idle ButtonVariant to success and destructive feedback", () => {
    assert.equal(copyButton.resolveCopyButtonVariant("idle", "primary"), "primary");
    assert.equal(copyButton.resolveCopyButtonVariant("idle", "secondary"), "secondary");
    assert.equal(copyButton.resolveCopyButtonVariant("copied", "primary"), "success");
    assert.equal(copyButton.resolveCopyButtonVariant("copied", "secondary"), "success");
    assert.equal(copyButton.resolveCopyButtonVariant("failed", "primary"), "destructive");
    assert.equal(copyButton.resolveCopyButtonVariant("failed", "secondary"), "destructive");
    assert.throws(
      () => copyButton.resolveCopyButtonVariant(/** @type {any} */ ("pending"), "primary"),
      /unexpected CopyButtonState/,
    );
  });

  it("rejects non-positive or non-finite reset durations", () => {
    const timers = createFakeTimers();
    for (const badDuration of [0, -100, Number.NaN, Number.POSITIVE_INFINITY]) {
      assert.throws(
        () =>
          copyButton.createCopyButtonController({
            writeText: async () => {},
            flushTick: async () => {},
            scheduleTimeout: timers.scheduleTimeout,
            clearScheduledTimeout: timers.clearScheduledTimeout,
            onStateChange: () => {},
            onError: () => {},
            durationMs: badDuration,
          }),
        /durationMs must be finite and > 0/,
      );
    }
  });

  it("transitions idle -> copied -> idle and resets after COPY_FEEDBACK_DURATION_MS", async () => {
    const timers = createFakeTimers();
    /** @type {string[]} */
    const states = [];
    /** @type {string[]} */
    const written = [];
    let tickCount = 0;

    const controller = copyButton.createCopyButtonController({
      writeText: async (text) => {
        written.push(text);
      },
      flushTick: async () => {
        tickCount += 1;
      },
      scheduleTimeout: timers.scheduleTimeout,
      clearScheduledTimeout: timers.clearScheduledTimeout,
      onStateChange: (state) => states.push(state),
      onError: () => assert.fail("unexpected error callback"),
    });

    await controller.copy("TOP-SECRET");
    assert.deepEqual(written, ["TOP-SECRET"]);
    assert.equal(tickCount, 0);
    assert.deepEqual(states, ["copied"]);
    assert.equal(timers.scheduled.size, 1);
    assert.equal([...timers.scheduled.values()][0].delayMs, copyButton.COPY_FEEDBACK_DURATION_MS);

    timers.fireAll();
    assert.deepEqual(states, ["copied", "idle"]);
    assert.equal(controller.getState(), "idle");
  });

  it("handles unavailable clipboard, empty values, rejected writes, and sync throws", async () => {
    const failureCases = [
      { name: "unavailable clipboard", writeText: undefined, error: /API is unavailable/ },
      {
        name: "empty value",
        value: "",
        writeText: () => Promise.resolve(),
        error: /Cannot copy an empty value/,
      },
      {
        name: "empty lazy value",
        value: () => "",
        writeText: () => Promise.resolve(),
        error: /Cannot copy an empty value/,
      },
      {
        name: "rejected promise",
        writeText: () => Promise.reject(new Error("denied")),
        error: /denied/,
      },
      {
        name: "synchronous throw",
        writeText: () => {
          throw new Error("sync failure");
        },
        error: /sync failure/,
      },
    ];

    for (const testCase of failureCases) {
      const timers = createFakeTimers();
      /** @type {string[]} */
      const states = [];
      /** @type {unknown[]} */
      const errors = [];

      const controller = copyButton.createCopyButtonController({
        writeText: testCase.writeText,
        flushTick: async () => {},
        scheduleTimeout: timers.scheduleTimeout,
        clearScheduledTimeout: timers.clearScheduledTimeout,
        onStateChange: (state) => states.push(state),
        onError: (err) => errors.push(err),
      });

      await controller.copy(testCase.value ?? "SECRET-VALUE");
      assert.deepEqual(states, ["failed"], testCase.name);
      assert.equal(errors.length, 1, testCase.name);
      assert.match(String(errors[0]), testCase.error, testCase.name);
      assert.equal(timers.scheduled.size, 1, testCase.name);

      timers.fireAll();
      assert.deepEqual(states, ["failed", "idle"], testCase.name);
    }
  });

  it("clears live region, starts writeText before tick, and re-announces once", async () => {
    const timers = createFakeTimers();
    /** @type {string[]} */
    const events = [];
    let attempt = 0;

    const controller = copyButton.createCopyButtonController({
      writeText: () => {
        attempt += 1;
        events.push(`write:${attempt}`);
        if (attempt === 1) {
          return Promise.resolve();
        }
        return Promise.reject(new Error("denied on second click"));
      },
      flushTick: async () => {
        events.push("tick");
        await Promise.resolve();
      },
      scheduleTimeout: timers.scheduleTimeout,
      clearScheduledTimeout: timers.clearScheduledTimeout,
      onStateChange: (state) => events.push(`state:${state}`),
      onError: () => events.push("error"),
    });

    await controller.copy("SECRET");
    await controller.copy("SECRET");

    assert.deepEqual(events, [
      "write:1",
      "state:copied",
      "state:idle",
      "write:2",
      "tick",
      "error",
      "state:failed",
    ]);
    assert.equal(timers.cleared.length, 1);
    assert.equal(timers.scheduled.size, 1);
  });

  it("ignores stale overlapping writes without overwriting state or leaking timers", async () => {
    const timers = createFakeTimers();
    /** @type {string[]} */
    const states = [];
    const firstWrite = deferred();
    const secondWrite = deferred();
    let call = 0;

    const controller = copyButton.createCopyButtonController({
      writeText: () => {
        call += 1;
        return call === 1 ? firstWrite.promise : secondWrite.promise;
      },
      flushTick: async () => {},
      scheduleTimeout: timers.scheduleTimeout,
      clearScheduledTimeout: timers.clearScheduledTimeout,
      onStateChange: (state) => states.push(state),
      onError: () => {},
    });

    const firstTask = controller.copy("SECRET-1");
    const secondTask = controller.copy("SECRET-2");

    secondWrite.resolve();
    await secondTask;
    assert.deepEqual(states, ["copied"]);
    assert.equal(timers.scheduled.size, 1);

    firstWrite.reject(new Error("stale failure"));
    await firstTask;
    assert.deepEqual(states, ["copied"]);
    assert.equal(timers.scheduled.size, 1);
  });

  it("resets copied feedback on value change and prevents post-dispose timer leaks", async () => {
    const timers = createFakeTimers();
    /** @type {string[]} */
    const states = [];
    const pendingWrite = deferred();
    let call = 0;

    const controller = copyButton.createCopyButtonController({
      writeText: () => {
        call += 1;
        return call === 1 ? Promise.resolve() : pendingWrite.promise;
      },
      flushTick: async () => {},
      scheduleTimeout: timers.scheduleTimeout,
      clearScheduledTimeout: timers.clearScheduledTimeout,
      onStateChange: (state) => states.push(state),
      onError: () => {},
    });

    await controller.copy("OLD-SECRET");
    assert.deepEqual(states, ["copied"]);
    assert.equal(timers.scheduled.size, 1);

    controller.reset();
    assert.deepEqual(states, ["copied", "idle"]);
    assert.equal(timers.scheduled.size, 0);

    const inflightTask = controller.copy("NEW-SECRET");
    controller.dispose();
    pendingWrite.resolve();
    await inflightTask;

    assert.deepEqual(states, ["copied", "idle"]);
    assert.equal(timers.scheduled.size, 0);
  });
});

describe("route status message live regions", () => {
  it("announces polled errors on /machines and /runs with role=alert", () => {
    const machines = render(machinesPage, {
      props: {
        data: {
          cacheMachinesState: NO_PUBLISHERS,
          pageTitle: "Machines",
          problem: "gRPC unavailable",
          workers: [],
        },
      },
    });
    assertAlertBannerContaining(machines.body, "Could not list machines: gRPC unavailable");

    const runs = render(runsPage, {
      props: {
        data: {
          pageTitle: "Runs",
          problem: "timeout",
          runs: [],
          projectSummaries: {},
          projects: [],
          filters: { projectId: null, state: null },
          show: 50,
          paging: null,
        },
      },
    });
    assertAlertBannerContaining(runs.body, "Could not list runs: timeout");
  });

  it("announces cancel form errors on /runs/[id] with role=alert", () => {
    const { body } = render(runDetailPage, {
      props: {
        data: {
          pageTitle: "Run #42",
          project: null,
          run: {
            id: "42",
            projectId: "1",
            state: "running",
            refName: "refs/heads/main",
            headSha: "0123456789abcdef0123456789abcdef01234567",
            trigger: "manual",
            actor: "admin",
            createdAt: "2026-12-14T00:00:00Z",
            startedAt: "2026-12-14T00:00:01Z",
            finishedAt: null,
            priority: "normal",
            priorityReason: "default",
            cancelReason: null,
          },
          jobs: [],
        },
        form: { problem: "Could not cancel run" },
      },
    });
    assertAlertBannerContaining(body, "Could not cancel run");
  });

  it("announces top-level list and run errors on /projects in distinct role=alert banners", () => {
    const { body } = render(projectsPage, {
      props: {
        data: {
          pageTitle: "Projects",
          problem: "list failed",
          projects: [],
          undeclaredState: { kind: "listed", repos: [] },
        },
        form: { action: "run", problem: "queue full", projectId: "" },
      },
    });
    assertAlertBannerContaining(body, "Could not list projects: list failed");
    assertAlertBannerContaining(body, "queue full");
  });

  it("announces cron and permission load errors on /admin in distinct role=alert banners", () => {
    const { body } = render(adminPage, {
      props: {
        data: {
          pageTitle: "Admin",
          publicId: "admin-1",
          passkeys: { status: "ok", items: [] },
          crons: { status: "error", message: "cron load failed" },
          permissions: { status: "error", message: "permission load failed" },
        },
        form: null,
      },
    });
    assertAlertBannerContaining(body, "cron load failed");
    assertAlertBannerContaining(body, "permission load failed");
  });

  it("announces passkey load errors on /admin/passkeys with role=alert", () => {
    const { body } = render(passkeysPage, {
      props: {
        data: {
          pageTitle: "Passkeys",
          passkeys: { ok: false, message: "passkeys service down" },
        },
        form: null,
      },
    });
    assertAlertBannerContaining(body, "passkeys service down");
  });

  it("renders CopyButton live regions for recovery codes and enrollment on /admin/totp", () => {
    const recovery = render(totpPage, {
      props: {
        form: { recoveryCodes: ["AAAA-BBBB-CCCC-DDDD", "EEEE-FFFF-1111-2222"] },
      },
    });
    assertCopyButtonMarkup(recovery.body, "Copy all");

    const enrollment = render(totpPage, {
      props: {
        form: {
          enrollment: {
            secret: "JBSWY3DPEHPK3PXP",
            otpauthUri: "otpauth://totp/garimpo:admin?secret=JBSWY3DPEHPK3PXP",
          },
        },
      },
    });
    assertCopyButtonMarkup(enrollment.body, "Copy secret");
    assertCopyButtonMarkup(enrollment.body, "Copy URI");
  });
});
