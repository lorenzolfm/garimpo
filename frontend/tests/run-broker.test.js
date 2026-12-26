import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";

/** @type {import("vite").ViteDevServer} */
let vite;
/** @type {typeof import("../src/lib/server/run-broker")} */
let brokerMod;
/** @type {typeof import("../src/lib/proto/garimpo/v1/types")} */
let protoTypes;

/**
 * Minimal EventEmitter-backed mock matching @grpc/grpc-js ClientReadableStream
 * for watchRun and streamJobLogs.
 */
class MockGrpcStream extends EventEmitter {
  constructor() {
    super();
    this.cancelled = false;
    this.ended = false;
  }

  /** @param {unknown} message */
  pushData(message) {
    if (!this.cancelled && !this.ended) {
      this.emit("data", message);
    }
  }

  finish() {
    if (!this.cancelled && !this.ended) {
      this.ended = true;
      this.emit("end");
    }
  }

  /** @param {unknown} error */
  fail(error) {
    if (!this.cancelled && !this.ended) {
      this.ended = true;
      this.emit("error", error);
    }
  }

  cancel() {
    if (this.cancelled || this.ended) {
      return;
    }
    this.cancelled = true;
    this.ended = true;
    const err = Object.assign(new Error("1 CANCELLED: Cancelled on client"), {
      code: 1,
      details: "Cancelled on client",
    });
    this.emit("error", err);
  }
}

/**
 * @param {number | bigint} id
 * @param {number} state
 * @param {bigint} [annotationsVersion]
 */
function makeRun(id, state, annotationsVersion = 0n) {
  return {
    id: BigInt(id),
    projectId: 1n,
    triggerEvent: protoTypes.RunTriggerEvent.PUSH,
    refName: "refs/heads/main",
    headSha: "a".repeat(40),
    actor: "lorenzolfm",
    state,
    annotationsVersion,
    createdAt: undefined,
    startedAt: undefined,
    finishedAt: undefined,
    cancelReason: undefined,
    failureCause: 0,
  };
}

/**
 * @param {number | bigint} id
 * @param {number | bigint} runId
 * @param {number | bigint} jobId
 * @param {string} context
 * @param {string} markdown
 */
function makeAnnotation(id, runId, jobId, context, markdown) {
  return {
    id: BigInt(id),
    runId: BigInt(runId),
    jobId: BigInt(jobId),
    context,
    style: protoTypes.AnnotationStyle.INFO,
    markdown,
    createdAt: undefined,
    updatedAt: undefined,
  };
}

/**
 * @param {number | bigint} id
 * @param {number} state
 * @param {string} [name]
 */
function makeJob(id, state, name = `job-${id}`) {
  return {
    id: BigInt(id),
    name,
    kind: protoTypes.JobKind.STEP,
    state,
    attempt: 1,
    maxAttempts: 1,
    workerId: 1n,
    exitCode: undefined,
    failureCause: 0,
    summaryMarkdown: undefined,
    leaseExpiresAt: undefined,
    startedAt: undefined,
    finishedAt: undefined,
  };
}

/**
 * @param {number | bigint} jobId
 * @param {number | bigint} seq
 * @param {string} [text]
 */
function makeChunk(jobId, seq, text = `line-${seq}\n`) {
  return {
    jobId: BigInt(jobId),
    seq: BigInt(seq),
    stream: protoTypes.JobLogStream.STDOUT,
    data: new TextEncoder().encode(text),
  };
}

/**
 * @typedef {{ jobId: bigint, seq: bigint, stream: number, data: Uint8Array }} MockChunk
 */

class MockControlClient {
  /** @param {Map<string, MockChunk[]>} [historicalChunksByJob] */
  constructor(historicalChunksByJob = new Map()) {
    /** @type {Array<{ request: any, stream: MockGrpcStream }>} */
    this.watchCalls = [];
    /** @type {Array<{ request: any, stream: MockGrpcStream }>} */
    this.logCalls = [];
    /**
     * @type {((
     *   req: import("../src/lib/proto/garimpo/v1/control").GetJobTestTimingsRequest,
     * ) => Promise<
     *   import("../src/lib/proto/garimpo/v1/control").GetJobTestTimingsResponse
     * >) | undefined}
     */
    this.getJobTestTimings = undefined;
    /**
     * @type {((
     *   req: import("../src/lib/proto/garimpo/v1/control").ListRunAnnotationsRequest,
     * ) => Promise<
     *   import("../src/lib/proto/garimpo/v1/control").ListRunAnnotationsResponse
     * >)}
     */
    this.listRunAnnotations = async () => {
      throw new Error("unexpected ListRunAnnotations");
    };
    this.historicalChunksByJob = historicalChunksByJob;
    this.replayedChunkCount = 0;
  }

  /** @param {import("../src/lib/proto/garimpo/v1/control").WatchRunRequest} request */
  watchRun(request) {
    const stream = new MockGrpcStream();
    this.watchCalls.push({ request, stream });
    return /** @type {any} */ (stream);
  }

  /** @param {import("../src/lib/proto/garimpo/v1/control").StreamJobLogsRequest} request */
  streamJobLogs(request) {
    const stream = new MockGrpcStream();
    this.logCalls.push({ request, stream });
    const history = this.historicalChunksByJob.get(request.jobId.toString());
    if (history !== undefined) {
      queueMicrotask(() => {
        for (const chunk of history) {
          if (request.afterSeq === undefined || chunk.seq > request.afterSeq) {
            this.replayedChunkCount += 1;
            stream.pushData({ chunk });
          }
        }
        if (!request.follow) {
          stream.finish();
        }
      });
    }
    return /** @type {any} */ (stream);
  }

  get followLogCalls() {
    return this.logCalls.filter((call) => call.request.follow === true);
  }

  get drainLogCalls() {
    return this.logCalls.filter((call) => call.request.follow === false);
  }
}

/**
 * @typedef {{ id?: string, event: string, data: any }} ParsedSseEvent
 */

/**
 * Parses raw SSE frames from a ReadableStreamDefaultReader.
 */
class SseCollector {
  /** @param {Response} response */
  constructor(response) {
    assert.ok(response.body !== null, "SSE response must have a body");
    this.reader = response.body.getReader();
    this.decoder = new TextDecoder();
    this.buffer = "";
    /** @type {ParsedSseEvent[]} */
    this.events = [];
    this.done = false;
    this.pumpPromise = this.pump();
  }

  async pump() {
    try {
      while (true) {
        const { value, done } = await this.reader.read();
        if (done) {
          break;
        }
        this.buffer += this.decoder.decode(value, { stream: true });
        let boundary = this.buffer.indexOf("\n\n");
        while (boundary !== -1) {
          const raw = this.buffer.slice(0, boundary);
          this.buffer = this.buffer.slice(boundary + 2);
          this.parseFrame(raw);
          boundary = this.buffer.indexOf("\n\n");
        }
      }
    } finally {
      this.done = true;
    }
  }

  /** @param {string} raw */
  parseFrame(raw) {
    if (raw.startsWith(":")) {
      return;
    }
    let id;
    let event = "message";
    let dataStr = "";
    for (const line of raw.split("\n")) {
      if (line.startsWith("id: ")) {
        id = line.slice(4);
      } else if (line.startsWith("event: ")) {
        event = line.slice(7);
      } else if (line.startsWith("data: ")) {
        dataStr += line.slice(6);
      }
    }
    if (dataStr.length > 0) {
      this.events.push({ id, event, data: JSON.parse(dataStr) });
    }
  }

  /**
   * @param {(events: ParsedSseEvent[]) => boolean} predicate
   * @param {number} [timeoutMs]
   */
  async waitFor(predicate, timeoutMs = 2_000) {
    const start = Date.now();
    while (!predicate(this.events)) {
      if (Date.now() - start > timeoutMs) {
        throw new Error(`Timed out waiting for SSE events (got ${this.events.length})`);
      }
      await new Promise((resolve) => setTimeout(resolve, 5));
    }
  }

  async close() {
    await this.reader.cancel();
    await this.pumpPromise;
  }
}

before(async () => {
  vite = await createServer({
    logLevel: "error",
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  brokerMod = /** @type {typeof brokerMod} */ (
    await vite.ssrLoadModule("/src/lib/server/run-broker.ts")
  );
  protoTypes = /** @type {typeof protoTypes} */ (
    await vite.ssrLoadModule("/src/lib/proto/garimpo/v1/types.ts")
  );
});

after(async () => {
  await vite.close();
});

describe("parseLastEventId & serializeCursors", () => {
  it("parses valid jobId:seq cursor maps including seq 0 and rejects malformed values", () => {
    const parsed = brokerMod.parseLastEventId("102:0,101:42");
    assert.ok(parsed !== null);
    assert.equal(parsed.get("101"), 42n);
    assert.equal(parsed.get("102"), 0n);
    assert.equal(brokerMod.serializeCursors(parsed), "101:42,102:0");

    assert.equal(brokerMod.parseLastEventId(null), null);
    assert.equal(brokerMod.parseLastEventId(""), null);
    assert.equal(brokerMod.parseLastEventId("0:5"), null);
    assert.equal(brokerMod.parseLastEventId("101:-1"), null);
    assert.equal(brokerMod.parseLastEventId("abc:1"), null);
    assert.equal(brokerMod.parseLastEventId("101:1:2"), null);
  });
});

describe("RunBrokerRegistry multiplexing and permit bounds", () => {
  it("multiplexes 16 subscribers on a 64-job active run into <= 65 streams", async () => {
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0 });
    const client = new MockControlClient();
    const runId = 77n;

    const jobs = Array.from({ length: 64 }, (_, i) =>
      makeJob(1000 + i, protoTypes.JobState.RUNNING),
    );

    const controllers = [];
    const collectors = [];
    for (let i = 0; i < 16; i += 1) {
      const ac = new AbortController();
      controllers.push(ac);
      const request = new Request("http://localhost/runs/77/events", { signal: ac.signal });
      const response = registry.openEventStream(runId, request, client);
      collectors.push(new SseCollector(response));
    }

    assert.equal(client.watchCalls.length, 1, "only 1 WatchRun stream for 16 tabs");
    assert.equal(registry.brokerCount, 1);
    assert.equal(registry.subscriberCount(runId), 16);

    client.watchCalls[0].stream.pushData({
      run: makeRun(runId, protoTypes.RunState.RUNNING),
      jobs,
      jobIdsWaitingForDeployWorker: [1003n],
    });

    assert.equal(client.logCalls.length, 64, "at most 1 StreamJobLogs call per active job");
    assert.equal(client.followLogCalls.length, 64);
    const peakPermits = client.watchCalls.length + client.followLogCalls.length;
    assert.ok(peakPermits <= 65, `peak watch permits (${peakPermits}) must be <= 65`);

    // Fan out a log chunk from job 1000 to all 16 subscribers.
    client.logCalls[0].stream.pushData({ chunk: makeChunk(1000, 0, "hello all\n") });

    await Promise.all(
      collectors.map((c) => c.waitFor((events) => events.some((e) => e.event === "log"))),
    );

    for (const collector of collectors) {
      assert.equal(collector.events[0].event, "reset");
      const snapshot = collector.events.find((e) => e.event === "run");
      assert.ok(snapshot);
      assert.deepEqual(
        snapshot.data.jobs
          .filter((/** @type {any} */ job) => job.waitsForDeployWorker)
          .map((/** @type {any} */ job) => job.id),
        ["1003"],
      );
      const logEvent = collector.events.find((e) => e.event === "log");
      assert.ok(logEvent);
      assert.equal(logEvent.id, "1000:0");
      assert.equal(logEvent.data.jobId, "1000");
      assert.equal(logEvent.data.seq, "0");
    }

    // Disconnect all 16 subscribers and confirm immediate idle broker eviction.
    for (const ac of controllers) {
      ac.abort();
    }
    await Promise.all(collectors.map((c) => c.close()));

    assert.equal(registry.brokerCount, 0, "idle broker must be evicted after last disconnect");
    assert.equal(client.watchCalls[0].stream.cancelled, true);
    assert.ok(client.logCalls.every((c) => c.stream.cancelled));
  });

  it("drains a finished 64-job run with follow: false and closes cleanly", async () => {
    const history = new Map();
    const jobs = [];
    for (let i = 0; i < 64; i += 1) {
      const jobId = 2000 + i;
      jobs.push(makeJob(jobId, protoTypes.JobState.SUCCEEDED));
      history.set(String(jobId), [makeChunk(jobId, 0, `done-${i}\n`)]);
    }

    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0 });
    const client = new MockControlClient(history);
    const runId = 88n;

    const request = new Request("http://localhost/runs/88/events");
    const response = registry.openEventStream(runId, request, client);
    const collector = new SseCollector(response);

    client.watchCalls[0].stream.pushData({
      run: makeRun(runId, protoTypes.RunState.SUCCEEDED),
      jobs,
    });
    client.watchCalls[0].stream.finish();

    await collector.pumpPromise;

    assert.equal(client.followLogCalls.length, 0, "finished run must open 0 follow: true streams");
    assert.equal(
      client.drainLogCalls.length,
      64,
      "finished run drains all 64 jobs with follow: false",
    );
    assert.equal(
      collector.events.filter((e) => e.event === "log").length,
      64,
      "all 64 drained chunks delivered",
    );
    assert.equal(collector.events.at(-1)?.event, "end");
    assert.equal(registry.brokerCount, 0, "broker evicted once stream ends");
  });

  it("defers QUEUED jobs, drains terminal jobs, and removes settled handles", async () => {
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0 });
    const client = new MockControlClient();
    const runId = 99n;

    const ac = new AbortController();
    const request = new Request("http://localhost/runs/99/events", { signal: ac.signal });
    const response = registry.openEventStream(runId, request, client);
    const collector = new SseCollector(response);

    // Snapshot 1: job 1 is QUEUED, job 2 is FAILED (terminal).
    client.watchCalls[0].stream.pushData({
      run: makeRun(runId, protoTypes.RunState.RUNNING),
      jobs: [makeJob(1, protoTypes.JobState.QUEUED), makeJob(2, protoTypes.JobState.FAILED)],
    });

    assert.equal(client.logCalls.length, 1, "QUEUED job 1 must not open streamJobLogs");
    assert.equal(client.logCalls[0].request.jobId, 2n);
    assert.equal(client.logCalls[0].request.follow, false);
    assert.equal(registry.activeCallCount(runId), 2, "watchRun + job 2 drain active");

    // Settle job 2 drain call -> handle must be removed from active Set.
    client.logCalls[0].stream.finish();
    assert.equal(registry.activeCallCount(runId), 1, "settled handle removed on end");

    // Snapshot 2: job 1 transitions from QUEUED to RUNNING.
    client.watchCalls[0].stream.pushData({
      run: makeRun(runId, protoTypes.RunState.RUNNING),
      jobs: [makeJob(1, protoTypes.JobState.RUNNING), makeJob(2, protoTypes.JobState.FAILED)],
    });

    assert.equal(client.logCalls.length, 2, "job 1 opens streamJobLogs once active");
    assert.equal(client.logCalls[1].request.jobId, 1n);
    assert.equal(client.logCalls[1].request.follow, true);
    assert.equal(registry.activeCallCount(runId), 2);

    // Settle job 1 and watchRun -> activeCallCount drops to 0.
    client.logCalls[1].stream.finish();
    assert.equal(registry.activeCallCount(runId), 1);

    ac.abort();
    await collector.close();
    assert.equal(registry.brokerCount, 0);
  });
});

describe("Cursor resume via Last-Event-ID", () => {
  it("resumes after 1,000 chunks without reset or replaying seen chunks", async () => {
    const history = new Map();
    const chunks = Array.from({ length: 1_005 }, (_, seq) => makeChunk(501, seq, `chunk-${seq}\n`));
    history.set("501", chunks);

    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0, ringBufferMaxChunks: 128 });
    const client = new MockControlClient(history);
    const runId = 500n;

    // Simulate reconnect after tab already saw seq 0..999 (Last-Event-ID: 501:999).
    const ac = new AbortController();
    const request = new Request("http://localhost/runs/500/events", {
      headers: { "last-event-id": "501:999" },
      signal: ac.signal,
    });
    const response = registry.openEventStream(runId, request, client);
    const collector = new SseCollector(response);

    client.watchCalls[0].stream.pushData({
      run: makeRun(runId, protoTypes.RunState.RUNNING),
      jobs: [makeJob(501, protoTypes.JobState.RUNNING)],
    });

    await collector.waitFor((events) => events.filter((e) => e.event === "log").length === 5);

    assert.equal(
      collector.events.some((e) => e.event === "reset"),
      false,
      "cursor-resumed reconnect must omit event: reset",
    );
    assert.equal(client.logCalls.length, 1);
    assert.equal(client.logCalls[0].request.afterSeq, 999n);
    assert.equal(client.replayedChunkCount, 5, "0 previously seen chunks transferred from DB");

    const receivedSeqs = collector.events.filter((e) => e.event === "log").map((e) => e.data.seq);
    assert.deepEqual(receivedSeqs, ["1000", "1001", "1002", "1003", "1004"]);
    assert.equal(collector.events.at(-1)?.id, "501:1004");

    ac.abort();
    await collector.close();
  });

  it("serves missed chunks from ring buffer or falls back to one-shot catch-up", async () => {
    const history = new Map();
    const fullHistory = Array.from({ length: 20 }, (_, seq) => makeChunk(601, seq, `c-${seq}\n`));
    history.set("601", fullHistory);

    // Small ring buffer of 5 chunks to test both hit and miss paths.
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0, ringBufferMaxChunks: 5 });
    const client = new MockControlClient(history);
    const runId = 600n;

    // Tab 1 stays connected so broker remains alive.
    const ac1 = new AbortController();
    const res1 = registry.openEventStream(
      runId,
      new Request("http://localhost/runs/600/events", { signal: ac1.signal }),
      client,
    );
    const col1 = new SseCollector(res1);

    client.watchCalls[0].stream.pushData({
      run: makeRun(runId, protoTypes.RunState.RUNNING),
      jobs: [makeJob(601, protoTypes.JobState.RUNNING)],
    });

    await col1.waitFor((events) => events.filter((e) => e.event === "log").length === 20);
    assert.equal(client.logCalls.length, 1);
    const replaysBeforeReconnect = client.replayedChunkCount;

    // Tab 2 reconnects at seq 17 (within ring buffer [15..19]) -> ring buffer hit, 0 DB calls!
    const ac2 = new AbortController();
    const res2 = registry.openEventStream(
      runId,
      new Request("http://localhost/runs/600/events", {
        headers: { "last-event-id": "601:17" },
        signal: ac2.signal,
      }),
      client,
    );
    const col2 = new SseCollector(res2);

    await col2.waitFor((events) => events.filter((e) => e.event === "log").length === 2);
    assert.equal(client.logCalls.length, 1, "ring buffer hit must not open a new DB stream");
    assert.equal(client.replayedChunkCount, replaysBeforeReconnect);
    assert.equal(
      col2.events.some((e) => e.event === "reset"),
      false,
    );
    assert.deepEqual(
      col2.events.filter((e) => e.event === "log").map((e) => e.data.seq),
      ["18", "19"],
    );

    // Tab 3 reconnects at seq 10 (evicted from ring buffer [15..19]) ->
    // one-shot follow: false catch-up.
    const ac3 = new AbortController();
    const res3 = registry.openEventStream(
      runId,
      new Request("http://localhost/runs/600/events", {
        headers: { "last-event-id": "601:10" },
        signal: ac3.signal,
      }),
      client,
    );
    const col3 = new SseCollector(res3);

    await col3.waitFor((events) => events.filter((e) => e.event === "log").length === 9);
    assert.equal(client.logCalls.length, 2, "ring buffer miss opens one-shot catch-up");
    assert.equal(client.logCalls[1].request.follow, false);
    assert.equal(client.logCalls[1].request.afterSeq, 10n);
    assert.deepEqual(
      col3.events.filter((e) => e.event === "log").map((e) => e.data.seq),
      ["11", "12", "13", "14", "15", "16", "17", "18", "19"],
    );

    // New live chunk arrives and is delivered once to all 3 tabs.
    client.logCalls[0].stream.pushData({ chunk: makeChunk(601, 20, "live-20\n") });
    await Promise.all([
      col1.waitFor((e) => e.some((ev) => ev.event === "log" && ev.data.seq === "20")),
      col2.waitFor((e) => e.some((ev) => ev.event === "log" && ev.data.seq === "20")),
      col3.waitFor((e) => e.some((ev) => ev.event === "log" && ev.data.seq === "20")),
    ]);

    ac1.abort();
    ac2.abort();
    ac3.abort();
    await Promise.all([col1.close(), col2.close(), col3.close()]);
    assert.equal(registry.brokerCount, 0);
  });
});

describe("Slow subscriber eviction", () => {
  it("evicts slow subscribers exceeding maxPendingEvents without harming others", async () => {
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0, maxPendingEvents: 4 });
    const client = new MockControlClient();
    const runId = 700n;

    // Healthy subscriber actively reads.
    const acHealthy = new AbortController();
    const resHealthy = registry.openEventStream(
      runId,
      new Request("http://localhost/runs/700/events", { signal: acHealthy.signal }),
      client,
    );
    const colHealthy = new SseCollector(resHealthy);

    // Slow subscriber never reads from its Response body.
    const acSlow = new AbortController();
    registry.openEventStream(
      runId,
      new Request("http://localhost/runs/700/events", { signal: acSlow.signal }),
      client,
    );

    assert.equal(registry.subscriberCount(runId), 2);

    client.watchCalls[0].stream.pushData({
      run: makeRun(runId, protoTypes.RunState.RUNNING),
      jobs: [makeJob(701, protoTypes.JobState.RUNNING)],
    });

    // Push more events than maxPendingEvents (4), yielding between chunks so the
    // healthy reader drains while the slow subscriber accumulates unread frames.
    for (let seq = 0; seq < 10; seq += 1) {
      client.logCalls[0].stream.pushData({ chunk: makeChunk(701, seq, `line-${seq}\n`) });
      await new Promise((resolve) => setImmediate(resolve));
    }

    await colHealthy.waitFor((events) => events.filter((e) => e.event === "log").length === 10);

    assert.equal(
      registry.subscriberCount(runId),
      1,
      "slow subscriber must be evicted while healthy subscriber remains attached",
    );

    acHealthy.abort();
    await colHealthy.close();
    assert.equal(registry.brokerCount, 0);
  });
});

describe("Test timings multiplexing", () => {
  it("fetches timings once per job attempt and waits before end", async () => {
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0 });
    const client = new MockControlClient();
    /** @type {Array<import("../src/lib/proto/garimpo/v1/control").GetJobTestTimingsRequest>} */
    const timingsCalls = [];
    /** @type {(value: { report: any }) => void} */
    let resolveTimings = () => {};
    client.getJobTestTimings = (req) => {
      timingsCalls.push(req);
      return new Promise((resolve) => {
        resolveTimings = resolve;
      });
    };
    const runId = 800n;

    const ac1 = new AbortController();
    const res1 = registry.openEventStream(
      runId,
      new Request("http://localhost/runs/800/events", { signal: ac1.signal }),
      client,
    );
    const col1 = new SseCollector(res1);

    const finishedJob = {
      ...makeJob(801, protoTypes.JobState.SUCCEEDED),
      finishedAt: { seconds: 100n, nanos: 0 },
    };
    client.watchCalls[0].stream.pushData({
      run: makeRun(runId, protoTypes.RunState.SUCCEEDED),
      jobs: [finishedJob],
    });
    // End watchRun and log stream while getJobTestTimings is still pending.
    client.logCalls[0].stream.finish();
    client.watchCalls[0].stream.finish();

    await col1.waitFor((events) => events.some((e) => e.event === "run"));
    assert.equal(timingsCalls.length, 1);
    assert.equal(timingsCalls[0].jobId, 801n);
    assert.equal(timingsCalls[0].attempt, 1);
    assert.equal(
      col1.events.some((e) => e.event === "end"),
      false,
      "must not emit end before pending getJobTestTimings resolves",
    );

    const report = { attempt: 1, suites: [{ testCount: 1, totalMs: 500, slowest: [] }] };
    resolveTimings({ report });

    await col1.pumpPromise;
    const timingEvent = col1.events.find((e) => e.event === "test-timings");
    assert.ok(timingEvent);
    assert.equal(timingEvent.data.jobId, "801");
    assert.deepEqual(timingEvent.data.report, report);
    assert.equal(col1.events.at(-1)?.event, "end");
    assert.equal(registry.brokerCount, 0);
  });

  it("replays cached test timings to late subscribers without extra RPCs", async () => {
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0 });
    const client = new MockControlClient();
    /** @type {Array<import("../src/lib/proto/garimpo/v1/control").GetJobTestTimingsRequest>} */
    const timingsCalls = [];
    const report = { attempt: 1, suites: [{ testCount: 2, totalMs: 900, slowest: [] }] };
    client.getJobTestTimings = async (req) => {
      timingsCalls.push(req);
      return { report };
    };
    const runId = 802n;

    const ac1 = new AbortController();
    const col1 = new SseCollector(
      registry.openEventStream(
        runId,
        new Request("http://localhost/runs/802/events", { signal: ac1.signal }),
        client,
      ),
    );

    client.watchCalls[0].stream.pushData({
      run: makeRun(runId, protoTypes.RunState.RUNNING),
      jobs: [
        {
          ...makeJob(803, protoTypes.JobState.SUCCEEDED),
          finishedAt: { seconds: 100n, nanos: 0 },
        },
        makeJob(804, protoTypes.JobState.RUNNING),
      ],
    });
    await col1.waitFor((events) => events.some((e) => e.event === "test-timings"));
    assert.equal(timingsCalls.length, 1);

    const ac2 = new AbortController();
    const col2 = new SseCollector(
      registry.openEventStream(
        runId,
        new Request("http://localhost/runs/802/events", { signal: ac2.signal }),
        client,
      ),
    );
    await col2.waitFor((events) => events.some((e) => e.event === "test-timings"));
    assert.equal(timingsCalls.length, 1, "late subscriber must use cached timings");
    assert.deepEqual(col2.events.find((e) => e.event === "test-timings")?.data, {
      jobId: "803",
      report,
    });

    ac1.abort();
    ac2.abort();
    await Promise.all([col1.close(), col2.close()]);
    assert.equal(registry.brokerCount, 0);
  });
});

describe("Run stream recovery", () => {
  /** @param {import("../src/lib/server/run-broker").RunBrokerOptions} [options] */
  function setup(options = {}) {
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0, ...options });
    const client = new MockControlClient();
    /** @param {string} [cursor] */
    function connect(cursor) {
      const headers = cursor ? { "last-event-id": cursor } : undefined;
      const request = new Request("http://localhost/runs/1/events", { headers });
      return new SseCollector(registry.openEventStream(1n, request, client));
    }
    const first = connect();
    const watch = client.watchCalls[0].stream;
    const job = makeJob(7, protoTypes.JobState.RUNNING);
    const run = makeRun(1, protoTypes.RunState.RUNNING);
    watch.pushData({ run, jobs: [job] });
    const logs = client.logCalls[0].stream;
    return { registry, client, first, connect, watch, job, run, logs };
  }

  it("reclaims registry capacity on disconnect and asks excess clients to retry", async () => {
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0 });
    const client = new MockControlClient();
    const connect = () =>
      registry.openEventStream(1n, new Request("http://localhost/runs/1/events"), client);
    const streams = Array.from({ length: 1024 }, connect);
    assert.equal(registry.subscriberCount(1n), 1024);
    assert.equal(await connect().text(), ": busy\n\n");
    assert.equal(client.watchCalls.length, 1);
    await streams.pop()?.body?.cancel();
    streams.push(connect());
    assert.equal(registry.subscriberCount(1n), 1024);
    await Promise.all(streams.map((stream) => stream.body?.cancel()));
    assert.equal(registry.brokerCount, 0);
  });

  it("terminates an aborted request without waiting for an upstream event", async () => {
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0 });
    const client = new MockControlClient();
    const request = new Request("http://localhost/runs/1/events", { signal: AbortSignal.abort() });
    const reader = new SseCollector(registry.openEventStream(1n, request, client));
    await reader.pumpPromise;
    assert.equal(client.watchCalls.length, 0);
    assert.equal(registry.brokerCount, 0);
  });

  it("drains the tail when a log watch expires before the terminal snapshot", async () => {
    const { first, watch, job, logs, client } = setup();
    logs.pushData({ chunk: makeChunk(7, 0) });
    logs.finish();
    watch.pushData({
      run: makeRun(1, protoTypes.RunState.SUCCEEDED),
      jobs: [{ ...job, state: protoTypes.JobState.SUCCEEDED }],
    });
    watch.finish();
    const drain = client.drainLogCalls[0];
    assert.equal(drain.request.afterSeq, 0n);
    drain.stream.pushData({ chunk: makeChunk(7, 1) });
    drain.stream.finish();
    await first.pumpPromise;
    assert.equal(first.events.at(-2)?.id, "7:1");
    assert.equal(first.events.at(-1)?.event, "end");
  });

  it("paces cached replay through a small queue and orders live data before end", async () => {
    const { first, connect, watch, logs, client } = setup({ maxPendingEvents: 4 });
    for (let seq = 0; seq < 12; seq++) {
      logs.pushData({ chunk: makeChunk(7, seq) });
      await new Promise((resolve) => setImmediate(resolve));
    }
    const late = connect("7:0");
    logs.pushData({ chunk: makeChunk(7, 12) });
    watch.pushData({
      run: makeRun(1, protoTypes.RunState.SUCCEEDED),
      jobs: [makeJob(7, protoTypes.JobState.SUCCEEDED)],
    });
    logs.finish();
    watch.finish();
    await Promise.all([first.pumpPromise, late.pumpPromise]);
    assert.equal(client.logCalls.length, 1);
    assert.deepEqual(
      late.events.filter((event) => event.event === "log").map((event) => event.id),
      Array.from({ length: 12 }, (_, i) => `7:${i + 1}`),
    );
    assert.equal(late.events.at(-1)?.event, "end");
  });

  it("never checkpoints live data across a failed catch-up", async () => {
    const { first, connect, logs, client, registry } = setup({ ringBufferMaxChunks: 1 });
    for (let seq = 0; seq < 4; seq++) {
      logs.pushData({ chunk: makeChunk(7, seq) });
    }
    const late = connect("7:0");
    const drain = client.drainLogCalls[0].stream;
    drain.pushData({ chunk: makeChunk(7, 1) });
    logs.pushData({ chunk: makeChunk(7, 4) });
    drain.fail({ code: 1, details: "cancelled" });
    drain.emit("end");
    await late.pumpPromise;
    assert.deepEqual(
      late.events.map((event) => event.event),
      ["run", "log"],
    );
    assert.equal(late.events.at(-1)?.id, "7:1");
    assert.equal(registry.subscriberCount(1n), 1);
    const retry = connect("7:1");
    assert.equal(client.drainLogCalls[1].request.afterSeq, 1n);
    await Promise.all([first.close(), retry.close()]);
    assert.equal(registry.brokerCount, 0);
  });

  it("restarts a rerun after its prior drain finishes, including coalesced attempts", async () => {
    const { first, watch, run, logs, client, job } = setup();
    logs.pushData({ chunk: makeChunk(7, 0) });
    const failed = { ...job, state: protoTypes.JobState.FAILED };
    watch.pushData({ run, jobs: [failed] });
    watch.pushData({ run, jobs: [{ ...job, attempt: 2 }] });
    assert.equal(client.logCalls.length, 1);
    logs.finish();
    assert.deepEqual(client.logCalls[1].request, { jobId: 7n, afterSeq: 0n, follow: true });
    client.logCalls[1].stream.pushData({ chunk: makeChunk(7, 1) });
    client.logCalls[1].stream.finish();
    watch.pushData({ run, jobs: [{ ...failed, attempt: 3 }] });
    assert.deepEqual(client.logCalls[2].request, { jobId: 7n, afterSeq: 1n, follow: false });
    await first.close();
  });

  it("lets EventSource reconnect when the run watch expires or a shared log fails", async () => {
    for (const idle of [true, false]) {
      const { first, watch, logs, registry } = setup();
      logs.pushData({ chunk: makeChunk(7, 0) });
      if (idle) {
        watch.finish();
      } else {
        logs.fail({ code: 1, details: "cancelled" });
      }
      await first.pumpPromise;
      assert.equal(first.events.at(-1)?.id, "7:0");
      assert.equal(registry.brokerCount, 0);
      assert.equal(idle ? logs.cancelled : watch.cancelled, true);
    }
  });

  it("does not let a future cursor suppress a second subscriber's logs", async () => {
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0 });
    const client = new MockControlClient();
    const url = "http://localhost/runs/1/events";
    const ahead = new Request(url, { headers: { "last-event-id": "7:999" } });
    const first = new SseCollector(registry.openEventStream(1n, ahead, client));
    client.watchCalls[0].stream.pushData({
      run: makeRun(1, protoTypes.RunState.RUNNING),
      jobs: [makeJob(7, protoTypes.JobState.RUNNING)],
    });
    const second = new SseCollector(registry.openEventStream(1n, new Request(url), client));
    assert.equal(client.logCalls[0].stream.cancelled, true);
    assert.deepEqual(client.logCalls[1].request, { jobId: 7n, follow: true });
    client.logCalls[1].stream.pushData({ chunk: makeChunk(7, 0) });
    await second.waitFor((events) => events.some((event) => event.id === "7:0"));
    assert.equal(registry.activeCallCount(1n), 2);
    assert.equal(
      first.events.some((event) => event.event === "log"),
      false,
    );
    await Promise.all([first.close(), second.close()]);
  });

  it("bounds cached payload bytes even before reaching the chunk limit", async () => {
    const { first, logs, connect, client } = setup();
    for (let seq = 0; seq < 4; seq++) {
      logs.pushData({ chunk: makeChunk(7, seq, "a".repeat(65_536)) });
    }
    const second = connect("7:0");
    assert.equal(client.drainLogCalls.length, 1);
    assert.equal(client.drainLogCalls[0].request.afterSeq, 0n);
    await Promise.all([first.close(), second.close()]);
  });

  it("isolates brokers across distinct scope keys while multiplexing within a scope", async () => {
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0 });
    const clientA = new MockControlClient();
    const clientB = new MockControlClient();
    const url = "http://localhost/runs/1/events";
    const subA1 = new SseCollector(registry.openEventStream(1n, new Request(url), clientA, "a"));
    const subA2 = new SseCollector(registry.openEventStream(1n, new Request(url), clientA, "a"));
    const subB = new SseCollector(registry.openEventStream(1n, new Request(url), clientB, "b"));
    assert.equal(registry.brokerCount, 2);
    assert.equal(registry.subscriberCount(1n, "a"), 2);
    assert.equal(registry.subscriberCount(1n, "b"), 1);
    assert.equal(clientA.watchCalls.length, 1);
    assert.equal(clientB.watchCalls.length, 1);
    await Promise.all([subA1.close(), subA2.close(), subB.close()]);
    assert.equal(registry.brokerCount, 0);
  });

  it("falls back to lastEventId query param when Last-Event-ID header is absent", async () => {
    const { first, logs, registry, client } = setup();
    logs.pushData({ chunk: makeChunk(7, 0) });
    logs.pushData({ chunk: makeChunk(7, 1) });
    await first.waitFor((events) => events.some((event) => event.id === "7:1"));

    const resumed = new SseCollector(
      registry.openEventStream(
        1n,
        new Request("http://localhost/runs/1/events?lastEventId=7%3A0"),
        client,
      ),
    );
    await resumed.waitFor((events) => events.some((event) => event.id === "7:1"));
    assert.equal(
      resumed.events.some((event) => event.event === "reset"),
      false,
    );
    assert.deepEqual(
      resumed.events.filter((event) => event.event === "log").map((event) => event.id),
      ["7:1"],
    );

    const headerWins = new SseCollector(
      registry.openEventStream(
        1n,
        new Request("http://localhost/runs/1/events?lastEventId=7%3A0", {
          headers: { "last-event-id": "7:1" },
        }),
        client,
      ),
    );
    await headerWins.waitFor((events) => events.some((event) => event.event === "run"));
    logs.pushData({ chunk: makeChunk(7, 2) });
    await headerWins.waitFor((events) => events.some((event) => event.id === "7:2"));
    assert.deepEqual(
      headerWins.events.filter((event) => event.event === "log").map((event) => event.id),
      ["7:2"],
    );

    const malformed = new SseCollector(
      registry.openEventStream(
        1n,
        new Request("http://localhost/runs/1/events?lastEventId=not-a-cursor"),
        client,
      ),
    );
    await malformed.waitFor((events) => events.some((event) => event.event === "reset"));
    assert.equal(malformed.events[0]?.event, "reset");

    const invalidHeader = new SseCollector(
      registry.openEventStream(
        1n,
        new Request("http://localhost/runs/1/events?lastEventId=7%3A1", {
          headers: { "last-event-id": "invalid" },
        }),
        client,
      ),
    );
    await invalidHeader.waitFor((events) => events.some((event) => event.event === "reset"));
    assert.equal(invalidHeader.events[0]?.event, "reset");

    await Promise.all(
      [first, resumed, headerWins, malformed, invalidHeader].map((collector) => collector.close()),
    );
  });
});

describe("RunBroker annotations RPC and broadcast pre-serialization", () => {
  it("skips listRunAnnotations when annotationsVersion is unchanged", async () => {
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0 });
    const client = new MockControlClient();
    let listCalls = 0;
    client.listRunAnnotations = async () => {
      listCalls += 1;
      return { annotations: [], annotationsVersion: 0n };
    };
    const sub = new SseCollector(
      registry.openEventStream(1n, new Request("http://localhost/runs/1/events"), client),
    );
    const watch = client.watchCalls[0].stream;
    watch.pushData({
      run: makeRun(1, protoTypes.RunState.RUNNING, 0n),
      jobs: [makeJob(10, protoTypes.JobState.QUEUED)],
    });
    watch.pushData({
      run: makeRun(1, protoTypes.RunState.RUNNING, 0n),
      jobs: [makeJob(10, protoTypes.JobState.RUNNING)],
    });
    watch.pushData({
      run: makeRun(1, protoTypes.RunState.SUCCEEDED, 0n),
      jobs: [makeJob(10, protoTypes.JobState.SUCCEEDED)],
    });
    client.logCalls[0]?.stream.finish();
    watch.finish();
    await sub.waitFor((events) => events.some((event) => event.event === "end"));

    assert.equal(listCalls, 0);
    const runEvents = sub.events.filter((event) => event.event === "run");
    assert.equal(runEvents.length, 3);
    for (const ev of runEvents) {
      assert.equal("annotations" in ev.data, false);
    }
    assert.equal(
      sub.events.some((event) => event.event === "annotations"),
      false,
    );
    await sub.close();
  });

  it("fetches once on annotationsVersion bump and replays to late subscribers", async () => {
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0 });
    const client = new MockControlClient();
    let listCalls = 0;
    client.listRunAnnotations = async (req) => {
      listCalls += 1;
      assert.equal(req.runId, 1n);
      return {
        annotations: [makeAnnotation(1, 1, 10, "summary", "## Pass")],
        annotationsVersion: 1n,
      };
    };
    const first = new SseCollector(
      registry.openEventStream(1n, new Request("http://localhost/runs/1/events"), client),
    );
    const watch = client.watchCalls[0].stream;
    watch.pushData({
      run: makeRun(1, protoTypes.RunState.RUNNING, 1n),
      jobs: [makeJob(10, protoTypes.JobState.RUNNING)],
    });
    await first.waitFor((events) => events.some((event) => event.event === "annotations"));

    watch.pushData({
      run: makeRun(1, protoTypes.RunState.RUNNING, 1n),
      jobs: [makeJob(10, protoTypes.JobState.RUNNING)],
    });
    await first.waitFor((events) => events.filter((event) => event.event === "run").length >= 2);
    assert.equal(listCalls, 1);

    const late = new SseCollector(
      registry.openEventStream(1n, new Request("http://localhost/runs/1/events"), client),
    );
    await late.waitFor((events) => events.some((event) => event.event === "annotations"));
    const replayed = late.events.find((event) => event.event === "annotations");
    assert.equal(replayed?.data.annotations.length, 1);
    assert.equal(replayed?.data.annotations[0].markdown, "## Pass");
    assert.equal(listCalls, 1);

    await Promise.all([first.close(), late.close()]);
  });

  it("coalesces rapid annotationsVersion bumps and waits before end", async () => {
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0 });
    const client = new MockControlClient();
    /** @type {Array<(value: any) => void>} */
    const resolvers = [];
    client.listRunAnnotations = () =>
      new Promise((resolve) => {
        resolvers.push(resolve);
      });

    const sub = new SseCollector(
      registry.openEventStream(1n, new Request("http://localhost/runs/1/events"), client),
    );
    const watch = client.watchCalls[0].stream;
    watch.pushData({
      run: makeRun(1, protoTypes.RunState.RUNNING, 1n),
      jobs: [makeJob(10, protoTypes.JobState.QUEUED)],
    });
    watch.pushData({
      run: makeRun(1, protoTypes.RunState.RUNNING, 2n),
      jobs: [makeJob(10, protoTypes.JobState.QUEUED)],
    });
    watch.pushData({
      run: makeRun(1, protoTypes.RunState.SUCCEEDED, 3n),
      jobs: [makeJob(10, protoTypes.JobState.QUEUED)],
    });
    watch.finish();

    assert.equal(resolvers.length, 1, "concurrent bumps must coalesce to one in-flight RPC");
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.equal(
      sub.events.some((event) => event.event === "end"),
      false,
      "must not emit end while listRunAnnotations is in flight",
    );

    resolvers[0]({
      annotations: [makeAnnotation(1, 1, 10, "step", "v1")],
      annotationsVersion: 1n,
    });
    await sub.waitFor((events) => events.some((event) => event.event === "annotations"));
    assert.equal(resolvers.length, 2, "must issue one trailing fetch for coalesced version 3");

    resolvers[1]({
      annotations: [makeAnnotation(1, 1, 10, "step", "v3")],
      annotationsVersion: 3n,
    });
    await sub.waitFor((events) => events.some((event) => event.event === "end"));

    const annEvents = sub.events.filter((event) => event.event === "annotations");
    assert.equal(annEvents.length, 2);
    assert.equal(annEvents[1].data.annotations[0].markdown, "v3");
    await sub.close();
  });

  it("closes the stream when annotations fail so that a reconnect fetches them", async (t) => {
    t.mock.method(console, "error", () => {});
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0 });
    const client = new MockControlClient();
    /** @type {Array<{ resolve: (value: any) => void, reject: (reason: Error) => void }>} */
    const calls = [];
    client.listRunAnnotations = () =>
      new Promise((resolve, reject) => {
        calls.push({ resolve, reject });
      });
    const connect = () =>
      new SseCollector(
        registry.openEventStream(1n, new Request("http://localhost/runs/1/events"), client),
      );
    const first = connect();
    for (const version of [1n, 2n]) {
      client.watchCalls[0].stream.pushData({
        run: makeRun(1, protoTypes.RunState.RUNNING, version),
        jobs: [makeJob(10, protoTypes.JobState.QUEUED)],
      });
    }
    assert.equal(calls.length, 1);
    calls[0].reject(new Error("connection lost"));
    await first.pumpPromise;
    assert.equal(first.events.at(-1)?.event, "problem");
    assert.equal(registry.brokerCount, 0);
    assert.equal(calls.length, 1);

    const second = connect();
    client.watchCalls[1].stream.pushData({
      run: makeRun(1, protoTypes.RunState.RUNNING, 2n),
      jobs: [makeJob(10, protoTypes.JobState.QUEUED)],
    });
    assert.equal(calls.length, 2);
    calls[1].resolve({
      annotations: [makeAnnotation(1, 1, 10, "step", "v2")],
      annotationsVersion: 2n,
    });
    await second.waitFor((events) => events.some((event) => event.event === "annotations"));
    await second.close();
  });

  it("does not ask again for annotations older than the run announced", async (t) => {
    t.mock.method(console, "error", () => {});
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0 });
    const client = new MockControlClient();
    let listCalls = 0;
    client.listRunAnnotations = async () => {
      listCalls += 1;
      return { annotations: [], annotationsVersion: 1n };
    };
    const sub = new SseCollector(
      registry.openEventStream(1n, new Request("http://localhost/runs/1/events"), client),
    );
    client.watchCalls[0].stream.pushData({
      run: makeRun(1, protoTypes.RunState.RUNNING, 2n),
      jobs: [makeJob(10, protoTypes.JobState.QUEUED)],
    });
    await sub.pumpPromise;
    assert.equal(listCalls, 1);
    assert.equal(sub.events.at(-1)?.event, "problem");
    assert.equal(
      sub.events.some((event) => event.event === "annotations"),
      false,
    );
  });

  it("sends an empty list when a new attempt clears the annotations", async () => {
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0 });
    const client = new MockControlClient();
    const responses = [
      { annotations: [makeAnnotation(1, 1, 10, "step", "old attempt")], annotationsVersion: 1n },
      { annotations: [], annotationsVersion: 2n },
    ];
    client.listRunAnnotations = async () => {
      const response = responses.shift();
      assert.ok(response !== undefined, "one request for each version");
      return response;
    };
    const sub = new SseCollector(
      registry.openEventStream(1n, new Request("http://localhost/runs/1/events"), client),
    );
    for (const count of [1, 2]) {
      client.watchCalls[0].stream.pushData({
        run: makeRun(1, protoTypes.RunState.RUNNING, BigInt(count)),
        jobs: [makeJob(10, protoTypes.JobState.QUEUED)],
      });
      await sub.waitFor(
        (events) => events.filter((event) => event.event === "annotations").length === count,
      );
    }
    assert.deepEqual(sub.events.at(-1)?.data, { annotations: [] });
    await sub.close();
  });

  it("serializes each broadcast SSE frame once across multiple subscribers", async () => {
    const registry = new brokerMod.RunBrokerRegistry({ pingMs: 0 });
    const client = new MockControlClient();
    const subs = Array.from({ length: 5 }, () => {
      return new SseCollector(
        registry.openEventStream(1n, new Request("http://localhost/runs/1/events"), client),
      );
    });
    const watch = client.watchCalls[0].stream;
    await Promise.all(
      subs.map((sub) => sub.waitFor((events) => events.some((event) => event.event === "reset"))),
    );

    const origStringify = JSON.stringify;
    let stringifyCalls = 0;
    JSON.stringify = /** @type {typeof JSON.stringify} */ (
      (...args) => {
        stringifyCalls += 1;
        return Reflect.apply(origStringify, JSON, args);
      }
    );
    try {
      watch.pushData({
        run: makeRun(1, protoTypes.RunState.RUNNING, 0n),
        jobs: [makeJob(10, protoTypes.JobState.QUEUED)],
      });
    } finally {
      JSON.stringify = origStringify;
    }

    await Promise.all(
      subs.map((sub) => sub.waitFor((events) => events.some((event) => event.event === "run"))),
    );
    assert.equal(stringifyCalls, 1, "broadcast must call JSON.stringify once for all 5 tabs");
    await Promise.all(subs.map((sub) => sub.close()));
  });
});
