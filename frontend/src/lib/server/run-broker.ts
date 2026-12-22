import type {
  GetJobTestTimingsRequest,
  GetJobTestTimingsResponse,
  JobTestTimings,
  ListRunAnnotationsRequest,
  ListRunAnnotationsResponse,
  StreamJobLogsRequest,
  StreamJobLogsResponse,
  WatchRunRequest,
  WatchRunResponse,
} from "$lib/proto/garimpo/v1/control";
import { JobState } from "$lib/proto/garimpo/v1/types";
import {
  isTerminalRun,
  type LogChunkView,
  type RunAnnotationView,
  type RunSnapshot,
} from "$lib/runs";
import {
  grpcCode,
  grpcProblem,
  logChunkView,
  parseId,
  runAnnotationView,
  runJobViews,
  runView,
} from "$lib/server/ci";
import { MAX_CURSOR_ENTRIES, serializeStreamCursor as serializeCursors } from "$lib/stream-cursor";
import { invariant } from "$lib/server/grpc";
import { status as GrpcStatus, type ClientReadableStream } from "@grpc/grpc-js";

export { serializeCursors };

const SUBSCRIBERS_MAX = 1_024;
const EVENT_HEADERS = {
  "content-type": "text/event-stream; charset=utf-8",
  "cache-control": "no-store",
  "x-accel-buffering": "no",
};
const DEFAULT_PING_MS = 15_000;
const DEFAULT_JOBS_FOLLOWED_MAX = 64;
const DEFAULT_RING_BUFFER_MAX_CHUNKS = 512;
const RING_BASE64_BYTES_MAX = 256 * 1024;
const DEFAULT_MAX_PENDING_EVENTS = 256;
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
  JobState.SKIPPED,
]);

export interface RunStreamClient {
  watchRun(request: WatchRunRequest): ClientReadableStream<WatchRunResponse>;
  streamJobLogs(request: StreamJobLogsRequest): ClientReadableStream<StreamJobLogsResponse>;
  getJobTestTimings?: (request: GetJobTestTimingsRequest) => Promise<GetJobTestTimingsResponse>;
  listRunAnnotations?: (request: ListRunAnnotationsRequest) => Promise<ListRunAnnotationsResponse>;
}

const SSE_ENCODER = new TextEncoder();

function encodeSseEvent(event: string, data: unknown, id?: string): Uint8Array {
  const prefix = id !== undefined ? `id: ${id}\n` : "";
  return SSE_ENCODER.encode(`${prefix}event: ${event}\ndata: ${JSON.stringify(data)}\n\n`);
}

export interface RunBrokerOptions {
  pingMs?: number;
  jobsFollowedMax?: number;
  ringBufferMaxChunks?: number;
  maxPendingEvents?: number;
}

type ResolvedOptions = Required<RunBrokerOptions>;

function resolveOptions(options?: RunBrokerOptions): ResolvedOptions {
  const resolved = {
    pingMs: options?.pingMs ?? DEFAULT_PING_MS,
    jobsFollowedMax: options?.jobsFollowedMax ?? DEFAULT_JOBS_FOLLOWED_MAX,
    ringBufferMaxChunks: options?.ringBufferMaxChunks ?? DEFAULT_RING_BUFFER_MAX_CHUNKS,
    maxPendingEvents: options?.maxPendingEvents ?? DEFAULT_MAX_PENDING_EVENTS,
  };
  for (const [name, value] of Object.entries(resolved)) {
    if (!Number.isSafeInteger(value) || value < 0) {
      throw new RangeError(`Invalid run broker option: ${name}`);
    }
  }
  if (resolved.maxPendingEvents === 0 || resolved.jobsFollowedMax > MAX_CURSOR_ENTRIES) {
    throw new RangeError("Invalid run broker queue or cursor capacity");
  }
  return resolved;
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
  const parts = trimmed.split(",", MAX_CURSOR_ENTRIES + 1);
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

class JobLogBuffer {
  private readonly chunks: LogChunkView[] = [];
  private bytes = 0;
  /**
   * Highest sequence number known to be missing from the front of `chunks`,
   * either because it was evicted from the ring buffer or because the upstream
   * stream was opened with `afterSeq = evictedMaxSeq`.
   * When null, `chunks` contains every chunk from the start of the job.
   */
  private evictedMaxSeq: bigint | null;
  private receivedSeq: bigint | null = null;
  private readonly maxChunks: number;

  constructor(maxChunks: number, startAfterSeq: bigint | undefined) {
    this.maxChunks = maxChunks;
    this.evictedMaxSeq = startAfterSeq ?? null;
  }

  get latestSeq(): bigint | null {
    return this.receivedSeq ?? this.evictedMaxSeq;
  }

  get awaitingFirstChunk(): boolean {
    return this.receivedSeq === null;
  }

  push(chunk: LogChunkView): void {
    const seq = BigInt(chunk.seq);
    if (this.latestSeq !== null && seq <= this.latestSeq) {
      return;
    }
    this.receivedSeq = seq;
    this.bytes += chunk.data.length;
    this.chunks.push(chunk);
    while (this.chunks.length > this.maxChunks || this.bytes > RING_BASE64_BYTES_MAX) {
      const evicted = this.chunks.shift();
      invariant(evicted !== undefined, "only a nonempty buffer can exceed its limits");
      this.bytes -= evicted.data.length;
      this.evictedMaxSeq = BigInt(evicted.seq);
    }
  }

  covers(afterSeq: bigint | undefined): boolean {
    if (this.evictedMaxSeq === null) {
      return true;
    }
    return afterSeq !== undefined && afterSeq >= this.evictedMaxSeq;
  }

  nextAfter(afterSeq: bigint | undefined): LogChunkView | undefined {
    if (afterSeq === undefined) {
      return this.chunks[0];
    }
    if (this.latestSeq === null || afterSeq >= this.latestSeq) {
      return undefined;
    }
    // Postgres enforces contiguous job sequences starting at zero.
    const chunk = this.chunks[this.chunks.length - Number(this.latestSeq - afterSeq)];
    invariant(chunk !== undefined, "a covered cursor must have its successor in the buffer");
    invariant(BigInt(chunk.seq) === afterSeq + 1n, "log replay must advance contiguously");
    return chunk;
  }
}

interface TrackedJob {
  jobId: bigint;
  buffer: JobLogBuffer;
  attempt: number;
  follow: boolean;
  stream: ClientReadableStream<StreamJobLogsResponse> | undefined;
}

class SseSubscriber {
  readonly cursors: Map<string, bigint>;
  readonly resume: boolean;
  private readonly encoder = new TextEncoder();
  private readonly catchUps = new Map<
    string,
    { call: ClientReadableStream<StreamJobLogsResponse>; pending: LogChunkView[] }
  >();
  private readonly timingReplay = new Map<string, JobTestTimings>();
  private readonly replay = new Map<string, JobLogBuffer>();
  private readonly maxPendingEvents: number;
  private readonly onClose: (subscriber: SseSubscriber) => void;
  private controller: ReadableStreamDefaultController<Uint8Array> | undefined;
  private ping: ReturnType<typeof setInterval> | undefined;
  private pendingLiveCount = 0;

  constructor(
    resumeCursors: Map<string, bigint> | null,
    maxPendingEvents: number,
    onClose: (subscriber: SseSubscriber) => void,
  ) {
    this.resume = resumeCursors !== null;
    this.cursors = resumeCursors ?? new Map();
    this.maxPendingEvents = maxPendingEvents;
    this.onClose = onClose;
  }

  get isOpen(): boolean {
    return this.controller !== undefined;
  }

  get replayPending(): boolean {
    return this.catchUps.size > 0 || this.replay.size > 0 || this.timingReplay.size > 0;
  }

  replayFrom(key: string, buffer: JobLogBuffer): void {
    if (buffer.nextAfter(this.cursors.get(key)) !== undefined) {
      this.replay.set(key, buffer);
    }
  }

  replayTiming(key: string, report: JobTestTimings): void {
    this.timingReplay.set(key, report);
  }

  sendTiming(jobId: string, report: JobTestTimings): void {
    this.timingReplay.delete(jobId);
    this.sendEvent("test-timings", { jobId, report });
  }

  pull(): void {
    for (const [key, report] of this.timingReplay) {
      this.sendTiming(key, report);
      return;
    }
    for (const [key, buffer] of this.replay) {
      const cursor = this.cursors.get(key);
      if (!buffer.covers(cursor)) {
        this.close(true);
        return;
      }
      const chunk = buffer.nextAfter(cursor);
      if (chunk !== undefined) {
        this.sendLogChunk(chunk);
        return;
      }
      this.replay.delete(key);
    }
  }

  attachController(controller: ReadableStreamDefaultController<Uint8Array>, pingMs: number): void {
    this.controller = controller;
    if (!this.resume) {
      this.sendEvent("reset", {}, "");
    }
    if (pingMs > 0) {
      this.ping = setInterval(() => {
        this.sendComment("ping");
      }, pingMs);
      this.ping.unref?.();
    }
  }

  private enqueueBytes(bytes: Uint8Array): boolean {
    if (this.controller === undefined) {
      return false;
    }
    if (this.controller.desiredSize !== null && this.controller.desiredSize <= 0) {
      this.close(true);
      return false;
    }
    try {
      this.controller.enqueue(bytes);
      return true;
    } catch {
      this.close(false);
      return false;
    }
  }

  private enqueueFrame(frame: string): boolean {
    return this.enqueueBytes(this.encoder.encode(frame));
  }

  sendComment(comment: string): void {
    this.enqueueFrame(`: ${comment}\n\n`);
  }

  sendEncodedEvent(bytes: Uint8Array): void {
    this.enqueueBytes(bytes);
  }

  sendEvent(event: string, data: unknown, id?: string): void {
    this.enqueueBytes(encodeSseEvent(event, data, id));
  }

  sendLogChunk(chunk: LogChunkView): void {
    if (!this.isOpen) {
      return;
    }
    const seq = BigInt(chunk.seq);
    const prev = this.cursors.get(chunk.jobId);
    if (prev !== undefined && seq <= prev) {
      return;
    }
    if (prev === undefined && this.cursors.size === MAX_CURSOR_ENTRIES) {
      const oldest = this.cursors.keys().next();
      invariant(!oldest.done, "a full cursor map has an oldest entry");
      this.cursors.delete(oldest.value);
    }
    this.cursors.set(chunk.jobId, seq);
    this.sendEvent("log", chunk, serializeCursors(this.cursors));
  }

  receiveLiveChunk(chunk: LogChunkView): void {
    if (!this.isOpen) {
      return;
    }
    if (this.replay.has(chunk.jobId)) {
      return;
    }
    const catchUp = this.catchUps.get(chunk.jobId);
    if (catchUp !== undefined) {
      catchUp.pending.push(chunk);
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
    if (!this.isOpen || this.catchUps.has(key)) {
      return;
    }
    const request: StreamJobLogsRequest =
      afterSeq === undefined ? { jobId, follow: false } : { jobId, afterSeq, follow: false };
    const call = client.streamJobLogs(request);
    const pending: LogChunkView[] = [];
    this.catchUps.set(key, { call, pending });
    call.on("end", () => {
      if (!this.catchUps.delete(key) || !this.isOpen) {
        return;
      }
      invariant(this.pendingLiveCount >= pending.length, "pending count must cover this job");
      this.pendingLiveCount -= pending.length;
      for (const chunk of pending) {
        this.sendLogChunk(chunk);
      }
      onDone();
    });
    call.on("data", (response: StreamJobLogsResponse) => {
      if (response.chunk !== undefined) {
        this.sendLogChunk(logChunkView(response.chunk));
      }
    });
    call.on("error", (caught: unknown) => {
      if (!this.catchUps.delete(key) || !this.isOpen) {
        return;
      }
      if (grpcCode(caught) !== GrpcStatus.CANCELLED) {
        console.error(`catch-up logs of job ${key} failed:`, caught);
        this.sendEvent("problem", {
          message: `Could not stream logs for job ${key}: ${grpcProblem(caught)}`,
        });
      }
      this.close(true);
    });
  }

  close(closeController: boolean): void {
    const controller = this.controller;
    if (!controller) {
      return;
    }
    this.controller = undefined;
    clearInterval(this.ping);
    this.ping = undefined;
    for (const { call } of this.catchUps.values()) {
      call.cancel();
    }
    this.catchUps.clear();
    this.replay.clear();
    this.timingReplay.clear();
    this.pendingLiveCount = 0;
    if (closeController) {
      try {
        controller.close();
      } catch {
        // Stream was already closed or cancelled by the consumer.
      }
    }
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
  private latestAnnotationsVersion = 0n;
  private requestedAnnotationsVersion = 0n;
  private latestAnnotations: RunAnnotationView[] | null = null;
  private annotationsInFlight = false;
  private annotationsPending = false;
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
    watch.on("end", () => {
      if (!this.calls.delete(watch) || this.closed) {
        return;
      }
      if (!this.latestSnapshot || !isTerminalRun(this.latestSnapshot.run.state)) {
        this.disconnect();
        return;
      }
      this.endIfDone();
    });
    watch.on("data", (response: WatchRunResponse) => {
      if (this.closed || response.run === undefined) {
        return;
      }
      let snapshot: RunSnapshot;
      try {
        snapshot = {
          run: runView(response.run),
          jobs: runJobViews(response),
        };
      } catch (caught: unknown) {
        this.broadcastProblem("Live run updates interrupted", caught);
        this.disconnect();
        return;
      }
      this.latestSnapshot = snapshot;
      this.broadcast("run", snapshot);
      const annotationsVersion = response.run.annotationsVersion ?? 0n;
      if (annotationsVersion > this.requestedAnnotationsVersion) {
        this.requestedAnnotationsVersion = annotationsVersion;
        this.syncAnnotations();
      }
      for (const job of response.jobs) {
        if (this.closed) {
          return;
        }
        this.handleJobState(job.id, job.state, job.attempt);
        if (job.finishedAt !== undefined && job.attempt > 0) {
          this.readTimings(job.id, job.attempt);
        }
      }
    });
    watch.on("error", (caught: unknown) => {
      if (this.calls.delete(watch) && !this.closed) {
        this.broadcastProblem("Live run updates interrupted", caught);
        if (grpcCode(caught) === GrpcStatus.NOT_FOUND) {
          this.broadcast("end", {});
        }
        this.disconnect();
      }
    });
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
    if (this.latestAnnotations !== null) {
      subscriber.sendEvent("annotations", { annotations: this.latestAnnotations });
    }
    for (const [jobId, report] of this.latestTimings) {
      subscriber.replayTiming(jobId, report);
    }
    for (const [key, tracked] of this.jobs) {
      const afterSeq = subscriber.cursors.get(key);
      if (tracked.buffer.covers(afterSeq)) {
        subscriber.replayFrom(key, tracked.buffer);
      } else if (tracked.buffer.awaitingFirstChunk) {
        // Until gRPC sends a chunk, the initial cursor is only a client claim.
        // A lower cursor must be followed even if that claim is ahead of the log.
        if (tracked.stream) {
          const previous = tracked.stream;
          tracked.stream = undefined;
          this.calls.delete(previous);
          previous.cancel();
        }
        tracked.buffer = new JobLogBuffer(this.options.ringBufferMaxChunks, afterSeq);
        this.openJobLogStream(tracked);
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

  private handleJobState(jobId: bigint, state: JobState, attempt: number): void {
    const active = isActiveJobState(state);
    const terminal = isTerminalJobState(state);
    if (!active && !terminal) {
      // Skip QUEUED / UNSPECIFIED jobs until they transition to active or terminal.
      return;
    }
    const key = jobId.toString();
    const existing = this.jobs.get(key);
    if (existing !== undefined) {
      const needsStream = active || existing.follow || attempt !== existing.attempt;
      existing.attempt = attempt;
      existing.follow = active;
      if (!existing.stream && needsStream) {
        this.openJobLogStream(existing);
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
      attempt,
      follow: active,
      stream: undefined,
    };
    this.jobs.set(key, tracked);
    this.openJobLogStream(tracked);
  }

  private openJobLogStream(tracked: TrackedJob): void {
    const key = tracked.jobId.toString();
    invariant(!tracked.stream, "a job can have only one shared log stream");
    const { attempt, follow } = tracked;
    const afterSeq = tracked.buffer.latestSeq ?? undefined;
    const request: StreamJobLogsRequest =
      afterSeq === undefined
        ? { jobId: tracked.jobId, follow }
        : { jobId: tracked.jobId, afterSeq, follow };
    const call = this.client.streamJobLogs(request);
    tracked.stream = call;
    this.calls.add(call);
    call.on("end", () => {
      if (!this.calls.delete(call) || this.closed) {
        return;
      }
      tracked.stream = undefined;
      if (tracked.attempt !== attempt) {
        this.openJobLogStream(tracked);
      }
      this.endIfDone();
    });
    call.on("data", (response: StreamJobLogsResponse) => {
      if (this.closed || tracked.stream !== call || response.chunk === undefined) {
        return;
      }
      const chunk = logChunkView(response.chunk);
      tracked.buffer.push(chunk);
      for (const subscriber of this.subscribers) {
        subscriber.receiveLiveChunk(chunk);
      }
    });
    call.on("error", (caught: unknown) => {
      if (this.calls.delete(call) && !this.closed) {
        this.broadcastProblem(`Could not stream logs for job ${key}`, caught);
        this.disconnect();
      }
    });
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
            for (const subscriber of this.subscribers) {
              subscriber.sendTiming(key, report);
            }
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

  private syncAnnotations(): void {
    const listAnnotations = this.client.listRunAnnotations;
    if (listAnnotations === undefined || this.closed) {
      return;
    }
    if (this.annotationsInFlight) {
      this.annotationsPending = true;
      return;
    }
    this.annotationsInFlight = true;
    void this.fetchAnnotationsLoop(listAnnotations);
  }

  private async fetchAnnotationsLoop(
    listAnnotations: (request: ListRunAnnotationsRequest) => Promise<ListRunAnnotationsResponse>,
  ): Promise<void> {
    try {
      while (!this.closed) {
        this.annotationsPending = false;
        const response = await listAnnotations({ runId: this.runId });
        if (this.closed) {
          return;
        }
        const version = response.annotationsVersion ?? 0n;
        if (version >= this.latestAnnotationsVersion) {
          const annotations = (response.annotations ?? []).map(runAnnotationView);
          this.latestAnnotationsVersion = version;
          if (version > this.requestedAnnotationsVersion) {
            this.requestedAnnotationsVersion = version;
          }
          this.latestAnnotations = annotations;
          this.broadcast("annotations", { annotations });
        }
        if (
          !this.annotationsPending ||
          this.latestAnnotationsVersion >= this.requestedAnnotationsVersion
        ) {
          break;
        }
      }
    } catch (caught) {
      console.error(`Listing annotations for run ${this.runId} failed`, caught);
    } finally {
      this.annotationsPending = false;
      this.annotationsInFlight = false;
      if (!this.closed) {
        this.endIfDone();
      }
    }
  }

  private broadcast(event: string, data: unknown): void {
    if (this.subscribers.size === 0) {
      return;
    }
    const encoded = encodeSseEvent(event, data);
    for (const subscriber of this.subscribers) {
      subscriber.sendEncodedEvent(encoded);
    }
  }

  private broadcastProblem(what: string, caught: unknown): void {
    if (grpcCode(caught) === GrpcStatus.CANCELLED) {
      return;
    }
    console.error(`${what} failed:`, caught);
    this.broadcast("problem", { message: `${what}: ${grpcProblem(caught)}` });
  }

  private disconnect(): void {
    for (const subscriber of this.subscribers) {
      subscriber.close(true);
    }
  }

  private isUpstreamDone(): boolean {
    return this.calls.size === 0 && this.timingsOpen === 0 && !this.annotationsInFlight;
  }

  endSubscriberIfDone(subscriber: SseSubscriber): void {
    if (!this.isUpstreamDone() || !subscriber.isOpen || subscriber.replayPending) {
      return;
    }
    subscriber.sendEvent("end", {});
    subscriber.close(true);
  }

  private endIfDone(): void {
    if (!this.isUpstreamDone()) {
      return;
    }
    for (const subscriber of this.subscribers) {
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
  private subscribers = 0;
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
    if (this.subscribers >= SUBSCRIBERS_MAX) {
      return new Response(": busy\n\n", { headers: EVENT_HEADERS });
    }
    const key = runId.toString();
    const headerLastEventId = request.headers.get("last-event-id");
    const resumeCursors = parseLastEventId(
      headerLastEventId?.trim() || new URL(request.url).searchParams.get("lastEventId"),
    );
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
    this.subscribers += 1;
    const subscriber = new SseSubscriber(resumeCursors, this.options.maxPendingEvents, (sub) => {
      invariant(this.subscribers > 0, "closing a subscriber requires a registry slot");
      this.subscribers -= 1;
      request.signal.removeEventListener("abort", onAbort);
      activeBroker.removeSubscriber(sub);
    });
    const onAbort = () => subscriber.close(true);

    const stream = new ReadableStream<Uint8Array>(
      {
        start: (controller) => {
          subscriber.attachController(controller, this.options.pingMs);
          if (request.signal.aborted) {
            subscriber.close(true);
            return;
          }
          request.signal.addEventListener("abort", onAbort, { once: true });
          try {
            activeBroker.addSubscriber(subscriber);
          } catch (caught) {
            subscriber.close(true);
            throw caught;
          }
        },
        pull: () => {
          subscriber.pull();
          activeBroker.endSubscriberIfDone(subscriber);
        },
        cancel: () => subscriber.close(false),
      },
      new CountQueuingStrategy({ highWaterMark: this.options.maxPendingEvents }),
    );

    return new Response(stream, { headers: EVENT_HEADERS });
  }
}

export const runBrokerRegistry = new RunBrokerRegistry();
