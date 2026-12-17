import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("../src/lib/run-log")} */
let runLog;

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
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

  it("strips ANSI escape sequences", () => {
    const decoder = new runLog.LogChunkDecoder();
    const decoded = decoder.decode(
      chunk("1", "stderr", new TextEncoder().encode("\x1b[1;31merror\x1b[0m: boom")),
    );
    assert.equal(decoded.text, "error: boom");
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

    assert.equal(runLog.lineStreamBadge(lines, 0), null);
    assert.deepEqual(runLog.lineStreamBadge(lines, 3), { stream: "stderr", label: "[stderr]" });
    assert.deepEqual(runLog.lineStreamBadge(lines, 5), { stream: "system", label: "[system]" });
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
  });
});
