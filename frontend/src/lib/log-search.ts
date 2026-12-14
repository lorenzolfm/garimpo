import type { LogStreamName } from "$lib/runs";

export type LogSegment = {
  stream: LogStreamName;
  text: string;
};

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

export function searchLogSegments(
  segments: LogSegment[],
  rawQuery: string,
  maxHighlights: number = MAX_HIGHLIGHT_MATCHES,
): LogSearchResult {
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
    const lower = segment.text.toLowerCase();
    const parts: HighlightPart[] = [];
    let cursor = 0;
    let index = lower.indexOf(query, cursor);

    while (index !== -1) {
      if (highlightedMatches < maxHighlights) {
        if (index > cursor) {
          parts.push({ text: segment.text.slice(cursor, index), matchIndex: null });
        }
        parts.push({
          text: segment.text.slice(index, index + queryLen),
          matchIndex: highlightedMatches,
        });
        highlightedMatches += 1;
        cursor = index + queryLen;
      } else {
        capped = true;
      }
      totalMatches += 1;
      index = lower.indexOf(query, index + queryLen);
    }

    if (cursor < segment.text.length || parts.length === 0) {
      parts.push({ text: segment.text.slice(cursor), matchIndex: null });
    }

    out.push({ stream: segment.stream, parts });
  }

  return { segments: out, totalMatches, highlightedMatches, capped };
}

export function logDownloadFilename(runId: string, jobName: string): string {
  const safeJob = jobName
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9._-]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return `run-${runId}-${safeJob.length > 0 ? safeJob : "job"}.log`;
}
