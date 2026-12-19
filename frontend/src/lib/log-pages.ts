import { MAX_HIGHLIGHT_MATCHES, searchLogSegments } from "$lib/log-search";
import {
  appendSegment,
  findFirstErrorLine,
  indexLogLines,
  parsePageAnsiRuns,
  type LogLine,
  type LogSegment,
  type StreamStyles,
} from "$lib/run-log";

export const LOG_PAGE_LINES = 1_000;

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
  #cursor: Position = { segment: 0, offset: 0 };
  #lineCount = 0;
  #partial: LogSegment["stream"] | null = null;
  #firstError: number | null = null;
  #tail: LogLine[] = [];
  #query = "";
  #counts: number[] = [];

  constructor(segments: readonly LogSegment[]) {
    this.#segments = segments;
  }

  update() {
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
            this.#firstError ??= findFirstErrorLine(lines)?.number ?? null;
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
    return {
      lastPage,
      lineCount: this.#lineCount,
      firstError: this.#firstError ?? findFirstErrorLine(this.#tail)?.number ?? null,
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

  #readPage(page: number) {
    const start = this.#starts[page];
    if (start === undefined) {
      throw new Error("Invariant violation: missing log page");
    }
    const end = this.#starts[page + 1] ?? this.#cursor;
    const parts: LogSegment[] = [];
    for (let i = start.segment; i <= end.segment && i < this.#segments.length; i++) {
      const { stream, text } = this.#segments[i];
      const from = i === start.segment ? start.offset : 0;
      const to = i === end.segment ? end.offset : text.length;
      appendSegment(parts, stream, text.slice(from, to), Infinity);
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
      const count = this.#counts[page] ?? searchLogSegments(this.read(page), query, 0).totalMatches;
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
