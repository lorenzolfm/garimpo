import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer | undefined} */
let vite;
/** @type {typeof import("svelte/server").render} */
let render;
/** @type {typeof import("../src/lib/ansi")} */
let ansi;
/** @type {typeof import("../src/lib/run-log")} */
let runLog;
/** @type {typeof import("../src/lib/log-search")} */
let logSearch;
/** @type {typeof import("../src/lib/log-line-links")} */
let lineLinks;
/** @type {typeof import("../src/lib/log-virtualizer")} */
let virtualizer;
/** @type {typeof import("../src/lib/run-job-selection")} */
let jobSelection;
/** @type {import("svelte").Component<any>} */
let jobLogViewer;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false, ws: false },
    appType: "custom",
  });
  ({ render } = await vite.ssrLoadModule("svelte/server"));
  ansi = /** @type {typeof import("../src/lib/ansi")} */ (
    await vite.ssrLoadModule("/src/lib/ansi.ts")
  );
  runLog = /** @type {typeof import("../src/lib/run-log")} */ (
    await vite.ssrLoadModule("/src/lib/run-log.ts")
  );
  logSearch = /** @type {typeof import("../src/lib/log-search")} */ (
    await vite.ssrLoadModule("/src/lib/log-search.ts")
  );
  lineLinks = /** @type {typeof import("../src/lib/log-line-links")} */ (
    await vite.ssrLoadModule("/src/lib/log-line-links.ts")
  );
  virtualizer = /** @type {typeof import("../src/lib/log-virtualizer")} */ (
    await vite.ssrLoadModule("/src/lib/log-virtualizer.ts")
  );
  jobSelection = /** @type {typeof import("../src/lib/run-job-selection")} */ (
    await vite.ssrLoadModule("/src/lib/run-job-selection.ts")
  );
  jobLogViewer = (await vite.ssrLoadModule("/src/lib/components/JobLogViewer.svelte")).default;
});

after(async () => {
  if (vite !== undefined) {
    await vite.close();
  }
});

describe("ANSI SGR tokenizer", () => {
  it("parses 16-color, bright, bold, dim, italic, underline, and reset codes", () => {
    const runs = ansi.parseAnsi(
      "\x1b[1;31merror[E0308]\x1b[0m: \x1b[2;3;4;96mmismatched types\x1b[22;23;24;39m plain",
    );
    assert.equal(runs.length, 4);
    assert.equal(runs[0].text, "error[E0308]");
    assert.equal(runs[0].style.bold, true);
    assert.equal(runs[0].style.fg, "#f87171");

    assert.equal(runs[1].text, ": ");
    assert.deepEqual(runs[1].style, ansi.DEFAULT_ANSI_STYLE);

    assert.equal(runs[2].text, "mismatched types");
    assert.equal(runs[2].style.dim, true);
    assert.equal(runs[2].style.italic, true);
    assert.equal(runs[2].style.underline, true);
    assert.equal(runs[2].style.fg, "#67e8f9");

    assert.equal(runs[3].text, " plain");
    assert.deepEqual(runs[3].style, ansi.DEFAULT_ANSI_STYLE);
  });

  it("parses 256-color and 24-bit truecolor foreground and background codes", () => {
    const runs = ansi.parseAnsi(
      "\x1b[38;5;208;48;5;236morange\x1b[38;2;12;34;56;48;2;200;150;100mrgb" +
        "\x1b[38:2:0:99:188:44mcolon\x1b[0m",
    );
    assert.equal(runs.length, 3);
    assert.equal(runs[0].text, "orange");
    assert.equal(runs[0].style.fg, "rgb(255, 135, 0)");
    assert.equal(runs[0].style.bg, "rgb(48, 48, 48)");

    assert.equal(runs[1].text, "rgb");
    assert.equal(runs[1].style.fg, "rgb(12, 34, 56)");
    assert.equal(runs[1].style.bg, "rgb(200, 150, 100)");

    assert.equal(runs[2].text, "colon");
    assert.equal(runs[2].style.fg, "rgb(99, 188, 44)");
  });

  it("carries SGR state across split chunks and buffers incomplete escapes", () => {
    const parser = new ansi.AnsiStreamParser();
    const r1 = parser.feed("start \x1b[1;3");
    const r2 = parser.feed("1mred line 1\nred line 2\x1b[");
    const r3 = parser.feed("0m done");

    assert.equal(r1.length, 1);
    assert.equal(r1[0].text, "start ");
    assert.deepEqual(r1[0].style, ansi.DEFAULT_ANSI_STYLE);

    assert.equal(r2.length, 1);
    assert.equal(r2[0].text, "red line 1\nred line 2");
    assert.equal(r2[0].style.bold, true);
    assert.equal(r2[0].style.fg, "#f87171");

    assert.equal(r3.length, 1);
    assert.equal(r3[0].text, " done");
    assert.deepEqual(r3[0].style, ansi.DEFAULT_ANSI_STYLE);
  });

  it("strips non-SGR CSI and OSC sequences including OSC hyperlinks", () => {
    const input =
      "\x1b]8;;https://example.com\x1b\\docs\x1b]8;;\x1b\\ " +
      "\x1b[?25l\x1b[2K\x1b[32mPASS\x1b[0m\x1b[?25h";
    assert.equal(ansi.stripAnsi(input), "docs PASS");
    const runs = ansi.parseAnsi(input);
    assert.equal(runs.map((run) => run.text).join(""), "docs PASS");
    assert.equal(runs[1].style.fg, "#4ade80");
  });

  it("generates safe inline CSS and utility classes including inverse", () => {
    const style = ansi.applySgrParams(ansi.DEFAULT_ANSI_STYLE, "1;3;4;7;31");
    assert.equal(ansi.ansiStyleToCss(style), "color:#09090b;background-color:#f87171");
    assert.equal(ansi.ansiStyleClass(style), "font-bold italic underline");
  });
});

describe("LogLineBuilder and plain-text projections", () => {
  it("splits streamed output into 1-based lines while preserving per-stream SGR state", () => {
    const builder = new runLog.LogLineBuilder();
    builder.append("stdout", "\x1b[31merror: first line\nsecond ");
    builder.append("stderr", "\x1b[33mwarning line\r\n");
    builder.append("stdout", "continued\x1b[0m\nnormal line\n");

    const lines = builder.lines;
    assert.equal(lines.length, 5);
    assert.equal(lines[0].lineNumber, 1);
    assert.equal(lines[0].plainText, "error: first line");
    assert.equal(lines[0].runs[0].style.fg, "#f87171");
    assert.equal(lines[0].badge, null);

    assert.equal(lines[1].lineNumber, 2);
    assert.equal(lines[1].plainText, "second ");
    assert.equal(lines[1].runs[0].style.fg, "#f87171");

    assert.equal(lines[2].lineNumber, 3);
    assert.equal(lines[2].stream, "stderr");
    assert.equal(lines[2].plainText, "warning line");
    assert.deepEqual(lines[2].badge, { stream: "stderr", label: "[stderr]" });
    assert.equal(lines[2].runs[0].style.fg, "#facc15");

    assert.equal(lines[3].lineNumber, 4);
    assert.equal(lines[3].stream, "stdout");
    assert.equal(lines[3].plainText, "continued");
    assert.equal(lines[3].runs[0].style.fg, "#f87171");

    assert.equal(lines[4].lineNumber, 5);
    assert.equal(lines[4].stream, "stdout");
    assert.equal(lines[4].plainText, "normal line");
    assert.deepEqual(lines[4].runs[0].style, ansi.DEFAULT_ANSI_STYLE);
  });

  it("strips ANSI codes in joinJobLogText for download and copy", () => {
    /** @type {import("../src/lib/run-log").JobLog} */
    const log = {
      segments: [
        { stream: "stdout", text: "\x1b[1;32mPASS\x1b[0m tests::ok\n" },
        { stream: "stderr", text: "\x1b[31merror\x1b[0m: failed\n" },
      ],
      bytes: 48,
    };
    assert.equal(runLog.joinJobLogText(log), "PASS tests::ok\nerror: failed\n");
  });

  it("searches ANSI-colored logs against plain text without matching escape codes", () => {
    const segments = [
      { stream: /** @type {const} */ ("stderr"), text: "\x1b[1;31merror\x1b[0m: fail\n" },
    ];
    assert.equal(logSearch.searchLogSegments(segments, "31m").totalMatches, 0);
    const segResult = logSearch.searchLogSegments(segments, "error");
    assert.equal(segResult.totalMatches, 1);
    assert.deepEqual(segResult.segments[0].parts, [
      { text: "error", matchIndex: 0 },
      { text: ": fail\n", matchIndex: null },
    ]);

    const lines = runLog.buildLogLines(segments);
    assert.equal(logSearch.searchLogLines(lines, "31m").totalMatches, 0);
    const lineResult = logSearch.searchLogLines(lines, "error: f");
    assert.equal(lineResult.totalMatches, 1);
    assert.deepEqual(lineResult.matchLineIndices, [0]);

    const highlighted = logSearch.applyLineHighlights(
      lines[0].runs,
      lineResult.matchesByLine.get(0),
    );
    assert.equal(highlighted.map((part) => part.text).join(""), "error: fail");
    assert.equal(highlighted[0].text, "error");
    assert.equal(highlighted[0].matchIndex, 0);
    assert.equal(highlighted[1].text, ": f");
    assert.equal(highlighted[1].matchIndex, 0);
    assert.equal(highlighted[2].text, "ail");
    assert.equal(highlighted[2].matchIndex, null);
  });
});

describe("URL hash line links", () => {
  it("parses single lines, ranges, reversed ranges, and hyphenated job IDs", () => {
    assert.deepEqual(lineLinks.parseJobLineHash("#job-101-L42"), {
      jobId: "101",
      startLine: 42,
      endLine: 42,
    });
    assert.deepEqual(lineLinks.parseJobLineHash("#job-101-L10-L25"), {
      jobId: "101",
      startLine: 10,
      endLine: 25,
    });
    assert.deepEqual(lineLinks.parseJobLineHash("#job-101-L25-L10"), {
      jobId: "101",
      startLine: 10,
      endLine: 25,
    });
    assert.deepEqual(lineLinks.parseJobLineHash("#job-clippy-x86-64-L3-L7"), {
      jobId: "clippy-x86-64",
      startLine: 3,
      endLine: 7,
    });
  });

  it("rejects invalid, zero-based, or non-line hashes", () => {
    assert.equal(lineLinks.parseJobLineHash(""), null);
    assert.equal(lineLinks.parseJobLineHash("#job-101"), null);
    assert.equal(lineLinks.parseJobLineHash("#job-101-L0"), null);
    assert.equal(lineLinks.parseJobLineHash("#job-101-L1-L0"), null);
    assert.equal(lineLinks.parseJobLineHash("#job-101-L999999999999999999999"), null);
    assert.equal(lineLinks.parseJobLineHash("#other-anchor"), null);
  });

  it("formats hashes and computes single and Shift-click range selections", () => {
    assert.equal(lineLinks.formatJobLineHash("101", 12), "#job-101-L12");
    assert.equal(lineLinks.formatJobLineHash("101", 20, 12), "#job-101-L12-L20");

    const first = lineLinks.selectJobLine(null, null, "101", 15, false);
    assert.deepEqual(first.selection, { jobId: "101", startLine: 15, endLine: 15 });

    const rangeDown = lineLinks.selectJobLine(first.selection, first.anchorLine, "101", 22, true);
    assert.deepEqual(rangeDown.selection, { jobId: "101", startLine: 15, endLine: 22 });

    const rangeUp = lineLinks.selectJobLine(
      rangeDown.selection,
      rangeDown.anchorLine,
      "101",
      9,
      true,
    );
    assert.deepEqual(rangeUp.selection, { jobId: "101", startLine: 9, endLine: 15 });
    assert.equal(lineLinks.isLineSelected(rangeUp.selection, "101", 12), true);
    assert.equal(lineLinks.isLineSelected(rangeUp.selection, "101", 16), false);
    assert.equal(lineLinks.isLineSelected(rangeUp.selection, "202", 12), false);
  });

  it("extracts job IDs from line-link hashes in run-job-selection", () => {
    assert.equal(jobSelection.parseJobHash("#job-502-L12"), "502");
    assert.equal(jobSelection.parseJobHash("#job-502-L12-L20"), "502");
    assert.equal(jobSelection.parseJobHash("#job-build-rust-L7"), "build-rust");
  });
});

describe("log virtualizer", () => {
  it("renders all rows below threshold and windows large logs with overscan", () => {
    const small = virtualizer.computeVirtualWindow({
      totalRows: 50,
      scrollTop: 0,
      viewportHeight: 400,
    });
    assert.deepEqual(small, {
      startIndex: 0,
      endIndex: 50,
      topPx: 0,
      bottomPx: 0,
      totalHeightPx: 1000,
    });

    const large = virtualizer.computeVirtualWindow({
      totalRows: 10_000,
      scrollTop: 20_000,
      viewportHeight: 400,
      rowHeight: 20,
      overscan: 25,
      threshold: 200,
    });
    assert.equal(large.startIndex, 975);
    assert.equal(large.endIndex, 1045);
    assert.equal(large.topPx, 19_500);
    assert.equal(large.bottomPx, (10_000 - 1045) * 20);
    assert.equal(large.totalHeightPx, 200_000);
    assert.equal(virtualizer.scrollTopForLine(1000, 400, 20), 19_810);
  });
});

describe("JobLogViewer SSR rendering", () => {
  const sampleJob = {
    id: "101",
    name: "clippy",
    kind: "ci",
    state: "failed",
    attempt: 1,
    maxAttempts: 1,
    workerId: "worker-1",
    exitCode: 1,
    summary: null,
    leaseExpiresAt: null,
    startedAt: "2026-12-13T19:05:04.000Z",
    finishedAt: "2026-12-13T19:05:24.000Z",
  };

  it("renders ANSI styles declaratively, 1-based line links, and escapes untrusted HTML", () => {
    const log = {
      segments: [
        {
          stream: /** @type {const} */ ("stderr"),
          text: "\x1b[1;31merror\x1b[0m: <img src=x onerror=alert(1)>\nline two\n",
        },
      ],
      bytes: 64,
    };
    const { body } = render(jobLogViewer, {
      props: {
        runId: "42",
        job: sampleJob,
        log,
        connection: "ended",
        pinnedPage: null,
        onPinnedPageChange: () => {},
        selectedLines: { jobId: "101", startLine: 2, endLine: 2 },
      },
    });

    assert.match(body, /href="#job-101-L1"/);
    assert.match(body, /href="#job-101-L2"/);
    assert.match(body, /aria-current="location"/);
    assert.match(body, /data-error-line="true"/);
    assert.match(body, /Jump to first error/);
    assert.match(body, /style="color:#f87171"/);
    assert.match(body, /font-bold/);
    assert.match(body, /\[stderr\]/);
    assert.match(body, /&lt;img src=x onerror=alert\(1\)/);
    assert.doesNotMatch(body, /<img src=x/);
  });
});
