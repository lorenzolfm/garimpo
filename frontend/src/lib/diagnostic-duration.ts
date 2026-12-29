export const MISSING_DURATION_SYMBOL = "—";
export const MISSING_DURATION_LABEL = "Duration unavailable";

export function formatDurationMs(ms: number | null | undefined): string | null {
  if (ms === null || ms === undefined || !Number.isFinite(ms) || ms < 0) {
    return null;
  }
  if (ms < 1000) {
    const roundedMs = Math.round(ms);
    if (roundedMs >= 1000) {
      return "1.00s";
    }
    return `${roundedMs}ms`;
  }
  if (ms < 60_000) {
    const roundedCentiseconds = Math.round(ms / 10);
    if (roundedCentiseconds >= 6000) {
      return "1m 0.0s";
    }
    return `${(roundedCentiseconds / 100).toFixed(2)}s`;
  }
  const totalTenths = Math.round(ms / 100);
  const minutes = Math.floor(totalTenths / 600);
  const remTenths = totalTenths % 600;
  return `${minutes}m ${(remTenths / 10).toFixed(1)}s`;
}

export function formatDurationSeconds(seconds: number | null | undefined): string | null {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds) || seconds < 0) {
    return null;
  }
  return formatDurationMs(seconds * 1000);
}

export function formatDurationDeltaMs(deltaMs: number | null | undefined): string | null {
  if (deltaMs === null || deltaMs === undefined || !Number.isFinite(deltaMs)) {
    return null;
  }
  if (Math.round(deltaMs) === 0) {
    return "0ms";
  }
  const sign = deltaMs > 0 ? "+" : "-";
  const magnitude = formatDurationMs(Math.abs(deltaMs));
  return magnitude === null ? null : `${sign}${magnitude}`;
}
