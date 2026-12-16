import type {
  GetJobTestTimingsRequest,
  GetJobTestTimingsResponse,
  JobTestTimings,
  StreamJobLogsRequest,
  StreamJobLogsResponse,
  WatchRunRequest,
  WatchRunResponse,
} from "$lib/proto/garimpo/v1/control";
import { JobState } from "$lib/proto/garimpo/v1/types";
import type { LogChunkView, RunSnapshot } from "$lib/runs";
import { grpcCode, grpcProblem, jobView, logChunkView, parseId, runView } from "$lib/server/ci";
import { status as GrpcStatus, type ClientReadableStream } from "@grpc/grpc-js";

const DEFAULT_PING_MS = 15_000;
const DEFAULT_JOBS_FOLLOWED_MAX = 64;
const DEFAULT_RING_BUFFER_MAX_CHUNKS = 512;
const DEFAULT_MAX_PENDING_EVENTS = 256;
const MAX_CURSOR_ENTRIES = 128;
const SEQ_PATTERN = /^(0|[1-9][0-9]{0,18})$/;
const INT64_MAX = 9_223_372_036_854_775_807n;

const ACTIVE_JOB_STATES = new Set<JobState>([JobState.LEASED, JobState.RUNNING, JobState.STOPPING]);

const TERMINAL_JOB_STATES = new Set<JobState>([
  JobState.SUCCEEDED,
  JobState.FAILED,
  JobState.CANCELLED,
  JobState.TIMED_OUT,
  JobState.WORKER_LOST,
  JobState.CRASHED,
  JobState.INCOMPLETE,
  JobState.PREEMPTED,
]);

export interface RunStreamClient {
  watchRun(request: WatchRunRequest): ClientReadableStream<WatchRunResponse>;
  streamJobLogs(request: StreamJobLogsRequest): ClientReadableStream<StreamJobLogsResponse>;
  getJobTestTimings?: (request: GetJobTestTimingsRequest) => Promise<GetJobTestTimingsResponse>;
}

export interface RunBrokerOptions {
  pingMs?: number;
  jobsFollowedMax?: number;
  ringBufferMaxChunks?: number;
  maxPendingEvents?: number;
}

type ResolvedOptions = Required<RunBrokerOptions>;

function resolveOptions(options?: RunBrokerOptions): ResolvedOptions {
  return {
    pingMs: options?.pingMs ?? DEFAULT_PING_MS,
    jobsFollowedMax: options?.jobsFollowedMax ?? DEFAULT_JOBS_FOLLOWED_MAX,
    ringBufferMaxChunks: options?.ringBufferMaxChunks ?? DEFAULT_RING_BUFFER_MAX_CHUNKS,
    maxPendingEvents: options?.maxPendingEvents ?? DEFAULT_MAX_PENDING_EVENTS,
  };
}

export function isActiveJobState(state: JobState): boolean {
  return ACTIVE_JOB_STATES.has(state);
}

export function isTerminalJobState(state: JobState): boolean {
  return TERMINAL_JOB_STATES.has(state);
}

function parseNonNegativeSeq(raw: string): bigint | null {
  if (!SEQ_PATTERN.test(raw)) {
    return null;
  }
  const value = BigInt(raw);
  return value <= INT64_MAX ? value : null;
}

/**
 * Parses a Last-Event-ID header containing comma-separated `jobId:seq` pairs.
 * Returns null if missing, empty, or malformed.
 */
export function parseLastEventId(header: string | null | undefined): Map<string, bigint> | null {
  if (header === null || header === undefined) {
    return null;
  }
  const trimmed = header.trim();
  if (trimmed.length === 0) {
    return null;
  }
  const parts = trimmed.split(",");
  if (parts.length > MAX_CURSOR_ENTRIES) {
    return null;
  }
  const cursors = new Map<string, bigint>();
  for (const part of parts) {
    const colon = part.indexOf(":");
    if (colon <= 0 || colon !== part.lastIndexOf(":")) {
      return null;
    }
    const rawJobId = part.slice(0, colon);
    const rawSeq = part.slice(colon + 1);
    const jobId = parseId(rawJobId);
    const seq = parseNonNegativeSeq(rawSeq);
    if (jobId === null || seq === null) {
      return null;
    }
    const key = jobId.toString();
    const prev = cursors.get(key);
    if (prev === undefined || seq > prev) {
      cursors.set(key, seq);
    }
  }
  return cursors.size > 0 ? cursors : null;
}

export function serializeCursors(cursors: ReadonlyMap<string, bigint>): string {
  const keys = Array.from(cursors.keys()).sort((a, b) => {
    const diff = BigInt(a) - BigInt(b);
    return diff < 0n ? -1 : diff > 0n ? 1 : 0;
  });
  return keys.map((key) => `${key}:${cursors.get(key)!.toString()}`).join(",");
}

class JobLogBuffer {
  readonly chunks: LogChunkView[] = [];
  /**
   * Highest sequence number known to be missing from the front of `chunks`,
   * either because it was evicted from the ring buffer or because the upstream
   * stream was opened with `afterSeq = evictedMaxSeq`.
   * When null, `chunks` contains every chunk from the start of the job.
   */
  evictedMaxSeq: bigint | null;
  latestSeq: bigint | null;
  private readonly maxChunks: number;

  constructor(maxChunks: number, startAfterSeq: bigint | undefined) {
    this.maxChunks = maxChunks;
    this.evictedMaxSeq = startAfterSeq ?? null;
    this.latestSeq = startAfterSeq ?? null;
  }

  push(chunk: LogChunkView): void {
    const seq = BigInt(chunk.seq);
    if (this.latestSeq !== null && seq <= this.latestSeq) {
      return;
    }
    this.latestSeq = seq;
    if (this.maxChunks <= 0) {
      this.evictedMaxSeq = seq;
      return;
    }
    if (this.chunks.length >= this.maxChunks) {
      const evicted = this.chunks.shift();
      if (evicted !== undefined) {
        const evictedSeq = BigInt(evicted.seq);
        if (this.evictedMaxSeq === null || evictedSeq > this.evictedMaxSeq) {
          this.evictedMaxSeq = evictedSeq;
        }
      }
    }
    this.chunks.push(chunk);
  }

  covers(afterSeq: bigint | undefined): boolean {
    if (this.evictedMaxSeq === null) {
      return true;
    }
    return afterSeq !== undefined && afterSeq >= this.evictedMaxSeq;
  }

  chunksAfter(afterSeq: bigint | undefined): LogChunkView[] {
    if (afterSeq === undefined) {
      return this.chunks.slice();
    }
    return this.chunks.filter((chunk) => BigInt(chunk.seq) > afterSeq);
  }
}

interface TrackedJob {
  jobId: bigint;
  buffer: JobLogBuffer;
  settled: boolean;
  following: boolean;
}

class SseSubscriber {
  readonly cursors: Map<string, bigint>;
  readonly resume: boolean;
  private readonly encoder = new TextEncoder();
  private readonly catchUpCalls = new Set<ClientReadableStream<unknown>>();
  private readonly pendingLiveByJob = new Map<string, LogChunkView[]>();
  private readonly catchingUpJobs = new Set<string>();
  private readonly maxPendingEvents: number;
  private readonly onClose: (subscriber: SseSubscriber) => void;
  private controller: ReadableStreamDefaultController<Uint8Array> | undefined;
  private ping: ReturnType<typeof setInterval> | undefined;
  private open = true;
  private pendingLiveCount = 0;

  constructor(
    resumeCursors: Map<string, bigint> | null,
    maxPendingEvents: number,
    onClose: (subscriber: SseSubscriber) => void,
  ) {
    this.resume = resumeCursors !== null;
    this.cursors = resumeCursors !== null ? new Map(resumeCursors) : new Map();
    this.maxPendingEvents = maxPendingEvents;
    this.onClose = onClose;
  }

  get isOpen(): boolean {
    return this.open;
  }

  get catchUpsOpen(): number {
    return this.catchingUpJobs.size;
  }

  attachController(controller: ReadableStreamDefaultController<Uint8Array>, pingMs: number): void {
    this.controller = controller;
    if (!this.resume) {
      this.sendEvent("reset", {});
    }
    if (pingMs > 0) {
      this.ping = setInterval(() => {
        this.sendComment("ping");
      }, pingMs);
      this.ping.unref?.();
    }
  }

  private enqueueFrame(frame: string): boolean {
    if (!this.open || this.controller === undefined) {
      return false;
    }
    if (this.controller.desiredSize !== null && this.controller.desiredSize <= 0) {
      this.close(true);
      return false;
    }
    try {
      this.controller.enqueue(this.encoder.encode(frame));
      return true;
    } catch {
      this.close(false);
      return false;
    }
  }

  sendComment(comment: string): void {
    this.enqueueFrame(`: ${comment}\n\n`);
  }

  sendEvent(event: string, data: unknown, id?: string): void {
    const prefix = id !== undefined && id.length > 0 ? `id: ${id}\n` : "";
    this.enqueueFrame(`${prefix}event: ${event}\ndata: ${JSON.stringify(data)}\n\n`);
  }

  sendLogChunk(chunk: LogChunkView): void {
    if (!this.open) {
      return;
    }
    const seq = BigInt(chunk.seq);
    const prev = this.cursors.get(chunk.jobId);
    if (prev !== undefined && seq <= prev) {
      return;
    }
    this.cursors.set(chunk.jobId, seq);
    this.sendEvent("log", chunk, serializeCursors(this.cursors));
  }

  receiveLiveChunk(chunk: LogChunkView): void {
    if (!this.open) {
      return;
    }
    if (this.catchingUpJobs.has(chunk.jobId)) {
      let queue = this.pendingLiveByJob.get(chunk.jobId);
      if (queue === undefined) {
        queue = [];
        this.pendingLiveByJob.set(chunk.jobId, queue);
      }
      queue.push(chunk);
      this.pendingLiveCount += 1;
      if (this.pendingLiveCount > this.maxPendingEvents) {
        this.close(true);
      }
      return;
    }
    this.sendLogChunk(chunk);
  }

  startCatchUp(
    client: RunStreamClient,
    jobId: bigint,
    afterSeq: bigint | undefined,
    onDone: () => void,
  ): void {
    const key = jobId.toString();
    if (!this.open || this.catchingUpJobs.has(key)) {
      return;
    }
    this.catchingUpJobs.add(key);
    const request: StreamJobLogsRequest =
      afterSeq === undefined ? { jobId, follow: false } : { jobId, afterSeq, follow: false };
    const call = client.streamJobLogs(request);
    this.catchUpCalls.add(call);
    let settled = false;
    const settle = () => {
      if (settled) {
        return;
      }
      settled = true;
      this.catchUpCalls.delete(call);
      this.catchingUpJobs.delete(key);
      const pending = this.pendingLiveByJob.get(key);
      if (pending !== undefined) {
        this.pendingLiveByJob.delete(key);
        this.pendingLiveCount -= pending.length;
        for (const chunk of pending) {
          this.sendLogChunk(chunk);
        }
      }
      onDone();
    };
    call.on("data", (response: StreamJobLogsResponse) => {
      if (response.chunk !== undefined) {
        this.sendLogChunk(logChunkView(response.chunk));
      }
    });
    call.on("error", (caught: unknown) => {
      if (grpcCode(caught) !== GrpcStatus.CANCELLED) {
        console.error(`catch-up logs of job ${key} failed:`, caught);
        this.sendEvent("problem", { message: `logs of job ${key}: ${grpcProblem(caught)}` });
      }
      settle();
    });
    call.on("end", settle);
  }

  close(closeController: boolean): void {
    if (!this.open) {
      return;
    }
    this.open = false;
    clearInterval(this.ping);
    this.ping = undefined;
    for (const call of this.catchUpCalls) {
      call.cancel();
    }
    this.catchUpCalls.clear();
    this.catchingUpJobs.clear();
    this.pendingLiveByJob.clear();
    this.pendingLiveCount = 0;
    if (closeController && this.controller !== undefined) {
      try {
        this.controller.close();
      } catch {
        // Stream was already closed or cancelled by the consumer.
      }
    }
    this.controller = undefined;
    this.onClose(this);
  }
}

class RunBroker {
  readonly runId: bigint;
  private readonly client: RunStreamClient;
  private readonly options: ResolvedOptions;
  private readonly onEvict: () => void;
  private readonly subscribers = new Set<SseSubscriber>();
  private readonly calls = new Set<ClientReadableStream<unknown>>();
  private readonly jobs = new Map<string, TrackedJob>();
  private readonly requestedTimings = new Map<bigint, number>();
  private readonly latestTimings = new Map<string, JobTestTimings>();
  private timingsQueue: Promise<void> = Promise.resolve();
  private timingsOpen = 0;
  private latestSnapshot: RunSnapshot | null = null;
  private runEnded = false;
  private logsOpen = 0;
  private closed = false;

  constructor(
    runId: bigint,
    client: RunStreamClient,
    options: ResolvedOptions,
    onEvict: () => void,
  ) {
    this.runId = runId;
    this.client = client;
    this.options = options;
    this.onEvict = onEvict;
  }

  get activeCallCount(): number {
    return this.calls.size;
  }

  get subscriberCount(): number {
    return this.subscribers.size;
  }

  private startWatch(): void {
    const watch = this.client.watchRun({ runId: this.runId });
    this.calls.add(watch);
    let settled = false;
    const settleWatch = () => {
      if (settled) {
        return;
      }
      settled = true;
      this.calls.delete(watch);
      this.runEnded = true;
      this.endIfDone();
    };
    watch.on("data", (response: WatchRunResponse) => {
      if (this.closed || response.run === undefined) {
        return;
      }
      const snapshot: RunSnapshot = {
        run: runView(response.run),
        jobs: response.jobs.map(jobView),
      };
      this.latestSnapshot = snapshot;
      this.broadcast("run", snapshot);
      for (const job of response.jobs) {
        this.handleJobState(job.id, job.state);
        if (job.finishedAt !== undefined && job.attempt > 0) {
          this.readTimings(job.id, job.attempt);
        }
      }
    });
    watch.on("error", (caught: unknown) => {
      this.broadcastProblem("watching the run", caught);
      settleWatch();
    });
    watch.on("end", settleWatch);
  }

  addSubscriber(subscriber: SseSubscriber): void {
    if (this.closed) {
      return;
    }
    const isFirst = this.subscribers.size === 0;
    this.subscribers.add(subscriber);
    if (isFirst) {
      this.startWatch();
      return;
    }
    if (this.latestSnapshot !== null) {
      subscriber.sendEvent("run", this.latestSnapshot);
    }
    for (const [jobId, report] of this.latestTimings) {
      subscriber.sendEvent("test-timings", { jobId, report });
    }
    for (const [key, tracked] of this.jobs) {
      const afterSeq = subscriber.cursors.get(key);
      if (tracked.buffer.covers(afterSeq)) {
        for (const chunk of tracked.buffer.chunksAfter(afterSeq)) {
          subscriber.sendLogChunk(chunk);
        }
      } else {
        subscriber.startCatchUp(this.client, tracked.jobId, afterSeq, () => {
          this.endSubscriberIfDone(subscriber);
        });
      }
    }
    this.endSubscriberIfDone(subscriber);
  }

  removeSubscriber(subscriber: SseSubscriber): void {
    this.subscribers.delete(subscriber);
    if (this.subscribers.size === 0) {
      this.teardown();
    }
  }

  private sharedAfterSeqFor(jobKey: string): bigint | undefined {
    if (this.subscribers.size === 0) {
      return undefined;
    }
    let minSeq: bigint | undefined;
    for (const subscriber of this.subscribers) {
      const seq = subscriber.cursors.get(jobKey);
      if (seq === undefined) {
        return undefined;
      }
      if (minSeq === undefined || seq < minSeq) {
        minSeq = seq;
      }
    }
    return minSeq;
  }

  private handleJobState(jobId: bigint, state: JobState): void {
    if (this.closed) {
      return;
    }
    const active = isActiveJobState(state);
    const terminal = isTerminalJobState(state);
    if (!active && !terminal) {
      // Skip QUEUED / UNSPECIFIED jobs until they transition to active or terminal.
      return;
    }
    const key = jobId.toString();
    const existing = this.jobs.get(key);
    if (existing !== undefined) {
      // If a previously terminal job was rerun and is active again, resume following it.
      if (existing.settled && active) {
        this.openJobLogStream(existing, existing.buffer.latestSeq ?? undefined, true);
      }
      return;
    }
    if (this.jobs.size >= this.options.jobsFollowedMax) {
      return;
    }
    const startAfterSeq = this.sharedAfterSeqFor(key);
    const tracked: TrackedJob = {
      jobId,
      buffer: new JobLogBuffer(this.options.ringBufferMaxChunks, startAfterSeq),
      settled: false,
      following: active,
    };
    this.jobs.set(key, tracked);
    this.openJobLogStream(tracked, startAfterSeq, active);
  }

  private openJobLogStream(
    tracked: TrackedJob,
    afterSeq: bigint | undefined,
    follow: boolean,
  ): void {
    const key = tracked.jobId.toString();
    tracked.settled = false;
    tracked.following = follow;
    this.logsOpen += 1;
    const request: StreamJobLogsRequest =
      afterSeq === undefined
        ? { jobId: tracked.jobId, follow }
        : { jobId: tracked.jobId, afterSeq, follow };
    const call = this.client.streamJobLogs(request);
    this.calls.add(call);
    let settled = false;
    const settle = () => {
      if (settled) {
        return;
      }
      settled = true;
      this.calls.delete(call);
      tracked.settled = true;
      tracked.following = false;
      this.logsOpen -= 1;
      this.endIfDone();
    };
    call.on("data", (response: StreamJobLogsResponse) => {
      if (this.closed || response.chunk === undefined) {
        return;
      }
      const chunk = logChunkView(response.chunk);
      tracked.buffer.push(chunk);
      for (const subscriber of Array.from(this.subscribers)) {
        subscriber.receiveLiveChunk(chunk);
      }
    });
    call.on("error", (caught: unknown) => {
      this.broadcastProblem(`logs of job ${key}`, caught);
      settle();
    });
    call.on("end", settle);
  }

  private readTimings(jobId: bigint, attempt: number): void {
    const getTimings = this.client.getJobTestTimings;
    if (getTimings === undefined || this.requestedTimings.get(jobId) === attempt) {
      return;
    }
    this.requestedTimings.set(jobId, attempt);
    this.timingsOpen += 1;
    this.timingsQueue = this.timingsQueue.then(async () => {
      try {
        if (!this.closed && this.requestedTimings.get(jobId) === attempt) {
          const { report } = await getTimings({ jobId, attempt });
          if (
            !this.closed &&
            this.requestedTimings.get(jobId) === attempt &&
            report !== undefined
          ) {
            const key = jobId.toString();
            this.latestTimings.set(key, report);
            this.broadcast("test-timings", { jobId: key, report });
          }
        }
      } catch (caught) {
        console.error(`Reading test timings for job ${jobId} failed`, caught);
      } finally {
        this.timingsOpen -= 1;
        if (!this.closed) {
          this.endIfDone();
        }
      }
    });
  }

  private broadcast(event: string, data: unknown): void {
    for (const subscriber of Array.from(this.subscribers)) {
      subscriber.sendEvent(event, data);
    }
  }

  private broadcastProblem(what: string, caught: unknown): void {
    if (grpcCode(caught) === GrpcStatus.CANCELLED) {
      return;
    }
    console.error(`${what} failed:`, caught);
    this.broadcast("problem", { message: `${what}: ${grpcProblem(caught)}` });
  }

  private isUpstreamDone(): boolean {
    return this.runEnded && this.logsOpen === 0 && this.timingsOpen === 0;
  }

  private endSubscriberIfDone(subscriber: SseSubscriber): void {
    if (!this.isUpstreamDone() || !subscriber.isOpen || subscriber.catchUpsOpen > 0) {
      return;
    }
    subscriber.sendEvent("end", {});
    subscriber.close(true);
  }

  private endIfDone(): void {
    if (!this.isUpstreamDone()) {
      return;
    }
    for (const subscriber of Array.from(this.subscribers)) {
      this.endSubscriberIfDone(subscriber);
    }
  }

  teardown(): void {
    if (this.closed) {
      return;
    }
    this.closed = true;
    for (const call of this.calls) {
      call.cancel();
    }
    this.calls.clear();
    this.jobs.clear();
    this.requestedTimings.clear();
    this.latestTimings.clear();
    this.latestSnapshot = null;
    this.onEvict();
  }
}

export class RunBrokerRegistry {
  private readonly brokers = new Map<string, RunBroker>();
  private readonly options: ResolvedOptions;

  constructor(options?: RunBrokerOptions) {
    this.options = resolveOptions(options);
  }

  get brokerCount(): number {
    return this.brokers.size;
  }

  activeCallCount(runId: bigint): number {
    return this.brokers.get(runId.toString())?.activeCallCount ?? 0;
  }

  subscriberCount(runId: bigint): number {
    return this.brokers.get(runId.toString())?.subscriberCount ?? 0;
  }

  openEventStream(runId: bigint, request: Request, client: RunStreamClient): Response {
    const key = runId.toString();
    const resumeCursors = parseLastEventId(request.headers.get("last-event-id"));
    let broker = this.brokers.get(key);
    if (broker === undefined) {
      broker = new RunBroker(runId, client, this.options, () => {
        if (this.brokers.get(key) === broker) {
          this.brokers.delete(key);
        }
      });
      this.brokers.set(key, broker);
    }
    const activeBroker = broker;
    const subscriber = new SseSubscriber(resumeCursors, this.options.maxPendingEvents, (sub) => {
      activeBroker.removeSubscriber(sub);
    });
    const onAbort = () => subscriber.close(false);

    const stream = new ReadableStream<Uint8Array>(
      {
        start: (controller) => {
          subscriber.attachController(controller, this.options.pingMs);
          if (request.signal.aborted) {
            subscriber.close(false);
            return;
          }
          request.signal.addEventListener("abort", onAbort, { once: true });
          activeBroker.addSubscriber(subscriber);
        },
        cancel: () => {
          request.signal.removeEventListener("abort", onAbort);
          subscriber.close(false);
        },
      },
      new CountQueuingStrategy({ highWaterMark: this.options.maxPendingEvents }),
    );

    return new Response(stream, {
      headers: {
        "content-type": "text/event-stream; charset=utf-8",
        "cache-control": "no-store",
        "x-accel-buffering": "no",
      },
    });
  }
}

export const runBrokerRegistry = new RunBrokerRegistry();
