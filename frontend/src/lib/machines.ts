import type { StatusTone } from "$lib/components/ui";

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
export const DEFAULT_GRPC_PORT = 50051;
export const DEFAULT_WORKER_SERVER_URL = `http://127.0.0.1:${DEFAULT_GRPC_PORT}`;

export type OnboardingPlatform = "nixos" | "macos" | "cli";
export type OnboardingPreset = "dedicated" | "workstation";

export type FleetSummary = {
  online: number;
  draining: number;
  paused: number;
  offline: number;
  totalSlots: number;
  readySlots: number;
};

export type OnboardingSnippetInput = {
  machineName: string;
  serverUrl: string;
  preset: OnboardingPreset;
};

export const MACOS_ALWAYS_ON_AC_COMMANDS = [
  "sudo pmset -c sleep 0",
  "sudo pmset -c autorestart 1",
].join("\n");

export const MACOS_ALWAYS_ON_CLAMSHELL_COMMAND = "sudo pmset -a disablesleep 1";

export const MACOS_ALWAYS_ON_VERIFY_COMMANDS = [
  "pmset -g assertions",
  "sudo launchctl print system/org.garimpo.worker",
].join("\n");

export const MACOS_ALWAYS_ON_ALL_COMMANDS = [
  MACOS_ALWAYS_ON_AC_COMMANDS,
  MACOS_ALWAYS_ON_VERIFY_COMMANDS,
].join("\n");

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

export function workerStatusTone(status: WorkerStatusName): StatusTone {
  switch (status) {
    case "online":
      return "ok";
    case "draining":
      return "warning";
    case "revoked":
      return "error";
    case "offline":
    case "unknown":
      return "neutral";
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

const LOOPBACK_HOSTS = new Set(["localhost", "127.0.0.1", "::1", "[::1]"]);

function formatHostForUrl(hostname: string): string {
  if (hostname.includes(":") && !hostname.startsWith("[")) {
    return `[${hostname}]`;
  }
  return hostname;
}

function parseGrpcTarget(raw: string | undefined): { host: string; port: number } | null {
  if (raw === undefined) {
    return null;
  }
  const trimmed = raw.trim();
  if (trimmed.length === 0 || /\s/.test(trimmed) || /^https?:\/\//i.test(trimmed)) {
    return null;
  }
  const lastColon = trimmed.lastIndexOf(":");
  if (lastColon <= 0 || lastColon === trimmed.length - 1) {
    return null;
  }
  const host = trimmed.slice(0, lastColon);
  const portText = trimmed.slice(lastColon + 1);
  if (!/^[0-9]+$/.test(portText)) {
    return null;
  }
  const port = Number(portText);
  if (!Number.isSafeInteger(port) || port < 1 || port > 65535) {
    return null;
  }
  return { host, port };
}

export function deriveWorkerServerUrl(requestUrl: URL, grpcTarget?: string): string {
  const parsedTarget = parseGrpcTarget(grpcTarget);
  const port = parsedTarget?.port ?? DEFAULT_GRPC_PORT;
  const requestHost = requestUrl.hostname.trim().toLowerCase();
  if (requestHost.length > 0 && !LOOPBACK_HOSTS.has(requestHost)) {
    return `http://${formatHostForUrl(requestUrl.hostname)}:${port}`;
  }
  if (parsedTarget !== null) {
    return `http://${formatHostForUrl(parsedTarget.host)}:${parsedTarget.port}`;
  }
  return DEFAULT_WORKER_SERVER_URL;
}

export function isHttpsServerUrl(value: string): boolean {
  return /^https:\/\//i.test(value.trim());
}

function escapeNixString(value: string): string {
  return value.replaceAll("\\", "\\\\").replaceAll('"', '\\"').replaceAll("${", "\\${");
}

function normalizedServerUrl(raw: string): string {
  const trimmed = raw.trim();
  return trimmed.length > 0 ? trimmed : DEFAULT_WORKER_SERVER_URL;
}

export function buildSopsTokenCommand(machineName: string): string {
  return `sops --set '["garimpo_worker_token"] "<paste-token>"' secrets/${machineName}.yaml`;
}

export function buildNixosSnippet(input: OnboardingSnippetInput): string {
  const name = escapeNixString(input.machineName);
  const serverUrl = escapeNixString(normalizedServerUrl(input.serverUrl));
  const lines = [
    "services.garimpo-worker = {",
    "  enable = true;",
    `  name = "${name}";`,
    `  preset = "${input.preset}";`,
    `  serverUrl = "${serverUrl}";`,
    "  tokenFile = config.sops.secrets.garimpo_worker_token.path;",
  ];
  if (input.preset === "workstation") {
    lines.push("  availabilityGate.enable = false;");
  }
  lines.push("};");
  return lines.join("\n");
}

export function buildMacosSnippet(input: OnboardingSnippetInput): string {
  const name = escapeNixString(input.machineName);
  const serverUrl = escapeNixString(normalizedServerUrl(input.serverUrl));
  const lines = [
    "services.garimpo-worker = {",
    "  enable = true;",
    `  name = "${name}";`,
    `  preset = "${input.preset}";`,
  ];
  if (input.preset === "dedicated") {
    lines.push('  user = "<macos-user>";');
  }
  lines.push(`  serverUrl = "${serverUrl}";`);
  lines.push('  tokenFile = "/etc/garimpo-worker/token";');
  if (input.preset === "workstation") {
    lines.push("  availabilityGate.enable = false;");
  }
  lines.push("};");
  return lines.join("\n");
}

export function buildLinuxCliCommand(input: { machineName: string; serverUrl: string }): string {
  const serverUrl = normalizedServerUrl(input.serverUrl);
  return [
    `garimpo-worker run --name ${input.machineName} --server ${serverUrl}`,
    "  --state-dir /var/lib/garimpo-worker --token-file /etc/garimpo-worker/token",
  ].join(" \\\n");
}

export function summarizeFleet(workers: readonly WorkerView[]): FleetSummary {
  let online = 0;
  let draining = 0;
  let paused = 0;
  let offline = 0;
  let totalSlots = 0;
  let readySlots = 0;

  for (const worker of workers) {
    if (worker.status === "online") {
      online += 1;
    } else if (worker.status === "draining") {
      draining += 1;
    } else if (worker.status === "offline") {
      offline += 1;
    }
    if (worker.status !== "revoked") {
      if (worker.paused) {
        paused += 1;
      }
      totalSlots += worker.maxConcurrency;
      if (worker.status === "online" && !worker.paused && worker.acceptingWork === true) {
        readySlots += worker.maxConcurrency;
      }
    }
  }

  return { online, draining, paused, offline, totalSlots, readySlots };
}
