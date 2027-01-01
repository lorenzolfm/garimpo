import { formatTimestamp } from "$lib/format";
import { assertInvariant } from "$lib/invariant";
import {
  AnsiStreamParser,
  sanitizeAnsiStream,
  stripAnsi,
  type AnsiStyle,
  type StyledRun,
} from "$lib/ansi";
import { streamBadge, type LogChunkView, type LogStreamBadge, type LogStreamName } from "$lib/runs";

export type LogSegment = { receivedAt?: string; stream: LogStreamName; text: string };
export type LogLine = {
  readonly receivedAt?: string;
  readonly number: number;
  readonly stream: LogStreamName;
  readonly text: string;
  readonly terminated: boolean;
  readonly isError: boolean;
};
export type LogGroupSyntax = "github" | "buildkite";
export type LogGroupMarker =
  | {
      readonly kind: "start";
      readonly syntax: LogGroupSyntax;
      readonly title: string;
      readonly defaultExpanded: boolean;
    }
  | {
      readonly kind: "end";
      readonly syntax: "github";
    };
export type LogGroup = Readonly<MutableLogGroup>;
export type MutableLogGroup = {
  readonly id: string;
  readonly title: string;
  readonly syntax: LogGroupSyntax;
  readonly startLine: number;
  endLine: number;
  readonly defaultExpanded: boolean;
  hasError: boolean;
  lineCount: number;
  closed: boolean;
  readonly parentId: string | null;
};
export type StreamStyles = ReadonlyMap<LogStreamName, AnsiStyle>;
export type LogLineFragment = { readonly jobId: string; readonly line: number };
export type JobLog = { segments: LogSegment[]; bytes: number };
export type DecodedChunk = LogSegment & { jobId: string; bytes: number };

export const SEGMENT_TEXT_MAX = 16_384;

const LINE_FRAGMENT_PATTERN = /^#?job-(.+)-L([1-9][0-9]*)$/;
const TRAILING_CARRIAGE_RETURN_PATTERN = /\r((?:\x1b\[[0-9;:]*m)*)$/;
const GITHUB_GROUP_START_PATTERN = /^::group::(.*)$/;
const GITHUB_GROUP_END_PATTERN = /^::endgroup::\s*$/;
const BUILDKITE_GROUP_START_PATTERN = /^(---|\+\+\+) (.+)$/;
const UNIFIED_DIFF_HEADER_PATTERN = /^(?:a\/|b\/|\/dev\/null(?:\s|$))/;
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
    return {
      ...(chunk.receivedAt && { receivedAt: chunk.receivedAt }),
      jobId: chunk.jobId,
      stream: chunk.stream,
      text: sanitized.text,
      bytes: bytes.length,
    };
  }

  clear() {
    this.#decoders.clear();
    this.#pendingEscapes.clear();
  }
}

export function parsePageAnsiRuns(
  lines: readonly LogLine[],
  startStyles: StreamStyles = new Map(),
): { runs: readonly (readonly StyledRun[])[]; endStyles: StreamStyles } {
  const parsers = new Map<LogStreamName, AnsiStreamParser>();
  for (const [stream, style] of startStyles) {
    parsers.set(stream, new AnsiStreamParser(style));
  }
  const runs = lines.map((line) => {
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
  const endStyles = new Map<LogStreamName, AnsiStyle>();
  for (const [stream, parser] of parsers) {
    endStyles.set(stream, parser.style);
  }
  return { runs, endStyles };
}

export function appendSegment(
  segments: LogSegment[],
  stream: LogStreamName,
  text: string,
  max: number = SEGMENT_TEXT_MAX,
  receivedAt?: string,
) {
  if (text === "") {
    return;
  }
  const last = segments.at(-1);
  if (
    last !== undefined &&
    last.stream === stream &&
    last.receivedAt === receivedAt &&
    last.text.length < max
  ) {
    last.text += text;
  } else {
    segments.push(receivedAt ? { stream, text, receivedAt } : { stream, text });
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

export type LogTimeContext = { readonly startedAt: string | null; readonly zone: string };

export function joinJobLogText(
  log: JobLog | undefined,
  times: LogTimeContext | null = null,
): string {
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
  const text =
    times === null
      ? log.segments.map((segment) => segment.text).join("")
      : joinTimedSegments(log.segments, times);
  return stripAnsi(text);
}

function joinTimedSegments(segments: readonly LogSegment[], times: LogTimeContext): string {
  const parts: string[] = [];
  let partial: LogStreamName | null = null;
  for (const { stream, text, receivedAt } of segments) {
    if (text === "") {
      continue;
    }
    const terminated = text.endsWith("\n");
    if (receivedAt === undefined) {
      parts.push(text);
    } else {
      const prefix = `${logTimeLabel(receivedAt, times.startedAt, times.zone)} `;
      if (partial !== stream) {
        parts.push(partial === null ? prefix : `\n${prefix}`);
      }
      const body = terminated ? text.slice(0, -1) : text;
      parts.push(body.replaceAll("\n", `\n${prefix}`), terminated ? "\n" : "");
    }
    partial = terminated ? null : stream;
  }
  return parts.join("");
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
    appendSegment(log.segments, chunk.stream, chunk.text, Infinity, chunk.receivedAt);
    log.bytes += chunk.bytes;
  }
  return grouped;
}

export function isErrorPlainText(stream: LogStreamName, plain: string): boolean {
  if (stream === "system" || plain.length === 0) {
    return false;
  }
  return ERROR_LINE_PATTERNS.some((pattern) => pattern.test(plain));
}

export function isErrorLogLine(stream: LogStreamName, text: string): boolean {
  if (stream === "system" || text.length === 0) {
    return false;
  }
  return isErrorPlainText(stream, stripAnsi(text));
}

function stripTrailingCarriageReturn(text: string): string {
  return text.replace(TRAILING_CARRIAGE_RETURN_PATTERN, "$1");
}

export function appendLogLines(
  lines: LogLine[],
  stream: LogStreamName,
  text: string,
  lineOffset = 0,
  receivedAt?: string,
  plainLines?: string[],
): void {
  assertInvariant(
    plainLines === undefined || plainLines.length === lines.length,
    "misaligned log text",
  );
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
    let isError = false;
    if (plainLines !== undefined) {
      const plain = lineText.length === 0 ? "" : stripAnsi(lineText);
      plainLines[index] = plain;
      isError = isErrorPlainText(stream, plain);
    } else {
      isError = isErrorLogLine(stream, lineText);
    }
    const at = continues ? last.receivedAt : receivedAt;
    lines[index] = {
      ...(at && { receivedAt: at }),
      number: lineOffset + index + 1,
      stream,
      text: lineText,
      terminated: hasNewline,
      isError,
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
    appendLogLines(lines, segment.stream, segment.text, lineOffset, segment.receivedAt);
  }
  return lines;
}

function elapsedSuffix(receivedAt: string, startedAt: string | null, digits: 1 | 3): string {
  if (startedAt === null) {
    return "";
  }
  const elapsed = Date.parse(receivedAt) - Date.parse(startedAt);
  return elapsed >= 0 ? ` +${(elapsed / 1000).toFixed(digits)}s` : "";
}

export function logTimeLabel(receivedAt: string, startedAt: string | null, zone: string): string {
  return formatTimestamp(receivedAt, zone, "log") + elapsedSuffix(receivedAt, startedAt, 3);
}

export function compactLogTimeLabel(
  receivedAt: string,
  startedAt: string | null,
  zone: string,
): string {
  return formatTimestamp(receivedAt, zone, "clock") + elapsedSuffix(receivedAt, startedAt, 1);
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

export function parseLogGroupMarkerPlain(
  stream: LogStreamName,
  plain: string,
): LogGroupMarker | null {
  if (stream === "system" || plain.length === 0) {
    return null;
  }
  const githubStart = GITHUB_GROUP_START_PATTERN.exec(plain);
  if (githubStart !== null) {
    const title = githubStart[1].trim();
    if (title.length === 0) {
      return null;
    }
    return { kind: "start", syntax: "github", title, defaultExpanded: false };
  }
  if (GITHUB_GROUP_END_PATTERN.test(plain)) {
    return { kind: "end", syntax: "github" };
  }
  const buildkiteStart = BUILDKITE_GROUP_START_PATTERN.exec(plain);
  if (buildkiteStart !== null) {
    const rawTitle = buildkiteStart[2];
    if (UNIFIED_DIFF_HEADER_PATTERN.test(rawTitle)) {
      return null;
    }
    const title = rawTitle.trim();
    if (title.length === 0) {
      return null;
    }
    return {
      kind: "start",
      syntax: "buildkite",
      title,
      defaultExpanded: buildkiteStart[1] === "+++",
    };
  }
  return null;
}

export function parseLogGroupMarker(stream: LogStreamName, text: string): LogGroupMarker | null {
  if (stream === "system" || text.length === 0) {
    return null;
  }
  return parseLogGroupMarkerPlain(stream, stripAnsi(text));
}

export const LOG_GROUP_DEPTH_MAX = 32;

export type LogGroupStack = {
  open: MutableLogGroup[];
  overflow: number;
};

export function scanLogGroupLine(
  line: LogLine,
  groups: Map<string, MutableLogGroup>,
  stack: LogGroupStack,
  ends: Set<number>,
  plain?: string,
): void {
  const { open } = stack;
  assertInvariant(open.length <= LOG_GROUP_DEPTH_MAX, "group depth exceeds limit");
  assertInvariant(stack.overflow >= 0, "negative group overflow");
  const marker =
    plain !== undefined
      ? parseLogGroupMarkerPlain(line.stream, plain)
      : parseLogGroupMarker(line.stream, line.text);
  if (marker?.kind === "start" && marker.syntax === "buildkite") {
    const previous = open.findIndex((group) => group.syntax === "buildkite");
    if (previous !== -1) {
      for (const group of open.splice(previous)) {
        group.closed = true;
      }
      stack.overflow = 0;
    }
  }

  if (marker?.kind === "end") {
    const top = open.at(-1);
    if (stack.overflow > 0) {
      stack.overflow--;
    } else if (top?.syntax === "github") {
      for (const group of open) {
        group.endLine = line.number;
      }
      top.closed = true;
      open.pop();
      ends.add(line.number);
      return;
    }
  }

  for (const group of open) {
    group.lineCount++;
    group.endLine = line.number;
    group.hasError ||= line.isError;
  }
  if (marker?.kind !== "start") {
    return;
  }
  if (open.length === LOG_GROUP_DEPTH_MAX) {
    if (marker.syntax === "github") {
      stack.overflow++;
    }
    return;
  }
  const group: MutableLogGroup = {
    id: `group-${line.number}`,
    title: marker.title,
    syntax: marker.syntax,
    startLine: line.number,
    endLine: line.number,
    defaultExpanded: marker.defaultExpanded,
    hasError: line.isError,
    lineCount: 0,
    closed: false,
    parentId: open.at(-1)?.id ?? null,
  };
  groups.set(group.id, group);
  open.push(group);
}

export function scanLogGroups(
  lines: readonly LogLine[],
  groups: Map<string, MutableLogGroup>,
  stack: LogGroupStack,
  ends: Set<number>,
  plainLines?: readonly string[],
): void {
  assertInvariant(
    plainLines === undefined || plainLines.length === lines.length,
    "misaligned log text",
  );
  for (let index = 0; index < lines.length; index += 1) {
    scanLogGroupLine(lines[index], groups, stack, ends, plainLines?.[index]);
  }
}
