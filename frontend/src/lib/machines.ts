import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";
import { assertInvariant, assertNever } from "./invariant.ts";

export type WorkerStatusName = "online" | "gated" | "offline" | "draining" | "revoked" | "unknown";

export type WorkerGateKindName =
  | "disk"
  | "inhibit"
  | "power"
  | "idle"
  | "time_window"
  | "process"
  | "gpu"
  | "memory"
  | "conflict_unit"
  | "custom"
  | "pressure"
  | "unknown";

export type WorkerGateView = {
  kind: WorkerGateKindName;
  reason: string;
  since: string | null;
};

export type WorkerHeadroomView = {
  coresFreeMillicores: number | null;
  memoryAvailableMib: number | null;
  rootDiskFreeMib: string | null;
  nixStoreDiskFreeMib: string | null;
  ownerActive: boolean | null;
  reportedAt: string | null;
  stale: boolean;
};

export type WorkerBudgetView = {
  coresMillicores: number;
  memoryMib: number;
  maxJobs: number;
  memoryFloorMib: number;
};

export type WorkerBudgetReservationView = {
  jobId: string;
  skips: number;
};

export type SchedulingMode = "fixed" | "budget";

export type WorkerBudgetBadge = {
  tone: StatusTone;
  label: string;
};

export type WorkerBudgetLimitView = {
  coresMillicores: number;
  memoryMib: number;
};

export type NixDaemonMemoryView = {
  limitMib: number;
  roomMib: number;
};

export type WorkerBatchLaneView = {
  maxCpuMillicores: number;
  maxMemoryMib: number;
};

export type OwnerBudgetName = "away" | "present" | "suspended";

export const CODE_RULE_KINDS = ["any-run", "person-pushed", "named-projects"] as const;
export type CodeRuleKind = (typeof CODE_RULE_KINDS)[number];

export type CodeRuleView = {
  kind: CodeRuleKind;
  projects: string[];
};

export type WorkerView = {
  id: string;
  name: string;
  status: WorkerStatusName;
  gate?: WorkerGateView | null;
  headroom?: WorkerHeadroomView | null;
  budgetLeasing?: boolean;
  budget?: WorkerBudgetView | null;
  budgetReservation?: WorkerBudgetReservationView | null;
  supportsBudgetLeasing?: boolean;
  ownerBudget?: OwnerBudgetName | null;
  budgetLimit?: WorkerBudgetLimitView | null;
  nixDaemonMemory?: NixDaemonMemoryView | null;
  codeRule?: CodeRuleView;
  os: string;
  arch: string;
  cpuCores: number;
  memoryMib: number;
  diskFreeMib: string;
  capabilities: string[];
  batchLane?: WorkerBatchLaneView | null;
  labels: string[];
  maxConcurrency: number;
  blockedCiSlots?: number;
  blockedCiSlotsBy?: string | null;
  paused: boolean;
  acceptingWork: boolean;
  fallback?: boolean;
  lastHeartbeatAt: string | null;
  revokedAt: string | null;
};

export type PairingTokenView = {
  tokenId: string;
  token: string;
  expiresAt: string;
  machineName: string;
  labels: string[];
  codeRule?: CodeRuleView;
  ttlSeconds?: number;
};

export const DEPLOY_WORKER_LABEL = "deploy";
export type PairingWorkerMode = "standard" | "deploy";

export const WORKER_NAME_SIZE_MAX = 64;
export const WORKER_OWNER_SIZE_MAX = 64;
export const LABEL_SIZE_MAX = 64;
export const LABELS_COUNT_MAX = 32;
export const LABELS_INPUT_MAX = LABELS_COUNT_MAX * (LABEL_SIZE_MAX + 2);
export const WORKER_MAX_CONCURRENCY_MIN = 1;
export const WORKER_MAX_CONCURRENCY_MAX = 256;
export const WORKER_BUDGET_CORES_MILLICORES_MIN = 1_000;
export const WORKER_BUDGET_CORES_MILLICORES_MAX = 256_000;
export const WORKER_BUDGET_MEMORY_MIB_MIN = 256;
export const WORKER_BUDGET_MEMORY_MIB_MAX = 16_777_216;
export const WORKER_BUDGET_MAX_JOBS_MIN = 1;
export const WORKER_BUDGET_MAX_JOBS_DEFAULT = 8;
export const WORKER_BUDGET_MAX_JOBS_MAX = 32;
export const WORKER_BUDGET_MEMORY_FLOOR_MIB_MIN = 256;
export const WORKER_BUDGET_MEMORY_FLOOR_MIB_DEFAULT = 2_048;
export const WORKER_BUDGET_MEMORY_FLOOR_MIB_MAX = 16_777_216;
export const WORKER_BUDGET_RESERVATION_AFTER_SKIPS = 4;
export const PAIRING_TTL_SECONDS_MIN = 1;
export const PAIRING_TTL_SECONDS_MAX = 24 * 60 * 60;
export const PAIRING_TTL_OPTIONS = ["15m", "1h", "24h"] as const;
export type PairingTtlOption = (typeof PAIRING_TTL_OPTIONS)[number];
export const PAIRING_TTL_DEFAULT: PairingTtlOption = "15m";
export const DEFAULT_WORKER_GRPC_PORT = 50051;

export type OnboardingPreset = "dedicated" | "workstation";
export type WorkerOwner = string & { readonly __brand: "WorkerOwner" };
export type NixWorkstationBudgetMode = "none" | "budgets" | "budgets-and-batch";

export type NixWorkstationOptions = {
  owner?: WorkerOwner | null;
  budgetMode?: NixWorkstationBudgetMode;
};

export type DarwinWorkstationOptions = {
  owner?: WorkerOwner | null;
  useOwnerBudgets?: boolean;
};

export type PairingDraft = {
  machineName: string;
  labels: string;
  codeRule: CodeRuleKind;
  codeProjects: string;
  ttl: PairingTtlOption;
};

export type FleetSummary = {
  online: number;
  gated: number;
  draining: number;
  paused: number;
  offline: number;
  deployWorkers: number;
  totalSlots: number;
  readySlots: number;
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

export const CODE_PROJECTS_COUNT_MAX = 64;
export const CODE_PROJECTS_INPUT_MAX = CODE_PROJECTS_COUNT_MAX * (WORKER_NAME_SIZE_MAX + 2);
export const CODE_RULE_DEFAULT: CodeRuleView = { kind: "named-projects", projects: [] };

const WORKER_NAME_PATTERN = /^[a-z0-9]+(-[a-z0-9]+)*$/;
const WORKER_OWNER_PATTERN = /^[A-Za-z_][A-Za-z0-9_.-]*$/;
const LABEL_PATTERN = /^[a-z0-9]+([._-][a-z0-9]+)*$/;
const TTL_TEXT_BYTES_MAX = 32;
const PAIRING_TTL_OPTION_SECONDS: Readonly<Record<PairingTtlOption, number>> = {
  "15m": 15 * 60,
  "1h": 60 * 60,
  "24h": 24 * 60 * 60,
};
const WORKSTATION_OWNER_BUDGETS_DEFAULT = {
  away: { cores: 8, memoryMiB: 16384, maxJobs: 4 },
  present: { cores: 2, memoryMiB: 4096, maxJobs: 1 },
} as const;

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

export function parseWorkerOwner(raw: string): ParseResult<WorkerOwner | null> {
  if (typeof raw !== "string") {
    return { ok: false, problem: "Owner must be a string." };
  }
  const owner = raw.trim();
  if (owner.length === 0) {
    return { ok: true, value: null };
  }
  if (owner.length > WORKER_OWNER_SIZE_MAX || !WORKER_OWNER_PATTERN.test(owner)) {
    return {
      ok: false,
      problem:
        "Owner must be a valid Unix user name starting with a letter or '_' " +
        `(letters, digits, '.', '_', '-', at most ${WORKER_OWNER_SIZE_MAX} chars).`,
    };
  }
  assertInvariant(
    !/["\\$\r\n]/.test(owner),
    "validated worker owner must not contain Nix string metacharacters",
  );
  return { ok: true, value: owner as WorkerOwner };
}

export function parseCodeRuleKind(raw: string): CodeRuleKind | null {
  return CODE_RULE_KINDS.find((known) => known === raw) ?? null;
}

export function parsePairingTtlOption(raw: string): PairingTtlOption | null {
  return PAIRING_TTL_OPTIONS.find((known) => known === raw) ?? null;
}

export function pairingTtlOptionFromSeconds(ttlSeconds: number | undefined): PairingTtlOption {
  if (ttlSeconds === undefined) {
    return PAIRING_TTL_DEFAULT;
  }
  assertInvariant(
    Number.isSafeInteger(ttlSeconds) &&
      ttlSeconds >= PAIRING_TTL_SECONDS_MIN &&
      ttlSeconds <= PAIRING_TTL_SECONDS_MAX,
    `pairing ttlSeconds out of range: ${String(ttlSeconds)}`,
  );
  for (const option of PAIRING_TTL_OPTIONS) {
    if (PAIRING_TTL_OPTION_SECONDS[option] === ttlSeconds) {
      return option;
    }
  }
  return PAIRING_TTL_DEFAULT;
}

export function parseCodeRule(
  rawKind: string,
  rawProjects: FormDataEntryValue | null,
): ParseResult<CodeRuleView> {
  const kind = parseCodeRuleKind(rawKind);
  if (kind === null) {
    return { ok: false, problem: "Choose whose code the machine accepts." };
  }
  if (rawProjects === null && kind !== "named-projects") {
    return { ok: true, value: { kind, projects: [] } };
  }
  if (typeof rawProjects !== "string") {
    return {
      ok: false,
      problem: "Name the accepted projects, or leave them blank to accept nothing.",
    };
  }
  if (rawProjects.length > CODE_PROJECTS_INPUT_MAX) {
    return { ok: false, problem: "Accepted projects input is too long." };
  }
  const projects = rawProjects
    .split(",")
    .map((part) => part.trim())
    .filter((part) => part.length > 0);
  if (kind !== "named-projects") {
    return projects.length === 0
      ? { ok: true, value: { kind, projects } }
      : { ok: false, problem: "Projects can be named only with the “only projects” rule." };
  }
  if (projects.length > CODE_PROJECTS_COUNT_MAX) {
    return { ok: false, problem: `At most ${CODE_PROJECTS_COUNT_MAX} projects are allowed.` };
  }
  const invalid = projects.find(
    (slug) => slug.length > WORKER_NAME_SIZE_MAX || !WORKER_NAME_PATTERN.test(slug),
  );
  if (invalid !== undefined) {
    return { ok: false, problem: `Invalid project slug "${invalid}".` };
  }
  if (new Set(projects).size !== projects.length) {
    return { ok: false, problem: "Accepted projects must be unique." };
  }
  return { ok: true, value: { kind, projects } };
}

export function formatCodeRule(rule: CodeRuleView): string {
  switch (rule.kind) {
    case "any-run":
      return "any run";
    case "person-pushed":
      return "commits a person pushed and held runs a person started";
    case "named-projects":
      return rule.projects.length === 0 ? "nothing yet" : `only ${rule.projects.join(", ")}`;
  }
}

export function isRefuseAllCodeRule(rule: CodeRuleView | undefined): boolean {
  return rule?.kind === "named-projects" && rule.projects.length === 0;
}

export function buildPairingRecoveryDraft(
  issued: Pick<PairingTokenView, "machineName" | "labels" | "codeRule" | "ttlSeconds">,
): PairingDraft {
  const name = assertValidMachineName(issued.machineName);
  const labels = assertValidLabels(issued.labels);
  const rule = issued.codeRule ?? CODE_RULE_DEFAULT;
  const kind = parseCodeRuleKind(rule.kind);
  assertInvariant(kind !== null, `unknown code rule kind: ${String(rule.kind)}`);
  if (kind !== "named-projects") {
    assertInvariant(rule.projects.length === 0, `code rule ${kind} must not carry project slugs`);
  }
  return {
    machineName: name,
    labels: labels.join(", "),
    codeRule: kind,
    codeProjects: kind === "named-projects" ? rule.projects.join(", ") : "",
    ttl: pairingTtlOptionFromSeconds(issued.ttlSeconds),
  };
}

function parseBoundedInteger(
  raw: string,
  field: { label: string; min: number; max: number },
): ParseResult<number> {
  const { label, min, max } = field;
  const trimmed = raw.trim();
  const value = /^[0-9]+$/.test(trimmed) ? Number(trimmed) : Number.NaN;
  if (Number.isSafeInteger(value) && value >= min && value <= max) {
    return { ok: true, value };
  }
  return { ok: false, problem: `${label} must be an integer between ${min} and ${max}.` };
}

export function parseMaxConcurrency(raw: string): ParseResult<number> {
  return parseBoundedInteger(raw, {
    label: "Slots",
    min: WORKER_MAX_CONCURRENCY_MIN,
    max: WORKER_MAX_CONCURRENCY_MAX,
  });
}

export function parseSchedulingMode(raw: string): ParseResult<SchedulingMode> {
  if (raw === "fixed" || raw === "budget") {
    return { ok: true, value: raw };
  }
  return { ok: false, problem: "Choose either fixed slots or budget leasing." };
}

export function parseBudgetCoresMillicores(raw: string): ParseResult<number> {
  return parseBoundedInteger(raw, {
    label: "Cores (mCPU)",
    min: WORKER_BUDGET_CORES_MILLICORES_MIN,
    max: WORKER_BUDGET_CORES_MILLICORES_MAX,
  });
}

export function parseBudgetMemoryMib(raw: string): ParseResult<number> {
  return parseBoundedInteger(raw, {
    label: "Memory (MiB)",
    min: WORKER_BUDGET_MEMORY_MIB_MIN,
    max: WORKER_BUDGET_MEMORY_MIB_MAX,
  });
}

export function parseBudgetMaxJobs(raw: string): ParseResult<number> {
  if (raw.trim().length === 0) {
    return { ok: true, value: WORKER_BUDGET_MAX_JOBS_DEFAULT };
  }
  return parseBoundedInteger(raw, {
    label: "Max jobs",
    min: WORKER_BUDGET_MAX_JOBS_MIN,
    max: WORKER_BUDGET_MAX_JOBS_MAX,
  });
}

export function parseBudgetMemoryFloorMib(raw: string): ParseResult<number> {
  if (raw.trim().length === 0) {
    return { ok: true, value: WORKER_BUDGET_MEMORY_FLOOR_MIB_DEFAULT };
  }
  return parseBoundedInteger(raw, {
    label: "Memory floor (MiB)",
    min: WORKER_BUDGET_MEMORY_FLOOR_MIB_MIN,
    max: WORKER_BUDGET_MEMORY_FLOOR_MIB_MAX,
  });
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
    case "gated":
    case "draining":
      return "warning";
    case "revoked":
      return "error";
    case "offline":
    case "unknown":
      return "neutral";
  }
}

function formatMibOrNull(mib: number | string | null): string | null {
  if (mib === null || (typeof mib === "string" && mib.trim().length === 0)) {
    return null;
  }
  const value = typeof mib === "string" ? Number(mib) : mib;
  if (!Number.isFinite(value) || value < 0) {
    return null;
  }
  if (value >= 1024) {
    return `${(value / 1024).toFixed(1)} GiB`;
  }
  return `${value} MiB`;
}

export function formatMib(mib: number | string): string {
  return formatMibOrNull(mib) ?? "—";
}

export function formatCoresPlain(millicores: number | null | undefined): string | null {
  if (
    millicores === null ||
    millicores === undefined ||
    !Number.isFinite(millicores) ||
    millicores < 0
  ) {
    return null;
  }
  const value = (millicores / 1000).toFixed(1);
  return `${value} ${value === "1.0" ? "core" : "cores"}`;
}

export function formatWorkerGateLabel(gate: WorkerGateView): string {
  switch (gate.kind) {
    case "idle":
      return "Paused by owner activity";
    case "disk":
      return "Paused for low disk space";
    case "power":
      return "Paused on battery power";
    case "memory":
      return "Paused for low memory";
    case "inhibit":
      return "Paused by host inhibitor";
    case "time_window":
      return "Paused outside schedule window";
    case "process":
      return "Paused by running process";
    case "gpu":
      return "Paused while GPU is busy";
    case "conflict_unit":
      return "Paused by conflicting service";
    case "pressure":
      return "Paused under host pressure";
    case "custom":
    case "unknown":
      return "Paused by worker gate";
  }
}

export function formatExactCores(millicores: number): string {
  return (millicores / 1000).toLocaleString("en-US", {
    minimumFractionDigits: 1,
    maximumFractionDigits: 3,
    useGrouping: false,
  });
}

export function formatWorkerBatchLane(
  batchLane: WorkerBatchLaneView | null | undefined,
): string | null {
  if (batchLane === null || batchLane === undefined) {
    return null;
  }
  return (
    `Batch lane: ${formatExactCores(batchLane.maxCpuMillicores)}c · ` +
    `${batchLane.maxMemoryMib} MiB`
  );
}

export type WorkerHeadroomSummary = {
  primary: string;
  diskSummary: string | null;
  ownerSummary: string | null;
  reportedSummary: string | null;
  stale: boolean;
  known: boolean;
};

export function formatWorkerHeadroom(
  headroom: WorkerHeadroomView | null | undefined,
  now: Date = new Date(),
): WorkerHeadroomSummary {
  if (headroom === null || headroom === undefined) {
    return {
      primary: "No live headroom",
      diskSummary: null,
      ownerSummary: null,
      reportedSummary: null,
      stale: false,
      known: false,
    };
  }
  const age = formatRelativeTime(headroom.reportedAt, now);
  if (headroom.stale) {
    return {
      primary: "Headroom stale",
      diskSummary: null,
      ownerSummary: null,
      reportedSummary: headroom.reportedAt !== null ? `Last reported ${age}` : null,
      stale: true,
      known: false,
    };
  }
  const primaryParts: string[] = [];
  const coresText = formatCoresPlain(headroom.coresFreeMillicores);
  if (coresText !== null) {
    primaryParts.push(`${coresText} free`);
  }
  const memory = formatMibOrNull(headroom.memoryAvailableMib);
  if (memory !== null) {
    primaryParts.push(`${memory} memory free`);
  }
  const diskParts: string[] = [];
  const rootDisk = formatMibOrNull(headroom.rootDiskFreeMib);
  if (rootDisk !== null) {
    diskParts.push(`Root disk ${rootDisk} free`);
  }
  const nixStore = formatMibOrNull(headroom.nixStoreDiskFreeMib);
  if (nixStore !== null) {
    diskParts.push(`Nix store ${nixStore} free`);
  }
  const ownerSummary =
    headroom.ownerActive === null ? null : headroom.ownerActive ? "Owner active" : "Owner away";
  return {
    primary: primaryParts.length > 0 ? primaryParts.join(", ") : "No live headroom",
    diskSummary: diskParts.length > 0 ? diskParts.join(", ") : null,
    ownerSummary,
    reportedSummary: headroom.reportedAt !== null ? `Reported ${age}` : null,
    stale: false,
    known: primaryParts.length > 0,
  };
}

export function formatWorkerBudget(
  worker: Pick<WorkerView, "budgetLeasing" | "budget" | "supportsBudgetLeasing" | "ownerBudget">,
): string | null {
  if (worker.budget === null || worker.budget === undefined) {
    return null;
  }
  const parts: string[] = [];
  const cores = formatCoresPlain(worker.budget.coresMillicores);
  if (cores !== null) {
    parts.push(`up to ${cores}`);
  }
  const memory = formatMibOrNull(worker.budget.memoryMib);
  if (memory !== null) {
    parts.push(`${memory} memory`);
  }
  if (Number.isFinite(worker.budget.maxJobs) && worker.budget.maxJobs > 0) {
    parts.push(`max ${worker.budget.maxJobs} ${worker.budget.maxJobs === 1 ? "job" : "jobs"}`);
  }
  const floor = formatMibOrNull(worker.budget.memoryFloorMib);
  if (floor !== null) {
    parts.push(`${floor} floor`);
  }
  const summary = parts.join(", ");
  if (!worker.budgetLeasing) {
    return `Fixed slots (saved budget: ${summary})`;
  }
  if (worker.supportsBudgetLeasing === false) {
    return `Fixed slots, because this worker can't lease by budget (${summary})`;
  }
  switch (worker.ownerBudget) {
    case "away":
      return `Budget while owner is away: ${summary}`;
    case "present":
      return `Budget while owner is active: ${summary}`;
    case "suspended":
      return `Paused while owner is active (away budget: ${summary})`;
    case null:
    case undefined:
      return `Budget leasing active: ${summary}`;
  }
}

export function formatWorkerBudgetBadges(
  worker: Pick<
    WorkerView,
    | "status"
    | "budgetLeasing"
    | "budget"
    | "supportsBudgetLeasing"
    | "headroom"
    | "budgetReservation"
  >,
): WorkerBudgetBadge[] {
  if (
    worker.status === "offline" ||
    worker.status === "revoked" ||
    !worker.budgetLeasing ||
    worker.budget === null ||
    worker.budget === undefined ||
    worker.supportsBudgetLeasing === false
  ) {
    return [];
  }
  const headroom = worker.headroom;
  if (headroom === null || headroom === undefined) {
    return [{ tone: "warning", label: "Fallback: fixed slots (missing headroom)" }];
  }
  if (headroom.stale) {
    return [{ tone: "warning", label: "Fallback: fixed slots (stale headroom)" }];
  }
  if (headroom.coresFreeMillicores === null || headroom.memoryAvailableMib === null) {
    return [{ tone: "warning", label: "Fallback: fixed slots (missing headroom)" }];
  }
  const badges: WorkerBudgetBadge[] = [];
  if (headroom.memoryAvailableMib < worker.budget.memoryFloorMib) {
    badges.push({ tone: "warning", label: "Paused: below memory floor" });
  }
  const reservation = worker.budgetReservation;
  if (
    reservation !== null &&
    reservation !== undefined &&
    reservation.skips >= WORKER_BUDGET_RESERVATION_AFTER_SKIPS
  ) {
    badges.push({
      tone: "info",
      label: `Draining for job #${reservation.jobId} (${reservation.skips} skips)`,
    });
  }
  return badges;
}

export function formatWorkerBudgetLimit(
  limit: WorkerBudgetLimitView | null | undefined,
): string | null {
  if (limit === null || limit === undefined) {
    return null;
  }
  const cores = formatCoresPlain(limit.coresMillicores);
  const memory = formatMibOrNull(limit.memoryMib);
  if (cores === null || memory === null) {
    return null;
  }
  return `Largest budget its node can spare: ${cores}, ${memory} memory`;
}

export function formatNixDaemonMemory(
  memory: NixDaemonMemoryView | null | undefined,
): string | null {
  if (memory === null || memory === undefined) {
    return null;
  }
  const limit = formatMibOrNull(memory.limitMib);
  const room = formatMibOrNull(memory.roomMib);
  if (limit === null || room === null) {
    return null;
  }
  return `Its Nix daemon is limited to ${limit}, and builds share ${room} of it`;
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

export function isPairingTokenExpired(iso: string | null, now: Date = new Date()): boolean {
  if (iso === null) {
    return false;
  }
  const timestamp = new Date(iso).getTime();
  if (Number.isNaN(timestamp)) {
    return false;
  }
  return timestamp <= now.getTime();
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

export const DEFAULT_WORKER_SERVER_URL: WorkerServerUrl =
  `http://localhost:${DEFAULT_WORKER_GRPC_PORT}` as WorkerServerUrl;
export const DEFAULT_WORKER_STATE_DIR = "/var/lib/garimpo-worker";
export const DEFAULT_WORKER_TOKEN_FILE = "/etc/garimpo-worker/token";

const WORKER_GRPC_PORT_MIN = 1;
const WORKER_GRPC_PORT_MAX = 65535;
const HOSTNAME_SIZE_MAX = 253;
const IPV6_HOST_SIZE_MAX = 47;
const FLEET_SUMMARY_WORKERS_MAX = 500;
const HOSTNAME_PATTERN =
  /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?)*\.?$/;
const IPV6_HOST_PATTERN = /^\[[0-9a-f:]+\]$/;
const ABSOLUTE_PATH_PATTERN = /^\/[^\s\0]+$/;

export type WorkerServerUrl = string & { readonly __brand: "WorkerServerUrl" };

export type WorkerSetupPlatform = "cli" | "nixos" | "darwin";

export type WorkerSetupPlatformSpec<Id extends WorkerSetupPlatform = WorkerSetupPlatform> = {
  readonly id: Id;
  readonly label: string;
  readonly copyLabel: string;
};

export const WORKER_SETUP_PLATFORM_SPECS = {
  cli: { id: "cli", label: "CLI", copyLabel: "Copy command" },
  nixos: { id: "nixos", label: "NixOS", copyLabel: "Copy snippet" },
  darwin: { id: "darwin", label: "nix-darwin", copyLabel: "Copy snippet" },
} as const satisfies {
  readonly [Id in WorkerSetupPlatform]: WorkerSetupPlatformSpec<Id>;
};

export const WORKER_SETUP_PLATFORMS = [
  WORKER_SETUP_PLATFORM_SPECS.cli,
  WORKER_SETUP_PLATFORM_SPECS.nixos,
  WORKER_SETUP_PLATFORM_SPECS.darwin,
] as const;

export type WorkerServerUrlResolution =
  | { readonly url: WorkerServerUrl; readonly source: "configured" }
  | {
      readonly url: WorkerServerUrl;
      readonly source: "fallback";
      readonly rejectedReason: string | null;
    };

function assertValidOnboardingPreset(preset: OnboardingPreset): OnboardingPreset {
  switch (preset) {
    case "dedicated":
    case "workstation":
      return preset;
    default:
      return assertNever(preset, "OnboardingPreset");
  }
}

assertInvariant(
  Number.isInteger(DEFAULT_WORKER_GRPC_PORT) &&
    DEFAULT_WORKER_GRPC_PORT >= WORKER_GRPC_PORT_MIN &&
    DEFAULT_WORKER_GRPC_PORT <= WORKER_GRPC_PORT_MAX,
  "DEFAULT_WORKER_GRPC_PORT must be a valid TCP port",
);
assertInvariant(
  ABSOLUTE_PATH_PATTERN.test(DEFAULT_WORKER_STATE_DIR) &&
    ABSOLUTE_PATH_PATTERN.test(DEFAULT_WORKER_TOKEN_FILE),
  "default worker paths must be absolute without whitespace",
);
assertInvariant(
  parseWorkerServerUrl(DEFAULT_WORKER_SERVER_URL).ok,
  "DEFAULT_WORKER_SERVER_URL must satisfy parseWorkerServerUrl",
);
for (const option of PAIRING_TTL_OPTIONS) {
  const parsed = parsePairingTtlSeconds(option);
  assertInvariant(
    parsed.ok && parsed.value === PAIRING_TTL_OPTION_SECONDS[option],
    `PAIRING_TTL_OPTION_SECONDS mismatch for ${option}`,
  );
}
assertInvariant(
  WORKSTATION_OWNER_BUDGETS_DEFAULT.away.cores > 0 &&
    WORKSTATION_OWNER_BUDGETS_DEFAULT.away.memoryMiB > 0 &&
    WORKSTATION_OWNER_BUDGETS_DEFAULT.away.maxJobs > 0,
  "default away ownerBudget must be positive",
);
assertInvariant(
  WORKSTATION_OWNER_BUDGETS_DEFAULT.present.cores > 0 &&
    WORKSTATION_OWNER_BUDGETS_DEFAULT.present.memoryMiB > 0 &&
    WORKSTATION_OWNER_BUDGETS_DEFAULT.present.maxJobs > 0,
  "default present ownerBudget must be positive",
);
assertInvariant(
  WORKSTATION_OWNER_BUDGETS_DEFAULT.present.cores <= WORKSTATION_OWNER_BUDGETS_DEFAULT.away.cores &&
    WORKSTATION_OWNER_BUDGETS_DEFAULT.present.memoryMiB <=
      WORKSTATION_OWNER_BUDGETS_DEFAULT.away.memoryMiB &&
    WORKSTATION_OWNER_BUDGETS_DEFAULT.present.maxJobs <=
      WORKSTATION_OWNER_BUDGETS_DEFAULT.away.maxJobs,
  "default present ownerBudget must fit within away ownerBudget",
);

function isValidWorkerHost(hostname: string): boolean {
  if (hostname.length === 0) {
    return false;
  }
  if (hostname.startsWith("[")) {
    return (
      hostname.length <= IPV6_HOST_SIZE_MAX &&
      hostname.includes(":") &&
      IPV6_HOST_PATTERN.test(hostname)
    );
  }
  const withoutTrailingDot = hostname.endsWith(".") ? hostname.slice(0, -1) : hostname;
  if (withoutTrailingDot.length === 0 || withoutTrailingDot.length > HOSTNAME_SIZE_MAX) {
    return false;
  }
  return HOSTNAME_PATTERN.test(hostname);
}

export function parseWorkerServerUrl(raw: string): ParseResult<WorkerServerUrl> {
  if (typeof raw !== "string") {
    return { ok: false, problem: "Worker server URL must be a string." };
  }
  const trimmed = raw.trim();
  if (trimmed.length === 0) {
    return { ok: false, problem: "Worker server URL must not be empty." };
  }
  if (/\s/.test(trimmed)) {
    return { ok: false, problem: "Worker server URL must not contain whitespace." };
  }
  if (trimmed.includes("?") || trimmed.includes("#")) {
    return { ok: false, problem: "Worker server URL must not include a query or fragment." };
  }

  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return { ok: false, problem: "Worker server URL is not a valid URL." };
  }

  if (parsed.protocol !== "http:") {
    return { ok: false, problem: "Worker server URL must use plain http://." };
  }
  if (parsed.username !== "" || parsed.password !== "") {
    return { ok: false, problem: "Worker server URL must not include credentials." };
  }
  if (parsed.pathname !== "/") {
    return { ok: false, problem: "Worker server URL must not include a path." };
  }
  if (!isValidWorkerHost(parsed.hostname)) {
    return { ok: false, problem: "Worker server URL has an invalid hostname." };
  }
  if (parsed.port !== "") {
    const port = Number(parsed.port);
    if (!Number.isInteger(port) || port < WORKER_GRPC_PORT_MIN || port > WORKER_GRPC_PORT_MAX) {
      return { ok: false, problem: "Worker server URL port must be in 1..=65535." };
    }
  }

  const origin = parsed.origin;
  assertInvariant(
    origin.startsWith("http://") && !/\s/.test(origin),
    "validated worker server URL must be a whitespace-free http:// origin",
  );
  return { ok: true, value: origin as WorkerServerUrl };
}

function fallbackWorkerServerUrl(requestUrl: URL): WorkerServerUrl {
  const host = requestUrl.hostname.trim().toLowerCase();
  if (!isValidWorkerHost(host)) {
    return DEFAULT_WORKER_SERVER_URL;
  }
  const candidate = `http://${host}:${DEFAULT_WORKER_GRPC_PORT}`;
  const parsed = parseWorkerServerUrl(candidate);
  assertInvariant(parsed.ok, `fallback worker server URL failed invariant: ${candidate}`);
  return parsed.value;
}

export function resolveWorkerServerUrlWithStatus(
  configuredUrl: string | undefined,
  requestUrl: URL,
): WorkerServerUrlResolution {
  assertInvariant(requestUrl instanceof URL, "requestUrl must be a URL instance");
  if (configuredUrl === undefined) {
    return {
      url: fallbackWorkerServerUrl(requestUrl),
      source: "fallback",
      rejectedReason: null,
    };
  }
  const trimmed = configuredUrl.trim();
  if (trimmed.length === 0) {
    return {
      url: fallbackWorkerServerUrl(requestUrl),
      source: "fallback",
      rejectedReason: null,
    };
  }
  const parsed = parseWorkerServerUrl(trimmed);
  if (parsed.ok) {
    return { url: parsed.value, source: "configured" };
  }
  return {
    url: fallbackWorkerServerUrl(requestUrl),
    source: "fallback",
    rejectedReason: parsed.problem,
  };
}

export function resolveWorkerServerUrl(
  configuredUrl: string | undefined,
  requestUrl: URL,
): WorkerServerUrl {
  return resolveWorkerServerUrlWithStatus(configuredUrl, requestUrl).url;
}

function assertValidMachineName(machineName: string): string {
  const parsed = parseMachineName(machineName);
  assertInvariant(
    parsed.ok && parsed.value === machineName,
    `machineName must be a canonical worker name: ${JSON.stringify(machineName)}`,
  );
  return parsed.value;
}

function assertValidWorkerServerUrl(workerServerUrl: string): WorkerServerUrl {
  const parsed = parseWorkerServerUrl(workerServerUrl);
  assertInvariant(
    parsed.ok && parsed.value === workerServerUrl,
    `workerServerUrl must be a canonical http:// origin: ${JSON.stringify(workerServerUrl)}`,
  );
  return parsed.value;
}

function formatShellUrlArg(workerServerUrl: WorkerServerUrl): string {
  return workerServerUrl.includes("[") ? `'${workerServerUrl}'` : workerServerUrl;
}

export function hasDeployLabel(labels: readonly string[]): boolean {
  return labels.includes(DEPLOY_WORKER_LABEL);
}

export function pairingWorkerMode(rawLabels: string): PairingWorkerMode {
  const labels = rawLabels.split(",").map((part) => part.trim());
  return hasDeployLabel(labels) ? "deploy" : "standard";
}

export function applyDeployLabel(raw: string, enabled: boolean): string {
  const items = raw
    .split(",")
    .map((part) => part.trim())
    .filter((part) => part.length > 0);
  if (enabled) {
    if (items.includes(DEPLOY_WORKER_LABEL)) {
      return items.join(", ");
    }
    return [DEPLOY_WORKER_LABEL, ...items].join(", ");
  }
  return items.filter((item) => item !== DEPLOY_WORKER_LABEL).join(", ");
}

function assertValidLabels(labels: readonly string[]): readonly string[] {
  assertInvariant(
    labels.length <= LABELS_COUNT_MAX,
    `labels count ${labels.length} exceeds bound ${LABELS_COUNT_MAX}`,
  );
  const seen = new Set<string>();
  for (const label of labels) {
    assertInvariant(
      label.length > 0 && label.length <= LABEL_SIZE_MAX && LABEL_PATTERN.test(label),
      `label must be a canonical worker label: ${JSON.stringify(label)}`,
    );
    assertInvariant(!seen.has(label), `duplicate worker label: ${JSON.stringify(label)}`);
    seen.add(label);
  }
  return labels;
}

export function buildWorkerCliSnippet(
  machineName: string,
  workerServerUrl: string,
  labels: readonly string[] = [],
): string {
  const name = assertValidMachineName(machineName);
  const url = assertValidWorkerServerUrl(workerServerUrl);
  const validLabels = assertValidLabels(labels);
  const labelFlags = validLabels.map((label) => `--label ${label}`).join(" ");
  const parts = [
    `garimpo-worker run --name ${name} --server ${formatShellUrlArg(url)}`,
    ...(labelFlags.length > 0 ? [labelFlags] : []),
    `--state-dir ${DEFAULT_WORKER_STATE_DIR} --token-file ${DEFAULT_WORKER_TOKEN_FILE}`,
  ];
  const snippet = parts.join(" ");
  assertInvariant(!snippet.includes("\n"), "CLI snippet must be a single line");
  return snippet;
}

function formatNixLabelsLine(labels: readonly string[]): string | null {
  if (labels.length === 0) {
    return null;
  }
  return `  labels = [ ${labels.map((label) => `"${label}"`).join(" ")} ];`;
}

function assertValidWorkerOwner(owner: string): WorkerOwner {
  const parsed = parseWorkerOwner(owner);
  assertInvariant(
    parsed.ok && parsed.value === owner,
    `owner must be a canonical Unix user name: ${JSON.stringify(owner)}`,
  );
  return parsed.value;
}

function formatNixWorkstationLines(
  options: NixWorkstationOptions | undefined,
  labels: readonly string[],
  allowBatch: boolean,
): string[] {
  if (options === undefined) {
    return [];
  }
  const lines: string[] = [];
  if (options.owner !== undefined && options.owner !== null) {
    const owner = assertValidWorkerOwner(options.owner);
    lines.push(`  owner = "${owner}";`);
  }
  const budgetMode: NixWorkstationBudgetMode = options.budgetMode ?? "none";
  if (budgetMode !== "none") {
    assertInvariant(
      !hasDeployLabel(labels),
      "deploy workers cannot use ownerBudgets or batch.enable",
    );
  }
  const { away, present } = WORKSTATION_OWNER_BUDGETS_DEFAULT;
  switch (budgetMode) {
    case "none":
      break;
    case "budgets":
    case "budgets-and-batch":
      lines.push(
        "  ownerBudgets = {",
        "    away = {",
        `      cores = ${away.cores};`,
        `      memoryMiB = ${away.memoryMiB};`,
        `      maxJobs = ${away.maxJobs};`,
        "    };",
        "    present = {",
        `      cores = ${present.cores};`,
        `      memoryMiB = ${present.memoryMiB};`,
        `      maxJobs = ${present.maxJobs};`,
        "    };",
        "  };",
      );
      if (budgetMode === "budgets-and-batch") {
        assertInvariant(allowBatch, "batch.enable is supported only on NixOS workers");
        lines.push("  batch.enable = true;");
      }
      break;
    default:
      assertNever(budgetMode, "NixWorkstationBudgetMode");
  }
  return lines;
}

export function buildWorkerNixosSnippet(
  machineName: string,
  workerServerUrl: string,
  preset: OnboardingPreset = "dedicated",
  labels: readonly string[] = [],
  options?: NixWorkstationOptions,
): string {
  const name = assertValidMachineName(machineName);
  const url = assertValidWorkerServerUrl(workerServerUrl);
  const validPreset = assertValidOnboardingPreset(preset);
  const validLabels = assertValidLabels(labels);
  if (validPreset !== "workstation") {
    assertInvariant(options === undefined, 'workstation options require preset "workstation"');
  }
  const labelsLine = formatNixLabelsLine(validLabels);
  const workstationLines = formatNixWorkstationLines(options, validLabels, true);
  const lines = [
    "services.garimpo-worker = {",
    "  enable = true;",
    `  name = "${name}";`,
    `  preset = "${validPreset}";`,
    ...(labelsLine !== null ? [labelsLine] : []),
    `  serverUrl = "${url}";`,
    "  tokenFile = config.sops.secrets.garimpo_worker_token.path;",
    ...workstationLines,
    "};",
  ];
  return lines.join("\n");
}

export function buildWorkerDarwinSnippet(
  machineName: string,
  workerServerUrl: string,
  preset: OnboardingPreset = "dedicated",
  labels: readonly string[] = [],
  options?: DarwinWorkstationOptions,
): string {
  const name = assertValidMachineName(machineName);
  const url = assertValidWorkerServerUrl(workerServerUrl);
  const validPreset = assertValidOnboardingPreset(preset);
  const validLabels = assertValidLabels(labels);
  if (validPreset !== "workstation") {
    assertInvariant(options === undefined, 'workstation options require preset "workstation"');
  }
  const labelsLine = formatNixLabelsLine(validLabels);
  const nixOptions: NixWorkstationOptions | undefined =
    options === undefined
      ? undefined
      : {
          owner: options.owner,
          budgetMode: options.useOwnerBudgets ? "budgets" : "none",
        };
  const workstationLines = formatNixWorkstationLines(nixOptions, validLabels, false);
  const lines = [
    "services.garimpo-worker = {",
    "  enable = true;",
    `  name = "${name}";`,
    `  preset = "${validPreset}";`,
  ];
  if (validPreset === "dedicated") {
    lines.push("  user = config.system.primaryUser;");
  }
  if (labelsLine !== null) {
    lines.push(labelsLine);
  }
  lines.push(`  serverUrl = "${url}";`);
  lines.push(`  tokenFile = "${DEFAULT_WORKER_TOKEN_FILE}";`);
  lines.push(...workstationLines);
  lines.push("};");
  return lines.join("\n");
}

export function buildWorkerSetupSnippets(
  machineName: string,
  workerServerUrl: string,
  preset: OnboardingPreset = "dedicated",
  labels: readonly string[] = [],
  options?: NixWorkstationOptions,
): Record<WorkerSetupPlatform, string> {
  const name = assertValidMachineName(machineName);
  const url = assertValidWorkerServerUrl(workerServerUrl);
  const validPreset = assertValidOnboardingPreset(preset);
  const validLabels = assertValidLabels(labels);
  if (validPreset !== "workstation") {
    assertInvariant(options === undefined, 'workstation options require preset "workstation"');
  }
  const darwinOptions: DarwinWorkstationOptions | undefined =
    options === undefined
      ? undefined
      : {
          owner: options.owner,
          useOwnerBudgets: options.budgetMode !== undefined && options.budgetMode !== "none",
        };
  return {
    cli: buildWorkerCliSnippet(name, url, validLabels),
    nixos: buildWorkerNixosSnippet(name, url, validPreset, validLabels, options),
    darwin: buildWorkerDarwinSnippet(name, url, validPreset, validLabels, darwinOptions),
  };
}

export function isHttpsServerUrl(value: string): boolean {
  assertInvariant(typeof value === "string", "server URL must be a string");
  return /^https:\/\//i.test(value.trim());
}

export function buildSopsTokenCommand(machineName: string): string {
  const name = assertValidMachineName(machineName);
  const command = `sops --set '["garimpo_worker_token"] "<paste-token>"' secrets/${name}.yaml`;
  assertInvariant(!command.includes("\n"), "sops command must be a single line");
  return command;
}

export function effectiveBlockedCiSlots(
  worker: Pick<WorkerView, "status" | "maxConcurrency" | "blockedCiSlots">,
): number {
  if (worker.status !== "online" && worker.status !== "draining") {
    return 0;
  }
  const raw = worker.blockedCiSlots ?? 0;
  if (!Number.isSafeInteger(raw) || raw <= 0) {
    return 0;
  }
  const maxBlocked = Math.max(0, worker.maxConcurrency - 1);
  return Math.min(raw, maxBlocked);
}

export function canManageWorker(worker: Pick<WorkerView, "status">): boolean {
  return (
    worker.status === "online" ||
    worker.status === "gated" ||
    worker.status === "offline" ||
    worker.status === "draining"
  );
}

export function nextRevokeFocusTargetId(
  workersBefore: readonly Pick<WorkerView, "id" | "status">[],
  workersAfter: readonly Pick<WorkerView, "id" | "status">[],
  revokedWorkerId: string,
): string {
  const surviving = new Set<string>();
  for (const worker of workersAfter) {
    if (worker.id !== revokedWorkerId && canManageWorker(worker)) {
      surviving.add(worker.id);
    }
  }

  const revokedIndex = workersBefore.findIndex((worker) => worker.id === revokedWorkerId);
  if (revokedIndex >= 0) {
    for (let index = revokedIndex + 1; index < workersBefore.length; index += 1) {
      const candidate = workersBefore[index];
      if (surviving.has(candidate.id)) {
        return `edit-btn-${candidate.id}`;
      }
    }
    for (let index = revokedIndex - 1; index >= 0; index -= 1) {
      const candidate = workersBefore[index];
      if (surviving.has(candidate.id)) {
        return `edit-btn-${candidate.id}`;
      }
    }
  }

  for (const worker of workersAfter) {
    if (surviving.has(worker.id)) {
      return `edit-btn-${worker.id}`;
    }
  }

  return "toggle-pairing-btn";
}

export function workerScheduleHref(workerName: string): string {
  return `/schedule?machine=${encodeURIComponent(workerName)}`;
}

export function formatBlockedCiSlots(
  worker: Pick<WorkerView, "status" | "maxConcurrency" | "blockedCiSlots" | "blockedCiSlotsBy">,
): string | null {
  const blocked = effectiveBlockedCiSlots(worker);
  if (blocked <= 0) {
    return null;
  }
  const holder = worker.blockedCiSlotsBy?.trim() || "batch job";
  return `${blocked} of ${worker.maxConcurrency} CI slots held by ${holder}`;
}

export function summarizeFleet(workers: readonly WorkerView[]): FleetSummary {
  assertInvariant(
    workers.length <= FLEET_SUMMARY_WORKERS_MAX,
    `workers count ${workers.length} exceeds bound ${FLEET_SUMMARY_WORKERS_MAX}`,
  );
  let online = 0;
  let gated = 0;
  let draining = 0;
  let paused = 0;
  let offline = 0;
  let deployWorkers = 0;
  let totalSlots = 0;
  let readySlots = 0;

  for (const worker of workers) {
    assertInvariant(
      Number.isSafeInteger(worker.maxConcurrency) && worker.maxConcurrency >= 0,
      `worker.maxConcurrency must be a non-negative integer: ${String(worker.maxConcurrency)}`,
    );
    switch (worker.status) {
      case "online":
        online += 1;
        if (worker.paused) {
          paused += 1;
        }
        if (worker.os.trim().toLowerCase() === "linux" && hasDeployLabel(worker.labels)) {
          deployWorkers += 1;
        }
        totalSlots += worker.maxConcurrency;
        if (!worker.paused && worker.acceptingWork) {
          readySlots += Math.max(0, worker.maxConcurrency - effectiveBlockedCiSlots(worker));
        }
        break;
      case "gated":
        gated += 1;
        if (worker.paused) {
          paused += 1;
        }
        totalSlots += worker.maxConcurrency;
        break;
      case "draining":
        draining += 1;
        if (worker.paused) {
          paused += 1;
        }
        totalSlots += worker.maxConcurrency;
        break;
      case "offline":
        offline += 1;
        if (worker.paused) {
          paused += 1;
        }
        totalSlots += worker.maxConcurrency;
        break;
      case "revoked":
      case "unknown":
        break;
      default:
        assertNever(worker.status, "WorkerStatusName");
    }
  }

  assertInvariant(deployWorkers <= online, "deployWorkers must not exceed online");
  assertInvariant(readySlots <= totalSlots, "readySlots must not exceed totalSlots");
  assertInvariant(
    online + gated + draining + offline <= workers.length,
    "active status counts must not exceed worker count",
  );
  return { online, gated, draining, paused, offline, deployWorkers, totalSlots, readySlots };
}

export type CacheMachineView = {
  id: string;
  name: string;
  publicKey: string;
  keyName: string;
  registeredAt: string;
  revokedAt: string | null;
};

export type CacheMachineInventoryView = {
  machines: CacheMachineView[];
  machinesMax: number;
  usedBytes: string;
  maxBytes: string;
};

export type CacheMachinesLoadState =
  { kind: "loaded"; inventory: CacheMachineInventoryView } | { kind: "error"; problem: string };

export type CacheMachineSummary = {
  active: number;
  revoked: number;
};

const BYTES_KIB = 1024;
const BYTES_MIB = BYTES_KIB * 1024;
const BYTES_GIB = BYTES_MIB * 1024;
const BYTES_TIB = BYTES_GIB * 1024;

function formatByteUnit(value: number, divisor: number, unit: string): string {
  const scaled = value / divisor;
  const fixed = scaled.toFixed(1);
  return `${fixed.endsWith(".0") ? fixed.slice(0, -2) : fixed} ${unit}`;
}

export function formatBytes(bytes: number | string): string {
  if (typeof bytes === "string" && bytes.trim().length === 0) {
    return "—";
  }
  const value = typeof bytes === "string" ? Number(bytes) : bytes;
  if (!Number.isFinite(value) || value < 0) {
    return "—";
  }
  if (value >= BYTES_TIB) {
    return formatByteUnit(value, BYTES_TIB, "TiB");
  }
  if (value >= BYTES_GIB) {
    return formatByteUnit(value, BYTES_GIB, "GiB");
  }
  if (value >= BYTES_MIB) {
    return formatByteUnit(value, BYTES_MIB, "MiB");
  }
  if (value >= BYTES_KIB) {
    return formatByteUnit(value, BYTES_KIB, "KiB");
  }
  return `${Math.round(value)} B`;
}

const MACHINE_KEY_NAME_PATTERN = /^[A-Za-z0-9._-]{1,128}$/;
const MACHINE_KEY_MATERIAL_PATTERN = /^[A-Za-z0-9+/]{42}[AEIMQUYcgkosw048]=$/;

function assertValidMachineKeyName(keyName: string): string {
  assertInvariant(
    MACHINE_KEY_NAME_PATTERN.test(keyName),
    `keyName must hold only letters, digits, '.', '_' and '-': ${JSON.stringify(keyName)}`,
  );
  return keyName;
}

export function parseMachineKey(publicKey: string): { keyName: string; material: string } {
  const separator = publicKey.indexOf(":");
  assertInvariant(separator > 0, `publicKey has no key name: ${JSON.stringify(publicKey)}`);
  const keyName = assertValidMachineKeyName(publicKey.slice(0, separator));
  const material = publicKey.slice(separator + 1);
  assertInvariant(
    MACHINE_KEY_MATERIAL_PATTERN.test(material),
    `publicKey must end in a base64 Ed25519 key: ${JSON.stringify(publicKey)}`,
  );
  return { keyName, material };
}

export function formatPublicKeyPreview(publicKey: string): string {
  const { keyName, material } = parseMachineKey(publicKey);
  return `${keyName}:${material.slice(0, 6)}…${material.slice(-4)}`;
}

export function summarizeCacheMachines(machines: readonly CacheMachineView[]): CacheMachineSummary {
  const active = machines.filter((machine) => machine.revokedAt === null).length;
  return { active, revoked: machines.length - active };
}

export const PUBLISHER_EXAMPLE_MACHINE_NAME = "desktop-linux";
export const PUBLISHER_EXAMPLE_KEY_NAME = "desktop-1";

function publisherSecretPath(keyName: string): string {
  return `/etc/nix/${assertValidMachineKeyName(keyName)}.secret`;
}

export function buildPublisherKeygenCommands(keyName: string): string {
  const secretPath = publisherSecretPath(keyName);
  return [
    `install -m 600 /dev/null ${secretPath}`,
    `nix key generate-secret --key-name ${keyName} > ${secretPath}`,
    `nix key convert-secret-to-public < ${secretPath}`,
  ].join("\n");
}

export function buildPublisherDaemonConfig(keyName: string): string {
  return [
    `secret-key-files = ${publisherSecretPath(keyName)}`,
    "trusted-users = root",
    "sandbox = true",
  ].join("\n");
}

export function buildPublisherRegisterCommand(machineName: string, keyName: string): string {
  const name = assertValidMachineName(machineName);
  const key = assertValidMachineKeyName(keyName);
  return `garimpo admin cache machine add ${name} "${key}:<public-key>"`;
}

export function buildPublisherPublishCommand(machineName: string, workerServerUrl: string): string {
  const name = assertValidMachineName(machineName);
  const url = assertValidWorkerServerUrl(workerServerUrl);
  return `garimpo-worker publish --server ${formatShellUrlArg(url)} --machine ${name}`;
}

export function buildPublisherRevokeCommand(machineName: string): string {
  const name = assertValidMachineName(machineName);
  return `garimpo admin cache machine revoke ${name}`;
}

export function buildRevokedPublisherCleanupCommand(keyName: string): string {
  const key = assertValidMachineKeyName(keyName);
  return (
    "nix path-info --all --json | " +
    "jq -r 'to_entries[] | select(any(.value.signatures[]?; " +
    `startswith("${key}:"))) | .key' | ` +
    "xargs -r nix-store --query --referrers-closure | sort -u | xargs -r nix-store --delete"
  );
}
