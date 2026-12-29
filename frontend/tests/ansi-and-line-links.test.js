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
/** @type {typeof import("../src/lib/log-pages")} */
let logPages;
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
  logPages = /** @type {typeof import("../src/lib/log-pages")} */ (
    await vite.ssrLoadModule("/src/lib/log-pages.ts")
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
    const runs = new ansi.AnsiStreamParser().feed(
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
    const runs = new ansi.AnsiStreamParser().feed(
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
    const runs = new ansi.AnsiStreamParser().feed(input);
    assert.equal(runs.map((run) => run.text).join(""), "docs PASS");
    assert.equal(runs[1].style.fg, "#4ade80");
  });

  it("ignores underline colors without applying their parameters", () => {
    const red = ansi.applySgrParams(ansi.DEFAULT_ANSI_STYLE, "31");
    assert.deepEqual(ansi.applySgrParams(red, "58;2;0;1;4"), red);
    assert.deepEqual(ansi.applySgrParams(red, "58;5;32"), red);
    assert.deepEqual(ansi.applySgrParams(red, "58:5:32"), red);
  });

  it("generates safe inline CSS and utility classes including inverse", () => {
    const style = ansi.applySgrParams(ansi.DEFAULT_ANSI_STYLE, "1;3;4;7;31");
    assert.equal(ansi.ansiStyleToCss(style), "color:#09090b;background-color:#f87171");
    assert.equal(ansi.ansiStyleClass(style), "font-bold italic underline");
  });
});

describe("sanitizeAnsiStream", () => {
  it("keeps newlines and following escapes after a malformed escape", () => {
    assert.equal(ansi.sanitizeAnsiStream("a\x1b\nb").text, "a\nb");
    assert.equal(ansi.sanitizeAnsiStream("a\x1b(\nb").text, "a\nb");
    assert.equal(ansi.sanitizeAnsiStream("a\x1b\x1b[31mb").text, "a\x1b[31mb");
    assert.equal(ansi.sanitizeAnsiStream("a\x1b😀b").text, "a😀b");
    assert.equal(ansi.sanitizeAnsiStream("a\x1b(Bb\x1b#8c\x1b7d").text, "abcd");
  });

  it("ends an unterminated OSC sequence at the newline", () => {
    const first = ansi.sanitizeAnsiStream("before\x1b]0;title");
    assert.equal(first.text, "before");
    const second = ansi.sanitizeAnsiStream(" cut\nerror: kept\n", first.pending);
    assert.deepEqual(second, { text: "\nerror: kept\n", pending: "" });
  });

  it("holds SGR codes that would open an empty line until text follows", () => {
    const first = ansi.sanitizeAnsiStream("\x1b[31merror\n\x1b[0m");
    assert.deepEqual(first, { text: "\x1b[31merror\n", pending: "\x1b[0m" });
    const codeOnly = ansi.sanitizeAnsiStream("\x1b[1m\x1b[3", first.pending);
    assert.deepEqual(codeOnly, { text: "", pending: "\x1b[0m\x1b[1m\x1b[3" });
    const last = ansi.sanitizeAnsiStream("2mok\x1b[0m", codeOnly.pending);
    assert.deepEqual(last, { text: "\x1b[0m\x1b[1m\x1b[32mok\x1b[0m", pending: "" });
  });

  it("bounds held SGR codes", () => {
    const codes = "\x1b[0m".repeat(2_000);
    assert.deepEqual(ansi.sanitizeAnsiStream(codes), { text: codes, pending: "" });
  });
});

describe("log lines and plain-text projections", () => {
  it("preserves per-stream SGR state across interleaved lines", () => {
    const lines = runLog.indexLogLines([
      { stream: "stdout", text: "\x1b[31merror: first line\nsecond " },
      { stream: "stderr", text: "\x1b[33mwarning line\r\n" },
      { stream: "stdout", text: "continued\x1b[0m\nnormal line\n" },
    ]);
    const { runs } = runLog.parsePageAnsiRuns(lines);
    assert.deepEqual(
      runs.map((line) => line.map((run) => [run.text, run.style.fg])),
      [
        [["error: first line", "#f87171"]],
        [["second ", "#f87171"]],
        [["warning line", "#facc15"]],
        [["continued", "#f87171"]],
        [["normal line", null]],
      ],
    );
  });

  it("removes a carriage return that precedes a trailing reset", () => {
    const lines = runLog.indexLogLines([
      { stream: "stdout", text: "\x1b[31mred\r\x1b[0m\nplain\r\n" },
    ]);
    assert.deepEqual(
      lines.map((line) => line.text),
      ["\x1b[31mred\x1b[0m", "plain"],
    );
  });

  it("carries SGR state per stream onto later pages while output grows", () => {
    /** @type {import("../src/lib/run-log").LogSegment[]} */
    const segments = [{ stream: "stdout", text: "\x1b[31m" + "red\n".repeat(1_000) }];
    const pages = new logPages.LogPages(segments);
    pages.update();
    segments.push({ stream: "stderr", text: "plain\n" });
    segments.push({ stream: "stdout", text: "red\n".repeat(1_000) + "\x1b[0mplain\n" });
    assert.equal(pages.update().lastPage, 2);

    const second = runLog.parsePageAnsiRuns(pages.read(1), pages.startStyles(1)).runs;
    assert.equal(second[0][0].style.fg, null);
    assert.equal(second[1][0].style.fg, "#f87171");
    const third = runLog.parsePageAnsiRuns(pages.read(2), pages.startStyles(2)).runs;
    assert.deepEqual(
      third.map((line) => [line[0].text, line[0].style.fg]),
      [
        ["red", "#f87171"],
        ["plain", null],
      ],
    );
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

    const [runs] = runLog.parsePageAnsiRuns(runLog.indexLogLines(segments)).runs;
    const lines = [{ plainText: runs.map((run) => run.text).join("") }];
    assert.equal(logSearch.searchLogLines(lines, "31m").totalMatches, 0);
    const lineResult = logSearch.searchLogLines(lines, "error: f");
    assert.equal(lineResult.totalMatches, 1);
    assert.deepEqual(lineResult.matchLineIndices, [0]);

    const highlighted = logSearch.applyLineHighlights(runs, lineResult.matchesByLine.get(0));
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

  it("keeps the anchor across Shift-clicks and drops one outside the selection", () => {
    const up = lineLinks.selectJobLine(
      { jobId: "101", startLine: 15, endLine: 15 },
      15,
      "101",
      9,
      true,
    );
    const down = lineLinks.selectJobLine(up.selection, up.anchorLine, "101", 22, true);
    assert.deepEqual(down.selection, { jobId: "101", startLine: 15, endLine: 22 });

    const linked = { jobId: "101", startLine: 40, endLine: 50 };
    const extended = lineLinks.selectJobLine(linked, 15, "101", 60, true);
    assert.deepEqual(extended.selection, { jobId: "101", startLine: 40, endLine: 60 });
  });

  it("extracts job IDs from line-link hashes in run-job-selection", () => {
    assert.equal(jobSelection.parseJobHash("#job-502-L12"), "502");
    assert.equal(jobSelection.parseJobHash("#job-502-L12-L20"), "502");
    assert.equal(jobSelection.parseJobHash("#job-build-rust-L7"), "build-rust");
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
    assert.match(body, /data-error-stepper/);
    assert.match(body, /1 error/);
    assert.match(body, /style="color:#f87171"/);
    assert.match(body, /font-bold/);
    assert.match(body, /\[stderr\]/);
    assert.match(body, /&lt;img src=x onerror=alert\(1\)/);
    assert.doesNotMatch(body, /<img src=x/);
  });

  it("auto-expands collapsed groups containing selectedLines and escapes group titles", () => {
    const text = [
      "::group::Setup <script>alert(1)</script>",
      "\x1b[32mrestored cache\x1b[0m",
      "::endgroup::",
      "::group::Collapsed sibling",
      "hidden line",
      "::endgroup::",
    ].join("\n");
    const log = {
      segments: [{ stream: /** @type {const} */ ("stdout"), text: `${text}\n` }],
      bytes: text.length + 1,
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

    assert.match(body, /Setup &lt;script>alert\(1\)&lt;\/script>/);
    assert.doesNotMatch(body, /<script>alert\(1\)<\/script>/);
    assert.match(body, /data-group-id="group-1"[^>]*aria-expanded="true"/);
    assert.match(body, /href="#job-101-L2"/);
    assert.match(body, /aria-current="location"/);
    assert.match(body, /style="color:#4ade80"/);
    assert.match(body, /restored cache/);
    assert.match(body, /data-group-id="group-4"[^>]*aria-expanded="false"/);
    assert.doesNotMatch(body, /hidden line/);
  });
});
