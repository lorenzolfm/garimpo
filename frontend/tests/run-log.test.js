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
