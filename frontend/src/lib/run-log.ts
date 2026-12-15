import { streamBadge, type LogChunkView, type LogStreamBadge, type LogStreamName } from "$lib/runs";

export type LogSegment = { stream: LogStreamName; text: string };
export type JobLog = { segments: LogSegment[]; bytes: number };
export type DecodedChunk = { jobId: string; stream: LogStreamName; text: string; bytes: number };

export const SEGMENT_TEXT_MAX = 16_384;

const ANSI = /\x1b\[[0-9;?]*[ -/]*[@-~]/g;

type Base64Decoder = (data: string) => Uint8Array;

const nativeFromBase64 = (Uint8Array as unknown as { fromBase64?: Base64Decoder }).fromBase64;

function decodeBase64Fallback(data: string): Uint8Array {
  const binary = atob(data);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }
  return bytes;
}

export const decodeBase64: Base64Decoder =
  nativeFromBase64 === undefined ? decodeBase64Fallback : (data) => nativeFromBase64(data);

export class LogChunkDecoder {
  readonly #decoders = new Map<string, TextDecoder>();

  decode(chunk: LogChunkView): DecodedChunk {
    const bytes = decodeBase64(chunk.data);
    const key = `${chunk.jobId}:${chunk.stream}`;
    let decoder = this.#decoders.get(key);
    if (decoder === undefined) {
      decoder = new TextDecoder("utf-8");
      this.#decoders.set(key, decoder);
    }
    const text = decoder.decode(bytes, { stream: true }).replace(ANSI, "");
    return { jobId: chunk.jobId, stream: chunk.stream, text, bytes: bytes.length };
  }

  clear() {
    this.#decoders.clear();
  }
}

export function appendSegment(
  segments: LogSegment[],
  stream: LogStreamName,
  text: string,
  max: number = SEGMENT_TEXT_MAX,
) {
  if (text === "") {
    return;
  }
  const last = segments.at(-1);
  if (last !== undefined && last.stream === stream && last.text.length < max) {
    last.text += text;
  } else {
    segments.push({ stream, text });
  }
}

export function hasJobLogOutput(log: JobLog | undefined): boolean {
  if (log === undefined) {
    return false;
  }
  if (!Number.isInteger(log.bytes) || log.bytes < 0) {
    throw new Error(
      `Invariant violation: log.bytes must be a non-negative integer, got ${log.bytes}`,
    );
  }
  return log.segments.some((segment) => segment.text.length > 0);
}

export function joinJobLogText(log: JobLog | undefined): string {
  if (log === undefined) {
    return "";
  }
  if (!Number.isInteger(log.bytes) || log.bytes < 0) {
    throw new Error(
      `Invariant violation: log.bytes must be a non-negative integer, got ${log.bytes}`,
    );
  }
  if (log.segments.length === 0) {
    return "";
  }
  return log.segments.map((segment) => segment.text).join("");
}

export function segmentStreamBadge(
  segments: readonly LogSegment[],
  index: number,
): LogStreamBadge | null {
  if (!Number.isInteger(index) || index < 0 || index >= segments.length) {
    throw new Error(
      `Invariant violation: segment index ${index} out of bounds for length ${segments.length}`,
    );
  }
  const current = segments[index];
  const badge = streamBadge(current.stream);
  if (badge === null) {
    return null;
  }
  if (index > 0 && segments[index - 1].stream === current.stream) {
    return null;
  }
  return badge;
}

export function groupByJob(chunks: DecodedChunk[]): Map<string, JobLog> {
  const grouped = new Map<string, JobLog>();
  for (const chunk of chunks) {
    let log = grouped.get(chunk.jobId);
    if (log === undefined) {
      log = { segments: [], bytes: 0 };
      grouped.set(chunk.jobId, log);
    }
    appendSegment(log.segments, chunk.stream, chunk.text, Infinity);
    log.bytes += chunk.bytes;
  }
  return grouped;
}
