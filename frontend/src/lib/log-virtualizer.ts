export const LOG_ROW_HEIGHT_PX = 20;
export const LOG_VIRTUALIZE_THRESHOLD = 200;
export const LOG_OVERSCAN_ROWS = 30;
export const LOG_DEFAULT_VIEWPORT_HEIGHT_PX = 600;

export type VirtualWindowInput = {
  readonly totalRows: number;
  readonly scrollTop: number;
  readonly viewportHeight: number;
  readonly rowHeight?: number;
  readonly overscan?: number;
  readonly threshold?: number;
};

export type VirtualWindow = {
  readonly startIndex: number;
  readonly endIndex: number;
  readonly topPx: number;
  readonly bottomPx: number;
  readonly totalHeightPx: number;
};

export function computeVirtualWindow(input: VirtualWindowInput): VirtualWindow {
  const rowHeight = input.rowHeight ?? LOG_ROW_HEIGHT_PX;
  const overscan = input.overscan ?? LOG_OVERSCAN_ROWS;
  const threshold = input.threshold ?? LOG_VIRTUALIZE_THRESHOLD;

  if (!Number.isInteger(input.totalRows) || input.totalRows < 0) {
    throw new Error(
      `Invariant violation: totalRows must be a non-negative integer, got ${input.totalRows}`,
    );
  }
  if (!Number.isFinite(rowHeight) || rowHeight <= 0) {
    throw new Error(`Invariant violation: rowHeight must be positive, got ${rowHeight}`);
  }
  if (!Number.isInteger(overscan) || overscan < 0) {
    throw new Error(
      `Invariant violation: overscan must be a non-negative integer, got ${overscan}`,
    );
  }

  const totalHeightPx = input.totalRows * rowHeight;
  if (input.totalRows <= threshold) {
    return {
      startIndex: 0,
      endIndex: input.totalRows,
      topPx: 0,
      bottomPx: 0,
      totalHeightPx,
    };
  }

  const safeScrollTop = Number.isFinite(input.scrollTop) ? Math.max(0, input.scrollTop) : 0;
  const safeViewport =
    Number.isFinite(input.viewportHeight) && input.viewportHeight > 0
      ? input.viewportHeight
      : LOG_DEFAULT_VIEWPORT_HEIGHT_PX;

  const firstVisible = Math.floor(safeScrollTop / rowHeight);
  const visibleCount = Math.ceil(safeViewport / rowHeight);
  const startIndex = Math.max(0, firstVisible - overscan);
  const endIndex = Math.min(input.totalRows, firstVisible + visibleCount + overscan);
  const topPx = startIndex * rowHeight;
  const bottomPx = Math.max(0, (input.totalRows - endIndex) * rowHeight);

  return { startIndex, endIndex, topPx, bottomPx, totalHeightPx };
}

export function scrollTopForLine(
  lineIndex: number,
  viewportHeight: number,
  rowHeight: number = LOG_ROW_HEIGHT_PX,
): number {
  const safeIndex = Math.max(0, Math.trunc(lineIndex));
  const safeViewport =
    Number.isFinite(viewportHeight) && viewportHeight > 0
      ? viewportHeight
      : LOG_DEFAULT_VIEWPORT_HEIGHT_PX;
  const lineTop = safeIndex * rowHeight;
  const centered = lineTop - Math.max(0, (safeViewport - rowHeight) / 2);
  return Math.max(0, Math.round(centered));
}
