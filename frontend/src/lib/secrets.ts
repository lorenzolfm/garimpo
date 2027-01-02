import { assertInvariant, assertNever } from "$lib/invariant";

export const SECRETS_PER_PROJECT_MAX = 128;
export const PROJECT_SECRET_PLAINTEXT_BYTES_MAX = 65_536;

export type SecretFormMode = "create" | "rotate";
export type SecretPanelMode = "closed" | SecretFormMode | "delete";
export type SecretPendingMutation = "save" | "delete" | null;
export type SecretFieldName = "name" | "branchPattern" | "value";
export type SecretFieldErrors = Partial<Record<SecretFieldName, string>>;

const SECRET_FIELD_CONTROLS_BY_MODE = {
  create: [
    ["name", "secret-name"],
    ["branchPattern", "secret-branch-pattern"],
    ["value", "secret-value"],
  ],
  rotate: [["value", "secret-value"]],
} as const satisfies Record<SecretFormMode, readonly (readonly [SecretFieldName, string])[]>;

const SECRET_FIELD_NAMES = new Set<string>(["name", "branchPattern", "value"]);

function assertSecretFieldErrors(fieldErrors: SecretFieldErrors | undefined): void {
  if (fieldErrors === undefined) {
    return;
  }
  assertInvariant(
    typeof fieldErrors === "object" && fieldErrors !== null && !Array.isArray(fieldErrors),
    "fieldErrors must be an object when provided",
  );
  const entries = Object.entries(fieldErrors);
  assertInvariant(
    entries.length <= SECRET_FIELD_NAMES.size,
    `fieldErrors has ${entries.length} entries, exceeding ${SECRET_FIELD_NAMES.size}`,
  );
  for (let index = 0; index < entries.length; index += 1) {
    const [field, message] = entries[index];
    assertInvariant(SECRET_FIELD_NAMES.has(field), `unknown SecretFieldName: ${field}`);
    if (message !== undefined) {
      assertInvariant(
        typeof message === "string" && message.trim().length > 0,
        `fieldErrors.${field} must be a non-empty string`,
      );
    }
  }
}

export function firstSecretFieldError(
  fieldErrors: SecretFieldErrors | undefined,
  mode: SecretFormMode,
): string | undefined {
  assertInvariant(
    mode === "create" || mode === "rotate",
    `unknown SecretFormMode: ${String(mode)}`,
  );
  assertSecretFieldErrors(fieldErrors);
  if (!fieldErrors) {
    return undefined;
  }
  const controls = SECRET_FIELD_CONTROLS_BY_MODE[mode];
  for (let index = 0; index < controls.length; index += 1) {
    const message = fieldErrors[controls[index][0]];
    if (message !== undefined) {
      return message;
    }
  }
  return fieldErrors.name ?? fieldErrors.branchPattern ?? fieldErrors.value;
}

export function firstInvalidSecretControlId(
  fieldErrors: SecretFieldErrors | undefined,
  mode: SecretFormMode,
): string | null {
  assertInvariant(
    mode === "create" || mode === "rotate",
    `unknown SecretFormMode: ${String(mode)}`,
  );
  assertSecretFieldErrors(fieldErrors);
  if (!fieldErrors) {
    return null;
  }
  const controls = SECRET_FIELD_CONTROLS_BY_MODE[mode];
  for (let index = 0; index < controls.length; index += 1) {
    const [field, controlId] = controls[index];
    if (fieldErrors[field] !== undefined) {
      return controlId;
    }
  }
  return null;
}

export type ProjectSecretMetaView = {
  id: string;
  projectId: string;
  name: string;
  branchPattern: string;
  createdAt: string;
  updatedAt: string;
};

export type SecretsLoadState =
  | { readonly kind: "loaded"; readonly secrets: ProjectSecretMetaView[] }
  | { readonly kind: "error"; readonly problem: string };

export type SecretValidationResult<T> = { ok: true; value: T } | { ok: false; error: string };

const SECRET_NAME_PATTERN = /^[A-Z][A-Z0-9_]{0,63}$/;
const BRANCH_PATTERN_REST = /^[A-Za-z0-9._/*-]+$/;
const BRANCH_PATTERN_REST_MAX = 240;

const utf8Encoder = new TextEncoder();

export function parseSecretFormMode(raw: unknown): SecretFormMode | null {
  if (raw === "create" || raw === "rotate") {
    return raw;
  }
  return null;
}

function encodeSecret(raw: string): Uint8Array | null {
  if (raw.length > PROJECT_SECRET_PLAINTEXT_BYTES_MAX) {
    return null;
  }
  const bytes = utf8Encoder.encode(raw);
  return bytes.length <= PROJECT_SECRET_PLAINTEXT_BYTES_MAX ? bytes : null;
}

export function secretByteLength(raw: string): number | null {
  return encodeSecret(raw)?.length ?? null;
}

export function validateSecretName(raw: string): SecretValidationResult<string> {
  const value = raw.trim();
  if (value.length === 0) {
    return { ok: false, error: "Secret name is required." };
  }
  if (!SECRET_NAME_PATTERN.test(value)) {
    return {
      ok: false,
      error: "Secret name must match ^[A-Z][A-Z0-9_]{0,63}$ (uppercase letters, digits, and _).",
    };
  }
  return { ok: true, value };
}

export function validateBranchPattern(raw: string): SecretValidationResult<string> {
  const value = raw.trim();
  if (value.length === 0) {
    return { ok: false, error: "Branch pattern is required." };
  }
  if (value.startsWith("refs/pull/")) {
    return {
      ok: false,
      error:
        "Pull requests never receive project secrets. " +
        "Use a pattern starting with refs/heads/ or refs/tags/.",
    };
  }
  let rest: string;
  if (value.startsWith("refs/heads/")) {
    rest = value.slice("refs/heads/".length);
  } else if (value.startsWith("refs/tags/")) {
    rest = value.slice("refs/tags/".length);
  } else {
    return {
      ok: false,
      error: "Branch pattern must start with 'refs/heads/' or 'refs/tags/' and never 'refs/pull/'.",
    };
  }
  if (
    rest.length === 0 ||
    rest.length > BRANCH_PATTERN_REST_MAX ||
    rest.endsWith("/") ||
    rest.includes("..") ||
    value.includes("//") ||
    !BRANCH_PATTERN_REST.test(rest)
  ) {
    return {
      ok: false,
      error:
        "Branch pattern must be a valid ref glob under refs/heads/ or refs/tags/ " +
        "(letters, digits, ., _, /, *, -; no '..', '//', or trailing '/').",
    };
  }
  return { ok: true, value };
}

export function defaultBranchPatternFor(defaultBranch: string): string {
  if (defaultBranch.includes("*") || defaultBranch.trim() !== defaultBranch) {
    return "";
  }
  const candidate = `refs/heads/${defaultBranch}`;
  const validated = validateBranchPattern(candidate);
  return validated.ok ? validated.value : "";
}

export function validateSecretValue(raw: string): SecretValidationResult<Uint8Array> {
  if (raw.length === 0) {
    return { ok: false, error: "Secret value must not be empty." };
  }
  const bytes = encodeSecret(raw);
  if (bytes === null) {
    return {
      ok: false,
      error: "Secret value must be at most 65,536 bytes (64 KiB).",
    };
  }
  return { ok: true, value: bytes };
}

export function canSubmitSecretSave(input: {
  pending: SecretPendingMutation;
  valueTooLarge: boolean;
  secretsProblem: string | null;
}): boolean {
  assertInvariant(typeof input.valueTooLarge === "boolean", "valueTooLarge must be a boolean");
  assertInvariant(
    input.pending === null || input.pending === "save" || input.pending === "delete",
    `unexpected pending mutation: ${String(input.pending)}`,
  );
  if (input.pending !== null) {
    return false;
  }
  if (input.valueTooLarge) {
    return false;
  }
  return input.secretsProblem === null;
}

export function shouldDismissSecretPanelOnEscape(input: {
  panelMode: SecretPanelMode;
  pending: SecretPendingMutation;
  key: string;
  isComposing: boolean;
  defaultPrevented: boolean;
  externalDialogOpen: boolean;
  focusInsideDeleteControls: boolean;
}): boolean {
  assertInvariant(typeof input.key === "string", "key must be a string");
  assertInvariant(
    input.pending === null || input.pending === "save" || input.pending === "delete",
    `unexpected pending mutation: ${String(input.pending)}`,
  );
  if (input.key !== "Escape") {
    return false;
  }
  if (input.isComposing || input.defaultPrevented) {
    return false;
  }
  if (input.pending !== null || input.externalDialogOpen) {
    return false;
  }
  switch (input.panelMode) {
    case "closed":
      return false;
    case "create":
    case "rotate":
      return true;
    case "delete":
      return input.focusInsideDeleteControls;
    default:
      return assertNever(input.panelMode, "SecretPanelMode");
  }
}
