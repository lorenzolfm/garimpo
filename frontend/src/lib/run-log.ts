import {
  AnsiStreamParser,
  ansiStylesEqual,
  sanitizeAnsiStream,
  stripAnsi,
  type StyledRun,
} from "$lib/ansi";
import { streamBadge, type LogChunkView, type LogStreamBadge, type LogStreamName } from "$lib/runs";

export type LogSegment = { stream: LogStreamName; text: string };
export type LogLine = {
  readonly number: number;
  readonly stream: LogStreamName;
  readonly text: string;
  readonly terminated: boolean;
  readonly isError: boolean;
};
export type StyledLogLine = {
  readonly lineNumber: number;
  readonly stream: LogStreamName;
  readonly badge: LogStreamBadge | null;
  readonly runs: readonly StyledRun[];
  readonly plainText: string;
};
export type LogLineFragment = { readonly jobId: string; readonly line: number };
export type JobLog = { segments: LogSegment[]; bytes: number; lines?: readonly StyledLogLine[] };
export type DecodedChunk = { jobId: string; stream: LogStreamName; text: string; bytes: number };

export const SEGMENT_TEXT_MAX = 16_384;

const LINE_FRAGMENT_PATTERN = /^#?job-(.+)-L([1-9][0-9]*)$/;
const ERROR_LINE_PATTERNS = [
  /(?:^|\s)error(?:\[[A-Za-z0-9_-]+\])?:/i,
  /\bFAILED\b/,
  /\bpanicked at\b/,
  /(?:^|\s)fatal:/i,
  /\bbuilder for ['"][^'"\r\n]+['"] failed\b/,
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
  readonly #pendingEscapes = new Map<string, string>();

  decode(chunk: LogChunkView): DecodedChunk {
    const bytes = decodeBase64(chunk.data);
    const key = `${chunk.jobId}:${chunk.stream}`;
    let decoder = this.#decoders.get(key);
    if (decoder === undefined) {
      decoder = new TextDecoder("utf-8");
      this.#decoders.set(key, decoder);
    }
    const raw = decoder.decode(bytes, { stream: true });
    const sanitized = sanitizeAnsiStream(raw, this.#pendingEscapes.get(key) ?? "");
    if (sanitized.pending.length > 0) {
      this.#pendingEscapes.set(key, sanitized.pending);
    } else {
      this.#pendingEscapes.delete(key);
    }
    return { jobId: chunk.jobId, stream: chunk.stream, text: sanitized.text, bytes: bytes.length };
  }

  clear() {
    this.#decoders.clear();
    this.#pendingEscapes.clear();
  }
}

type MutableLogLine = {
  lineNumber: number;
  stream: LogStreamName;
  badge: LogStreamBadge | null;
  runs: StyledRun[];
  plainText: string;
};

function stripTrailingCarriageReturnFromLine(line: MutableLogLine): void {
  if (!line.plainText.endsWith("\r")) {
    return;
  }
  line.plainText = line.plainText.slice(0, -1);
  const last = line.runs.at(-1);
  if (last === undefined || !last.text.endsWith("\r")) {
    return;
  }
  if (last.text.length === 1) {
    line.runs.pop();
  } else {
    line.runs[line.runs.length - 1] = { text: last.text.slice(0, -1), style: last.style };
  }
}

function appendRunToLine(line: MutableLogLine, run: StyledRun): void {
  if (run.text.length === 0) {
    return;
  }
  const last = line.runs.at(-1);
  if (last !== undefined && ansiStylesEqual(last.style, run.style)) {
    line.runs[line.runs.length - 1] = { text: last.text + run.text, style: last.style };
  } else {
    line.runs.push(run);
  }
  line.plainText += run.text;
}

export class LogLineBuilder {
  readonly #lines: MutableLogLine[] = [];
  readonly #parsers = new Map<LogStreamName, AnsiStreamParser>();
  #openLine = false;
  #lastStream: LogStreamName | null = null;

  get lines(): readonly StyledLogLine[] {
    return this.#lines;
  }

  append(stream: LogStreamName, text: string): void {
    if (text.length === 0) {
      return;
    }
    let parser = this.#parsers.get(stream);
    if (parser === undefined) {
      parser = new AnsiStreamParser();
      this.#parsers.set(stream, parser);
    }
    const runs = parser.feed(text);
    for (const run of runs) {
      const parts = run.text.split("\n");
      for (let index = 0; index < parts.length; index += 1) {
        const isClosedByNewline = index < parts.length - 1;
        let part = parts[index];
        if (isClosedByNewline && part.endsWith("\r")) {
          part = part.slice(0, -1);
        }
        if (isClosedByNewline) {
          const line = this.#ensureOpenLine(stream);
          if (part.length > 0) {
            appendRunToLine(line, { text: part, style: run.style });
          } else {
            stripTrailingCarriageReturnFromLine(line);
          }
          this.#openLine = false;
        } else if (part.length > 0) {
          const line = this.#ensureOpenLine(stream);
          appendRunToLine(line, { text: part, style: run.style });
          this.#openLine = true;
        }
      }
    }
  }

  #ensureOpenLine(stream: LogStreamName): MutableLogLine {
    const current = this.#lines.at(-1);
    if (this.#openLine && current !== undefined && current.stream === stream) {
      return current;
    }
    const badge = this.#lastStream === stream ? null : streamBadge(stream);
    const created: MutableLogLine = {
      lineNumber: this.#lines.length + 1,
      stream,
      badge,
      runs: [],
      plainText: "",
    };
    this.#lines.push(created);
    this.#lastStream = stream;
    this.#openLine = true;
    return created;
  }
}

export function buildLogLines(segments: readonly LogSegment[]): readonly StyledLogLine[] {
  const builder = new LogLineBuilder();
  for (const segment of segments) {
    builder.append(segment.stream, segment.text);
  }
  return builder.lines;
}

export function parsePageAnsiRuns(lines: readonly LogLine[]): readonly (readonly StyledRun[])[] {
  const parsers = new Map<LogStreamName, AnsiStreamParser>();
  return lines.map((line) => {
    if (line.text.length === 0) {
      return [];
    }
    let parser = parsers.get(line.stream);
    if (parser === undefined) {
      parser = new AnsiStreamParser();
      parsers.set(line.stream, parser);
    }
    return parser.feed(line.text);
  });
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
  return stripAnsi(log.segments.map((segment) => segment.text).join(""));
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
  const plain = stripAnsi(text);
  return plain.length > 0 && ERROR_LINE_PATTERNS.some((pattern) => pattern.test(plain));
}

function stripTrailingCarriageReturn(text: string): string {
  return text.endsWith("\r") ? text.slice(0, -1) : text;
}

export function appendLogLines(
  lines: LogLine[],
  stream: LogStreamName,
  text: string,
  lineOffset = 0,
): void {
  if (text === "") {
    return;
  }
  let cursor = 0;
  while (cursor < text.length) {
    const newlineIndex = text.indexOf("\n", cursor);
    const hasNewline = newlineIndex !== -1;
    const rawPart = hasNewline ? text.slice(cursor, newlineIndex) : text.slice(cursor);
    const last = lines.at(-1);
    const continues = last !== undefined && !last.terminated && last.stream === stream;
    const index = continues ? lines.length - 1 : lines.length;
    const combined = continues ? last.text + rawPart : rawPart;
    const lineText = hasNewline ? stripTrailingCarriageReturn(combined) : combined;
    lines[index] = {
      number: lineOffset + index + 1,
      stream,
      text: lineText,
      terminated: hasNewline,
      isError: isErrorLogLine(stream, lineText),
    };

    if (!hasNewline) {
      break;
    }
    cursor = newlineIndex + 1;
  }
}

export function indexLogLines(segments: readonly LogSegment[], lineOffset = 0): LogLine[] {
  const lines: LogLine[] = [];
  for (const segment of segments) {
    appendLogLines(lines, segment.stream, segment.text, lineOffset);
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

export function formatLineFragment(jobId: string, line: number): string {
  if (jobId.trim().length === 0) {
    throw new Error("Invariant violation: jobId must be non-empty");
  }
  if (!Number.isSafeInteger(line) || line < 1) {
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
