import type { LogSegment } from "$lib/run-log";
import type { LogStreamName } from "$lib/runs";

export type HighlightPart = {
  text: string;
  matchIndex: number | null;
};

export type HighlightedSegment = {
  stream: LogStreamName;
  parts: HighlightPart[];
};

export type LogSearchResult = {
  segments: HighlightedSegment[];
  totalMatches: number;
  highlightedMatches: number;
  capped: boolean;
};

export const MAX_HIGHLIGHT_MATCHES = 1_000;
const LOG_FILENAME_JOB_MAX = 120;

function assertInvariant(condition: boolean, message: string): void {
  if (!condition) {
    throw new Error(`Invariant violation: ${message}`);
  }
}

type LowerIndexMap = {
  lower: string;
  startOffsets: number[];
  endOffsets: number[];
};

function buildLowerIndexMap(text: string): LowerIndexMap {
  let lower = "";
  const startOffsets: number[] = [];
  const endOffsets: number[] = [];
  let index = 0;
  while (index < text.length) {
    const codePoint = text.codePointAt(index);
    const charLen = codePoint !== undefined && codePoint > 0xffff ? 2 : 1;
    const origEnd = index + charLen;
    const lowered = text.slice(index, origEnd).toLowerCase();
    lower += lowered;
    for (let k = 0; k < lowered.length; k += 1) {
      startOffsets.push(index);
      endOffsets.push(origEnd);
    }
    index = origEnd;
  }
  assertInvariant(startOffsets.length === lower.length, "lower start offset map length mismatch");
  assertInvariant(endOffsets.length === lower.length, "lower end offset map length mismatch");
  return { lower, startOffsets, endOffsets };
}

export function searchLogSegments(
  segments: readonly LogSegment[],
  rawQuery: string,
  maxHighlights: number = MAX_HIGHLIGHT_MATCHES,
): LogSearchResult {
  assertInvariant(
    Number.isInteger(maxHighlights) && maxHighlights >= 0,
    `maxHighlights must be a non-negative integer, got ${maxHighlights}`,
  );
  const query = rawQuery.toLowerCase();
  if (query.length === 0) {
    return {
      segments: segments.map((segment) => ({
        stream: segment.stream,
        parts: [{ text: segment.text, matchIndex: null }],
      })),
      totalMatches: 0,
      highlightedMatches: 0,
      capped: false,
    };
  }

  const queryLen = query.length;
  let totalMatches = 0;
  let highlightedMatches = 0;
  let capped = false;
  const out: HighlightedSegment[] = [];

  for (const segment of segments) {
    const directLower = segment.text.toLowerCase();
    const mapped =
      directLower.length === segment.text.length ? null : buildLowerIndexMap(segment.text);
    const lower = mapped === null ? directLower : mapped.lower;
    const parts: HighlightPart[] = [];
    let origCursor = 0;
    let lowerIndex = lower.indexOf(query, 0);

    while (lowerIndex !== -1) {
      const lowerEnd = lowerIndex + queryLen;
      const origStart = mapped === null ? lowerIndex : mapped.startOffsets[lowerIndex];
      const origEnd = mapped === null ? lowerEnd : mapped.endOffsets[lowerEnd - 1];
      if (origStart >= origCursor) {
        if (highlightedMatches < maxHighlights) {
          if (origStart > origCursor) {
            parts.push({ text: segment.text.slice(origCursor, origStart), matchIndex: null });
          }
          parts.push({
            text: segment.text.slice(origStart, origEnd),
            matchIndex: highlightedMatches,
          });
          highlightedMatches += 1;
          origCursor = origEnd;
        } else {
          capped = true;
        }
        totalMatches += 1;
      }
      lowerIndex = lower.indexOf(query, lowerEnd);
    }

    if (origCursor < segment.text.length || parts.length === 0) {
      parts.push({ text: segment.text.slice(origCursor), matchIndex: null });
    }

    let reconstructedLen = 0;
    for (const part of parts) {
      reconstructedLen += part.text.length;
    }
    assertInvariant(
      reconstructedLen === segment.text.length,
      "searchLogSegments altered segment length",
    );

    out.push({ stream: segment.stream, parts });
  }

  assertInvariant(out.length === segments.length, "searchLogSegments altered segment count");
  assertInvariant(
    highlightedMatches <= maxHighlights && highlightedMatches <= totalMatches,
    "searchLogSegments match count invariant violated",
  );
  assertInvariant(
    capped === totalMatches > highlightedMatches,
    "searchLogSegments capped flag mismatch",
  );

  return { segments: out, totalMatches, highlightedMatches, capped };
}

export function logDownloadFilename(runId: string, jobName: string): string {
  const safeRunId = runId.trim().replace(/[^a-zA-Z0-9_-]+/g, "");
  assertInvariant(safeRunId.length > 0, "runId must contain at least one safe filename character");
  const safeJob = jobName
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9._-]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, LOG_FILENAME_JOB_MAX)
    .replace(/-+$/g, "");
  return `run-${safeRunId}-${safeJob.length > 0 ? safeJob : "job"}.log`;
}
