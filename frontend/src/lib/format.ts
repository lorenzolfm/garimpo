export const JOB_TYPE_LABELS: Record<string, string> = {
  nix_build: "Nix build",
  cargo_test: "Cargo test",
  fuzz: "Nightly fuzz",
  mutants: "Mutants sweep",
};

export const NIX_SYSTEMS = [
  "x86_64-linux",
  "aarch64-linux",
  "i686-linux",
  "x86_64-darwin",
  "aarch64-darwin",
] as const;

export function formatJobType(jobType: string): string {
  return JOB_TYPE_LABELS[jobType] ?? jobType;
}

export function formatStatusLabel(status: string): string {
  switch (status) {
    case "queued":
      return "Queued";
    case "running":
      return "Running";
    case "succeeded":
      return "Succeeded";
    case "failed":
      return "Failed";
    default:
      return status;
  }
}

export function formatDurationMs(ms: number): string {
  const totalSeconds = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  if (hours > 0) {
    return `${hours}h ${String(minutes).padStart(2, "0")}m`;
  }
  if (minutes > 0) {
    return `${minutes}m ${String(seconds).padStart(2, "0")}s`;
  }
  return `${seconds}s`;
}

export function formatRunDuration(
  startedAtMs: number | null,
  finishedAtMs: number | null,
  serverTimeMs: number,
): string {
  if (!startedAtMs) {
    return "—";
  }
  const endMs = finishedAtMs ?? serverTimeMs;
  return formatDurationMs(Math.max(0, endMs - startedAtMs));
}

export function formatRelativeAge(timestampMs: number, nowMs: number): string {
  const diffSec = Math.max(0, Math.floor((nowMs - timestampMs) / 1000));
  if (diffSec < 60) {
    return `${diffSec}s ago`;
  }
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) {
    return `${diffMin}m ago`;
  }
  const diffHours = Math.floor(diffMin / 60);
  if (diffHours < 24) {
    return `${diffHours}h ago`;
  }
  const diffDays = Math.floor(diffHours / 24);
  return `${diffDays}d ago`;
}
