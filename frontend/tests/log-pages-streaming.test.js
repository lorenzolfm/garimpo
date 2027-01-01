import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { compileModule } from "svelte/compiler";
import { transformWithOxc } from "vite";
import { createTestViteServer } from "./vite-server.js";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("../src/lib/run-log")} */
let runLog;
/** @type {typeof import("../src/lib/log-pages")} */
let logPages;

before(async () => {
  vite = await createTestViteServer({
    appType: "custom",
    resolve: {
      alias: {
        "$lib/ansi": "test-ansi",
        $lib: fileURLToPath(new URL("../src/lib", import.meta.url)),
      },
      conditions: ["browser", "development"],
    },
    ssr: {
      noExternal: ["svelte"],
      resolve: {
        conditions: ["browser", "development"],
        externalConditions: ["browser", "development"],
      },
    },
    plugins: [
      {
        name: "log-view-client",
        resolveId(id) {
          if (id === "test-ansi") return "\0test-ansi";
        },
        load(id) {
          if (id !== "\0test-ansi") return;
          return `
            export * from "/src/lib/ansi.ts";
            import { stripAnsi as strip } from "/src/lib/ansi.ts";
            export let strips = 0;
            export function stripAnsi(text) {
              strips++;
              return strip(text);
            }
          `;
        },
        async transform(code, id) {
          if (!id.endsWith(".svelte.ts")) return;
          const { code: js } = await transformWithOxc(code, id, { lang: "ts" });
          const compiled = compileModule(js, { filename: id, generate: "client" });
          return { code: compiled.js.code, map: compiled.js.map };
        },
      },
    ],
  });
  logPages = /** @type {typeof import("../src/lib/log-pages")} */ (
    await vite.ssrLoadModule("/src/lib/log-pages.ts")
  );
  runLog = /** @type {typeof import("../src/lib/run-log")} */ (
    await vite.ssrLoadModule("/src/lib/run-log.ts")
  );
});

after(async () => {
  await vite.close();
});

/**
 * @param {number} count
 * @returns {string[]}
 */
function buildCargoAnsiLines(count) {
  /** @type {string[]} */
  const lines = [];
  for (let i = 0; i < count; i += 1) {
    if (i === 0) {
      lines.push("\x1b[1;36m::group::Compile workspace\x1b[0m\n");
    } else if (i === count - 1) {
      lines.push("::endgroup::\n");
    } else if (i % 100 === 50) {
      lines.push(`\x1b[1;31merror[E0308]\x1b[0m: mismatched types at src/lib.rs:${i}\n`);
    } else {
      lines.push(
        `\x1b[1;32m   Compiling\x1b[0m garimpo-crate-${i} v0.1.0 (/build/source/crate-${i})\n`,
      );
    }
  }
  return lines;
}

describe("plain-text classifiers and parallel plainLines", () => {
  it("matches ANSI-stripping classifiers and preserves exact LogLine shapes", () => {
    const samples = [
      { stream: /** @type {const} */ ("stderr"), text: "\x1b[1;31merror[E0308]\x1b[0m: boom" },
      { stream: /** @type {const} */ ("stdout"), text: "\x1b[32mCompiling\x1b[0m foo v1.0.0" },
      { stream: /** @type {const} */ ("system"), text: "\x1b[31merror:\x1b[0m ignored" },
      { stream: /** @type {const} */ ("stdout"), text: "\x1b[1;36m::group::Build step\x1b[0m" },
      { stream: /** @type {const} */ ("stdout"), text: "::endgroup::" },
      { stream: /** @type {const} */ ("stdout"), text: "+++ Buildkite open" },
      { stream: /** @type {const} */ ("stdout"), text: "--- a/src/main.rs" },
      { stream: /** @type {const} */ ("stdout"), text: "" },
    ];

    /** @type {import("../src/lib/run-log").LogLine[]} */
    const withPlainLines = [];
    /** @type {string[]} */
    const plainLines = [];
    /** @type {import("../src/lib/run-log").LogLine[]} */
    const withoutPlainLines = [];

    for (const sample of samples) {
      runLog.appendLogLines(
        withPlainLines,
        sample.stream,
        `${sample.text}\n`,
        0,
        undefined,
        plainLines,
      );
      runLog.appendLogLines(withoutPlainLines, sample.stream, `${sample.text}\n`);
    }

    assert.deepEqual(withPlainLines, withoutPlainLines);
    assert.equal(plainLines.length, samples.length);
    for (let i = 0; i < samples.length; i += 1) {
      const { stream, text } = samples[i];
      assert.equal(
        runLog.isErrorPlainText(stream, plainLines[i]),
        runLog.isErrorLogLine(stream, text),
      );
      assert.deepEqual(
        runLog.parseLogGroupMarkerPlain(stream, plainLines[i]),
        runLog.parseLogGroupMarker(stream, text),
      );
    }

    const groupsA = new Map();
    const endsA = new Set();
    runLog.scanLogGroups(withPlainLines, groupsA, { open: [], overflow: 0 }, endsA, plainLines);

    const groupsB = new Map();
    const endsB = new Set();
    runLog.scanLogGroups(withoutPlainLines, groupsB, { open: [], overflow: 0 }, endsB);

    assert.deepEqual([...groupsA.values()], [...groupsB.values()]);
    assert.deepEqual([...endsA], [...endsB]);

    const incomplete = plainLines.slice(1);
    assert.throws(
      () => runLog.appendLogLines(withPlainLines, "stdout", "next", 0, undefined, incomplete),
      /misaligned log text/,
    );
    assert.throws(
      () =>
        runLog.scanLogGroups(withPlainLines, groupsA, { open: [], overflow: 0 }, endsA, incomplete),
      /misaligned log text/,
    );
  });
});

describe("LogPages incremental streaming equivalence", () => {
  it("matches single-batch indexing across partial lines, CRLF, ANSI, errors, and groups", () => {
    const size = logPages.LOG_PAGE_LINES;
    const t0 = "2026-12-20T12:00:00.000Z";
    const t1 = "2026-12-20T12:00:01.000Z";
    const t2 = "2026-12-20T12:00:02.000Z";

    /** @type {import("../src/lib/run-log").LogSegment[]} */
    const chunks = [
      { stream: "stdout", text: "\x1b[1;36m::gro", receivedAt: t0 },
      { stream: "stdout", text: "up::Setup\x1b[0m\r", receivedAt: t1 },
      { stream: "stdout", text: "\n\x1b[31mred start ", receivedAt: t1 },
      { stream: "stdout", text: "continued\r\x1b[0m\n", receivedAt: t1 },
      { stream: "stderr", text: "err", receivedAt: t1 },
      { stream: "stderr", text: "or[E0599]: missing method\n", receivedAt: t2 },
      { stream: "stdout", text: "::end", receivedAt: t2 },
      { stream: "stdout", text: "group::\n", receivedAt: t2 },
      { stream: "stdout", text: "--- Buildkite phase\n", receivedAt: t2 },
    ];

    for (let i = 0; i < size - 6; i += 1) {
      chunks.push({
        stream: "stdout",
        text: `\x1b[32mstep ${i}\x1b[0m\n`,
        receivedAt: t2,
      });
    }
    chunks.push({ stream: "stdout", text: "boundary err", receivedAt: t2 });
    chunks.push({ stream: "stdout", text: "or: on line 1000\r", receivedAt: t2 });
    chunks.push({ stream: "stdout", text: "\n", receivedAt: t2 });

    chunks.push({ stream: "stdout", text: "++", receivedAt: t2 });
    chunks.push({ stream: "stdout", text: "+ Next phase\n", receivedAt: t2 });
    chunks.push({ stream: "stdout", text: "::group::Cross-page open\n", receivedAt: t2 });
    for (let i = 0; i < size - 3; i += 1) {
      chunks.push({ stream: "stdout", text: `middle ${i}\n`, receivedAt: t2 });
    }
    chunks.push({ stream: "stdout", text: "unterminated before switch", receivedAt: t2 });

    chunks.push({ stream: "stderr", text: "\x1b[31mfatal:\x1b[0m switched stream\n" });
    chunks.push({ stream: "stdout", text: "tail line\n" });
    chunks.push({ stream: "stdout", text: "trailing partial err" });
    chunks.push({ stream: "stdout", text: "or: still open" });

    /** @type {import("../src/lib/run-log").LogSegment[]} */
    const batchSegments = [];
    for (const chunk of chunks) {
      runLog.appendSegment(batchSegments, chunk.stream, chunk.text, undefined, chunk.receivedAt);
    }
    const batchPages = new logPages.LogPages(batchSegments);
    const batchSummary = batchPages.update();

    /** @type {import("../src/lib/run-log").LogSegment[]} */
    const streamSegments = [];
    const streamPages = new logPages.LogPages(streamSegments);
    /** @type {import("../src/lib/log-pages").LogPagesSummary} */
    let streamSummary = streamPages.update();
    assert.equal(streamSummary.tailRevision, 0);

    for (const chunk of chunks) {
      /** @type {number} */
      const prevRevision = streamSummary.tailRevision;
      const prevTailSnapshot = streamPages.read(streamSummary.lastPage);
      runLog.appendSegment(streamSegments, chunk.stream, chunk.text, undefined, chunk.receivedAt);
      streamSummary = streamPages.update();
      assert.equal(streamSummary.tailRevision, prevRevision + 1);
      const nextTailSnapshot = streamPages.read(streamSummary.lastPage);
      assert.notEqual(nextTailSnapshot, prevTailSnapshot);
    }

    const noopSummary = streamPages.update();
    assert.equal(noopSummary.tailRevision, streamSummary.tailRevision);
    assert.equal(
      streamPages.read(streamSummary.lastPage),
      streamPages.read(streamSummary.lastPage),
    );

    assert.equal(streamSummary.lastPage, batchSummary.lastPage);
    assert.equal(streamSummary.lineCount, batchSummary.lineCount);
    assert.equal(streamSummary.firstError, batchSummary.firstError);
    assert.deepEqual(streamSummary.errorLines, batchSummary.errorLines);
    assert.equal(streamSummary.errorCount, batchSummary.errorCount);
    assert.deepEqual([...streamPages.groups()], [...batchPages.groups()]);

    for (let page = 0; page <= batchSummary.lastPage; page += 1) {
      assert.deepEqual(streamPages.read(page), batchPages.read(page));
      assert.deepEqual(streamPages.startStyles(page), batchPages.startStyles(page));
      assert.deepEqual(streamPages.startGroups(page), batchPages.startGroups(page));
      assert.deepEqual(
        streamPages.searchableLines(streamPages.read(page)),
        batchPages.searchableLines(batchPages.read(page)),
      );
    }

    for (const query of ["error", "fatal", "Setup", "Next phase", "still open", "endgroup"]) {
      assert.deepEqual(streamPages.search(query), batchPages.search(query));
    }
  });

  it("preserves published groups and errors when a partial line changes classification", () => {
    const segments = [{ stream: /** @type {const} */ ("stdout"), text: "::group::A\nFAILED" }];
    const pages = new logPages.LogPages(segments);
    const initial = pages.update();
    const first = pages.group("group-1");
    const snapshot = pages.read(0);
    assert.deepEqual(initial.errorLines, [2]);
    assert.equal(first?.hasError, true);
    runLog.appendSegment(segments, "stdout", "_CHECK\n");
    assert.deepEqual(pages.update().errorLines, []);
    const next = pages.group("group-1");
    assert.equal(next?.hasError, false);
    runLog.appendSegment(segments, "stdout", "error: failed\n::endgroup::\n");
    assert.deepEqual(pages.update().errorLines, [3]);
    assert.equal(pages.group("group-1")?.closed, true);
    assert.equal(next?.hasError, false);
    assert.equal(next?.closed, false);
    assert.equal(first?.hasError, true);
    assert.deepEqual(initial.errorLines, [2]);
    assert.equal(snapshot[1].text, "FAILED");
    assert.equal(snapshot.length, 2);
  });

  it("strips ANSI once per completed line across single-line flushes and search", async () => {
    const ansi = await vite.ssrLoadModule("test-ansi");
    const before = ansi.strips;
    const rawLines = buildCargoAnsiLines(logPages.LOG_PAGE_LINES);
    /** @type {import("../src/lib/run-log").LogSegment[]} */
    const segments = [];
    const pages = new logPages.LogPages(segments);
    for (const line of rawLines) {
      runLog.appendSegment(segments, "stdout", line);
      pages.update();
    }
    assert.equal(pages.update().lineCount, rawLines.length);
    assert.equal(pages.search("error").totalMatches, 10);
    assert.equal(ansi.strips - before, rawLines.length);
  });

  it("assembles one long line across timed segments before classifying it", async () => {
    const ansi = await vite.ssrLoadModule("test-ansi");
    const segments = Array.from({ length: 256 }, (_, i) => ({
      stream: /** @type {const} */ ("stdout"),
      text: "x".repeat(2048),
      receivedAt: String(i),
    }));
    segments.push({ stream: "stdout", text: " error: failed\n", receivedAt: "end" });
    const pages = new logPages.LogPages(segments);
    const before = ansi.strips;
    assert.equal(pages.update().firstError, 1);
    assert.equal(pages.read(0)[0].receivedAt, "0");
    assert.equal(ansi.strips - before, 1);
  });
});

describe("committed page reactive guards", () => {
  /** @type {typeof import("svelte").flushSync} */
  let flushSync;
  /** @type {any} */
  let client;
  /** @type {typeof import("../src/lib/log-page-view.svelte").createLogPageView} */
  let createLogPageView;

  before(async () => {
    ({ flushSync } = await vite.ssrLoadModule("svelte"));
    client = await vite.ssrLoadModule("svelte/internal/client");
    ({ createLogPageView } = await vite.ssrLoadModule("/src/lib/log-page-view.svelte.ts"));
  });

  /** @param {string} text */
  function liveLog(text) {
    /** @type {import("../src/lib/run-log").JobLog} */
    const log = client.proxy({ segments: [{ stream: "stdout", text }], bytes: text.length });
    /** @param {string} chunk */
    function append(chunk) {
      runLog.appendSegment(log.segments, "stdout", chunk);
      log.bytes += chunk.length;
      flushSync();
    }
    return { log, append };
  }

  it("reads a pinned page once across both segment growth and new segments", () => {
    const size = logPages.LOG_PAGE_LINES;
    const { log, append } = liveLog("ok\n".repeat(size + 1));
    const pinned = client.state(0);
    let linesRuns = 0;
    let pageNodesRuns = 0;
    let latestLineCount = 0;
    const cleanup = client.effect_root(() => {
      const view = createLogPageView(
        () => log,
        () => client.get(pinned),
      );
      client.effect(() => {
        latestLineCount = view.lines.length;
        linesRuns++;
      });
      client.effect(() => {
        void view.pageNodes;
        pageNodesRuns++;
      });
    });
    try {
      flushSync();
      assert.equal(latestLineCount, size);
      for (let i = 0; i < 200; i++) {
        append("live tail " + "x".repeat(100) + "\n");
      }
      assert.ok(log.segments.length > 1);
      assert.equal(linesRuns, 1);
      assert.equal(pageNodesRuns, 1);
      client.set(pinned, null);
      flushSync();
      assert.equal(latestLineCount, 201);
      assert.equal(linesRuns, 2);
      append("following tail\n");
      assert.equal(latestLineCount, 202);
      assert.equal(linesRuns, 3);
    } finally {
      cleanup();
    }
  });

  it("updates group headers through closure, then skips unrelated appends", () => {
    const size = logPages.LOG_PAGE_LINES;
    const { log, append } = liveLog("::group::Spanning build\n" + "line\n".repeat(size));
    let linesRuns = 0;
    let pageNodesRuns = 0;
    let observedCount = 0;
    let observedError = false;
    let observedClosed = false;
    const cleanup = client.effect_root(() => {
      const view = createLogPageView(
        () => log,
        () => 0,
      );
      client.effect(() => {
        void view.lines;
        linesRuns++;
      });
      const group = client.derived(() => {
        pageNodesRuns++;
        const node = view.pageNodes[0];
        assert.equal(node.kind, "group");
        return node.group;
      });
      client.effect(() => {
        const current = client.get(group);
        observedCount = current.lineCount;
        observedError = current.hasError;
        observedClosed = current.closed;
      });
    });

    try {
      flushSync();
      assert.equal(observedCount, size);
      assert.equal(observedError, false);
      append("error: failure on tail page\n");
      assert.equal(observedCount, size + 1);
      assert.equal(observedError, true);
      assert.equal(pageNodesRuns, 2);
      append("::endgroup::");
      assert.equal(observedClosed, true);
      append(" extra\n");
      assert.equal(observedClosed, false);
      assert.equal(observedCount, size + 2);
      append("::endgroup::\n");
      assert.equal(observedClosed, true);
      const runsAfterClose = pageNodesRuns;
      append("after\n");
      append("more\n".repeat(size));
      assert.equal(pageNodesRuns, runsAfterClose);
      assert.equal(linesRuns, 1);
    } finally {
      cleanup();
    }
  });
});
