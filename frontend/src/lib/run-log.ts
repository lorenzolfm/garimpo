import { streamBadge, type LogChunkView, type LogStreamBadge, type LogStreamName } from "$lib/runs";

export type LogSegment = { stream: LogStreamName; text: string };
export type LogLine = {
  readonly number: number;
  readonly stream: LogStreamName;
  text: string;
  terminated: boolean;
  isError: boolean;
};
export type LogLineFragment = { readonly jobId: string; readonly line: number };
export type JobLog = { segments: LogSegment[]; lines?: LogLine[]; bytes: number };
export type DecodedChunk = { jobId: string; stream: LogStreamName; text: string; bytes: number };

export const SEGMENT_TEXT_MAX = 16_384;

const ANSI = /\x1b\[[0-9;?]*[ -/]*[@-~]/g;
const LINE_FRAGMENT_PATTERN = /^#?job-(.+)-L([1-9][0-9]*)$/;
const ERROR_LINE_PATTERNS = [
  /(?:^|\s)error(?:\[[A-Za-z0-9_-]+\])?:/i,
  /\bFAILED\b/,
  /\bpanicked at\b/,
  /(?:^|\s)fatal:/i,
  /\bbuilder for ['"].+['"] failed\b/,
];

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

export function isErrorLogLine(stream: LogStreamName, text: string): boolean {
  if (stream === "system" || text.length === 0) {
    return false;
  }
  return ERROR_LINE_PATTERNS.some((pattern) => pattern.test(text));
}

function stripTrailingCarriageReturn(text: string): string {
  return text.endsWith("\r") ? text.slice(0, -1) : text;
}

export function appendLogLines(lines: LogLine[], stream: LogStreamName, text: string): void {
  if (text === "") {
    return;
  }
  let cursor = 0;
  while (cursor < text.length) {
    const newlineIndex = text.indexOf("\n", cursor);
    const hasNewline = newlineIndex !== -1;
    const rawPart = hasNewline ? text.slice(cursor, newlineIndex) : text.slice(cursor);
    const last = lines.at(-1);

    if (last !== undefined && !last.terminated && last.stream === stream) {
      const combined = last.text + rawPart;
      last.text = hasNewline ? stripTrailingCarriageReturn(combined) : combined;
      last.terminated = hasNewline;
      last.isError = isErrorLogLine(last.stream, last.text);
    } else {
      const lineText = hasNewline ? stripTrailingCarriageReturn(rawPart) : rawPart;
      lines.push({
        number: lines.length + 1,
        stream,
        text: lineText,
        terminated: hasNewline,
        isError: isErrorLogLine(stream, lineText),
      });
    }

    if (!hasNewline) {
      break;
    }
    cursor = newlineIndex + 1;
  }
}

export function indexLogLines(segments: readonly LogSegment[]): LogLine[] {
  const lines: LogLine[] = [];
  for (const segment of segments) {
    appendLogLines(lines, segment.stream, segment.text);
  }
  return lines;
}

export function findFirstErrorLine(lines: readonly LogLine[]): LogLine | null {
  for (const line of lines) {
    if (line.isError) {
      return line;
    }
  }
  return null;
}

export function lineStreamBadge(lines: readonly LogLine[], index: number): LogStreamBadge | null {
  if (!Number.isInteger(index) || index < 0 || index >= lines.length) {
    throw new Error(
      `Invariant violation: line index ${index} out of bounds for length ${lines.length}`,
    );
  }
  const current = lines[index];
  const badge = streamBadge(current.stream);
  if (badge === null) {
    return null;
  }
  if (index > 0 && lines[index - 1].stream === current.stream) {
    return null;
  }
  return badge;
}

export function formatLineFragment(jobId: string, line: number): string {
  if (jobId.trim().length === 0) {
    throw new Error("Invariant violation: jobId must be non-empty");
  }
  if (!Number.isInteger(line) || line < 1) {
    throw new Error(`Invariant violation: line must be a positive integer, got ${line}`);
  }
  return `#job-${jobId}-L${line}`;
}

export function parseLineFragment(hash: string): LogLineFragment | null {
  const trimmed = hash.trim();
  if (trimmed.length === 0) {
    return null;
  }
  const match = LINE_FRAGMENT_PATTERN.exec(trimmed);
  if (match === null) {
    return null;
  }
  const jobId = match[1];
  const line = Number(match[2]);
  if (jobId.trim().length === 0 || !Number.isSafeInteger(line) || line < 1) {
    return null;
  }
  return { jobId, line };
}
