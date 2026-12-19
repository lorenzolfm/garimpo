export type JobLineSelection = {
  readonly jobId: string;
  readonly startLine: number;
  readonly endLine: number;
};

const JOB_LINE_RANGE_HASH_PATTERN = /^#?job-(.+)-L([1-9][0-9]*)-L([1-9][0-9]*)$/;
const JOB_LINE_SINGLE_HASH_PATTERN = /^#?job-(.+)-L([1-9][0-9]*)$/;

function parsePositiveLineNumber(raw: string): number | null {
  const value = Number(raw);
  if (!Number.isSafeInteger(value) || value < 1) {
    return null;
  }
  return value;
}

export function parseJobLineHash(hash: string): JobLineSelection | null {
  if (hash.length === 0) {
    return null;
  }
  const match = JOB_LINE_RANGE_HASH_PATTERN.exec(hash) ?? JOB_LINE_SINGLE_HASH_PATTERN.exec(hash);
  if (match === null) {
    return null;
  }
  const jobId = match[1];
  const rawStart = match[2];
  const rawEnd = match[3];
  if (jobId.length === 0) {
    return null;
  }
  const first = parsePositiveLineNumber(rawStart);
  if (first === null) {
    return null;
  }
  const second = rawEnd === undefined ? first : parsePositiveLineNumber(rawEnd);
  if (second === null) {
    return null;
  }
  return {
    jobId,
    startLine: Math.min(first, second),
    endLine: Math.max(first, second),
  };
}

export function formatJobLineHash(
  jobId: string,
  startLine: number,
  endLine: number = startLine,
): string {
  if (jobId.trim().length === 0) {
    throw new Error("Invariant violation: jobId must be non-empty");
  }
  if (!Number.isSafeInteger(startLine) || startLine < 1) {
    throw new Error(`Invariant violation: startLine must be a positive integer, got ${startLine}`);
  }
  if (!Number.isSafeInteger(endLine) || endLine < 1) {
    throw new Error(`Invariant violation: endLine must be a positive integer, got ${endLine}`);
  }
  const lo = Math.min(startLine, endLine);
  const hi = Math.max(startLine, endLine);
  return lo === hi ? `#job-${jobId}-L${lo}` : `#job-${jobId}-L${lo}-L${hi}`;
}

export function selectJobLine(
  current: JobLineSelection | null,
  anchorLine: number | null,
  jobId: string,
  clickedLine: number,
  shiftKey: boolean,
): { selection: JobLineSelection; anchorLine: number } {
  if (!Number.isSafeInteger(clickedLine) || clickedLine < 1) {
    throw new Error(
      `Invariant violation: clickedLine must be a positive integer, got ${clickedLine}`,
    );
  }
  if (shiftKey && current !== null && current.jobId === jobId) {
    const anchor = anchorLine === current.endLine ? current.endLine : current.startLine;
    return {
      selection: {
        jobId,
        startLine: Math.min(anchor, clickedLine),
        endLine: Math.max(anchor, clickedLine),
      },
      anchorLine: anchor,
    };
  }
  return {
    selection: { jobId, startLine: clickedLine, endLine: clickedLine },
    anchorLine: clickedLine,
  };
}

export function isLineSelected(
  selection: JobLineSelection | null,
  jobId: string,
  lineNumber: number,
): boolean {
  return (
    selection !== null &&
    selection.jobId === jobId &&
    lineNumber >= selection.startLine &&
    lineNumber <= selection.endLine
  );
}
