export type WorkerStatusName = "online" | "offline" | "draining" | "revoked" | "unknown";

export type WorkerView = {
  id: string;
  name: string;
  status: WorkerStatusName;
  os: string;
  arch: string;
  cpuCores: number;
  memoryMib: number;
  diskFreeMib: string;
  capabilities: string[];
  labels: string[];
  maxConcurrency: number;
  paused: boolean;
  acceptingWork: boolean;
  lastHeartbeatAt: string | null;
  revokedAt: string | null;
};

export type PairingTokenView = {
  tokenId: string;
  token: string;
  expiresAt: string;
  machineName: string;
};

export const WORKER_NAME_SIZE_MAX = 64;
export const LABEL_SIZE_MAX = 64;
export const LABELS_COUNT_MAX = 32;
export const LABELS_INPUT_MAX = LABELS_COUNT_MAX * (LABEL_SIZE_MAX + 2);
export const WORKER_MAX_CONCURRENCY_MIN = 1;
export const WORKER_MAX_CONCURRENCY_MAX = 256;
export const PAIRING_TTL_SECONDS_MIN = 1;
export const PAIRING_TTL_SECONDS_MAX = 24 * 60 * 60;
export const PAIRING_TTL_DEFAULT = "15m";

const WORKER_NAME_PATTERN = /^[a-z0-9]+(-[a-z0-9]+)*$/;
const LABEL_PATTERN = /^[a-z0-9]+([._-][a-z0-9]+)*$/;
const TTL_TEXT_BYTES_MAX = 32;

export type ParseResult<T> = { ok: true; value: T } | { ok: false; problem: string };

export function parseMachineName(raw: string): ParseResult<string> {
  const name = raw.trim();
  if (name.length === 0) {
    return { ok: false, problem: "Machine name is required." };
  }
  if (name.length > WORKER_NAME_SIZE_MAX || !WORKER_NAME_PATTERN.test(name)) {
    return {
      ok: false,
      problem:
        "Machine name must be lowercase alphanumeric words joined by '-' (at most 64 chars).",
    };
  }
  return { ok: true, value: name };
}

export function parseLabelsInput(raw: FormDataEntryValue | null): ParseResult<string[]> {
  if (typeof raw !== "string") {
    return { ok: false, problem: "Expected a labels field. Leave it blank for no labels." };
  }
  if (raw.length > LABELS_INPUT_MAX) {
    return { ok: false, problem: "Labels input is too long." };
  }
  const trimmed = raw.trim();
  if (trimmed.length === 0) {
    return { ok: true, value: [] };
  }
  const items = trimmed.split(",", LABELS_COUNT_MAX + 1).map((part) => part.trim());
  if (items.length > LABELS_COUNT_MAX) {
    return { ok: false, problem: `At most ${LABELS_COUNT_MAX} labels are allowed.` };
  }
  const seen = new Set<string>();
  for (const label of items) {
    if (label.length > LABEL_SIZE_MAX || !LABEL_PATTERN.test(label)) {
      return {
        ok: false,
        problem:
          `Invalid label "${label}": use lowercase alphanumeric words joined by ` +
          `'.', '_', or '-' (at most ${LABEL_SIZE_MAX} chars).`,
      };
    }
    if (seen.has(label)) {
      return { ok: false, problem: `Duplicate label "${label}".` };
    }
    seen.add(label);
  }
  return { ok: true, value: items };
}

const SLOTS_RANGE_PROBLEM =
  `Slots must be an integer between ${WORKER_MAX_CONCURRENCY_MIN} ` +
  `and ${WORKER_MAX_CONCURRENCY_MAX}.`;

export function parseMaxConcurrency(raw: string): ParseResult<number> {
  const trimmed = raw.trim();
  if (!/^[0-9]+$/.test(trimmed)) {
    return { ok: false, problem: SLOTS_RANGE_PROBLEM };
  }
  const value = Number(trimmed);
  if (
    !Number.isSafeInteger(value) ||
    value < WORKER_MAX_CONCURRENCY_MIN ||
    value > WORKER_MAX_CONCURRENCY_MAX
  ) {
    return { ok: false, problem: SLOTS_RANGE_PROBLEM };
  }
  return { ok: true, value };
}

export function parsePairingTtlSeconds(raw: string): ParseResult<number> {
  const trimmed = raw.trim();
  if (trimmed.length === 0 || trimmed.length > TTL_TEXT_BYTES_MAX) {
    return { ok: false, problem: "TTL must be a duration in 1s..=24h (e.g. 15m, 1h, 24h)." };
  }
  let index = 0;
  let totalSeconds = 0;
  while (index < trimmed.length) {
    const start = index;
    while (index < trimmed.length && trimmed[index] >= "0" && trimmed[index] <= "9") {
      index += 1;
    }
    if (index === start || index >= trimmed.length) {
      return { ok: false, problem: "TTL must use s, m, or h units (e.g. 15m, 1h, 24h)." };
    }
    const amount = Number(trimmed.slice(start, index));
    if (!Number.isSafeInteger(amount)) {
      return { ok: false, problem: "TTL duration is too large." };
    }
    const unit = trimmed[index];
    const multiplier = unit === "s" ? 1 : unit === "m" ? 60 : unit === "h" ? 3600 : 0;
    if (multiplier === 0) {
      return { ok: false, problem: "TTL must use s, m, or h units (e.g. 15m, 1h, 24h)." };
    }
    index += 1;
    totalSeconds += amount * multiplier;
    if (!Number.isSafeInteger(totalSeconds) || totalSeconds > PAIRING_TTL_SECONDS_MAX) {
      return { ok: false, problem: "TTL must be in 1s..=24h." };
    }
  }
  if (totalSeconds < PAIRING_TTL_SECONDS_MIN || totalSeconds > PAIRING_TTL_SECONDS_MAX) {
    return { ok: false, problem: "TTL must be in 1s..=24h." };
  }
  return { ok: true, value: totalSeconds };
}

export function workerStatusTone(status: WorkerStatusName): string {
  switch (status) {
    case "online":
      return "border-emerald-500/40 bg-emerald-500/10 text-emerald-300";
    case "draining":
      return "border-amber-500/40 bg-amber-500/10 text-amber-300";
    case "revoked":
      return "border-rose-500/40 bg-rose-500/10 text-rose-300";
    case "offline":
    case "unknown":
      return "border-zinc-600 bg-zinc-800 text-zinc-300";
  }
}

export function workerStatusDot(status: WorkerStatusName): string {
  switch (status) {
    case "online":
      return "bg-emerald-400";
    case "draining":
      return "bg-amber-400";
    case "revoked":
      return "bg-rose-400";
    case "offline":
    case "unknown":
      return "bg-zinc-400";
  }
}

export function formatMib(mib: number | string): string {
  if (typeof mib === "string" && mib.trim().length === 0) {
    return "—";
  }
  const value = typeof mib === "string" ? Number(mib) : mib;
  if (!Number.isFinite(value) || value < 0) {
    return "—";
  }
  if (value >= 1024) {
    return `${(value / 1024).toFixed(1)} GiB`;
  }
  return `${value} MiB`;
}

export function formatRelativeTime(iso: string | null, now: Date = new Date()): string {
  if (iso === null) {
    return "—";
  }
  const timestamp = new Date(iso).getTime();
  if (Number.isNaN(timestamp)) {
    return "—";
  }
  const seconds = Math.max(0, Math.floor((now.getTime() - timestamp) / 1000));
  if (seconds < 60) {
    return `${seconds}s ago`;
  }
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) {
    return `${minutes}m ago`;
  }
  const hours = Math.floor(minutes / 60);
  if (hours < 24) {
    return `${hours}h ago`;
  }
  const days = Math.floor(hours / 24);
  return `${days}d ago`;
}

export function formatExpiryCountdown(iso: string | null, now: Date = new Date()): string {
  if (iso === null) {
    return "";
  }
  const timestamp = new Date(iso).getTime();
  if (Number.isNaN(timestamp)) {
    return "";
  }
  const remainingSeconds = Math.ceil((timestamp - now.getTime()) / 1000);
  if (remainingSeconds <= 0) {
    return "Expired";
  }
  if (remainingSeconds < 60) {
    return `Expires in ${remainingSeconds}s`;
  }
  const minutes = Math.floor(remainingSeconds / 60);
  if (minutes < 60) {
    return `Expires in ${minutes}m`;
  }
  const hours = Math.floor(minutes / 60);
  const remMinutes = minutes % 60;
  return remMinutes > 0 ? `Expires in ${hours}h ${remMinutes}m` : `Expires in ${hours}h`;
}
