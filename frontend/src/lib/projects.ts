import type { ButtonVariant, StatusTone } from "$lib/components/ui";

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
      'name = "install"\n' +
      'command = ["npm", "ci"]\n\n' +
      "[[steps]]\n" +
      'name = "test"\n' +
      'needs = ["install"]\n' +
      'command = ["npm", "test"]\n',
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

const STARTER_CI_COPY_PREFIX = "starter-ci:";
const STARTER_INIT_CMD_COPY_PREFIX = "starter-init-cmd:";

export function starterCiTemplate(id: StarterCiTemplateId): StarterCiTemplate {
  const found = STARTER_CI_TEMPLATES.find((template) => template.id === id);
  if (found === undefined) {
    throw new Error(`Invariant violation: unknown starter CI template ${String(id)}`);
  }
  return found;
}

export function starterCiCopyKey(id: StarterCiTemplateId): string {
  return `${STARTER_CI_COPY_PREFIX}${starterCiTemplate(id).id}`;
}

export function starterInitCommandCopyKey(id: StarterCiTemplateId): string {
  return `${STARTER_INIT_CMD_COPY_PREFIX}${starterCiTemplate(id).id}`;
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

export type CopyButtonIdleVariant = "primary" | "secondary";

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

function assertNever(value: never): never {
  throw new Error(`Invariant violation: unexpected variant ${String(value)}`);
}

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

export function formatConfigSyncErrorPreview(
  configSyncError: string | null | undefined,
  maxChars = CONFIG_SYNC_ERROR_PREVIEW_MAX_CHARS,
): string | null {
  if (!Number.isSafeInteger(maxChars) || maxChars < 1) {
    throw new RangeError("maxChars must be a positive integer");
  }
  const singleLine = configSyncError?.replace(/\s+/g, " ").trim();
  if (!singleLine) {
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

export type CopyFeedback =
  | { readonly kind: "idle" }
  | { readonly kind: "copied"; readonly repository: string }
  | { readonly kind: "failed"; readonly repository: string };

export type CopyAttemptOutcome = "copied" | "failed" | "superseded";

export type ClipboardWriter = {
  readonly writeText?: (text: string) => Promise<void>;
};

export type TimerHandle = ReturnType<typeof setTimeout>;

export type CopyControllerOptions = {
  readonly resetDelayMs?: number;
  readonly getClipboard?: () => ClipboardWriter | undefined;
  readonly flushTick?: () => Promise<void>;
  readonly setTimer?: (callback: () => void, delayMs: number) => TimerHandle;
  readonly clearTimer?: (handle: TimerHandle) => void;
  readonly onChange?: (state: CopyFeedback) => void;
  readonly onError?: (error: unknown) => void;
};

export type CopyController = {
  readonly getState: () => CopyFeedback;
  readonly copy: (repository: string, snippet: string) => Promise<CopyAttemptOutcome>;
  readonly dispose: () => void;
};

type ClipboardWriteOutcome =
  { readonly ok: true } | { readonly ok: false; readonly error: unknown };

export const COPY_RESET_DELAY_MS = 2_000;

export const INITIAL_COPY_FEEDBACK: CopyFeedback = { kind: "idle" };

function defaultClipboard(): ClipboardWriter | undefined {
  return typeof navigator === "undefined" ? undefined : navigator.clipboard;
}

function startClipboardWrite(
  getClipboard: () => ClipboardWriter | undefined,
  snippet: string,
): Promise<ClipboardWriteOutcome> {
  assertString(snippet, "snippet");
  if (snippet.length === 0) {
    return Promise.resolve({
      ok: false,
      error: new Error("Cannot copy an empty projects.toml snippet."),
    });
  }

  let clipboard: ClipboardWriter | undefined;
  try {
    clipboard = getClipboard();
  } catch (error: unknown) {
    return Promise.resolve({ ok: false, error });
  }

  if (clipboard === undefined || typeof clipboard.writeText !== "function") {
    return Promise.resolve({
      ok: false,
      error: new Error("Clipboard API is unavailable in this browser context."),
    });
  }

  try {
    return Promise.resolve(clipboard.writeText(snippet)).then(
      () => ({ ok: true }),
      (error: unknown) => ({ ok: false, error }),
    );
  } catch (error: unknown) {
    return Promise.resolve({ ok: false, error });
  }
}

export function createCopyController(options: CopyControllerOptions = {}): CopyController {
  const resetDelayMs = options.resetDelayMs ?? COPY_RESET_DELAY_MS;
  if (!Number.isFinite(resetDelayMs)) {
    throw new Error(`Invariant violation: resetDelayMs must be finite, got ${resetDelayMs}`);
  }
  if (resetDelayMs <= 0) {
    throw new Error(`Invariant violation: resetDelayMs must be > 0, got ${resetDelayMs}`);
  }

  const getClipboard = options.getClipboard ?? defaultClipboard;
  const flushTick = options.flushTick ?? (() => Promise.resolve());
  const setTimer = options.setTimer ?? ((cb, delay) => setTimeout(cb, delay));
  const clearTimer = options.clearTimer ?? ((handle) => clearTimeout(handle));
  const onChange = options.onChange;
  const onError = options.onError;

  let state: CopyFeedback = INITIAL_COPY_FEEDBACK;
  let disposed = false;
  let attemptSequence = 0;
  let timerId: TimerHandle | null = null;

  function cancelTimer(): void {
    if (timerId !== null) {
      const currentTimer = timerId;
      timerId = null;
      clearTimer(currentTimer);
    }
  }

  function emit(next: CopyFeedback): void {
    state = next;
    onChange?.(state);
  }

  function scheduleReset(attemptId: number): void {
    if (!Number.isSafeInteger(attemptId) || attemptId <= 0) {
      throw new Error(
        `Invariant violation: attemptId must be a positive integer, got ${attemptId}`,
      );
    }
    cancelTimer();
    let fired = false;
    let handle: TimerHandle | undefined;
    handle = setTimer(() => {
      fired = true;
      if (handle !== undefined && timerId === handle) {
        timerId = null;
      }
      if (disposed || attemptId !== attemptSequence) {
        return;
      }
      emit(INITIAL_COPY_FEEDBACK);
    }, resetDelayMs);
    if (!fired) {
      timerId = handle;
    }
  }

  async function copy(repository: string, snippet: string): Promise<CopyAttemptOutcome> {
    assertNonEmptyString(repository, "repository");
    assertString(snippet, "snippet");

    if (disposed) {
      return "superseded";
    }

    attemptSequence += 1;
    const attemptId = attemptSequence;
    cancelTimer();

    const hadFeedback = state.kind !== "idle";
    if (hadFeedback) {
      emit(INITIAL_COPY_FEEDBACK);
    }

    const writePromise = startClipboardWrite(getClipboard, snippet);

    if (hadFeedback) {
      await flushTick();
    }

    const outcome = await writePromise;

    if (!outcome.ok) {
      onError?.(outcome.error);
    }

    if (disposed || attemptId !== attemptSequence) {
      return "superseded";
    }

    const nextState: CopyFeedback = outcome.ok
      ? { kind: "copied", repository }
      : { kind: "failed", repository };
    emit(nextState);
    scheduleReset(attemptId);
    return nextState.kind;
  }

  function dispose(): void {
    if (disposed) {
      return;
    }
    disposed = true;
    attemptSequence += 1;
    cancelTimer();
    state = INITIAL_COPY_FEEDBACK;
  }

  return {
    getState: () => state,
    copy,
    dispose,
  };
}

export function copyButtonLabel(
  state: CopyFeedback,
  repository: string,
  idleLabel = "Copy TOML",
): string {
  assertNonEmptyString(repository, "repository");
  assertNonEmptyString(idleLabel, "idleLabel");
  switch (state.kind) {
    case "idle":
      return idleLabel;
    case "copied":
      assertNonEmptyString(state.repository, "state.repository");
      return state.repository === repository ? "Copied" : idleLabel;
    case "failed":
      assertNonEmptyString(state.repository, "state.repository");
      return state.repository === repository ? "Copy failed" : idleLabel;
    default:
      return assertNever(state);
  }
}

export function copyButtonAriaLabel(
  state: CopyFeedback,
  repository: string,
  subject?: string,
): string {
  assertNonEmptyString(repository, "repository");
  const target = subject ?? `TOML snippet for ${repository}`;
  assertNonEmptyString(target, "subject");
  switch (state.kind) {
    case "idle":
      return `Copy ${target}`;
    case "copied":
      assertNonEmptyString(state.repository, "state.repository");
      return state.repository === repository ? `Copied ${target}` : `Copy ${target}`;
    case "failed":
      assertNonEmptyString(state.repository, "state.repository");
      return state.repository === repository
        ? `Copy failed for ${subject ?? repository}`
        : `Copy ${target}`;
    default:
      return assertNever(state);
  }
}

export function copyButtonVariant(
  state: CopyFeedback,
  repository: string,
  idleVariant: CopyButtonIdleVariant = "secondary",
): ButtonVariant {
  assertNonEmptyString(repository, "repository");
  if (idleVariant !== "primary" && idleVariant !== "secondary") {
    throw new Error(
      "Invariant violation: idleVariant must be 'primary' or 'secondary', " +
        `got ${String(idleVariant)}`,
    );
  }
  switch (state.kind) {
    case "idle":
      return idleVariant;
    case "copied":
      assertNonEmptyString(state.repository, "state.repository");
      return state.repository === repository ? "success" : idleVariant;
    case "failed":
      assertNonEmptyString(state.repository, "state.repository");
      return state.repository === repository ? "destructive" : idleVariant;
    default:
      return assertNever(state);
  }
}

function copyAnnouncementSubject(repository: string): string {
  if (repository.startsWith(STARTER_CI_COPY_PREFIX)) {
    const preset = repository.slice(STARTER_CI_COPY_PREFIX.length);
    return `starter ci.toml (${preset})`;
  }
  if (repository.startsWith(STARTER_INIT_CMD_COPY_PREFIX)) {
    const preset = repository.slice(STARTER_INIT_CMD_COPY_PREFIX.length);
    return `garimpo-worker init command (${preset})`;
  }
  return `projects.toml snippet for ${repository}`;
}

export function copyAnnouncement(state: CopyFeedback): string {
  switch (state.kind) {
    case "idle":
      return "";
    case "copied":
      assertNonEmptyString(state.repository, "state.repository");
      return `Copied ${copyAnnouncementSubject(state.repository)}.`;
    case "failed":
      assertNonEmptyString(state.repository, "state.repository");
      return `Unable to copy ${copyAnnouncementSubject(state.repository)}.`;
    default:
      return assertNever(state);
  }
}
