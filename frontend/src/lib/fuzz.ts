export type CrashFilterTab = "unacknowledged" | "acknowledged";
export type CrashKindName = "panic" | "asan" | "oom" | "timeout" | "leak" | "slow_unit" | "crash";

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

export type FuzzTargetSummaryView = {
  publicId: string;
  name: string;
  enabled: boolean;
  cpuMillicores: number;
  memoryMib: number;
  defaultDurationSeconds: number;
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
  managedInGit: boolean;
};

export type ProjectFuzzingView = {
  project: ProjectHeaderView;
  targets: FuzzTargetSummaryView[];
  unacknowledgedCrashes: CrashGroupView[];
  acknowledgedCrashes: CrashGroupView[];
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
};

export type MetricDeltaKind = "count" | "bytes" | "crashes" | "files";
export type MetricDeltaTone = "positive" | "negative" | "neutral";

export type MetricDelta = {
  text: string;
  tone: MetricDeltaTone;
};

const UUID_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const SLUG_PATTERN = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const SLUG_MAX_LEN = 64;
const FILENAME_MAX_LEN = 255;

export function isValidUuid(raw: string): boolean {
  return UUID_PATTERN.test(raw);
}

export function isValidProjectSlug(raw: string): boolean {
  return raw.length > 0 && raw.length <= SLUG_MAX_LEN && SLUG_PATTERN.test(raw);
}

export function parseCrashFilterTab(raw: string | null | undefined): CrashFilterTab {
  if (raw !== null && raw !== undefined && raw.trim().toLowerCase() === "acknowledged") {
    return "acknowledged";
  }
  return "unacknowledged";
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
      return "text-emerald-300";
    case "negative":
      return "text-rose-300";
    case "neutral":
      return "text-fg-muted";
  }
}

export function crashKindTone(kind: CrashKindName): string {
  switch (kind) {
    case "panic":
    case "asan":
    case "crash":
      return "border-rose-500/40 bg-rose-500/10 text-rose-300";
    case "oom":
    case "timeout":
    case "leak":
      return "border-amber-500/40 bg-amber-500/10 text-amber-300";
    case "slow_unit":
      return "border-sky-500/40 bg-sky-500/10 text-sky-300";
  }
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
