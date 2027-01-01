import assert from "node:assert/strict";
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
 * @param {Uint8Array} bytes
 * @returns {string}
 */
function base64(bytes) {
  return Buffer.from(bytes).toString("base64");
}

/**
 * @param {string} jobId
 * @param {"stdout" | "stderr" | "system"} stream
 * @param {Uint8Array} bytes
 * @returns {import("../src/lib/runs").LogChunkView}
 */
function chunk(jobId, stream, bytes) {
  return { jobId, seq: "0", stream, data: base64(bytes) };
}

describe("decodeBase64", () => {
  it("round-trips every byte value", () => {
    const bytes = Uint8Array.from({ length: 256 }, (_, index) => index);
    assert.deepEqual(runLog.decodeBase64(base64(bytes)), bytes);
    assert.deepEqual(runLog.decodeBase64(""), new Uint8Array(0));
  });
});

describe("LogChunkDecoder", () => {
  it("joins UTF-8 characters split across chunks of the same stream", () => {
    const decoder = new runLog.LogChunkDecoder();
    const bytes = new TextEncoder().encode("é✓");
    const first = decoder.decode(chunk("1", "stdout", bytes.subarray(0, 1)));
    const second = decoder.decode(chunk("1", "stdout", bytes.subarray(1)));
    assert.deepEqual(first, { jobId: "1", stream: "stdout", text: "", bytes: 1 });
    assert.deepEqual(second, { jobId: "1", stream: "stdout", text: "é✓", bytes: 4 });
  });

  it("preserves ANSI SGR sequences while stripping non-SGR CSI and OSC sequences", () => {
    const decoder = new runLog.LogChunkDecoder();
    const decoded = decoder.decode(
      chunk(
        "1",
        "stderr",
        new TextEncoder().encode(
          "\x1b]0;build title\x07\x1b[2K\x1b[1;31merror\x1b[0m: \x1b[1Aboom",
        ),
      ),
    );
    assert.equal(decoded.text, "\x1b[1;31merror\x1b[0m: boom");
  });

  it("buffers incomplete ANSI escape sequences split across chunks per job and stream", () => {
    const decoder = new runLog.LogChunkDecoder();
    const first = decoder.decode(chunk("1", "stderr", new TextEncoder().encode("before \x1b[3")));
    const otherStream = decoder.decode(
      chunk("1", "stdout", new TextEncoder().encode("stdout line\n")),
    );
    const second = decoder.decode(
      chunk("1", "stderr", new TextEncoder().encode("1merror\x1b[0m\n")),
    );
    assert.equal(first.text, "before ");
    assert.equal(otherStream.text, "stdout line\n");
    assert.equal(second.text, "\x1b[31merror\x1b[0m\n");
  });
});

describe("log times", () => {
  it("assembles long timed lines before classifying errors and preserves stream breaks", () => {
    const first = "2026-12-20T12:00:00.000Z";
    const next = "2026-12-20T12:00:01.000Z";
    const pages = new logPages.LogPages([
      { stream: "stdout", text: "err", receivedAt: first },
      { stream: "stdout", text: "or:", receivedAt: next },
      { stream: "stdout", text: " failed\r" },
      { stream: "stdout", text: "\nnext", receivedAt: next },
      { stream: "stderr", text: "warning\n" },
    ]);
    assert.equal(pages.update().firstError, 1);
    assert.deepEqual(
      pages.read(0).map(({ text, receivedAt }) => [text, receivedAt]),
      [
        ["error: failed", first],
        ["next", next],
        ["warning", undefined],
      ],
    );
  });

  it("keeps the first receipt time through split lines and page boundaries", () => {
    const first = "2026-12-20T23:59:59.100Z";
    const next = "2026-12-21T00:00:01.600Z";
    const decoder = new runLog.LogChunkDecoder();
    const chunk = { jobId: "1", stream: /** @type {const} */ ("stdout") };
    const log = runLog
      .groupByJob([
        decoder.decode({
          ...chunk,
          seq: "0",
          data: btoa("\n".repeat(logPages.LOG_PAGE_LINES - 1) + "a"),
          receivedAt: first,
        }),
        decoder.decode({ ...chunk, seq: "1", data: btoa("b\nc\n"), receivedAt: next }),
      ])
      .get("1");
    assert.ok(log);
    const pages = new logPages.LogPages(log.segments);
    pages.update();
    assert.equal(pages.read(0).at(-1)?.receivedAt, first);
    assert.equal(pages.read(1)[0].receivedAt, next);
    assert.equal(
      runLog.logTimeLabel(next, first, "America/Sao_Paulo"),
      "21:00:01.600 GMT-3 +2.500s",
    );
    assert.equal(runLog.logTimeLabel(next, null, "America/Sao_Paulo"), "21:00:01.600 GMT-3");
    assert.equal(runLog.compactLogTimeLabel(next, first, "America/Sao_Paulo"), "21:00:01 +2.5s");
    assert.equal(runLog.compactLogTimeLabel(next, null, "America/Sao_Paulo"), "21:00:01");
    assert.equal(runLog.compactLogTimeLabel(first, next, "UTC"), "23:59:59");
    assert.ok(runLog.joinJobLogText(log).endsWith("ab\nc\n"));
  });
});

describe("appendSegment", () => {
  it("bounds the text node that each append rewrites", () => {
    /** @type {import("../src/lib/run-log").LogSegment[]} */
    const segments = [];
    for (let index = 0; index < 10; index += 1) {
      runLog.appendSegment(segments, "stdout", "abcd", 8);
    }
    assert.deepEqual(
      segments.map((segment) => segment.text),
      ["abcdabcd", "abcdabcd", "abcdabcd", "abcdabcd", "abcdabcd"],
    );
  });

  it("starts a new segment when the stream changes and skips empty text", () => {
    /** @type {import("../src/lib/run-log").LogSegment[]} */
    const segments = [];
    runLog.appendSegment(segments, "stdout", "a");
    runLog.appendSegment(segments, "stdout", "");
    runLog.appendSegment(segments, "stderr", "b");
    runLog.appendSegment(segments, "stdout", "c");
    assert.deepEqual(segments, [
      { stream: "stdout", text: "a" },
      { stream: "stderr", text: "b" },
      { stream: "stdout", text: "c" },
    ]);
  });
});

describe("groupByJob", () => {
  it("coalesces a batch per job while keeping stream order and byte counts", () => {
    const grouped = runLog.groupByJob([
      { jobId: "1", stream: "stdout", text: "a", bytes: 1 },
      { jobId: "2", stream: "stdout", text: "x", bytes: 1 },
      { jobId: "1", stream: "stdout", text: "b", bytes: 1 },
      { jobId: "1", stream: "stderr", text: "c", bytes: 2 },
      { jobId: "1", stream: "stdout", text: "", bytes: 0 },
    ]);
    assert.deepEqual([...grouped.keys()], ["1", "2"]);
    assert.deepEqual(grouped.get("1"), {
      segments: [
        { stream: "stdout", text: "ab" },
        { stream: "stderr", text: "c" },
      ],
      bytes: 4,
    });
    assert.deepEqual(grouped.get("2"), { segments: [{ stream: "stdout", text: "x" }], bytes: 1 });
  });
});

describe("hasJobLogOutput and joinJobLogText", () => {
  it("reports output presence without concatenating and joins all segments when requested", () => {
    assert.equal(runLog.hasJobLogOutput(undefined), false);
    assert.equal(runLog.joinJobLogText(undefined), "");

    const emptyLog = { segments: [], bytes: 0 };
    assert.equal(runLog.hasJobLogOutput(emptyLog), false);
    assert.equal(runLog.joinJobLogText(emptyLog), "");

    /** @type {import("../src/lib/run-log").JobLog} */
    const multiSegmentLog = {
      segments: [
        { stream: "stdout", text: "line 1\n" },
        { stream: "stderr", text: "warn\n" },
        { stream: "system", text: "done" },
      ],
      bytes: 16,
    };
    assert.equal(runLog.hasJobLogOutput(multiSegmentLog), true);
    assert.equal(runLog.joinJobLogText(multiSegmentLog), "line 1\nwarn\ndone");
  });

  it("formats timed lines, untimed lines, and partial tails when times are given", () => {
    const startedAt = "2026-12-20T12:00:00.000Z";
    const t1 = "2026-12-20T12:00:01.250Z";
    const t2 = "2026-12-20T12:00:02.500Z";
    /** @type {import("../src/lib/run-log").JobLog} */
    const log = {
      segments: [
        { stream: "stdout", text: "\x1b[32mhel", receivedAt: t1 },
        { stream: "stdout", text: "lo\x1b[0m\n", receivedAt: t2 },
        { stream: "stderr", text: "\x1b[31mwarn\x1b[0m\n" },
        { stream: "stdout", text: "partial tail", receivedAt: t2 },
      ],
      bytes: 40,
    };

    assert.equal(runLog.joinJobLogText(log), "hello\nwarn\npartial tail");
    assert.equal(
      runLog.joinJobLogText(log, { startedAt, zone: "UTC" }),
      ["12:00:01.250 UTC +1.250s hello\n", "warn\n", "12:00:02.500 UTC +2.500s partial tail"].join(
        "",
      ),
    );
    assert.equal(
      runLog.joinJobLogText(log, { startedAt: null, zone: "UTC" }),
      ["12:00:01.250 UTC hello\n", "warn\n", "12:00:02.500 UTC partial tail"].join(""),
    );
    assert.equal(
      runLog.joinJobLogText(log, {
        startedAt,
        zone: "America/Sao_Paulo",
      }),
      [
        "09:00:01.250 GMT-3 +1.250s hello\n",
        "warn\n",
        "09:00:02.500 GMT-3 +2.500s partial tail",
      ].join(""),
    );
  });

  it("starts a new line for a timestamp when another stream interrupts a line", () => {
    const at = "2026-12-20T12:00:01.250Z";
    /** @type {import("../src/lib/run-log").JobLog} */
    const log = {
      segments: [
        { stream: "stdout", text: "one\n\npar", receivedAt: at },
        { stream: "stdout", text: "tial", receivedAt: "2026-12-20T12:00:02.000Z" },
        { stream: "stderr", text: "warn\n", receivedAt: at },
        { stream: "stdout", text: "rest\n", receivedAt: at },
      ],
      bytes: 22,
    };
    const lines = ["one", "", "partial", "warn", "rest"];

    assert.deepEqual(
      runLog.indexLogLines(log.segments).map((line) => line.text),
      lines,
    );
    assert.equal(
      runLog.joinJobLogText(log, { startedAt: null, zone: "UTC" }),
      lines.map((line) => `12:00:01.250 UTC ${line}\n`).join(""),
    );
  });

  it("exports an untimed log unchanged when times are given", () => {
    /** @type {import("../src/lib/run-log").JobLog} */
    const log = {
      segments: [
        { stream: "stdout", text: "one\r\npar" },
        { stream: "stderr", text: "warn\n" },
      ],
      bytes: 13,
    };
    const text = runLog.joinJobLogText(log, { startedAt: null, zone: "UTC" });

    assert.equal(text, "one\r\nparwarn\n");
    assert.equal(text, runLog.joinJobLogText(log));
  });

  it("rejects negative byte counts", () => {
    const corrupt = { segments: [], bytes: -1 };
    assert.throws(() => runLog.hasJobLogOutput(corrupt), /non-negative integer/);
    assert.throws(() => runLog.joinJobLogText(corrupt), /non-negative integer/);
  });
});

describe("line indexing and error detection", () => {
  it("indexes 1-based lines across split chunks, CRLF, blank lines, and stream switches", () => {
    /** @type {import("../src/lib/run-log").LogLine[]} */
    const lines = [];
    runLog.appendLogLines(lines, "stdout", "hel");
    runLog.appendLogLines(lines, "stdout", "lo\r\n\nwor");
    runLog.appendLogLines(lines, "stdout", "ld\n");
    runLog.appendLogLines(lines, "stderr", "error[E0308]: mismatched types\n");
    runLog.appendLogLines(lines, "stdout", "partial");
    runLog.appendLogLines(lines, "system", "[garimpo-worker] done\n");

    assert.deepEqual(lines, [
      { number: 1, stream: "stdout", text: "hello", terminated: true, isError: false },
      { number: 2, stream: "stdout", text: "", terminated: true, isError: false },
      { number: 3, stream: "stdout", text: "world", terminated: true, isError: false },
      {
        number: 4,
        stream: "stderr",
        text: "error[E0308]: mismatched types",
        terminated: true,
        isError: true,
      },
      { number: 5, stream: "stdout", text: "partial", terminated: false, isError: false },
      {
        number: 6,
        stream: "system",
        text: "[garimpo-worker] done",
        terminated: true,
        isError: false,
      },
    ]);

    assert.equal(runLog.segmentStreamBadge(lines, 0), null);
    assert.deepEqual(runLog.segmentStreamBadge(lines, 3), { stream: "stderr", label: "[stderr]" });
    assert.deepEqual(runLog.segmentStreamBadge(lines, 5), { stream: "system", label: "[system]" });
  });

  it("derives indexed lines from segments and detects first error line", () => {
    const lines = runLog.indexLogLines([
      { stream: "stdout", text: "Compiling thiserror v2.0.0\ntest ok; 0 failed\n" },
      { stream: "stderr", text: "error: builder for '/nix/store/a.drv' failed\n" },
      { stream: "stdout", text: "test auth::login ... FAILED\n" },
    ]);
    assert.equal(lines.length, 4);
    assert.equal(lines[0].isError, false);
    assert.equal(lines[1].isError, false);
    assert.equal(lines[2].isError, true);
    assert.equal(lines[3].isError, true);
    assert.equal(runLog.findFirstErrorLine(lines)?.number, 3);
  });

  it("identifies Rust, Nix, and test failure markers without false positives", () => {
    assert.equal(runLog.isErrorLogLine("stderr", "error: aborting due to previous error"), true);
    assert.equal(runLog.isErrorLogLine("stderr", "error[E0599]: no method named `foo`"), true);
    assert.equal(runLog.isErrorLogLine("stdout", "test suite::case ... FAILED"), true);
    assert.equal(
      runLog.isErrorLogLine("stderr", "thread 'main' panicked at src/main.rs:12:5:"),
      true,
    );
    assert.equal(runLog.isErrorLogLine("stderr", "fatal: not a git repository"), true);
    assert.equal(
      runLog.isErrorLogLine("stderr", "builder for '/nix/store/x-check.drv' failed with exit 1"),
      true,
    );
    assert.equal(runLog.isErrorLogLine("stdout", "Compiling thiserror v1.0.69"), false);
    assert.equal(runLog.isErrorLogLine("stdout", "test result: ok. 42 passed; 0 failed"), false);
    assert.equal(runLog.isErrorLogLine("system", "error: worker notice"), false);
    assert.equal(runLog.isErrorLogLine("stderr", ""), false);
  });

  it("formats and parses #job-<id>-L<n> permalink fragments", () => {
    assert.equal(runLog.formatLineFragment("101", 42), "#job-101-L42");
    assert.deepEqual(runLog.parseLineFragment("#job-101-L42"), { jobId: "101", line: 42 });
    assert.deepEqual(runLog.parseLineFragment("job-job-1-L7"), { jobId: "job-1", line: 7 });
    assert.equal(runLog.parseLineFragment(""), null);
    assert.equal(runLog.parseLineFragment("#job-101"), null);
    assert.equal(runLog.parseLineFragment("#job-101-L0"), null);
    assert.equal(runLog.parseLineFragment("#job-101-L-5"), null);
    assert.throws(() => runLog.formatLineFragment(" ", 1), /jobId must be non-empty/);
    assert.throws(() => runLog.formatLineFragment("101", 0), /positive integer/);
    assert.throws(() => runLog.formatLineFragment("101", 2 ** 53), /positive integer/);
    assert.equal(runLog.parseLineFragment("#job-101-L9007199254740992"), null);
  });
});

describe("paged live logs", () => {
  it("keeps stable line numbers across CRLF, segment, stream and page boundaries", () => {
    const { LogPages, LOG_PAGE_LINES: size, pageForLine } = logPages;
    /** @type {import("../src/lib/run-log").LogSegment[]} */
    const segments = [];
    const pages = new LogPages(segments);
    assert.deepEqual(pages.update(), {
      lastPage: 0,
      lineCount: 0,
      firstError: null,
      errorLines: [],
      errorCount: 0,
      tailRevision: 0,
    });
    assert.deepEqual(pages.read(0), []);
    assert.equal(pageForLine(size), 0);
    assert.equal(pageForLine(size + 1), 1);
    assert.throws(() => pageForLine(0), /positive/);
    assert.throws(() => pages.read(1), /missing log page/);

    runLog.appendSegment(segments, "stdout", "\n".repeat(size - 1) + "err");
    assert.deepEqual(pages.update(), {
      lastPage: 0,
      lineCount: size,
      firstError: null,
      errorLines: [],
      errorCount: 0,
      tailRevision: 1,
    });
    assert.equal(pages.search("error").totalMatches, 0);
    runLog.appendSegment(segments, "stdout", "or: one\r", 1);
    assert.deepEqual(pages.update(), {
      lastPage: 0,
      lineCount: size,
      firstError: size,
      errorLines: [size],
      errorCount: 1,
      tailRevision: 2,
    });
    assert.equal(pages.search("error").totalMatches, 1);
    runLog.appendSegment(segments, "stdout", "\n" + "tail\n".repeat(size - 1) + "partial");
    assert.deepEqual(pages.update(), {
      lastPage: 1,
      lineCount: size * 2,
      firstError: size,
      errorLines: [size],
      errorCount: 1,
      tailRevision: 3,
    });
    runLog.appendSegment(segments, "stderr", "error: two\n");
    const expected = {
      lastPage: 2,
      lineCount: size * 2 + 1,
      firstError: size,
      errorLines: [size, size * 2 + 1],
      errorCount: 2,
      tailRevision: 4,
    };
    assert.deepEqual(pages.update(), expected);
    assert.deepEqual(pages.update(), expected);
    assert.equal(pages.read(0).at(-1)?.text, "error: one");
    assert.deepEqual(
      [0, 1, 2].flatMap((page) => pages.read(page)),
      runLog.indexLogLines(segments),
    );
    assert.deepEqual(pages.search("error"), {
      totalMatches: 2,
      offsets: [0, 1, 1],
      matchPages: [0, 2],
      capped: false,
    });
    assert.equal(pages.search("tail").totalMatches, size - 1);
    assert.equal(pages.search("error").totalMatches, 2);

    runLog.appendSegment(segments, "stderr", "error: three\n");
    assert.deepEqual(pages.update(), {
      lastPage: 2,
      lineCount: size * 2 + 2,
      firstError: size,
      errorLines: [size, size * 2 + 1, size * 2 + 2],
      errorCount: 3,
      tailRevision: 5,
    });
  });

  it("counts all matches while bounding highlighted results across pages", () => {
    const count = logPages.LOG_PAGE_LINES * 3;
    const pages = new logPages.LogPages([{ stream: "stdout", text: "ok\n".repeat(count) }]);
    assert.equal(pages.update().lineCount, count);
    const search = pages.search("ok");
    assert.equal(search.capped, true);
    assert.equal(search.matchPages.length, 1_000);
    assert.equal(search.totalMatches, count);
    assert.equal(pages.read(2).at(-1)?.number, count);
  });

  it("counts all error lines while bounding navigable errorLines and stepping cleanly", () => {
    const totalErrors = logPages.LOG_ERROR_LINES_MAX + 250;
    const pages = new logPages.LogPages([
      { stream: "stderr", text: "error: boom\n".repeat(totalErrors) },
    ]);
    const summary = pages.update();
    assert.equal(summary.errorCount, totalErrors);
    assert.equal(summary.errorLines.length, logPages.LOG_ERROR_LINES_MAX);
    assert.equal(summary.firstError, 1);
    assert.equal(summary.errorLines.at(-1), logPages.LOG_ERROR_LINES_MAX);

    assert.equal(logPages.resolveActiveErrorIndex([2, 5, 9], null), null);
    assert.equal(logPages.resolveActiveErrorIndex([2, 5, 9], 1), null);
    assert.equal(logPages.resolveActiveErrorIndex([2, 5, 9], 5), 1);
    assert.equal(logPages.resolveActiveErrorIndex([2, 5, 9], 9), 2);
    assert.equal(logPages.stepErrorIndex(null, 0, 1), null);
    assert.equal(logPages.stepErrorIndex(null, 3, 1), 0);
    assert.equal(logPages.stepErrorIndex(null, 3, -1), 2);
    assert.equal(logPages.stepErrorIndex(2, 3, 1), 0);
    assert.equal(logPages.stepErrorIndex(0, 3, -1), 2);
    assert.equal(logPages.formatErrorStepperLabel(null, 1, 1), "1 error");
    assert.equal(logPages.formatErrorStepperLabel(0, 2, 2), "1 of 2 errors");
    assert.equal(
      logPages.formatErrorStepperLabel(0, totalErrors, logPages.LOG_ERROR_LINES_MAX),
      `1 of ${totalErrors} errors (first ${logPages.LOG_ERROR_LINES_MAX})`,
    );
  });
});

describe("collapsible log groups", () => {
  it("parses GitHub and Buildkite markers while ignoring diffs and mid-line prefixes", () => {
    assert.deepEqual(runLog.parseLogGroupMarker("stdout", "::group::Restore Nix cargo cache"), {
      kind: "start",
      syntax: "github",
      title: "Restore Nix cargo cache",
      defaultExpanded: false,
    });
    assert.deepEqual(
      runLog.parseLogGroupMarker("stderr", "\x1b[1;36m::group::Compile crates\x1b[0m"),
      {
        kind: "start",
        syntax: "github",
        title: "Compile crates",
        defaultExpanded: false,
      },
    );
    assert.deepEqual(runLog.parseLogGroupMarker("stdout", "::endgroup::"), {
      kind: "end",
      syntax: "github",
    });
    assert.deepEqual(runLog.parseLogGroupMarker("stdout", "--- Setup environment"), {
      kind: "start",
      syntax: "buildkite",
      title: "Setup environment",
      defaultExpanded: false,
    });
    assert.deepEqual(runLog.parseLogGroupMarker("stdout", "+++ Run tests"), {
      kind: "start",
      syntax: "buildkite",
      title: "Run tests",
      defaultExpanded: true,
    });

    assert.equal(runLog.parseLogGroupMarker("stdout", "--- a/src/main.rs"), null);
    assert.equal(runLog.parseLogGroupMarker("stdout", "+++ b/src/main.rs"), null);
    assert.equal(runLog.parseLogGroupMarker("stdout", "--- /dev/null"), null);
    assert.equal(runLog.parseLogGroupMarker("stdout", "+++ /dev/null"), null);
    assert.equal(
      runLog.parseLogGroupMarker(
        "stderr",
        "garimpo-clippy> +++ command cargo clippy --all-targets --workspace",
      ),
      null,
    );
    assert.equal(runLog.parseLogGroupMarker("stdout", "  --- indented header"), null);
    assert.equal(runLog.parseLogGroupMarker("stdout", "::group::   "), null);
    assert.equal(runLog.parseLogGroupMarker("system", "::group::System group"), null);
  });

  it("builds groups with preserved 1-based line numbers, error propagation, and edge cases", () => {
    const raw = [
      "::endgroup::",
      "::group::Restore cache",
      "restoring target/",
      "::endgroup::",
      "--- Run clippy",
      "Checking garimpo-core",
      "error[E0308]: mismatched types",
      "+++ Upload artifacts",
      "uploading report.xml",
    ].join("\n");
    const log = {
      segments: [{ stream: /** @type {const} */ ("stdout"), text: `${raw}\n` }],
      bytes: raw.length + 1,
    };
    const lines = runLog.indexLogLines(log.segments);
    assert.deepEqual(
      lines.map((line) => line.number),
      [1, 2, 3, 4, 5, 6, 7, 8, 9],
    );

    const groupsById = new Map();
    runLog.scanLogGroups(lines, groupsById, { open: [], overflow: 0 }, new Set());
    const groups = [...groupsById.values()];
    assert.deepEqual(groups, [
      {
        id: "group-2",
        title: "Restore cache",
        syntax: "github",
        startLine: 2,
        endLine: 4,
        defaultExpanded: false,
        hasError: false,
        lineCount: 1,
        closed: true,
        parentId: null,
      },
      {
        id: "group-5",
        title: "Run clippy",
        syntax: "buildkite",
        startLine: 5,
        endLine: 7,
        defaultExpanded: false,
        hasError: true,
        lineCount: 2,
        closed: true,
        parentId: null,
      },
      {
        id: "group-8",
        title: "Upload artifacts",
        syntax: "buildkite",
        startLine: 8,
        endLine: 9,
        defaultExpanded: true,
        hasError: false,
        lineCount: 1,
        closed: false,
        parentId: null,
      },
    ]);

    assert.equal(runLog.joinJobLogText(log), `${raw}\n`);
  });

  it("searches rendered titles and stray markers without counting hidden syntax", () => {
    const text = "::group::group\n::endgroup::\n::endgroup::\n+++ next\n";
    const pages = new logPages.LogPages([{ stream: "stdout", text }]);
    pages.update();
    assert.deepEqual(
      pages.searchableLines(pages.read(0)).map((line) => line.plainText),
      ["group", "", "::endgroup::", "next"],
    );
    assert.equal(pages.search("group").totalMatches, 2);
    assert.equal(pages.search("+++").totalMatches, 0);
    assert.equal(pages.search("endgroup").totalMatches, 1);
  });

  it("bounds nested groups across pages and pairs excess markers as literal lines", () => {
    const depth = logPages.LOG_PAGE_LINES + 1;
    const text =
      "::group::x\n".repeat(depth) +
      "error: failed\n" +
      "::endgroup::\n".repeat(depth) +
      "outside\n";
    const pages = new logPages.LogPages([{ stream: "stdout", text }]);
    pages.update();
    const limit = runLog.LOG_GROUP_DEPTH_MAX;
    assert.equal([...pages.groups()].length, limit);
    assert.equal(pages.startGroups(1).length, limit);
    assert.equal(pages.enclosingGroupsForLine(depth + 1).length, limit);
    assert.equal(pages.group("group-1")?.hasError, true);
    assert.equal(pages.group("group-1")?.endLine, depth * 2 + 1);
    assert.equal(pages.search("endgroup").totalMatches, depth - limit);
    assert.equal(pages.isGroupEnd(depth + 2), false);
    assert.equal(pages.isGroupEnd(depth * 2 + 1), true);
    assert.deepEqual(pages.enclosingGroupsForLine(depth * 2 + 2), []);
  });

  it("drops stale continuations when a partial line becomes a Buildkite header", () => {
    const text = "--- previous\n" + "line\n".repeat(logPages.LOG_PAGE_LINES - 1) + "++";
    const segments = [{ stream: /** @type {const} */ ("stdout"), text }];
    const pages = new logPages.LogPages(segments);
    pages.update();
    assert.equal(pages.startGroups(1).length, 1);
    segments[0].text += "+ next\n";
    pages.update();
    assert.deepEqual(pages.startGroups(1), []);
    assert.equal(pages.group("group-1")?.endLine, logPages.LOG_PAGE_LINES);
    assert.equal(pages.search("+++").totalMatches, 0);
  });

  it("tracks open groups and propagates errors across 1,000-line page boundaries", () => {
    const size = logPages.LOG_PAGE_LINES;
    /** @type {import("../src/lib/run-log").LogSegment[]} */
    const segments = [
      {
        stream: "stdout",
        text: `::group::Long build\n${"compiling crate\n".repeat(size - 1)}`,
      },
    ];
    const pages = new logPages.LogPages(segments);
    assert.equal(pages.update().lastPage, 0);
    assert.deepEqual([...pages.groups()], [pages.group("group-1")]);
    assert.equal(pages.group("group-1")?.hasError, false);
    assert.equal(pages.group("group-1")?.lineCount, size - 1);

    segments.push({
      stream: "stderr",
      text: "error[E0308]: mismatched types\n::endgroup::\nafter group\n",
    });
    assert.equal(pages.update().lastPage, 1);

    const continued = pages.startGroups(1);
    assert.equal(continued.length, 1);
    assert.equal(continued[0].id, "group-1");
    assert.equal(continued[0].hasError, true);
    assert.equal(continued[0].closed, true);
    assert.equal(continued[0].endLine, size + 2);
    assert.equal(continued[0].lineCount, size);
    assert.deepEqual(
      pages.enclosingGroupsForLine(size + 1).map((group) => group.id),
      ["group-1"],
    );
    assert.deepEqual(pages.enclosingGroupsForLine(size + 3), []);
  });
});
