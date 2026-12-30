import { stripAnsi } from "$lib/ansi";
import { assertInvariant } from "$lib/invariant";
import { MAX_HIGHLIGHT_MATCHES, searchLogLines } from "$lib/log-search";
import {
  appendSegment,
  indexLogLines,
  parsePageAnsiRuns,
  scanLogGroups,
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

export class LogPages {
  readonly #segments: readonly LogSegment[];
  readonly #starts: Position[] = [{ segment: 0, offset: 0 }];
  readonly #startStyles: StreamStyles[] = [new Map()];
  readonly #startGroupIds: (readonly string[])[] = [[]];
  readonly #committedGroups = new Map<string, MutableLogGroup>();
  readonly #committedStack: LogGroupStack = { open: [], overflow: 0 };
  readonly #committedEnds = new Set<number>();
  readonly #committedErrors: number[] = [];
  readonly #tailEnds = new Set<number>();
  #tailGroups = new Map<string, MutableLogGroup>();

  #cursor: Position = { segment: 0, offset: 0 };
  #lineCount = 0;
  #committedErrorCount = 0;
  #partial: LogSegment["stream"] | null = null;
  #tail: LogLine[] = [];
  #query = "";
  #counts: number[] = [];

  constructor(segments: readonly LogSegment[]) {
    this.#segments = segments;
  }

  update(): LogPagesSummary {
    for (let segment = this.#cursor.segment; segment < this.#segments.length; segment++) {
      const { stream, text } = this.#segments[segment];
      let offset = segment === this.#cursor.segment ? this.#cursor.offset : 0;
      while (offset < text.length) {
        if (this.#partial !== stream) {
          if (this.#lineCount === this.#starts.length * LOG_PAGE_LINES) {
            const completed = this.#starts.length - 1;
            this.#starts.push({ segment, offset });
            const lines = this.#readPage(completed);
            this.#startStyles.push(
              parsePageAnsiRuns(lines, this.#startStyles[completed]).endStyles,
            );
            scanLogGroups(lines, this.#committedGroups, this.#committedStack, this.#committedEnds);
            this.#startGroupIds.push(this.#committedStack.open.map((group) => group.id));
            for (const line of lines) {
              if (line.isError) {
                this.#committedErrorCount += 1;
                if (this.#committedErrors.length < LOG_ERROR_LINES_MAX) {
                  const prev = this.#committedErrors.at(-1) ?? 0;
                  assertInvariant(
                    line.number > prev,
                    `committed error line ${line.number} must exceed previous ${prev}`,
                  );
                  this.#committedErrors.push(line.number);
                }
              }
            }
          }
          this.#lineCount++;
        }
        const end = text.indexOf("\n", offset);
        this.#partial = end === -1 ? stream : null;
        offset = end === -1 ? text.length : end + 1;
      }
      this.#cursor = { segment, offset };
    }
    const lastPage = this.#starts.length - 1;
    this.#tail = this.#readPage(lastPage);
    this.#tailGroups = new Map<string, MutableLogGroup>();
    this.#tailEnds.clear();
    const open = this.#committedStack.open.map((group) => ({ ...group }));
    for (const group of open) {
      this.#tailGroups.set(group.id, group);
    }
    const tailStack = { open, overflow: this.#committedStack.overflow };
    scanLogGroups(this.#tail, this.#tailGroups, tailStack, this.#tailEnds);
    const errorLines = [...this.#committedErrors];
    let errorCount = this.#committedErrorCount;
    for (const line of this.#tail) {
      if (line.isError) {
        errorCount += 1;
        if (errorLines.length < LOG_ERROR_LINES_MAX) {
          const prev = errorLines.at(-1) ?? 0;
          assertInvariant(
            line.number > prev,
            `tail error line ${line.number} must exceed previous ${prev}`,
          );
          errorLines.push(line.number);
        }
      }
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
    return {
      lastPage,
      lineCount: this.#lineCount,
      firstError,
      errorLines,
      errorCount,
    };
  }

  read(page: number): readonly LogLine[] {
    return page === this.#starts.length - 1 ? this.#tail : this.#readPage(page);
  }

  startStyles(page: number): StreamStyles {
    const styles = this.#startStyles[page];
    if (styles === undefined) {
      throw new Error("Invariant violation: missing log page styles");
    }
    return styles;
  }

  group(id: string): LogGroup | undefined {
    return this.#tailGroups.get(id) ?? this.#committedGroups.get(id);
  }

  *groups(): Iterable<LogGroup> {
    for (const [id, group] of this.#committedGroups) {
      yield this.#tailGroups.get(id) ?? group;
    }
    for (const [id, group] of this.#tailGroups) {
      if (!this.#committedGroups.has(id)) {
        yield group;
      }
    }
  }

  isGroupEnd(line: number): boolean {
    return this.#tailEnds.has(line) || this.#committedEnds.has(line);
  }

  searchableLines(lines: readonly LogLine[]) {
    return lines.map((line) => {
      if (this.isGroupEnd(line.number)) {
        return { plainText: "" };
      }
      const header = this.group(`group-${line.number}`);
      return { plainText: header?.title ?? stripAnsi(line.text) };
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

  #readPage(page: number) {
    const start = this.#starts[page];
    if (start === undefined) {
      throw new Error("Invariant violation: missing log page");
    }
    const end = this.#starts[page + 1] ?? this.#cursor;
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
    const lines = indexLogLines(parts, page * LOG_PAGE_LINES);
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
