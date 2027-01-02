import type { ActionResult } from "$app/forms";
import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";
import type { GuardedEnhanceUpdateOptions } from "$lib/form-submit";
import { formatDuration } from "$lib/format";
import { assertInvariant, assertNever } from "$lib/invariant";
import { isStrictUuid as isValidUuid } from "$lib/uuid";

export { isValidUuid };

export type CrashFilterTab = "unacknowledged" | "acknowledged";
export type CrashKindName = "panic" | "asan" | "oom" | "timeout" | "leak" | "slow_unit" | "crash";
export type AcknowledgeStateKind = "idle" | "confirming" | "submitting";
export type CrashAckElementPart = "trigger" | "confirm" | "prompt" | "cancel";
export type CrashListFilters = {
  readonly target: string;
  readonly kind: string;
};

export type CrashPayloadPreviewView = {
  hexDump: string;
  base64: string;
  shownBytes: number;
};

export type FuzzMetricsView = {
  crashesFound: number;
  executions: number | null;
  execsPerSec: number | null;
  coverageEdges: number | null;
  features: number | null;
  corpusFiles: number | null;
  corpusTotalBytes: number | null;
  peakRssMb: number | null;
};

export type PreviousFuzzRunView = {
  runId: string;
  jobId: string;
  state: string;
  finishedAt: string | null;
  metrics: FuzzMetricsView;
};

export type FuzzJobCrashRefView = {
  artifactPublicId: string;
  signature: string;
  kind: CrashKindName;
  filename: string;
  sizeBytes: number;
  sha256Hex: string;
  errorSummary: string | null;
  acknowledgedAt: string | null;
  createdAt: string | null;
};

export type FuzzJobSummaryView = {
  jobId: string;
  jobPublicId: string;
  jobName: string;
  targetName: string;
  state: string;
  metrics: FuzzMetricsView;
  previous: PreviousFuzzRunView | null;
  crashes: FuzzJobCrashRefView[];
};

export type TargetLastRunView = {
  runId: string;
  runPublicId: string;
  jobId: string;
  jobPublicId: string;
  headSha: string;
  state: string;
  createdAt: string | null;
  startedAt: string | null;
  finishedAt: string | null;
  metrics: FuzzMetricsView;
  previous: PreviousFuzzRunView | null;
};

export type TargetAdmissibilityView =
  { status: "admissible" | "unknown" } | { status: "inadmissible"; reason: string };

export type FuzzTargetSummaryView = {
  publicId: string;
  name: string;
  enabled: boolean;
  cpuMillicores: number;
  memoryMib: number;
  defaultDurationSeconds: number;
  admissibility: TargetAdmissibilityView | null;
  lastRun: TargetLastRunView | null;
};

export type CrashGroupView = {
  signature: string;
  targetName: string;
  kind: CrashKindName;
  latestArtifactPublicId: string;
  latestRunId: string;
  latestJobId: string;
  latestCommitSha: string;
  filename: string;
  sizeBytes: number;
  sha256Hex: string;
  errorSummary: string | null;
  occurrenceCount: number;
  firstSeenAt: string | null;
  lastSeenAt: string | null;
  acknowledgedAt: string | null;
};

export type ProjectHeaderView = {
  id: string;
  publicId: string;
  slug: string;
  repository: string;
  defaultBranch: string;
  visibility: "public" | "private";
  mode: "gate" | "shadow";
  enabled: boolean;
  appVisible: boolean;
  managedInGit: boolean;
  holdBotPullRequests: boolean;
  configSyncError: string | null;
  configSyncErrorAt: string | null;
  badgeToken: string | null;
};

export type ProjectFuzzingView = {
  project: ProjectHeaderView;
  targets: FuzzTargetSummaryView[];
  unacknowledgedCrashes: CrashGroupView[];
  acknowledgedCrashes: CrashGroupView[];
};

export type ProjectFuzzingSummaryView = {
  project: ProjectHeaderView;
  fuzzTargetCount: number;
  unacknowledgedCrashCount: number;
};

export type CrashOccurrenceView = {
  artifactPublicId: string;
  runId: string;
  jobId: string;
  commitSha: string;
  acknowledgedAt: string | null;
  createdAt: string | null;
};

export type CrashReportView = {
  project: ProjectHeaderView;
  artifactPublicId: string;
  relativePath: string;
  sizeBytes: number;
  acknowledgedAt: string | null;
  createdAt: string | null;
  runId: string;
  runPublicId: string;
  jobId: string;
  jobPublicId: string;
  targetName: string;
  commitSha: string;
  commitUrl: string;
  kind: CrashKindName;
  filename: string;
  sha256Hex: string;
  signature: string;
  errorSummary: string | null;
  stackLines: string[];
  reproducerCommand: string;
  inlineReproducerScript: string | null;
  regressionTest: string;
  payloadPreview: CrashPayloadPreviewView | null;
  groupAcknowledgedAt: string | null;
  occurrences: CrashOccurrenceView[];
  totalOccurrenceCount: number;
};

export type MetricDeltaKind = "count" | "bytes" | "crashes" | "files";
export type MetricDeltaTone = "positive" | "negative" | "neutral";

export type MetricDelta = {
  text: string;
  tone: MetricDeltaTone;
};

const SLUG_PATTERN = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const SLUG_MAX_LEN = 64;
const FILENAME_MAX_LEN = 255;

export function isValidProjectSlug(raw: string): boolean {
  return raw.length > 0 && raw.length <= SLUG_MAX_LEN && SLUG_PATTERN.test(raw);
}

export function parseCrashFilterTab(raw: string | null | undefined): CrashFilterTab {
  if (raw !== null && raw !== undefined && raw.trim().toLowerCase() === "acknowledged") {
    return "acknowledged";
  }
  return "unacknowledged";
}

export function parseCrashListFilters(
  searchParams: Pick<URLSearchParams, "get">,
): CrashListFilters {
  assertInvariant(typeof searchParams.get === "function", "searchParams must implement get");
  const target = searchParams.get("target")?.trim() ?? "";
  const kind = (searchParams.get("kind")?.trim() ?? "").toLowerCase();
  assertInvariant(target === target.trim(), "parsed target filter must be trimmed");
  assertInvariant(kind === kind.trim().toLowerCase(), "parsed kind filter must be normalized");
  return { target, kind };
}

export function buildFuzzingHref(
  slug: string,
  options: {
    crashes?: CrashFilterTab;
    target?: string;
    kind?: string;
  } = {},
): string {
  assertInvariant(isValidProjectSlug(slug), `invalid project slug for fuzzing href: ${slug}`);
  const params = new URLSearchParams();
  if (options.crashes !== undefined) {
    assertInvariant(
      options.crashes === "unacknowledged" || options.crashes === "acknowledged",
      `unexpected crash filter tab: ${String(options.crashes)}`,
    );
    params.set("crashes", options.crashes);
  }
  const target = options.target?.trim() ?? "";
  if (target.length > 0) {
    params.set("target", target);
  }
  const kind = (options.kind?.trim() ?? "").toLowerCase();
  if (kind.length > 0) {
    params.set("kind", kind);
  }
  const query = params.toString();
  const basePath = `/projects/${slug}/fuzzing`;
  const href = query.length > 0 ? `${basePath}?${query}` : basePath;
  assertInvariant(href.startsWith(basePath), "fuzzing href must stay under project fuzzing path");
  return href;
}

export function buildFuzzingFilterUrl(
  currentUrl: Pick<URL, "href">,
  filters: CrashListFilters,
): URL {
  assertInvariant(
    typeof currentUrl.href === "string" && currentUrl.href.length > 0,
    "currentUrl.href must be non-empty",
  );
  const next = new URL(currentUrl.href);
  const target = filters.target.trim();
  const kind = filters.kind.trim().toLowerCase();
  if (target.length > 0) {
    next.searchParams.set("target", target);
  } else {
    next.searchParams.delete("target");
  }
  if (kind.length > 0) {
    next.searchParams.set("kind", kind);
  } else {
    next.searchParams.delete("kind");
  }
  assertInvariant(
    (next.searchParams.get("target") ?? "") === target,
    "synced URL target parameter must match filter",
  );
  assertInvariant(
    (next.searchParams.get("kind") ?? "") === kind,
    "synced URL kind parameter must match filter",
  );
  return next;
}

export async function applyCrashAcknowledgement(input: {
  result: ActionResult;
  isCurrent: () => boolean;
  refreshAll: () => Promise<void>;
  update: (options: GuardedEnhanceUpdateOptions) => Promise<void>;
  finish: () => void;
}): Promise<void> {
  if (!input.isCurrent()) {
    return;
  }
  try {
    if (input.result.type === "success") {
      await input.refreshAll();
      if (!input.isCurrent()) {
        return;
      }
    }
    await input.update({ navigate: false, refreshAll: false });
  } finally {
    if (input.isCurrent()) {
      input.finish();
    }
  }
}

export function shouldDismissAcknowledgeConfirmOnEscape(input: {
  ackState: AcknowledgeStateKind;
  key: string;
  isComposing: boolean;
  defaultPrevented: boolean;
  externalDialogOpen: boolean;
}): boolean {
  assertInvariant(typeof input.key === "string", "key must be a string");
  assertInvariant(typeof input.isComposing === "boolean", "isComposing must be a boolean");
  if (input.key !== "Escape") {
    return false;
  }
  if (input.isComposing || input.defaultPrevented || input.externalDialogOpen) {
    return false;
  }
  switch (input.ackState) {
    case "confirming":
      return true;
    case "idle":
    case "submitting":
      return false;
    default:
      return assertNever(input.ackState, "AcknowledgeStateKind");
  }
}

export function formatTargetCpu(cpuMillicores: number | null): string {
  if (cpuMillicores === null || !Number.isFinite(cpuMillicores) || cpuMillicores < 0) {
    return "—";
  }
  const normalizedMillicores = cpuMillicores === 0 ? 0 : cpuMillicores;
  const cores = (normalizedMillicores / 1000).toLocaleString("en-US", {
    maximumFractionDigits: 3,
    useGrouping: false,
  });
  const formatted = `${cores} CPU`;
  assertInvariant(!formatted.startsWith("-"), `formatted CPU must not be negative: ${formatted}`);
  assertInvariant(formatted.endsWith(" CPU"), `formatted CPU must include unit: ${formatted}`);
  return formatted;
}

export function formatTargetMemory(memoryMib: number | null): string {
  if (memoryMib === null || !Number.isFinite(memoryMib) || memoryMib < 0) {
    return "—";
  }
  const roundedMib = Math.round(memoryMib);
  const normalizedMib = roundedMib === 0 ? 0 : roundedMib;
  let formatted: string;
  if (normalizedMib >= 1024) {
    const gib = (normalizedMib / 1024).toLocaleString("en-US", {
      maximumFractionDigits: 1,
      useGrouping: false,
    });
    formatted = `${gib} GiB`;
  } else {
    formatted = `${normalizedMib} MiB`;
  }
  assertInvariant(
    !formatted.startsWith("-"),
    `formatted memory must not be negative: ${formatted}`,
  );
  assertInvariant(
    formatted.endsWith(" GiB") || formatted.endsWith(" MiB"),
    `formatted memory must include unit: ${formatted}`,
  );
  return formatted;
}

export function formatTargetResources(
  target: Pick<FuzzTargetSummaryView, "cpuMillicores" | "memoryMib" | "defaultDurationSeconds">,
): string {
  const formatted =
    `${formatTargetCpu(target.cpuMillicores)} · ` +
    `${formatTargetMemory(target.memoryMib)} · ` +
    `${formatDuration(target.defaultDurationSeconds)}`;
  assertInvariant(
    formatted.includes(" · "),
    "formatted target resources must join all resource segments",
  );
  return formatted;
}

export function sanitizeDownloadFilename(raw: string): string {
  const base = raw.split(/[\\/]/).pop() ?? "";
  let clean = "";
  for (let i = 0; i < base.length && clean.length < FILENAME_MAX_LEN; i += 1) {
    const code = base.charCodeAt(i);
    const ch = base[i];
    if (code >= 0x20 && code <= 0x7e && ch !== '"' && ch !== ";" && ch !== "\\" && ch !== "/") {
      clean += ch;
    } else {
      clean += "_";
    }
  }
  const trimmed = clean.trim();
  if (trimmed.length === 0 || trimmed === "." || trimmed === "..") {
    return "crash-input.bin";
  }
  return trimmed;
}

export function formatBytes(bytes: number | null): string {
  if (bytes === null || !Number.isFinite(bytes) || bytes < 0) {
    return "—";
  }
  if (bytes < 1024) {
    return `${Math.round(bytes)} B`;
  }
  const kib = bytes / 1024;
  if (kib < 1024) {
    return `${kib >= 100 ? kib.toFixed(0) : kib.toFixed(1)} KiB`;
  }
  const mib = kib / 1024;
  if (mib < 1024) {
    return `${mib >= 100 ? mib.toFixed(0) : mib.toFixed(1)} MiB`;
  }
  const gib = mib / 1024;
  return `${gib.toFixed(2)} GiB`;
}

export function formatCount(value: number | null): string {
  if (value === null || !Number.isFinite(value)) {
    return "—";
  }
  return Math.round(value).toLocaleString("en-US");
}

export function formatCompactCount(value: number | null): string {
  if (value === null || !Number.isFinite(value)) {
    return "—";
  }
  const abs = Math.abs(value);
  if (abs >= 1_000_000_000) {
    return `${(value / 1_000_000_000).toFixed(2)}B`;
  }
  if (abs >= 1_000_000) {
    return `${(value / 1_000_000).toFixed(2)}M`;
  }
  if (abs >= 10_000) {
    return `${(value / 1_000).toFixed(1)}K`;
  }
  return Math.round(value).toLocaleString("en-US");
}

export function formatMetricDelta(
  current: number | null,
  previous: number | null,
  kind: MetricDeltaKind,
): MetricDelta | null {
  if (current === null || previous === null) {
    return null;
  }
  if (!Number.isFinite(current) || !Number.isFinite(previous)) {
    return null;
  }
  const diff = current - previous;
  if (diff === 0) {
    return { text: "no change", tone: "neutral" };
  }
  const sign = diff > 0 ? "+" : "−";
  const abs = Math.abs(diff);
  let formatted: string;
  if (kind === "bytes") {
    formatted = formatBytes(abs);
  } else if (kind === "files") {
    const unit = abs === 1 ? "file" : "files";
    formatted = `${formatCompactCount(abs)} ${unit}`;
  } else {
    formatted = formatCompactCount(abs);
  }
  let tone: MetricDeltaTone;
  if (kind === "crashes") {
    tone = diff > 0 ? "negative" : "positive";
  } else {
    tone = diff > 0 ? "positive" : "negative";
  }
  return { text: `${sign}${formatted}`, tone };
}

export function deltaToneClass(tone: MetricDeltaTone): string {
  switch (tone) {
    case "positive":
      return "text-status-ok-text";
    case "negative":
      return "text-status-error-text";
    case "neutral":
      return "text-fg-muted";
  }
}

const crashToneClasses = {
  error: "border-status-error-border bg-status-error-bg text-status-error-text",
  warning: "border-status-warning-border bg-status-warning-bg text-status-warning-text",
  info: "border-status-info-border bg-status-info-bg text-status-info-text",
} satisfies Partial<Record<StatusTone, string>>;

export function crashKindStatusTone(kind: CrashKindName): keyof typeof crashToneClasses {
  switch (kind) {
    case "panic":
    case "asan":
    case "crash":
      return "error";
    case "oom":
    case "timeout":
    case "leak":
      return "warning";
    case "slow_unit":
      return "info";
    default:
      return assertNever(kind, "CrashKindName");
  }
}

export function crashKindTone(kind: CrashKindName): string {
  return crashToneClasses[crashKindStatusTone(kind)];
}

export function collectCrashTargets(
  crashes: readonly CrashGroupView[],
  targets: readonly FuzzTargetSummaryView[] = [],
): string[] {
  const names = new Set<string>();
  for (const target of targets) {
    if (target.name.length > 0) {
      names.add(target.name);
    }
  }
  for (const crash of crashes) {
    if (crash.targetName.length > 0) {
      names.add(crash.targetName);
    }
  }
  return Array.from(names).sort((a, b) => a.localeCompare(b));
}

export function collectCrashKinds(crashes: readonly CrashGroupView[]): CrashKindName[] {
  const kinds = new Set<CrashKindName>();
  for (const crash of crashes) {
    kinds.add(crash.kind);
  }
  return Array.from(kinds).sort((a, b) => a.localeCompare(b));
}

export function filterCrashGroups(
  crashes: readonly CrashGroupView[],
  target: string,
  kind: string,
): CrashGroupView[] {
  const normalizedTarget = target.trim();
  const normalizedKind = kind.trim();
  if (normalizedTarget.length === 0 && normalizedKind.length === 0) {
    return [...crashes];
  }
  return crashes.filter((crash) => {
    if (normalizedTarget.length > 0 && crash.targetName !== normalizedTarget) {
      return false;
    }
    if (normalizedKind.length > 0 && crash.kind !== normalizedKind) {
      return false;
    }
    return true;
  });
}

const CRASH_ACK_ID_PREFIXES: Readonly<Record<CrashAckElementPart, string>> = {
  trigger: "acknowledge",
  confirm: "acknowledge-confirm",
  prompt: "acknowledge-prompt",
  cancel: "cancel-acknowledge",
};

export function crashAckElementId(part: CrashAckElementPart, artifactPublicId: string): string {
  assertInvariant(
    Object.hasOwn(CRASH_ACK_ID_PREFIXES, part),
    `unknown crash ack element part: ${String(part)}`,
  );
  assertInvariant(
    isValidUuid(artifactPublicId),
    `invalid artifactPublicId for crash ack ID: ${artifactPublicId}`,
  );
  const id = `${CRASH_ACK_ID_PREFIXES[part]}-${artifactPublicId}`;
  assertInvariant(!/\s/.test(id), `crash ack element ID must not contain whitespace: ${id}`);
  return id;
}

export function acknowledgeConfirmPrompt(occurrenceCount: number): string {
  if (occurrenceCount > 1) {
    return `Acknowledge all ${formatCount(occurrenceCount)} occurrences?`;
  }
  return "Acknowledge this occurrence?";
}

export function shortSignature(signature: string): string {
  if (signature.length <= 36) {
    return signature;
  }
  return `${signature.slice(0, 33)}…`;
}

export function shortCommit(sha: string): string {
  return sha.slice(0, 12);
}

export function formatCorpusSummary(files: number | null, bytes: number | null): string {
  if (files === null && bytes === null) {
    return "—";
  }
  if (files !== null && bytes !== null) {
    const unit = files === 1 ? "file" : "files";
    return `${formatCount(files)} ${unit} (${formatBytes(bytes)})`;
  }
  if (files !== null) {
    const unit = files === 1 ? "file" : "files";
    return `${formatCount(files)} ${unit}`;
  }
  return formatBytes(bytes);
}
