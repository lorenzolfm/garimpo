import { assertInvariant } from "./invariant.ts";

export const MISSING_DURATION_SYMBOL = "—";
export const MISSING_DURATION_LABEL = "Duration unavailable";

const MS_PER_SECOND = 1000;
const MS_PER_MINUTE = 60_000;
const MS_PER_CENTISECOND = 10;
const MS_PER_TENTH_SECOND = 100;
const CENTISECONDS_PER_SECOND = 100;
const CENTISECONDS_PER_MINUTE = 6000;
const TENTHS_PER_SECOND = 10;
const TENTHS_PER_MINUTE = 600;

assertInvariant(
  CENTISECONDS_PER_MINUTE === MS_PER_MINUTE / MS_PER_CENTISECOND,
  "CENTISECONDS_PER_MINUTE must match MS_PER_MINUTE / MS_PER_CENTISECOND",
);
assertInvariant(
  TENTHS_PER_MINUTE === MS_PER_MINUTE / MS_PER_TENTH_SECOND,
  "TENTHS_PER_MINUTE must match MS_PER_MINUTE / MS_PER_TENTH_SECOND",
);

export function formatDurationMs(ms: number | null | undefined): string | null {
  if (ms === null || ms === undefined || !Number.isFinite(ms) || ms < 0) {
    return null;
  }
  if (ms < MS_PER_SECOND) {
    const roundedMs = Math.round(ms);
    if (roundedMs >= MS_PER_SECOND) {
      return "1.00s";
    }
    assertInvariant(
      roundedMs >= 0 && roundedMs < MS_PER_SECOND,
      `roundedMs out of range: ${roundedMs}`,
    );
    return `${roundedMs}ms`;
  }
  if (ms < MS_PER_MINUTE) {
    const roundedCentiseconds = Math.round(ms / MS_PER_CENTISECOND);
    if (roundedCentiseconds >= CENTISECONDS_PER_MINUTE) {
      return "1m 0.0s";
    }
    assertInvariant(
      roundedCentiseconds >= CENTISECONDS_PER_SECOND &&
        roundedCentiseconds < CENTISECONDS_PER_MINUTE,
      `roundedCentiseconds out of range: ${roundedCentiseconds}`,
    );
    return `${(roundedCentiseconds / CENTISECONDS_PER_SECOND).toFixed(2)}s`;
  }
  const totalTenths = Math.round(ms / MS_PER_TENTH_SECOND);
  const minutes = Math.floor(totalTenths / TENTHS_PER_MINUTE);
  const remTenths = totalTenths % TENTHS_PER_MINUTE;
  assertInvariant(minutes >= 1, `minutes must be at least 1, got ${minutes}`);
  assertInvariant(
    remTenths >= 0 && remTenths < TENTHS_PER_MINUTE,
    `remTenths out of range: ${remTenths}`,
  );
  return `${minutes}m ${(remTenths / TENTHS_PER_SECOND).toFixed(1)}s`;
}

export function formatDurationSeconds(seconds: number | null | undefined): string | null {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds) || seconds < 0) {
    return null;
  }
  const ms = seconds * MS_PER_SECOND;
  if (!Number.isFinite(ms)) {
    return null;
  }
  const formatted = formatDurationMs(ms);
  assertInvariant(formatted !== null, `finite non-negative seconds ${seconds} must format`);
  return formatted;
}

export function formatDurationDeltaMs(deltaMs: number | null | undefined): string | null {
  if (deltaMs === null || deltaMs === undefined || !Number.isFinite(deltaMs)) {
    return null;
  }
  const magnitudeMs = Math.abs(deltaMs);
  if (Math.round(magnitudeMs) === 0) {
    return "0ms";
  }
  const sign = deltaMs > 0 ? "+" : "-";
  const magnitude = formatDurationMs(magnitudeMs);
  assertInvariant(magnitude !== null, `finite non-zero delta ${deltaMs} must format magnitude`);
  assertInvariant(magnitude !== "0ms", `non-zero rounded delta ${deltaMs} must not format as 0ms`);
  return `${sign}${magnitude}`;
}
