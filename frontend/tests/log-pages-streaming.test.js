import assert from "node:assert/strict";
import { performance } from "node:perf_hooks";
import { after, before, describe, it } from "node:test";
import { createTestViteServer } from "./vite-server.js";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("../src/lib/run-log")} */
let runLog;
/** @type {typeof import("../src/lib/log-pages")} */
let logPages;

before(async () => {
  vite = await createTestViteServer({ appType: "custom" });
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

  it("keeps 1-line-per-flush streaming within a bounded multiple of single-batch parsing", () => {
    const lineCount = logPages.LOG_PAGE_LINES;
    const rawLines = buildCargoAnsiLines(lineCount);
    const fullText = rawLines.join("");

    const runBatch = () => {
      const pages = new logPages.LogPages([{ stream: "stdout", text: fullText }]);
      return pages.update();
    };
    const runStream = () => {
      /** @type {import("../src/lib/run-log").LogSegment[]} */
      const segments = [];
      const pages = new logPages.LogPages(segments);
      let summary = pages.update();
      for (const line of rawLines) {
        runLog.appendSegment(segments, "stdout", line);
        summary = pages.update();
      }
      return summary;
    };

    runBatch();
    runStream();

    const batchStart = performance.now();
    const batchSummary = runBatch();
    const batchMs = performance.now() - batchStart;

    const streamStart = performance.now();
    const streamSummary = runStream();
    const streamMs = performance.now() - streamStart;

    assert.equal(streamSummary.lineCount, batchSummary.lineCount);
    assert.equal(streamSummary.errorCount, batchSummary.errorCount);
    assert.deepEqual(streamSummary.errorLines, batchSummary.errorLines);

    const budgetMs = Math.max(batchMs * 25, 80);
    assert.ok(
      streamMs <= budgetMs,
      `1-line-per-flush streaming (${streamMs.toFixed(2)}ms) exceeded budget ` +
        `(${budgetMs.toFixed(2)}ms; single-batch was ${batchMs.toFixed(2)}ms)`,
    );
  });
});

describe("committed page reactive guards", () => {
  /** @type {import("vite").ViteDevServer | undefined} */
  let clientVite;
  /** @type {typeof import("svelte").flushSync} */
  let flushSync;
  /** @type {any} */
  let svelteInternal;
  /** @type {typeof import("../src/lib/log-pages")} */
  let clientLogPages;
  /** @type {typeof import("../src/lib/run-log")} */
  let clientRunLog;

  before(async () => {
    clientVite = await createTestViteServer({
      appType: "custom",
      resolve: { conditions: ["browser", "development"] },
      ssr: {
        noExternal: ["svelte"],
        resolve: {
          conditions: ["browser", "development"],
          externalConditions: ["browser", "development"],
        },
      },
    });
    ({ flushSync } = await clientVite.ssrLoadModule("svelte"));
    svelteInternal = await clientVite.ssrLoadModule("svelte/internal/client");
    clientLogPages = /** @type {typeof import("../src/lib/log-pages")} */ (
      await clientVite.ssrLoadModule("/src/lib/log-pages.ts")
    );
    clientRunLog = /** @type {typeof import("../src/lib/run-log")} */ (
      await clientVite.ssrLoadModule("/src/lib/run-log.ts")
    );
  });

  after(async () => {
    if (clientVite !== undefined) {
      await clientVite.close();
    }
  });

  it("skips committed page reads and pageNodes work unless an open group spans to tail", () => {
    const size = clientLogPages.LOG_PAGE_LINES;
    /** @type {import("../src/lib/run-log").LogSegment[]} */
    const segments = [{ stream: "stdout", text: "ok\n".repeat(size + 1) }];
    const pages = new clientLogPages.LogPages(segments);

    /** @type {number[]} */
    const readPages = [];
    const originalRead = pages.read.bind(pages);
    pages.read = (page) => {
      readPages.push(page);
      return originalRead(page);
    };

    const bytesSignal = svelteInternal.state(segments[0].text.length);
    const pinnedSignal = svelteInternal.state(/** @type {number | null} */ (0));

    let linesRuns = 0;
    let pageNodesRuns = 0;
    let latestLineCount = 0;

    const cleanup = svelteInternal.effect_root(() => {
      const summary = svelteInternal.derived(() => {
        svelteInternal.get(bytesSignal);
        return pages.update();
      });
      const pageIndex = svelteInternal.derived(() => {
        const pinned = svelteInternal.get(pinnedSignal);
        const current = svelteInternal.get(summary);
        return Math.min(pinned ?? current.lastPage, current.lastPage);
      });
      const isTailPage = svelteInternal.derived(
        () => svelteInternal.get(pageIndex) === svelteInternal.get(summary).lastPage,
      );
      const tailRevision = svelteInternal.derived(() =>
        svelteInternal.get(isTailPage) ? svelteInternal.get(summary).tailRevision : -1,
      );
      const lines = svelteInternal.derived(() => {
        svelteInternal.get(tailRevision);
        linesRuns += 1;
        return pages.read(svelteInternal.get(pageIndex));
      });
      const pageHasTailGroup = svelteInternal.derived(() => {
        if (svelteInternal.get(isTailPage)) {
          return true;
        }
        void svelteInternal.get(summary).lastPage;
        return pages.hasGroupSpanningToTail(svelteInternal.get(pageIndex));
      });
      const pageNodesRevision = svelteInternal.derived(() =>
        svelteInternal.get(pageHasTailGroup) ? svelteInternal.get(summary).tailRevision : -1,
      );
      const pageNodes = svelteInternal.derived(() => {
        svelteInternal.get(pageNodesRevision);
        pageNodesRuns += 1;
        return svelteInternal.get(lines).length;
      });
      svelteInternal.effect(() => {
        latestLineCount = svelteInternal.get(pageNodes);
      });
    });

    try {
      flushSync();
      assert.equal(latestLineCount, size);
      assert.deepEqual(readPages, [0]);
      assert.equal(linesRuns, 1);
      assert.equal(pageNodesRuns, 1);

      for (let i = 0; i < 200; i += 1) {
        const line = `live tail ${i}\n`;
        clientRunLog.appendSegment(segments, "stdout", line);
        svelteInternal.set(bytesSignal, svelteInternal.get(bytesSignal) + line.length);
        flushSync();
      }

      assert.deepEqual(readPages, [0]);
      assert.equal(linesRuns, 1);
      assert.equal(pageNodesRuns, 1);

      svelteInternal.set(pinnedSignal, null);
      flushSync();
      assert.equal(latestLineCount, 201);
      assert.equal(linesRuns, 2);

      const extra = "following tail\n";
      clientRunLog.appendSegment(segments, "stdout", extra);
      svelteInternal.set(bytesSignal, svelteInternal.get(bytesSignal) + extra.length);
      flushSync();
      assert.equal(latestLineCount, 202);
      assert.equal(linesRuns, 3);
    } finally {
      cleanup();
    }
  });

  it("refreshes committed pageNodes without rereading lines when a group spans into tail", () => {
    const size = clientLogPages.LOG_PAGE_LINES;
    /** @type {import("../src/lib/run-log").LogSegment[]} */
    const segments = [
      {
        stream: "stdout",
        text: `::group::Spanning build\n${"line\n".repeat(size - 1)}page 1 start\n`,
      },
    ];
    const pages = new clientLogPages.LogPages(segments);

    /** @type {number[]} */
    const readPages = [];
    const originalRead = pages.read.bind(pages);
    pages.read = (page) => {
      readPages.push(page);
      return originalRead(page);
    };

    const bytesSignal = svelteInternal.state(segments[0].text.length);
    let pageNodesRuns = 0;
    let observedCount = 0;
    let observedError = false;

    const cleanup = svelteInternal.effect_root(() => {
      const summary = svelteInternal.derived(() => {
        svelteInternal.get(bytesSignal);
        return pages.update();
      });
      const isTailPage = svelteInternal.derived(() => 0 === svelteInternal.get(summary).lastPage);
      const tailRevision = svelteInternal.derived(() =>
        svelteInternal.get(isTailPage) ? svelteInternal.get(summary).tailRevision : -1,
      );
      const lines = svelteInternal.derived(() => {
        svelteInternal.get(tailRevision);
        return pages.read(0);
      });
      const pageHasTailGroup = svelteInternal.derived(() => {
        if (svelteInternal.get(isTailPage)) {
          return true;
        }
        void svelteInternal.get(summary).lastPage;
        return pages.hasGroupSpanningToTail(0);
      });
      const pageNodesRevision = svelteInternal.derived(() =>
        svelteInternal.get(pageHasTailGroup) ? svelteInternal.get(summary).tailRevision : -1,
      );
      const groupSnapshot = svelteInternal.derived(() => {
        svelteInternal.get(pageNodesRevision);
        void svelteInternal.get(lines);
        pageNodesRuns += 1;
        const group = pages.group("group-1");
        return { lineCount: group?.lineCount ?? 0, hasError: group?.hasError ?? false };
      });
      svelteInternal.effect(() => {
        const snapshot = svelteInternal.get(groupSnapshot);
        observedCount = snapshot.lineCount;
        observedError = snapshot.hasError;
      });
    });

    try {
      flushSync();
      assert.deepEqual(readPages, [0]);
      assert.equal(observedCount, size);
      assert.equal(observedError, false);
      assert.equal(pageNodesRuns, 1);

      const errLine = "error: failure on tail page\n";
      clientRunLog.appendSegment(segments, "stderr", errLine);
      svelteInternal.set(bytesSignal, svelteInternal.get(bytesSignal) + errLine.length);
      flushSync();

      assert.deepEqual(readPages, [0]);
      assert.equal(observedCount, size + 1);
      assert.equal(observedError, true);
      assert.equal(pageNodesRuns, 2);

      const rest = `::endgroup::\n${"after\n".repeat(size)}`;
      clientRunLog.appendSegment(segments, "stdout", rest);
      svelteInternal.set(bytesSignal, svelteInternal.get(bytesSignal) + rest.length);
      flushSync();

      assert.equal(pages.hasGroupSpanningToTail(0), false);
      const runsAfterClose = pageNodesRuns;

      const more = "page 2 line\n";
      clientRunLog.appendSegment(segments, "stdout", more);
      svelteInternal.set(bytesSignal, svelteInternal.get(bytesSignal) + more.length);
      flushSync();

      assert.equal(pageNodesRuns, runsAfterClose);
      assert.deepEqual(readPages, [0]);
    } finally {
      cleanup();
    }
  });
});
