export type ProjectVisibility = "public" | "private";
export type ShareSummaryFormat = "markdown" | "text";

export type CrashShareSummaryInput = {
  visibility: ProjectVisibility | string | null | undefined;
  repository: string;
  targetName: string;
  kind: string;
  commitSha: string;
  format?: ShareSummaryFormat;
};

export type MutationShareSummaryInput = {
  visibility: ProjectVisibility | string | null | undefined;
  repository: string;
  target: string;
  toolLabel: string;
  caught: number | bigint;
  missed: number | bigint;
  timeout: number | bigint;
  unviable: number | bigint;
  total?: number | bigint | null;
  format?: ShareSummaryFormat;
};

const ATTRIBUTION_HOST = "garimpo.lorenzo.sh";
const REPOSITORY_PATTERN = /^[A-Za-z0-9._-]+\/[A-Za-z0-9._-]+$/;
const KIND_PATTERN = /^[A-Za-z0-9._-]+$/;
const COMMIT_SHA_PATTERN = /^[0-9a-fA-F]{7,64}$/;
const SHORT_COMMIT_LENGTH = 12;

const CONTROL_CHARS_PATTERN = new RegExp(
  "[" +
    "\\u0000-\\u0008\\u000b\\u000c\\u000e-\\u001f" +
    "\\u007f-\\u009f\\u200e\\u200f\\u202a-\\u202e\\u2066-\\u2069" +
    "]",
  "g",
);
const LINE_BREAK_PATTERN = /[\r\n]/;

const UNSAFE_TEXT_PATTERNS: readonly RegExp[] = [
  /https?:\/\//i,
  /\b(?:ws|wss|ftp|ssh|file):\/\//i,
  /\b[a-z0-9-]+\.ts\.net\b/i,
  /\b[a-z0-9-]+\.(?:internal|local|lan|home)\b/i,
  /\blocalhost(?::\d+)?\b/i,
  /\b127\.0\.0\.1\b/,
  /\b100\.(?:6[4-9]|[7-9]\d|1[01]\d|12[0-7])\.\d{1,3}\.\d{1,3}\b/,
  /(?:^|[\s/])runs\/\d+/i,
  /\bBearer\s+\S+/i,
  /\btoken\s*=/i,
  /\b(?:ghp|gho|ghs|ghu|github_pat)_[A-Za-z0-9_]+/,
  /`/,
  /\]\(/,
];

function stripControlChars(raw: string): string {
  return raw.replace(CONTROL_CHARS_PATTERN, "");
}

function containsUnsafeText(value: string): boolean {
  return UNSAFE_TEXT_PATTERNS.some((pattern) => pattern.test(value));
}

function sanitizeLabel(raw: string): string | null {
  if (typeof raw !== "string" || LINE_BREAK_PATTERN.test(raw)) {
    return null;
  }
  const cleaned = stripControlChars(raw).replace(/\s+/g, " ").trim();
  if (cleaned.length === 0 || containsUnsafeText(cleaned)) {
    return null;
  }
  return cleaned;
}

function sanitizeRepository(raw: string): string | null {
  const cleaned = sanitizeLabel(raw);
  if (cleaned === null || !REPOSITORY_PATTERN.test(cleaned) || cleaned.includes("..")) {
    return null;
  }
  return cleaned;
}

function sanitizeCrashKind(raw: string): string | null {
  const cleaned = sanitizeLabel(raw);
  if (cleaned === null || !KIND_PATTERN.test(cleaned)) {
    return null;
  }
  return cleaned;
}

function sanitizeShortCommit(raw: string): string | null {
  const cleaned = sanitizeLabel(raw);
  if (cleaned === null || !COMMIT_SHA_PATTERN.test(cleaned)) {
    return null;
  }
  return cleaned.slice(0, SHORT_COMMIT_LENGTH).toLowerCase();
}

function toNonNegativeBigInt(value: number | bigint): bigint | null {
  if (typeof value === "bigint") {
    return value >= 0n ? value : null;
  }
  if (typeof value === "number" && Number.isInteger(value) && value >= 0) {
    return BigInt(value);
  }
  return null;
}

function formatBigIntCount(value: bigint): string {
  return value.toLocaleString("en-US");
}

function resolveFormat(format: ShareSummaryFormat | undefined): ShareSummaryFormat {
  return format === "text" ? "text" : "markdown";
}

export function formatCrashShareSummary(input: CrashShareSummaryInput): string | null {
  if (input.visibility !== "public") {
    return null;
  }
  const repository = sanitizeRepository(input.repository);
  const targetName = sanitizeLabel(input.targetName);
  const kind = sanitizeCrashKind(input.kind);
  const commit = sanitizeShortCommit(input.commitSha);
  if (repository === null || targetName === null || kind === null || commit === null) {
    return null;
  }

  const format = resolveFormat(input.format);
  if (format === "text") {
    return (
      `Fuzz crash caught on ${repository}: ${targetName} (${kind}) at commit ${commit}.\n` +
      `— ${ATTRIBUTION_HOST}`
    );
  }
  return (
    `Fuzz crash caught on \`${repository}\`: \`${targetName}\` (\`${kind}\`) ` +
    `at commit \`${commit}\`.\n` +
    `— ${ATTRIBUTION_HOST}`
  );
}

export function formatMutationShareSummary(input: MutationShareSummaryInput): string | null {
  if (input.visibility !== "public") {
    return null;
  }
  const repository = sanitizeRepository(input.repository);
  const target = sanitizeLabel(input.target);
  const toolLabel = sanitizeLabel(input.toolLabel);
  const caught = toNonNegativeBigInt(input.caught);
  const missed = toNonNegativeBigInt(input.missed);
  const timeout = toNonNegativeBigInt(input.timeout);
  const unviable = toNonNegativeBigInt(input.unviable);
  if (
    repository === null ||
    target === null ||
    toolLabel === null ||
    caught === null ||
    missed === null ||
    timeout === null ||
    unviable === null
  ) {
    return null;
  }

  let totalText = "";
  if (input.total !== undefined && input.total !== null) {
    const total = toNonNegativeBigInt(input.total);
    if (total === null) {
      return null;
    }
    totalText = ` (${formatBigIntCount(total)} total)`;
  }

  const tested = caught + missed + timeout + unviable;
  const counts = `${formatBigIntCount(caught)} killed / ${formatBigIntCount(tested)} tested`;
  const format = resolveFormat(input.format);
  if (format === "text") {
    return (
      `Mutation testing on ${repository} (${target}, ${toolLabel}): ${counts}${totalText}.\n` +
      `— ${ATTRIBUTION_HOST}`
    );
  }
  return (
    `Mutation testing on \`${repository}\` (\`${target}\`, ${toolLabel}): ` +
    `${counts}${totalText}.\n` +
    `— ${ATTRIBUTION_HOST}`
  );
}
