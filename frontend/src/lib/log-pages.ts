import { stripAnsi } from "$lib/ansi";
import { assertInvariant } from "$lib/invariant";
import { MAX_HIGHLIGHT_MATCHES, searchLogLines } from "$lib/log-search";
import {
  appendLogLines,
  appendSegment,
  indexLogLines,
  parsePageAnsiRuns,
  scanLogGroupLine,
  type LogGroup,
  type LogGroupStack,
  type LogLine,
  type LogSegment,
  type MutableLogGroup,
  type StreamStyles,
} from "$lib/run-log";

export const LOG_PAGE_LINES = 1_000;
export const LOG_ERROR_LINES_MAX = 1_000;

export type LogPagesSummary = {
  readonly lastPage: number;
  readonly lineCount: number;
  readonly firstError: number | null;
  readonly errorLines: readonly number[];
  readonly errorCount: number;
  readonly tailRevision: number;
};

export function resolveActiveErrorIndex(
  errorLines: readonly number[],
  targetLine: number | null,
): number | null {
  assertInvariant(
    errorLines.length <= LOG_ERROR_LINES_MAX,
    `errorLines length ${errorLines.length} exceeds ${LOG_ERROR_LINES_MAX}`,
  );
  if (targetLine === null || errorLines.length === 0) {
    return null;
  }
  assertInvariant(
    Number.isSafeInteger(targetLine) && targetLine >= 1,
    `targetLine must be a positive integer, got ${targetLine}`,
  );
  let low = 0;
  let high = errorLines.length - 1;
  while (low <= high) {
    const mid = low + Math.floor((high - low) / 2);
    const line = errorLines[mid];
    if (line === targetLine) {
      return mid;
    }
    if (line < targetLine) {
      low = mid + 1;
    } else {
      high = mid - 1;
    }
  }
  return null;
}

export function stepErrorIndex(
  activeIndex: number | null,
  navigableCount: number,
  direction: 1 | -1,
): number | null {
  assertInvariant(
    Number.isInteger(navigableCount) && navigableCount >= 0,
    `navigableCount must be a non-negative integer, got ${navigableCount}`,
  );
  assertInvariant(
    navigableCount <= LOG_ERROR_LINES_MAX,
    `navigableCount ${navigableCount} exceeds ${LOG_ERROR_LINES_MAX}`,
  );
  if (navigableCount === 0) {
    return null;
  }
  if (activeIndex !== null) {
    assertInvariant(
      Number.isInteger(activeIndex) && activeIndex >= 0 && activeIndex < navigableCount,
      `activeIndex ${activeIndex} out of bounds for ${navigableCount}`,
    );
  }
  let next: number;
  if (activeIndex === null) {
    next = direction === 1 ? 0 : navigableCount - 1;
  } else {
    next = (activeIndex + direction + navigableCount) % navigableCount;
  }
  assertInvariant(next >= 0 && next < navigableCount, `next error index ${next} out of bounds`);
  return next;
}

export function formatErrorStepperLabel(
  activeIndex: number | null,
  errorCount: number,
  navigableCount: number,
): string {
  assertInvariant(
    Number.isInteger(errorCount) && errorCount >= 0,
    `errorCount must be a non-negative integer, got ${errorCount}`,
  );
  assertInvariant(
    Number.isInteger(navigableCount) && navigableCount >= 0 && navigableCount <= errorCount,
    `navigableCount ${navigableCount} must be in [0, ${errorCount}]`,
  );
  if (activeIndex !== null) {
    assertInvariant(
      Number.isInteger(activeIndex) && activeIndex >= 0 && activeIndex < navigableCount,
      `activeIndex ${activeIndex} out of bounds for ${navigableCount}`,
    );
  }
  const noun = errorCount === 1 ? "error" : "errors";
  const base =
    activeIndex === null ? `${errorCount} ${noun}` : `${activeIndex + 1} of ${errorCount} ${noun}`;
  return errorCount > navigableCount ? `${base} (first ${navigableCount})` : base;
}

export function pageForLine(line: number): number {
  if (!Number.isSafeInteger(line) || line < 1) {
    throw new Error("Invariant violation: expected a positive line number");
  }
  return Math.floor((line - 1) / LOG_PAGE_LINES);
}

type Position = { segment: number; offset: number };

function appendError(lines: number[], line: number): void {
  if (lines.length === LOG_ERROR_LINES_MAX) return;
  assertInvariant(line > (lines.at(-1) ?? 0), "error lines must increase");
  lines.push(line);
}

export class LogPages {
  readonly #segments: readonly LogSegment[];
  readonly #starts: Position[] = [{ segment: 0, offset: 0 }];
  readonly #startStyles: StreamStyles[] = [new Map()];
  readonly #startGroupIds: (readonly string[])[] = [[]];
  readonly #finalGroups = new Map<string, MutableLogGroup>();
  readonly #stack: LogGroupStack = { open: [], overflow: 0 };
  readonly #finalEnds = new Set<number>();
  readonly #finalErrors: number[] = [];
  readonly #groupSnapshots = new Map<string, MutableLogGroup>();
  readonly #partialEnds = new Set<number>();

  #cursor: Position = { segment: 0, offset: 0 };
  #lineCount = 0;
  #finalErrorCount = 0;
  #tail: LogLine[] = [];
  #tailPlain: string[] = [];
  #tailSnapshot: readonly LogLine[] | null = null;
  #summary: LogPagesSummary = {
    lastPage: 0,
    lineCount: 0,
    firstError: null,
    errorLines: [],
    errorCount: 0,
    tailRevision: 0,
  };
  #query = "";
  #counts: number[] = [];

  constructor(segments: readonly LogSegment[]) {
    this.#segments = segments;
  }

  update(): LogPagesSummary {
    let partial = this.#partialLine()?.stream;
    let end: Position | undefined;
    for (let segment = this.#cursor.segment; segment < this.#segments.length; segment++) {
      const { stream, text } = this.#segments[segment];
      let offset = segment === this.#cursor.segment ? this.#cursor.offset : 0;
      if (offset === text.length) continue;
      while (offset < text.length) {
        if (partial !== stream) {
          if (this.#lineCount === this.#starts.length * LOG_PAGE_LINES) {
            this.#commitTailPage({ segment, offset });
          }
          this.#lineCount++;
        }
        const newline = text.indexOf("\n", offset);
        partial = newline === -1 ? stream : undefined;
        offset = newline === -1 ? text.length : newline + 1;
      }
      end = { segment, offset };
    }
    if (end === undefined) {
      return this.#summary;
    }
    this.#appendThrough(end, "tail");
    this.#tailSnapshot = null;
    const unfinished = this.#partialLine();
    this.#snapshotGroups(unfinished);

    const errorLines = this.#finalErrors.slice();
    let errorCount = this.#finalErrorCount;
    if (unfinished?.isError) {
      errorCount++;
      appendError(errorLines, unfinished.number);
    }
    const firstError = errorLines[0] ?? null;
    assertInvariant(
      errorLines.length <= LOG_ERROR_LINES_MAX,
      `errorLines length ${errorLines.length} exceeds ${LOG_ERROR_LINES_MAX}`,
    );
    assertInvariant(
      errorCount >= errorLines.length,
      `errorCount ${errorCount} smaller than navigable errorLines ${errorLines.length}`,
    );
    assertInvariant(
      (errorCount === 0) === (firstError === null),
      "firstError presence must agree with errorCount",
    );
    this.#summary = {
      lastPage: this.#starts.length - 1,
      lineCount: this.#lineCount,
      firstError,
      errorLines,
      errorCount,
      tailRevision: this.#summary.tailRevision + 1,
    };
    return this.#summary;
  }

  #partialLine(): LogLine | undefined {
    const last = this.#tail.at(-1);
    return last?.terminated === false ? last : undefined;
  }

  #appendThrough(end: Position, mode: "tail" | "commit"): void {
    const lineOffset = (this.#starts.length - 1) * LOG_PAGE_LINES;
    const first = this.#partialLine() ? this.#tail.length - 1 : this.#tail.length;
    for (const { stream, text, receivedAt } of this.#segmentsBetween(this.#cursor, end)) {
      appendLogLines(this.#tail, stream, text, lineOffset, receivedAt, this.#tailPlain);
    }
    this.#cursor = end;
    assertInvariant(this.#tail.length <= LOG_PAGE_LINES, "tail exceeds page size");
    assertInvariant(lineOffset + this.#tail.length === this.#lineCount, "tail line count mismatch");
    const finalized =
      mode === "tail" && this.#partialLine() ? this.#tail.length - 1 : this.#tail.length;
    for (let index = first; index < finalized; index++) {
      const line = this.#tail[index];
      scanLogGroupLine(
        line,
        this.#finalGroups,
        this.#stack,
        this.#finalEnds,
        this.#tailPlain[index],
      );
      if (line.isError) {
        this.#finalErrorCount++;
        appendError(this.#finalErrors, line.number);
      }
    }
  }

  #snapshotGroups(partial: LogLine | undefined): void {
    this.#groupSnapshots.clear();
    this.#partialEnds.clear();
    const open = this.#stack.open.map((group) => ({ ...group }));
    for (const group of open) {
      this.#groupSnapshots.set(group.id, group);
    }
    if (partial !== undefined) {
      scanLogGroupLine(
        partial,
        this.#groupSnapshots,
        { open, overflow: this.#stack.overflow },
        this.#partialEnds,
        this.#tailPlain.at(-1),
      );
    }
  }

  #commitTailPage(next: Position): void {
    this.#appendThrough(next, "commit");
    const completed = this.#starts.length - 1;
    assertInvariant(this.#tail.length === LOG_PAGE_LINES, "cannot commit an incomplete page");
    this.#startStyles.push(parsePageAnsiRuns(this.#tail, this.#startStyles[completed]).endStyles);
    this.#startGroupIds.push(this.#stack.open.map((group) => group.id));
    this.#starts.push(next);
    this.#tail = [];
    this.#tailPlain = [];
  }

  read(page: number): readonly LogLine[] {
    if (page === this.#starts.length - 1) {
      return (this.#tailSnapshot ??= this.#tail.slice());
    }
    return this.#readPage(page);
  }

  hasGroupSpanningToTail(page: number): boolean {
    assertInvariant(this.#starts[page] !== undefined, "missing log page");
    if (page === this.#starts.length - 1) return true;
    const outermost = this.#stack.open[0];
    return outermost !== undefined && outermost.startLine <= (page + 1) * LOG_PAGE_LINES;
  }

  startStyles(page: number): StreamStyles {
    const styles = this.#startStyles[page];
    if (styles === undefined) {
      throw new Error("Invariant violation: missing log page styles");
    }
    return styles;
  }

  group(id: string): LogGroup | undefined {
    return this.#groupSnapshots.get(id) ?? this.#finalGroups.get(id);
  }

  *groups(): Iterable<LogGroup> {
    for (const [id, group] of this.#finalGroups) {
      yield this.#groupSnapshots.get(id) ?? group;
    }
    for (const [id, group] of this.#groupSnapshots) {
      if (!this.#finalGroups.has(id)) yield group;
    }
  }

  isGroupEnd(line: number): boolean {
    return this.#partialEnds.has(line) || this.#finalEnds.has(line);
  }

  searchableLines(lines: readonly LogLine[]) {
    const useTailPlain = lines === this.#tailSnapshot;
    return lines.map((line, index) => {
      if (this.isGroupEnd(line.number)) {
        return { plainText: "" };
      }
      const header = this.group(`group-${line.number}`);
      return {
        plainText: header?.title ?? (useTailPlain ? this.#tailPlain[index] : stripAnsi(line.text)),
      };
    });
  }

  startGroups(page: number): LogGroup[] {
    const ids = this.#startGroupIds[page];
    if (ids === undefined) {
      throw new Error("Invariant violation: missing log page groups");
    }
    const result: LogGroup[] = [];
    for (const id of ids) {
      const group = this.group(id);
      if (group === undefined) {
        throw new Error("Invariant violation: missing continuation group");
      }
      if (group.endLine > page * LOG_PAGE_LINES) {
        result.push(group);
      }
    }
    return result;
  }

  enclosingGroupsForLine(lineNumber: number): LogGroup[] {
    const result: LogGroup[] = [];
    const page = pageForLine(lineNumber);
    const first = page * LOG_PAGE_LINES + 1;
    for (const group of this.startGroups(page)) {
      if (lineNumber <= group.endLine) {
        result.push(group);
      }
    }
    for (let number = first; number < lineNumber; number++) {
      const group = this.group(`group-${number}`);
      if (group === undefined) {
        continue;
      }
      if (lineNumber <= group.endLine) {
        result.push(group);
      }
    }
    return result;
  }

  #segmentsBetween(start: Position, end: Position): LogSegment[] {
    const parts: LogSegment[] = [];
    let partial: LogSegment | undefined;
    for (let i = start.segment; i <= end.segment && i < this.#segments.length; i++) {
      const { stream, text, receivedAt } = this.#segments[i];
      const from = i === start.segment ? start.offset : 0;
      const to = i === end.segment ? end.offset : text.length;
      let piece = text.slice(from, to);
      if (!piece) continue;
      if (partial?.stream === stream) {
        const newline = piece.indexOf("\n");
        if (newline === -1) {
          partial.text += piece;
          continue;
        }
        partial.text += piece.slice(0, newline + 1);
        piece = piece.slice(newline + 1);
      }
      appendSegment(parts, stream, piece, Infinity, receivedAt);
      partial = !piece || piece.endsWith("\n") ? undefined : parts.at(-1);
    }
    return parts;
  }

  #readPage(page: number) {
    const start = this.#starts[page];
    if (start === undefined) {
      throw new Error("Invariant violation: missing log page");
    }
    const end = this.#starts[page + 1] ?? this.#cursor;
    const lines = indexLogLines(this.#segmentsBetween(start, end), page * LOG_PAGE_LINES);
    const expected = Math.min(LOG_PAGE_LINES, this.#lineCount - page * LOG_PAGE_LINES);
    if (lines.length !== expected) {
      throw new Error("Invariant violation: log page length disagrees with line index");
    }
    return lines;
  }

  search(query: string) {
    if (query !== this.#query) {
      this.#counts = [];
      this.#query = query;
    }
    const matchPages: number[] = [];
    const offsets: number[] = [];
    let totalMatches = 0;
    for (let page = 0; page < this.#starts.length; page++) {
      const count =
        this.#counts[page] ??
        searchLogLines(this.searchableLines(this.read(page)), query, 0).totalMatches;
      if (page + 1 < this.#starts.length) {
        this.#counts[page] = count;
      }
      offsets.push(totalMatches);
      totalMatches += count;
      while (matchPages.length < Math.min(totalMatches, MAX_HIGHLIGHT_MATCHES)) {
        matchPages.push(page);
      }
    }
    return { totalMatches, matchPages, offsets, capped: totalMatches > matchPages.length };
  }
}
