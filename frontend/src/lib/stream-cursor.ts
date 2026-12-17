export const MAX_CURSOR_ENTRIES = 128;

export function serializeStreamCursor(cursors: ReadonlyMap<string, bigint>): string {
  if (cursors.size > MAX_CURSOR_ENTRIES) {
    return "";
  }
  return Array.from(cursors)
    .sort(([a], [b]) => a.length - b.length || (a < b ? -1 : a > b ? 1 : 0))
    .map(([jobId, seq]) => `${jobId}:${seq}`)
    .join(",");
}
