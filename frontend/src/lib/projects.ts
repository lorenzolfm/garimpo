import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";

export const GITHUB_APP_SETTINGS_URL = "https://github.com/settings/installations";
export const DEFAULT_BRANCH_PROJECTS_MAX = 200;
export const DEFAULT_BRANCH_RUNS_MAX = 250;

export type StarterCiTemplateId = "nix" | "rust" | "node" | "minimal";

export type StarterCiTemplate = {
  readonly id: StarterCiTemplateId;
  readonly label: string;
  readonly summary: string;
  readonly ciToml: string;
  readonly initCommand: string;
};

export const STARTER_CI_TEMPLATES: readonly StarterCiTemplate[] = [
  {
    id: "nix",
    label: "Nix",
    summary: "Evaluate flake checks on x86_64-linux.",
    ciToml: '[nix]\nenabled = true\nsystems = ["x86_64-linux"]\n',
    initCommand: "garimpo-worker init --template nix",
  },
  {
    id: "rust",
    label: "Rust",
    summary: "Run cargo check and cargo test without a Nix flake.",
    ciToml:
      "[nix]\n" +
      "enabled = false\n\n" +
      "[[steps]]\n" +
      'name = "check"\n' +
      'command = ["cargo", "check", "--workspace", "--all-targets"]\n\n' +
      "[[steps]]\n" +
      'name = "test"\n' +
      'needs = ["check"]\n' +
      'command = ["cargo", "test", "--workspace"]\n',
    initCommand: "garimpo-worker init --template rust",
  },
  {
    id: "node",
    label: "Node",
    summary: "Install dependencies and run npm test without a Nix flake.",
    ciToml:
      "[nix]\n" +
      "enabled = false\n\n" +
      "[[steps]]\n" +
      'name = "test"\n' +
      'command = "npm ci && npm test"\n',
    initCommand: "garimpo-worker init --template node",
  },
  {
    id: "minimal",
    label: "Minimal",
    summary: "Start with one placeholder step and customize commands.",
    ciToml:
      "[nix]\n" +
      "enabled = false\n\n" +
      "[[steps]]\n" +
      'name = "check"\n' +
      'command = ["echo", "replace with your CI check command"]\n',
    initCommand: "garimpo-worker init --template minimal",
  },
];

export function starterCiTemplate(id: StarterCiTemplateId): StarterCiTemplate {
  const found = STARTER_CI_TEMPLATES.find((template) => template.id === id);
  if (found === undefined) {
    throw new Error(`Invariant violation: unknown starter CI template ${String(id)}`);
  }
  return found;
}

export type DefaultBranchRunSummary = {
  readonly id: string;
  readonly state: string;
  readonly headSha: string;
  readonly createdAt: string | null;
};

export type DefaultBranchRunCandidate = {
  readonly id: string;
  readonly projectId: string;
  readonly refName: string;
  readonly state: string;
  readonly headSha: string;
  readonly createdAt: string | null;
};

export type ProjectBranchRef = {
  readonly id: string;
  readonly defaultBranch: string;
};

export type ProjectStatusKind =
  | "disabled"
  | "app_access_needed"
  | "config_sync_error"
  | "no_linux_checks"
  | "ready"
  | "unchecked";

export type ProjectStatusInput = {
  readonly enabled: boolean;
  readonly appVisible: boolean;
  readonly lastRunHasX8664LinuxChecks: boolean | null;
  readonly configSyncError?: string | null;
};

export const CONFIG_SYNC_ERROR_PREVIEW_MAX_CHARS = 140;

const PROJECT_STATUSES = {
  disabled: {
    kind: "disabled",
    label: "Disabled",
    tone: "neutral",
  },
  app_access_needed: {
    kind: "app_access_needed",
    label: "App access needed",
    tone: "error",
  },
  config_sync_error: {
    kind: "config_sync_error",
    label: "Config sync failed",
    tone: "error",
  },
  no_linux_checks: {
    kind: "no_linux_checks",
    label: "No Linux checks",
    tone: "warning",
  },
  ready: {
    kind: "ready",
    label: "Ready",
    tone: "ok",
  },
  unchecked: {
    kind: "unchecked",
    label: "Unchecked",
    tone: "neutral",
  },
} as const satisfies {
  [Kind in ProjectStatusKind]: { kind: Kind; label: string; tone: StatusTone };
};

export type ProjectStatus = (typeof PROJECT_STATUSES)[ProjectStatusKind];

export type ProjectHeaderStatusKind = "disabled" | "app_access_needed" | "enabled";

export type ProjectHeaderStatusInput = {
  readonly enabled: boolean;
  readonly appVisible: boolean;
};

type ProjectHeaderDispatchPolicy =
  | { readonly canDispatch: true; readonly dispatchBlockedReason: null }
  | { readonly canDispatch: false; readonly dispatchBlockedReason: string };

const PROJECT_HEADER_STATUSES = {
  disabled: {
    ...PROJECT_STATUSES.disabled,
    canDispatch: false,
    dispatchBlockedReason: "Manual dispatch is unavailable while this project is disabled.",
  },
  app_access_needed: {
    ...PROJECT_STATUSES.app_access_needed,
    canDispatch: false,
    dispatchBlockedReason: "Manual dispatch requires GitHub App access for this repository.",
  },
  enabled: {
    kind: "enabled",
    label: "Enabled",
    tone: "ok",
    canDispatch: true,
    dispatchBlockedReason: null,
  },
} as const satisfies {
  [Kind in ProjectHeaderStatusKind]: {
    readonly kind: Kind;
    readonly label: string;
    readonly tone: StatusTone;
  } & ProjectHeaderDispatchPolicy;
};

export type ProjectHeaderStatus = (typeof PROJECT_HEADER_STATUSES)[ProjectHeaderStatusKind];

function assertBoolean(value: boolean, fieldName: string): void {
  if (typeof value !== "boolean") {
    throw new Error(`Invariant violation: ${fieldName} must be a boolean`);
  }
}

function assertString(value: string, fieldName: string): void {
  if (typeof value !== "string") {
    throw new Error(`Invariant violation: ${fieldName} must be a string`);
  }
}

function assertNonEmptyString(value: string, fieldName: string): void {
  assertString(value, fieldName);
  if (value.trim().length === 0) {
    throw new Error(`Invariant violation: ${fieldName} must be non-empty`);
  }
}

export function hasConfigSyncError(configSyncError: string | null | undefined): boolean {
  if (configSyncError === undefined || configSyncError === null) {
    return false;
  }
  assertString(configSyncError, "configSyncError");
  return configSyncError.trim().length > 0;
}

function singleLineConfigSyncError(configSyncError: string | null | undefined): string {
  return configSyncError?.replace(/\s+/g, " ").trim() ?? "";
}

export function formatConfigSyncErrorPreview(
  configSyncError: string | null | undefined,
  maxChars = CONFIG_SYNC_ERROR_PREVIEW_MAX_CHARS,
): string | null {
  if (!Number.isSafeInteger(maxChars) || maxChars < 1) {
    throw new RangeError("maxChars must be a positive integer");
  }
  const singleLine = singleLineConfigSyncError(configSyncError);
  if (singleLine.length === 0) {
    return null;
  }
  const characters = Array.from(singleLine);
  if (characters.length <= maxChars) {
    return singleLine;
  }
  const prefix = characters
    .slice(0, maxChars - 1)
    .join("")
    .trimEnd();
  return `${prefix}…`;
}

export function fullConfigSyncErrorIfTruncated(
  configSyncError: string | null | undefined,
): string | null {
  const singleLine = singleLineConfigSyncError(configSyncError);
  if (formatConfigSyncErrorPreview(configSyncError) === (singleLine || null)) {
    return null;
  }
  return configSyncError?.trim() ?? null;
}

export function projectHeaderStatus(project: ProjectHeaderStatusInput): ProjectHeaderStatus {
  assertBoolean(project.enabled, "project.enabled");
  assertBoolean(project.appVisible, "project.appVisible");

  if (project.enabled && project.appVisible) {
    return PROJECT_HEADER_STATUSES.enabled;
  }
  if (project.enabled) {
    return PROJECT_HEADER_STATUSES.app_access_needed;
  }
  return PROJECT_HEADER_STATUSES.disabled;
}

export function projectStatus(project: ProjectStatusInput): ProjectStatus {
  assertBoolean(project.enabled, "project.enabled");
  assertBoolean(project.appVisible, "project.appVisible");
  const checks = project.lastRunHasX8664LinuxChecks;
  if (checks !== null && typeof checks !== "boolean") {
    throw new Error("Invariant violation: project.lastRunHasX8664LinuxChecks must be boolean|null");
  }
  const syncFailed = hasConfigSyncError(project.configSyncError);

  if (!project.enabled) {
    return PROJECT_STATUSES.disabled;
  }
  if (!project.appVisible) {
    return PROJECT_STATUSES.app_access_needed;
  }
  if (syncFailed) {
    return PROJECT_STATUSES.config_sync_error;
  }
  if (checks === false) {
    return PROJECT_STATUSES.no_linux_checks;
  }
  if (checks === true) {
    return PROJECT_STATUSES.ready;
  }
  return PROJECT_STATUSES.unchecked;
}

const POSITIVE_INT64_PATTERN = /^[1-9][0-9]{0,18}$/;
const INT64_MAX = 9_223_372_036_854_775_807n;

function parsePositiveInt64(value: string, fieldName: string): bigint {
  assertString(value, fieldName);
  if (!POSITIVE_INT64_PATTERN.test(value)) {
    throw new Error(`Invariant violation: ${fieldName} must be a positive int64 string`);
  }
  const parsed = BigInt(value);
  if (parsed > INT64_MAX) {
    throw new Error(`Invariant violation: ${fieldName} exceeds int64 max`);
  }
  return parsed;
}

export function normalizeDefaultBranch(defaultBranch: string): string {
  assertString(defaultBranch, "defaultBranch");
  const trimmed = defaultBranch.trim();
  return trimmed.length > 0 ? trimmed : "main";
}

export function matchDefaultBranchRuns(
  projects: readonly ProjectBranchRef[],
  runs: readonly DefaultBranchRunCandidate[],
): Record<string, DefaultBranchRunSummary | null> {
  if (!Array.isArray(projects)) {
    throw new Error("Invariant violation: projects must be an array");
  }
  if (!Array.isArray(runs)) {
    throw new Error("Invariant violation: runs must be an array");
  }
  if (projects.length > DEFAULT_BRANCH_PROJECTS_MAX) {
    throw new Error(
      `Invariant violation: projects length ${projects.length} exceeds ` +
        `${DEFAULT_BRANCH_PROJECTS_MAX}`,
    );
  }
  if (runs.length > DEFAULT_BRANCH_RUNS_MAX) {
    throw new Error(
      `Invariant violation: runs length ${runs.length} exceeds ${DEFAULT_BRANCH_RUNS_MAX}`,
    );
  }

  const expectedRefByProject = new Map<string, string>();
  const matchedByProject = new Map<
    string,
    { readonly orderId: bigint; readonly summary: DefaultBranchRunSummary } | null
  >();

  for (const project of projects) {
    parsePositiveInt64(project.id, "project.id");
    if (expectedRefByProject.has(project.id)) {
      throw new Error(`Invariant violation: duplicate project.id ${project.id}`);
    }
    const branch = normalizeDefaultBranch(project.defaultBranch);
    expectedRefByProject.set(project.id, `refs/heads/${branch}`);
    matchedByProject.set(project.id, null);
  }

  const seenRunIds = new Set<string>();
  for (const run of runs) {
    const runOrderId = parsePositiveInt64(run.id, "run.id");
    parsePositiveInt64(run.projectId, "run.projectId");
    assertNonEmptyString(run.refName, "run.refName");
    assertNonEmptyString(run.state, "run.state");
    assertNonEmptyString(run.headSha, "run.headSha");
    if (run.createdAt !== null) {
      assertNonEmptyString(run.createdAt, "run.createdAt");
    }
    if (seenRunIds.has(run.id)) {
      throw new Error(`Invariant violation: duplicate run.id ${run.id}`);
    }
    seenRunIds.add(run.id);

    const expectedRef = expectedRefByProject.get(run.projectId);
    if (expectedRef === undefined || run.refName !== expectedRef) {
      continue;
    }
    const existing = matchedByProject.get(run.projectId) ?? null;
    if (existing === null || runOrderId > existing.orderId) {
      matchedByProject.set(run.projectId, {
        orderId: runOrderId,
        summary: {
          id: run.id,
          state: run.state,
          headSha: run.headSha,
          createdAt: run.createdAt,
        },
      });
    }
  }

  const matched: Record<string, DefaultBranchRunSummary | null> = {};
  for (const [projectId, entry] of matchedByProject) {
    matched[projectId] = entry === null ? null : entry.summary;
  }
  return matched;
}
